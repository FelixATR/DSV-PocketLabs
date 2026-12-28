use std::collections::BTreeMap;
use std::fmt::Write;

use crate::model::{LogicFrame, ScopeFrame};

/// Exports a `LogicFrame` as an IEEE 1364 Value Change Dump (`.vcd`) file
/// compatible with GTKWave, PulseView, and Surfer.
pub fn export_logic_vcd(frame: &LogicFrame) -> String {
    let (timescale_str, ns_per_tick) = pick_vcd_timescale(frame.sample_rate_hz);
    let mut out = String::with_capacity(4096);

    let _ = writeln!(out, "$version");
    let _ = writeln!(
        out,
        "   DSV-PocketLabs {} ({} Hz, {} samples, trigger @ {})",
        frame.device_id, frame.sample_rate_hz, frame.num_samples, frame.trigger_sample
    );
    let _ = writeln!(out, "$end");
    let _ = writeln!(out, "$timescale {timescale_str} $end");
    let _ = writeln!(out, "$scope module dslogic $end");

    for (idx, lane) in frame.lanes.iter().enumerate() {
        let sym = vcd_symbol(idx);
        let safe_name: String = lane
            .label
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
            .collect();
        let _ = writeln!(out, "$var wire 1 {sym} {safe_name} $end");
    }

    let _ = writeln!(out, "$upscope $end");
    let _ = writeln!(out, "$enddefinitions $end");
    let _ = writeln!(out, "#0");
    let _ = writeln!(out, "$dumpvars");
    for (idx, lane) in frame.lanes.iter().enumerate() {
        let sym = vcd_symbol(idx);
        let _ = writeln!(out, "{}{sym}", lane.initial & 1);
    }
    let _ = writeln!(out, "$end");

    // Merge all channel transitions sorted by sample index
    let mut events: BTreeMap<u32, Vec<(usize, u8)>> = BTreeMap::new();
    for (idx, lane) in frame.lanes.iter().enumerate() {
        let mut level = lane.initial & 1;
        for &edge in &lane.edges {
            if edge >= frame.num_samples {
                break;
            }
            level ^= 1;
            events.entry(edge).or_default().push((idx, level));
        }
    }

    let rate = frame.sample_rate_hz.max(1) as f64;
    let mut last_tick: u64 = 0;
    for (sample, changes) in events {
        let time_ns = (sample as f64) * 1e9 / rate;
        let tick = (time_ns / ns_per_tick).round() as u64;
        let emit_tick = tick.max(last_tick);
        last_tick = emit_tick;
        let _ = writeln!(out, "#{emit_tick}");
        for (idx, level) in changes {
            let sym = vcd_symbol(idx);
            let _ = writeln!(out, "{level}{sym}");
        }
    }

    let end_ns = (frame.num_samples as f64) * 1e9 / rate;
    let end_tick = ((end_ns / ns_per_tick).round() as u64).max(last_tick);
    let _ = writeln!(out, "#{end_tick}");
    out
}

/// Exports a `LogicFrame` as a transition-compressed CSV (`sample,time_us,D0,...`)
/// with metadata comments and optional decoded protocol rows.
pub fn export_logic_csv(frame: &LogicFrame) -> String {
    let mut out = String::with_capacity(4096);
    let _ = writeln!(
        out,
        "# DSV-PocketLabs Logic Export, device={}, sample_rate_hz={}, num_samples={}, trigger_sample={}",
        frame.device_id, frame.sample_rate_hz, frame.num_samples, frame.trigger_sample
    );

    out.push_str("sample,time_us");
    for lane in &frame.lanes {
        let _ = write!(out, ",{}", lane.label.replace(',', "_"));
    }
    out.push('\n');

    let mut events: BTreeMap<u32, Vec<(usize, u8)>> = BTreeMap::new();
    for (idx, lane) in frame.lanes.iter().enumerate() {
        let mut level = lane.initial & 1;
        for &edge in &lane.edges {
            if edge >= frame.num_samples {
                break;
            }
            level ^= 1;
            events.entry(edge).or_default().push((idx, level));
        }
    }

    let rate = frame.sample_rate_hz.max(1) as f64;
    let mut state: Vec<u8> = frame.lanes.iter().map(|l| l.initial & 1).collect();

    let emit_row = |buf: &mut String, sample: u32, st: &[u8]| {
        let time_us = ((sample as f64) - (frame.trigger_sample as f64)) * 1e6 / rate;
        let _ = write!(buf, "{sample},{time_us:.4}");
        for &b in st {
            let _ = write!(buf, ",{b}");
        }
        buf.push('\n');
    };

    emit_row(&mut out, 0, &state);
    for (sample, changes) in events {
        for (idx, level) in changes {
            state[idx] = level;
        }
        if sample > 0 {
            emit_row(&mut out, sample, &state);
        }
    }
    if frame.num_samples > 1 {
        emit_row(&mut out, frame.num_samples - 1, &state);
    }

    if !frame.decoded.is_empty() {
        let _ = writeln!(out, "# Decoded Protocol Annotations");
        let _ = writeln!(out, "# decoder,row,start_sample,end_sample,text");
        for track in &frame.decoded {
            for row in &track.rows {
                for ann in &row.annotations {
                    let clean = ann.text.replace(',', ";");
                    let _ = writeln!(
                        out,
                        "# {},{},{},{},{}",
                        track.decoder_id,
                        row.label.replace(',', ";"),
                        ann.ss,
                        ann.es,
                        clean
                    );
                }
            }
        }
    }

    out
}

