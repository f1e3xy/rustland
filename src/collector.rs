// Battery reader adapted from f1e3xy/rustybar at efa86ab.
use std::{
    collections::HashSet,
    sync::mpsc,
    time::{Duration, Instant},
};

use windows::{
    Devices::{
        Bluetooth::{
            BluetoothAdapter, BluetoothCacheMode, BluetoothConnectionStatus, BluetoothDevice,
            BluetoothLEDevice,
            GenericAttributeProfile::{
                GattCharacteristic, GattCommunicationStatus, GattDeviceService, GattReadResult,
            },
        },
        Enumeration::{DeviceInformation, DeviceInformationCollection},
    },
    Storage::Streams::DataReader,
    Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
    core::{GUID, RuntimeType},
};
use windows_future::{AsyncOperationCompletedHandler, IAsyncOperation};

use crate::{
    models::{Device, Snapshot, kind_label, now_ms},
    wireless,
};

const BATTERY_SERVICE_UUID: GUID = GUID::from_u128(0x0000180f_0000_1000_8000_00805f9b34fb);
const BATTERY_LEVEL_UUID: GUID = GUID::from_u128(0x00002a19_0000_1000_8000_00805f9b34fb);

const MAX_DEVICES_PER_KIND: u32 = 10;

#[derive(Default)]
pub struct BtScan {
    pub devices: Vec<Device>,
    pub available: bool,
    pub paired_seen: usize,
}

/// Reads the Windows system battery (laptops, tablets, handhelds).
fn system_battery() -> Option<Device> {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status).ok()? };

    // 128 = no system battery, 255 = unknown, >100 is never a valid percentage.
    if status.BatteryFlag == 128 || status.BatteryLifePercent > 100 {
        return None;
    }

    let ac_online = status.ACLineStatus == 1;
    let battery_flag = status.BatteryFlag;
    let percent = status.BatteryLifePercent.min(100);

    let state = if battery_flag == 255 {
        "unknown"
    } else if battery_flag & 8 != 0 {
        "charging"
    } else if ac_online && percent >= 100 {
        "full"
    } else if ac_online {
        "plugged"
    } else {
        "discharging"
    };

    Some(Device {
        id: "system:this-pc".into(),
        name: "This PC".into(),
        kind: "laptop".into(),
        percent: Some(percent),
        status: state.into(),
        connected: true,
        source: "system".into(),
        demo: false,
    })
}

pub fn demo_devices() -> Vec<Device> {
    vec![
        Device {
            id: "demo:laptop".into(),
            name: "Studio Laptop".into(),
            kind: "laptop".into(),
            percent: Some(82),
            status: "charging".into(),
            connected: true,
            source: "demo".into(),
            demo: true,
        },
        Device {
            id: "demo:earbuds".into(),
            name: "Galaxy Buds3 Pro".into(),
            kind: "earbuds".into(),
            percent: Some(88),
            status: "discharging".into(),
            connected: true,
            source: "demo".into(),
            demo: true,
        },
        Device {
            id: "demo:mouse".into(),
            name: "MX Master 3S".into(),
            kind: "mouse".into(),
            percent: Some(64),
            status: "discharging".into(),
            connected: true,
            source: "demo".into(),
            demo: true,
        },
        Device {
            id: "demo:controller".into(),
            name: "Xbox Wireless Controller".into(),
            kind: "controller".into(),
            percent: Some(47),
            status: "discharging".into(),
            connected: true,
            source: "demo".into(),
            demo: true,
        },
        Device {
            id: "demo:headphones".into(),
            name: "WH-1000XM5".into(),
            kind: "headphones".into(),
            percent: Some(16),
            status: "discharging".into(),
            connected: true,
            source: "demo".into(),
            demo: true,
        },
    ]
}

/// Waits for a WinRT async operation with a hard timeout so one unreachable
/// Bluetooth device can never stall the whole scan.
fn wait_operation<T>(
    operation: windows::core::Result<IAsyncOperation<T>>,
    timeout: Duration,
) -> Option<T>
where
    T: RuntimeType + Send + 'static,
{
    let operation = operation.ok()?;
    let (sender, receiver) = mpsc::channel::<windows::core::Result<T>>();
    let handler = AsyncOperationCompletedHandler::new(move |completed, _status| {
        let _ = sender.send(completed.ok().and_then(|operation| operation.GetResults()));
        Ok(())
    });
    operation.SetCompleted(&handler).ok()?;
    receiver
        .recv_timeout(timeout)
        .ok()
        .and_then(|result| result.ok())
}

