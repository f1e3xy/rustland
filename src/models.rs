// Battery reader adapted from f1e3xy/rustybar at efa86ab.
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug)]

pub struct Device {
    pub id: String,
    pub name: String,
    /// laptop, headphones, earbuds, mouse, keyboard, controller, phone, speaker, watch, other
    pub kind: String,
    /// Some receivers report charging or link status without a numeric level.
    pub percent: Option<u8>,
    /// charging, full, plugged, discharging, waiting, unknown
    pub status: String,
    pub connected: bool,
    /// system, bluetooth, wireless (HID / battery class), demo
    pub source: String,
    pub demo: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub devices: Vec<Device>,
    pub updated_at: u64,
    pub has_system_battery: bool,
    pub bluetooth_available: bool,
    pub bt_paired_seen: usize,
    pub bt_with_battery: usize,
    /// Wireless peripherals (2.4 GHz receivers, HID battery devices, XInput controllers) with a reading.
    pub wireless_with_battery: usize,
    /// Devices that were present but did not report a battery level (wireless-looking
    /// HID peripherals and game controllers such as 2.4 GHz receivers that expose no battery).
    pub no_battery_seen: usize,
    pub no_battery_names: Vec<String>,
    pub demo: bool,
    pub scan_ms: u64,
}

impl Snapshot {
    pub fn empty(demo: bool) -> Self {
        Self {
            devices: if demo {
                crate::collector::demo_devices()
            } else {
                Vec::new()
            },
            updated_at: now_ms(),
            has_system_battery: false,
            bluetooth_available: true,
            bt_paired_seen: 0,
            bt_with_battery: 0,
            wireless_with_battery: 0,
            no_battery_seen: 0,
            no_battery_names: Vec::new(),
            demo,
            scan_ms: 0,
        }
    }

    pub fn sort(&mut self) {
        self.devices.sort_by(|a, b| {
            a.percent
                .unwrap_or(u8::MAX)
                .cmp(&b.percent.unwrap_or(u8::MAX))
                .then_with(|| b.demo.cmp(&a.demo))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

/// Friendly, human readable name for the Windows device type represented by `kind`.
pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "laptop" => "Laptop",
        "headphones" => "Wireless headphones",
        "earbuds" => "Wireless earbuds",
        "mouse" => "Wireless mouse",
        "keyboard" => "Wireless keyboard",
        "controller" => "Wireless controller",
        "phone" => "Phone",
        "tablet" => "Tablet",
        "speaker" => "Wireless speaker",
        "watch" => "Wearable",
        _ => "Wireless device",
    }
}
