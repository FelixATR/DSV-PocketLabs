export type DeviceKind = 'logic_u3_pro16' | 'scope_u3_p100';
export type UsbSpeed = 'super_speed' | 'high_speed' | 'simulated';
export type LayoutMode = 'tabs' | 'split-lr' | 'split-tb';
export type ControlAction = 'run' | 'stop' | 'single';

export interface CaptureModeSpec {
  id: string;
  label: string;
  mode: string;
  max_samplerate_hz: number;
  channels: number;
}

export interface DeviceInfo {
  id: string;
  kind: DeviceKind;
  name: string;
  is_demo: boolean;
  vid: number;
  pid: number;
  usb_speed: UsbSpeed;
  usb_speed_label: string;
  bus: number | null;
  address: number | null;
  firmware_file: string;
  firmware_ready: boolean;
  running: boolean;
  supported_modes: CaptureModeSpec[];
}

export interface FirmwareEntryStatus {
  kind: DeviceKind;
  filename: string;
  expected_sha256: string;
  path: string | null;
  size_bytes: number | null;
  verified: boolean;
  error: string | null;
}

export interface FirmwareInventory {
  search_dirs: string[];
  entries: FirmwareEntryStatus[];
}

export interface LogicConfig {
  mode: 'buffer' | 'stream';
  sample_rate_hz: number;
  sample_limit: number;
  threshold_v: number;
  enabled_channels: number;
  demo_pattern: string;
}

export interface ScopeChannelConfig {
  enabled: boolean;
  vdiv_mv: number;
  coupling: 'DC' | 'AC';
  offset_div: number;
}

export interface ScopeTriggerConfig {
  source: number;
  slope: 'rising' | 'falling';
  level_mv: number;
  mode: 'auto' | 'normal';
}

export interface ScopeConfig {
  timebase_ns: number;
  sample_rate_hz: number;
  channels: [ScopeChannelConfig, ScopeChannelConfig];
  trigger: ScopeTriggerConfig;
  demo_waveform: string;
}

export type DeviceConfig =
  | ({ type: 'logic' } & LogicConfig)
  | ({ type: 'scope' } & ScopeConfig);

export interface ScopeMeasurements {
  vpp_mv: number;
  vrms_mv: number;
  vmin_mv: number;
  vmax_mv: number;
  freq_hz: number;
}

export interface ScopeTraceFrame {
  channel: number;
  min_mv: number[];
  max_mv: number[];
  measurements: ScopeMeasurements;
}

export interface ScopeFrame {
  device_id: string;
  sequence: number;
  timestamp_ms: number;
  sample_rate_hz: number;
  timebase_ns: number;
  buckets: number;
  trigger_bucket: number;
  traces: ScopeTraceFrame[];
}

export interface LogicLaneFrame {
  channel: number;
  label: string;
  initial: number;
  edges: number[];
}

export interface LogicFrame {
  device_id: string;
  sequence: number;
  timestamp_ms: number;
  sample_rate_hz: number;
  num_samples: number;
  trigger_sample: number;
  lanes: LogicLaneFrame[];
}

export type WsServerMessage =
  | { event: 'state'; info: DeviceInfo; config: DeviceConfig }
  | ({ event: 'scope_frame' } & ScopeFrame)
  | ({ event: 'logic_frame' } & LogicFrame)
  | { event: 'notice'; level: string; message: string };
