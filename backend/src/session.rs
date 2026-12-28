use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::{broadcast, RwLock};
use tracing::{error, info, warn};

use crate::decoders::DecoderEngine;
use crate::demo::{generate_demo_logic_frame, generate_demo_scope_frame};
use crate::firmware::{FirmwareInventory, FirmwareStore};
use crate::model::{
    supported_modes_for, ControlAction, DeviceConfig, DeviceInfo, DeviceKind, LogicConfig,
    LogicFrame, ScopeConfig, ScopeFrame, UsbSpeed, WsServerMessage, DSL_VENDOR_ID,
};
use crate::usb::dslogic::DsLogicU3Pro16;
use crate::usb::dscope::DsScopeU3P100;
use crate::usb::{scan_supported_usb_devices, NusbTransport};

enum PhysicalDriver {
    Logic(DsLogicU3Pro16<NusbTransport>),
    Scope(DsScopeU3P100<NusbTransport>),
}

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
    pub last_scope_frame: RwLock<Option<ScopeFrame>>,
    pub last_logic_frame: RwLock<Option<LogicFrame>>,
    pub tx: broadcast::Sender<WsServerMessage>,
    external_fd: Arc<Mutex<Option<OwnedFd>>>,
    hw_driver: Arc<Mutex<Option<PhysicalDriver>>>,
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
        Self::new_with_fd(
            id,
            kind,
            name,
            is_demo,
            usb_speed,
            bus,
            address,
            None,
            start_running,
        )
    }

    pub fn new_with_fd(
        id: String,
        kind: DeviceKind,
        name: String,
        is_demo: bool,
        usb_speed: UsbSpeed,
        bus: Option<u8>,
        address: Option<u8>,
        external_fd: Option<OwnedFd>,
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
            last_scope_frame: RwLock::new(None),
            last_logic_frame: RwLock::new(None),
            tx,
            external_fd: Arc::new(Mutex::new(external_fd)),
            hw_driver: Arc::new(Mutex::new(None)),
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

    pub async fn stop_hardware(&self) {
        if self.is_demo {
            return;
        }
        let drv_arc = Arc::clone(&self.hw_driver);
        let _ = tokio::task::spawn_blocking(move || {
            if let Ok(guard) = drv_arc.lock() {
                if let Some(drv) = guard.as_ref() {
                    match drv {
                        PhysicalDriver::Logic(d) => d.stop(),
                        PhysicalDriver::Scope(d) => d.stop(),
                    }
                }
            }
        })
        .await;
    }

    pub async fn emit_one_frame(&self, firmware: &FirmwareStore, decoders: &Arc<DecoderEngine>) {
        let seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let cfg = self.config.read().await.clone();

        if self.is_demo {
            let msg = match cfg {
                DeviceConfig::Scope(sc) => {
                    let frame = generate_demo_scope_frame(&self.id, seq, &sc);
                    *self.last_scope_frame.write().await = Some(frame.clone());
                    WsServerMessage::ScopeFrame(frame)
                }
                DeviceConfig::Logic(lc) => {
                    let mut frame = generate_demo_logic_frame(&self.id, seq, &lc);
                    if !lc.decoders.is_empty() {
                        let eng = Arc::clone(decoders);
                        let active = lc.decoders.clone();
                        let frame_clone = frame.clone();
                        if let Ok(decoded) = tokio::task::spawn_blocking(move || {
                            eng.decode_logic_frame(&frame_clone, &active)
                        })
                        .await
                        {
                            frame.decoded = decoded;
                        }
                    }
                    *self.last_logic_frame.write().await = Some(frame.clone());
                    WsServerMessage::LogicFrame(frame)
                }
            };
            let _ = self.tx.send(msg);
            return;
        }

        // Physical USB hardware path (DSLogic U3Pro16 / DSCope U3P100)
        // Supports both Linux bus:address enumeration and Android UsbManager file descriptors.
        let bus_addr = self.bus.zip(self.address);
        let ext_fd_arc = Arc::clone(&self.external_fd);
        let has_ext_fd = ext_fd_arc
            .lock()
            .map(|g| g.is_some())
            .unwrap_or(false);
        if bus_addr.is_none() && !has_ext_fd {
            return;
        }
        let kind = self.kind;
        let usb_speed = self.usb_speed;
        let device_id = self.id.clone();
        let drv_arc = Arc::clone(&self.hw_driver);
        let fw_store = firmware.clone();
        let dec_eng = Arc::clone(decoders);
        let tx = self.tx.clone();

        let result = tokio::task::spawn_blocking(move || -> Result<WsServerMessage, String> {
            let mut guard = drv_arc
                .lock()
                .map_err(|_| "Hardware driver mutex poisoned".to_string())?;

            if guard.is_none() {
                let transport = if let Some(cloned_fd) = ext_fd_arc
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().and_then(|f| f.try_clone().ok()))
                {
                    NusbTransport::from_owned_fd(cloned_fd, usb_speed)?
                } else if let Some((bus, address)) = bus_addr {
                    NusbTransport::open_by_bus_address(bus, address, kind)?
                } else {
                    return Err("USB transport unavailable".into());
                };
                match kind {
                    DeviceKind::LogicU3Pro16 => {
                        let drv = DsLogicU3Pro16::open(transport, &fw_store)?;
                        let info_msg = format!(
                            "DSLogic U3Pro16 ready (FX3 FW {}.{}, FPGA {})",
                            drv.init_info.fw_major,
                            drv.init_info.fw_minor,
                            if drv.init_info.was_already_configured {
                                "already loaded"
                            } else {
                                "bitstream uploaded"
                            }
                        );
                        info!("{info_msg}");
                        let _ = tx.send(WsServerMessage::Notice {
                            level: "info".into(),
                            message: info_msg,
                        });
                        *guard = Some(PhysicalDriver::Logic(drv));
                    }
                    DeviceKind::ScopeU3P100 => {
                        let drv = DsScopeU3P100::open(transport, &fw_store)?;
                        let cal_loaded = drv.cal[0].loaded_from_flash || drv.cal[1].loaded_from_flash;
                        let info_msg = format!(
                            "DSCope U3P100 ready (FX3 FW {}.{}, FPGA {}, {})",
                            drv.init_info.fw_major,
                            drv.init_info.fw_minor,
                            if drv.init_info.was_already_configured {
                                "already loaded"
                            } else {
                                "bitstream uploaded"
                            },
                            if cal_loaded {
                                "flash calibration loaded"
                            } else {
                                "using default VGA table"
                            }
                        );
                        info!("{info_msg}");
                        let _ = tx.send(WsServerMessage::Notice {
                            level: "info".into(),
                            message: info_msg,
                        });
                        *guard = Some(PhysicalDriver::Scope(drv));
                    }
                }
            }

            match (guard.as_mut(), cfg) {
                (Some(PhysicalDriver::Logic(drv)), DeviceConfig::Logic(lc)) => {
                    let mut frame = drv.capture_frame(&device_id, seq, &lc)?;
                    if !lc.decoders.is_empty() {
                        frame.decoded = dec_eng.decode_logic_frame(&frame, &lc.decoders);
                    }
                    Ok(WsServerMessage::LogicFrame(frame))
                }
                (Some(PhysicalDriver::Scope(drv)), DeviceConfig::Scope(sc)) => {
                    let frame = drv.capture_frame(&device_id, seq, &sc)?;
                    Ok(WsServerMessage::ScopeFrame(frame))
                }
                _ => Err("Driver/config type mismatch".into()),
            }
        })
        .await;

        match result {
            Ok(Ok(msg)) => {
                match &msg {
                    WsServerMessage::ScopeFrame(f) => {
                        *self.last_scope_frame.write().await = Some(f.clone());
                    }
                    WsServerMessage::LogicFrame(f) => {
                        *self.last_logic_frame.write().await = Some(f.clone());
                    }
                    _ => {}
                }
                let _ = self.tx.send(msg);
            }
            Ok(Err(err)) => {
                error!("Hardware capture error on {}: {err}", self.id);
                // Pause continuous run on error and drop handle so next Run retries cleanly
                self.running.store(false, Ordering::Relaxed);
                if let Ok(mut guard) = self.hw_driver.lock() {
                    *guard = None;
                }
                let _ = self.tx.send(WsServerMessage::Notice {
                    level: "error".into(),
                    message: err,
                });
                let _ = self.tx.send(self.state_message(firmware).await);
            }
            Err(join_err) => {
                error!("Hardware task panic on {}: {join_err}", self.id);
                self.running.store(false, Ordering::Relaxed);
            }
        }
    }
}

