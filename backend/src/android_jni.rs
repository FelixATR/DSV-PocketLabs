use std::path::PathBuf;
use std::sync::OnceLock;

use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jint, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;

use crate::model::{DeviceKind, UsbSpeed, DSCOPE_U3P100_PID, DSLOGIC_U3PRO16_PID};
use crate::usb::NusbTransport;

static ANDROID_RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();

fn runtime() -> &'static tokio::runtime::Runtime {
    ANDROID_RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("Failed creating Tokio runtime on Android")
    })
}

/// Starts the embedded Axum HTTP + WebSocket server on `127.0.0.1:<port>` inside the Android app.
#[no_mangle]
pub extern "system" fn Java_com_felixatr_dsvpocketlabs_NativeBridge_startServer(
    mut env: JNIEnv,
    _class: JClass,
    web_dir: JString,
    firmware_dir: JString,
    port: jint,
) -> jboolean {
    crate::init_logging();

    let web_path: String = match env.get_string(&web_dir) {
        Ok(s) => s.into(),
        Err(_) => return JNI_FALSE,
    };
    let fw_path: String = match env.get_string(&firmware_dir) {
        Ok(s) => s.into(),
        Err(_) => return JNI_FALSE,
    };

    if crate::active_sessions().is_some() {
        return JNI_TRUE;
    }

    let port_u16 = (port as u16).max(1024);
    let rt = runtime();
    rt.spawn(async move {
        let _ = crate::run_server(
            "127.0.0.1".into(),
            port_u16,
            Some(PathBuf::from(web_path)),
            Some(PathBuf::from(fw_path)),
            false,
        )
        .await;
    });

    // Brief wait for SessionManager initialization before returning to MainActivity
    for _ in 0..40 {
        if crate::active_sessions().is_some() {
            return JNI_TRUE;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    JNI_TRUE
}

/// Attaches a USB device opened via Android `UsbManager.openDevice(dev).fileDescriptor`.
#[no_mangle]
pub extern "system" fn Java_com_felixatr_dsvpocketlabs_NativeBridge_attachUsbDevice(
    mut env: JNIEnv,
    _class: JClass,
    device_id: JString,
    product_id: jint,
    raw_fd: jint,
    is_super_speed: jboolean,
) -> jboolean {
    let Some(sessions) = crate::active_sessions() else {
        return JNI_FALSE;
    };
    let id: String = match env.get_string(&device_id) {
        Ok(s) => s.into(),
        Err(_) => return JNI_FALSE,
    };
    let kind = match product_id as u16 {
        DSLOGIC_U3PRO16_PID => DeviceKind::LogicU3Pro16,
        DSCOPE_U3P100_PID => DeviceKind::ScopeU3P100,
        _ => return JNI_FALSE,
    };
    let owned_fd = match unsafe { NusbTransport::dup_raw_fd(raw_fd) } {
        Ok(fd) => fd,
        Err(_) => return JNI_FALSE,
    };
    let speed = if is_super_speed != 0 {
        UsbSpeed::SuperSpeed
    } else {
        UsbSpeed::HighSpeed
    };

    runtime().block_on(sessions.attach_external_usb(id, kind, speed, owned_fd));
    JNI_TRUE
}

/// Detaches a disconnected USB device cleanly.
#[no_mangle]
pub extern "system" fn Java_com_felixatr_dsvpocketlabs_NativeBridge_detachUsbDevice(
    mut env: JNIEnv,
    _class: JClass,
    device_id: JString,
) -> jboolean {
    let Some(sessions) = crate::active_sessions() else {
        return JNI_FALSE;
    };
    let id: String = match env.get_string(&device_id) {
        Ok(s) => s.into(),
        Err(_) => return JNI_FALSE,
    };
    runtime().block_on(sessions.detach_external_usb(&id));
    JNI_TRUE
}
