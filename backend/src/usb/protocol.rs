#![allow(dead_code)]

use std::thread;
use std::time::{Duration, Instant};

use crate::model::UsbSpeed;
use crate::usb::UsbTransport;

// USB vendor control request codes (from DreamSourceLab command.h)
pub const CMD_CTL_WR: u8 = 0xB0;
pub const CMD_CTL_RD_PRE: u8 = 0xB1;
pub const CMD_CTL_RD: u8 = 0xB2;

// Bulk endpoints (from DreamSourceLab dsl.c)
pub const EP_BULK_OUT: u8 = 0x02;
pub const EP_BULK_IN: u8 = 0x86;

// USB 3.0 (CAPS_FEATURE_USB30) header/trailer packet size
pub const DSL_U3_HEADER_SIZE: usize = 1024;
pub const NUM_TRIGGER_STAGES: usize = 16;

// Version checks (from dsl.h)
pub const DSL_REQUIRED_VERSION_MAJOR: u8 = 2;
pub const DSL_HDL_VERSION: u8 = 0x0E;
pub const TRIG_CHECKID: u32 = 0x5555_5555;
pub const DSO_PKTID: u16 = 0xA500;

// Hardware status bits (DSL_CTL_HW_STATUS)
pub const BM_GPIF_DONE: u8 = 1 << 7;
pub const BM_FPGA_DONE: u8 = 1 << 6;
pub const BM_FPGA_INIT_B: u8 = 1 << 5;
pub const BM_SYS_OVERFLOW: u8 = 1 << 4;
pub const BM_SYS_CLR: u8 = 1 << 3;
pub const BM_LED_RED: u8 = 1 << 1;
pub const BM_LED_GREEN: u8 = 1 << 0;

// Channel enable bits (DSL_CTL_DSO_EN0 / EN1)
pub const BM_CH_CH0: u8 = 1 << 7;
pub const BM_CH_CH1: u8 = 1 << 5;

// Control write bitmasks
pub const BM_WR_PROG_B: u8 = 1 << 2;
pub const BM_WR_INTRDY: u8 = 1 << 7;
pub const BM_WR_WORDWIDE: u8 = 1 << 0;

// I2C / FPGA register addresses
pub const VTH_ADDR: u8 = 0x78;
pub const CTR0_ADDR: u8 = 0x70;
pub const ADCC_ADDR: u8 = 0x48;
pub const HW_STATUS_ADDR: u8 = 0x05;
pub const HDL_VERSION_ADDR: u8 = 0x04;

// CTR0 bits
pub const BM_NONE: u8 = 0;
pub const BM_FORCE_RDY: u8 = 1 << 1;
pub const BM_BW20M_SET: u8 = 1 << 5;
pub const BM_BW20M_CLR: u8 = 1 << 6;

// DSL_setting.mode bits
pub const TRIG_EN_BIT: u16 = 0;
pub const DSO_MODE_BIT: u16 = 4;
pub const HALF_MODE_BIT: u16 = 5;
pub const QUAR_MODE_BIT: u16 = 6;
pub const ANALOG_MODE_BIT: u16 = 7;
pub const INSTANT_BIT: u16 = 9;
pub const SLOW_ACQ_BIT: u16 = 10;
pub const STREAM_MODE_BIT: u16 = 12;

// DSL control destinations (from command.h enum)
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DslCtl {
    FwVersion = 0,
    HwStatus = 2,
    ProgB = 3,
    Led = 5,
    Intrdy = 6,
    Wordwide = 7,
    Start = 8,
    Stop = 9,
    BulkWr = 10,
    Nvm = 12,
    I2cDso = 13,
    I2cReg = 14,
    I2cStatus = 15,
    DsoEn0 = 16,
    DsoEn1 = 19,
}

#[derive(Debug, Clone, Copy)]
pub struct AdcConfigStep {
    pub dest: u8,
    pub cnt: usize,
    pub delay_ms: u64,
    pub bytes: [u8; 4],
}

