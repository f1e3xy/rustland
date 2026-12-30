// Battery reader adapted from f1e3xy/rustybar at efa86ab.
//! Battery readings for wireless devices that are not Bluetooth LE GATT peripherals.
//!
//! Four extra sources are checked:
//! 1. Windows' battery class driver (`GUID_DEVCLASS_BATTERY`). This is how Windows
//!    surfaces battery levels for HID peripherals — wireless mice, keyboards, headsets,
//!    gamepads and UPSes — regardless of whether they connect over Bluetooth or a
//!    2.4 GHz USB receiver.
//! 2. The standard HID "Battery Strength" usage (Generic Device Controls page 0x06,
//!    usage 0x20) read straight from feature or input reports. Some wireless HID
//!    devices expose this without Windows creating a battery-class child device.
//! 3. XInput, for wireless Xbox-compatible controllers. They report only a coarse
//!    alkaline/NiMH level (empty, low, medium, full) instead of a percentage.
//! 4. Vendor HID reports on Xenta mouse and GameSir controller receivers.
//!
//! Many budget 2.4 GHz receivers (generic "2.4G Wireless Device" dongles, third-party
//! Xbox 360-style pads) expose none of these to Windows; their battery is only visible
//! through vendor software. Those are collected as "seen without battery" so the UI can
//! explain why they are not listed.

use std::{
    collections::HashSet,
    ffi::c_void,
    mem::size_of,
    ptr,
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Devices::{
            DeviceAndDriverInstallation::{
                DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, GUID_DEVCLASS_BATTERY, HDEVINFO,
                SETUP_DI_REGISTRY_PROPERTY, SP_DEVICE_INTERFACE_DATA,
                SP_DEVICE_INTERFACE_DETAIL_DATA_W, SP_DEVINFO_DATA, SPDRP_DEVICEDESC,
                SPDRP_FRIENDLYNAME, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces,
                SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW, SetupDiGetDevicePropertyW,
                SetupDiGetDeviceRegistryPropertyW,
            },
            HumanInterfaceDevice::{
                HIDP_CAPS, HIDP_REPORT_TYPE, HIDP_VALUE_CAPS, HidD_GetFeature, HidD_GetHidGuid,
                HidD_GetInputReport, HidD_GetPreparsedData, HidD_GetProductString, HidP_Feature,
                HidP_GetCaps, HidP_GetUsageValue, HidP_GetValueCaps, HidP_Input,
                PHIDP_PREPARSED_DATA,
            },
            Properties::{DEVPKEY_Device_ContainerId, DEVPROPTYPE},
        },
        Foundation::{
            CloseHandle, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0,
        },
        Storage::FileSystem::{
            CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ,
            FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile, WriteFile,
        },
        System::{
            IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED},
            Power::{
                BATTERY_CHARGING, BATTERY_DISCHARGING, BATTERY_INFORMATION, BATTERY_POWER_ON_LINE,
                BATTERY_QUERY_INFORMATION, BATTERY_STATUS, BATTERY_TAG_INVALID,
                BATTERY_UNKNOWN_CAPACITY, BATTERY_WAIT_STATUS, BatteryInformation,
                IOCTL_BATTERY_QUERY_INFORMATION, IOCTL_BATTERY_QUERY_STATUS,
                IOCTL_BATTERY_QUERY_TAG,
            },
            Threading::{CreateEventW, WaitForSingleObject},
        },
        UI::Input::XboxController::{
            BATTERY_DEVTYPE_GAMEPAD, BATTERY_LEVEL_EMPTY, BATTERY_LEVEL_FULL, BATTERY_LEVEL_LOW,
            BATTERY_LEVEL_MEDIUM, BATTERY_TYPE_ALKALINE, BATTERY_TYPE_NIMH,
            XINPUT_BATTERY_INFORMATION, XINPUT_CAPABILITIES, XINPUT_FLAG_GAMEPAD,
            XInputGetBatteryInformation, XInputGetCapabilities,
        },
    },
    core::PCWSTR,
};

use crate::{
    collector::{clean_name, infer_kind},
    models::Device,
};

const GENERIC_DEVICE_CONTROLS: u16 = 0x06;
const BATTERY_STRENGTH_USAGE: u16 = 0x20;
const MAX_INTERFACES: u32 = 96;

