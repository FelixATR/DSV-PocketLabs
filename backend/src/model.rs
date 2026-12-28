use std::collections::HashMap;

use serde::{Deserialize, Serialize};

pub const DSL_VENDOR_ID: u16 = 0x2A0E;
pub const DSLOGIC_U3PRO16_PID: u16 = 0x002A;
pub const DSCOPE_U3P100_PID: u16 = 0x002B;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    LogicU3Pro16,
    ScopeU3P100,
}

impl DeviceKind {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::LogicU3Pro16 => "DSLogic U3Pro16",
            Self::ScopeU3P100 => "DSCope U3P100",
        }
    }

    pub fn firmware_filename(self) -> &'static str {
        match self {
            Self::LogicU3Pro16 => "DSLogicU3Pro16.bin",
            Self::ScopeU3P100 => "DSCopeU3P100.bin",
        }
    }

    pub fn product_id(self) -> u16 {
        match self {
            Self::LogicU3Pro16 => DSLOGIC_U3PRO16_PID,
            Self::ScopeU3P100 => DSCOPE_U3P100_PID,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsbSpeed {
    SuperSpeed,
    HighSpeed,
    Simulated,
}

impl UsbSpeed {
    pub fn label(self) -> &'static str {
        match self {
            Self::SuperSpeed => "USB 3.0",
            Self::HighSpeed => "USB 2.0",
            Self::Simulated => "Demo",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureModeSpec {
    pub id: String,
    pub label: String,
    pub mode: String,
    pub max_samplerate_hz: u64,
    pub channels: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub id: String,
    pub kind: DeviceKind,
    pub name: String,
    pub is_demo: bool,
    pub vid: u16,
    pub pid: u16,
    pub usb_speed: UsbSpeed,
    pub usb_speed_label: String,
    pub bus: Option<u8>,
    pub address: Option<u8>,
    pub firmware_file: String,
    pub firmware_ready: bool,
    pub running: bool,
    pub supported_modes: Vec<CaptureModeSpec>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogicCaptureMode {
    Buffer,
    Stream,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveDecoder {
    pub id: String,
    pub decoder_id: String,
    pub channels: HashMap<String, u8>,
    #[serde(default)]
    pub options: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecodedAnnotation {
    pub ss: u32,
    pub es: u32,
    pub cls: u32,
    pub text: String,
    pub short_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecodedRow {
    pub id: String,
    pub label: String,
    pub annotations: Vec<DecodedAnnotation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecodedTrack {
    pub id: String,
    pub decoder_id: String,
    pub name: String,
    pub rows: Vec<DecodedRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogicConfig {
    pub mode: LogicCaptureMode,
    pub sample_rate_hz: u64,
    pub sample_limit: u64,
    pub threshold_v: f32,
    pub enabled_channels: u16,
    #[serde(default)]
    pub trigger_channel: Option<u8>,
    #[serde(default = "default_trigger_edge")]
    pub trigger_edge: String,
    pub demo_pattern: String,
    #[serde(default)]
    pub decoders: Vec<ActiveDecoder>,
}

fn default_trigger_edge() -> String {
    "rising".to_string()
}

impl Default for LogicConfig {
    fn default() -> Self {
        Self {
            mode: LogicCaptureMode::Stream,
            sample_rate_hz: 100_000_000,
            sample_limit: 4096,
            threshold_v: 1.65,
            enabled_channels: 0xFFFF,
            trigger_channel: None,
            trigger_edge: default_trigger_edge(),
            demo_pattern: "mixed_protocols".to_string(),
            decoders: default_demo_decoders(),
        }
    }
}

pub fn default_demo_decoders() -> Vec<ActiveDecoder> {
    vec![
        ActiveDecoder {
            id: "dec-spi-1".into(),
            decoder_id: "spi".into(),
            channels: HashMap::from([
                ("clk".into(), 0),
                ("mosi".into(), 1),
                ("miso".into(), 2),
                ("cs".into(), 3),
            ]),
            options: HashMap::new(),
        },
        ActiveDecoder {
            id: "dec-i2c-1".into(),
            decoder_id: "i2c".into(),
            channels: HashMap::from([("scl".into(), 4), ("sda".into(), 5)]),
            options: HashMap::new(),
        },
        ActiveDecoder {
            id: "dec-uart-1".into(),
            decoder_id: "uart".into(),
            channels: HashMap::from([("tx".into(), 6), ("rx".into(), 7)]),
            options: HashMap::from([
                ("baudrate".into(), serde_json::json!(5000000)),
                ("format".into(), serde_json::json!("ascii")),
            ]),
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScopeChannelConfig {
    pub enabled: bool,
    pub vdiv_mv: u32,
    pub coupling: String,
    pub offset_div: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScopeTriggerConfig {
    pub source: u8,
    pub slope: String,
    pub level_mv: f32,
    pub mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScopeConfig {
    pub timebase_ns: u64,
    pub sample_rate_hz: u64,
    pub channels: [ScopeChannelConfig; 2],
    pub trigger: ScopeTriggerConfig,
    pub demo_waveform: String,
}

impl Default for ScopeConfig {
    fn default() -> Self {
        Self {
            timebase_ns: 2_000, // 2 us/div (20 us total across 10 divisions)
            sample_rate_hz: 500_000_000,
            channels: [
                ScopeChannelConfig {
                    enabled: true,
                    vdiv_mv: 1000,
                    coupling: "DC".to_string(),
                    offset_div: 1.2,
                },
                ScopeChannelConfig {
                    enabled: true,
                    vdiv_mv: 1000,
                    coupling: "DC".to_string(),
                    offset_div: -1.4,
                },
            ],
            trigger: ScopeTriggerConfig {
                source: 0,
                slope: "rising".to_string(),
                level_mv: 0.0,
                mode: "auto".to_string(),
            },
            demo_waveform: "sine_am".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DeviceConfig {
    Logic(LogicConfig),
    Scope(ScopeConfig),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlAction {
    Run,
    Stop,
    Single,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlRequest {
    pub action: ControlAction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScopeMeasurements {
    pub vpp_mv: f32,
    pub vrms_mv: f32,
    pub vmin_mv: f32,
    pub vmax_mv: f32,
    pub freq_hz: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScopeFftSpectrum {
    pub bin_hz: f32,
    pub nyquist_hz: f32,
    pub peak_freq_hz: f32,
    pub peak_dbv: f32,
    pub bins_dbv: Vec<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScopeTraceFrame {
    pub channel: u8,
    pub min_mv: Vec<f32>,
    pub max_mv: Vec<f32>,
    pub measurements: ScopeMeasurements,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fft: Option<ScopeFftSpectrum>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScopeFrame {
    pub device_id: String,
    pub sequence: u64,
    pub timestamp_ms: u64,
    pub sample_rate_hz: u64,
    pub timebase_ns: u64,
    pub buckets: usize,
    pub trigger_bucket: usize,
    pub traces: Vec<ScopeTraceFrame>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogicLaneFrame {
    pub channel: u8,
    pub label: String,
    pub initial: u8,
    pub edges: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogicFrame {
    pub device_id: String,
    pub sequence: u64,
    pub timestamp_ms: u64,
    pub sample_rate_hz: u64,
    pub num_samples: u32,
    pub trigger_sample: u32,
    pub lanes: Vec<LogicLaneFrame>,
    #[serde(default)]
    pub decoded: Vec<DecodedTrack>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum WsServerMessage {
    State {
        info: DeviceInfo,
        config: DeviceConfig,
    },
    ScopeFrame(ScopeFrame),
    LogicFrame(LogicFrame),
    Notice {
        level: String,
        message: String,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum WsClientMessage {
    Control { action: ControlAction },
    Config { config: DeviceConfig },
}

pub fn supported_modes_for(kind: DeviceKind, speed: UsbSpeed) -> Vec<CaptureModeSpec> {
    match kind {
        DeviceKind::LogicU3Pro16 => match speed {
            UsbSpeed::SuperSpeed | UsbSpeed::Simulated => vec![
                CaptureModeSpec {
                    id: "stream_125x16".into(),
                    label: "Stream 125 MHz × 16 ch".into(),
                    mode: "stream".into(),
                    max_samplerate_hz: 125_000_000,
                    channels: 16,
                },
                CaptureModeSpec {
                    id: "stream_250x12".into(),
                    label: "Stream 250 MHz × 12 ch".into(),
                    mode: "stream".into(),
                    max_samplerate_hz: 250_000_000,
                    channels: 12,
                },
                CaptureModeSpec {
                    id: "stream_500x6".into(),
                    label: "Stream 500 MHz × 6 ch".into(),
                    mode: "stream".into(),
                    max_samplerate_hz: 500_000_000,
                    channels: 6,
                },
                CaptureModeSpec {
                    id: "stream_1000x3".into(),
                    label: "Stream 1 GHz × 3 ch".into(),
                    mode: "stream".into(),
                    max_samplerate_hz: 1_000_000_000,
                    channels: 3,
                },
                CaptureModeSpec {
                    id: "buffer_500x16".into(),
                    label: "Buffer 500 MHz × 16 ch (2 Gbit)".into(),
                    mode: "buffer".into(),
                    max_samplerate_hz: 500_000_000,
                    channels: 16,
                },
                CaptureModeSpec {
                    id: "buffer_1000x8".into(),
                    label: "Buffer 1 GHz × 8 ch (2 Gbit)".into(),
                    mode: "buffer".into(),
                    max_samplerate_hz: 1_000_000_000,
                    channels: 8,
                },
            ],
            UsbSpeed::HighSpeed => vec![
                CaptureModeSpec {
                    id: "stream_20x16".into(),
                    label: "Stream 20 MHz × 16 ch (USB 2.0)".into(),
                    mode: "stream".into(),
                    max_samplerate_hz: 20_000_000,
                    channels: 16,
                },
                CaptureModeSpec {
                    id: "stream_25x12".into(),
                    label: "Stream 25 MHz × 12 ch (USB 2.0)".into(),
                    mode: "stream".into(),
                    max_samplerate_hz: 25_000_000,
                    channels: 12,
                },
                CaptureModeSpec {
                    id: "stream_50x6".into(),
                    label: "Stream 50 MHz × 6 ch (USB 2.0)".into(),
                    mode: "stream".into(),
                    max_samplerate_hz: 50_000_000,
                    channels: 6,
                },
                CaptureModeSpec {
                    id: "stream_100x3".into(),
                    label: "Stream 100 MHz × 3 ch (USB 2.0)".into(),
                    mode: "stream".into(),
                    max_samplerate_hz: 100_000_000,
                    channels: 3,
                },
                CaptureModeSpec {
                    id: "buffer_500x16".into(),
                    label: "Buffer 500 MHz × 16 ch (2 Gbit)".into(),
                    mode: "buffer".into(),
                    max_samplerate_hz: 500_000_000,
                    channels: 16,
                },
                CaptureModeSpec {
                    id: "buffer_1000x8".into(),
                    label: "Buffer 1 GHz × 8 ch (2 Gbit)".into(),
                    mode: "buffer".into(),
                    max_samplerate_hz: 1_000_000_000,
                    channels: 8,
                },
            ],
        },
        DeviceKind::ScopeU3P100 => vec![
            CaptureModeSpec {
                id: "dso_1000x2".into(),
                label: "DSO 1 GSa/s × 2 ch (2 Gbit)".into(),
                mode: "dso".into(),
                max_samplerate_hz: 1_000_000_000,
                channels: 2,
            },
            CaptureModeSpec {
                id: "analog_10x2".into(),
                label: "Analog Stream 10 MSa/s × 2 ch".into(),
                mode: "analog".into(),
                max_samplerate_hz: 10_000_000,
                channels: 2,
            },
        ],
    }
}
