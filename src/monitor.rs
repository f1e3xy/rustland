use crate::{
    drawing::Canvas,
    metrics::rate,
    models::{Device, kind_label, now_ms},
    ui::{Hit, View},
};
const WHITE: u32 = 0xfff6f6fe;
const GREY: u32 = 0xffb1b2c1;
const COLORS: [u32; 8] = [
    0xff80ebd1, 0xffbca7ff, 0xffffbd8a, 0xff80cfff, 0xfff995b4, 0xffbade7d, WHITE, 0xffff9b83,
];
const NAMES: [&str; 8] = ["CPU", "GPU", "RAM", "↓", "↑", "BAT", "TIME", "TEMP"];
fn percent(p: Option<f64>) -> String {
    p.map(|n| format!("{n:.0}%")).unwrap_or("—".into())
}
fn power_color(d: &Device) -> u32 {
    match d.percent {
        Some(0..=19) => 0xffff8285,
        Some(20..=39) if d.status == "discharging" => 0xffffbf69,
        None => GREY,
        _ => COLORS[0],
    }
}
fn short_name(d: &Device) -> &str {
    match d.kind.as_str() {
        "laptop" => "PC",
        "headphones" => "Audio",
        "earbuds" => "Buds",
        "controller" => "Pad",
        "keyboard" => "Keys",
        "mouse" => "Mouse",
        "phone" => "Phone",
        "speaker" => "Sound",
        "watch" => "Watch",
        _ => "Device",
    }
}
fn device_icon(c: &Canvas, d: &Device, x: f32, y: f32) {
    let col = power_color(d);
    let bg = 0xff25252c;
    c.circle(x, y, 16., bg);
    match d.kind.as_str() {
        "headphones" => {
            c.arc([x, y], 8., [180., 180.], 2., col);
            for a in [-8.8, 4.8] {
                c.rect([x + a, y - 1., 4., 8.], 2., col);
            }
        }
        "earbuds" => {
            for a in [-1., 1.] {
                c.circle(x + a * 5., y - 3., 4., col);
                c.rect([x + a * 6. - 1.4, y - 2., 2.8, 10.], 1.4, col);
            }
        }
        "controller" => {
            c.rect([x - 10., y - 6., 20., 11.], 5., col);
            for a in [-7., 7.] {
                c.circle(x + a, y + 4., 3.2, col);
            }
            c.rect([x - 7., y - 1.5, 5., 1.6], 0.6, bg);
            c.rect([x - 5.3, y - 3.2, 1.6, 5.], 0.6, bg);
            c.circle(x + 4., y, 1.2, bg);
            c.circle(x + 6., y - 2.6, 1.2, bg);
        }
        "laptop" => {
            c.rect([x - 8., y - 7., 16., 12.], 2., col);
            c.rect([x - 6.5, y - 5.5, 13., 9.], 1., bg);
            c.rect([x - 10., y + 6., 20., 2.], 1., col);
        }
        "mouse" => {
            c.rect([x - 6., y - 9., 12., 18.], 6., col);
            c.rect([x - 1., y - 6.5, 2., 5.], 1., bg);
        }
        _ => {
            c.rect([x - 9., y - 5., 16., 10.], 2., col);
            c.rect([x + 8., y - 2., 2., 4.], 1., col);
            c.rect([x - 7., y - 3., 12., 6.], 1., bg);
            c.rect([x - 6., y - 2., 7., 4.], 1., col);
        }
    }
}
fn status(d: &Device) -> &str {
    match d.status.as_str() {
        "charging" => "Charging",
        "plugged" => "Plugged in",
        "full" => "Full",
        "waiting" => "Waiting",
        _ if !d.connected => "Last known",
        _ if d.percent.is_none() => "Unknown",
        _ => "On battery",
    }
}
impl View {
    pub fn ryzen_pending(&self) -> bool {
        self.ryzen_deadline
            .is_some_and(|t| t > std::time::Instant::now())
    }
    pub fn can_start_ryzen(&self) -> bool {
        self.ryzen_installed
            && !self
                .history
                .last()
                .temperature
                .is_some_and(|r| r.source == crate::temperature::Source::RyzenMaster)
    }
    pub fn stats_visible(&self) -> bool {
        self.prefs.compact == 2 || (self.prefs.compact == 0 && self.song.is_none())
    }
    fn fields(&self) -> impl Iterator<Item = (usize, f32)> + '_ {
        [
            (0, 48.),
            (7, 54.),
            (1, 48.),
            (2, 48.),
            (3, 76.),
            (4, 76.),
            (5, 49.),
            (6, if self.prefs.half { 79. } else { 59. }),
        ]
        .into_iter()
        .filter(|(i, _)| self.prefs.fields & (1 << i) != 0)
    }
    pub fn stats_width(&self) -> f32 {
        (20. + self.fields().map(|v| v.1).sum::<f32>()).max(90.)
    }
    pub fn stats_pill(&self, c: &Canvas, w: f32) {
        let sample = self.history.last();
        let values = sample.values();
        let mut x = (w - self.fields().map(|v| v.1).sum::<f32>()) / 2.;
        for (i, width) in self.fields() {
            let value = match i {
                0..=2 => percent(values[i]),
                3 | 4 => values[i].map(rate).unwrap_or("—".into()),
                5 => percent(
                    self.devices
                        .devices
                        .iter()
                        .filter(|d| !d.demo)
                        .find_map(|d| d.percent)
                        .map(f64::from),
                ),
                7 => sample
                    .temperature
                    .map(|t| format!("{:.0}°C", t.celsius))
                    .unwrap_or("—".into()),
                _ => self.clock.clone(),
            };
            if x > 25. {
                c.rect([x, 11., 1., 18.], 0.5, 0x22ffffff);
            }
            let label = match i {
                3 => "DOWN",
                4 => "UP",
                _ => NAMES[i],
            };
            c.text(label, [x, 3., width, 14.], 9.5, true, true, COLORS[i]);
            c.text(&value, [x, 15., width, 21.], 12.5, true, true, WHITE);
            x += width;
        }
    }
    pub fn power_width(&self) -> f32 {
        let n = self.devices.devices.len();
        if n == 0 {
            166.
        } else {
            26. + n.min(4) as f32 * 68. + if n > 4 { 32. } else { 0. }
        }
    }
    pub fn power_pill(&self, c: &Canvas, w: f32) {
        let list = &self.devices.devices;
        if list.is_empty() {
            c.text(
                if self.scanning {
                    "Scanning…"
                } else {
                    "No batteries"
                },
                [0., 0., w, 40.],
                14.,
                true,
                true,
                GREY,
            );
            return;
        }
        let mut x = (w - self.power_width()) / 2. + 13.;
        for d in list.iter().take(4) {
            let col = power_color(d);
            let value = d.percent.map(|v| format!("{v}%")).unwrap_or("—".into());
            let mut title = short_name(d).to_string();
            if d.demo {
                title.push_str(" · demo");
            }
            c.text(&title, [x, 2., 68., 15.], 9.5, true, true, GREY);
            c.text(&value, [x, 15., 68., 21.], 14., true, true, col);
            if d.status == "charging" {
                c.circle(x + 58., 26., 2.4, COLORS[0]);
            }
            x += 68.;
        }
        if list.len() > 4 {
            c.text(
                &format!("+{}", list.len() - 4),
                [x, 0., 34., 40.],
                13.,
                true,
                true,
                self.accent(),
            );
        }
    }
    fn chart(&self, c: &Canvas, i: usize, [x, y, w, h]: [f32; 4], count: usize) {
        let samples = &self.history.0;
        let max = if i <= 2 {
            100.
        } else {
            samples
                .iter()
                .filter_map(|v| v.values()[i])
                .fold(1., f64::max)
        };
        let step = w / count as f32;
        c.rect([x, y + h - 1., w, 1.], 0.5, 0x22ffffff);
        for (k, s) in samples.iter().rev().take(count).enumerate() {
            if let Some(v) = s.values()[i] {
                let high = (v / max).clamp(0., 1.) as f32 * h;
                let left = x + w - (k + 1) as f32 * step;
                c.rect(
                    [left, y + h - high.max(2.), step - 1.3, high.max(2.)],
                    1.,
                    COLORS[i],
                );
            }
        }
    }
    pub fn stats_panel(&self, c: &Canvas) {
        let sample = self.history.last();
        let values = sample.values();
        c.text(
            "System usage",
            [18., 51., 190., 28.],
            17.,
            true,
            false,
            WHITE,
        );
        c.text(
            &format!("Update every {}s", self.prefs.interval),
            [208., 51., 142., 28.],
            12.,
            false,
            true,
            GREY,
        );
        for i in 0..3 {
            let x = 18. + i as f32 * 112.;
            c.rect([x, 87., 104., 102.], 15., 0x10ffffff);
            c.text(
                NAMES[i],
                [x + 9., 94., 85., 20.],
                12.,
                true,
                false,
                COLORS[i],
            );
            c.text(
                &percent(values[i]),
                [x + 8., 112., 92., 35.],
                24.,
                true,
                false,
                WHITE,
            );
            self.chart(c, i, [x + 12., 150., 80., 27.], 16);
        }
        let detail = if sample.total > 0. {
            format!("{:.1} / {:.1} GB RAM", sample.used, sample.total)
        } else {
            "RAM unavailable".into()
        };
        c.text(&detail, [18., 193., 166., 23.], 12., false, false, GREY);
        c.text(
            if sample.gpu.is_some() {
                "GPU · busiest engine"
            } else {
                "GPU · no reading"
            },
            [189., 193., 161., 23.],
            12.,
            false,
            true,
            GREY,
        );
        c.rect(
            [18., 222., 328., 44.],
            14.,
            if self.hover == Hit::StartRyzen {
                0x25ffffff
            } else {
                0x10ffffff
            },
        );
        let heat = COLORS[7];
        c.rect([34., 233., 7., 19.], 3.5, heat);
        c.circle(37.5, 250., 6., heat);
        c.rect([36., 235., 3., 9.], 1.5, 0xff28282e);
        c.text(
            "CPU temperature",
            [54., 224., 184., 21.],
            13.,
            true,
            false,
            heat,
        );
        let action = self.can_start_ryzen();
        let source = match sample.temperature {
            _ if action && self.ryzen_pending() => "Starting AMD sensor…",
            _ if action && self.ryzen_deadline.is_some() => "Check AMD driver · Retry (admin) ›",
            Some(_) if action => "Afterburner · Start AMD sensor (admin) ›",
            None if action => "Start AMD sensor (admin) ›",
            Some(t) => t.source.label(),
            None => "Check Ryzen Master SDK or Afterburner",
        };
        c.text(
            source,
            [54., 243., 225., 19.],
            11.,
            false,
            false,
            if action { self.accent() } else { GREY },
        );
        let reading = sample
            .temperature
            .map(|t| format!("{:.1} °C", t.celsius))
            .unwrap_or("—".into());
        c.text(&reading, [247., 224., 96., 37.], 19., true, true, WHITE);
        c.translate(0., 52.);
        for i in 3..5 {
            let x = 18. + (i - 3) as f32 * 168.;
            c.rect([x, 222., 160., 78.], 14., 0x10ffffff);
            c.text(
                if i == 3 { "↓ Download" } else { "↑ Upload" },
                [x + 9., 226., 142., 20.],
                12.,
                true,
                false,
                COLORS[i],
            );
            c.text(
                &values[i].map(rate).unwrap_or("—".into()),
                [x + 9., 244., 146., 26.],
                18.,
                true,
                false,
                WHITE,
            );
            self.chart(c, i, [x + 12., 271., 136., 19.], 26);
        }
        c.rect(
            [19., 309., 326., 29.],
            12.,
            if self.hover == Hit::Customize {
                0x25ffffff
            } else {
                0x10ffffff
            },
        );
        c.text(
            "Customize compact stats  ›",
            [19., 308., 326., 30.],
            13.,
            true,
            true,
            self.accent(),
        );
        c.translate(0., -52.);
    }
    pub fn devices_panel(&self, c: &Canvas) {
        let snap = &self.devices;
        let list = &snap.devices;
        let values: Vec<_> = list
            .iter()
            .filter_map(|d| d.percent.map(u32::from))
            .collect();
        let avg =
            (!values.is_empty()).then(|| values.iter().sum::<u32>() as f64 / values.len() as f64);
        c.arc([50., 84.], 26., [0., 360.], 4., 0x24ffffff);
        if let Some(v) = avg {
            c.arc([50., 84.], 26., [-90., (v * 3.6) as f32], 4., self.accent());
        }
        c.text(&percent(avg), [18., 68., 64., 32.], 14., true, true, WHITE);
        c.text(
            if snap.demo {
                "RustyBar · Demo"
            } else {
                "RustyBar"
            },
            [88., 58., 165., 26.],
            17.,
            true,
            false,
            WHITE,
        );
        c.text(
            &format!("Average · {} readings", values.len()),
            [88., 82., 166., 25.],
            12.5,
            false,
            false,
            GREY,
        );
        c.rect(
            [256., 68., 88., 30.],
            14.,
            if self.hover == Hit::Refresh {
                0x30ffffff
            } else {
                0x14ffffff
            },
        );
        c.text(
            if self.scanning {
                "Scanning…"
            } else {
                "Refresh"
            },
            [256., 67., 88., 31.],
            12.5,
            true,
            true,
            self.accent(),
        );
        if list.is_empty() {
            c.rect([18., 135., 328., 225.], 18., 0x09ffffff);
            c.rect([157., 172., 48., 25.], 6., GREY);
            c.rect([159., 174., 44., 21.], 4., 0xff19191f);
            c.rect([207., 179., 3., 11.], 1.5, GREY);
            c.text(
                if self.scanning {
                    "Checking battery devices…"
                } else {
                    "No battery readings"
                },
                [20., 209., 324., 32.],
                17.,
                true,
                true,
                WHITE,
            );
            c.text(
                "Wake your wireless devices, then refresh.",
                [20., 247., 324., 22.],
                13.,
                false,
                true,
                GREY,
            );
            c.text(
                "Some receivers don't share a charge level.",
                [20., 270., 324., 22.],
                13.,
                false,
                true,
                GREY,
            );
            let info = if snap.no_battery_seen > 0 {
                format!("No reading · {}", snap.no_battery_names[0])
            } else if !snap.bluetooth_available {
                "Bluetooth unavailable".to_string()
            } else {
                format!("{} paired devices checked", snap.bt_paired_seen)
            };
            c.text(
                &info,
                [29., 307., 306., 22.],
                12.,
                false,
                true,
                self.accent(),
            );
        }
        for (i, d) in list.iter().skip(self.page * 5).take(5).enumerate() {
            let y = 122. + 56. * i as f32;
            let col = power_color(d);
            c.rect([18., y, 328., 51.], 12., 0x0fffffff);
            device_icon(c, d, 43., y + 25.);
            c.text(&d.name, [64., y + 2., 197., 23.], 14., true, false, WHITE);
            let desc = if d.demo {
                format!("Sample · {}", status(d))
            } else {
                format!("{} · {}", kind_label(&d.kind), status(d))
            };
            c.text(&desc, [64., y + 23., 197., 22.], 11.5, false, false, GREY);
            let value = d.percent.map(|n| format!("{n}%")).unwrap_or("—".to_owned());
            c.text(&value, [266., y + 3., 68., 22.], 14., true, true, col);
            for j in 0..10 {
                let fill = d.percent.is_some_and(|n| n > j * 10);
                c.rect(
                    [266. + j as f32 * 7., y + 30., 5., 8.],
                    1.5,
                    if fill { col } else { 0x28ffffff },
                );
            }
        }
        if list.len() > 5 {
            c.text(
                "‹  Prev",
                [18., 409., 94., 31.],
                13.,
                true,
                true,
                self.accent(),
            );
            c.text(
                &format!("{} / {}", self.page + 1, list.len().div_ceil(5)),
                [123., 409., 118., 31.],
                13.,
                true,
                true,
                GREY,
            );
            c.text(
                "Next  ›",
                [252., 409., 94., 31.],
                13.,
                true,
                true,
                self.accent(),
            );
        } else {
            let elapsed = now_ms().saturating_sub(snap.updated_at) / 1000;
            let footer = if self.scanning {
                "Scanning peripherals…".into()
            } else {
                format!("Updated {elapsed}s ago  ·  Scan every {}s", self.prefs.scan)
            };
            c.text(&footer, [14., 409., 336., 30.], 12., false, true, GREY);
        }
    }
}
