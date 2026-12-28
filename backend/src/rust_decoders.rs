use crate::decoders::{DecoderCatalogEntry, DecoderChannelMeta, DecoderOptionMeta};
use crate::model::{ActiveDecoder, DecodedAnnotation, DecodedRow, DecodedTrack, LogicFrame, LogicLaneFrame};

/// Built-in pure-Rust protocol decoder catalog used as a fast, zero-dependency
/// fallback on Android (where system `python3` is not bundled) or when upstream
/// sigrok decoders have not been fetched yet.
pub fn builtin_catalog() -> Vec<DecoderCatalogEntry> {
    vec![
        DecoderCatalogEntry {
            id: "pwm".into(),
            name: "PWM".into(),
            longname: "Pulse-width modulation (built-in Rust)".into(),
            desc: "Measures PWM duty cycle, period, and frequency".into(),
            channels: vec![DecoderChannelMeta {
                id: "pwm".into(),
                name: "PWM in".into(),
                desc: "PWM signal input".into(),
                optional: false,
            }],
            options: vec![],
        },
        DecoderCatalogEntry {
            id: "spi".into(),
            name: "SPI".into(),
            longname: "Serial Peripheral Interface (built-in Rust)".into(),
            desc: "Full-duplex synchronous SPI bus decoder".into(),
            channels: vec![
                DecoderChannelMeta { id: "clk".into(), name: "CLK".into(), desc: "Clock".into(), optional: false },
                DecoderChannelMeta { id: "mosi".into(), name: "MOSI".into(), desc: "Master out".into(), optional: true },
                DecoderChannelMeta { id: "miso".into(), name: "MISO".into(), desc: "Master in".into(), optional: true },
                DecoderChannelMeta { id: "cs".into(), name: "CS#".into(), desc: "Chip select".into(), optional: true },
            ],
            options: vec![],
        },
        DecoderCatalogEntry {
            id: "i2c".into(),
            name: "I²C".into(),
            longname: "Inter-Integrated Circuit (built-in Rust)".into(),
            desc: "Two-wire I2C serial bus decoder".into(),
            channels: vec![
                DecoderChannelMeta { id: "scl".into(), name: "SCL".into(), desc: "Serial clock".into(), optional: false },
                DecoderChannelMeta { id: "sda".into(), name: "SDA".into(), desc: "Serial data".into(), optional: false },
            ],
            options: vec![],
        },
        DecoderCatalogEntry {
            id: "uart".into(),
            name: "UART".into(),
            longname: "Universal Asynchronous Receiver/Transmitter (built-in Rust)".into(),
            desc: "8N1 asynchronous serial decoder".into(),
            channels: vec![
                DecoderChannelMeta { id: "rx".into(), name: "RX".into(), desc: "Receive line".into(), optional: true },
                DecoderChannelMeta { id: "tx".into(), name: "TX".into(), desc: "Transmit line".into(), optional: true },
            ],
            options: vec![DecoderOptionMeta {
                id: "baudrate".into(),
                desc: "Baud rate".into(),
                default: serde_json::json!(115200),
                values: None,
            }],
        },
    ]
}

pub fn decode_builtin(frame: &LogicFrame, dec: &ActiveDecoder) -> Option<DecodedTrack> {
    let find_lane = |key: &str| -> Option<&LogicLaneFrame> {
        let &ch = dec.channels.get(key)?;
        frame.lanes.iter().find(|l| l.channel == ch)
    };

    match dec.decoder_id.as_str() {
        "pwm" => {
            let lane = find_lane("pwm").or_else(|| {
                dec.channels
                    .values()
                    .next()
                    .and_then(|&ch| frame.lanes.iter().find(|l| l.channel == ch))
            })?;
            Some(decode_pwm(dec, lane, frame.sample_rate_hz))
        }
        "spi" => {
            let clk = find_lane("clk")?;
            let mosi = find_lane("mosi");
            let miso = find_lane("miso");
            let cs = find_lane("cs");
            Some(decode_spi(dec, clk, mosi, miso, cs))
        }
        "i2c" => {
            let scl = find_lane("scl")?;
            let sda = find_lane("sda")?;
            Some(decode_i2c(dec, scl, sda))
        }
        "uart" => {
            let baud = dec
                .options
                .get("baudrate")
                .and_then(|v| v.as_f64())
                .unwrap_or(115_200.0)
                .max(300.0);
            let tx = find_lane("tx");
            let rx = find_lane("rx");
            if tx.is_none() && rx.is_none() {
                return None;
            }
            Some(decode_uart(dec, tx, rx, frame.sample_rate_hz, frame.num_samples, baud))
        }
        _ => None,
    }
}

