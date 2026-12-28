pub mod dslogic;
pub mod dscope;
pub mod protocol;

use std::os::fd::{BorrowedFd, OwnedFd};
use std::time::Duration;

use nusb::transfer::{Control, ControlType, Recipient, RequestBuffer};
use nusb::{Device, Interface};

use crate::model::{
    DeviceKind, UsbSpeed, DSCOPE_U3P100_PID, DSLOGIC_U3PRO16_PID, DSL_VENDOR_ID,
};

pub const USB_INTERFACE: u8 = 0;

/// Platform-agnostic USB transport abstraction.
///
/// Linux uses `nusb` directly over usbfs. In the future Android app,
/// Android's `UsbManager` hands an open file descriptor to an implementation
/// of this same trait (or `nusb::Device::from_fd`), allowing the entire
/// DreamSourceLab FPGA protocol & DSP core to be reused across desktop and mobile.
pub trait UsbTransport: Send + Sync {
    fn link_speed(&self) -> UsbSpeed;

    fn control_out(
        &self,
        request: u8,
        value: u16,
        index: u16,
        data: &[u8],
        timeout: Duration,
    ) -> Result<usize, String>;

    fn control_in(
        &self,
        request: u8,
        value: u16,
        index: u16,
        length: u16,
        timeout: Duration,
    ) -> Result<Vec<u8>, String>;

    fn bulk_out(
        &self,
        endpoint: u8,
        data: &[u8],
        timeout: Duration,
    ) -> Result<usize, String>;

    fn bulk_in(
        &self,
        endpoint: u8,
        length: usize,
        timeout: Duration,
    ) -> Result<Vec<u8>, String>;
}

/// Real Linux/desktop USB transport powered by pure-Rust `nusb`.
pub struct NusbTransport {
    interface: Interface,
    speed: UsbSpeed,
    runtime: tokio::runtime::Handle,
}

impl NusbTransport {
    pub fn open_by_bus_address(
        bus: u8,
        address: u8,
        expected_kind: DeviceKind,
    ) -> Result<Self, String> {
        let runtime = tokio::runtime::Handle::current();
        let devices =
            nusb::list_devices().map_err(|e| format!("USB enumeration failed: {e}"))?;

        let target = devices
            .into_iter()
            .find(|d| {
                d.vendor_id() == DSL_VENDOR_ID
                    && d.product_id() == expected_kind.product_id()
                    && d.bus_number() == bus
                    && d.device_address() == address
            })
            .ok_or_else(|| {
                format!(
                    "{} not found on USB bus {bus} address {address}",
                    expected_kind.display_name()
                )
            })?;

        let speed = map_nusb_speed(target.speed());
        let device = target.open().map_err(|e| {
            let msg = e.to_string();
            if msg.to_lowercase().contains("permission") || msg.contains("EACCES") {
                format!(
                    "Permission denied opening {} (bus {bus}:{address}). Install udev/60-dsv-pocketlabs.rules and replug the device: {msg}",
                    expected_kind.display_name()
                )
            } else {
                format!("Failed to open USB device: {msg}")
            }
        })?;

        let interface = device
            .claim_interface(USB_INTERFACE)
            .map_err(|e| format!("Failed to claim USB interface {USB_INTERFACE}: {e}"))?;

        Ok(Self {
            interface,
            speed,
            runtime,
        })
    }

    /// Wraps an already-open Linux/Android usbfs file descriptor (e.g. from Android
    /// `UsbManager.openDevice(device).fileDescriptor`) without double-closing the caller's FD.
    pub fn from_owned_fd(fd: OwnedFd, speed: UsbSpeed) -> Result<Self, String> {
        let runtime = tokio::runtime::Handle::current();
        let device = Device::from_fd(fd)
            .map_err(|e| format!("Failed wrapping USB file descriptor: {e}"))?;
        let interface = device
            .claim_interface(USB_INTERFACE)
            .map_err(|e| format!("Failed to claim USB interface {USB_INTERFACE}: {e}"))?;

        Ok(Self {
            interface,
            speed,
            runtime,
        })
    }

    /// Safely duplicates a raw file descriptor passed across FFI/JNI into an `OwnedFd`.
    ///
    /// # Safety
    /// Caller must guarantee `raw_fd` is a valid, open file descriptor for the duration of this call.
    #[allow(dead_code)]
    pub unsafe fn dup_raw_fd(raw_fd: i32) -> Result<OwnedFd, String> {
        if raw_fd < 0 {
            return Err(format!("Invalid USB file descriptor: {raw_fd}"));
        }
        let borrowed = BorrowedFd::borrow_raw(raw_fd);
        borrowed
            .try_clone_to_owned()
            .map_err(|e| format!("Failed duplicating USB fd {raw_fd}: {e}"))
    }
}

