use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{broadcast, RwLock};
use tracing::{info, warn};

use crate::demo::{generate_demo_logic_frame, generate_demo_scope_frame};
use crate::firmware::{FirmwareInventory, FirmwareStore};
use crate::model::{
    supported_modes_for, ControlAction, DeviceConfig, DeviceInfo, DeviceKind, LogicConfig,
    ScopeConfig, UsbSpeed, WsServerMessage, DSL_VENDOR_ID,
};
use crate::usb::scan_supported_usb_devices;

pub struct DeviceSession {
    pub id: String,
    pub kind: DeviceKind,
    pub name: String,
    pub is_demo: bool,
    pub vid: u16,
    pub pid: u16,
    pub usb_speed: UsbSpeed,
    pub bus: Option<u8>,
    pub address: Option<u8>,
    pub running: AtomicBool,
    pub single_shot: AtomicBool,
    pub seq: AtomicU64,
    pub config: RwLock<DeviceConfig>,
    pub tx: broadcast::Sender<WsServerMessage>,
}

impl DeviceSession {
    pub fn new(
        id: String,
        kind: DeviceKind,
        name: String,
        is_demo: bool,
        usb_speed: UsbSpeed,
        bus: Option<u8>,
        address: Option<u8>,
        start_running: bool,
    ) -> Arc<Self> {
        let (tx, _) = broadcast::channel(64);
        let default_cfg = match kind {
            DeviceKind::LogicU3Pro16 => DeviceConfig::Logic(LogicConfig::default()),
            DeviceKind::ScopeU3P100 => DeviceConfig::Scope(ScopeConfig::default()),
        };

        Arc::new(Self {
            id,
            kind,
            name,
            is_demo,
            vid: DSL_VENDOR_ID,
            pid: kind.product_id(),
            usb_speed,
            bus,
            address,
            running: AtomicBool::new(start_running),
            single_shot: AtomicBool::new(false),
            seq: AtomicU64::new(0),
            config: RwLock::new(default_cfg),
            tx,
        })
    }

    pub fn info(&self, firmware: &FirmwareStore) -> DeviceInfo {
        let fw = firmware.check_kind(self.kind);
        DeviceInfo {
            id: self.id.clone(),
            kind: self.kind,
            name: self.name.clone(),
            is_demo: self.is_demo,
            vid: self.vid,
            pid: self.pid,
            usb_speed: self.usb_speed,
            usb_speed_label: self.usb_speed.label().to_string(),
            bus: self.bus,
            address: self.address,
            firmware_file: self.kind.firmware_filename().to_string(),
            firmware_ready: fw.verified,
            running: self.running.load(Ordering::Relaxed),
            supported_modes: supported_modes_for(self.kind, self.usb_speed),
        }
    }

    pub async fn state_message(&self, firmware: &FirmwareStore) -> WsServerMessage {
        let cfg = self.config.read().await.clone();
        WsServerMessage::State {
            info: self.info(firmware),
            config: cfg,
        }
    }

    pub async fn emit_one_frame(&self) {
        let seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let cfg = self.config.read().await.clone();

        if !self.is_demo {
            // Milestone 2 wires live FX3/FPGA register & bulk transfer engine here.
            let _ = self.tx.send(WsServerMessage::Notice {
                level: "info".into(),
                message: format!(
                    "{} detected on {}. Live FPGA capture engine arrives in Milestone 2.",
                    self.name,
                    self.usb_speed.label()
                ),
            });
            return;
        }

        let msg = match cfg {
            DeviceConfig::Scope(sc) => {
                WsServerMessage::ScopeFrame(generate_demo_scope_frame(&self.id, seq, &sc))
            }
            DeviceConfig::Logic(lc) => {
                WsServerMessage::LogicFrame(generate_demo_logic_frame(&self.id, seq, &lc))
            }
        };
        let _ = self.tx.send(msg);
    }
}

pub struct SessionManager {
    firmware: FirmwareStore,
    sessions: RwLock<HashMap<String, Arc<DeviceSession>>>,
}

impl SessionManager {
    pub fn new(firmware: FirmwareStore) -> Arc<Self> {
        Arc::new(Self {
            firmware,
            sessions: RwLock::new(HashMap::new()),
        })
    }

    pub async fn init_default_sessions(self: &Arc<Self>) {
        // Always register built-in demo devices so both instruments work immediately
        // (even remotely or when hardware is unplugged).
        let demo_scope = DeviceSession::new(
            "demo-u3p100".into(),
            DeviceKind::ScopeU3P100,
            "DSCope U3P100 (Demo)".into(),
            true,
            UsbSpeed::Simulated,
            None,
            None,
            true,
        );
        let demo_logic = DeviceSession::new(
            "demo-u3pro16".into(),
            DeviceKind::LogicU3Pro16,
            "DSLogic U3Pro16 (Demo)".into(),
            true,
            UsbSpeed::Simulated,
            None,
            None,
            true,
        );

        self.register_session(demo_scope).await;
        self.register_session(demo_logic).await;
        let _ = self.rescan_usb().await;
    }

