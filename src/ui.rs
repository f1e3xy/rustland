use crate::{
    calendar::Calendar,
    drawing::{Canvas, Cover},
    panels::{HEADER, PALETTES, Setting, Tab},
    prefs::Prefs,
    system::{Song, Volume},
};

pub const PAD: f32 = 10.;
const WHITE: u32 = 0xfffafaff;
const GREY: u32 = 0xffaaabb7;

const LILAC: u32 = 0xffc0b0ff;
const OPEN: f32 = 364.;

pub const BAR: f32 = 54.;
pub const END: f32 = 196.;

#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
pub enum Hit {
    #[default]
    Outside,
    Body,
    Blank,
    Tab(Tab),
    Choose(Setting, usize),
    Month(i32),
    Today,
    Prev,
    Play,
    Next,
    Focus,
    Mute,
    Slider,
    Mixer,
    Refresh,
    Page(i32),
    Preferences(bool),
    Customize,
    StartRyzen,
}
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    #[default]
    None,
    Volume,
    Done,
}

#[derive(Default)]
pub struct View {
    pub clock: String,
    pub history: crate::metrics::History,
    pub devices: crate::models::Snapshot,
    pub scanning: bool,
    pub page: usize,
    pub monitor_settings: bool,
    pub ryzen_installed: bool,
    pub ryzen_deadline: Option<std::time::Instant>,
    pub mixer: crate::mixer::Mixer,
    pub date: String,
    pub night: bool,
    pub volume: Option<Volume>,
    pub battery: Option<(u8, bool)>,
    pub song: Option<Song>,
    pub cover: Option<Cover>,
    pub playing: bool,
    pub prefs: Prefs,
    pub tab: Tab,
    pub calendar: Calendar,
    pub save_failed: bool,
    pub startup_failed: bool,
    pub active_minutes: u32,
    pub remaining: Option<u32>,
    pub phase: f32,
    pub progress: f32,
    pub hover: Hit,
    pub notice: Notice,
}
pub fn slider_value(x: f32) -> u8 {
    ((x - BAR) / (END - BAR) * 100.).clamp(0., 100.).round() as u8
}
pub fn countdown(t: u32) -> String {
    format!("{:02}:{:02}", t / 60, t % 60)
}
impl View {
    pub fn dimensions(&self) -> (f32, f32, f32) {
        let compact = match self.notice {
            Notice::Volume => 264.,
            Notice::Done => 196.,
            _ if self.remaining.is_some() => 158.,
            _ if self.stats_visible() => self.stats_width(),
            _ if self.prefs.compact == 3 => self.power_width(),
            _ if self.song.is_some() && self.prefs.compact == 0 => 244.,
            _ if self.prefs.half => 192.,
            _ => 166.,
        };
        let p = self.progress;
        (
            compact + (OPEN - compact) * p,
            40. + (self.tab.height() - 40.) * p,
            20. + 11. * p,
        )
    }
    pub fn hit(&self, x: f32, y: f32) -> Hit {
        let (w, h, r) = self.dimensions();
        if (x - x.clamp(r, w - r)).hypot(y - y.clamp(r, h - r)) > r {
            return Hit::Outside;
        }
        if self.progress >= 0.99 {
            if y < 49. || self.tab != Tab::Media {
                return self.panel_hit(x, y);
            }
            let y = y - HEADER;
            for (cx, button) in [(122., Hit::Prev), (182., Hit::Play), (242., Hit::Next)] {
                if (x - cx).hypot(y - 104.) <= 23. {
                    return button;
                }
            }
            if (171. ..=211.).contains(&y) && (14. ..=350.).contains(&x) {
                return Hit::Mixer;
            }
            if (133. ..=171.).contains(&y) {
                return match x {
                    14.0..46.0 => Hit::Mute,
                    46.0..=205.0 => Hit::Slider,
                    250.0..=348.0 => Hit::Focus,
                    _ => Hit::Body,
                };
            }
        }
        Hit::Body
    }
    pub fn render(&self, scale: f32) -> Canvas {
        let (w, h, r) = self.dimensions();
        let c = Canvas::new(w + 2. * PAD, h + 2. * PAD, scale);
        c.translate(PAD, PAD);
        for i in 1..=8 {
            let t = i as f32;
            c.rect(
                [-t, 2. - t, w + t * 2., h + t * 2.],
                r + t,
                ((10 - i) as u32) << 24,
            );
        }
        let edge = if self.hover == Hit::Body {
            0xff696a78
        } else {
            0xff45454f
        };
        c.gradient([0., 0., w, h], r, edge, 0xff292931);
        c.gradient(
            [1., 1., w - 2., h - 2.],
            r - 1.,
            PALETTES[self.prefs.theme][1],
            PALETTES[self.prefs.theme][2],
        );
        let state = c.clip([1., 1., w - 2., h - 2.], r - 1.);
        if self.progress > 0.42 {
            let zoom = h / self.tab.height();
            c.translate((w - OPEN * zoom) / 2., 0.);
            c.scale(zoom);
            self.panels(&c);
        } else {
            c.translate(0., (h - 40.) / 2.);
            self.compact(&c, w);
        }
        c.restore(state);
        if self.progress > 0. && self.progress < 1. {
            let fade = if self.progress <= 0.42 {
                self.progress / 0.42
            } else {
                (1. - self.progress) / 0.58
            };
            let alpha = ((fade * fade * 255.) as u32).min(255) << 24;
            c.rect([1., 1., w - 2., h - 2.], r - 1., alpha | 0x101014);
        }
        c
    }
    fn compact(&self, c: &Canvas, w: f32) {
        let mid = w / 2.;
        match self.notice {
            Notice::Volume => {
                self.speaker(c, 23., 20., WHITE);
                c.text(
                    &self.mixer.label,
                    [38., 0., 82., 40.],
                    12.5,
                    true,
                    false,
                    WHITE,
                );
                self.level(c, 125., w - 59., 20.);
            }
            Notice::Done => {
                timer_icon(c, 26., 20., self.accent());
                c.text(
                    "Focus complete",
                    [42., 0., w - 58., 40.],
                    15.,
                    true,
                    true,
                    self.accent(),
                );
            }
            _ => {
                if let Some(t) = self.remaining {
                    let x = mid - 51.;
                    c.arc([x, 20.], 8., [0., 360.], 2.3, 0xff36363b);
                    c.arc(
                        [x, 20.],
                        8.,
                        [
                            -90.,
                            360. * t as f32 / (60 * self.active_minutes.max(1)) as f32,
                        ],
                        2.3,
                        self.accent(),
                    );
                    c.text(
                        &countdown(t),
                        [mid - 37., 0., 74., 40.],
                        17.,
                        true,
                        true,
                        WHITE,
                    );
                    self.wave(c, mid + 49., 20.);
                } else if self.stats_visible() {
                    self.stats_pill(c, w);
                } else if self.prefs.compact == 3 {
                    self.power_pill(c, w);
                } else if let Some(song) = self.song.as_ref().filter(|_| self.prefs.compact == 0) {
                    self.art(c, 8., 7., 26.);
                    c.text(
                        &song.title,
                        [43., 0., w - 94., 40.],
                        14.,
                        true,
                        false,
                        WHITE,
                    );
                    if self.playing {
                        self.wave(c, w - 27., 20.);
                    } else {
                        pause(c, w - 26., 20., 0.72, GREY);
                    }
                } else {
                    self.wave(c, 28., 20.);
                    c.text(
                        &self.clock,
                        [mid - 50., 0., 100., 40.],
                        17.,
                        true,
                        true,
                        WHITE,
                    );
                    if let Some((pct, charging)) = self.battery {
                        let x = w - 39.;
                        c.rect([x, 14., 21., 12.], 3.5, 0xff9c9ca7);
                        c.rect([x + 1.3, 15.3, 18.4, 9.4], 2.3, 0xff14141a);
                        c.rect([x + 22., 18., 1.6, 4.], 1., GREY);
                        c.rect(
                            [x + 2.5, 16.5, 16. * pct as f32 / 100., 7.],
                            1.4,
                            if charging {
                                self.accent()
                            } else if pct <= 20 {
                                0xffff8379
                            } else {
                                WHITE
                            },
                        );
                    } else {
                        self.speaker(c, w - 29., 20., 0xffd6d6e2);
                    }
                }
            }
        }
    }
    pub fn expanded(&self, c: &Canvas) {
        c.rect(
            [19., 176., 326., 29.],
            11.,
            if self.hover == Hit::Mixer {
                0x22ffffff
            } else {
                0x0effffff
            },
        );
        let scope = match self.mixer.target {
            crate::mixer::Target::Follow => "Auto",
            crate::mixer::Target::System => "Master",
            _ => "App",
        };
        c.text(
            &format!("Volume  ·  {scope}"),
            [28., 175., 124., 30.],
            12.5,
            true,
            false,
            GREY,
        );
        let name = if self.mixer.label.is_empty() {
            "Choose app"
        } else {
            &self.mixer.label
        };
        let label = if self.volume.is_none() && name != "Choose app" {
            format!("{name} unavailable")
        } else {
            name.to_string()
        };
        c.text(
            &label,
            [154., 175., 161., 30.],
            13.,
            true,
            true,
            self.accent(),
        );
        c.polygon(&[(319., 188.), (329., 188.), (324., 194.)], GREY);
        self.art(c, 20., 19., 54.);
        let (line1, line2) = if let Some(s) = &self.song {
            let fallback = if self.playing {
                "Now playing"
            } else {
                "Paused"
            };
            (
                s.title.as_str(),
                if s.artist.trim().is_empty() {
                    fallback
                } else {
                    &s.artist
                },
            )
        } else {
            (self.clock.as_str(), self.date.as_str())
        };
        c.text(
            line1,
            [86., 20., 217., 28.],
            if self.song.is_none() { 21. } else { 17. },
            true,
            false,
            WHITE,
        );
        c.text(line2, [86., 46., 220., 23.], 14., false, false, GREY);
        self.wave(c, 324., 45.);
        for (x, dir, button) in [(122., -1., Hit::Prev), (242., 1., Hit::Next)] {
            if self.hover == button {
                c.circle(x, 104., 19., 0xff303037);
            }
            c.polygon(
                &[
                    (x - 7. * dir, 97.),
                    (x + 4. * dir, 104.),
                    (x - 7. * dir, 111.),
                ],
                WHITE,
            );
            c.rect([x + 5.5 * dir - 1.3, 97., 2.6, 14.], 1.2, WHITE);
        }
        c.circle(
            182.,
            104.,
            21.,
            if self.hover == Hit::Play {
                self.accent()
            } else {
                WHITE
            },
        );
        if self.playing {
            pause(c, 182., 104., 1., 0xff131318);
        } else {
            c.polygon(&[(177., 95.), (191., 104.), (177., 113.)], 0xff14141a);
        }
        self.speaker(
            c,
            29.,
            152.,
            if self.hover == Hit::Mute {
                self.accent()
            } else {
                WHITE
            },
        );
        self.level(c, BAR, END, 152.);
        let active = self.remaining.is_some();
        let hot = self.hover == Hit::Focus;
        let col = if active || self.prefs.theme != 0 {
            self.accent()
        } else {
            LILAC
        };
        c.rect(
            [252., 136., 92., 32.],
            16.,
            if self.prefs.theme != 0 {
                (self.accent() & 0xffffff) | if hot { 0x40000000 } else { 0x22000000 }
            } else {
                match (active, hot) {
                    (true, true) => 0xff26493f,
                    (true, _) => 0xff18322a,
                    (_, true) => 0xff383249,
                    _ => 0xff262332,
                }
            },
        );
        let label = if let Some(t) = self.remaining {
            if hot {
                c.rect([267., 147., 10., 10.], 2., col);
                "Stop".to_owned()
            } else {
                timer_icon(c, 272., 152., col);
                countdown(t)
            }
        } else {
            timer_icon(c, 272., 152., col);
            format!("{} min", self.prefs.minutes)
        };
        c.text(&label, [282., 136., 56., 32.], 13.5, true, true, col);
    }
    fn level(&self, c: &Canvas, left: f32, right: f32, y: f32) {
        let v = self.volume.unwrap_or_default();
        let x = left + (right - left) * v.level as f32 / 100.;
        let color = if v.muted { GREY } else { self.accent() };
        c.rect([left, y - 2.5, right - left, 5.], 2.5, 0xff393940);
        c.rect([left, y - 2.5, x - left, 5.], 2.5, color);
        if self.volume.is_some() {
            c.circle(x, y, if self.hover == Hit::Slider { 7. } else { 5. }, WHITE);
        }
        let value = if self.volume.is_none() {
            "—".into()
        } else {
            format!("{}%", v.level)
        };
        c.text(
            &value,
            [right + 6., y - 12., 46., 24.],
            12.5,
            true,
            true,
            GREY,
        );
    }
    fn wave(&self, c: &Canvas, x: f32, y: f32) {
        for (i, color) in [0xff78f0db, 0xff7edaf4, 0xff89bdff, 0xffa7aaff, 0xffc9a2ff]
            .into_iter()
            .enumerate()
        {
            let color = if self.prefs.theme == 0 {
                color
            } else {
                self.accent() & 0x00ffffff | [155u32, 205, 255, 205, 155][i] << 24
            };
            let h = if self.prefs.motion && self.playing && self.progress > 0.99 {
                5. + 15. * (self.phase * 6. + i as f32 * 2.1).sin().abs()
            } else {
                [7., 14., 21., 12., 6.][i]
            };
            c.rect(
                [x + (i as f32 - 2.) * 5. - 1.5, y - h / 2., 3., h],
                1.5,
                color,
            );
        }
    }
    fn speaker(&self, c: &Canvas, x: f32, y: f32, col: u32) {
        c.polygon(
            &[
                (x - 9., y - 3.),
                (x - 5., y - 3.),
                (x, y - 7.),
                (x, y + 7.),
                (x - 5., y + 3.),
                (x - 9., y + 3.),
            ],
            col,
        );
        let vol = self.volume.unwrap_or_default();
        if vol.muted || vol.level == 0 {
            c.polygon(
                &[
                    (x + 3., y + 3.),
                    (x + 4., y + 4.),
                    (x + 10., y - 3.),
                    (x + 9., y - 4.),
                ],
                col,
            );
            c.polygon(
                &[
                    (x + 3., y - 3.),
                    (x + 4., y - 4.),
                    (x + 10., y + 3.),
                    (x + 9., y + 4.),
                ],
                col,
            );
        } else {
            c.arc([x, y], 4.6, [-42., 84.], 1.7, col);
            if vol.level > 40 {
                c.arc([x, y], 8.5, [-43., 86.], 1.7, col);
            }
        }
    }
    fn art(&self, c: &Canvas, x: f32, y: f32, d: f32) {
        let state = c.clip([x, y, d, d], d * 0.26);
        if let Some(cover) = &self.cover {
            c.cover(cover, x, y, d);
        } else {
            let (sky, haze, sun) = if self.night {
                (0xff33326d, 0xffc799ee, 0xfffdf3da)
            } else {
                (0xff6487e0, 0xffffc2ad, 0xffffefad)
            };
            c.gradient([x, y, d, d], 1., sky, haze);
            if self.night {
                for (a, b) in [
                    (0.2, 0.26),
                    (0.43, 0.15),
                    (0.33, 0.46),
                    (0.84, 0.28),
                    (0.1, 0.4),
                ] {
                    c.circle(x + d * a, y + d * b, d * 0.014, WHITE);
                }
            }
            c.circle(x + d * 0.65, y + d * 0.36, d * 0.19, 0x15ffffff);
            c.circle(x + d * 0.65, y + d * 0.36, d * 0.135, sun);
            for (color, points) in [
                (0xff7775c6, [0.62, 0.56, 0.48, 0.58, 0.64, 0.55, 0.47]),
                (0xff434995, [0.52, 0.6, 0.66, 0.74, 0.65, 0.61, 0.56]),
                (0xff212457, [0.82, 0.77, 0.75, 0.77, 0.81, 0.73, 0.68]),
            ] {
                let mut p = vec![(x, y + d)];
                for (i, b) in points.into_iter().enumerate() {
                    p.push((x + d * i as f32 / 6., y + d * b));
                }
                p.push((x + d, y + d));
                c.polygon(&p, color);
            }
        }
        c.restore(state);
    }
}
fn timer_icon(c: &Canvas, x: f32, y: f32, col: u32) {
    c.arc([x, y + 1.], 6., [0., 360.], 1.6, col);
    c.rect([x - 2.5, y - 8., 5., 1.6], 0.8, col);
    c.rect([x - 0.8, y - 2.5, 1.6, 4.4], 0.8, col);
}
fn pause(c: &Canvas, x: f32, y: f32, s: f32, col: u32) {
    for a in [-6., 2.] {
        c.rect([x + a * s, y - 7. * s, 4. * s, 14. * s], 1.3, col);
    }
}