#[derive(Default)]
pub struct WirelessScan {
    /// Devices that reported a battery level.
    pub devices: Vec<Device>,
    /// Names of HID devices that were present but did not report a battery level:
    /// wireless-looking peripherals and game controllers. Used for helpful
    /// empty-state messages.
    pub seen_without_battery: Vec<String>,
}

struct XInputScan {
    devices: Vec<Device>,
    has_wired_controller: bool,
}

struct Reading {
    percent: Option<u8>,
    status: &'static str,
}

/// Finds battery-powered wireless peripherals that Windows knows about outside of
/// Bluetooth GATT: battery-class devices (HID over any transport, UPSes, ...), HID
/// battery-strength usages and wireless Xbox-compatible controllers via XInput.
pub fn scan_wireless() -> WirelessScan {
    let mut devices = scan_battery_class();
    let (hid_devices, seen_names) = scan_hid_battery();
    for candidate in hid_devices {
        push_unique(&mut devices, candidate);
    }
    let xinput = scan_xinput_battery();
    let has_xinput_controller = !xinput.devices.is_empty();
    for candidate in xinput.devices {
        push_unique(&mut devices, candidate);
    }

    // Keep only names of devices that are not already shown with a reading.
    let mut names: Vec<String> = Vec::new();
    for name in seen_names {
        // A wired XInput slot does not account for unrelated HID gamepads.
        if (has_xinput_controller || xinput.has_wired_controller)
            && name.to_ascii_lowercase().contains("xbox")
        {
            continue;
        }
        if names
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&name))
        {
            continue;
        }
        if devices
            .iter()
            .any(|device| device.name.eq_ignore_ascii_case(&name))
        {
            continue;
        }
        names.push(name);
    }
    names.truncate(4);

    WirelessScan {
        devices,
        seen_without_battery: names,
    }
}

/// The three scans can surface the same physical peripheral, so keep one entry per name.
fn push_unique(devices: &mut Vec<Device>, candidate: Device) {
    let duplicate = devices.iter().any(|existing| {
        existing.id == candidate.id || existing.name.eq_ignore_ascii_case(&candidate.name)
    });
    if !duplicate {
        devices.push(candidate);
    }
}

fn looks_wireless(product: &str) -> bool {
    let lower = product.to_ascii_lowercase();
    lower.contains("wireless")
        || lower.contains("2.4g")
        || lower.contains("2.4 g")
        || lower.contains("wi-fi")
        || lower.contains("wifi")
}

fn clean_device_name(raw: &str) -> String {
    let mut name = raw
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .chars()
        .filter(|character| !character.is_control())
        .collect::<String>();
    // Windows often labels the battery-class child "… (Battery)".
    if let Some(stripped) = strip_suffix_ignore_case(&name, " (battery)") {
        name = stripped.trim().to_string();
    }
    let name: String = name.chars().take(48).collect();
    if name.is_empty() {
        "Wireless device".into()
    } else {
        name
    }
}

fn strip_suffix_ignore_case<'a>(text: &'a str, suffix: &str) -> Option<&'a str> {
    if text.len() >= suffix.len() && text[text.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
    {
        Some(&text[..text.len() - suffix.len()])
    } else {
        None
    }
}

/* ------------------------------------------------------------------ */
/* Win32 helpers                                                       */
/* ------------------------------------------------------------------ */

fn open_device(path: &str) -> Option<HANDLE> {
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
        .ok()
    }
}

// Each transfer has its own event. Any pending operation must finish before
// the OVERLAPPED and its buffer can be dropped, including after cancellation.
fn transfer(handle: HANDLE, buffer: &mut [u8], write: bool, timeout_ms: u32) -> Option<usize> {
    unsafe {
        let event = CreateEventW(None, true, false, PCWSTR::null()).ok()?;
        let mut op = OVERLAPPED {
            hEvent: event,
            ..Default::default()
        };
        let started = if write {
            WriteFile(handle, Some(buffer), None, Some(&mut op))
        } else {
            ReadFile(handle, Some(buffer), None, Some(&mut op))
        };
        let mut transferred = 0;
        let result = match started {
            // windows-rs wraps Win32 error codes in HRESULTs.
            Err(error) if error.code() != ERROR_IO_PENDING.to_hresult() => None,
            _ => {
                if WaitForSingleObject(event, timeout_ms) != WAIT_OBJECT_0 {
                    let _ = CancelIoEx(handle, Some(&op));
                }
                GetOverlappedResult(handle, &op, &mut transferred, true)
                    .ok()
                    .map(|_| transferred as usize)
            }
        };
        let _ = CloseHandle(event);
        result
    }
}

