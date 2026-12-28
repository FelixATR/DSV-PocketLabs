use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::dsp::compute_scope_fft;
use crate::firmware::FirmwareStore;
use crate::model::{
    DeviceKind, ScopeConfig, ScopeFrame, ScopeMeasurements, ScopeTraceFrame, UsbSpeed,
};
use crate::usb::protocol::{
    adc_code2fgain, DslCtl, DslProtocol, DslSetting, FpgaInitInfo, ADCC_ADDR, ADC_CLK_INIT_1G,
    ADC_DUAL_CH03, ADC_INIT_FIX, ADC_POWER_DOWN, ADC_SINGLE_CH0, ADC_SINGLE_CH3, BM_CH_CH0,
    BM_CH_CH1, DSO_MODE_BIT, DSO_PKTID, DSL_U3_HEADER_SIZE,
};
use crate::usb::UsbTransport;

// DSCope U3P100 hardware constants from dsl.h / dscope.c
const DSO_VDIVS_PER_SCREEN: f64 = 10.0;
const DSO_ZERO_PAGE: u16 = 8;
const ZERO_BASE_ADDR: u8 = 0x40;
const CMD_ZERO_INFO_LEN: usize = 30;
const CMD_VGA_INFO_LEN: usize = 17;
const DEFAULT_PWM_TRANS: u16 = 780;
const DEFAULT_COMB_COMP: i16 = 60;
const REF_MIN: u16 = 10;
const REF_MAX: u16 = 245;
const SAMPLES_ALIGN: u64 = 1023;
const MAX_DSO_SAMPLERATE_HZ: u64 = 1_000_000_000;
const CMD_DSO_SYNC: u64 = 0xA5A5_A500;

/// Default VGA gain & pre-offset table for DSCope U3P100 (`vga_id == 5` in `dsl.h`).
#[derive(Debug, Clone, Copy)]
pub struct VgaEntry {
    pub vdiv_mv: u32,
    pub vgain: u64,
    pub preoff: u16,
}

pub const VGA_DEFAULTS_U3P100: [VgaEntry; 8] = [
    VgaEntry { vdiv_mv: 10, vgain: 0x1C3400, preoff: 60 },
    VgaEntry { vdiv_mv: 20, vgain: 0x19BD00, preoff: 60 },
    VgaEntry { vdiv_mv: 50, vgain: 0x167400, preoff: 60 },
    VgaEntry { vdiv_mv: 100, vgain: 0x13F300, preoff: 60 },
    VgaEntry { vdiv_mv: 200, vgain: 0x0C4F00, preoff: 60 },
    VgaEntry { vdiv_mv: 500, vgain: 0x091B00, preoff: 60 },
    VgaEntry { vdiv_mv: 1000, vgain: 0x069D00, preoff: 60 },
    VgaEntry { vdiv_mv: 2000, vgain: 0x041D00, preoff: 60 },
];

#[derive(Debug, Clone)]
pub struct ChannelCalibration {
    pub vga: [VgaEntry; 8],
    pub vpos_trans: u16,
    pub comb_comp: i16,
    pub digi_fgain: u16,
    pub cali_fgain: [f64; 4],
    pub cali_comb_fgain: [f64; 4],
    pub loaded_from_flash: bool,
}

impl Default for ChannelCalibration {
    fn default() -> Self {
        Self {
            vga: VGA_DEFAULTS_U3P100,
            vpos_trans: DEFAULT_PWM_TRANS,
            comb_comp: DEFAULT_COMB_COMP,
            digi_fgain: 0,
            cali_fgain: [1.0; 4],
            cali_comb_fgain: [1.0; 4],
            loaded_from_flash: false,
        }
    }
}

impl ChannelCalibration {
    pub fn find_vga(&self, vdiv_mv: u32) -> VgaEntry {
        self.vga
            .iter()
            .copied()
            .min_by_key(|e| (e.vdiv_mv as i64 - vdiv_mv as i64).abs())
            .unwrap_or(self.vga[6])
    }

