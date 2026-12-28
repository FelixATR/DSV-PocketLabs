use std::f32::consts::TAU;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::dsp::compute_scope_fft;
use crate::model::{
    LogicConfig, LogicFrame, LogicLaneFrame, ScopeConfig, ScopeFrame, ScopeMeasurements,
    ScopeTraceFrame,
};

const LOGIC_LABELS: [&str; 16] = [
    "D0 SPI_CLK",
    "D1 SPI_MOSI",
    "D2 SPI_MISO",
    "D3 SPI_CS#",
    "D4 I2C_SCL",
    "D5 I2C_SDA",
    "D6 UART_TX",
    "D7 UART_RX",
    "D8 PWM_OUT",
    "D9 CLK_REF",
    "D10 BUS_0",
    "D11 BUS_1",
    "D12 BUS_2",
    "D13 BUS_3",
    "D14 BUS_4",
    "D15 BUS_5",
];

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Generates a realistic 2-channel DSCope U3P100 frame decimated into `buckets`
/// min/max columns so the Web UI renders crisp phosphor envelopes at 60 fps.
pub fn generate_demo_scope_frame(
    device_id: &str,
    seq: u64,
    cfg: &ScopeConfig,
) -> ScopeFrame {
    let buckets: usize = 600;
    let total_time_s = (cfg.timebase_ns as f32 * 10.0) * 1e-9;
    let oversample: usize = 4;
    let total_points = buckets * oversample;
    let trigger_bucket = buckets / 2;

    // Gentle live animation phase so waveforms feel genuinely live while staying trigger-locked
    let anim = (seq as f32) * 0.09;
    let base_freq_hz: f32 = match cfg.demo_waveform.as_str() {
        "square_ringing" => 125_000.0,
        "spi_analog" => 250_000.0,
        "dual_chirp" => 180_000.0 + 40_000.0 * (anim * 0.35).sin(),
        _ => 150_000.0, // sine_am
    };

    let mut traces = Vec::new();

    for ch in 0..2usize {
        let ch_cfg = &cfg.channels[ch];
        if !ch_cfg.enabled {
            continue;
        }

        let mut min_mv = Vec::with_capacity(buckets);
        let mut max_mv = Vec::with_capacity(buckets);
        let mut raw_samples_mv = Vec::with_capacity(total_points);

        let mut global_min = f32::INFINITY;
        let mut global_max = f32::NEG_INFINITY;
        let mut sum_sq = 0.0f64;
        let mut sum = 0.0f64;

        // Slight DC bias to make AC vs DC coupling visibly meaningful
        let dc_bias_mv = if ch_cfg.coupling.eq_ignore_ascii_case("AC") {
            0.0
        } else if ch == 0 {
            350.0
        } else {
            -220.0
        };

        // Trigger phase alignment on the selected trigger source
        let trig_slope_sign = if cfg.trigger.slope == "falling" {
            -1.0f32
        } else {
            1.0f32
        };

        for b in 0..buckets {
            let mut bmin = f32::INFINITY;
            let mut bmax = f32::NEG_INFINITY;

            for o in 0..oversample {
                let idx = b * oversample + o;
                let norm_t = (idx as f32 - (total_points as f32 * 0.5)) / (total_points as f32);
                let t = norm_t * total_time_s;
                let phase = TAU * base_freq_hz * t * trig_slope_sign;

                // Deterministic micro-noise so phosphor trace has realistic thickness
                let noise_seed = ((seq.wrapping_mul(31) ^ (idx as u64).wrapping_mul(131)) & 0xFF) as f32;
                let noise_mv = (noise_seed / 255.0 - 0.5) * 32.0;

                let raw_mv = match cfg.demo_waveform.as_str() {
                    "square_ringing" => {
                        let half = phase.sin();
                        let base = if half >= 0.0 { 1650.0 } else { -1650.0 };
                        // Simulate realistic underdamped probe ringing at edges
                        let edge_phase = phase.rem_euclid(std::f32::consts::PI);
                        let ring = (-edge_phase * 5.5).exp() * (edge_phase * 18.0).sin() * 480.0;
                        if ch == 0 {
                            base + ring
                        } else {
                            let delayed = (phase - 0.8).sin();
                            let sq2 = if delayed >= 0.0 { 1200.0 } else { -1200.0 };
                            sq2 + (phase * 3.0).sin() * 90.0
                        }
                    }
                    "spi_analog" => {
                        if ch == 0 {
                            // Analog view of an SPI clock with slight rise/fall slope
                            let burst = ((phase * 0.08 + anim * 0.2).sin() > -0.3) as i32 as f32;
                            let clk = (phase * 2.0).sin().clamp(-0.65, 0.65) / 0.65;
                            burst * (clk * 1650.0 + 1650.0) - 1650.0
                        } else {
                            // Analog MOSI bitstream
                            let bit_idx = ((t * base_freq_hz * 2.0 + 100.0).floor() as i64).abs() as u64;
                            let bit = ((0xA5C3_96F1u64 >> (bit_idx % 32)) & 1) as f32;
                            (bit * 3300.0 - 1650.0) * 0.85
                        }
                    }
                    "dual_chirp" => {
                        let sweep = phase * (1.0 + 0.35 * norm_t);
                        if ch == 0 {
                            sweep.sin() * 1900.0
                        } else {
                            (sweep + 1.1).cos() * 1400.0
                        }
                    }
                    _ => {
                        // sine_am: modulated sine on CH1 + harmonic phase-shifted wave on CH2
                        if ch == 0 {
                            let mod_env = 0.72 + 0.28 * (phase * 0.14 + anim).sin();
                            phase.sin() * 2100.0 * mod_env
                        } else {
                            (phase + 0.9 + 0.15 * anim.sin()).sin() * 1350.0
                                + (phase * 3.0).sin() * 240.0
                        }
                    }
                };

                let val = raw_mv + dc_bias_mv + noise_mv;
                raw_samples_mv.push(val);
                bmin = bmin.min(val);
                bmax = bmax.max(val);
                global_min = global_min.min(val);
                global_max = global_max.max(val);
                sum += val as f64;
                sum_sq += (val as f64) * (val as f64);
            }

            min_mv.push(bmin);
            max_mv.push(bmax);
        }

        let n = total_points as f64;
        let _mean = sum / n;
        let vrms_mv = (sum_sq / n).sqrt() as f32;
        let vpp_mv = (global_max - global_min).max(0.0);

        let fft = compute_scope_fft(
            &raw_samples_mv,
            cfg.sample_rate_hz,
            total_time_s as f64,
        );

        traces.push(ScopeTraceFrame {
            channel: ch as u8,
            min_mv,
            max_mv,
            measurements: ScopeMeasurements {
                vpp_mv,
                vrms_mv,
                vmin_mv: global_min,
                vmax_mv: global_max,
                freq_hz: base_freq_hz,
            },
            fft,
        });
    }

    ScopeFrame {
        device_id: device_id.to_string(),
        sequence: seq,
        timestamp_ms: now_ms(),
        sample_rate_hz: cfg.sample_rate_hz,
        timebase_ns: cfg.timebase_ns,
        buckets,
        trigger_bucket,
        traces,
    }
}