#[derive(Clone, Copy)]
enum Receiver {
    Mouse,
    GameSir,
}

impl Receiver {
    fn identify(path: &str, caps: &HIDP_CAPS) -> Option<Self> {
        let path = path.to_ascii_lowercase();
        match (
            caps.UsagePage,
            caps.Usage,
            caps.InputReportByteLength,
            caps.OutputReportByteLength,
        ) {
            (0x0a, 0, 5, 0) if path.contains("vid_1d57&pid_fa60&mi_02&col03#") => Some(Self::Mouse),
            (0xff7a, 1, 65, 65) if path.contains("vid_3537&pid_1098&mi_02#") => Some(Self::GameSir),
            _ => None,
        }
    }

    fn read(self, path: &str) -> Option<Reading> {
        let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let access = match self {
            Self::Mouse => GENERIC_READ.0,
            Self::GameSir => GENERIC_READ.0 | GENERIC_WRITE.0,
        };
        let handle = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                None,
            )
            .ok()?
        };
        let reading = match self {
            Self::Mouse => read_mouse(handle),
            Self::GameSir => read_gamesir(handle),
        };
        let _ = unsafe { CloseHandle(handle) };
        reading
    }
}

fn read_mouse(handle: HANDLE) -> Option<Reading> {
    // This receiver pushes a frame every four seconds. A link event is
    // not a zero reading, and the first 100% after waking can be spurious.
    let mut previous = None;
    for _ in 0..3 {
        let mut frame = [0; 5];
        let count = transfer(handle, &mut frame, false, 4800)?;
        let [3, model, 0x40, state @ 1..=3, level @ 0..=100] = frame else {
            previous = None;
            continue;
        };
        if count != frame.len() {
            return None;
        }
        if state == 1 && level == 100 && previous != Some(model) {
            previous = Some(model);
            continue;
        }
        let status = match state {
            1 => "discharging",
            2 => "plugged",
            _ => "charging",
        };
        return Some(Reading {
            percent: Some(level),
            status,
        });
    }
    None
}

fn read_gamesir(handle: HANDLE) -> Option<Reading> {
    // GameSir 3537:1098 presents a wired XInput facade. Request status
    // only on the FF7A vendor collection, ignoring unsolicited state frames.
    let mut query = [0; 65];
    query[1..3].copy_from_slice(&[1, 1]);
    if transfer(handle, &mut query, true, 600)? != query.len() {
        return None;
    }
    let deadline = Instant::now() + Duration::from_millis(1200);
    let mut reply = [0; 65];
    while Instant::now() < deadline {
        let remaining = deadline
            .saturating_duration_since(Instant::now())
            .as_millis() as u32;
        if transfer(handle, &mut reply, false, remaining)? != reply.len() || reply[..2] != [0, 1] {
            continue;
        }
        return match reply[19] {
            level @ 0..=100 => Some(Reading {
                percent: Some(level),
                status: "discharging",
            }),
            0xff => Some(Reading {
                percent: None,
                status: "charging",
            }),
            _ => None,
        };
    }
    None
}

fn interface_detail(
    set: HDEVINFO,
    interface: &SP_DEVICE_INTERFACE_DATA,
) -> Option<(String, SP_DEVINFO_DATA)> {
    let mut needed = 0u32;
    let _ = unsafe {
        SetupDiGetDeviceInterfaceDetailW(set, interface, None, 0, Some(&mut needed), None)
    };
    if needed == 0 || needed as usize > 16 * 1024 {
        return None;
    }

    let mut buffer = vec![0u8; needed as usize];
    let detail = buffer.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
    unsafe {
        ptr::write(
            detail as *mut u32,
            size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32,
        );
    }
    let mut devinfo = SP_DEVINFO_DATA {
        cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
        ..Default::default()
    };
    unsafe {
        SetupDiGetDeviceInterfaceDetailW(
            set,
            interface,
            Some(detail),
            needed,
            None,
            Some(&mut devinfo),
        )
        .ok()?;
    }

    // SP_DEVICE_INTERFACE_DETAIL_DATA_W is cbSize followed by a variable-length
    // UTF-16 DevicePath that starts at byte offset 4 on every architecture.
    let units = (needed as usize - 4) / 2;
    let path_slice =
        unsafe { std::slice::from_raw_parts((detail as *const u8).add(4) as *const u16, units) };
    let length = path_slice
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(path_slice.len());
    Some((String::from_utf16_lossy(&path_slice[..length]), devinfo))
}