impl UsbTransport for NusbTransport {
    fn link_speed(&self) -> UsbSpeed {
        self.speed
    }

    fn control_out(
        &self,
        request: u8,
        value: u16,
        index: u16,
        data: &[u8],
        timeout: Duration,
    ) -> Result<usize, String> {
        let req = Control {
            control_type: ControlType::Vendor,
            recipient: Recipient::Device,
            request,
            value,
            index,
        };
        self.interface
            .control_out_blocking(req, data, timeout)
            .map_err(|e| format!("USB control_out(0x{request:02x}) failed: {e}"))
    }

    fn control_in(
        &self,
        request: u8,
        value: u16,
        index: u16,
        length: u16,
        timeout: Duration,
    ) -> Result<Vec<u8>, String> {
        let req = Control {
            control_type: ControlType::Vendor,
            recipient: Recipient::Device,
            request,
            value,
            index,
        };
        let mut buf = vec![0u8; length as usize];
        let n = self
            .interface
            .control_in_blocking(req, &mut buf, timeout)
            .map_err(|e| format!("USB control_in(0x{request:02x}) failed: {e}"))?;
        buf.truncate(n);
        Ok(buf)
    }

    fn bulk_out(
        &self,
        endpoint: u8,
        data: &[u8],
        timeout: Duration,
    ) -> Result<usize, String> {
        let fut = self.interface.bulk_out(endpoint, data.to_vec());
        let completion = self
            .runtime
            .block_on(tokio::time::timeout(timeout, fut))
            .map_err(|_| format!("USB bulk_out(0x{endpoint:02x}) timed out after {timeout:?}"))?;
        completion
            .status
            .map_err(|e| format!("USB bulk_out(0x{endpoint:02x}) failed: {e}"))?;
        Ok(completion.data.actual_length())
    }

    fn bulk_in(
        &self,
        endpoint: u8,
        length: usize,
        timeout: Duration,
    ) -> Result<Vec<u8>, String> {
        let fut = self
            .interface
            .bulk_in(endpoint, RequestBuffer::new(length));
        let completion = self
            .runtime
            .block_on(tokio::time::timeout(timeout, fut))
            .map_err(|_| format!("USB bulk_in(0x{endpoint:02x}) timed out after {timeout:?}"))?;
        completion
            .status
            .map_err(|e| format!("USB bulk_in(0x{endpoint:02x}) failed: {e}"))?;
        Ok(completion.data)
    }
}

fn map_nusb_speed(speed: Option<nusb::Speed>) -> UsbSpeed {
    match speed {
        Some(nusb::Speed::Super) | Some(nusb::Speed::SuperPlus) => UsbSpeed::SuperSpeed,
        Some(nusb::Speed::High) => UsbSpeed::HighSpeed,
        _ => UsbSpeed::HighSpeed,
    }
}

#[derive(Debug, Clone)]
pub struct DiscoveredUsbDevice {
    pub id: String,
    pub kind: DeviceKind,
    pub vid: u16,
    pub pid: u16,
    pub usb_speed: UsbSpeed,
    pub bus: u8,
    pub address: u8,
}

/// Scans connected USB devices for supported DreamSourceLab U3 models:
/// - DSLogic U3Pro16 (2A0E:002A)
/// - DSCope U3P100   (2A0E:002B)
///
/// Both USB 3.0 (SuperSpeed) and USB 2.0 (HighSpeed) links are accepted.
pub fn scan_supported_usb_devices() -> Result<Vec<DiscoveredUsbDevice>, String> {
    #[cfg(target_os = "android")]
    {
        // On Android, USB devices are discovered and opened via android.hardware.usb.UsbManager
        // and attached into SessionManager via JNI rather than scanning /dev/bus/usb directly.
        Ok(Vec::new())
    }

    #[cfg(not(target_os = "android"))]
    {
        let devices = nusb::list_devices().map_err(|e| format!("USB enumeration failed: {e}"))?;
        let mut found = Vec::new();

        for info in devices {
            if info.vendor_id() != DSL_VENDOR_ID {
                continue;
            }
            let kind = match info.product_id() {
                DSLOGIC_U3PRO16_PID => DeviceKind::LogicU3Pro16,
                DSCOPE_U3P100_PID => DeviceKind::ScopeU3P100,
                _ => continue,
            };

            let usb_speed = map_nusb_speed(info.speed());
            let bus = info.bus_number();
            let address = info.device_address();
            let slug = match kind {
                DeviceKind::LogicU3Pro16 => "u3pro16",
                DeviceKind::ScopeU3P100 => "u3p100",
            };
            let id = format!("usb-{slug}-b{bus}-a{address}");

            found.push(DiscoveredUsbDevice {
                id,
                kind,
                vid: info.vendor_id(),
                pid: info.product_id(),
                usb_speed,
                bus,
                address,
            });
        }

        Ok(found)
    }
}