fn read_battery_with_cache(
    ble: &BluetoothLEDevice,
    cache_mode: BluetoothCacheMode,
    step_timeout: Duration,
) -> Option<u8> {
    let services_result = wait_operation(
        ble.GetGattServicesForUuidWithCacheModeAsync(BATTERY_SERVICE_UUID, cache_mode),
        step_timeout,
    )?;
    if services_result.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let services = services_result.Services().ok()?;
    if services.Size().ok()? == 0 {
        return None;
    }
    let service: GattDeviceService = services.GetAt(0).ok()?;

    let characteristics_result = wait_operation(
        service.GetCharacteristicsForUuidWithCacheModeAsync(BATTERY_LEVEL_UUID, cache_mode),
        step_timeout,
    )?;
    if characteristics_result.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let characteristics = characteristics_result.Characteristics().ok()?;
    if characteristics.Size().ok()? == 0 {
        return None;
    }
    let characteristic: GattCharacteristic = characteristics.GetAt(0).ok()?;

    let read_result: GattReadResult = wait_operation(
        characteristic.ReadValueWithCacheModeAsync(cache_mode),
        step_timeout,
    )?;
    if read_result.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let buffer = read_result.Value().ok()?;
    let reader = DataReader::FromBuffer(&buffer).ok()?;
    let value = reader.ReadByte().ok()?;
    if value <= 100 { Some(value) } else { None }
}

fn read_battery(ble: &BluetoothLEDevice, connected: bool) -> Option<u8> {
    // The cached value is instant and is kept fresh by the Windows Bluetooth stack.
    if let Some(value) =
        read_battery_with_cache(ble, BluetoothCacheMode::Cached, Duration::from_millis(1600))
    {
        return Some(value);
    }
    // If the device is connected and has never been cached, ask it directly.
    if connected {
        return read_battery_with_cache(
            ble,
            BluetoothCacheMode::Uncached,
            Duration::from_millis(1300),
        );
    }
    None
}

fn is_generic_name(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "bluetooth le device"
            | "bluetooth device"
            | "unknown device"
            | "generic bluetooth device"
            | "bluetooth le generic attribute profile"
    )
}

pub(crate) fn clean_name(raw: &str) -> Option<String> {
    let line = raw.lines().next().unwrap_or("").trim();
    let cleaned: String = line
        .chars()
        .filter(|character| !character.is_control())
        .take(48)
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() || is_generic_name(cleaned) {
        None
    } else {
        Some(cleaned.to_string())
    }
}

