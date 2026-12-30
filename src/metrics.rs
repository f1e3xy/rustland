use std::{
    collections::{HashMap, VecDeque},
    ptr::{null, null_mut},
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::FILETIME,
        NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp},
        System::{
            Performance::*,
            SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
            Threading::GetSystemTimes,
        },
    },
    core::w,
};

#[derive(Debug, Default, Clone, Copy)]
pub struct Sample {
    pub cpu: Option<f64>,
    pub temperature: Option<crate::temperature::Reading>,
    pub gpu: Option<f64>,
    pub ram: Option<f64>,
    pub used: f64,
    pub total: f64,
    pub network: Option<(f64, f64)>,
}
impl Sample {
    pub fn values(self) -> [Option<f64>; 5] {
        [
            self.cpu,
            self.gpu,
            self.ram,
            self.network.map(|v| v.0),
            self.network.map(|v| v.1),
        ]
    }
}
#[derive(Default)]
pub struct History(pub VecDeque<Sample>);
impl History {
    pub fn add(&mut self, s: Sample) {
        if self.0.len() >= 40 {
            self.0.pop_front();
        }
        self.0.push_back(s);
    }
    pub fn last(&self) -> Sample {
        self.0.back().copied().unwrap_or_default()
    }
}
pub fn rate(n: f64) -> String {
    let mut v = n;
    let mut unit = "B/s";
    for u in ["KB/s", "MB/s", "GB/s"] {
        if v < 1000. {
            break;
        }
        v /= 1000.;
        unit = u;
    }
    if v < 10. && unit != "B/s" {
        format!("{v:.1} {unit}")
    } else {
        format!("{v:.0} {unit}")
    }
}
fn read_cpu() -> Option<(u64, u64)> {
    let (mut idle, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
        return None;
    }
    let ticks = |t: FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
    Some((ticks(idle), ticks(kernel) + ticks(user)))
}
fn utilization(before: (u64, u64), now: (u64, u64)) -> Option<f64> {
    let total = now.1.checked_sub(before.1)?;
    let idle = now.0.checked_sub(before.0)?;
    (total > 0).then(|| 100. * total.saturating_sub(idle) as f64 / total as f64)
}
type Traffic = HashMap<u32, (u64, u64)>;
fn read_net() -> Option<Traffic> {
    let mut table = null_mut();
    // Use physical links when available to avoid adding both VPN and adapter traffic.
    unsafe {
        if GetIfTable2(&mut table) != 0 || table.is_null() {
            return None;
        }
        let rows = std::slice::from_raw_parts(
            std::ptr::addr_of!((*table).Table).cast::<MIB_IF_ROW2>(),
            (*table).NumEntries as usize,
        );
        let mut physical = Traffic::new();
        let mut other = Traffic::new();
        for row in rows {
            if row.OperStatus != IfOperStatusUp || row.Type == IF_TYPE_SOFTWARE_LOOPBACK {
                continue;
            }
            let dst = if row.InterfaceAndOperStatusFlags._bitfield & 1 != 0 {
                &mut physical
            } else {
                &mut other
            };
            dst.insert(row.InterfaceIndex, (row.InOctets, row.OutOctets));
        }
        FreeMibTable(table.cast());
        Some(if physical.is_empty() { other } else { physical })
    }
}
fn speeds(before: &Traffic, next: &Traffic, secs: f64) -> (f64, f64) {
    let (mut down, mut up) = (0., 0.);
    for (id, (rx, tx)) in next {
        if let Some((r, t)) = before.get(id) {
            down += rx.saturating_sub(*r) as f64;
            up += tx.saturating_sub(*t) as f64;
        }
    }
    (down / secs, up / secs)
}
struct Gpu {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    buffer: Vec<PDH_FMT_COUNTERVALUE_ITEM_W>,
}
impl Drop for Gpu {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}
impl Gpu {
    fn new() -> Option<Self> {
        let mut query = null_mut();
        unsafe {
            if PdhOpenQueryW(null(), 0, &mut query) != 0 {
                return None;
            }
            let mut gpu = Self {
                query,
                counter: null_mut(),
                buffer: vec![],
            };
            if PdhAddEnglishCounterW(
                query,
                w!(r"\GPU Engine(*)\Utilization Percentage"),
                0,
                &mut gpu.counter,
            ) != 0
            {
                return None;
            }
            PdhCollectQueryData(query);
            Some(gpu)
        }
    }
    fn sample(&mut self) -> Option<f64> {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let (mut len, mut count) = (0, 0);
            if PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut len,
                &mut count,
                null_mut(),
            ) != PDH_MORE_DATA
                || len == 0
                || len > 32 * 1024 * 1024
            {
                return None;
            }
            self.buffer.resize(
                (len as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>()),
                Default::default(),
            );
            if PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut len,
                &mut count,
                self.buffer.as_mut_ptr(),
            ) != 0
            {
                return None;
            }
            let mut engines = HashMap::<String, f64>::new();
            for item in self.buffer.get(..count as usize)? {
                if item.FmtValue.CStatus > 1 || item.szName.is_null() {
                    continue;
                }
                let load = item.FmtValue.Anonymous.doubleValue;
                if !load.is_finite() {
                    continue;
                }
                let name = windows::core::PWSTR(item.szName).to_string().ok()?;
                // Each PID contributes to a GPU engine. Sum per engine, then report the busiest one.
                if let Some((_, key)) = name.split_once("_luid_") {
                    *engines
                        .entry(key.split('#').next()?.to_owned())
                        .or_default() += load;
                }
            }
            engines
                .values()
                .copied()
                .reduce(f64::max)
                .map(|v| v.clamp(0., 100.))
        }
    }
}
pub fn run(rx: Receiver<u64>, mut period: u64, post: impl Fn(Sample)) {
    let mut gpu = Gpu::new();
    let mut cpu = read_cpu();
    let mut network = read_net();
    let mut last = Instant::now();
    let mut retry = Instant::now();
    let mut delay = Duration::from_millis(800);
    loop {
        match rx.recv_timeout(delay) {
            Ok(n) => {
                period = n;
                delay = Duration::from_millis(700);
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => (),
        }
        let mut s = Sample::default();
        let next = read_cpu();
        s.cpu = cpu.zip(next).and_then(|(a, b)| utilization(a, b));
        cpu = next;
        let new_net = read_net();
        let secs = last.elapsed().as_secs_f64().max(0.001);
        last = Instant::now();
        s.network = network
            .as_ref()
            .zip(new_net.as_ref())
            .map(|(a, b)| speeds(a, b, secs));
        network = new_net;
        let mut mem = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as _,
            ..Default::default()
        };
        if unsafe { GlobalMemoryStatusEx(&mut mem) } != 0 && mem.ullTotalPhys > 0 {
            s.total = mem.ullTotalPhys as f64 / 1073741824.;
            s.used = s.total - mem.ullAvailPhys as f64 / 1073741824.;
            s.ram = Some(s.used * 100. / s.total);
        }
        if gpu.is_none() && retry.elapsed().as_secs() >= 60 {
            gpu = Gpu::new();
            retry = Instant::now();
        }
        s.gpu = gpu.as_mut().and_then(Gpu::sample);
        s.temperature = crate::temperature::read();
        post(s);
        delay = Duration::from_secs(period.max(1));
    }
}
#[test]
fn counters() {
    assert_eq!(utilization((100, 500), (110, 540)), Some(75.));
    assert_eq!(utilization((0, 1), (0, 1)), None);
    assert_eq!(rate(2_500_000.), "2.5 MB/s");
    assert_eq!(
        speeds(
            &Traffic::from([(1, (4, 5))]),
            &Traffic::from([(1, (104, 1)), (2, (500, 500))]),
            2.
        ),
        (50., 0.)
    );
}