/// Generates a realistic 16-channel DSLogic U3Pro16 capture encoded as exact edge
/// transitions (resolution-independent for razor-sharp pan & zoom).
pub fn generate_demo_logic_frame(
    device_id: &str,
    seq: u64,
    cfg: &LogicConfig,
) -> LogicFrame {
    let num_samples: u32 = cfg.sample_limit.clamp(512, 8192) as u32;
    let trigger_sample = num_samples / 5;
    let mut lanes = Vec::new();

    for ch in 0..16u8 {
        if (cfg.enabled_channels & (1u16 << ch)) == 0 {
            continue;
        }

        let (initial, edges) = build_demo_channel_edges(ch, seq, num_samples, &cfg.demo_pattern);
        lanes.push(LogicLaneFrame {
            channel: ch,
            label: LOGIC_LABELS[ch as usize].to_string(),
            initial,
            edges,
        });
    }

    LogicFrame {
        device_id: device_id.to_string(),
        sequence: seq,
        timestamp_ms: now_ms(),
        sample_rate_hz: cfg.sample_rate_hz,
        num_samples,
        trigger_sample,
        lanes,
        decoded: Vec::new(),
    }
}

fn bits_to_edges(bits: &[u8]) -> (u8, Vec<u32>) {
    if bits.is_empty() {
        return (0, Vec::new());
    }
    let initial = bits[0];
    let mut prev = initial;
    let mut edges = Vec::new();
    for (i, &b) in bits.iter().enumerate().skip(1) {
        if b != prev {
            edges.push(i as u32);
            prev = b;
        }
    }
    (initial, edges)
}

