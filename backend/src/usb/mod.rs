use crate::model::{
    DeviceKind, UsbSpeed, DSCOPE_U3P100_PID, DSLOGIC_U3PRO16_PID, DSL_VENDOR_ID,
};

/// Platform-agnostic USB transport abstraction.
///
/// Linux uses `nusb` directly over usbfs. In the future Android app,
/// Android's `UsbManager` hands an open file descriptor to an implementation
/// of this same trait (or `nusb::Device::from_fd`), allowing the entire
/// DreamSourceLab FPGA protocol & DSP core to be reused across desktop and mobile.
#[allow(dead_code)]
pub trait UsbTransport: Send + Sync {
    fn link_speed(&self) -> UsbSpeed;
    fn control_out(
        &self,
        request: u8,
        value: u16,
        index: u16,
        data: &[u8],
    ) -> Result<usize, String>;
    fn control_in(
        &self,
        request: u8,
        value: u16,
        index: u16,
        length: usize,
    ) -> Result<Vec<u8>, String>;
    fn bulk_out(&self, endpoint: u8, data: &[u8]) -> Result<usize, String>;
    fn bulk_in(&self, endpoint: u8, length: usize) -> Result<Vec<u8>, String>;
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

        let usb_speed = match info.speed() {
            Some(nusb::Speed::Super) | Some(nusb::Speed::SuperPlus) => UsbSpeed::SuperSpeed,
            Some(nusb::Speed::High) => UsbSpeed::HighSpeed,
            _ => UsbSpeed::HighSpeed,
        };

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