// ADF4360-7 500 MHz PLL init (used by DSLogic U3Pro16)
pub const ADC_CLK_INIT_500M: &[AdcConfigStep] = &[
    AdcConfigStep { dest: ADCC_ADDR + 2, cnt: 1, delay_ms: 0, bytes: [0x01, 0x00, 0x00, 0x00] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x01, 0x61, 0x00, 0x30] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x01, 0x40, 0xF1, 0x46] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 10, bytes: [0x01, 0x62, 0x3D, 0x40] },
];

// HMCAD1511 1 GHz PLL & ADC tables (used by DSCope U3P100)
pub const ADC_INIT_FIX: &[AdcConfigStep] = &[
    AdcConfigStep { dest: ADCC_ADDR + 1, cnt: 3, delay_ms: 0, bytes: [0x03, 0x01, 0x00, 0x00] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x02, 0x01, 0x31] },
    AdcConfigStep { dest: ADCC_ADDR + 1, cnt: 1, delay_ms: 0, bytes: [0x01, 0x00, 0x00, 0x00] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x02, 0x02, 0x3A] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x10, 0x10, 0x3B] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x00, 0x00, 0x42] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x34, 0x00, 0x50] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x22, 0x02, 0x11] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x10, 0x00, 0x25] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x00, 0x55, 0x26] },
];

pub const ADC_CLK_INIT_1G: &[AdcConfigStep] = &[
    AdcConfigStep { dest: ADCC_ADDR + 2, cnt: 1, delay_ms: 0, bytes: [0x01, 0x00, 0x00, 0x00] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x01, 0x61, 0x00, 0x30] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x01, 0x40, 0xF1, 0x46] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 10, bytes: [0x01, 0x62, 0x3D, 0x00] },
];

pub const ADC_DUAL_CH03: &[AdcConfigStep] = &[
    AdcConfigStep { dest: ADCC_ADDR + 1, cnt: 3, delay_ms: 0, bytes: [0x03, 0x01, 0x00, 0x00] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x02, 0x01, 0x31] },
    AdcConfigStep { dest: ADCC_ADDR + 1, cnt: 1, delay_ms: 0, bytes: [0x01, 0x00, 0x00, 0x00] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x02, 0x02, 0x3A] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x10, 0x10, 0x3B] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x00, 0x00, 0x42] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x34, 0x00, 0x50] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x22, 0x02, 0x11] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x11, 0x00, 0x24] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x00, 0x00, 0x55] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x02, 0x00, 0x33] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x33, 0x00, 0x2B] },
];

pub const ADC_SINGLE_CH0: &[AdcConfigStep] = &[
    AdcConfigStep { dest: ADCC_ADDR + 1, cnt: 3, delay_ms: 0, bytes: [0x03, 0x01, 0x00, 0x00] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x01, 0x00, 0x31] },
    AdcConfigStep { dest: ADCC_ADDR + 1, cnt: 1, delay_ms: 0, bytes: [0x01, 0x00, 0x00, 0x00] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x02, 0x02, 0x3A] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x02, 0x02, 0x3B] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x00, 0x00, 0x42] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x34, 0x00, 0x50] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x22, 0x02, 0x11] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x7F, 0x00, 0x24] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x00, 0x00, 0x55] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x02, 0x00, 0x33] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x00, 0x03, 0x2B] },
];

pub const ADC_SINGLE_CH3: &[AdcConfigStep] = &[
    AdcConfigStep { dest: ADCC_ADDR + 1, cnt: 3, delay_ms: 0, bytes: [0x03, 0x01, 0x00, 0x00] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x01, 0x00, 0x31] },
    AdcConfigStep { dest: ADCC_ADDR + 1, cnt: 1, delay_ms: 0, bytes: [0x01, 0x00, 0x00, 0x00] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x10, 0x10, 0x3A] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x10, 0x10, 0x3B] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x00, 0x00, 0x42] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x34, 0x00, 0x50] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x22, 0x02, 0x11] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x00, 0x00, 0x24] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x00, 0x00, 0x55] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x02, 0x00, 0x33] },
    AdcConfigStep { dest: ADCC_ADDR, cnt: 4, delay_ms: 0, bytes: [0x00, 0x00, 0x03, 0x2B] },
];