/// Exports a `LogicFrame` as a valid **sigrok `.sr` session archive** (uncompressed ZIP)
/// that opens directly in PulseView and `sigrok-cli`.
pub fn export_logic_sr(frame: &LogicFrame) -> Vec<u8> {
    let ch_count = frame.lanes.len().max(1);
    let unitsize: usize = if ch_count <= 8 { 1 } else { 2 };
    let n = frame.num_samples as usize;

    // Reconstruct dense little-endian bitmask buffer (`logic-1-1`)
    let mut logic_bytes = vec![0u8; n * unitsize];
    for (bit_idx, lane) in frame.lanes.iter().enumerate() {
        let mut level = lane.initial & 1;
        let mut edge_pos = 0usize;
        let byte_off = bit_idx / 8;
        let bit_mask = 1u8 << (bit_idx % 8);

        for s in 0..n {
            while edge_pos < lane.edges.len() && (lane.edges[edge_pos] as usize) <= s {
                level ^= 1;
                edge_pos += 1;
            }
            if level != 0 {
                logic_bytes[s * unitsize + byte_off] |= bit_mask;
            }
        }
    }

    let mut metadata = String::new();
    let _ = writeln!(metadata, "[global]");
    let _ = writeln!(metadata, "sigrok version=0.5.2");
    let _ = writeln!(metadata);
    let _ = writeln!(metadata, "[device 1]");
    let _ = writeln!(metadata, "capturefile=logic-1");
    let _ = writeln!(metadata, "total probes={}", frame.lanes.len());
    let _ = writeln!(metadata, "samplerate={}", format_sr_rate(frame.sample_rate_hz));
    let _ = writeln!(metadata, "total analog=0");
    for (i, lane) in frame.lanes.iter().enumerate() {
        let _ = writeln!(metadata, "probe{}={}", i + 1, lane.label);
    }
    let _ = writeln!(metadata, "unitsize={unitsize}");

    build_store_zip(&[
        ("version", b"2"),
        ("metadata", metadata.as_bytes()),
        ("logic-1-1", &logic_bytes),
    ])
}

/// Exports a `ScopeFrame` as CSV with time axis (relative to trigger center),
/// min/mid/max millivolt columns per channel, and measurement metadata.
pub fn export_scope_csv(frame: &ScopeFrame) -> String {
    let mut out = String::with_capacity(8192);
    let _ = writeln!(
        out,
        "# DSV-PocketLabs Scope Export, device={}, sample_rate_hz={}, timebase_ns={}, buckets={}",
        frame.device_id, frame.sample_rate_hz, frame.timebase_ns, frame.buckets
    );
    for tr in &frame.traces {
        let m = &tr.measurements;
        let _ = writeln!(
            out,
            "# CH{}: Vpp={:.2}mV, Vrms={:.2}mV, Vmin={:.2}mV, Vmax={:.2}mV, Freq={:.2}Hz",
            tr.channel + 1,
            m.vpp_mv,
            m.vrms_mv,
            m.vmin_mv,
            m.vmax_mv,
            m.freq_hz
        );
    }

    out.push_str("bucket,time_us");
    for tr in &frame.traces {
        let ch = tr.channel + 1;
        let _ = write!(out, ",ch{ch}_min_mv,ch{ch}_mid_mv,ch{ch}_max_mv");
    }
    out.push('\n');

    let total_us = (frame.timebase_ns as f64) * 10.0 * 1e-3;
    let n = frame
        .traces
        .iter()
        .map(|t| t.min_mv.len().min(t.max_mv.len()))
        .min()
        .unwrap_or(0);

    for i in 0..n {
        let norm = if n > 1 {
            (i as f64) / ((n - 1) as f64) - 0.5
        } else {
            0.0
        };
        let t_us = norm * total_us;
        let _ = write!(out, "{i},{t_us:.4}");
        for tr in &frame.traces {
            let lo = tr.min_mv[i];
            let hi = tr.max_mv[i];
            let mid = (lo + hi) * 0.5;
            let _ = write!(out, ",{lo:.3},{mid:.3},{hi:.3}");
        }
        out.push('\n');
    }

    out
}

fn vcd_symbol(idx: usize) -> char {
    (b'!' + (idx as u8 % 93)) as char
}

fn pick_vcd_timescale(sample_rate_hz: u64) -> (&'static str, f64) {
    if sample_rate_hz >= 100_000_000 {
        ("1 ns", 1.0)
    } else if sample_rate_hz >= 10_000_000 {
        ("10 ns", 10.0)
    } else if sample_rate_hz >= 1_000_000 {
        ("100 ns", 100.0)
    } else {
        ("1 us", 1000.0)
    }
}