fn level_at(lane: &LogicLaneFrame, sample: u32) -> u8 {
    let idx = lane.edges.partition_point(|&e| e <= sample);
    (lane.initial ^ ((idx & 1) as u8)) & 1
}

fn format_period(sec: f64) -> String {
    if sec >= 1.0 {
        format!("{:.2} s", sec)
    } else if sec >= 1e-3 {
        format!("{:.1} µs", sec * 1e6)
    } else if sec >= 1e-6 {
        format!("{:.2} µs", sec * 1e6)
    } else {
        format!("{:.1} ns", sec * 1e9)
    }
}

fn format_freq(hz: f64) -> String {
    if hz >= 1e6 {
        format!("{:.3} MHz", hz / 1e6)
    } else if hz >= 1e3 {
        format!("{:.3} kHz", hz / 1e3)
    } else {
        format!("{:.1} Hz", hz)
    }
}

fn decode_pwm(dec: &ActiveDecoder, lane: &LogicLaneFrame, sample_rate_hz: u64) -> DecodedTrack {
    let mut duty_anns = Vec::new();
    let mut period_anns = Vec::new();
    let mut freq_anns = Vec::new();

    let mut level = lane.initial & 1;
    let mut rising_start: Option<u32> = None;
    let mut falling_at: Option<u32> = None;
    let rate = sample_rate_hz.max(1) as f64;

    for &edge in &lane.edges {
        level ^= 1;
        if level == 1 {
            if let (Some(r0), Some(f0)) = (rising_start, falling_at) {
                if edge > r0 && f0 >= r0 {
                    let period_smp = (edge - r0) as f64;
                    let high_smp = (f0 - r0) as f64;
                    let duty = (high_smp / period_smp) * 100.0;
                    let period_s = period_smp / rate;
                    let freq_hz = 1.0 / period_s;

                    duty_anns.push(DecodedAnnotation {
                        ss: r0,
                        es: edge,
                        cls: 0,
                        text: format!("{duty:.2}%"),
                        short_text: format!("{duty:.0}%"),
                    });
                    period_anns.push(DecodedAnnotation {
                        ss: r0,
                        es: edge,
                        cls: 1,
                        text: format_period(period_s),
                        short_text: format_period(period_s),
                    });
                    freq_anns.push(DecodedAnnotation {
                        ss: r0,
                        es: edge,
                        cls: 2,
                        text: format_freq(freq_hz),
                        short_text: format_freq(freq_hz),
                    });
                    if duty_anns.len() >= 200 {
                        break;
                    }
                }
            }
            rising_start = Some(edge);
            falling_at = None;
        } else if rising_start.is_some() {
            falling_at = Some(edge);
        }
    }

    DecodedTrack {
        id: dec.id.clone(),
        decoder_id: "pwm".into(),
        name: "PWM".into(),
        rows: vec![
            DecodedRow { id: "duty".into(), label: "Duty cycles".into(), annotations: duty_anns },
            DecodedRow { id: "period".into(), label: "Periods".into(), annotations: period_anns },
            DecodedRow { id: "freq".into(), label: "Frequencies".into(), annotations: freq_anns },
        ],
        error: None,
    }
}