pub const ADC_POWER_DOWN: &[AdcConfigStep] = &[AdcConfigStep {
    dest: ADCC_ADDR + 1,
    cnt: 1,
    delay_ms: 0,
    bytes: [0x00, 0x00, 0x00, 0x00],
}];

pub fn adc_code2fgain(code: u8) -> f64 {
    let xcode = if (code & 0x40) != 0 {
        -((( !code) & 0x3F) as f64)
    } else {
        (code & 0x3F) as f64
    };
    1.0 + xcode / 8192.0
}

pub fn adc_fgain2code(gain: f64) -> u8 {
    let xratio = ((gain - 1.0) * 8192.0) as i32;
    if xratio > 63 {
        63
    } else if xratio > 0 {
        xratio as u8
    } else if xratio < -63 {
        64
    } else {
        (!((-xratio) as u8)) & 0x7F
    }
}

/// Exact 372-byte little-endian hardware capture configuration packet
/// matching `struct DSL_setting` in `libsigrok4DSL/hardware/DSL/dsl.h`.
#[derive(Debug, Clone)]
pub struct DslSetting {
    pub mode: u16,
    pub div_l: u16,
    pub div_h: u16,
    pub cnt_l: u16,
    pub cnt_h: u16,
    pub tpos_l: u16,
    pub tpos_h: u16,
    pub trig_glb: u16,
    pub dso_cnt_l: u16,
    pub dso_cnt_h: u16,
    pub ch_en_l: u16,
    pub ch_en_h: u16,
    pub fgain: u16,
    pub trig_mask0: [u16; NUM_TRIGGER_STAGES],
    pub trig_mask1: [u16; NUM_TRIGGER_STAGES],
    pub trig_value0: [u16; NUM_TRIGGER_STAGES],
    pub trig_value1: [u16; NUM_TRIGGER_STAGES],
    pub trig_edge0: [u16; NUM_TRIGGER_STAGES],
    pub trig_edge1: [u16; NUM_TRIGGER_STAGES],
    pub trig_logic0: [u16; NUM_TRIGGER_STAGES],
    pub trig_logic1: [u16; NUM_TRIGGER_STAGES],
    pub trig_count: [u32; NUM_TRIGGER_STAGES],
}

impl Default for DslSetting {
    fn default() -> Self {
        Self {
            mode: 0,
            div_l: 1,
            div_h: 0,
            cnt_l: 0,
            cnt_h: 0,
            tpos_l: 64,
            tpos_h: 0,
            trig_glb: 0,
            dso_cnt_l: 0,
            dso_cnt_h: 0,
            ch_en_l: 0xFFFF,
            ch_en_h: 0,
            fgain: 0,
            trig_mask0: [0xFFFF; NUM_TRIGGER_STAGES],
            trig_mask1: [0xFFFF; NUM_TRIGGER_STAGES],
            trig_value0: [0; NUM_TRIGGER_STAGES],
            trig_value1: [0; NUM_TRIGGER_STAGES],
            trig_edge0: [0; NUM_TRIGGER_STAGES],
            trig_edge1: [0; NUM_TRIGGER_STAGES],
            trig_logic0: [2; NUM_TRIGGER_STAGES],
            trig_logic1: [2; NUM_TRIGGER_STAGES],
            trig_count: [0; NUM_TRIGGER_STAGES],
        }
    }
}

impl DslSetting {
    pub const WIRE_SIZE: usize = 372;