pub struct SessionManager {
    firmware: FirmwareStore,
    decoders: Arc<DecoderEngine>,
    sessions: RwLock<HashMap<String, Arc<DeviceSession>>>,
}

impl SessionManager {
    pub fn new(firmware: FirmwareStore, decoders: Arc<DecoderEngine>) -> Arc<Self> {
        Arc::new(Self {
            firmware,
            decoders,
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
                if !manager.sessions.read().await.contains_key(&session.id) {
                    break;
                }
                if session.tx.receiver_count() == 0 {
                    continue;
                }
                let is_running = session.running.load(Ordering::Relaxed);
                let is_single = session.single_shot.swap(false, Ordering::Relaxed);
                if is_running || is_single {
                    session
                        .emit_one_frame(&manager.firmware, &manager.decoders)
                        .await;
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

                // Prune disconnected physical USB devices while keeping demo and external-FD devices
                {
                    let mut map = self.sessions.write().await;
                    map.retain(|id, sess| {
                        let is_ext = sess
                            .external_fd
                            .lock()
                            .map(|g| g.is_some())
                            .unwrap_or(false);
                        sess.is_demo || is_ext || active_usb_ids.contains(id)
                    });
                }
                Ok(self.list_devices().await)
            }
            Err(err) => {
                warn!("USB scan warning: {err}");
                Ok(self.list_devices().await)
            }
        }
    }

    /// Registers a physical DreamSourceLab device opened via Android `UsbManager`
    /// (passing a duplicated `OwnedFd`).
    #[allow(dead_code)]
    pub async fn attach_external_usb(
        self: &Arc<Self>,
        id: String,
        kind: DeviceKind,
        usb_speed: UsbSpeed,
        fd: OwnedFd,
    ) {
        let label = format!("{} ({})", kind.display_name(), usb_speed.label());
        info!("Attached external USB device {id} ({label})");
        // Replace any stale session with the same id cleanly
        self.detach_external_usb(&id).await;
        let session = DeviceSession::new_with_fd(
            id,
            kind,
            label,
            false,
            usb_speed,
            None,
            None,
            Some(fd),
            false,
        );
        self.register_session(session).await;
    }

    /// Removes a previously attached external Android USB device and releases its FD.
    #[allow(dead_code)]
    pub async fn detach_external_usb(&self, id: &str) {
        let removed = self.sessions.write().await.remove(id);
        if let Some(sess) = removed {
            sess.running.store(false, Ordering::Relaxed);
            sess.stop_hardware().await;
            if let Ok(mut drv) = sess.hw_driver.lock() {
                *drv = None;
            }
            if let Ok(mut fd) = sess.external_fd.lock() {
                *fd = None;
            }
            info!("Detached external USB device {id}");
        }
    }

    pub async fn list_devices(&self) -> Vec<DeviceInfo> {
        let map = self.sessions.read().await;
        let mut list: Vec<DeviceInfo> = map.values().map(|s| s.info(&self.firmware)).collect();
        list.sort_by(|a, b| a.is_demo.cmp(&b.is_demo).then_with(|| a.id.cmp(&b.id)));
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
                sess.stop_hardware().await;
            }
            ControlAction::Single => {
                sess.running.store(false, Ordering::Relaxed);
                sess.single_shot.store(true, Ordering::Relaxed);
                sess.emit_one_frame(&self.firmware, &self.decoders).await;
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
        // Immediately push an updated frame for demo devices when paused
        if sess.is_demo && !sess.running.load(Ordering::Relaxed) {
            sess.emit_one_frame(&self.firmware, &self.decoders).await;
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

    pub fn decoder_engine(&self) -> &Arc<DecoderEngine> {
        &self.decoders
    }

    pub fn firmware_inventory(&self) -> FirmwareInventory {
        self.firmware.inventory()
    }
}