fn decode_spi(
    dec: &ActiveDecoder,
    clk: &LogicLaneFrame,
    mosi: Option<&LogicLaneFrame>,
    miso: Option<&LogicLaneFrame>,
    cs: Option<&LogicLaneFrame>,
) -> DecodedTrack {
    let mut mosi_anns = Vec::new();
    let mut miso_anns = Vec::new();
    let mut clk_level = clk.initial & 1;

    let mut bit_idx = 0u8;
    let mut byte_start = 0u32;
    let mut mosi_byte = 0u8;
    let mut miso_byte = 0u8;

    for &edge in &clk.edges {
        clk_level ^= 1;
        if clk_level != 1 {
            continue; // Sample on rising edge (SPI Mode 0)
        }
        if let Some(cs_lane) = cs {
            if level_at(cs_lane, edge) != 0 {
                bit_idx = 0;
                continue;
            }
        }
        if bit_idx == 0 {
            byte_start = edge;
            mosi_byte = 0;
            miso_byte = 0;
        }
        if let Some(m) = mosi {
            mosi_byte = (mosi_byte << 1) | level_at(m, edge);
        }
        if let Some(m) = miso {
            miso_byte = (miso_byte << 1) | level_at(m, edge);
        }
        bit_idx += 1;
        if bit_idx == 8 {
            if mosi.is_some() {
                let txt = format!("{mosi_byte:02X}");
                mosi_anns.push(DecodedAnnotation {
                    ss: byte_start,
                    es: edge + 1,
                    cls: 0,
                    text: txt.clone(),
                    short_text: txt,
                });
            }
            if miso.is_some() {
                let txt = format!("{miso_byte:02X}");
                miso_anns.push(DecodedAnnotation {
                    ss: byte_start,
                    es: edge + 1,
                    cls: 1,
                    text: txt.clone(),
                    short_text: txt,
                });
            }
            bit_idx = 0;
            if mosi_anns.len() >= 250 {
                break;
            }
        }
    }

    let mut rows = Vec::new();
    if !mosi_anns.is_empty() {
        rows.push(DecodedRow { id: "mosi-data".into(), label: "MOSI data".into(), annotations: mosi_anns });
    }
    if !miso_anns.is_empty() {
        rows.push(DecodedRow { id: "miso-data".into(), label: "MISO data".into(), annotations: miso_anns });
    }
    DecodedTrack {
        id: dec.id.clone(),
        decoder_id: "spi".into(),
        name: "SPI".into(),
        rows,
        error: None,
    }
}

fn decode_i2c(dec: &ActiveDecoder, scl: &LogicLaneFrame, sda: &LogicLaneFrame) -> DecodedTrack {
    // Collect combined SDA/SCL edge events
    let mut events: Vec<(u32, bool)> = Vec::with_capacity(scl.edges.len() + sda.edges.len());
    for &e in &scl.edges {
        events.push((e, true));
    }
    for &e in &sda.edges {
        events.push((e, false));
    }
    events.sort_by_key(|&(s, _)| s);

    let mut anns = Vec::new();
    let mut scl_lv = scl.initial & 1;
    let mut sda_lv = sda.initial & 1;
    let mut in_frame = false;
    let mut expect_addr = false;
    let mut bit_cnt = 0u8;
    let mut cur_byte = 0u8;
    let mut byte_start = 0u32;

    for (sample, is_scl) in events {
        if is_scl {
            scl_lv ^= 1;
            if scl_lv == 1 && in_frame {
                if bit_cnt < 8 {
                    if bit_cnt == 0 {
                        byte_start = sample;
                        cur_byte = 0;
                    }
                    cur_byte = (cur_byte << 1) | sda_lv;
                    bit_cnt += 1;
                } else {
                    // 9th clock = ACK/NACK
                    let ack = sda_lv == 0;
                    if expect_addr {
                        let addr = cur_byte >> 1;
                        let rw = if (cur_byte & 1) == 0 { "W" } else { "R" };
                        anns.push(DecodedAnnotation {
                            ss: byte_start,
                            es: sample,
                            cls: 1,
                            text: format!("Addr {rw}: {addr:02X}"),
                            short_text: format!("{addr:02X}"),
                        });
                        expect_addr = false;
                    } else {
                        anns.push(DecodedAnnotation {
                            ss: byte_start,
                            es: sample,
                            cls: 2,
                            text: format!("Data: {cur_byte:02X}"),
                            short_text: format!("{cur_byte:02X}"),
                        });
                    }
                    anns.push(DecodedAnnotation {
                        ss: sample,
                        es: sample + 1,
                        cls: 3,
                        text: if ack { "ACK".into() } else { "NACK".into() },
                        short_text: if ack { "A".into() } else { "N".into() },
                    });
                    bit_cnt = 0;
                }
            }
        } else {
            sda_lv ^= 1;
            if scl_lv == 1 {
                if sda_lv == 0 {
                    // START / Repeated START
                    anns.push(DecodedAnnotation {
                        ss: sample,
                        es: sample + 1,
                        cls: 0,
                        text: "Start".into(),
                        short_text: "S".into(),
                    });
                    in_frame = true;
                    expect_addr = true;
                    bit_cnt = 0;
                } else if in_frame {
                    // STOP
                    anns.push(DecodedAnnotation {
                        ss: sample,
                        es: sample + 1,
                        cls: 0,
                        text: "Stop".into(),
                        short_text: "P".into(),
                    });
                    in_frame = false;
                    bit_cnt = 0;
                }
            }
        }
        if anns.len() >= 300 {
            break;
        }
    }

    DecodedTrack {
        id: dec.id.clone(),
        decoder_id: "i2c".into(),
        name: "I²C".into(),
        rows: vec![DecodedRow {
            id: "addr-data".into(),
            label: "Address/Data".into(),
            annotations: anns,
        }],
        error: None,
    }
}