pub(crate) fn infer_kind(name: &str) -> &'static str {
    let name = name.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| name.contains(word));

    if has(&[
        "controller",
        "gamepad",
        "xbox",
        "dualsense",
        "dualshock",
        "8bitdo",
        "switch pro",
        "stadia",
    ]) {
        return "controller";
    }
    if has(&[
        "keyboard",
        "keychron",
        "mx keys",
        "mx mechanical",
        "k380",
        "k780",
        "k850",
        "logitech k",
        "blackwidow",
        "huntsman",
        "g915",
        "g715",
        "g815",
        "g413",
        "g512",
        "k70",
        "k65",
        "k100",
        "wooting",
        "air75",
        "air96",
        "nuphy",
        "corsair k",
        "razer huntsman",
    ]) {
        return "keyboard";
    }
    if has(&[
        "mouse",
        "mx master",
        "mx anywhere",
        "mx ergo",
        "m185",
        "m240",
        "m330",
        "m650",
        "m720",
        "superlight",
        "g pro wireless",
        "g304",
        "g305",
        "g502",
        "g703",
        "g903",
        "deathadder",
        "basilisk",
        "viper",
        "orochi",
        "naga",
        "mamba",
        "logitech pebble",
        "logitech lift",
    ]) {
        return "mouse";
    }
    if has(&["airpods max"]) {
        return "headphones";
    }
    if has(&[
        "buds",
        "earbud",
        "airpods",
        "freebuds",
        "wf-",
        "wf1000",
        "linkbuds",
        "beats fit",
        "quietcomfort earbuds",
        "liberty",
        "nothing ear",
        "ear (",
        "jabra elite",
        "soundcore",
    ]) {
        return "earbuds";
    }
    if has(&[
        "speaker",
        "soundbar",
        "jbl flip",
        "jbl charge",
        "jbl go",
        "jbl boom",
        "jbl party",
        "soundlink",
        "sonos",
        "boom",
        "megaboom",
        "wonderboom",
        "marshall",
        "emberton",
        "beosound",
        "beoplay",
        "homepod",
        "motion",
        "tronsmart",
        "tribit",
        "partybox",
    ]) {
        return "speaker";
    }
    if has(&[
        "headphone",
        "headset",
        "wh-",
        "wh1000",
        "quietcomfort",
        "qc35",
        "qc45",
        "qc ultra",
        "beats solo",
        "beats studio",
        "studio3",
        "solo3",
        "solo4",
        "arctis",
        "steelseries",
        "cloud",
        "nova",
        "blackshark",
        "barracuda",
        "virtuoso",
        "hs80",
        "hs70",
        "void",
        "g435",
        "g733",
        "g535",
        "g935",
        "zone",
        "bose",
        "sony",
        "sennheiser",
        "momentum",
        "hd 4",
        "hd 5",
        "pulse",
        "tune",
        "jabra evolve",
        "plantronics",
        "voyager",
        "backbeat",
        "surface headphones",
        "jbl",
    ]) {
        return "headphones";
    }
    if has(&[
        "iphone",
        "galaxy s",
        "galaxy z",
        "galaxy note",
        "pixel",
        "phone",
        "oneplus",
        "xiaomi",
        "redmi note",
        "motorola",
        "moto ",
        "oppo",
        "vivo",
        "honor",
        "huawei mate",
    ]) {
        return "phone";
    }
    if has(&["ipad", "tablet", "galaxy tab", "matepad", "surface go"]) {
        return "tablet";
    }
    if has(&[
        "watch",
        "fitbit",
        "garmin",
        "amazfit",
        "whoop",
        "smart band",
        "mi band",
    ]) {
        return "watch";
    }
    if has(&[
        "laptop",
        "macbook",
        "thinkpad",
        "notebook",
        "zenbook",
        "legion",
        "ideapad",
        "pavilion",
        "xps",
        "surface book",
        "surface laptop",
    ]) {
        return "laptop";
    }
    "other"
}

fn bt_id(address: u64, name: &str) -> String {
    if address != 0 {
        format!("bt:{address:012x}")
    } else {
        let slug: String = name
            .to_ascii_lowercase()
            .chars()
            .filter(|character| character.is_ascii_alphanumeric())
            .take(24)
            .collect();
        format!("bt:name:{slug}")
    }
}

/// Adds a Bluetooth reading, preferring connected readings and better names when
/// the same physical device surfaces through both the LE and Classic enumerators.
fn merge_bluetooth(devices: &mut Vec<Device>, candidate: Device) {
    if let Some(existing) = devices.iter_mut().find(|device| {
        device.id == candidate.id || device.name.eq_ignore_ascii_case(&candidate.name)
    }) {
        let existing_is_generic = existing.kind == "other";
        let candidate_is_better_name = existing_is_generic && candidate.kind != "other";
        let candidate_is_more_connected = candidate.connected && !existing.connected;
        if candidate_is_more_connected || candidate_is_better_name {
            *existing = candidate;
        }
    } else {
        devices.push(candidate);
    }
}

fn read_ble_device(
    ble: &BluetoothLEDevice,
    fallback_name: &str,
    forced_connected: bool,
) -> Option<Device> {
    let connected = forced_connected
        || ble
            .ConnectionStatus()
            .map(|status| status == BluetoothConnectionStatus::Connected)
            .unwrap_or(false);
    let address = ble.BluetoothAddress().unwrap_or(0);
    let device_name = clean_name(
        &ble.Name()
            .map(|name| name.to_string_lossy())
            .unwrap_or_default(),
    )
    .or_else(|| clean_name(fallback_name))?;
    let percent = read_battery(ble, connected)?;

    Some(Device {
        id: bt_id(address, &device_name),
        kind: infer_kind(&device_name).into(),
        name: device_name,
        percent: Some(percent),
        status: "discharging".into(),
        connected,
        source: "bluetooth".into(),
        demo: false,
    })
}

