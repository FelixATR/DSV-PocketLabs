use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};

use crate::decoders::DecoderEngine;
use crate::model::{ControlAction, ControlRequest, DeviceConfig, WsClientMessage};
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
