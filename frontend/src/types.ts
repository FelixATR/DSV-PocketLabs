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

export interface ActiveDecoder {
  id: string;
  decoder_id: string;
  channels: Record<string, number>;
  options: Record<string, string | number | boolean>;
}

export interface DecodedAnnotation {
  ss: number;
  es: number;
  cls: number;
  text: string;
  short_text: string;
}

export interface DecodedRow {
  id: string;
  label: string;
  annotations: DecodedAnnotation[];
}

export interface DecodedTrack {
  id: string;
  decoder_id: string;
  name: string;
  rows: DecodedRow[];
  error?: string;
}

export interface DecoderChannelMeta {
  id: string;
  name: string;
  desc: string;
  optional: boolean;
}

export interface DecoderOptionMeta {
  id: string;
  desc: string;
  default: string | number | boolean | null;
  values: (string | number | boolean)[] | null;
}

export interface DecoderCatalogEntry {
  id: string;
  name: string;
  longname: string;
  desc: string;
  channels: DecoderChannelMeta[];
  options: DecoderOptionMeta[];
}

export interface DecoderStatusResponse {
  available: boolean;
  decoders_dir: string | null;
  count: number;
  decoders: DecoderCatalogEntry[];
}

export interface LogicConfig {
  mode: 'buffer' | 'stream';
  sample_rate_hz: number;
  sample_limit: number;
  threshold_v: number;
  enabled_channels: number;
  trigger_channel: number | null;
  trigger_edge: 'rising' | 'falling' | 'either';
  demo_pattern: string;
  decoders: ActiveDecoder[];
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

export interface ScopeFftSpectrum {
  bin_hz: number;
  nyquist_hz: number;
  peak_freq_hz: number;
  peak_dbv: number;
  bins_dbv: number[];
}

export interface ScopeTraceFrame {
  channel: number;
  min_mv: number[];
  max_mv: number[];
  measurements: ScopeMeasurements;
  fft?: ScopeFftSpectrum;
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
  decoded?: DecodedTrack[];
}

export type WsServerMessage =
  | { event: 'state'; info: DeviceInfo; config: DeviceConfig }
  | ({ event: 'scope_frame' } & ScopeFrame)
  | ({ event: 'logic_frame' } & LogicFrame)
  | { event: 'notice'; level: string; message: string };
