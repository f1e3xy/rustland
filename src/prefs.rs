use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefs {
    pub theme: usize,
    pub size: usize,
    pub position: usize,
    pub minutes: u32,
    pub half: bool,
    pub monday: bool,
    pub compact: usize,
    pub fields: u8,
    pub interval: u64,
    pub scan: u64,
    pub preview: bool,
    pub auto_hide: bool,
    pub auto_close: bool,
    pub hover: bool,
    pub motion: bool,
    pub toast: bool,
    pub startup: bool,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: 0,
            size: 1,
            position: 1,
            minutes: 25,
            half: false,
            monday: true,
            compact: 0,
            fields: 159,
            interval: 2,
            scan: 30,
            preview: false,
            auto_hide: true,
            auto_close: true,
            hover: false,
            motion: true,
            toast: true,
            startup: true,
        }
    }
}
impl Prefs {
    fn file() -> io::Result<PathBuf> {
        let root = env::var_os("LOCALAPPDATA").ok_or(io::ErrorKind::NotFound)?;
        Ok(PathBuf::from(root).join("Rustland").join("settings.ini"))
    }
    pub fn load() -> Self {
        Self::file()
            .and_then(fs::read_to_string)
            .map(|s| Self::parse(&s))
            .unwrap_or_default()
    }
    fn parse(text: &str) -> Self {
        let mut p = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let Ok(n) = value.trim().parse::<usize>() else {
                continue;
            };
            match key.trim() {
                "theme" if n < 5 => p.theme = n,
                "size" if n < 3 => p.size = n,
                "position" if n < 3 => p.position = n,
                "minutes" if matches!(n, 5 | 15 | 25 | 50) => p.minutes = n as u32,
                "compact" if n < 4 => p.compact = n,
                // Include temperature on upgrade when CPU usage was already visible.
                "fields" if (1..128).contains(&n) => p.fields = n as u8 | ((n as u8 & 1) << 7),
                "stats_fields" if (1..=255).contains(&n) => p.fields = n as u8,
                "interval" if matches!(n, 1 | 2 | 5) => p.interval = n as u64,
                "scan" if matches!(n, 15 | 30 | 60 | 300) => p.scan = n as u64,
                _ if n > 1 => continue,
                "preview" => p.preview = n == 1,
                "twelve_hour" => p.half = n == 1,
                "monday" => p.monday = n == 1,
                "clock_first" => p.compact = n,
                "hide_fullscreen" => p.auto_hide = n == 1,
                "auto_close" => p.auto_close = n == 1,
                "hover" => p.hover = n == 1,
                "motion" => p.motion = n == 1,
                "volume_popup" => p.toast = n == 1,
                "startup" => p.startup = n == 1,
                _ => (),
            }
        }
        p
    }
    fn write(&self, path: &Path) -> io::Result<()> {
        let mut text = String::new();
        for (key, v) in [
            ("theme", self.theme),
            ("size", self.size),
            ("position", self.position),
            ("minutes", self.minutes as usize),
            ("twelve_hour", self.half as usize),
            ("monday", self.monday as usize),
            ("compact", self.compact),
            ("stats_fields", self.fields as usize),
            ("interval", self.interval as usize),
            ("scan", self.scan as usize),
            ("preview", self.preview as usize),
            ("hide_fullscreen", self.auto_hide as usize),
            ("auto_close", self.auto_close as usize),
            ("hover", self.hover as usize),
            ("motion", self.motion as usize),
            ("volume_popup", self.toast as usize),
            ("startup", self.startup as usize),
        ] {
            text.push_str(&format!("{key}={v}\n"));
        }
        let temp = path.with_extension("tmp");
        fs::write(&temp, text)?;
        fs::rename(temp, path)
    }
    pub fn save(&self) -> io::Result<()> {
        let path = Self::file()?;
        fs::create_dir_all(path.parent().unwrap())?;
        self.write(&path)
    }
    pub fn scale(&self) -> f32 {
        [0.85, 1., 1.15][self.size]
    }
}
#[test]
fn settings_roundtrip() {
    assert_eq!(Prefs::parse("fields=31").fields, 159);
    assert_eq!(Prefs::parse("fields=30").fields, 30);
    assert_eq!(Prefs::parse("stats_fields=31").fields, 31);
    assert_eq!(Prefs::parse("stats_fields=255").fields, 255);
    assert!(Prefs::parse("theme=2\nhover=1").startup);
    let p = Prefs {
        theme: 4,
        size: 2,
        position: 0,
        minutes: 50,
        half: true,
        monday: false,
        compact: 2,
        fields: 87,
        interval: 5,
        scan: 60,
        preview: true,
        auto_hide: false,
        auto_close: false,
        hover: true,
        motion: false,
        toast: false,
        startup: false,
    };
    let path = env::temp_dir().join(format!("rustland-test-{}.ini", std::process::id()));
    Prefs::default().write(&path).unwrap();
    p.write(&path).unwrap();
    let loaded = Prefs::parse(&fs::read_to_string(&path).unwrap());
    fs::remove_file(path).unwrap();
    assert_eq!(p, loaded);
    assert_eq!(
        Prefs::parse("size=7\ntheme=9\nminutes=0\nposition=-1\nhover=6"),
        Prefs::default()
    );
}