    pub fn parse_flash_pages(&mut self, ch_idx: u8, zero_raw: &[u8], vga_raw: &[u8]) -> bool {
        if zero_raw.len() < CMD_ZERO_INFO_LEN || vga_raw.len() < CMD_VGA_INFO_LEN {
            return false;
        }
        let dst_addr = ZERO_BASE_ADDR
            .wrapping_add(ch_idx.wrapping_mul((CMD_ZERO_INFO_LEN + CMD_VGA_INFO_LEN) as u8));
        if zero_raw[0] != dst_addr {
            return false;
        }
        let p = &zero_raw[1..];
        for i in 0..8 {
            self.vga[i].preoff = u16::from_le_bytes([p[2 * i], p[2 * i + 1]]);
        }
        self.vpos_trans = u16::from_le_bytes([p[18], p[19]]);
        self.comb_comp = p[20] as i8 as i16;
        self.digi_fgain = u16::from_le_bytes([p[21], p[22]]);
        for k in 0..4 {
            if 23 + k < p.len() {
                self.cali_fgain[k] = adc_code2fgain(p[23 + k]);
            }
            if 27 + k < p.len() {
                self.cali_comb_fgain[k] = adc_code2fgain(p[27 + k]);
            }
        }

        let expected_vga_addr = dst_addr.wrapping_add(CMD_ZERO_INFO_LEN as u8);
        if vga_raw[0] == expected_vga_addr {
            for i in 0..8 {
                let raw_gain = u16::from_le_bytes([vga_raw[1 + 2 * i], vga_raw[2 + 2 * i]]);
                self.vga[i].vgain = (raw_gain as u64) << 8;
            }
        }
        self.loaded_from_flash = true;
        true
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

// --- Exact `dso_cmd_gen` encodings from `dscope.c` ---

pub fn cmd_coupling_en(ch_idx: u8, ch0_en: bool, ch1_en: bool, coupling: &str) -> u64 {
    let en_cnt = (ch0_en as u8) + (ch1_en as u8);
    let mut cmd: u64 = if en_cnt == 2 {
        0x0E00
    } else if en_cnt == 1 {
        if ch0_en {
            0x1600
        } else {
            0x1A00
        }
    } else {
        return 0;
    };
    cmd += (ch_idx as u64) << 7;
    if !coupling.eq_ignore_ascii_case("AC") {
        cmd += 0x0100; // DC coupling
    }
    cmd
}

pub fn cmd_vdiv(ch_idx: u8, vdiv_mv: u32, single_ch: bool, cal: &ChannelCalibration) -> u64 {
    let entry = cal.find_vga(vdiv_mv);
    let mut vgain = entry.vgain;
    if single_ch && cal.comb_comp != 0 {
        vgain = vgain.wrapping_add(((cal.comb_comp as i64) << 8) as u64);
    }
    0x08 + ((ch_idx as u64) << 7) + vgain
}

pub fn cmd_offset(
    ch_idx: u8,
    vdiv_mv: u32,
    offset_div: f32,
    single_ch: bool,
    cal: &ChannelCalibration,
) -> u64 {
    let raw_off = (128.0 - (offset_div as f64) * (255.0 / DSO_VDIVS_PER_SCREEN))
        .round()
        .clamp(REF_MIN as f64, REF_MAX as f64) as u64;

    let comb_comp_term = if single_ch && cal.comb_comp != 0 {
        let denom = 10.0f64.powf(24.0 * (cal.comb_comp as f64) / 20.0 / 4096.0) - 1.0;
        if denom.abs() > 1e-6 {
            let comb_off = 0.57 / denom;
            (raw_off as f64 - 128.0) / comb_off
        } else {
            0.0
        }
    } else {
        0.0
    };

    let pwm_off = (((raw_off as f64) + comb_comp_term) / 255.0 * (cal.vpos_trans as f64))
        .max(0.0) as u64;
    let preoff = cal.find_vga(vdiv_mv).preoff as u64;
    let offset_word = (raw_off << 32) + pwm_off + preoff;
    0x10 + ((ch_idx as u64) << 7) + (offset_word << 8)
}

pub fn cmd_samplerate(sample_rate_hz: u64, en_ch_num: u64) -> u64 {
    let ch = en_ch_num.max(1);
    let rate = sample_rate_hz.max(10_000);
    let divider = ((MAX_DSO_SAMPLERATE_HZ as f64) / (rate as f64) / (ch as f64))
        .ceil()
        .max(1.0) as u64;
    0x18 + (divider << 8)
}

pub fn cmd_horiz_triggerpos(trigger_hpos: u32) -> u64 {
    0x20 + ((trigger_hpos as u64) << 8)
}

pub fn cmd_trigger_slope(slope: &str) -> u64 {
    let code: u64 = if slope.eq_ignore_ascii_case("falling") {
        1
    } else {
        0
    };
    0x28 + (code << 8)
}

pub fn cmd_trigger_source(mode: &str, source_ch: u8) -> u64 {
    let code: u64 = if mode.eq_ignore_ascii_case("auto") {
        0
    } else if source_ch == 0 {
        1
    } else {
        2
    };
    0x30 + (code << 8)
}

pub fn cmd_trigger_value(ch0_trig: u8, ch1_trig: u8) -> u64 {
    0x38 + ((ch0_trig as u64) << 8) + ((ch1_trig as u64) << 16)
}

pub fn cmd_trigger_margin(margin: u8) -> u64 {
    0x40 + ((margin as u64) << 8)
}

pub fn cmd_trigger_holdoff(holdoff: u64) -> u64 {
    0x58 + (holdoff << 8)
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct DsoTrailerStatus {
    pub pkt_id: u16,
    pub vlen: u32,
    pub stream_mode: bool,
    pub trig_offset: u8,
    pub hw_offset: [u8; 2],
}

impl DsoTrailerStatus {
    pub fn parse(trailer: &[u8]) -> Option<Self> {
        if trailer.len() < 170 {
            return None;
        }
        let pkt_id = u16::from_le_bytes([trailer[0], trailer[1]]);
        if pkt_id != DSO_PKTID {
            return None;
        }
        let w2 = u32::from_le_bytes([trailer[4], trailer[5], trailer[6], trailer[7]]);
        let vlen = w2 & 0x0FFF_FFFF;
        let stream_mode = (w2 & 0x8000_0000) != 0;
        let trig_offset = trailer[11] & 0x07;
        let hw_offset = [trailer[102], trailer[166]];
        Some(Self {
            pkt_id,
            vlen,
            stream_mode,
            trig_offset,
            hw_offset,
        })
    }
}

/// Hardware driver for **DreamSourceLab DSCope U3P100** (`2A0E:002B`).
/// Supports both USB 3.0 (SuperSpeed) and USB 2.0 (HighSpeed) fallback.
pub struct DsScopeU3P100<T: UsbTransport> {
    proto: DslProtocol<T>,
    pub init_info: FpgaInitInfo,
    pub cal: [ChannelCalibration; 2],
}

impl<T: UsbTransport> DsScopeU3P100<T> {
    pub fn open(transport: T, firmware: &FirmwareStore) -> Result<Self, String> {
        let bitstream = firmware.load_verified_bitstream(DeviceKind::ScopeU3P100)?;
        let proto = DslProtocol::new(transport);
        Self::open_with_protocol(proto, &bitstream)
    }

    pub fn open_with_protocol(proto: DslProtocol<T>, bitstream: &[u8]) -> Result<Self, String> {
        let init_info = proto.ensure_fpga_ready(bitstream)?;

        let mut cal = [ChannelCalibration::default(), ChannelCalibration::default()];
        for ch in 0..2u8 {
            let zero_addr = (ch as u16) * DSO_ZERO_PAGE;
            let vga_addr = zero_addr + 1;
            if let (Ok(zraw), Ok(vraw)) = (
                proto.rd_nvm(zero_addr, CMD_ZERO_INFO_LEN as u8),
                proto.rd_nvm(vga_addr, CMD_VGA_INFO_LEN as u8),
            ) {
                cal[ch as usize].parse_flash_pages(ch, &zraw, &vraw);
            }
        }

        if !init_info.was_already_configured {
            proto.config_adc(ADC_INIT_FIX)?;
            proto.config_adc(ADC_CLK_INIT_1G)?;
            proto.config_adc(ADC_POWER_DOWN)?;
        }

        let drv = Self {
            proto,
            init_info,
            cal,
        };
        drv.sync_frontend(&ScopeConfig::default())?;
        Ok(drv)
    }

    pub fn sync_frontend(&self, cfg: &ScopeConfig) -> Result<(), String> {
        let ch0_en = cfg.channels[0].enabled;
        let ch1_en = cfg.channels[1].enabled;
        let en_cnt = ((ch0_en as u64) + (ch1_en as u64)).max(1);
        let single_ch = en_cnt == 1;

        self.proto.wr_dso(CMD_DSO_SYNC)?;

        self.proto.ctl_wr(
            DslCtl::DsoEn0,
            0,
            &[if ch0_en { BM_CH_CH0 } else { !BM_CH_CH0 }],
        )?;
        self.proto.ctl_wr(
            DslCtl::DsoEn1,
            0,
            &[if ch1_en { BM_CH_CH1 } else { !BM_CH_CH1 }],
        )?;

        for ch in 0..2u8 {
            let ch_cfg = &cfg.channels[ch as usize];
            let cal = &self.cal[ch as usize];
            self.proto
                .wr_dso(cmd_coupling_en(ch, ch0_en, ch1_en, &ch_cfg.coupling))?;
            self.proto
                .wr_dso(cmd_vdiv(ch, ch_cfg.vdiv_mv, single_ch, cal))?;
            self.proto.wr_dso(cmd_offset(
                ch,
                ch_cfg.vdiv_mv,
                ch_cfg.offset_div,
                single_ch,
                cal,
            ))?;
        }

        let sample_rate = effective_scope_samplerate(cfg, en_cnt);
        let samples_per_ch = desired_scope_samples(cfg, sample_rate);
        let trig_hpos = (samples_per_ch / 2) as u32;

        self.proto.wr_dso(cmd_samplerate(sample_rate, en_cnt))?;
        self.proto.wr_dso(cmd_horiz_triggerpos(trig_hpos))?;
        self.proto.wr_dso(cmd_trigger_holdoff(0))?;
        self.proto.wr_dso(cmd_trigger_slope(&cfg.trigger.slope))?;
        self.proto
            .wr_dso(cmd_trigger_source(&cfg.trigger.mode, cfg.trigger.source))?;

        let trig_u8 = |ch_idx: usize| -> u8 {
            let ch_cfg = &cfg.channels[ch_idx];
            let off = 128.0
                - ((cfg.trigger.level_mv as f64) / (ch_cfg.vdiv_mv.max(10) as f64)
                    + (ch_cfg.offset_div as f64))
                    * (255.0 / DSO_VDIVS_PER_SCREEN);
            off.round().clamp(1.0, 254.0) as u8
        };
        self.proto
            .wr_dso(cmd_trigger_value(trig_u8(0), trig_u8(1)))?;
        self.proto.wr_dso(cmd_trigger_margin(8))?;
        Ok(())
    }

    fn configure_hmcad1511(&self, ch0_en: bool, ch1_en: bool) -> Result<(), String> {
        let dual = ch0_en && ch1_en;
        if dual {
            self.proto.config_adc(ADC_DUAL_CH03)?;
            for ch in 0..2usize {
                let g = self.cal[ch].cali_fgain;
                self.proto.config_adc_fgain((ch * 2) as u8, g[0], g[1])?;
                self.proto.config_adc_fgain((ch * 2 + 1) as u8, g[2], g[3])?;
            }
        } else if ch1_en && !ch0_en {
            self.proto.config_adc(ADC_SINGLE_CH3)?;
            for ch in 0..2usize {
                let g = self.cal[ch].cali_comb_fgain;
                self.proto.config_adc_fgain((ch * 2) as u8, g[0], g[1])?;
                self.proto.config_adc_fgain((ch * 2 + 1) as u8, g[2], g[3])?;
            }
        } else {
            self.proto.config_adc(ADC_SINGLE_CH0)?;
            for ch in 0..2usize {
                let g = self.cal[ch].cali_comb_fgain;
                self.proto.config_adc_fgain((ch * 2) as u8, g[0], g[1])?;
                self.proto.config_adc_fgain((ch * 2 + 1) as u8, g[2], g[3])?;
            }
        }

        self.proto
            .wr_reg(ADCC_ADDR + 3, (self.cal[0].digi_fgain & 0xFF) as u8)?;
        self.proto
            .wr_reg(ADCC_ADDR + 4, (self.cal[0].digi_fgain >> 8) as u8)?;
        self.proto
            .wr_reg(ADCC_ADDR + 5, (self.cal[1].digi_fgain & 0xFF) as u8)?;
        self.proto
            .wr_reg(ADCC_ADDR + 6, (self.cal[1].digi_fgain >> 8) as u8)?;
        Ok(())
    }

    pub fn build_setting(&self, cfg: &ScopeConfig) -> (DslSetting, u64, u64, usize) {
        let ch0_en = cfg.channels[0].enabled || !cfg.channels[1].enabled;
        let ch1_en = cfg.channels[1].enabled;
        let en_cnt = (ch0_en as u64) + (ch1_en as u64);
        let sample_rate = effective_scope_samplerate(cfg, en_cnt);
        let limit_samples = desired_scope_samples(cfg, sample_rate);
        let actual_samples = ((limit_samples + SAMPLES_ALIGN) & !SAMPLES_ALIGN).max(1024);

        let divider = ((MAX_DSO_SAMPLERATE_HZ as f64) / (sample_rate as f64) / (en_cnt as f64))
            .ceil()
            .max(1.0) as u32;

        let cnt = (actual_samples / (2 / en_cnt)) >> 4;
        let dso_cnt = limit_samples / (2 / en_cnt);

        let mut setting = DslSetting::default();
        setting.mode = 1 << DSO_MODE_BIT;
        setting.div_l = (divider & 0xFFFF) as u16;
        setting.div_h = (divider >> 16) as u16;
        setting.cnt_l = (cnt & 0xFFFF) as u16;
        setting.cnt_h = (cnt >> 16) as u16;
        setting.dso_cnt_l = (dso_cnt & 0xFFFF) as u16;
        setting.dso_cnt_h = (dso_cnt >> 16) as u16;
        setting.trig_glb = ((en_cnt as u16) & 0x1F) << 8;
        setting.ch_en_l = (ch0_en as u16) | ((ch1_en as u16) << 1);
        setting.fgain = self.cal[0].digi_fgain;

        let align = if self.proto.link_speed() == UsbSpeed::SuperSpeed {
            1024usize
        } else {
            512usize
        };
        let raw_len = (actual_samples as usize) * (en_cnt as usize) + DSL_U3_HEADER_SIZE;
        let xfer_len = (raw_len + align - 1) & !(align - 1);

        (setting, sample_rate, actual_samples, xfer_len)
    }

    pub fn capture_frame(
        &mut self,
        device_id: &str,
        seq: u64,
        cfg: &ScopeConfig,
    ) -> Result<ScopeFrame, String> {
        let ch0_en = cfg.channels[0].enabled || !cfg.channels[1].enabled;
        let ch1_en = cfg.channels[1].enabled;

        self.proto.ctl_wr(DslCtl::Stop, 0, &[])?;
        self.configure_hmcad1511(ch0_en, ch1_en)?;

        let (setting, sample_rate, actual_samples, xfer_len) = self.build_setting(cfg);
        self.proto.arm_fpga(&setting)?;
        self.sync_frontend(cfg)?;
        self.proto.start_capture()?;

        let _hdr = self
            .proto
            .read_trigger_header(Duration::from_millis(2000))?;
        let raw = self
            .proto
            .bulk_in_data(xfer_len, Duration::from_millis(2000))?;

        let _ = self.proto.stop_capture(false);

        Ok(unpack_dso_frame(
            &raw,
            device_id,
            seq,
            cfg,
            sample_rate,
            actual_samples as usize,
        ))
    }

    pub fn stop(&self) {
        let _ = self.proto.stop_capture(true);
    }
}

const DSCOPE_VALID_RATES: &[u64] = &[
    10_000,
    20_000,
    40_000,
    50_000,
    100_000,
    200_000,
    400_000,
    500_000,
    1_000_000,
    2_000_000,
    4_000_000,
    5_000_000,
    10_000_000,
    20_000_000,
    25_000_000,
    50_000_000,
    100_000_000,
    125_000_000,
    250_000_000,
    500_000_000,
    1_000_000_000,
];

fn effective_scope_samplerate(cfg: &ScopeConfig, en_ch_num: u64) -> u64 {
    let max_rate = MAX_DSO_SAMPLERATE_HZ / en_ch_num.max(1);
    let total_s = (cfg.timebase_ns.max(100) as f64) * 10.0 * 1e-9;
    // Pick the highest valid hardware sample rate that fits the full 10-div timebase within ~32k samples
    let mut chosen = DSCOPE_VALID_RATES[0];
    for &rate in DSCOPE_VALID_RATES {
        if rate > max_rate {
            break;
        }
        if total_s * (rate as f64) <= 32_768.0 {
            chosen = rate;
        }
    }
    chosen
}

fn desired_scope_samples(cfg: &ScopeConfig, sample_rate_hz: u64) -> u64 {
    let total_ns = cfg.timebase_ns.saturating_mul(10);
    let wanted = ((total_ns as f64) * 1e-9 * (sample_rate_hz as f64)).ceil() as u64;
    wanted.clamp(2048, 32_768)
}

/// Unpacks raw interleaved 8-bit DSCope U3P100 samples + optional `0xA500` trailer
/// into a 600-bucket min/max decimated `ScopeFrame` with real measurements.
pub fn unpack_dso_frame(
    raw: &[u8],
    device_id: &str,
    seq: u64,
    cfg: &ScopeConfig,
    sample_rate_hz: u64,
    actual_samples: usize,
) -> ScopeFrame {
    let active_channels: Vec<u8> = [0u8, 1u8]
        .into_iter()
        .filter(|&c| cfg.channels[c as usize].enabled)
        .collect();
    let active = if active_channels.is_empty() {
        vec![0u8]
    } else {
        active_channels
    };
    let ch_cnt = active.len();

    let trailer_off = actual_samples * ch_cnt;
    let trailer = if raw.len() >= trailer_off + 170 {
        DsoTrailerStatus::parse(&raw[trailer_off..])
    } else {
        None
    };

    let start_byte = trailer
        .map(|t| (t.trig_offset as usize) * 2)
        .unwrap_or(0)
        .min(raw.len());
    let data_end = trailer_off.min(raw.len());
    let sample_bytes = if data_end > start_byte {
        &raw[start_byte..data_end]
    } else {
        &[]
    };
    let total_raw_samples = sample_bytes.len() / ch_cnt;
    let window_samples = (((cfg.timebase_ns.max(100) as f64) * 10.0 * 1e-9 * (sample_rate_hz as f64))
        .round() as usize)
        .max(1);
    let total_samples = total_raw_samples.min(window_samples);
    let buckets: usize = 600;

    let mut traces = Vec::with_capacity(ch_cnt);

    for (pos, &ch) in active.iter().enumerate() {
        let ch_cfg = &cfg.channels[ch as usize];
        let vdiv_mv = ch_cfg.vdiv_mv.max(10) as f64;
        let hw_zero = trailer
            .map(|t| t.hw_offset[ch as usize] as f64)
            .filter(|&z| (10.0..=245.0).contains(&z))
            .unwrap_or(128.0);
        let mv_per_code = (vdiv_mv * DSO_VDIVS_PER_SCREEN) / 255.0;

        let mut min_mv = Vec::with_capacity(buckets);
        let mut max_mv = Vec::with_capacity(buckets);
        let mut gmin = f32::INFINITY;
        let mut gmax = f32::NEG_INFINITY;
        let mut sum_sq = 0.0f64;

        // First pass: min/max/rms and midpoint for accurate frequency estimation even with DC offset
        let mut samples_mv = Vec::with_capacity(total_samples);
        for s in 0..total_samples {
            let code = sample_bytes[s * ch_cnt + pos] as f64;
            let mv = ((hw_zero - code) * mv_per_code) as f32;
            gmin = gmin.min(mv);
            gmax = gmax.max(mv);
            sum_sq += (mv as f64) * (mv as f64);
            samples_mv.push(mv);
        }

        let midpoint = if gmin.is_finite() && gmax.is_finite() {
            (gmin + gmax) * 0.5
        } else {
            0.0
        };
        let hyst = ((gmax - gmin) * 0.1).max(20.0);
        let mut crossings: usize = 0;
        let mut state_high = false;

        if total_samples > 0 {
            for (s, &mv) in samples_mv.iter().enumerate() {
                if !state_high && mv > midpoint + hyst {
                    if s > 0 {
                        crossings += 1;
                    }
                    state_high = true;
                } else if state_high && mv < midpoint - hyst {
                    state_high = false;
                }
            }

            for b in 0..buckets {
                let s0 = (b * total_samples) / buckets;
                let s1 = (((b + 1) * total_samples) / buckets)
                    .max(s0 + 1)
                    .min(total_samples);
                let mut bmin = f32::INFINITY;
                let mut bmax = f32::NEG_INFINITY;
                for &mv in &samples_mv[s0..s1] {
                    bmin = bmin.min(mv);
                    bmax = bmax.max(mv);
                }
                min_mv.push(bmin);
                max_mv.push(bmax);
            }
        }

        let vrms_mv = if total_samples > 0 {
            (sum_sq / (total_samples as f64)).sqrt() as f32
        } else {
            0.0
        };
        let vpp_mv = if gmin.is_finite() && gmax.is_finite() {
            (gmax - gmin).max(0.0)
        } else {
            0.0
        };
        let duration_s = (total_samples as f64) / (sample_rate_hz.max(1) as f64);
        let freq_hz = if duration_s > 0.0 && crossings > 0 {
            ((crossings as f64) / duration_s) as f32
        } else {
            0.0
        };

        let fft = compute_scope_fft(&samples_mv, sample_rate_hz, duration_s);

        traces.push(ScopeTraceFrame {
            channel: ch,
            min_mv,
            max_mv,
            measurements: ScopeMeasurements {
                vpp_mv,
                vrms_mv,
                vmin_mv: if gmin.is_finite() { gmin } else { 0.0 },
                vmax_mv: if gmax.is_finite() { gmax } else { 0.0 },
                freq_hz,
            },
            fft,
        });
    }

    ScopeFrame {
        device_id: device_id.to_string(),
        sequence: seq,
        timestamp_ms: now_ms(),
        sample_rate_hz,
        timebase_ns: cfg.timebase_ns,
        buckets,
        trigger_bucket: buckets / 2,
        traces,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usb::protocol::tests::MockTransport;
    use crate::usb::protocol::{
        BM_FPGA_DONE, BM_GPIF_DONE, BM_SYS_CLR, DSL_HDL_VERSION, TRIG_CHECKID,
    };

    #[test]
    fn dso_cmd_gen_matches_dscope_c() {
        let cal = ChannelCalibration::default();
        assert_eq!(cmd_coupling_en(0, true, true, "DC"), 0x0F00);
        assert_eq!(cmd_coupling_en(1, true, true, "AC"), 0x0E80);
        assert_eq!(cmd_vdiv(0, 1000, false, &cal), 0x69D08);
        assert_eq!(cmd_samplerate(500_000_000, 2), 0x0118);
    }

    #[test]
    fn unpack_dso_frame_parses_trailer_and_measurements() {
        let cfg = ScopeConfig::default();
        let actual_samples = 1024usize;
        let mut raw = vec![0u8; actual_samples * 2 + DSL_U3_HEADER_SIZE];

        for i in 0..actual_samples {
            raw[i * 2] = if (i / 64) % 2 == 0 { 115 } else { 141 };
            raw[i * 2 + 1] = 128;
        }
        let t_off = actual_samples * 2;
        raw[t_off..t_off + 2].copy_from_slice(&DSO_PKTID.to_le_bytes());
        raw[t_off + 4..t_off + 8].copy_from_slice(&(actual_samples as u32).to_le_bytes());
        raw[t_off + 102] = 128;
        raw[t_off + 166] = 128;

        let frame = unpack_dso_frame(&raw, "usb-u3p100", 1, &cfg, 500_000_000, actual_samples);
        assert_eq!(frame.traces.len(), 2);
        assert_eq!(frame.traces[0].min_mv.len(), 600);
        assert!((frame.traces[0].measurements.vpp_mv - 1019.6).abs() < 15.0);
        assert!(frame.traces[1].measurements.vpp_mv < 1.0);
    }

    #[test]
    fn dscope_mock_capture_end_to_end() {
        let mock = MockTransport::new(UsbSpeed::SuperSpeed);
        mock.push_ctl_in(vec![2, 0]); // FW 2.0
        mock.push_ctl_in(vec![BM_FPGA_DONE]); // FPGA already configured
        mock.push_ctl_in(vec![0, 0, 0, 0, DSL_HDL_VERSION]); // HDL 0x0E
        // Flash NVM reads for ch0 and ch1 (blank -> fallback to defaults)
        mock.push_ctl_in(vec![0xFF; CMD_ZERO_INFO_LEN]);
        mock.push_ctl_in(vec![0xFF; CMD_VGA_INFO_LEN]);
        mock.push_ctl_in(vec![0xFF; CMD_ZERO_INFO_LEN]);
        mock.push_ctl_in(vec![0xFF; CMD_VGA_INFO_LEN]);
        // arm_fpga polls SYS_CLR & GPIF_DONE, stop reads HW_STATUS
        mock.push_ctl_in(vec![BM_SYS_CLR]);
        mock.push_ctl_in(vec![BM_GPIF_DONE]);
        mock.push_ctl_in(vec![0x00]);

        let mut trig = vec![0u8; DSL_U3_HEADER_SIZE];
        trig[0..4].copy_from_slice(&TRIG_CHECKID.to_le_bytes());
        mock.push_bulk_in(trig);

        let samples = 2048usize;
        let mut raw = vec![128u8; samples * 2 + DSL_U3_HEADER_SIZE];
        for i in 0..samples {
            raw[i * 2] = if (i / 32) % 2 == 0 { 108 } else { 148 };
        }
        let t_off = samples * 2;
        raw[t_off..t_off + 2].copy_from_slice(&DSO_PKTID.to_le_bytes());
        raw[t_off + 4..t_off + 8].copy_from_slice(&(samples as u32).to_le_bytes());
        raw[t_off + 102] = 128;
        raw[t_off + 166] = 128;
        mock.push_bulk_in(raw);

        let proto = DslProtocol::with_rd_delay(mock, Duration::ZERO);
        let mut drv = DsScopeU3P100::open_with_protocol(proto, &[0xBB; 64]).expect("open");
        let cfg = ScopeConfig {
            timebase_ns: 400,
            ..ScopeConfig::default()
        };
        let frame = drv.capture_frame("usb-u3p100", 1, &cfg).expect("capture");
        assert_eq!(frame.traces.len(), 2);
        assert!(frame.traces[0].measurements.vpp_mv > 1400.0);
        assert!(frame.traces[0].fft.is_some());
    }

    #[test]
    fn dscope_parses_non_blank_flash_nvm_calibration() {
        let mut zero_raw = vec![0u8; CMD_ZERO_INFO_LEN];
        let mut vga_raw = vec![0u8; CMD_VGA_INFO_LEN];
        let ch0_addr = ZERO_BASE_ADDR;
        zero_raw[0] = ch0_addr;
        // preoff[0] = 0x0123
        zero_raw[1..3].copy_from_slice(&0x0123u16.to_le_bytes());
        // vpos_trans at p[18..20] -> zero_raw[19..21]
        zero_raw[19..21].copy_from_slice(&3510u16.to_le_bytes());
        // comb_comp at p[20] -> zero_raw[21] (-12 signed)
        zero_raw[21] = (-12i8) as u8;
        // digi_fgain at p[21..23] -> zero_raw[22..24]
        zero_raw[22..24].copy_from_slice(&0x0042u16.to_le_bytes());

        vga_raw[0] = ch0_addr.wrapping_add(CMD_ZERO_INFO_LEN as u8);
        // vga[6] (1000 mV/div) raw_gain = 0x06A5 -> shifted << 8 = 0x6A500
        vga_raw[1 + 12..1 + 14].copy_from_slice(&0x06A5u16.to_le_bytes());

        let mut cal = ChannelCalibration::default();
        assert!(cal.parse_flash_pages(0, &zero_raw, &vga_raw));
        assert!(cal.loaded_from_flash);
        assert_eq!(cal.vga[0].preoff, 0x0123);
        assert_eq!(cal.vpos_trans, 3510);
        assert_eq!(cal.comb_comp, -12);
        assert_eq!(cal.digi_fgain, 0x0042);
        assert_eq!(cal.find_vga(1000).vgain, 0x6A500);
    }

    #[test]
    fn dscope_auto_scales_samplerate_and_supports_single_channel_1gs() {
        let mut cfg = ScopeConfig::default();

        // Slow timebase (500 us/div = 5 ms window): scales down to 5 MSa/s (25k samples)
        cfg.timebase_ns = 500_000;
        assert_eq!(effective_scope_samplerate(&cfg, 2), 5_000_000);

        // Very slow timebase (10 ms/div = 100 ms window): scales down to 200 kSa/s
        cfg.timebase_ns = 10_000_000;
        assert_eq!(effective_scope_samplerate(&cfg, 2), 200_000);

        // Fast timebase (200 ns/div = 2 us window): 500 MSa/s dual-ch, 1 GSa/s single-ch!
        cfg.timebase_ns = 200;
        assert_eq!(effective_scope_samplerate(&cfg, 2), 500_000_000);
        assert_eq!(effective_scope_samplerate(&cfg, 1), 1_000_000_000);
    }
}