    async fn register_session(self: &Arc<Self>, session: Arc<DeviceSession>) {
        let id = session.id.clone();
        {
            let mut map = self.sessions.write().await;
            if map.contains_key(&id) {
                return;
            }
            map.insert(id.clone(), session.clone());
        }

        let manager = Arc::clone(self);
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_millis(65));
            loop {
                interval.tick().await;
                // Stop task if session was removed during rescan
                if !manager.sessions.read().await.contains_key(&session.id) {
                    break;
                }
                if session.tx.receiver_count() == 0 {
                    continue;
                }
                let is_running = session.running.load(Ordering::Relaxed);
                let is_single = session.single_shot.swap(false, Ordering::Relaxed);
                if is_running || is_single {
                    session.emit_one_frame().await;
                    if is_single && !is_running {
                        let _ = session
                            .tx
                            .send(session.state_message(&manager.firmware).await);
                    }
                }
            }
        });
    }

    pub async fn rescan_usb(self: &Arc<Self>) -> Result<Vec<DeviceInfo>, String> {
        match scan_supported_usb_devices() {
            Ok(found) => {
                let mut active_usb_ids = Vec::new();
                for dev in found {
                    active_usb_ids.push(dev.id.clone());
                    let label = format!("{} ({})", dev.kind.display_name(), dev.usb_speed.label());
                    info!(
                        "Found physical USB device {} [{:04x}:{:04x}] on bus {} addr {} ({})",
                        dev.id,
                        dev.vid,
                        dev.pid,
                        dev.bus,
                        dev.address,
                        dev.usb_speed.label()
                    );
                    let session = DeviceSession::new(
                        dev.id,
                        dev.kind,
                        label,
                        false,
                        dev.usb_speed,
                        Some(dev.bus),
                        Some(dev.address),
                        false,
                    );
                    self.register_session(session).await;
                }

                // Prune disconnected physical USB devices while keeping demo devices
                {
                    let mut map = self.sessions.write().await;
                    map.retain(|id, sess| sess.is_demo || active_usb_ids.contains(id));
                }
                Ok(self.list_devices().await)
            }
            Err(err) => {
                warn!("USB scan warning: {err}");
                Ok(self.list_devices().await)
            }
        }
    }

    pub async fn list_devices(&self) -> Vec<DeviceInfo> {
        let map = self.sessions.read().await;
        let mut list: Vec<DeviceInfo> = map.values().map(|s| s.info(&self.firmware)).collect();
        // Sort physical USB devices first, then Scope, then Logic
        list.sort_by(|a, b| {
            a.is_demo
                .cmp(&b.is_demo)
                .then_with(|| a.id.cmp(&b.id))
        });
        list
    }

    pub async fn get_session(&self, id: &str) -> Option<Arc<DeviceSession>> {
        self.sessions.read().await.get(id).cloned()
    }

    pub async fn apply_control(
        &self,
        id: &str,
        action: ControlAction,
    ) -> Result<DeviceInfo, String> {
        let sess = self
            .get_session(id)
            .await
            .ok_or_else(|| format!("Unknown device: {id}"))?;
        match action {
            ControlAction::Run => {
                sess.running.store(true, Ordering::Relaxed);
            }
            ControlAction::Stop => {
                sess.running.store(false, Ordering::Relaxed);
                sess.single_shot.store(false, Ordering::Relaxed);
            }
            ControlAction::Single => {
                sess.running.store(false, Ordering::Relaxed);
                sess.single_shot.store(true, Ordering::Relaxed);
                sess.emit_one_frame().await;
            }
        }
        let state = sess.state_message(&self.firmware).await;
        let _ = sess.tx.send(state);
        Ok(sess.info(&self.firmware))
    }

    pub async fn apply_config(
        &self,
        id: &str,
        config: DeviceConfig,
    ) -> Result<DeviceConfig, String> {
        let sess = self
            .get_session(id)
            .await
            .ok_or_else(|| format!("Unknown device: {id}"))?;

        let valid = matches!(
            (sess.kind, &config),
            (DeviceKind::LogicU3Pro16, DeviceConfig::Logic(_))
                | (DeviceKind::ScopeU3P100, DeviceConfig::Scope(_))
        );
        if !valid {
            return Err("Config type does not match device kind".into());
        }

        *sess.config.write().await = config.clone();
        let state = sess.state_message(&self.firmware).await;
        let _ = sess.tx.send(state);
        // Immediately push an updated frame if paused so UI changes reflect live
        if !sess.running.load(Ordering::Relaxed) {
            sess.emit_one_frame().await;
        }
        Ok(config)
    }

    pub async fn control_all(&self, action: ControlAction) -> Vec<DeviceInfo> {
        let ids: Vec<String> = self.sessions.read().await.keys().cloned().collect();
        for id in ids {
            let _ = self.apply_control(&id, action).await;
        }
        self.list_devices().await
    }

    pub fn firmware_store(&self) -> &FirmwareStore {
        &self.firmware
    }

    pub fn firmware_inventory(&self) -> FirmwareInventory {
        self.firmware.inventory()
    }
}
