//! Read-only temperature sources for the metrics worker.
use std::time::{SystemTime, UNIX_EPOCH};
use windows_sys::{
    Win32::{Foundation::CloseHandle, System::Memory::*},
    core::w,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    RyzenMaster,
    Afterburner,
    AfterburnerCore,
}
impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::RyzenMaster => "AMD Ryzen Master SDK",
            Self::Afterburner => "MSI Afterburner",
            Self::AfterburnerCore => "MSI Afterburner · hottest core",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub celsius: f32,
    pub source: Source,
}

pub fn read() -> Option<Reading> {
    crate::ryzen::read(std::process::id()).or_else(afterburner)
}

fn afterburner() -> Option<Reading> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    unsafe {
        let handle = OpenFileMappingW(FILE_MAP_READ, 0, w!("MAHMSharedMemory"));
        if handle.is_null() {
            return None;
        }
        let view = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, 0);
        CloseHandle(handle);
        if view.Value.is_null() {
            return None;
        }
        let mut info = MEMORY_BASIC_INFORMATION::default();
        let result = if VirtualQuery(view.Value, &mut info, size_of_val(&info)) != 0
            && info.State == MEM_COMMIT
            && info.BaseAddress == view.Value
            && info.Protect & (PAGE_NOACCESS | PAGE_GUARD) == 0
        {
            // The producer owns the data. Read only aligned words inside the
            // verified view, without creating references to mutable shared bytes.
            parse(info.RegionSize, now, |offset| {
                view.Value
                    .cast::<u8>()
                    .add(offset)
                    .cast::<u32>()
                    .read_volatile()
            })
        } else {
            None
        };
        UnmapViewOfFile(view);
        result
    }
}

const SIGNATURE: u32 = 0x4d41484d;
const CPU_TEMPERATURE: u32 = 0x80;
// Five MAX_PATH strings precede the value. The source ID follows five DWORDs.
const DATA: usize = 5 * 260;
const SOURCE: usize = DATA + 20;

fn parse(len: usize, now: u64, word: impl Fn(usize) -> u32) -> Option<Reading> {
    if len < 32 || word(0) != SIGNATURE || word(4) >> 16 != 2 {
        return None;
    }
    let start = word(8) as usize;
    let count = word(12) as usize;
    let stride = word(16) as usize;
    let poll = word(20);
    if start < 32
        || stride < SOURCE + 4
        || (start | stride) & 3 != 0
        || count > 4096
        || start.checked_add(count.checked_mul(stride)?)? > len
        || now.abs_diff(poll.into()) > 15
    {
        return None;
    }
    let mut hottest: Option<f32> = None;
    let mut cpu = None;
    for i in 0..count {
        let base = start + i * stride;
        if word(base + SOURCE) != CPU_TEMPERATURE {
            continue;
        }
        let raw = f32::from_bits(word(base + DATA));
        let units = word(base + 260).to_le_bytes();
        let celsius = match units.split(|&b| b == 0).next()? {
            [.., b'C'] => raw,
            [.., b'F'] => (raw - 32.) / 1.8,
            _ => continue,
        };
        if !(1.0..=150.0).contains(&celsius) {
            continue;
        }
        // The nonlocalized source is "CPU temperature" or "CPU1 temperature", etc.
        match word(base).to_le_bytes() {
            [b'C', b'P', b'U', b' '] => {
                cpu = Some(celsius);
                break;
            }
            [b'C', b'P', b'U', b'0'..=b'9'] => hottest = Some(hottest.unwrap_or(0.).max(celsius)),
            _ => (),
        }
    }
    if word(0) != SIGNATURE || word(20) != poll {
        return None;
    }
    Some(Reading {
        celsius: cpu.or(hottest)?,
        source: if cpu.is_none() {
            Source::AfterburnerCore
        } else {
            Source::Afterburner
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Vec<u32> {
        let mut data = vec![0; (32 + 3 * 1324) / 4];
        data[..6].copy_from_slice(&[SIGNATURE, 0x20000, 32, 3, 1324, 100]);
        for (i, (name, temp)) in [(b"GPU ", 72_f32), (b"CPU1", 61.), (b"CPU ", 54.5)]
            .into_iter()
            .enumerate()
        {
            let base = (32 + i * 1324) / 4;
            data[base] = u32::from_le_bytes(*name);
            data[base + 65] = u32::from_le_bytes([0xb0, b'C', 0, 0]);
            data[base + DATA / 4] = temp.to_bits();
            data[base + SOURCE / 4] = if i == 0 { 0 } else { CPU_TEMPERATURE };
        }
        data
    }
    fn sample(data: &[u32]) -> Option<Reading> {
        parse(size_of_val(data), 101, |off| data[off / 4])
    }
    #[test]
    fn prefers_cpu_then_hottest_core_and_ignores_gpu() {
        let mut data = fixture();
        assert_eq!(
            sample(&data),
            Some(Reading {
                celsius: 54.5,
                source: Source::Afterburner
            })
        );
        data[(32 + 2 * 1324) / 4] = u32::from_le_bytes(*b"CPU2");
        assert_eq!(
            sample(&data),
            Some(Reading {
                celsius: 61.,
                source: Source::AfterburnerCore
            })
        );
        data[(32 + 1324 + DATA) / 4] = f32::MAX.to_bits();
        data[(32 + 2 * 1324 + DATA) / 4] = f32::NAN.to_bits();
        assert_eq!(sample(&data), None);
    }
    #[test]
    fn rejects_stale_or_malformed_views() {
        let data = fixture();
        for (index, bad) in [
            (0, 0xdead),
            (1, 0),
            (2, 33),
            (3, u32::MAX),
            (4, 1300),
            (5, 60),
        ] {
            let mut copy = data.clone();
            copy[index] = bad;
            assert_eq!(sample(&copy), None);
        }
        assert_eq!(sample(&data[..data.len() - 1]), None);
        assert_eq!(sample(&[]), None);
    }
}
