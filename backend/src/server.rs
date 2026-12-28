use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::json;
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};

use crate::decoders::DecoderEngine;
use crate::export::{export_logic_csv, export_logic_sr, export_logic_vcd, export_scope_csv};
use crate::model::{ControlAction, ControlRequest, DeviceConfig, DeviceKind, WsClientMessage};
use crate::session::SessionManager;

#[derive(Clone)]
pub struct AppState {
    pub sessions: Arc<SessionManager>,
    pub decoders: Arc<DecoderEngine>,
}

pub fn build_router(state: AppState, frontend_dist: Option<PathBuf>) -> Router {
    let api = Router::new()
        .route("/api/health", get(health))
        .route("/api/firmware", get(firmware_inventory))
        .route("/api/decoders", get(list_decoders))
        .route("/api/devices", get(list_devices))
        .route("/api/devices/rescan", post(rescan_devices))
        .route("/api/devices/{id}/control", post(control_device))
        .route("/api/devices/{id}/config", post(configure_device))
        .route("/api/devices/{id}/export", get(export_capture))
        .route("/api/arm-all", post(arm_all))
        .route("/api/stop-all", post(stop_all))
        .route("/ws/devices/{id}", get(ws_device))
        .layer(CorsLayer::permissive())
        .with_state(state);

    if let Some(dist_dir) = frontend_dist {
        if dist_dir.is_dir() {
            let index = dist_dir.join("index.html");
            return api.fallback_service(ServeDir::new(dist_dir).fallback(ServeFile::new(index)));
        }
    }

    api
}

async fn health() -> impl IntoResponse {
    Json(json!({
        "status": "ok",
        "service": "dsv-pocketlabs-backend",
        "version": env!("CARGO_PKG_VERSION")
    }))
}

async fn firmware_inventory(State(state): State<AppState>) -> impl IntoResponse {
    Json(state.sessions.firmware_inventory())
}

async fn list_decoders(State(state): State<AppState>) -> impl IntoResponse {
    let eng = state.decoders.clone();
    match tokio::task::spawn_blocking(move || eng.catalog()).await {
        Ok(resp) => (StatusCode::OK, Json(json!(resp))),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err.to_string() })),
        ),
    }
}

async fn list_devices(State(state): State<AppState>) -> impl IntoResponse {
    Json(state.sessions.list_devices().await)
}

async fn rescan_devices(State(state): State<AppState>) -> impl IntoResponse {
    match state.sessions.rescan_usb().await {
        Ok(devices) => (StatusCode::OK, Json(json!({ "devices": devices }))),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err })),
        ),
    }
}

async fn control_device(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ControlRequest>,
) -> impl IntoResponse {
    match state.sessions.apply_control(&id, req.action).await {
        Ok(info) => (StatusCode::OK, Json(json!(info))),
        Err(err) => (StatusCode::NOT_FOUND, Json(json!({ "error": err }))),
    }
}

async fn configure_device(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(cfg): Json<DeviceConfig>,
) -> impl IntoResponse {
    match state.sessions.apply_config(&id, cfg).await {
        Ok(updated) => (StatusCode::OK, Json(json!(updated))),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))),
    }
}

#[derive(Deserialize)]
struct ExportQuery {
    format: Option<String>,
}

async fn export_capture(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ExportQuery>,
) -> impl IntoResponse {
    let Some(session) = state.sessions.get_session(&id).await else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("Unknown device: {id}") })),
        )
            .into_response();
    };

    let format = query
        .format
        .unwrap_or_else(|| match session.kind {
            DeviceKind::LogicU3Pro16 => "vcd".into(),
            DeviceKind::ScopeU3P100 => "csv".into(),
        })
        .to_ascii_lowercase();

    let safe_id: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();

    match session.kind {
        DeviceKind::LogicU3Pro16 => {
            if session.last_logic_frame.read().await.is_none() && session.is_demo {
                session
                    .emit_one_frame(
                        state.sessions.firmware_store(),
                        state.sessions.decoder_engine(),
                    )
                    .await;
            }
            let Some(frame) = session.last_logic_frame.read().await.clone() else {
                return (
                    StatusCode::NOT_FOUND,
                    Json(json!({ "error": "No logic capture available yet; run a capture first." })),
                )
                    .into_response();
            };

            let (content_type, ext, bytes): (&str, &str, Vec<u8>) = match format.as_str() {
                "vcd" => (
                    "text/plain; charset=utf-8",
                    "vcd",
                    export_logic_vcd(&frame).into_bytes(),
                ),
                "csv" => (
                    "text/csv; charset=utf-8",
                    "csv",
                    export_logic_csv(&frame).into_bytes(),
                ),
                "sr" => ("application/zip", "sr", export_logic_sr(&frame)),
                _ => {
                    return (
                        StatusCode::BAD_REQUEST,
                        Json(json!({ "error": format!("Unsupported logic export format '{format}'. Use vcd, csv, or sr.") })),
                    )
                        .into_response();
                }
            };

            let filename = format!("{safe_id}-capture-{}.{ext}", frame.sequence);
            let mut headers = HeaderMap::new();
            headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
            if let Ok(disp) = HeaderValue::from_str(&format!("attachment; filename=\"{filename}\""))
            {
                headers.insert(header::CONTENT_DISPOSITION, disp);
            }
            (StatusCode::OK, headers, bytes).into_response()
        }
        DeviceKind::ScopeU3P100 => {
            if session.last_scope_frame.read().await.is_none() && session.is_demo {
                session
                    .emit_one_frame(
                        state.sessions.firmware_store(),
                        state.sessions.decoder_engine(),
                    )
                    .await;
            }
            let Some(frame) = session.last_scope_frame.read().await.clone() else {
                return (
                    StatusCode::NOT_FOUND,
                    Json(json!({ "error": "No scope capture available yet; run a capture first." })),
                )
                    .into_response();
            };

            if format != "csv" {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": format!("Unsupported scope export format '{format}'. Use csv.") })),
                )
                    .into_response();
            }

            let bytes = export_scope_csv(&frame).into_bytes();
            let filename = format!("{safe_id}-capture-{}.csv", frame.sequence);
            let mut headers = HeaderMap::new();
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/csv; charset=utf-8"),
            );
            if let Ok(disp) = HeaderValue::from_str(&format!("attachment; filename=\"{filename}\""))
            {
                headers.insert(header::CONTENT_DISPOSITION, disp);
            }
            (StatusCode::OK, headers, bytes).into_response()
        }
    }
}

