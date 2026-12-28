use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::firmware::FirmwareStore;
use crate::model::{
    DeviceKind, LogicCaptureMode, LogicConfig, LogicFrame, LogicLaneFrame, UsbSpeed,
};
use crate::usb::protocol::{
    DslCtl, DslProtocol, DslSetting, FpgaInitInfo, ADC_CLK_INIT_500M, HALF_MODE_BIT,
    QUAR_MODE_BIT, SLOW_ACQ_BIT, STREAM_MODE_BIT, TRIG_EN_BIT, VTH_ADDR,
};
use crate::usb::UsbTransport;

const HW_MAX_SAMPLERATE_HZ: u64 = 500_000_000;
const HALF_SAMPLERATE_HZ: u64 = 500_000_000;
const QUAR_SAMPLERATE_HZ: u64 = 1_000_000_000;
const PRE_DIV: u32 = 5;
const SAMPLES_ALIGN: u64 = 1023;
const ATOMIC_SAMPLES: u64 = 64;
const ATOMIC_SIZE: u64 = 8;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Converts a desired logic threshold voltage (V) into the U3Pro16 DAC byte (`VTH_ADDR`).
/// Matches `dslogic.c` for devices without `CAPS_FEATURE_MAX25_VTH`.
pub fn vth_to_dac(vth_volts: f32) -> u8 {
    ((vth_volts as f64 / 3.3) * (1.5 / 2.5) * 255.0)
        .round()
        .clamp(0.0, 255.0) as u8
}

/// Computes `(div_l, div_h)` register values for the DSLogic U3Pro16 (500 MHz base, pre_div = 5).
pub fn compute_logic_divider(sample_rate_hz: u64) -> (u16, u16) {
    let rate = sample_rate_hz.max(10_000);
    let raw_div = ((HW_MAX_SAMPLERATE_HZ as f64) / (rate as f64)).ceil() as u32;
    let raw_div = raw_div.max(1);

    let pre_field = if raw_div >= PRE_DIV {
        PRE_DIV - 1
    } else {
        raw_div - 1
    };
    let post_div = ((raw_div as f64) / (PRE_DIV as f64)).ceil() as u32;
    let div_l = (post_div & 0xFFFF) as u16;
    let div_h = ((pre_field << 8) + (post_div >> 16)) as u16;
    (div_l, div_h)
}

/// Hardware driver for **DreamSourceLab DSLogic U3Pro16** (`2A0E:002A`).
/// Supports both USB 3.0 (SuperSpeed) and USB 2.0 (HighSpeed) fallback.
pub struct DsLogicU3Pro16<T: UsbTransport> {
    proto: DslProtocol<T>,
    pub init_info: FpgaInitInfo,
    last_vth: f32,
}

impl<T: UsbTransport> DsLogicU3Pro16<T> {
    pub fn open(transport: T, firmware: &FirmwareStore) -> Result<Self, String> {
        let bitstream = firmware.load_verified_bitstream(DeviceKind::LogicU3Pro16)?;
        let proto = DslProtocol::new(transport);
        Self::open_with_protocol(proto, &bitstream)
    }

    pub fn open_with_protocol(proto: DslProtocol<T>, bitstream: &[u8]) -> Result<Self, String> {
        let init_info = proto.ensure_fpga_ready(bitstream)?;

        // Set default 1.65V threshold and initialize ADF4360-7 500 MHz PLL
        let default_vth = 1.65f32;
        proto.wr_reg(VTH_ADDR, vth_to_dac(default_vth))?;
        proto.config_adc(ADC_CLK_INIT_500M)?;

        Ok(Self {
            proto,
            init_info,
            last_vth: default_vth,
        })
    }

    pub fn set_vth(&mut self, vth_volts: f32) -> Result<(), String> {
        if (self.last_vth - vth_volts).abs() > 0.005 {
            self.proto.wr_reg(VTH_ADDR, vth_to_dac(vth_volts))?;
            self.last_vth = vth_volts;
        }
        Ok(())
    }

