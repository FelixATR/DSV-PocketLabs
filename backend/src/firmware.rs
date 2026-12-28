use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::model::DeviceKind;

pub const DSLOGIC_U3PRO16_SHA256: &str =
    "0ae5a6e52eb9d6db27c3591d3d0df5c34c48c8509d25c65c6ea1f008f622a56e";
pub const DSCOPE_U3P100_SHA256: &str =
    "13fb46a1315b48948fac24df27e6de9330fa1add3182c41a3c1dccff49b4a76a";

#[derive(Debug, Clone, Serialize)]
pub struct FirmwareEntryStatus {
    pub kind: DeviceKind,
    pub filename: String,
    pub expected_sha256: String,
    pub path: Option<String>,
    pub size_bytes: Option<u64>,
    pub verified: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FirmwareInventory {
    pub search_dirs: Vec<String>,
    pub entries: Vec<FirmwareEntryStatus>,
}

#[derive(Debug, Clone)]
pub struct FirmwareStore {
    search_dirs: Vec<PathBuf>,
}

impl FirmwareStore {
    pub fn discover() -> Self {
        let mut dirs = Vec::new();
        if let Ok(env_dir) = std::env::var("DSV_FIRMWARE_DIR") {
            if !env_dir.trim().is_empty() {
                dirs.push(PathBuf::from(env_dir));
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            dirs.push(
                PathBuf::from(home)
                    .join(".local")
                    .join("share")
                    .join("dsv-pocketlabs")
                    .join("firmware"),
            );
        }
        dirs.push(PathBuf::from("reference/DSView/DSView/res"));
        dirs.push(PathBuf::from("../reference/DSView/DSView/res"));

        Self { search_dirs: dirs }
    }

    pub fn with_extra_dir(mut self, dir: PathBuf) -> Self {
        self.search_dirs.insert(0, dir);
        self
    }

    pub fn expected_sha256(kind: DeviceKind) -> &'static str {
        match kind {
            DeviceKind::LogicU3Pro16 => DSLOGIC_U3PRO16_SHA256,
            DeviceKind::ScopeU3P100 => DSCOPE_U3P100_SHA256,
        }
    }

    pub fn check_kind(&self, kind: DeviceKind) -> FirmwareEntryStatus {
        let filename = kind.firmware_filename().to_string();
        let expected = Self::expected_sha256(kind).to_string();

        for dir in &self.search_dirs {
            let candidate = dir.join(&filename);
            if candidate.is_file() {
                return verify_file(kind, &filename, &expected, &candidate);
            }
        }

        FirmwareEntryStatus {
            kind,
            filename,
            expected_sha256: expected,
            path: None,
            size_bytes: None,
            verified: false,
            error: Some("Bitstream not found; run ./scripts/fetch-firmware.sh".into()),
        }
    }

    pub fn inventory(&self) -> FirmwareInventory {
        FirmwareInventory {
            search_dirs: self
                .search_dirs
                .iter()
                .map(|p| p.to_string_lossy().to_string())
                .collect(),
            entries: vec![
                self.check_kind(DeviceKind::LogicU3Pro16),
                self.check_kind(DeviceKind::ScopeU3P100),
            ],
        }
    }

    #[allow(dead_code)]
    pub fn load_verified_bitstream(&self, kind: DeviceKind) -> Result<Vec<u8>, String> {
        let status = self.check_kind(kind);
        if !status.verified {
            return Err(status
                .error
                .unwrap_or_else(|| "Firmware verification failed".into()));
        }
        let path = status
            .path
            .ok_or_else(|| "Firmware path unavailable".to_string())?;
        fs::read(&path).map_err(|e| format!("Failed reading firmware {path}: {e}"))
    }
}

fn verify_file(
    kind: DeviceKind,
    filename: &str,
    expected: &str,
    path: &Path,
) -> FirmwareEntryStatus {
    match fs::read(path) {
        Ok(bytes) => {
            let mut hasher = Sha256::new();
            hasher.update(&bytes);
            let actual = hex::encode(hasher.finalize());
            let verified = actual == expected;
            FirmwareEntryStatus {
                kind,
                filename: filename.to_string(),
                expected_sha256: expected.to_string(),
                path: Some(path.to_string_lossy().to_string()),
                size_bytes: Some(bytes.len() as u64),
                verified,
                error: if verified {
                    None
                } else {
                    Some(format!("SHA-256 mismatch (got {actual})"))
                },
            }
        }
        Err(err) => FirmwareEntryStatus {
            kind,
            filename: filename.to_string(),
            expected_sha256: expected.to_string(),
            path: Some(path.to_string_lossy().to_string()),
            size_bytes: None,
            verified: false,
            error: Some(format!("Unable to read bitstream: {err}")),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_bitstream_reports_not_verified() {
        let store = FirmwareStore {
            search_dirs: vec![PathBuf::from("/tmp/dsv-pocketlabs-nonexistent-dir-99999")],
        };
        let status = store.check_kind(DeviceKind::LogicU3Pro16);
        assert!(!status.verified);
        assert!(status.path.is_none());
        assert!(status.error.unwrap().contains("not found"));
        assert!(store.load_verified_bitstream(DeviceKind::LogicU3Pro16).is_err());
    }

    #[test]
    fn corrupted_bitstream_fails_sha256_verification() {
        let dir = std::env::temp_dir().join("dsv-pocketlabs-fw-test");
        let _ = fs::create_dir_all(&dir);
        let bad_file = dir.join("DSLogicU3Pro16.bin");
        fs::write(&bad_file, b"corrupted-fpga-bitstream").expect("write bad fw");

        let store = FirmwareStore {
            search_dirs: vec![dir.clone()],
        };
        let status = store.check_kind(DeviceKind::LogicU3Pro16);
        assert!(!status.verified);
        assert!(status.error.unwrap().contains("SHA-256 mismatch"));
        assert!(store.load_verified_bitstream(DeviceKind::LogicU3Pro16).is_err());

        let _ = fs::remove_file(&bad_file);
        let _ = fs::remove_dir(&dir);
    }
}