    pub fn to_le_bytes(&self) -> [u8; Self::WIRE_SIZE] {
        let mut buf = Vec::with_capacity(Self::WIRE_SIZE);
        let push_u16 = |b: &mut Vec<u8>, v: u16| b.extend_from_slice(&v.to_le_bytes());
        let push_u32 = |b: &mut Vec<u8>, v: u32| b.extend_from_slice(&v.to_le_bytes());

        push_u32(&mut buf, 0xF5A5_F5A5); // sync
        push_u16(&mut buf, 0x0001); // mode_header
        push_u16(&mut buf, self.mode);
        push_u16(&mut buf, 0x0102); // divider_header
        push_u16(&mut buf, self.div_l);
        push_u16(&mut buf, self.div_h);
        push_u16(&mut buf, 0x0302); // count_header
        push_u16(&mut buf, self.cnt_l);
        push_u16(&mut buf, self.cnt_h);
        push_u16(&mut buf, 0x0502); // trig_pos_header
        push_u16(&mut buf, self.tpos_l);
        push_u16(&mut buf, self.tpos_h);
        push_u16(&mut buf, 0x0701); // trig_glb_header
        push_u16(&mut buf, self.trig_glb);
        push_u16(&mut buf, 0x0802); // dso_count_header
        push_u16(&mut buf, self.dso_cnt_l);
        push_u16(&mut buf, self.dso_cnt_h);
        push_u16(&mut buf, 0x0A02); // ch_en_header
        push_u16(&mut buf, self.ch_en_l);
        push_u16(&mut buf, self.ch_en_h);
        push_u16(&mut buf, 0x0C01); // fgain_header
        push_u16(&mut buf, self.fgain);
        push_u16(&mut buf, 0x40A0); // trig_header

        for &v in &self.trig_mask0 { push_u16(&mut buf, v); }
        for &v in &self.trig_mask1 { push_u16(&mut buf, v); }
        for &v in &self.trig_value0 { push_u16(&mut buf, v); }
        for &v in &self.trig_value1 { push_u16(&mut buf, v); }
        for &v in &self.trig_edge0 { push_u16(&mut buf, v); }
        for &v in &self.trig_edge1 { push_u16(&mut buf, v); }
        for &v in &self.trig_logic0 { push_u16(&mut buf, v); }
        for &v in &self.trig_logic1 { push_u16(&mut buf, v); }
        for &v in &self.trig_count { push_u32(&mut buf, v); }

        push_u32(&mut buf, 0xFA5A_FA5A); // end_sync
        debug_assert_eq!(buf.len(), Self::WIRE_SIZE);

        let mut arr = [0u8; Self::WIRE_SIZE];
        arr.copy_from_slice(&buf);
        arr
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FpgaInitInfo {
    pub fw_major: u8,
    pub fw_minor: u8,
    pub was_already_configured: bool,
    pub hdl_version: Option<u8>,
}

#[derive(Debug, Clone, Copy)]
pub struct TriggerPosHeader {
    pub check_id: u32,
    pub real_pos: u32,
    pub ram_saddr: u32,
    pub remain_cnt: u64,
    pub status: u32,
}

impl TriggerPosHeader {
    pub fn parse(raw: &[u8]) -> Result<Self, String> {
        if raw.len() < 24 {
            return Err(format!("Trigger header too short: {} bytes", raw.len()));
        }
        let u32_at = |off: usize| -> u32 {
            u32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]])
        };
        let check_id = u32_at(0);
        if check_id != TRIG_CHECKID {
            return Err(format!(
                "Invalid trigger header check_id: 0x{check_id:08X} (expected 0x{TRIG_CHECKID:08X})"
            ));
        }
        let real_pos = u32_at(4);
        let ram_saddr = u32_at(8);
        let remain_cnt_l = u32_at(12) as u64;
        let remain_cnt_h = u32_at(16) as u64;
        let status = u32_at(20);
        Ok(Self {
            check_id,
            real_pos,
            ram_saddr,
            remain_cnt: (remain_cnt_h << 32) | remain_cnt_l,
            status,
        })
    }
}

/// Core DreamSourceLab USB control/FPGA/bulk protocol over any `UsbTransport`.
pub struct DslProtocol<T: UsbTransport> {
    transport: T,
    rd_delay: Duration,
}