    pub fn build_setting(&self, cfg: &LogicConfig) -> (DslSetting, u64, u64, usize) {
        let enabled_mask = if cfg.enabled_channels == 0 {
            0x0001
        } else {
            cfg.enabled_channels
        };
        let ch_num = enabled_mask.count_ones() as u64;
        let is_stream = cfg.mode == LogicCaptureMode::Stream;

        // Clamp sample rate to hardware limits for negotiated USB speed
        let max_rate = match (is_stream, self.proto.link_speed()) {
            (false, _) => {
                if ch_num <= 8 {
                    1_000_000_000
                } else {
                    500_000_000
                }
            }
            (true, UsbSpeed::SuperSpeed) => match ch_num {
                0..=3 => 1_000_000_000,
                4..=6 => 500_000_000,
                7..=12 => 250_000_000,
                _ => 125_000_000,
            },
            (true, _) => match ch_num {
                0..=3 => 100_000_000,
                4..=6 => 50_000_000,
                7..=12 => 25_000_000,
                _ => 20_000_000,
            },
        };
        let sample_rate = cfg.sample_rate_hz.clamp(100_000, max_rate);
        let actual_samples = ((cfg.sample_limit.clamp(1024, 1_048_576) + SAMPLES_ALIGN)
            & !SAMPLES_ALIGN)
            .max(1024);
        let actual_bytes = ((actual_samples / ATOMIC_SAMPLES) * ch_num * ATOMIC_SIZE) as usize;

        let bytes_per_ms = ((sample_rate as f64 / 1000.0) * (ch_num as f64) / 8.0).ceil() as u64;

        let mut mode: u16 = 0;
        let trig_active = cfg
            .trigger_channel
            .map(|ch| ch < 16 && (enabled_mask & (1u16 << ch)) != 0)
            .unwrap_or(false);
        if trig_active {
            mode |= 1 << TRIG_EN_BIT;
        }
        if sample_rate == HALF_SAMPLERATE_HZ {
            mode |= 1 << HALF_MODE_BIT;
        }
        if sample_rate == QUAR_SAMPLERATE_HZ {
            mode |= 1 << QUAR_MODE_BIT;
        }
        if bytes_per_ms < 1024 {
            mode |= 1 << SLOW_ACQ_BIT;
        }
        if is_stream {
            mode |= 1 << STREAM_MODE_BIT;
        }

        let (div_l, div_h) = compute_logic_divider(sample_rate);
        let cnt = actual_samples >> 4;
        let tpos = (actual_samples / 10).max(ATOMIC_SAMPLES) as u32 & 0xFFFF_FFC0;

        let mut setting = DslSetting::default();
        setting.mode = mode;
        setting.div_l = div_l;
        setting.div_h = div_h;
        setting.cnt_l = (cnt & 0xFFFF) as u16;
        setting.cnt_h = (cnt >> 16) as u16;
        setting.dso_cnt_l = (actual_samples & 0xFFFF) as u16;
        setting.dso_cnt_h = (actual_samples >> 16) as u16;
        setting.tpos_l = (tpos & 0xFFFF) as u16;
        setting.tpos_h = (tpos >> 16) as u16;
        setting.trig_glb = ((ch_num as u16) & 0x1F) << 8;
        setting.ch_en_l = enabled_mask;

        // Hardware single-stage edge trigger (matches trigger.c ds_trigger_get_mask0/value0/edge0)
        if let Some(ch) = cfg.trigger_channel.filter(|_| trig_active) {
            let bit = 1u16 << ch;
            let (mut mask0, mut value0, mut edge0) = match cfg.trigger_edge.as_str() {
                "falling" => (!bit, 0u16, bit),
                "either" => (0xFFFFu16, 0u16, bit),
                _ => (!bit, bit, bit), // rising
            };
            // In 1 GHz (QUAR_MODE_BIT) with ADF4360, trigger bits mirror across low/high byte
            if (mode & (1 << QUAR_MODE_BIT)) != 0 {
                mask0 = (mask0 & 0x00FF) | ((mask0 & 0x00FF) << 8);
                value0 = (value0 & 0x00FF) | ((value0 & 0x00FF) << 8);
                edge0 = (edge0 & 0x00FF) | ((edge0 & 0x00FF) << 8);
            }
            setting.trig_mask0[0] = mask0;
            setting.trig_value0[0] = value0;
            setting.trig_edge0[0] = edge0;
        }

        (setting, sample_rate, actual_samples, actual_bytes)
    }