fn build_demo_channel_edges(
    ch: u8,
    seq: u64,
    num_samples: u32,
    pattern: &str,
) -> (u8, Vec<u32>) {
    let n = num_samples as usize;
    let mut bits = vec![0u8; n];
    let shift = ((seq as usize) * 7) % 64;

    if pattern == "counter_stress" {
        let period = (4usize << (ch.min(10) as usize)).min(n / 2).max(2);
        for (i, b) in bits.iter_mut().enumerate() {
            *b = (((i + shift) / period) & 1) as u8;
        }
        return bits_to_edges(&bits);
    }

    // Default: "mixed_protocols" — SPI + I2C + UART + PWM + 6-bit bus
    let mosi_bytes: [u8; 4] = [0x9F, 0xA5, (0x30 + (seq as u8 & 0x0F)), 0xC7];
    let miso_bytes: [u8; 4] = [0xEF, 0x40, 0x18, (0x80 ^ (seq as u8 & 0x3F))];
    let uart_bytes: [u8; 4] = [b'D', b'S', b'V', b'0' + (seq as u8 % 10)];

    match ch {
        // SPI_CLK (D0): 32 clock cycles per burst inside CS low window
        0 => {
            for (i, b) in bits.iter_mut().enumerate() {
                let frame_pos = i % 512;
                if (64..320).contains(&frame_pos) {
                    *b = (((frame_pos - 64) / 4) & 1) as u8;
                }
            }
        }
        // SPI_MOSI (D1)
        1 => {
            for (i, b) in bits.iter_mut().enumerate() {
                let frame_pos = i % 512;
                if (64..320).contains(&frame_pos) {
                    let bit_idx = (frame_pos - 64) / 8;
                    let byte = mosi_bytes[(bit_idx / 8) % mosi_bytes.len()];
                    *b = (byte >> (7 - (bit_idx % 8))) & 1;
                }
            }
        }
        // SPI_MISO (D2)
        2 => {
            for (i, b) in bits.iter_mut().enumerate() {
                let frame_pos = i % 512;
                if (64..320).contains(&frame_pos) {
                    let bit_idx = (frame_pos - 64) / 8;
                    let byte = miso_bytes[(bit_idx / 8) % miso_bytes.len()];
                    *b = (byte >> (7 - (bit_idx % 8))) & 1;
                }
            }
        }
        // SPI_CS# (D3): active low during SPI burst
        3 => {
            for (i, b) in bits.iter_mut().enumerate() {
                let frame_pos = i % 512;
                *b = if (48..336).contains(&frame_pos) { 0 } else { 1 };
            }
        }
        // I2C_SCL (D4)
        4 => {
            for (i, b) in bits.iter_mut().enumerate() {
                let frame_pos = (i + 120) % 640;
                if (80..440).contains(&frame_pos) {
                    *b = (((frame_pos - 80) / 10) & 1) as u8;
                } else {
                    *b = 1;
                }
            }
        }
        // I2C_SDA (D5): START + 0x50 Write + ACK + 0xCA + ACK + STOP
        5 => {
            let i2c_stream: u32 = 0b1010000_0_0_11001010_0;
            for (i, b) in bits.iter_mut().enumerate() {
                let frame_pos = (i + 120) % 640;
                if frame_pos < 72 || frame_pos >= 452 {
                    *b = 1;
                } else if frame_pos < 80 {
                    *b = 0; // START condition (SDA falls while SCL high)
                } else if frame_pos < 440 {
                    let sym = ((frame_pos - 80) / 20).min(17);
                    *b = ((i2c_stream >> (17 - sym)) & 1) as u8;
                } else {
                    *b = 0; // hold low so SDA rises while SCL high at 452 (STOP)
                }
            }
        }
        // UART_TX (D6): 8N1 idle high
        6 => {
            for (i, b) in bits.iter_mut().enumerate() {
                let slot = i % 320;
                let char_idx = (i / 320) % uart_bytes.len();
                let byte = uart_bytes[char_idx];
                if (40..240).contains(&slot) {
                    let bit_num = (slot - 40) / 20; // 10 bits: start + 8 data + stop
                    *b = match bit_num {
                        0 => 0,
                        1..=8 => (byte >> (bit_num - 1)) & 1,
                        _ => 1,
                    };
                } else {
                    *b = 1;
                }
            }
        }
        // UART_RX (D7): delayed echo
        7 => {
            for (i, b) in bits.iter_mut().enumerate() {
                let slot = (i + 160) % 320;
                let char_idx = ((i + 160) / 320) % uart_bytes.len();
                let byte = uart_bytes[char_idx] ^ 0x20;
                if (40..240).contains(&slot) {
                    let bit_num = (slot - 40) / 20;
                    *b = match bit_num {
                        0 => 0,
                        1..=8 => (byte >> (bit_num - 1)) & 1,
                        _ => 1,
                    };
                } else {
                    *b = 1;
                }
            }
        }
        // PWM_OUT (D8): breathing duty cycle
        8 => {
            let duty = 24 + (((seq as usize * 7) % 80) as usize);
            for (i, b) in bits.iter_mut().enumerate() {
                *b = ((i % 128) < duty) as u8;
            }
        }
        // CLK_REF (D9)
        9 => {
            for (i, b) in bits.iter_mut().enumerate() {
                *b = ((i / 16) & 1) as u8;
            }
        }
        // BUS_0..BUS_5 (D10..D15): synchronous 6-bit counter
        _ => {
            let bit_pos = (ch - 10) as usize;
            for (i, b) in bits.iter_mut().enumerate() {
                let tick = (i + shift * 2) / 32;
                *b = ((tick >> bit_pos) & 1) as u8;
            }
        }
    }

    bits_to_edges(&bits)
}