async fn arm_all(State(state): State<AppState>) -> impl IntoResponse {
    Json(state.sessions.control_all(ControlAction::Run).await)
}

async fn stop_all(State(state): State<AppState>) -> impl IntoResponse {
    Json(state.sessions.control_all(ControlAction::Stop).await)
}

async fn ws_device(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_ws_device(socket, state, id))
}

async fn handle_ws_device(socket: WebSocket, state: AppState, id: String) {
    let Some(session) = state.sessions.get_session(&id).await else {
        return;
    };

    let (mut sender, mut receiver) = socket.split();
    let mut rx = session.tx.subscribe();

    // Send initial state snapshot and (for demo devices) one initial frame right away
    let initial_state = session.state_message(state.sessions.firmware_store()).await;
    if let Ok(text) = serde_json::to_string(&initial_state) {
        if sender.send(Message::Text(text.into())).await.is_err() {
            return;
        }
    }
    if session.is_demo {
        session
            .emit_one_frame(
                state.sessions.firmware_store(),
                state.sessions.decoder_engine(),
            )
            .await;
    }

    let send_task = tokio::spawn(async move {
        while let Ok(msg) = rx.recv().await {
            if let Ok(text) = serde_json::to_string(&msg) {
                if sender.send(Message::Text(text.into())).await.is_err() {
                    break;
                }
            }
        }
    });

    let sessions = state.sessions.clone();
    let id_clone = id.clone();
    let recv_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = receiver.next().await {
            if let Message::Text(text) = msg {
                if let Ok(client_msg) = serde_json::from_str::<WsClientMessage>(&text) {
                    match client_msg {
                        WsClientMessage::Control { action } => {
                            let _ = sessions.apply_control(&id_clone, action).await;
                        }
                        WsClientMessage::Config { config } => {
                            let _ = sessions.apply_config(&id_clone, config).await;
                        }
                    }
                }
            }
        }
    });

    tokio::select! {
        _ = send_task => {},
        _ = recv_task => {},
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::firmware::FirmwareStore;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn http_get(addr: std::net::SocketAddr, path: &str) -> (String, Vec<u8>) {
        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
        let req = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
        stream.write_all(req.as_bytes()).await.expect("write");
        let mut resp = Vec::new();
        stream.read_to_end(&mut resp).await.expect("read");
        let split = resp
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("http headers");
        let head = String::from_utf8_lossy(&resp[..split]).to_string();
        let body = resp[split + 4..].to_vec();
        (head, body)
    }

    #[tokio::test]
    async fn http_api_health_devices_and_exports_work_end_to_end() {
        let firmware = FirmwareStore::discover();
        let decoders = DecoderEngine::discover();
        let sessions = SessionManager::new(firmware, decoders.clone());
        sessions.init_default_sessions().await;

        let app = build_router(AppState { sessions, decoders }, None);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let (h_health, b_health) = http_get(addr, "/api/health").await;
        assert!(h_health.starts_with("HTTP/1.1 200"));
        assert!(String::from_utf8_lossy(&b_health).contains("dsv-pocketlabs-backend"));

        let (h_devs, b_devs) = http_get(addr, "/api/devices").await;
        assert!(h_devs.starts_with("HTTP/1.1 200"));
        let devs_str = String::from_utf8_lossy(&b_devs);
        assert!(devs_str.contains("demo-u3pro16"));
        assert!(devs_str.contains("demo-u3p100"));

        // Logic VCD export
        let (h_vcd, b_vcd) = http_get(addr, "/api/devices/demo-u3pro16/export?format=vcd").await;
        assert!(h_vcd.starts_with("HTTP/1.1 200"));
        assert!(h_vcd.contains(".vcd"));
        assert!(String::from_utf8_lossy(&b_vcd).contains("$enddefinitions $end"));

        // Logic sigrok .sr ZIP export
        let (h_sr, b_sr) = http_get(addr, "/api/devices/demo-u3pro16/export?format=sr").await;
        assert!(h_sr.starts_with("HTTP/1.1 200"));
        assert!(h_sr.contains(".sr"));
        assert_eq!(&b_sr[0..4], b"PK\x03\x04");

        // Scope CSV export
        let (h_csv, b_csv) = http_get(addr, "/api/devices/demo-u3p100/export?format=csv").await;
        assert!(h_csv.starts_with("HTTP/1.1 200"));
        assert!(String::from_utf8_lossy(&b_csv).contains("bucket,time_us,ch1_min_mv"));

        // Invalid export format returns 400
        let (h_bad, _) = http_get(addr, "/api/devices/demo-u3p100/export?format=vcd").await;
        assert!(h_bad.starts_with("HTTP/1.1 400"));

        server_task.abort();
    }
}