fn decode_uart_line(
    lane: &LogicLaneFrame,
    sample_rate_hz: u64,
    num_samples: u32,
    baud: f64,
    cls: u32,
) -> Vec<DecodedAnnotation> {
    let spb = (sample_rate_hz as f64) / baud;
    if spb < 2.0 {
        return Vec::new();
    }
    let mut anns = Vec::new();
    let mut level = lane.initial & 1;
    let mut next_allowed = 0u32;

    for &edge in &lane.edges {
        level ^= 1;
        // Start bit is falling edge (1 -> 0)
        if level == 0 && edge >= next_allowed {
            let mut val = 0u8;
            let frame_end = ((edge as f64) + spb * 9.5).round() as u32;
            if frame_end >= num_samples {
                break;
            }
            for bit in 0..8u8 {
                let sample_pt = ((edge as f64) + spb * (1.5 + bit as f64)).round() as u32;
                let b = level_at(lane, sample_pt);
                val |= b << bit;
            }
            let text = if (0x20..=0x7E).contains(&val) {
                (val as char).to_string()
            } else {
                format!("{val:02X}")
            };
            anns.push(DecodedAnnotation {
                ss: edge,
                es: frame_end,
                cls,
                text: text.clone(),
                short_text: text,
            });
            next_allowed = frame_end;
            if anns.len() >= 250 {
                break;
            }
        }
    }
    anns
}

fn decode_uart(
    dec: &ActiveDecoder,
    tx: Option<&LogicLaneFrame>,
    rx: Option<&LogicLaneFrame>,
    sample_rate_hz: u64,
    num_samples: u32,
    baud: f64,
) -> DecodedTrack {
    let mut rows = Vec::new();
    if let Some(l) = rx {
        let anns = decode_uart_line(l, sample_rate_hz, num_samples, baud, 0);
        if !anns.is_empty() {
            rows.push(DecodedRow { id: "rx-data".into(), label: "RX data".into(), annotations: anns });
        }
    }
    if let Some(l) = tx {
        let anns = decode_uart_line(l, sample_rate_hz, num_samples, baud, 1);
        if !anns.is_empty() {
            rows.push(DecodedRow { id: "tx-data".into(), label: "TX data".into(), annotations: anns });
        }
    }
    DecodedTrack {
        id: dec.id.clone(),
        decoder_id: "uart".into(),
        name: "UART".into(),
        rows,
        error: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::generate_demo_logic_frame;
    use crate::model::LogicConfig;
    use std::collections::HashMap;

    #[test]
    fn builtin_rust_decoders_handle_spi_i2c_uart_and_pwm() {
        let cfg = LogicConfig::default();
        let frame = generate_demo_logic_frame("demo-u3pro16", 1, &cfg);

        // SPI, I2C, UART from default demo decoders
        for dec in &cfg.decoders {
            let track = decode_builtin(&frame, dec).expect("builtin decode");
            assert!(!track.rows.is_empty(), "empty rows for {}", dec.decoder_id);
            let total: usize = track.rows.iter().map(|r| r.annotations.len()).sum();
            assert!(total > 0, "no annotations for {}", dec.decoder_id);
        }

        // PWM on D8 (PWM_OUT)
        let pwm_dec = ActiveDecoder {
            id: "dec-pwm".into(),
            decoder_id: "pwm".into(),
            channels: HashMap::from([("pwm".into(), 8)]),
            options: HashMap::new(),
        };
        let pwm_track = decode_builtin(&frame, &pwm_dec).expect("pwm decode");
        assert_eq!(pwm_track.rows.len(), 3);
        assert!(!pwm_track.rows[0].annotations.is_empty());
    }
}
