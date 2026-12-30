use crate::{
    calendar::Month,
    drawing::Cover,
    mixer::{Request, Target},
    panels::{Setting, Tab},
    prefs::Prefs,
    system::*,
    ui::*,
};
use std::{
    ptr::null,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{Diagnostics::Debug::MessageBeep, Power::*, SystemInformation::GetLocalTime},
    UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const TICK: usize = 1;
const MOTION: usize = 2;
const WAVE: usize = 3;
const LEAVE: usize = 4;
const TOAST: usize = 5;
const HOVER: usize = 6;
const MOUSE_LEAVE: u32 = 0x02a3;

#[derive(Default)]
pub struct Focus {
    pub end: Option<Instant>,
}
impl Focus {
    pub fn toggle(&mut self, minutes: u32, now: Instant) {
        self.end = if self.end.is_some() {
            None
        } else {
            Some(now + Duration::from_secs(minutes as u64 * 60))
        };
    }
    pub fn tick(&mut self, now: Instant) -> (Option<u32>, bool) {
        let Some(end) = self.end else {
            return (None, false);
        };
        if now >= end {
            self.end = None;
            return (None, true);
        }
        let d = end - now;
        (
            Some(d.as_secs() as u32 + u32::from(d.subsec_nanos() > 0)),
            false,
        )
    }
}

pub struct App {
    hwnd: HWND,
    services: Services,
    view: View,
    focus: Focus,
    start: Instant,
    motion_start: Instant,
    motion_from: f32,
    scale: f32,
    expanded: bool,
    dragging: bool,
    tracking: bool,
    wheel: i32,
    hidden: bool,
    fullscreen: bool,
    hover_blocked: bool,
    wave: bool,
    menu: bool,
}
impl App {
    pub fn new(hwnd: HWND) -> Self {
        let start = Instant::now();
        let mut prefs = Prefs::load();
        let startup_failed = prefs.startup && crate::startup::set(true).is_err();
        if startup_failed {
            prefs.startup = false;
        }
        let mut app = Self {
            hwnd,
            services: Services::start(hwnd as usize, prefs),
            view: View {
                prefs,
                devices: crate::collector::initial_snapshot(prefs.preview),
                scanning: true,
                startup_failed,
                ryzen_installed: crate::ryzen::installed(),
                ..View::default()
            },
            focus: Focus::default(),
            start,
            motion_start: start,
            motion_from: 0.,
            scale: 1.,
            expanded: false,
            dragging: false,
            tracking: false,
            wheel: 0,
            hidden: false,
            fullscreen: false,
            hover_blocked: false,
            wave: false,
            menu: false,
        };
        app.tick();
        app.visibility();
        app.timer(TICK, 1000);
        app
    }
    fn timer(&self, id: usize, ms: u32) {
        unsafe {
            SetTimer(self.hwnd, id, ms, None);
        }
    }
    fn cancel(&self, id: usize) {
        unsafe {
            KillTimer(self.hwnd, id);
        }
    }
    fn draw(&mut self) {
        if self.hidden || self.fullscreen {
            return;
        }
        let scale = unsafe { GetDpiForWindow(self.hwnd) } as f32 / 96.;
        let bounds = work_area();
        let fit = ((bounds.bottom - bounds.top) as f32 / (Tab::Settings.height() + 24.))
            .min((bounds.right - bounds.left) as f32 / (self.view.stats_width().max(364.) + 40.));
        self.scale = (scale.clamp(1., 5.) * self.view.prefs.scale()).min(fit.max(0.5));
        self.view.phase = self.start.elapsed().as_secs_f32();
        let c = self.view.render(self.scale);
        c.present(
            self.hwnd,
            match self.view.prefs.position {
                0 => bounds.left + ((self.view.dimensions().0 / 2. + 14.) * self.scale) as i32,
                2 => bounds.right - ((self.view.dimensions().0 / 2. + 14.) * self.scale) as i32,
                _ => (bounds.left + bounds.right) / 2,
            },
            bounds.top + (2. * self.scale) as i32,
        );
        let wave = self.view.tab == Tab::Media
            && self.view.prefs.motion
            && self.expanded
            && self.view.playing
            && self.view.progress >= 1.;
        if wave != self.wave {
            if wave {
                self.timer(WAVE, 100);
            } else {
                self.cancel(WAVE);
            }
            self.wave = wave;
        }
    }
    fn visibility(&mut self) {
        if self.hidden || self.fullscreen {
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
            self.expanded = false;
            self.dragging = false;
            self.view.progress = 0.;
            self.view.hover = Hit::Outside;
            self.tracking = false;
            self.wave = false;
            for id in [WAVE, MOTION, LEAVE, HOVER] {
                self.cancel(id);
            }
        } else {
            self.draw();
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
    }
    pub fn show(&mut self) {
        self.hidden = false;
        self.fullscreen = false;
        self.visibility();
    }
    fn tick(&mut self) {
        let mut time = SYSTEMTIME::default();
        let mut status = SYSTEM_POWER_STATUS::default();
        unsafe {
            GetLocalTime(&mut time);
        }
        let cal = &mut self.view.calendar;
        let month = Month {
            year: time.wYear as i32,
            number: time.wMonth as i32,
        };
        let changed_date = cal.day != time.wDay as i32 || cal.month != month;
        cal.month = month;
        cal.day = time.wDay as i32;
        cal.weekday = time.wDayOfWeek as usize;
        cal.hour = time.wHour;
        cal.minute = time.wMinute;
        cal.second = time.wSecond;
        let clock = cal.clock(self.view.prefs.half, false);
        let battery = if unsafe { GetSystemPowerStatus(&mut status) } != 0
            && status.BatteryFlag & 128 == 0
            && status.BatteryLifePercent <= 100
        {
            Some((status.BatteryLifePercent, status.ACLineStatus == 1))
        } else {
            None
        };
        let (remaining, finished) = self.focus.tick(Instant::now());
        let dirty = changed_date
            || (self.expanded && matches!(self.view.tab, Tab::Calendar | Tab::Devices))
            || self.view.clock != clock
            || self.view.battery != battery
            || remaining != self.view.remaining;
        self.view.remaining = remaining;
        self.view.battery = battery;
        if changed_date || self.view.clock != clock {
            self.view.clock = clock;
            self.view.night = !(7..19).contains(&time.wHour);
            self.view.date = cal.date();
        }
        if finished {
            unsafe {
                MessageBeep(MB_ICONINFORMATION);
            }
            self.expand(false);
            self.notice(Notice::Done, 5000);
        }
        let fullscreen =
            self.view.prefs.auto_hide && !self.hidden && !self.menu && covers_screen(self.hwnd);
        if fullscreen != self.fullscreen {
            self.fullscreen = fullscreen;
            self.visibility();
        } else if dirty {
            self.draw();
        }
    }
    fn notice(&mut self, notice: Notice, ms: u32) {
        self.view.notice = notice;
        self.timer(TOAST, ms);
    }
    fn updates(&mut self) {
        let mut dirty = false;
        while let Ok(event) = self.services.events.try_recv() {
            match event {
                Update::Sample(sample) => {
                    if sample
                        .temperature
                        .is_some_and(|r| r.source == crate::temperature::Source::RyzenMaster)
                    {
                        self.view.ryzen_deadline = None;
                    }
                    self.view.history.add(sample);
                    dirty |= if self.expanded {
                        self.view.tab == Tab::Stats
                    } else {
                        self.view.stats_visible()
                    };
                    continue;
                }
                Update::Batteries(snapshot) => {
                    if snapshot.demo != self.view.prefs.preview {
                        continue;
                    }
                    self.view.scanning = false;
                    self.view.page = self
                        .view
                        .page
                        .min(snapshot.devices.len().saturating_sub(1) / 5);
                    let summary = crate::collector::summarize_for_tooltip(&snapshot);
                    let sample = if snapshot.demo { "Demo · " } else { "" };
                    crate::tray_text(
                        self.hwnd,
                        windows_sys::Win32::UI::Shell::NIM_MODIFY,
                        &format!(
                            "Rustland · {sample}{summary}\n{} Bluetooth · {} wireless · {} ms",
                            snapshot.bt_with_battery,
                            snapshot.wireless_with_battery,
                            snapshot.scan_ms
                        ),
                    );
                    self.view.devices = *snapshot;
                }
                Update::Scanning => self.view.scanning = true,
                Update::Audio(mix) => {
                    let v = mix.volume;
                    if self.view.volume.is_some()
                        && v.is_some()
                        && v != self.view.volume
                        && self.view.mixer.label == mix.label
                        && !self.expanded
                        && self.view.prefs.toast
                        && self.view.notice != Notice::Done
                    {
                        self.notice(Notice::Volume, 1450);
                    }
                    if (mix.target != self.view.mixer.target || mix.label != self.view.mixer.label)
                        && self.dragging
                    {
                        self.dragging = false;
                        unsafe {
                            ReleaseCapture();
                        }
                    }
                    self.view.volume = v;
                    self.view.mixer = mix;
                }
                Update::Track(s, bytes) => {
                    self.view.song = s;
                    self.view.cover = bytes.and_then(Cover::load);
                }
                Update::Playing(p) => self.view.playing = p,
            }
            dirty = true;
        }
        if dirty {
            self.draw();
        }
    }
    fn expand(&mut self, open: bool) {
        if self.expanded == open {
            return;
        }
        self.cancel(HOVER);
        if open {
            self.view.tab = if self.view.remaining.is_some() || self.view.notice == Notice::Volume {
                Tab::Media
            } else if self.view.prefs.compact == 3 {
                Tab::Devices
            } else if self.view.stats_visible() {
                Tab::Stats
            } else {
                Tab::Media
            };
            self.view.calendar.browsing = None;
            self.view.notice = Notice::None;
            self.cancel(TOAST);
        }
        self.hover_blocked = !open && !self.outside();
        self.expanded = open;
        self.cancel(LEAVE);
        self.motion_start = Instant::now();
        self.motion_from = self.view.progress;
        if self.view.prefs.motion {
            self.timer(MOTION, 16);
        } else {
            self.animate();
        }
    }
    fn animate(&mut self) {
        let t = if self.view.prefs.motion {
            (self.motion_start.elapsed().as_secs_f32() / 0.24).min(1.)
        } else {
            1.
        };
        let end = if self.expanded { 1. } else { 0. };
        self.view.progress = self.motion_from + (end - self.motion_from) * t * t * (3. - 2. * t);
        if t >= 1. {
            self.cancel(MOTION);
            let (x, y) = self.pointer();
            self.view.hover = self.view.hit(x, y);
            if self.expanded && self.view.prefs.auto_close && self.view.hover == Hit::Outside {
                self.timer(
                    LEAVE,
                    if self.view.tab == Tab::Media {
                        1200
                    } else {
                        4500
                    },
                );
            }
        }
        self.draw();
    }
    fn pointer(&self) -> (f32, f32) {
        unsafe {
            let mut pt = POINT::default();
            GetCursorPos(&mut pt);
            ScreenToClient(self.hwnd, &mut pt);
            (
                pt.x as f32 / self.scale - PAD,
                pt.y as f32 / self.scale - PAD,
            )
        }
    }
    pub fn outside(&self) -> bool {
        let (x, y) = self.pointer();
        self.view.hit(x, y) == Hit::Outside
    }
    fn audio(&self, command: Audio) {
        if self.view.volume.is_some() {
            let mix = &self.view.mixer;
            let _ = self.services.audio.send(Request::Change(
                mix.target.clone(),
                mix.label.clone(),
                command,
            ));
        }
    }
    fn refresh(&mut self) {
        self.view.scanning = true;
        let _ = self
            .services
            .batteries
            .send((self.view.prefs.scan, self.view.prefs.preview));
        self.draw();
    }
    fn page(&mut self, n: i32) {
        let pages = self.view.devices.devices.len().div_ceil(5).max(1);
        self.view.page = (self.view.page as i32 + n).rem_euclid(pages as i32) as usize;
        self.draw();
    }
    fn mixer_menu(&mut self) {
        self.menu = true;
        let mix = &self.view.mixer;
        let mut items = vec![("Follow media app".to_string(), Target::Follow)];
        for name in &mix.apps {
            items.push((name.replace('&', "&&"), Target::App(name.clone())));
        }
        items.push(("System volume".into(), Target::System));
        let choice = unsafe {
            let menu = CreatePopupMenu();
            for (i, (title, target)) in items.iter().enumerate() {
                if i == 1 || i == items.len() - 1 {
                    AppendMenuW(menu, MF_SEPARATOR, 0, null());
                }
                let s: Vec<_> = title.encode_utf16().chain([0]).collect();
                AppendMenuW(
                    menu,
                    if *target == mix.target {
                        MF_CHECKED
                    } else {
                        MF_STRING
                    },
                    i + 1,
                    s.as_ptr(),
                );
            }
            let mut p = POINT::default();
            GetCursorPos(&mut p);
            SetForegroundWindow(self.hwnd);
            let selected = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                p.x,
                p.y,
                0,
                self.hwnd,
                null(),
            );
            DestroyMenu(menu);
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            selected
        };
        self.menu = false;
        if choice > 0
            && let Some((_, target)) = items.get(choice as usize - 1)
        {
            self.view.volume = None;
            let _ = self.services.audio.send(Request::Select(target.clone()));
        }
        self.updates();
        if self.outside() {
            self.leave();
        } else {
            self.draw();
        }
    }
    fn transport(&self, command: Transport) {
        if self.view.song.is_some() {
            let _ = self.services.media.send(command);
        } else {
            // Forward the standard media-key app command to the shell.
            let code = match command {
                Transport::Next => 11,
                Transport::Back => 12,
                Transport::Toggle => 14,
            };
            unsafe {
                DefWindowProcW(self.hwnd, WM_APPCOMMAND, self.hwnd as _, code << 16);
            }
        }
    }
    fn tab(&mut self, tab: Tab) {
        self.wheel = 0;
        self.view.tab = tab;
        self.view.hover = Hit::Tab(tab);
        self.draw();
    }
    fn changed(&mut self) {
        self.view.save_failed = self.view.prefs.save().is_err();
        self.cancel(HOVER);
        self.cancel(LEAVE);
        self.tick();
        self.draw();
        let (x, y) = self.pointer();
        self.view.hover = self.view.hit(x, y);
        if self.view.prefs.auto_close && self.expanded && self.outside() {
            self.timer(LEAVE, 2200);
        }
    }
    fn click(&mut self, x: f32, y: f32) {
        self.cancel(LEAVE);
        match self.view.hit(x, y) {
            Hit::Outside | Hit::Blank => (),
            Hit::Tab(tab) => self.tab(tab),
            Hit::Mixer => self.mixer_menu(),
            Hit::Refresh => {
                if !self.view.scanning {
                    self.refresh();
                }
            }
            Hit::Page(n) => self.page(n),
            Hit::Preferences(monitor) => {
                self.view.monitor_settings = monitor;
                self.draw();
            }
            Hit::Customize => {
                self.view.monitor_settings = true;
                self.tab(Tab::Settings);
            }
            Hit::StartRyzen => {
                let started = crate::ryzen::start();
                self.view.ryzen_deadline =
                    Some(Instant::now() + Duration::from_secs(if started { 12 } else { 0 }));
                self.draw();
            }
            Hit::Month(n) => {
                self.view.calendar.advance(n);
                self.draw();
            }
            Hit::Today => {
                self.view.calendar.browsing = None;
                self.draw();
            }
            Hit::Choose(setting, i) => {
                let previous = self.view.prefs.startup;
                let old = self.view.prefs;
                self.view.prefs.choose(setting, i);
                let prefs = self.view.prefs;
                if prefs.interval != old.interval {
                    self.view.history.0.clear();
                    let _ = self.services.monitor.send(prefs.interval);
                }
                if prefs.preview != old.preview || prefs.scan != old.scan {
                    if prefs.preview != old.preview {
                        self.view.devices.devices.retain(|d| !d.demo);
                        if prefs.preview {
                            self.view
                                .devices
                                .devices
                                .extend(crate::collector::demo_devices());
                        }
                        self.view.devices.demo = prefs.preview;
                        self.view.devices.sort();
                        self.view.page = 0;
                    }
                    self.refresh();
                }
                if matches!(setting, Setting::Startup | Setting::Reset) {
                    self.view.startup_failed =
                        crate::startup::set(self.view.prefs.startup).is_err();
                    if self.view.startup_failed {
                        self.view.prefs.startup = previous;
                    }
                }
                self.changed();
            }
            Hit::Body => self.expand(!self.expanded),
            Hit::Slider | Hit::Mute if self.view.volume.is_none() => self.mixer_menu(),
            Hit::Slider => {
                self.dragging = true;
                unsafe {
                    SetCapture(self.hwnd);
                }
                self.audio(Audio::Level(slider_value(x)));
            }
            Hit::Mute => self.audio(Audio::Mute),
            Hit::Focus => {
                self.view.active_minutes = self.view.prefs.minutes;
                self.focus.toggle(self.view.prefs.minutes, Instant::now());
                self.tick();
            }
            Hit::Prev => self.transport(Transport::Back),
            Hit::Next => self.transport(Transport::Next),
            Hit::Play => self.transport(Transport::Toggle),
        }
    }
    fn hover(&mut self, x: f32, y: f32) {
        if !self.tracking {
            let mut t = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as _,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            self.tracking = unsafe { TrackMouseEvent(&mut t) } != 0;
        }
        if self.dragging {
            self.audio(Audio::Level(slider_value(x)));
        }
        let next = if self.dragging {
            Hit::Slider
        } else {
            self.view.hit(x, y)
        };
        if next != Hit::Outside {
            self.cancel(LEAVE);
        }
        if next != self.view.hover {
            if next == Hit::Body && !self.expanded && self.view.prefs.hover && !self.hover_blocked {
                self.timer(HOVER, 320);
            }
            self.view.hover = next;
            self.draw();
        }
    }
    fn leave(&mut self) {
        self.cancel(HOVER);
        self.hover_blocked = false;
        self.tracking = false;
        if self.view.prefs.auto_close && self.expanded && !self.dragging {
            self.timer(LEAVE, 1200);
        }
        self.view.hover = Hit::Outside;
        self.draw();
    }
    fn timed(&mut self, id: usize) {
        match id {
            TICK => self.tick(),
            HOVER => {
                self.cancel(HOVER);
                if self.view.prefs.hover && !self.hover_blocked && !self.expanded && !self.outside()
                {
                    self.expand(true);
                }
            }
            MOTION => self.animate(),
            WAVE => self.draw(),
            LEAVE => {
                self.cancel(LEAVE);
                if !self.dragging && self.outside() && self.view.prefs.auto_close {
                    self.expand(false);
                }
            }
            TOAST => {
                self.cancel(TOAST);
                self.view.notice = Notice::None;
                self.draw();
            }
            _ => (),
        }
    }
    pub fn handle(&mut self, msg: u32, w: usize, l: isize) -> bool {
        match msg {
            WM_TIMER => self.timed(w),
            UPDATE => self.updates(),
            WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => self.draw(),
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
                let x = l as i16 as f32 / self.scale - PAD;
                let y = (l >> 16) as i16 as f32 / self.scale - PAD;
                if msg == WM_MOUSEMOVE {
                    self.hover(x, y);
                } else if msg == WM_LBUTTONDOWN {
                    self.click(x, y);
                } else if self.dragging {
                    self.dragging = false;
                    unsafe {
                        ReleaseCapture();
                    }
                    if self.outside() {
                        self.leave();
                    }
                }
            }
            WM_CAPTURECHANGED => self.dragging = false,
            MOUSE_LEAVE => self.leave(),
            WM_MOUSEWHEEL => {
                self.wheel += (w >> 16) as i16 as i32;
                let steps = self.wheel / 120;
                self.wheel %= 120;
                if steps != 0 {
                    match (self.expanded, self.view.tab) {
                        (true, Tab::Calendar) => {
                            self.view.calendar.advance(-steps);
                            self.draw();
                        }
                        (true, Tab::Devices) => self.page(-steps),
                        (true, Tab::Settings | Tab::Stats) => (),
                        _ => self.audio(Audio::Adjust(steps * 2)),
                    }
                }
            }
            WM_RBUTTONUP => self.popup(),
            crate::TRAY => match l as u32 {
                WM_LBUTTONUP => {
                    self.hidden = !self.hidden;
                    self.visibility();
                }
                WM_RBUTTONUP | WM_CONTEXTMENU => self.popup(),
                _ => (),
            },
            crate::SHOW => self.show(),
            _ => return false,
        }
        true
    }
    fn popup(&mut self) {
        if self.menu {
            return;
        }
        self.menu = true;
        let selected = unsafe {
            let menu = CreatePopupMenu();
            let item = |id, label: &str, checked| {
                let s: Vec<u16> = label.encode_utf16().chain([0]).collect();
                AppendMenuW(
                    menu,
                    if checked { MF_CHECKED } else { MF_STRING },
                    id,
                    s.as_ptr(),
                );
            };
            let line = || {
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
            };
            item(
                1,
                if self.hidden {
                    "Show Rustland"
                } else {
                    "Hide Rustland"
                },
                false,
            );
            item(6, "Settings…", false);
            item(7, "Calendar", false);
            item(8, "System stats", false);
            item(9, "RustyBar batteries", false);
            item(10, "Refresh batteries", false);
            line();
            item(2, "Hide in fullscreen", self.view.prefs.auto_hide);
            item(3, "Collapse on mouse leave", self.view.prefs.auto_close);
            line();
            for m in [5, 15, 25, 50] {
                item(
                    m,
                    &format!("Timer length  ·  {m} min"),
                    self.view.prefs.minutes == m as u32,
                );
            }
            line();
            item(4, "Quit Rustland", false);
            let mut p = POINT::default();
            GetCursorPos(&mut p);
            SetForegroundWindow(self.hwnd);
            let result = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                p.x,
                p.y,
                0,
                self.hwnd,
                null(),
            );
            DestroyMenu(menu);
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            result
        };
        self.menu = false;
        let before = self.view.prefs;
        match selected {
            1 => {
                self.hidden = !self.hidden;
                self.visibility();
            }
            6..=9 => {
                self.show();
                self.expand(true);
                self.tab(match selected {
                    6 => Tab::Settings,
                    7 => Tab::Calendar,
                    8 => Tab::Stats,
                    _ => Tab::Devices,
                });
            }
            10 => self.refresh(),
            2 => self.view.prefs.choose(Setting::Hide, 0),
            3 => self.view.prefs.auto_close = !self.view.prefs.auto_close,
            4 => unsafe {
                PostMessageW(self.hwnd, WM_CLOSE, 0, 0);
            },
            5 | 15 | 25 | 50 => self.view.prefs.minutes = selected as u32,
            _ => (),
        }
        if before != self.view.prefs {
            self.changed();
        }
        self.updates();
        self.tick();
        if matches!(selected, 6..=9) && self.view.prefs.auto_close {
            self.timer(LEAVE, 4500);
        } else if self.outside() {
            self.leave();
        }
    }
}
fn work_area() -> RECT {
    let mut m = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as _,
        ..Default::default()
    };
    unsafe {
        GetMonitorInfoW(
            MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY),
            &mut m,
        );
    }
    m.rcWork
}
fn covers_screen(own: HWND) -> bool {
    unsafe {
        let h = GetForegroundWindow();
        if h.is_null() || h == own || h == GetShellWindow() || h == GetDesktopWindow() {
            return false;
        }
        let mut r = RECT::default();
        if GetWindowRect(h, &mut r) == 0
            || r.left > 0
            || r.top > 0
            || r.right < GetSystemMetrics(SM_CXSCREEN)
            || r.bottom < GetSystemMetrics(SM_CYSCREEN)
        {
            return false;
        }
        let mut name = [0u16; 64];
        let n = GetClassNameW(h, name.as_mut_ptr(), name.len() as i32);
        !matches!(
            String::from_utf16_lossy(&name[..n as usize]).as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd"
        )
    }
}