fn enumerate_paired(
    selector: windows::core::Result<windows::core::HSTRING>,
    timeout: Duration,
) -> Option<DeviceInformationCollection> {
    let selector = selector.ok()?;
    wait_operation(DeviceInformation::FindAllAsyncAqsFilter(&selector), timeout)
}

/// Reads batteries from paired Bluetooth devices that expose the standard
/// GATT Battery Service (0x180F) / Battery Level characteristic (0x2A19).
pub fn scan_bluetooth() -> BtScan {
    let mut scan = BtScan::default();

    // No adapter means no Bluetooth — skip the enumerators entirely.
    let adapter = wait_operation(
        BluetoothAdapter::GetDefaultAsync(),
        Duration::from_millis(900),
    );
    if adapter.is_none() {
        return scan;
    }
    scan.available = true;

    let mut devices: Vec<Device> = Vec::new();
    let mut seen_names: HashSet<String> = HashSet::new();
    let mut ble_seen_names: HashSet<String> = HashSet::new();
    let mut ble_candidates: Vec<(String, String)> = Vec::new();
    let mut classic_candidates: Vec<String> = Vec::new();

    // Bluetooth LE / dual-mode devices (headphones, earbuds, mice, keyboards...).
    if let Some(infos) = enumerate_paired(
        BluetoothLEDevice::GetDeviceSelectorFromPairingState(true),
        Duration::from_millis(4500),
    ) {
        let count = infos.Size().unwrap_or(0).min(24);
        for index in 0..count {
            let Ok(info) = infos.GetAt(index) else {
                continue;
            };
            let Ok(id) = info.Id() else { continue };
            let id = id.to_string_lossy();
            let name = clean_name(
                &info
                    .Name()
                    .map(|value| value.to_string_lossy())
                    .unwrap_or_default(),
            );
            let paired = info
                .Pairing()
                .and_then(|pairing| pairing.IsPaired())
                .unwrap_or(true);
            if !paired || !info.IsEnabled().unwrap_or(true) {
                continue;
            }
            if let Some(name) = &name {
                let key = name.to_ascii_lowercase();
                seen_names.insert(key.clone());
                ble_seen_names.insert(key);
                if ble_candidates.len() < MAX_DEVICES_PER_KIND as usize {
                    ble_candidates.push((id.to_string(), name.clone()));
                }
            } else if ble_candidates.len() < MAX_DEVICES_PER_KIND as usize {
                // Keep unnamed candidates too; the BLE object often knows its own name.
                ble_candidates.push((id.to_string(), String::new()));
            }
        }
    }

    // Classic Bluetooth devices (some headsets expose their battery over an LE link).
    if let Some(infos) = enumerate_paired(
        BluetoothDevice::GetDeviceSelectorFromPairingState(true),
        Duration::from_millis(4500),
    ) {
        let count = infos.Size().unwrap_or(0).min(24);
        for index in 0..count {
            let Ok(info) = infos.GetAt(index) else {
                continue;
            };
            let Ok(id) = info.Id() else { continue };
            let name = clean_name(
                &info
                    .Name()
                    .map(|value| value.to_string_lossy())
                    .unwrap_or_default(),
            );
            let paired = info
                .Pairing()
                .and_then(|pairing| pairing.IsPaired())
                .unwrap_or(true);
            if !paired || !info.IsEnabled().unwrap_or(true) {
                continue;
            }
            let Some(name) = name else { continue };
            let key = name.to_ascii_lowercase();
            seen_names.insert(key.clone());
            // Skip devices the LE enumerator already covers.
            if !ble_seen_names.contains(&key)
                && classic_candidates.len() < MAX_DEVICES_PER_KIND as usize
            {
                classic_candidates.push(id.to_string());
            }
        }
    }

    for (id, fallback_name) in ble_candidates {
        let id = windows::core::HSTRING::from(id);
        let Some(ble) = wait_operation(
            BluetoothLEDevice::FromIdAsync(&id),
            Duration::from_millis(2800),
        ) else {
            continue;
        };
        if let Some(device) = read_ble_device(&ble, &fallback_name, false) {
            merge_bluetooth(&mut devices, device);
        }
        let _ = ble.Close();
    }

    for id in classic_candidates {
        let id = windows::core::HSTRING::from(id);
        let Some(classic) = wait_operation(
            BluetoothDevice::FromIdAsync(&id),
            Duration::from_millis(2800),
        ) else {
            continue;
        };
        let name = clean_name(
            &classic
                .Name()
                .map(|value| value.to_string_lossy())
                .unwrap_or_default(),
        )
        .unwrap_or_default();
        let address = classic.BluetoothAddress().unwrap_or(0);
        let connected = classic
            .ConnectionStatus()
            .map(|status| status == BluetoothConnectionStatus::Connected)
            .unwrap_or(false);
        let _ = classic.Close();

        if address == 0 || name.is_empty() {
            continue;
        }
        let Some(ble) = wait_operation(
            BluetoothLEDevice::FromBluetoothAddressAsync(address),
            Duration::from_millis(2800),
        ) else {
            continue;
        };
        if let Some(device) = read_ble_device(&ble, &name, connected) {
            merge_bluetooth(&mut devices, device);
        }
        let _ = ble.Close();
    }

    scan.paired_seen = seen_names.len();
    scan.devices = devices;
    scan
}

