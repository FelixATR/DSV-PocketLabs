use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use crate::model::{ActiveDecoder, DecodedRow, DecodedTrack, LogicFrame};
use crate::rust_decoders::{builtin_catalog, decode_builtin};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecoderChannelMeta {
    pub id: String,
    pub name: String,
    pub desc: String,
    pub optional: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecoderOptionMeta {
    pub id: String,
    pub desc: String,
    pub default: serde_json::Value,
    pub values: Option<Vec<serde_json::Value>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecoderCatalogEntry {
    pub id: String,
    pub name: String,
    pub longname: String,
    pub desc: String,
    pub channels: Vec<DecoderChannelMeta>,
    pub options: Vec<DecoderOptionMeta>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DecoderStatusResponse {
    pub available: bool,
    pub decoders_dir: Option<String>,
    pub count: usize,
    pub decoders: Vec<DecoderCatalogEntry>,
}

struct WorkerProcess {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Drop for WorkerProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

/// Manages a persistent Python 3 `sigrokdecode` v3 worker running unmodified
/// upstream `sigrokproject/libsigrokdecode/decoders/*/pd.py` protocol decoders.
pub struct DecoderEngine {
    runner_script: Option<PathBuf>,
    decoders_dir: Option<PathBuf>,
    worker: Mutex<Option<WorkerProcess>>,
    catalog_cache: Mutex<Option<Vec<DecoderCatalogEntry>>>,
}

impl DecoderEngine {
    pub fn discover() -> Arc<Self> {
        let runner_script = find_runner_script();
        let decoders_dir = find_decoders_dir();

        if let (Some(ref runner), Some(ref dir)) = (&runner_script, &decoders_dir) {
            info!(
                "Protocol decoder bridge ready: runner={}, decoders={}",
                runner.display(),
                dir.display()
            );
        } else {
            warn!(
                "Upstream sigrok decoders not found (run ./scripts/fetch-decoders.sh). runner={:?}, dir={:?}",
                runner_script, decoders_dir
            );
        }

        Arc::new(Self {
            runner_script,
            decoders_dir,
            worker: Mutex::new(None),
            catalog_cache: Mutex::new(None),
        })
    }

    fn ensure_worker_locked<'a>(
        &self,
        guard: &'a mut Option<WorkerProcess>,
    ) -> Result<&'a mut WorkerProcess, String> {
        if guard.is_none() {
            let runner = self
                .runner_script
                .as_ref()
                .ok_or_else(|| "srd_runner.py not found".to_string())?;
            let dir = self
                .decoders_dir
                .as_ref()
                .ok_or_else(|| {
                    "Upstream sigrok decoders directory not found; run ./scripts/fetch-decoders.sh"
                        .to_string()
                })?;

            let mut child = Command::new("python3")
                .arg(runner)
                .arg("--worker")
                .arg(dir)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::inherit())
                .spawn()
                .map_err(|e| format!("Failed spawning python3 decoder worker: {e}"))?;

            let stdin = child
                .stdin
                .take()
                .ok_or_else(|| "Failed to open worker stdin".to_string())?;
            let stdout = child
                .stdout
                .take()
                .ok_or_else(|| "Failed to open worker stdout".to_string())?;

            *guard = Some(WorkerProcess {
                child,
                stdin,
                stdout: BufReader::new(stdout),
            });
        }
        Ok(guard.as_mut().unwrap())
    }

    fn send_rpc(&self, req: &serde_json::Value) -> Result<serde_json::Value, String> {
        let mut guard = self
            .worker
            .lock()
            .map_err(|_| "Decoder worker mutex poisoned".to_string())?;

        // Attempt once, and retry once if the worker died unexpectedly
        for attempt in 0..2 {
            let worker = self.ensure_worker_locked(&mut guard)?;
            let line = serde_json::to_string(req).map_err(|e| e.to_string())?;
            if writeln!(worker.stdin, "{line}").is_err() || worker.stdin.flush().is_err() {
                *guard = None;
                if attempt == 0 {
                    continue;
                }
                return Err("Failed writing to decoder worker".into());
            }

            let mut resp_line = String::new();
            match worker.stdout.read_line(&mut resp_line) {
                Ok(0) | Err(_) => {
                    *guard = None;
                    if attempt == 0 {
                        continue;
                    }
                    return Err("Decoder worker closed unexpectedly".into());
                }
                Ok(_) => {
                    return serde_json::from_str(&resp_line)
                        .map_err(|e| format!("Invalid JSON from decoder worker: {e}"));
                }
            }
        }
        Err("Decoder worker unavailable".into())
    }

    pub fn catalog(&self) -> DecoderStatusResponse {
        if let Ok(cache) = self.catalog_cache.lock() {
            if let Some(ref decoders) = *cache {
                return DecoderStatusResponse {
                    available: !decoders.is_empty(),
                    decoders_dir: self
                        .decoders_dir
                        .as_ref()
                        .map(|p| p.to_string_lossy().to_string()),
                    count: decoders.len(),
                    decoders: decoders.clone(),
                };
            }
        }

        let resp = self.send_rpc(&serde_json::json!({ "cmd": "list" }));
        let mut decoders: Vec<DecoderCatalogEntry> = match resp {
            Ok(v) if v.get("ok").and_then(|x| x.as_bool()) == Some(true) => {
                serde_json::from_value(v.get("decoders").cloned().unwrap_or_default())
                    .unwrap_or_default()
            }
            _ => Vec::new(),
        };

        // Fall back to pure-Rust built-in decoders (PWM, SPI, I2C, UART) on Android
        // or whenever upstream Python sigrok decoders are not installed.
        if decoders.is_empty() {
            decoders = builtin_catalog();
        }

        if let Ok(mut cache) = self.catalog_cache.lock() {
            *cache = Some(decoders.clone());
        }

        DecoderStatusResponse {
            available: !decoders.is_empty(),
            decoders_dir: self
                .decoders_dir
                .as_ref()
                .map(|p| p.to_string_lossy().to_string()),
            count: decoders.len(),
            decoders,
        }
    }

    pub fn decode_logic_frame(&self, frame: &LogicFrame, active: &[ActiveDecoder]) -> Vec<DecodedTrack> {
        if active.is_empty() {
            return Vec::new();
        }

        if self.decoders_dir.is_none() || self.runner_script.is_none() {
            return active
                .iter()
                .filter_map(|dec| decode_builtin(frame, dec))
                .collect();
        }

        let lane_map: HashMap<u8, (&u8, &[u32])> = frame
            .lanes
            .iter()
            .map(|l| (l.channel, (&l.initial, l.edges.as_slice())))
            .collect();

        let mut tracks = Vec::with_capacity(active.len());

        for dec in active {
            let mut ch_payload = serde_json::Map::new();
            for (sig_name, &ch_idx) in &dec.channels {
                if let Some((&initial, edges)) = lane_map.get(&ch_idx) {
                    ch_payload.insert(
                        sig_name.clone(),
                        serde_json::json!({
                            "initial": initial,
                            "edges": edges,
                        }),
                    );
                }
            }

            if ch_payload.is_empty() {
                continue;
            }

            let req = serde_json::json!({
                "decoder_id": dec.decoder_id,
                "sample_rate_hz": frame.sample_rate_hz,
                "num_samples": frame.num_samples,
                "channels": ch_payload,
                "options": dec.options,
                "include_bits": false,
                "max_annotations": 400,
            });

            match self.send_rpc(&req) {
                Ok(v) if v.get("ok").and_then(|x| x.as_bool()) == Some(true) => {
                    if let Some(res) = v.get("result") {
                        let name = res
                            .get("name")
                            .and_then(|x| x.as_str())
                            .unwrap_or(&dec.decoder_id)
                            .to_string();
                        let rows: Vec<DecodedRow> = res
                            .get("rows")
                            .and_then(|r| serde_json::from_value(r.clone()).ok())
                            .unwrap_or_default();
                        let error = res
                            .get("error")
                            .and_then(|e| e.as_str())
                            .map(|s| s.to_string());
                        tracks.push(DecodedTrack {
                            id: dec.id.clone(),
                            decoder_id: dec.decoder_id.clone(),
                            name,
                            rows,
                            error,
                        });
                    }
                }
                Ok(v) => {
                    let err = v
                        .get("error")
                        .and_then(|e| e.as_str())
                        .unwrap_or("Decoder failed")
                        .to_string();
                    tracks.push(DecodedTrack {
                        id: dec.id.clone(),
                        decoder_id: dec.decoder_id.clone(),
                        name: dec.decoder_id.clone(),
                        rows: Vec::new(),
                        error: Some(err),
                    });
                }
                Err(err) => {
                    tracks.push(DecodedTrack {
                        id: dec.id.clone(),
                        decoder_id: dec.decoder_id.clone(),
                        name: dec.decoder_id.clone(),
                        rows: Vec::new(),
                        error: Some(err),
                    });
                }
            }
        }

        tracks
    }
}

fn find_runner_script() -> Option<PathBuf> {
    let candidates = [
        PathBuf::from("backend/decoders/srd_runner.py"),
        PathBuf::from("decoders/srd_runner.py"),
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/decoders/srd_runner.py")),
    ];
    candidates.into_iter().find(|p| p.is_file())
}

fn find_decoders_dir() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(env_dir) = std::env::var("DSV_DECODERS_DIR") {
        if !env_dir.trim().is_empty() {
            candidates.push(PathBuf::from(env_dir));
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        candidates.push(
            PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("dsv-pocketlabs")
                .join("decoders"),
        );
    }
    candidates.push(PathBuf::from("reference/libsigrokdecode/decoders"));
    candidates.push(PathBuf::from("../reference/libsigrokdecode/decoders"));
    candidates.push(PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../reference/libsigrokdecode/decoders"
    )));
    candidates.into_iter().find(|p| p.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::generate_demo_logic_frame;
    use crate::model::LogicConfig;

    #[test]
    fn decodes_spi_i2c_uart_from_demo_logic_frame() {
        let engine = DecoderEngine::discover();
        let cat = engine.catalog();
        assert!(cat.count >= 50, "expected upstream sigrok decoders, got {}", cat.count);

        let cfg = LogicConfig::default();
        let frame = generate_demo_logic_frame("demo-u3pro16", 1, &cfg);
        let tracks = engine.decode_logic_frame(&frame, &cfg.decoders);

        assert_eq!(tracks.len(), 3, "expected SPI, I2C, UART tracks");
        for t in &tracks {
            assert!(t.error.is_none(), "decoder {} error: {:?}", t.decoder_id, t.error);
            assert!(
                !t.rows.is_empty(),
                "decoder {} produced no decoded rows",
                t.decoder_id
            );
        }

        // Verify SPI decoded MOSI 9F and A5
        let spi_texts: Vec<&str> = tracks[0]
            .rows
            .iter()
            .flat_map(|r| r.annotations.iter().map(|a| a.text.as_str()))
            .collect();
        assert!(spi_texts.contains(&"9F"), "SPI texts: {:?}", spi_texts);
        assert!(spi_texts.contains(&"A5"), "SPI texts: {:?}", spi_texts);

        // Verify I2C decoded Start, Address write 50, Data write CA, Stop
        let i2c_texts: Vec<&str> = tracks[1]
            .rows
            .iter()
            .flat_map(|r| r.annotations.iter().map(|a| a.short_text.as_str()))
            .collect();
        assert!(i2c_texts.contains(&"S"), "I2C texts: {:?}", i2c_texts);
        assert!(i2c_texts.contains(&"50"), "I2C texts: {:?}", i2c_texts);
        assert!(i2c_texts.contains(&"CA"), "I2C texts: {:?}", i2c_texts);
        assert!(i2c_texts.contains(&"P"), "I2C texts: {:?}", i2c_texts);

        // Verify UART decoded D, S, V
        let uart_texts: Vec<&str> = tracks[2]
            .rows
            .iter()
            .flat_map(|r| r.annotations.iter().map(|a| a.short_text.as_str()))
            .collect();
        assert!(uart_texts.contains(&"D"), "UART texts: {:?}", uart_texts);
        assert!(uart_texts.contains(&"S"), "UART texts: {:?}", uart_texts);
        assert!(uart_texts.contains(&"V"), "UART texts: {:?}", uart_texts);
    }
}
