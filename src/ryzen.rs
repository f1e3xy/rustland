//! The regular island never needs elevation. Only the explicit sensor action
//! starts a separate copy in reader mode, with no tray, settings or media access.
use crate::temperature::{Reading, Source};
use std::{
    os::windows::ffi::OsStrExt,
    sync::atomic::{AtomicU64, Ordering},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{Memory::*, SystemInformation::GetTickCount64},
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::*},
    },
    core::w,
};

pub fn installed() -> bool {
    cfg!(ryzen_sdk)
        && windows_registry::LOCAL_MACHINE
            .open(r"SOFTWARE\AMD\RyzenMasterMonitoringSDK")
            .and_then(|k| k.get_string("VersionNumber"))
            .is_ok_and(|v| v.starts_with("3.1."))
}

pub fn start() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let path: Vec<_> = exe.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            w!("runas"),
            path.as_ptr(),
            w!("--ryzen-sensor"),
            std::ptr::null(),
            SW_HIDE,
        ) as isize
            > 32
    }
}

fn name(pid: u32) -> Vec<u16> {
    format!(r"Local\Rustland.Ryzen.v1.{pid}")
        .encode_utf16()
        .chain([0])
        .collect()
}

// One page-aligned 64-bit value, with monotonic milliseconds in the upper
// 48 bits and hundredths of a degree below. No files, pointers or commands.
struct Channel(MEMORY_MAPPED_VIEW_ADDRESS, HANDLE);
impl Drop for Channel {
    fn drop(&mut self) {
        unsafe {
            UnmapViewOfFile(self.0);
            CloseHandle(self.1);
        }
    }
}
impl Channel {
    fn map(handle: HANDLE, access: FILE_MAP) -> Option<Self> {
        if handle.is_null() {
            return None;
        }
        unsafe {
            let view = MapViewOfFile(handle, access, 0, 0, 8);
            if view.Value.is_null() {
                CloseHandle(handle);
                return None;
            }
            Some(Self(view, handle))
        }
    }
    fn value(&self) -> &AtomicU64 {
        // MapViewOfFile maps at least eight bytes aligned to a page. Only
        // the producer uses store, and the reader performs a single load.
        unsafe { &*self.0.Value.cast::<AtomicU64>() }
    }
}

fn decode(raw: u64, now: u64) -> Option<Reading> {
    let celsius = (raw as u16) as f32 / 100.;
    if now.checked_sub(raw >> 16)? > 5000 || !(1.0..=150.).contains(&celsius) {
        return None;
    }
    Some(Reading {
        celsius,
        source: Source::RyzenMaster,
    })
}

pub fn read(pid: u32) -> Option<Reading> {
    let handle = unsafe { OpenFileMappingW(FILE_MAP_READ, 0, name(pid).as_ptr()) };
    let map = Channel::map(handle, FILE_MAP_READ)?;
    decode(map.value().load(Ordering::Acquire), unsafe {
        GetTickCount64()
    })
}

#[cfg(not(ryzen_sdk))]
pub fn run() -> i32 {
    1
}

#[cfg(ryzen_sdk)]
pub fn run() -> i32 {
    unsafe extern "C" {
        fn ryzen_open() -> i32;
        fn ryzen_temperature() -> f64;
        fn ryzen_close();
    }
    if !installed() {
        return 1;
    }
    unsafe {
        let hwnd = FindWindowW(crate::CLASS, w!("Rustland"));
        let mut pid = 0;
        if hwnd.is_null() || GetWindowThreadProcessId(hwnd, &mut pid) == 0 {
            return 3;
        }
        let handle = CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            std::ptr::null(),
            PAGE_READWRITE,
            0,
            8,
            name(pid).as_ptr(),
        );
        if handle.is_null() {
            return 4;
        }
        // Never write into a pre-existing mapping. This also prevents a second reader.
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(handle);
            return 5;
        }
        let Some(map) = Channel::map(handle, FILE_MAP_WRITE) else {
            return 6;
        };
        let status = ryzen_open();
        if status != 0 {
            ryzen_close();
            return 10 + status;
        }
        let mut failures = 0;
        loop {
            let mut current = 0;
            if GetWindowThreadProcessId(hwnd, &mut current) == 0 || current != pid {
                break;
            }
            let temp = ryzen_temperature();
            if (1.0..=150.).contains(&temp) {
                map.value().store(
                    (GetTickCount64() << 16) | (temp * 100.).round() as u64,
                    Ordering::Release,
                );
                failures = 0;
            } else {
                failures += 1;
                if failures >= 5 {
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        ryzen_close();
        if failures >= 5 { 20 } else { 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_or_stale_samples() {
        let sample = (5000 << 16) | 5377;
        assert_eq!(decode(sample, 6000).unwrap().celsius, 53.77);
        assert!(decode(sample, 4999).is_none());
        assert!(decode(sample, 10001).is_none());
        assert!(decode(0, 1).is_none());
        assert!(decode(65535, 1).is_none());
    }
    #[test]
    #[ignore = "Requires a running Rustland island with the AMD sensor active"]
    fn live_ryzen() {
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(FindWindowW(crate::CLASS, w!("Rustland")), &mut pid);
        }
        assert_ne!(pid, 0);
        for _ in 0..3 {
            let reading = read(pid).expect("No fresh reading from the AMD helper");
            assert_eq!(reading.source, Source::RyzenMaster);
            println!("AMD Ryzen Master SDK: {:.2} C", reading.celsius);
            std::thread::sleep(std::time::Duration::from_millis(1200));
        }
    }
}