/// Collects a fresh snapshot from the system battery, Bluetooth devices and other
/// wireless devices (USB receivers, HID peripherals) that expose a battery level.
pub fn collect(preview_mode: bool) -> Snapshot {
    let started = Instant::now();

    let system = system_battery();
    let has_system_battery = system.is_some();
    let bluetooth = scan_bluetooth();
    let wireless_scan = wireless::scan_wireless();

    let mut devices = Vec::new();
    if let Some(system) = system {
        devices.push(system);
    }
    devices.extend(bluetooth.devices);
    // Bluetooth GATT readings have the best names and connection state, so they win
    // when the same peripheral is also reported by the generic wireless scan.
    for device in &wireless_scan.devices {
        let duplicate = devices.iter().any(|existing| {
            existing.id == device.id || existing.name.eq_ignore_ascii_case(&device.name)
        });
        if !duplicate {
            devices.push(device.clone());
        }
    }

    let bt_with_battery = devices
        .iter()
        .filter(|device| device.source == "bluetooth")
        .count();
    let wireless_with_battery = devices
        .iter()
        .filter(|device| device.source == "wireless" && device.percent.is_some())
        .count();
    let no_battery_names: Vec<String> = wireless_scan
        .seen_without_battery
        .into_iter()
        .filter(|name| {
            !devices
                .iter()
                .any(|device| device.name.eq_ignore_ascii_case(name))
        })
        .collect();

    if preview_mode {
        devices.extend(demo_devices());
    }

    let mut snapshot = Snapshot {
        devices,
        updated_at: now_ms(),
        has_system_battery,
        bluetooth_available: bluetooth.available,
        bt_paired_seen: bluetooth.paired_seen,
        bt_with_battery,
        wireless_with_battery,
        no_battery_seen: no_battery_names.len(),
        no_battery_names,
        demo: preview_mode,
        scan_ms: started.elapsed().as_millis() as u64,
    };
    snapshot.sort();
    snapshot
}

/// Fast initial snapshot so the window has something to show before the first
/// full Bluetooth scan finishes.
pub fn initial_snapshot(preview_mode: bool) -> Snapshot {
    let mut snapshot = Snapshot::empty(preview_mode);
    if let Some(system) = system_battery() {
        snapshot.has_system_battery = true;
        snapshot.devices.push(system);
    }
    snapshot.sort();
    snapshot
}

/// Used by the tray tooltip: "3 devices · lowest 16%".
pub fn summarize_for_tooltip(snapshot: &Snapshot) -> String {
    if snapshot.devices.is_empty() {
        return "No battery readings yet".into();
    }
    let lowest = snapshot
        .devices
        .iter()
        .filter_map(|device| device.percent)
        .min();
    let count = snapshot.devices.len();
    match lowest {
        Some(percent) => format!(
            "{count} device{} · lowest {percent}%",
            if count == 1 { "" } else { "s" }
        ),
        None => snapshot
            .devices
            .iter()
            .map(|device| {
                let label = kind_label(&device.kind);
                if device.status == "charging" {
                    format!("{label} charging")
                } else {
                    format!("{label} waiting")
                }
            })
            .collect::<Vec<_>>()
            .join(" · "),
    }
}
