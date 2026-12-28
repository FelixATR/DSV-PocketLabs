mod decoders;
mod demo;
mod dsp;
mod export;
mod firmware;
mod model;
mod server;
mod session;
mod usb;

use std::net::SocketAddr;
use std::path::PathBuf;

use tracing::info;
use tracing_subscriber::EnvFilter;

use crate::decoders::DecoderEngine;
use crate::firmware::FirmwareStore;
use crate::server::{build_router, AppState};
use crate::session::SessionManager;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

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

    let firmware = FirmwareStore::discover();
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

    let app = build_router(AppState { sessions, decoders }, frontend_dist.clone());
    let addr: SocketAddr = format!("{host}:{port}")
        .parse()
        .expect("Invalid DSV_HOST/DSV_PORT bind address");

    info!("DSV-PocketLabs backend listening on http://{addr}");
    if let Some(dir) = frontend_dist {
        info!("Serving built Web UI from {}", dir.display());
    }

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("Failed to bind TCP listener");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("HTTP server error");
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    info!("Shutting down DSV-PocketLabs backend...");
}