    pub fn capture_frame(
        &mut self,
        device_id: &str,
        seq: u64,
        cfg: &LogicConfig,
    ) -> Result<LogicFrame, String> {
        self.set_vth(cfg.threshold_v)?;

        // Stop any previous GPIF transfer before re-arming
        self.proto.ctl_wr(DslCtl::Stop, 0, &[])?;

        let (setting, sample_rate, actual_samples, expected_bytes) = self.build_setting(cfg);
        let enabled_mask = setting.ch_en_l;
        self.proto.arm_fpga(&setting)?;
        self.proto.start_capture()?;

        // Read 1024-byte trigger position header first (cleanly stop FPGA on trigger wait timeout)
        let hdr = match self.proto.read_trigger_header(Duration::from_millis(2500)) {
            Ok(h) => h,
            Err(err) => {
                let _ = self.proto.stop_capture(false);
                return Err(err);
            }
        };

        let mut collected = Vec::with_capacity(expected_bytes);
        let chunk_align = if self.proto.link_speed() == UsbSpeed::SuperSpeed {
            1024usize
        } else {
            512usize
        };
        let chunk_size = (expected_bytes.min(262_144) + chunk_align - 1) & !(chunk_align - 1);

        while collected.len() < expected_bytes {
            let need = expected_bytes - collected.len();
            let req_len = (need.min(chunk_size) + chunk_align - 1) & !(chunk_align - 1);
            let chunk = self
                .proto
                .bulk_in_data(req_len, Duration::from_millis(2000))?;
            if chunk.is_empty() {
                break;
            }
            let take = chunk.len().min(need);
            collected.extend_from_slice(&chunk[..take]);
        }

        let _ = self.proto.stop_capture(false);

        Ok(unpack_la_cross_data(
            &collected,
            enabled_mask,
            actual_samples as u32,
            device_id,
            seq,
            sample_rate,
            hdr.real_pos.min(actual_samples as u32),
        ))
    }

    pub fn stop(&self) {
        let _ = self.proto.stop_capture(false);
    }
}

