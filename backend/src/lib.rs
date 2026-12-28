pub mod decoders;
pub mod demo;
pub mod dsp;
pub mod export;
pub mod firmware;
pub mod model;
pub mod rust_decoders;
pub mod server;
pub mod session;
pub mod usb;

#[cfg(target_os = "android")]
pub mod android_jni;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use tracing::info;
use tracing_subscriber::EnvFilter;

use crate::decoders::DecoderEngine;
use crate::firmware::FirmwareStore;
use crate::server::{build_router, AppState};
use crate::session::SessionManager;

static ACTIVE_SESSIONS: OnceLock<Arc<SessionManager>> = OnceLock::new();

pub fn active_sessions() -> Option<&'static Arc<SessionManager>> {
    ACTIVE_SESSIONS.get()
}

pub fn init_logging() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .try_init();
}

pub async fn run_server(
    host: String,
    port: u16,
    frontend_dist: Option<PathBuf>,
    extra_firmware_dir: Option<PathBuf>,
    with_ctrl_c: bool,
) -> Result<(), String> {
    let mut firmware = FirmwareStore::discover();
    if let Some(dir) = extra_firmware_dir {
        firmware = firmware.with_extra_dir(dir);
    }

    let inv = firmware.inventory();
    for entry in &inv.entries {
        info!(
            "Firmware {}: {}",
            entry.filename,
            if entry.verified {
                "VERIFIED"
            } else {
                "MISSING/UNVERIFIED"
            }
        );
    }

    let decoders = DecoderEngine::discover();
    let sessions = SessionManager::new(firmware, decoders.clone());
    sessions.init_default_sessions().await;
    let _ = ACTIVE_SESSIONS.set(sessions.clone());

    let app = build_router(AppState { sessions, decoders }, frontend_dist.clone());
    let addr: SocketAddr = format!("{host}:{port}")
        .parse()
        .map_err(|e| format!("Invalid bind address {host}:{port}: {e}"))?;

    info!("DSV-PocketLabs backend listening on http://{addr}");
    if let Some(dir) = frontend_dist {
        info!("Serving built Web UI from {}", dir.display());
    }

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|e| format!("Failed to bind TCP listener on {addr}: {e}"))?;

    if with_ctrl_c {
        axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = tokio::signal::ctrl_c().await;
                info!("Shutting down DSV-PocketLabs backend...");
            })
            .await
            .map_err(|e| format!("HTTP server error: {e}"))
    } else {
        axum::serve(listener, app)
            .await
            .map_err(|e| format!("HTTP server error: {e}"))
    }
}

pub async fn run_desktop_cli() {
    init_logging();

    let host = std::env::var("DSV_HOST").unwrap_or_else(|_| "0.0.0.0".into());
    let port: u16 = std::env::var("DSV_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8765);

    let frontend_dist = std::env::var("DSV_FRONTEND_DIR")
        .ok()
        .map(PathBuf::from)
        .or_else(|| {
            let candidates = [
                PathBuf::from("frontend/dist"),
                PathBuf::from("../frontend/dist"),
                PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../frontend/dist")),
            ];
            candidates.into_iter().find(|p| p.is_dir())
        });

    if let Err(err) = run_server(host, port, frontend_dist, None, true).await {
        eprintln!("{err}");
        std::process::exit(1);
    }
}