fn registry_property(
    set: HDEVINFO,
    info: &SP_DEVINFO_DATA,
    property: SETUP_DI_REGISTRY_PROPERTY,
) -> String {
    let mut buffer = [0u8; 1024];
    let mut property_type = 0u32;
    if unsafe {
        SetupDiGetDeviceRegistryPropertyW(
            set,
            info,
            property,
            Some(&mut property_type),
            Some(&mut buffer),
            None,
        )
    }
    .is_err()
    {
        return String::new();
    }
    let units: Vec<u16> = buffer
        .chunks_exact(2)
        .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
        .take_while(|&unit| unit != 0)
        .collect();
    String::from_utf16_lossy(&units).trim().to_string()
}

fn container_key(set: HDEVINFO, info: &SP_DEVINFO_DATA) -> Option<[u8; 16]> {
    let mut property_type = DEVPROPTYPE::default();
    let mut buffer = [0u8; 16];
    if unsafe {
        SetupDiGetDevicePropertyW(
            set,
            info,
            &DEVPKEY_Device_ContainerId,
            &mut property_type,
            Some(&mut buffer),
            None,
            0,
        )
    }
    .is_ok()
    {
        Some(buffer)
    } else {
        None
    }
}

/* ------------------------------------------------------------------ */
/* 1. Windows battery class                                            */
/* ------------------------------------------------------------------ */

fn read_battery_handle(handle: HANDLE) -> Option<Reading> {
    let mut returned = 0u32;

    // Timeout 0 asks for the current tag immediately instead of waiting for a change.
    let timeout = 0u32;
    let mut tag = 0u32;
    unsafe {
        DeviceIoControl(
            handle,
            IOCTL_BATTERY_QUERY_TAG,
            Some(&timeout as *const u32 as *const c_void),
            size_of::<u32>() as u32,
            Some(&mut tag as *mut u32 as *mut c_void),
            size_of::<u32>() as u32,
            Some(&mut returned),
            None,
        )
        .ok()?;
    }
    if tag == BATTERY_TAG_INVALID {
        return None;
    }

    let query = BATTERY_QUERY_INFORMATION {
        BatteryTag: tag,
        InformationLevel: BatteryInformation,
        AtRate: 0,
    };
    let mut information = BATTERY_INFORMATION::default();
    unsafe {
        DeviceIoControl(
            handle,
            IOCTL_BATTERY_QUERY_INFORMATION,
            Some(&query as *const BATTERY_QUERY_INFORMATION as *const c_void),
            size_of::<BATTERY_QUERY_INFORMATION>() as u32,
            Some(&mut information as *mut BATTERY_INFORMATION as *mut c_void),
            size_of::<BATTERY_INFORMATION>() as u32,
            Some(&mut returned),
            None,
        )
        .ok()?;
    }
    if information.FullChargedCapacity == 0
        || information.FullChargedCapacity == BATTERY_UNKNOWN_CAPACITY
    {
        return None;
    }

    let wait = BATTERY_WAIT_STATUS {
        BatteryTag: tag,
        Timeout: 0,
        PowerState: 0,
        LowCapacity: 0,
        HighCapacity: 0,
    };
    let mut status = BATTERY_STATUS::default();
    unsafe {
        DeviceIoControl(
            handle,
            IOCTL_BATTERY_QUERY_STATUS,
            Some(&wait as *const BATTERY_WAIT_STATUS as *const c_void),
            size_of::<BATTERY_WAIT_STATUS>() as u32,
            Some(&mut status as *mut BATTERY_STATUS as *mut c_void),
            size_of::<BATTERY_STATUS>() as u32,
            Some(&mut returned),
            None,
        )
        .ok()?;
    }
    if status.Capacity == BATTERY_UNKNOWN_CAPACITY {
        return None;
    }

    let percent = ((status.Capacity as f64 / information.FullChargedCapacity as f64) * 100.0)
        .round()
        .clamp(0.0, 100.0) as u8;
    let charging = (status.PowerState & BATTERY_CHARGING) != 0;
    let discharging = (status.PowerState & BATTERY_DISCHARGING) != 0;
    let online = (status.PowerState & BATTERY_POWER_ON_LINE) != 0;
    let state = if charging {
        "charging"
    } else if discharging {
        "discharging"
    } else if online {
        if percent >= 100 { "full" } else { "plugged" }
    } else {
        "unknown"
    };

    Some(Reading {
        percent: Some(percent),
        status: state,
    })
}