impl<T: UsbTransport> DslProtocol<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            rd_delay: Duration::from_millis(10),
        }
    }

    #[cfg(test)]
    pub fn with_rd_delay(transport: T, rd_delay: Duration) -> Self {
        Self {
            transport,
            rd_delay,
        }
    }

    pub fn link_speed(&self) -> UsbSpeed {
        self.transport.link_speed()
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    pub fn ctl_wr(&self, dest: DslCtl, offset: u16, data: &[u8]) -> Result<(), String> {
        if data.len() > 60 {
            return Err(format!("ctl_wr payload too large ({} > 60)", data.len()));
        }
        let mut buf = Vec::with_capacity(4 + data.len());
        buf.push(dest as u8);
        buf.extend_from_slice(&offset.to_le_bytes());
        buf.push(data.len() as u8);
        buf.extend_from_slice(data);

        self.transport
            .control_out(CMD_CTL_WR, 0, 0, &buf, Duration::from_secs(3))?;
        Ok(())
    }

    pub fn ctl_rd(&self, dest: DslCtl, offset: u16, size: u8) -> Result<Vec<u8>, String> {
        let mut hdr = [0u8; 4];
        hdr[0] = dest as u8;
        hdr[1..3].copy_from_slice(&offset.to_le_bytes());
        hdr[3] = size;

        self.transport
            .control_out(CMD_CTL_RD_PRE, 0, 0, &hdr, Duration::from_secs(3))?;
        if !self.rd_delay.is_zero() {
            thread::sleep(self.rd_delay);
        }
        let data = self.transport.control_in(
            CMD_CTL_RD,
            0,
            0,
            size as u16,
            Duration::from_secs(3),
        )?;
        if data.len() < size as usize {
            return Err(format!(
                "ctl_rd({dest:?}) short read: got {} bytes, expected {size}",
                data.len()
            ));
        }
        Ok(data)
    }

    pub fn wr_reg(&self, addr: u8, value: u8) -> Result<(), String> {
        self.ctl_wr(DslCtl::I2cReg, addr as u16, &[value])
    }

    pub fn rd_reg(&self, addr: u8) -> Result<u8, String> {
        let data = self.ctl_rd(DslCtl::I2cStatus, addr as u16, 1)?;
        Ok(data[0])
    }

    pub fn wr_dso(&self, cmd: u64) -> Result<(), String> {
        self.ctl_wr(DslCtl::I2cDso, 0, &cmd.to_le_bytes())
    }

    pub fn rd_nvm(&self, addr: u16, len: u8) -> Result<Vec<u8>, String> {
        self.ctl_rd(DslCtl::Nvm, addr, len)
    }

    pub fn read_fw_version(&self) -> Result<(u8, u8), String> {
        let data = self.ctl_rd(DslCtl::FwVersion, 0, 2)?;
        Ok((data[0], data[1]))
    }

    pub fn read_hw_status(&self) -> Result<u8, String> {
        let data = self.ctl_rd(DslCtl::HwStatus, 0, 1)?;
        Ok(data[0])
    }

    pub fn read_hdl_version(&self) -> Result<u8, String> {
        let data = self.ctl_rd(DslCtl::I2cStatus, 0, HDL_VERSION_ADDR + 1)?;
        Ok(data[HDL_VERSION_ADDR as usize])
    }

    pub fn config_adc(&self, steps: &[AdcConfigStep]) -> Result<(), String> {
        for step in steps {
            if step.delay_ms > 0 && !self.rd_delay.is_zero() {
                thread::sleep(Duration::from_millis(step.delay_ms));
            }
            for &b in &step.bytes[..step.cnt] {
                self.wr_reg(step.dest, b)?;
            }
        }
        Ok(())
    }

    pub fn config_adc_fgain(&self, branch: u8, gain0: f64, gain1: f64) -> Result<(), String> {
        self.wr_reg(ADCC_ADDR, 0x00)?;
        self.wr_reg(ADCC_ADDR, adc_fgain2code(gain0))?;
        self.wr_reg(ADCC_ADDR, adc_fgain2code(gain1))?;
        self.wr_reg(ADCC_ADDR, 0x34 + branch)?;
        Ok(())
    }

    fn poll_hw_status_bit(&self, bit: u8, label: &str, timeout: Duration) -> Result<(), String> {
        let start = Instant::now();
        loop {
            let status = self.read_hw_status()?;
            if (status & bit) != 0 {
                return Ok(());
            }
            if start.elapsed() > timeout {
                return Err(format!(
                    "Timed out waiting for {label} (last HW status: 0x{status:02X})"
                ));
            }
        }
    }

    /// Exact 10-step FPGA bitstream upload sequence (`dsl_fpga_config` in `dsl.c`).
    pub fn upload_fpga_bitstream(&self, bitstream: &[u8]) -> Result<(), String> {
        if bitstream.is_empty() {
            return Err("Empty FPGA bitstream".into());
        }
        let len = bitstream.len() as u32;

        // Step 0: assert PROG_B low
        self.ctl_wr(DslCtl::ProgB, 0, &[!BM_WR_PROG_B])?;
        // Step 1: turn off GREEN/RED LEDs
        self.ctl_wr(DslCtl::Led, 0, &[!(BM_LED_GREEN | BM_LED_RED)])?;
        // Step 2: assert PROG_B high
        self.ctl_wr(DslCtl::ProgB, 0, &[BM_WR_PROG_B])?;
        // Step 3: wait for FPGA INIT_B high
        self.poll_hw_status_bit(BM_FPGA_INIT_B, "FPGA_INIT_B", Duration::from_secs(3))?;
        // Step 4: deassert INTRDY and announce bitstream length
        self.ctl_wr(DslCtl::Intrdy, 0, &[!BM_WR_INTRDY])?;
        self.ctl_wr(
            DslCtl::BulkWr,
            0,
            &[(len & 0xFF) as u8, ((len >> 8) & 0xFF) as u8, ((len >> 16) & 0xFF) as u8],
        )?;
        // Step 5: bulk OUT entire .bin bitstream
        let sent = self
            .transport
            .bulk_out(EP_BULK_OUT, bitstream, Duration::from_secs(5))?;
        if sent != bitstream.len() {
            return Err(format!(
                "FPGA bitstream short transfer: sent {sent} of {} bytes",
                bitstream.len()
            ));
        }
        // Step 6: assert INTRDY high
        self.ctl_wr(DslCtl::Intrdy, 0, &[BM_WR_INTRDY])?;
        // Step 7: wait for GPIF_DONE
        self.poll_hw_status_bit(BM_GPIF_DONE, "GPIF_DONE", Duration::from_secs(3))?;
        // Step 8: deassert INTRDY low
        self.ctl_wr(DslCtl::Intrdy, 0, &[!BM_WR_INTRDY])?;
        // Step 9: wait for FPGA_DONE and turn on GREEN LED
        self.poll_hw_status_bit(BM_FPGA_DONE, "FPGA_DONE", Duration::from_secs(3))?;
        self.ctl_wr(DslCtl::Led, 0, &[BM_LED_GREEN])?;
        // Step 10: set GPIF to wordwide
        self.ctl_wr(DslCtl::Wordwide, 0, &[BM_WR_WORDWIDE])?;
        Ok(())
    }

    /// Verifies FX3 firmware version and configures FPGA if not already done.
    pub fn ensure_fpga_ready(&self, bitstream: &[u8]) -> Result<FpgaInitInfo, String> {
        let (fw_major, fw_minor) = self.read_fw_version()?;
        if fw_major != DSL_REQUIRED_VERSION_MAJOR {
            return Err(format!(
                "Incompatible FX3 firmware version {fw_major}.{fw_minor} (expected {DSL_REQUIRED_VERSION_MAJOR}.x)"
            ));
        }

        let hw_status = self.read_hw_status()?;
        let fpga_done = (hw_status & BM_FPGA_DONE) != 0;

        let hdl_version = if !fpga_done {
            self.upload_fpga_bitstream(bitstream)?;
            self.wr_reg(CTR0_ADDR, BM_NONE)?;
            None
        } else {
            self.wr_reg(CTR0_ADDR, BM_NONE)?;
            let hdl = self.read_hdl_version()?;
            if hdl != DSL_HDL_VERSION {
                return Err(format!(
                    "Incompatible FPGA HDL version 0x{hdl:02X} (expected 0x{DSL_HDL_VERSION:02X})"
                ));
            }
            Some(hdl)
        };

        Ok(FpgaInitInfo {
            fw_major,
            fw_minor,
            was_already_configured: fpga_done,
            hdl_version,
        })
    }

    /// Arms FPGA with a 372-byte `DslSetting` packet (`dsl_fpga_arm` in `dsl.c`).
    pub fn arm_fpga(&self, setting: &DslSetting) -> Result<(), String> {
        if self.link_speed() != UsbSpeed::SuperSpeed {
            self.ctl_wr(DslCtl::Wordwide, 0, &[BM_WR_WORDWIDE])?;
        }

        let raw = setting.to_le_bytes();
        let arm_words = (raw.len() / 2) as u32;
        self.ctl_wr(
            DslCtl::BulkWr,
            0,
            &[
                (arm_words & 0xFF) as u8,
                ((arm_words >> 8) & 0xFF) as u8,
                ((arm_words >> 16) & 0xFF) as u8,
            ],
        )?;

        self.poll_hw_status_bit(BM_SYS_CLR, "SYS_CLR", Duration::from_secs(2))?;

        let sent = self
            .transport
            .bulk_out(EP_BULK_OUT, &raw, Duration::from_secs(2))?;
        if sent != raw.len() {
            return Err(format!(
                "Arm FPGA short write: sent {sent} of {} bytes",
                raw.len()
            ));
        }

        self.ctl_wr(DslCtl::Intrdy, 0, &[BM_WR_INTRDY])?;
        let status = self.read_hw_status()?;
        if (status & BM_GPIF_DONE) == 0 {
            return Err(format!(
                "Arm FPGA failed: GPIF_DONE not set (status 0x{status:02X})"
            ));
        }
        Ok(())
    }

    pub fn start_capture(&self) -> Result<(), String> {
        self.ctl_wr(DslCtl::Start, 0, &[])
    }

    pub fn stop_capture(&self, power_down_adc: bool) -> Result<(), String> {
        let _ = self.wr_reg(CTR0_ADDR, BM_FORCE_RDY);
        self.ctl_wr(DslCtl::Stop, 0, &[])?;
        let _ = self.rd_reg(HW_STATUS_ADDR);
        if power_down_adc {
            let _ = self.config_adc(ADC_POWER_DOWN);
        }
        Ok(())
    }

    pub fn read_trigger_header(&self, timeout: Duration) -> Result<TriggerPosHeader, String> {
        let raw = self
            .transport
            .bulk_in(EP_BULK_IN, DSL_U3_HEADER_SIZE, timeout)?;
        TriggerPosHeader::parse(&raw)
    }

    pub fn bulk_in_data(&self, length: usize, timeout: Duration) -> Result<Vec<u8>, String> {
        self.transport.bulk_in(EP_BULK_IN, length, timeout)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    pub struct MockTransport {
        pub speed: UsbSpeed,
        pub ctl_in_queue: Mutex<VecDeque<Vec<u8>>>,
        pub bulk_in_queue: Mutex<VecDeque<Vec<u8>>>,
        pub ctl_outs: Mutex<Vec<(u8, Vec<u8>)>>,
        pub bulk_outs: Mutex<Vec<(u8, Vec<u8>)>>,
    }

    impl MockTransport {
        pub fn new(speed: UsbSpeed) -> Self {
            Self {
                speed,
                ctl_in_queue: Mutex::new(VecDeque::new()),
                bulk_in_queue: Mutex::new(VecDeque::new()),
                ctl_outs: Mutex::new(Vec::new()),
                bulk_outs: Mutex::new(Vec::new()),
            }
        }

        pub fn push_ctl_in(&self, bytes: Vec<u8>) {
            self.ctl_in_queue.lock().unwrap().push_back(bytes);
        }

        pub fn push_bulk_in(&self, bytes: Vec<u8>) {
            self.bulk_in_queue.lock().unwrap().push_back(bytes);
        }
    }

    impl UsbTransport for MockTransport {
        fn link_speed(&self) -> UsbSpeed {
            self.speed
        }

        fn control_out(
            &self,
            request: u8,
            _value: u16,
            _index: u16,
            data: &[u8],
            _timeout: Duration,
        ) -> Result<usize, String> {
            self.ctl_outs.lock().unwrap().push((request, data.to_vec()));
            Ok(data.len())
        }

        fn control_in(
            &self,
            _request: u8,
            _value: u16,
            _index: u16,
            _length: u16,
            _timeout: Duration,
        ) -> Result<Vec<u8>, String> {
            self.ctl_in_queue
                .lock()
                .unwrap()
                .pop_front()
                .ok_or_else(|| "MockTransport: empty ctl_in_queue".into())
        }

        fn bulk_out(
            &self,
            endpoint: u8,
            data: &[u8],
            _timeout: Duration,
        ) -> Result<usize, String> {
            self.bulk_outs
                .lock()
                .unwrap()
                .push((endpoint, data.to_vec()));
            Ok(data.len())
        }

        fn bulk_in(
            &self,
            _endpoint: u8,
            _length: usize,
            _timeout: Duration,
        ) -> Result<Vec<u8>, String> {
            self.bulk_in_queue
                .lock()
                .unwrap()
                .pop_front()
                .ok_or_else(|| "MockTransport: empty bulk_in_queue".into())
        }
    }

    #[test]
    fn dsl_setting_wire_layout_matches_c_struct() {
        let mut s = DslSetting::default();
        s.mode = 0x1234;
        s.div_l = 0x000A;
        s.div_h = 0x0400;
        s.ch_en_l = 0x00FF;
        let bytes = s.to_le_bytes();
        assert_eq!(bytes.len(), 372);
        // Sync markers
        assert_eq!(&bytes[0..4], &0xF5A5_F5A5u32.to_le_bytes());
        assert_eq!(&bytes[368..372], &0xFA5A_FA5Au32.to_le_bytes());
        // Mode header + value
        assert_eq!(&bytes[4..8], &[0x01, 0x00, 0x34, 0x12]);
    }

    #[test]
    fn fpga_upload_sequence_completes_cleanly() {
        let mock = MockTransport::new(UsbSpeed::SuperSpeed);
        mock.push_ctl_in(vec![2, 0]); // FW version 2.0
        mock.push_ctl_in(vec![0x00]); // FPGA not configured yet
        mock.push_ctl_in(vec![BM_FPGA_INIT_B]); // INIT_B high
        mock.push_ctl_in(vec![BM_GPIF_DONE]); // GPIF_DONE high
        mock.push_ctl_in(vec![BM_FPGA_DONE]); // FPGA_DONE high

        let proto = DslProtocol::with_rd_delay(mock, Duration::ZERO);
        let bitstream = vec![0xAB; 512];
        let info = proto.ensure_fpga_ready(&bitstream).expect("FPGA upload");

        assert_eq!((info.fw_major, info.fw_minor), (2, 0));
        assert!(!info.was_already_configured);
        let bulk = proto.transport().bulk_outs.lock().unwrap();
        assert_eq!(bulk.len(), 1);
        assert_eq!(bulk[0].0, EP_BULK_OUT);
        assert_eq!(bulk[0].1.len(), 512);
    }

    #[test]
    fn trigger_header_parses_check_id_and_remain_cnt() {
        let mut raw = vec![0u8; DSL_U3_HEADER_SIZE];
        raw[0..4].copy_from_slice(&TRIG_CHECKID.to_le_bytes());
        raw[4..8].copy_from_slice(&128u32.to_le_bytes());
        raw[12..16].copy_from_slice(&0x100u32.to_le_bytes());
        raw[16..20].copy_from_slice(&0x01u32.to_le_bytes());

        let hdr = TriggerPosHeader::parse(&raw).expect("valid header");
        assert_eq!(hdr.real_pos, 128);
        assert_eq!(hdr.remain_cnt, (1u64 << 32) | 0x100);
    }
}