fn format_sr_rate(hz: u64) -> String {
    if hz >= 1_000_000_000 && hz % 1_000_000_000 == 0 {
        format!("{} GHz", hz / 1_000_000_000)
    } else if hz >= 1_000_000 && hz % 1_000_000 == 0 {
        format!("{} MHz", hz / 1_000_000)
    } else if hz >= 1_000 && hz % 1_000 == 0 {
        format!("{} kHz", hz / 1_000)
    } else {
        format!("{hz} Hz")
    }
}

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Builds a standard uncompressed (STORE, method 0) ZIP archive in memory with zero external crates.
fn build_store_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();

    for &(name, data) in files {
        let local_offset = out.len() as u32;
        let crc = crc32_ieee(data);
        let size = data.len() as u32;
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len() as u16;

        // Local file header (30 bytes + name)
        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // method = STORE
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        // Central directory file header (46 bytes + name)
        central.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0u16.to_le_bytes()); // flags
        central.extend_from_slice(&0u16.to_le_bytes()); // method = STORE
        central.extend_from_slice(&0u16.to_le_bytes()); // mod time
        central.extend_from_slice(&0u16.to_le_bytes()); // mod date
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central.extend_from_slice(&0u16.to_le_bytes()); // disk start
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&local_offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }

    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    let count = files.len() as u16;
    out.extend_from_slice(&central);

    // End of Central Directory (22 bytes)
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{LogicLaneFrame, ScopeMeasurements, ScopeTraceFrame};

    fn sample_logic_frame() -> LogicFrame {
        LogicFrame {
            device_id: "usb-u3pro16".into(),
            sequence: 1,
            timestamp_ms: 1000,
            sample_rate_hz: 1_000_000,
            num_samples: 10,
            trigger_sample: 2,
            lanes: vec![
                LogicLaneFrame {
                    channel: 0,
                    label: "D0".into(),
                    initial: 0,
                    edges: vec![2, 6],
                },
                LogicLaneFrame {
                    channel: 2,
                    label: "D2".into(),
                    initial: 1,
                    edges: vec![4],
                },
            ],
            decoded: Vec::new(),
        }
    }

    #[test]
    fn logic_vcd_contains_header_vars_and_edges() {
        let vcd = export_logic_vcd(&sample_logic_frame());
        assert!(vcd.contains("$timescale 100 ns $end"));
        assert!(vcd.contains("$var wire 1 ! D0 $end"));
        assert!(vcd.contains("$var wire 1 \" D2 $end"));
        assert!(vcd.contains("#20\n1!"));
        assert!(vcd.contains("#40\n0\""));
        assert!(vcd.contains("#60\n0!"));
    }

    #[test]
    fn logic_csv_emits_transitions_and_trigger_relative_time() {
        let csv = export_logic_csv(&sample_logic_frame());
        assert!(csv.contains("sample,time_us,D0,D2"));
        assert!(csv.contains("0,-2.0000,0,1"));
        assert!(csv.contains("2,0.0000,1,1"));
        assert!(csv.contains("4,2.0000,1,0"));
        assert!(csv.contains("6,4.0000,0,0"));
    }

    #[test]
    fn logic_sr_is_valid_zip_with_sigrok_entries() {
        let zip = export_logic_sr(&sample_logic_frame());
        assert_eq!(&zip[0..4], b"PK\x03\x04");
        assert!(zip.windows(8).any(|w| w == b"metadata"));
        assert!(zip.windows(9).any(|w| w == b"logic-1-1"));
        // Verify EOCD signature near end
        assert_eq!(&zip[zip.len() - 22..zip.len() - 18], b"PK\x05\x06");
        // Check CRC-32 standard test vector ("123456789" -> 0xCBF43926)
        assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn scope_csv_emits_headers_and_mv_columns() {
        let frame = ScopeFrame {
            device_id: "usb-u3p100".into(),
            sequence: 1,
            timestamp_ms: 1000,
            sample_rate_hz: 5_000_000,
            timebase_ns: 500_000,
            buckets: 2,
            trigger_bucket: 1,
            traces: vec![ScopeTraceFrame {
                channel: 1,
                min_mv: vec![-10.0, 2990.0],
                max_mv: vec![10.0, 3010.0],
                measurements: ScopeMeasurements {
                    vpp_mv: 3000.0,
                    vrms_mv: 2120.0,
                    vmin_mv: -10.0,
                    vmax_mv: 3010.0,
                    freq_hz: 1000.0,
                },
                fft: None,
            }],
        };
        let csv = export_scope_csv(&frame);
        assert!(csv.contains("bucket,time_us,ch2_min_mv,ch2_mid_mv,ch2_max_mv"));
        assert!(csv.contains("0,-2500.0000,-10.000,0.000,10.000"));
        assert!(csv.contains("1,2500.0000,2990.000,3000.000,3010.000"));
    }
}