/// Enumerates every present battery-class device except ACPI system batteries
/// (those are already represented by the single "This PC" system battery).
fn scan_battery_class() -> Vec<Device> {
    let mut devices = Vec::new();
    unsafe {
        let Ok(set) = SetupDiGetClassDevsW(
            Some(&GUID_DEVCLASS_BATTERY),
            PCWSTR::null(),
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        ) else {
            return devices;
        };

        let mut index = 0u32;
        while index < MAX_INTERFACES {
            let mut interface = SP_DEVICE_INTERFACE_DATA {
                cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInterfaces(set, None, &GUID_DEVCLASS_BATTERY, index, &mut interface)
                .is_err()
            {
                break;
            }
            index += 1;

            let Some((path, devinfo)) = interface_detail(set, &interface) else {
                continue;
            };
            let lower_path = path.to_ascii_lowercase();
            // System batteries (ACPI) are aggregated by GetSystemPowerStatus.
            if lower_path.contains("acpi#") {
                continue;
            }

            let handle = open_device(&path);
            let Some(handle) = handle else { continue };
            let reading = read_battery_handle(handle);
            let _ = CloseHandle(handle);
            let Some(reading) = reading else { continue };

            let friendly = registry_property(set, &devinfo, SPDRP_FRIENDLYNAME);
            let description = registry_property(set, &devinfo, SPDRP_DEVICEDESC);
            let raw_name = if !friendly.is_empty() {
                friendly
            } else if !description.is_empty() {
                description
            } else {
                "Wireless device".into()
            };
            let name = clean_device_name(&raw_name);

            devices.push(Device {
                id: format!("battery:{lower_path}"),
                kind: infer_kind(&name).into(),
                name,
                percent: reading.percent,
                status: reading.status.into(),
                connected: true,
                source: "wireless".into(),
                demo: false,
            });
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    devices
}

/* ------------------------------------------------------------------ */
/* 2. XInput wireless controllers                                      */
/* ------------------------------------------------------------------ */

/// Wireless Xbox-compatible controllers (Xbox Wireless Adapter, Bluetooth, or a
/// third-party 2.4 GHz receiver that XInput recognises) report a coarse battery
/// level. Wired pads report BATTERY_TYPE_WIRED and are skipped.
fn scan_xinput_battery() -> XInputScan {
    let mut devices: Vec<Device> = Vec::new();
    let mut has_wired_controller = false;

    for slot in 0..4u32 {
        let mut capabilities = XINPUT_CAPABILITIES::default();
        let mut battery = XINPUT_BATTERY_INFORMATION::default();
        let (caps_ok, battery_ok) = unsafe {
            (
                XInputGetCapabilities(slot, XINPUT_FLAG_GAMEPAD, &mut capabilities) == 0,
                XInputGetBatteryInformation(slot, BATTERY_DEVTYPE_GAMEPAD, &mut battery) == 0,
            )
        };
        if !caps_ok {
            continue;
        }
        if !battery_ok {
            continue;
        }
        if battery.BatteryType == windows::Win32::UI::Input::XboxController::BATTERY_TYPE_WIRED {
            has_wired_controller = true;
            continue;
        }
        if battery.BatteryType != BATTERY_TYPE_ALKALINE && battery.BatteryType != BATTERY_TYPE_NIMH
        {
            continue;
        }

        // XInput has no percentage: empty, low, medium and full map to mid-band values.
        let percent = if battery.BatteryLevel == BATTERY_LEVEL_FULL {
            100
        } else if battery.BatteryLevel == BATTERY_LEVEL_MEDIUM {
            60
        } else if battery.BatteryLevel == BATTERY_LEVEL_LOW {
            25
        } else if battery.BatteryLevel == BATTERY_LEVEL_EMPTY {
            5
        } else {
            continue;
        };

        let mut name = "Xbox Wireless Controller".to_string();
        let mut suffix = 2;
        while devices
            .iter()
            .any(|existing| existing.name.eq_ignore_ascii_case(&name))
        {
            name = format!("Xbox Wireless Controller {suffix}");
            suffix += 1;
        }

        let status = if percent >= 100 {
            "full"
        } else {
            "discharging"
        };
        devices.push(Device {
            id: format!("xinput:{slot}"),
            kind: "controller".into(),
            name,
            percent: Some(percent),
            status: status.into(),
            connected: true,
            source: "wireless".into(),
            demo: false,
        });
    }

    XInputScan {
        devices,
        has_wired_controller,
    }
}

/* ------------------------------------------------------------------ */
/* 3. HID battery-strength usage                                       */
/* ------------------------------------------------------------------ */

fn value_caps_for(
    kind: HIDP_REPORT_TYPE,
    count: u16,
    preparsed: PHIDP_PREPARSED_DATA,
) -> Vec<HIDP_VALUE_CAPS> {
    if count == 0 {
        return Vec::new();
    }
    let mut caps = vec![HIDP_VALUE_CAPS::default(); count as usize];
    let mut length = count;
    if unsafe { HidP_GetValueCaps(kind, caps.as_mut_ptr(), &mut length, preparsed) }.is_ok() {
        caps.truncate(length as usize);
        caps
    } else {
        Vec::new()
    }
}

fn is_battery_strength(cap: &HIDP_VALUE_CAPS) -> bool {
    if cap.UsagePage != GENERIC_DEVICE_CONTROLS {
        return false;
    }
    // The anonymous union is plain data copied out of the HID parser.
    unsafe {
        if cap.IsRange {
            BATTERY_STRENGTH_USAGE >= cap.Anonymous.Range.UsageMin
                && BATTERY_STRENGTH_USAGE <= cap.Anonymous.Range.UsageMax
        } else {
            cap.Anonymous.NotRange.Usage == BATTERY_STRENGTH_USAGE
        }
    }
}

fn read_hid_battery_strength(
    handle: HANDLE,
    caps: &HIDP_CAPS,
    preparsed: PHIDP_PREPARSED_DATA,
    kind: HIDP_REPORT_TYPE,
) -> Option<u8> {
    let (count, report_length) = if kind == HidP_Feature {
        (caps.NumberFeatureValueCaps, caps.FeatureReportByteLength)
    } else {
        (caps.NumberInputValueCaps, caps.InputReportByteLength)
    };
    let length = report_length as usize;
    if length == 0 || length > 4096 {
        return None;
    }

    for cap in value_caps_for(kind, count, preparsed) {
        if !is_battery_strength(&cap) {
            continue;
        }
        let mut report = vec![0u8; length];
        report[0] = cap.ReportID;
        let received = unsafe {
            if kind == HidP_Feature {
                HidD_GetFeature(handle, report.as_mut_ptr() as *mut c_void, length as u32)
            } else {
                HidD_GetInputReport(handle, report.as_mut_ptr() as *mut c_void, length as u32)
            }
        };
        if !received {
            continue;
        }
        let mut value = 0u32;
        let status = unsafe {
            HidP_GetUsageValue(
                kind,
                GENERIC_DEVICE_CONTROLS,
                Some(cap.LinkCollection),
                BATTERY_STRENGTH_USAGE,
                &mut value,
                preparsed,
                &report,
            )
        };
        // 0 is commonly what an all-zero report decodes to when a device is idle;
        // only trust a real 1–100 reading.
        if status.is_ok() && (1..=100).contains(&value) {
            return Some(value as u8);
        }
    }
    None
}

/// Enumerates HID collections and reads the standard battery-strength usage when
/// present. Returns any devices found plus names of wireless-looking HID devices
/// and game controllers that had no battery reading (used for empty-state hints).
fn scan_hid_battery() -> (Vec<Device>, Vec<String>) {
    let mut devices = Vec::new();
    let mut pending = Vec::new();
    // Containers (physical devices) that reported a reading, and those already
    // added to the "without battery" list.
    let mut reported_containers: HashSet<[u8; 16]> = HashSet::new();
    let mut seen_containers: HashSet<[u8; 16]> = HashSet::new();

    unsafe {
        let guid = HidD_GetHidGuid();
        let Ok(set) = SetupDiGetClassDevsW(
            Some(&guid),
            PCWSTR::null(),
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        ) else {
            return (devices, Vec::new());
        };

        let mut index = 0u32;
        while index < MAX_INTERFACES {
            let mut interface = SP_DEVICE_INTERFACE_DATA {
                cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInterfaces(set, None, &guid, index, &mut interface).is_err() {
                break;
            }
            index += 1;

            let Some((path, devinfo)) = interface_detail(set, &interface) else {
                continue;
            };
            // Keyboard and mouse boot collections are held exclusively by Windows;
            // opening them would just fail, so skip them cheaply.
            if path.ends_with("\\kbd") || path.ends_with("\\mouse") {
                continue;
            }
            let Some(handle) = open_device(&path) else {
                continue;
            };

            let mut product_buffer = [0u16; 128];
            let product =
                if HidD_GetProductString(handle, product_buffer.as_mut_ptr() as *mut c_void, 256) {
                    let length = product_buffer
                        .iter()
                        .position(|&unit| unit == 0)
                        .unwrap_or(product_buffer.len());
                    String::from_utf16_lossy(&product_buffer[..length])
                        .trim()
                        .to_string()
                } else {
                    String::new()
                };
            let friendly = registry_property(set, &devinfo, SPDRP_FRIENDLYNAME);
            let description = registry_property(set, &devinfo, SPDRP_DEVICEDESC);

            let mut reading = None;
            let mut receiver = None;
            let mut is_game_controller = false;
            let mut preparsed = PHIDP_PREPARSED_DATA::default();
            if HidD_GetPreparsedData(handle, &mut preparsed) {
                let mut caps = HIDP_CAPS::default();
                if HidP_GetCaps(preparsed, &mut caps).is_ok() {
                    // Generic Desktop joystick (0x04) or game pad (0x05) top-level collection.
                    is_game_controller =
                        caps.UsagePage == 0x01 && (caps.Usage == 0x04 || caps.Usage == 0x05);
                    reading = read_hid_battery_strength(handle, &caps, preparsed, HidP_Feature)
                        .or_else(|| {
                            read_hid_battery_strength(handle, &caps, preparsed, HidP_Input)
                        });
                    if reading.is_none() {
                        receiver = Receiver::identify(&path, &caps);
                    }
                }
                let _ = windows::Win32::Devices::HumanInterfaceDevice::HidD_FreePreparsedData(
                    preparsed,
                );
            }
            let _ = CloseHandle(handle);

            let container = container_key(set, &devinfo);
            let raw_name = match clean_name(&product) {
                Some(name) if !name.is_empty() => name,
                _ if !friendly.is_empty() => friendly.clone(),
                _ if !description.is_empty() => description.clone(),
                _ => "Wireless device".into(),
            };
            let name = clean_device_name(&raw_name);

            let (name, kind, reading) = if let Some(receiver) = receiver {
                let (name, kind) = match receiver {
                    Receiver::Mouse => ("2.4G Mouse", "mouse"),
                    Receiver::GameSir => ("GameSir Controller", "controller"),
                };
                let report = receiver.read(&path).unwrap_or(Reading {
                    percent: None,
                    status: "waiting",
                });
                (name.to_owned(), kind, report)
            } else if let Some(percent) = reading {
                let kind = infer_kind(&name);
                (
                    name,
                    kind,
                    Reading {
                        percent: Some(percent),
                        status: "discharging",
                    },
                )
            } else {
                // No battery reading: remember wireless-looking devices and game
                // controllers so the empty state can say why they are not listed.
                let mentions_wireless = looks_wireless(&product)
                    || looks_wireless(&friendly)
                    || looks_wireless(&description);
                if !mentions_wireless && !is_game_controller {
                    continue;
                }
                if let Some(key) = container
                    && (reported_containers.contains(&key) || !seen_containers.insert(key))
                {
                    continue;
                }
                pending.push((container, name));
                continue;
            };

            if let Some(key) = container
                && !reported_containers.insert(key)
            {
                continue;
            }

            let id = match container {
                Some(key) => format!("hid:{key:02x?}"),
                None => format!("hid:{}", path.to_ascii_lowercase()),
            };

            // Another top-level collection of the same peripheral may have already
            // produced this reading under the same product name.
            if devices
                .iter()
                .any(|existing: &Device| existing.name.eq_ignore_ascii_case(&name))
            {
                continue;
            }

            devices.push(Device {
                id,
                kind: kind.into(),
                name,
                percent: reading.percent,
                status: reading.status.into(),
                connected: reading.status != "waiting",
                source: "wireless".into(),
                demo: false,
            });
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }

    // A generic collection may have appeared before the vendor interface.
    let missing = pending
        .into_iter()
        .filter(|(key, _)| !key.is_some_and(|id| reported_containers.contains(&id)))
        .map(|(_, name)| name)
        .collect();
    (devices, missing)
}