/// Unpacks DreamSourceLab `LA_CROSS_DATA` interleaved 64-bit channel words
/// into resolution-independent edge transition lists (`LogicFrame`).
///
/// Format verified against `DSView/pv/data/logicsnapshot.cpp`:
/// For `C` enabled channels, each group of `C * 8` bytes holds 64 samples
/// for enabled channel 0 (`u64` LE), followed by 64 samples for channel 1, ...,
/// up to channel `C - 1`.
pub fn unpack_la_cross_data(
    raw: &[u8],
    enabled_mask: u16,
    max_samples: u32,
    device_id: &str,
    seq: u64,
    sample_rate_hz: u64,
    trigger_sample: u32,
) -> LogicFrame {
    let active_channels: Vec<u8> = (0..16u8)
        .filter(|ch| (enabled_mask & (1u16 << ch)) != 0)
        .collect();
    let ch_count = active_channels.len();

    if ch_count == 0 || raw.len() < ch_count * 8 {
        return LogicFrame {
            device_id: device_id.to_string(),
            sequence: seq,
            timestamp_ms: now_ms(),
            sample_rate_hz,
            num_samples: 0,
            trigger_sample: 0,
            lanes: Vec::new(),
            decoded: Vec::new(),
        };
    }

    let block_bytes = ch_count * 8;
    let num_blocks = raw.len() / block_bytes;
    let num_samples = ((num_blocks as u32) * 64).min(max_samples);

    let mut initials = vec![0u8; ch_count];
    let mut prev_bits = vec![0u8; ch_count];
    let mut edges_per_ch: Vec<Vec<u32>> = vec![Vec::new(); ch_count];

    for blk in 0..num_blocks {
        let base_sample = (blk as u32) * 64;
        if base_sample >= num_samples {
            break;
        }
        let samples_in_blk = (num_samples - base_sample).min(64);
        let blk_offset = blk * block_bytes;

        for c in 0..ch_count {
            let off = blk_offset + c * 8;
            let word = u64::from_le_bytes([
                raw[off],
                raw[off + 1],
                raw[off + 2],
                raw[off + 3],
                raw[off + 4],
                raw[off + 5],
                raw[off + 6],
                raw[off + 7],
            ]);

            for bit_i in 0..samples_in_blk {
                let sample_idx = base_sample + bit_i;
                let bit = ((word >> bit_i) & 1) as u8;
                if sample_idx == 0 {
                    initials[c] = bit;
                    prev_bits[c] = bit;
                } else if bit != prev_bits[c] {
                    edges_per_ch[c].push(sample_idx);
                    prev_bits[c] = bit;
                }
            }
        }
    }

    let lanes = active_channels
        .into_iter()
        .enumerate()
        .map(|(i, ch)| LogicLaneFrame {
            channel: ch,
            label: format!("D{ch}"),
            initial: initials[i],
            edges: std::mem::take(&mut edges_per_ch[i]),
        })
        .collect();

    LogicFrame {
        device_id: device_id.to_string(),
        sequence: seq,
        timestamp_ms: now_ms(),
        sample_rate_hz,
        num_samples,
        trigger_sample,
        lanes,
        decoded: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usb::protocol::tests::MockTransport;
    use crate::usb::protocol::{BM_FPGA_DONE, BM_GPIF_DONE, BM_SYS_CLR, DSL_HDL_VERSION, DSL_U3_HEADER_SIZE, TRIG_CHECKID};

    #[test]
    fn vth_dac_matches_u3pro16_formula() {
        assert_eq!(vth_to_dac(1.65), 76);
        assert_eq!(vth_to_dac(0.0), 0);
        assert_eq!(vth_to_dac(3.3), 153);
    }

    #[test]
    fn divider_matches_500mhz_prediv5() {
        // 500 MHz -> raw_div=1, pre=0, post=1
        assert_eq!(compute_logic_divider(500_000_000), (1, 0x0000));
        // 100 MHz -> raw_div=5, pre=4 (0x0400), post=1
        assert_eq!(compute_logic_divider(100_000_000), (1, 0x0400));
        // 20 MHz -> raw_div=25, pre=4 (0x0400), post=5
        assert_eq!(compute_logic_divider(20_000_000), (5, 0x0400));
    }

    #[test]
    fn unpack_la_cross_data_extracts_exact_edges() {
        // 2 enabled channels (D0 and D3): 1 block = 64 samples = 16 bytes
        // D0 = alternating 0101... (0xAAAA_AAAA_AAAA_AAAA)
        // D3 = low for 32 samples, high for 32 samples (0xFFFF_FFFF_0000_0000)
        let mut raw = Vec::new();
        raw.extend_from_slice(&0xAAAA_AAAA_AAAA_AAAAu64.to_le_bytes());
        raw.extend_from_slice(&0xFFFF_FFFF_0000_0000u64.to_le_bytes());

        let frame = unpack_la_cross_data(&raw, (1 << 0) | (1 << 3), 64, "test", 1, 100_000_000, 16);
        assert_eq!(frame.lanes.len(), 2);
        assert_eq!(frame.lanes[0].channel, 0);
        assert_eq!(frame.lanes[0].initial, 0);
        assert_eq!(frame.lanes[0].edges.len(), 63);
        assert_eq!(frame.lanes[1].channel, 3);
        assert_eq!(frame.lanes[1].initial, 0);
        assert_eq!(frame.lanes[1].edges, vec![32]);
    }

    #[test]
    fn dslogic_mock_capture_end_to_end() {
        let mock = MockTransport::new(UsbSpeed::SuperSpeed);
        mock.push_ctl_in(vec![2, 0]); // FW 2.0
        mock.push_ctl_in(vec![BM_FPGA_DONE]); // FPGA already configured
        mock.push_ctl_in(vec![0, 0, 0, 0, DSL_HDL_VERSION]); // HDL 0x0E
        // During capture_frame: arm_fpga polls SYS_CLR & GPIF_DONE, stop reads HW_STATUS
        mock.push_ctl_in(vec![BM_SYS_CLR]);
        mock.push_ctl_in(vec![BM_GPIF_DONE]);
        mock.push_ctl_in(vec![0x00]); // HW_STATUS on stop

        // Trigger header + 1024 samples × 2 channels = 256 bytes
        let mut trig = vec![0u8; DSL_U3_HEADER_SIZE];
        trig[0..4].copy_from_slice(&TRIG_CHECKID.to_le_bytes());
        trig[4..8].copy_from_slice(&64u32.to_le_bytes());
        mock.push_bulk_in(trig);

        let mut payload = Vec::new();
        for _ in 0..16 {
            payload.extend_from_slice(&0x00FF_00FF_00FF_00FFu64.to_le_bytes());
            payload.extend_from_slice(&0xFFFF_0000_FFFF_0000u64.to_le_bytes());
        }
        mock.push_bulk_in(payload);

        let proto = DslProtocol::with_rd_delay(mock, Duration::ZERO);
        let mut drv = DsLogicU3Pro16::open_with_protocol(proto, &[0xAA; 64]).expect("open");
        let cfg = LogicConfig {
            mode: LogicCaptureMode::Stream,
            sample_rate_hz: 100_000_000,
            sample_limit: 1024,
            threshold_v: 1.65,
            enabled_channels: 0b11,
            trigger_channel: Some(1),
            trigger_edge: "rising".into(),
            demo_pattern: "mixed_protocols".into(),
            decoders: Vec::new(),
        };
        let (setting, _, _, _) = drv.build_setting(&cfg);
        assert_ne!(setting.mode & (1 << TRIG_EN_BIT), 0);
        assert_eq!(setting.trig_mask0[0], !(1u16 << 1));
        assert_eq!(setting.trig_value0[0], 1u16 << 1);
        assert_eq!(setting.trig_edge0[0], 1u16 << 1);

        let frame = drv.capture_frame("usb-u3pro16", 1, &cfg).expect("capture");
        assert_eq!(frame.num_samples, 1024);
        assert_eq!(frame.lanes.len(), 2);
        assert_eq!(frame.trigger_sample, 64);
    }

    #[test]
    fn dslogic_usb2_highspeed_clamps_stream_rates_and_mirrors_1ghz_trigger() {
        let mock = MockTransport::new(UsbSpeed::HighSpeed);
        mock.push_ctl_in(vec![2, 0]);
        mock.push_ctl_in(vec![BM_FPGA_DONE]);
        mock.push_ctl_in(vec![0, 0, 0, 0, DSL_HDL_VERSION]);
        let proto = DslProtocol::with_rd_delay(mock, Duration::ZERO);
        let drv = DsLogicU3Pro16::open_with_protocol(proto, &[0xAA; 64]).expect("open");

        // USB 2.0 Stream 16-ch clamps to 20 MHz
        let mut cfg = LogicConfig {
            mode: LogicCaptureMode::Stream,
            sample_rate_hz: 125_000_000,
            enabled_channels: 0xFFFF,
            ..LogicConfig::default()
        };
        let (_, rate16, _, _) = drv.build_setting(&cfg);
        assert_eq!(rate16, 20_000_000);

        // USB 2.0 Stream 4-ch clamps to 50 MHz
        cfg.enabled_channels = 0x000F;
        let (_, rate4, _, _) = drv.build_setting(&cfg);
        assert_eq!(rate4, 50_000_000);

        // USB 2.0 Stream 3-ch clamps to 100 MHz
        cfg.enabled_channels = 0x0007;
        let (_, rate3, _, _) = drv.build_setting(&cfg);
        assert_eq!(rate3, 100_000_000);

        // Buffer mode 8-ch still reaches 1 GHz on USB 2.0 AND mirrors trigger bits across bytes
        cfg.mode = LogicCaptureMode::Buffer;
        cfg.sample_rate_hz = 1_000_000_000;
        cfg.enabled_channels = 0x00FF;
        cfg.trigger_channel = Some(2);
        cfg.trigger_edge = "falling".into();
        let (setting, rate_buf, _, _) = drv.build_setting(&cfg);
        assert_eq!(rate_buf, 1_000_000_000);
        assert_ne!(setting.mode & (1 << QUAR_MODE_BIT), 0);
        assert_eq!(setting.trig_edge0[0], (1u16 << 2) | (1u16 << 10));
        assert_eq!(setting.trig_value0[0], 0);
        assert_eq!(setting.trig_mask0[0], !((1u16 << 2) | (1u16 << 10)));

        // Either-edge trigger sets mask0 = 0xFFFF and edge0 = bit
        cfg.sample_rate_hz = 100_000_000;
        cfg.trigger_edge = "either".into();
        let (either_set, _, _, _) = drv.build_setting(&cfg);
        assert_eq!(either_set.trig_mask0[0], 0xFFFF);
        assert_eq!(either_set.trig_edge0[0], 1u16 << 2);
    }
}
