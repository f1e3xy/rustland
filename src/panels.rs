use crate::{
    calendar::DAYS,
    drawing::Canvas,
    prefs::Prefs,
    ui::{Hit, View},
};
const WHITE: u32 = 0xfff7f7fb;
const GREY: u32 = 0xffadaebb;
const DIM: u32 = 0xff838393;
const DARK: u32 = 0xff12131b;
pub const HEADER: f32 = 43.;
pub const PALETTES: [[u32; 3]; 5] = [
    [0xff85f1cf, 0xff17171d, 0xff09090c],
    [0xffbba2ff, 0xff241e34, 0xff100c1b],
    [0xff87caff, 0xff15293c, 0xff080e1b],
    [0xffffb880, 0xff31231e, 0xff170e0c],
    [0xffff99bf, 0xff351e2b, 0xff180d17],
];
#[derive(Default, Debug, Copy, Clone, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Media,
    Calendar,
    Settings,
}
impl Tab {
    pub fn height(self) -> f32 {
        match self {
            Self::Media => HEADER + 184.,
            Self::Calendar => 384.,
            Self::Settings => 523.,
        }
    }
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Setting {
    Theme,
    Size,
    Position,
    Compact,
    Time,
    Week,
    Duration,
    Hover,
    Close,
    Hide,
    Motion,
    Toast,
    Startup,
    Reset,
}
use Setting::*;
const ROWS: [(Setting, f32, &str, &[&str]); 13] = [
    (Theme, 92., "Color theme", &[]),
    (Size, 124., "Island size", &["85%", "100%", "115%"]),
    (Position, 156., "Position", &["Left", "Center", "Right"]),
    (Compact, 188., "Compact view", &["Auto", "Clock"]),
    (Time, 246., "Time format", &["12 hour", "24 hour"]),
    (Week, 278., "Week starts", &["Monday", "Sunday"]),
    (Duration, 310., "Focus timer", &["5m", "15m", "25m", "50m"]),
    (Hover, 367., "Open on hover", &[]),
    (Close, 392., "Collapse on mouse leave", &[]),
    (Hide, 417., "Hide in fullscreen", &[]),
    (Motion, 442., "Animations", &[]),
    (Toast, 467., "Show volume changes", &[]),
    (Startup, 492., "Launch at startup", &[]),
];
const NAV: [(Tab, &str, f32, f32); 3] = [
    (Tab::Media, "Media", 15., 85.),
    (Tab::Calendar, "Calendar", 102., 104.),
    (Tab::Settings, "Settings", 208., 98.),
];
const DURATIONS: [u32; 4] = [5, 15, 25, 50];
impl Prefs {
    pub fn choose(&mut self, s: Setting, i: usize) {
        match s {
            Theme => self.theme = i,
            Size => self.size = i,
            Position => self.position = i,
            Compact => self.clock_first = i == 1,
            Time => self.half = i == 0,
            Week => self.monday = i == 0,
            Duration => self.minutes = DURATIONS[i],
            Hover => self.hover = !self.hover,
            Close => self.auto_close = !self.auto_close,
            Hide => self.auto_hide = !self.auto_hide,
            Motion => self.motion = !self.motion,
            Toast => self.toast = !self.toast,
            Startup => self.startup = !self.startup,
            Reset => *self = Self::default(),
        }
    }
    fn index(self, s: Setting) -> usize {
        match s {
            Theme => self.theme,
            Size => self.size,
            Position => self.position,
            Compact => self.clock_first as usize,
            Time => usize::from(!self.half),
            Week => usize::from(!self.monday),
            Duration => DURATIONS
                .iter()
                .position(|v| *v == self.minutes)
                .unwrap_or(2),
            Hover => self.hover as usize,
            Close => self.auto_close as usize,
            Hide => self.auto_hide as usize,
            Motion => self.motion as usize,
            Toast => self.toast as usize,
            Startup => self.startup as usize,
            Reset => 0,
        }
    }
}
fn alpha(color: u32, a: u32) -> u32 {
    color & 0xffffff | a << 24
}
fn chevron(c: &Canvas, x: f32, y: f32, d: f32, col: u32) {
    c.polygon(
        &[
            (x - 3. * d, y - 5.),
            (x - 1. * d, y - 5.),
            (x + 4. * d, y),
            (x - d, y + 5.),
            (x - 3. * d, y + 5.),
            (x + 2. * d, y),
        ],
        col,
    );
}
fn glyph(c: &Canvas, tab: Tab, x: f32, y: f32, col: u32) {
    match tab {
        Tab::Media => {
            for (i, h) in [6., 13., 9., 5.].into_iter().enumerate() {
                c.rect([x - 6.5 + i as f32 * 3.6, y - h / 2., 2.2, h], 1.1, col);
            }
        }
        Tab::Calendar => {
            for a in [-4., 4.] {
                c.rect([x + a - 0.8, y - 7., 1.6, 4.], 0.8, col);
            }
            for a in [-5., -1., 5.] {
                c.rect([x - 6.5, y + a, 13., 1.6], 0.8, col);
            }
            for a in [-6.5, 4.9] {
                c.rect([x + a, y - 5., 1.6, 11.5], 0.8, col);
            }
            c.circle(x - 2.5, y + 2.7, 1.1, col);
        }
        Tab::Settings => {
            for (a, b) in [(-4.5, 2.5), (0., -2.5), (4.5, 1.5)] {
                c.rect([x - 6.5, y + a - 0.7, 13., 1.4], 0.7, col);
                c.circle(x + b, y + a, 1.9, col);
            }
        }
    }
}
impl View {
    pub fn accent(&self) -> u32 {
        PALETTES[self.prefs.theme][0]
    }
    pub fn panel_hit(&self, x: f32, y: f32) -> Hit {
        if y < 49. {
            if y >= 8. {
                for (tab, _, left, w) in NAV {
                    if x >= left && x < left + w {
                        return Hit::Tab(tab);
                    }
                }
                if x > 311. {
                    return Hit::Body;
                }
            }
            return Hit::Blank;
        }
        match self.tab {
            Tab::Calendar => {
                if (114. ..=149.).contains(&y) {
                    if (207. ..269.).contains(&x) {
                        return Hit::Today;
                    }
                    if (275. ..311.).contains(&x) {
                        return Hit::Month(-1);
                    }
                    if (311. ..349.).contains(&x) {
                        return Hit::Month(1);
                    }
                }
            }
            Tab::Settings => {
                if (51. ..=76.).contains(&y) && x >= 266. {
                    return Hit::Choose(Reset, 0);
                }
                for (s, cy, _, choices) in ROWS {
                    if (cy - y).abs() > if cy >= 360. { 12.4 } else { 14. } {
                        continue;
                    }
                    if s == Theme {
                        for i in 0..5 {
                            if (x - (192. + i as f32 * 35.)).abs() <= 15. {
                                return Hit::Choose(s, i);
                            }
                        }
                    } else if choices.is_empty() {
                        if (16. ..=348.).contains(&x) {
                            return Hit::Choose(s, 0);
                        }
                    } else if (150. ..344.).contains(&x) {
                        let i = ((x - 150.) * choices.len() as f32 / 194.) as usize;
                        return Hit::Choose(s, i.min(choices.len() - 1));
                    }
                }
            }
            Tab::Media => return Hit::Body,
        }
        Hit::Blank
    }
    pub fn panels(&self, c: &Canvas) {
        let accent = self.accent();
        for (tab, label, x, w) in NAV {
            let on = self.tab == tab;
            let hot = self.hover == Hit::Tab(tab);
            let col = if on {
                accent
            } else if hot {
                WHITE
            } else {
                GREY
            };
            if on || hot {
                c.rect(
                    [x, 13., w, 31.],
                    15.5,
                    if on { alpha(accent, 34) } else { 0x14ffffff },
                );
            }
            glyph(c, tab, x + 18., 28.5, col);
            c.text(label, [x + 29., 12., w - 31., 32.], 13., true, false, col);
        }
        if self.hover == Hit::Body {
            c.circle(332., 28., 14., 0x17ffffff);
        }
        c.polygon(
            &[
                (326., 30.),
                (332., 24.),
                (338., 30.),
                (336.5, 31.5),
                (332., 27.),
                (327.5, 31.5),
            ],
            GREY,
        );
        match self.tab {
            Tab::Media => {
                c.translate(0., HEADER);
                self.expanded(c);
            }
            Tab::Calendar => self.calendar_panel(c),
            Tab::Settings => self.settings_panel(c),
        }
    }
    fn calendar_panel(&self, c: &Canvas) {
        let cal = &self.calendar;
        let m = cal.visible();
        let col = self.accent();
        let clock = cal.clock(self.prefs.half, true);
        c.text(
            &clock,
            [18., 51., 195., 52.],
            if self.prefs.half { 28. } else { 36. },
            true,
            false,
            WHITE,
        );
        c.rect([212., 60., 1., 35.], 0.5, 0x32ffffff);
        c.text(
            DAYS[cal.weekday],
            [227., 53., 124., 23.],
            14.,
            true,
            false,
            col,
        );
        c.text(
            &format!("{} {}", cal.month.name(), cal.day),
            [227., 74., 124., 23.],
            14.,
            false,
            false,
            GREY,
        );
        c.rect([21., 108., 322., 1.], 0.5, 0x21ffffff);
        c.text(
            &format!("{} {}", m.name(), m.year),
            [19., 115., 187., 32.],
            17.,
            true,
            false,
            WHITE,
        );
        c.rect(
            [208., 118., 60., 27.],
            13.5,
            alpha(col, if self.hover == Hit::Today { 56 } else { 28 }),
        );
        c.text("Today", [208., 117., 60., 28.], 13., true, true, col);
        for (x, dir) in [(293., -1), (330., 1)] {
            if self.hover == Hit::Month(dir) {
                c.circle(x, 131., 14., 0x21ffffff);
            }
            chevron(c, x, 131., dir as f32, WHITE);
        }
        for i in 0..7 {
            let name = DAYS[(i + usize::from(self.prefs.monday)) % 7];
            c.text(
                &name[..3],
                [21. + i as f32 * 46., 150., 46., 25.],
                12.,
                true,
                true,
                DIM,
            );
        }
        for (i, (day, inside)) in m.grid(self.prefs.monday).into_iter().enumerate() {
            let x = 44. + 46. * (i % 7) as f32;
            let y = 191. + 31. * (i / 7) as f32;
            let today = inside && day == cal.day && m == cal.month;
            if today {
                c.circle(x, y, 14., col);
            }
            let color = if today {
                DARK
            } else if !inside {
                0xff696976
            } else {
                WHITE
            };
            c.text(
                &day.to_string(),
                [x - 20., y - 14., 40., 28.],
                14.,
                today,
                true,
                color,
            );
        }
    }
    fn settings_panel(&self, c: &Canvas) {
        let col = self.accent();
        for (title, y) in [
            ("APPEARANCE", 63.),
            ("CLOCK & TIMER", 218.),
            ("BEHAVIOR", 339.),
        ] {
            c.text(title, [20., y - 11., 140., 22.], 11.5, true, false, col);
        }
        if self.startup_failed {
            c.text(
                "Startup unavailable",
                [145., 52., 122., 22.],
                12.,
                true,
                true,
                0xffff8877,
            );
        } else if self.save_failed {
            c.text(
                "Unsaved",
                [166., 52., 90., 22.],
                12.,
                true,
                true,
                0xffff8877,
            );
        }
        c.text(
            "Reset all",
            [268., 51., 80., 25.],
            12.5,
            true,
            true,
            if self.hover == Hit::Choose(Reset, 0) {
                WHITE
            } else {
                GREY
            },
        );
        for (s, y, name, choices) in ROWS {
            let selected = self.prefs.index(s);
            let toggle = choices.is_empty() && s != Theme;
            let hot = self.hover == Hit::Choose(s, 0);
            if toggle && hot {
                c.rect([14., y - 12., 336., 24.], 10., 0x10ffffff);
            }
            c.text(
                name,
                [20., y - 12., if toggle { 256. } else { 132. }, 24.],
                13.5,
                false,
                false,
                WHITE,
            );
            if s == Theme {
                for (i, colors) in PALETTES.iter().enumerate() {
                    let x = 192. + i as f32 * 35.;
                    if selected == i || self.hover == Hit::Choose(s, i) {
                        c.arc(
                            [x, y],
                            12.,
                            [0., 360.],
                            1.5,
                            if selected == i { colors[0] } else { GREY },
                        );
                    }
                    c.circle(x, y, 9., colors[0]);
                    if i == selected {
                        c.polygon(
                            &[
                                (x - 5., y),
                                (x - 3.5, y - 1.5),
                                (x - 1., y + 1.),
                                (x + 3.5, y - 3.5),
                                (x + 5., y - 2.),
                                (x - 1., y + 4.),
                            ],
                            DARK,
                        );
                    }
                }
            } else if toggle {
                c.rect(
                    [309., y - 9., 34., 18.],
                    9.,
                    if selected == 1 { col } else { 0xff45454f },
                );
                c.circle(
                    if selected == 1 { 334. } else { 318. },
                    y,
                    6.5,
                    if selected == 1 { DARK } else { WHITE },
                );
            } else {
                c.rect([150., y - 13., 194., 26.], 10., 0x10ffffff);
                let w = 194. / choices.len() as f32;
                for (i, label) in choices.iter().enumerate() {
                    let left = 150. + i as f32 * w;
                    let active = selected == i;
                    let hot = self.hover == Hit::Choose(s, i);
                    if active || hot {
                        c.rect(
                            [left + 2., y - 11., w - 4., 22.],
                            8.,
                            if active { alpha(col, 45) } else { 0x15ffffff },
                        );
                    }
                    c.text(
                        label,
                        [left, y - 13., w, 26.],
                        12.5,
                        true,
                        true,
                        if active {
                            col
                        } else if hot {
                            WHITE
                        } else {
                            GREY
                        },
                    );
                }
            }
        }
    }
}
