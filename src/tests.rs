use crate::{
    calendar::{Calendar, Month},
    drawing::Engine,
    panels::{HEADER, Setting, Tab},
    system::{Song, Volume},
    ui::*,
};

#[test]
fn interactions() {
    let mut v = View::default();
    assert_eq!(v.hit(2., 2.), Hit::Outside);
    assert_eq!(v.hit(80., 20.), Hit::Body);
    v.progress = 1.;
    for (x, y, h) in [
        (182., 104., Hit::Play),
        (242., 104., Hit::Next),
        (122., 104., Hit::Prev),
        (272., 152., Hit::Focus),
        (29., 152., Hit::Mute),
        (100., 152., Hit::Slider),
        (90., 20., Hit::Body),
    ] {
        assert_eq!(v.hit(x, y + HEADER), h);
    }
    assert_eq!(slider_value(13.), 0);
    assert_eq!(slider_value(245.), 100);
    assert_eq!(slider_value((BAR + END) / 2.), 50);
    assert_eq!(countdown(1500), "25:00");
    assert_eq!(countdown(59), "00:59");
}
#[test]
fn render_states() {
    let _engine = Engine::start();
    let mut v = View {
        clock: "04:24".into(),
        date: "Tuesday, December 29".into(),
        volume: Some(Volume {
            level: 64,
            muted: false,
        }),
        night: true,
        calendar: Calendar {
            month: Month {
                year: 2026,
                number: 12,
            },
            day: 29,
            weekday: 2,
            hour: 4,
            minute: 24,
            second: 36,
            browsing: None,
        },
        active_minutes: 25,
        ..View::default()
    };
    let save = |v: &View, name: &str, scale: f32| {
        let c = v.render(scale);
        if let Ok(folder) = std::env::var("RUSTLAND_PREVIEWS") {
            c.save(&format!("{folder}/{name}.png"));
        }
    };
    save(&v, "idle", 2.);
    v.battery = Some((82, true));
    save(&v, "battery", 2.);
    v.battery = None;
    v.progress = 1.;
    save(&v, "open", 1.);
    save(&v, "open2", 2.);
    v.tab = Tab::Calendar;
    save(&v, "calendar", 2.);
    v.prefs.half = true;
    v.prefs.theme = 1;
    v.calendar.hour = 23;
    v.calendar.minute = 58;
    v.calendar.second = 59;
    v.calendar.browsing = Some(Month {
        year: 2024,
        number: 9,
    });
    save(&v, "calendar12", 1.25);
    v.progress = 0.;
    v.clock = v.calendar.clock(true, false);
    save(&v, "compact12", 1.);
    v.progress = 1.;
    v.clock = "04:24".into();
    v.tab = Tab::Settings;
    save(&v, "settings", 2.);
    v.prefs = Default::default();
    save(&v, "settings2", 1.25);
    v.tab = Tab::Media;
    v.progress = 0.66;
    save(&v, "opening", 1.);
    v.progress = 1.;
    v.song = Some(Song {
        title: "Midnight Ride".into(),
        artist: "The Satellites".into(),
    });
    v.playing = true;
    v.phase = 0.12;
    save(&v, "music", 2.);
    v.progress = 0.;
    save(&v, "song", 2.);
    v.song.as_mut().unwrap().title = "Midnight Ride Through The Colorful City".into();
    save(&v, "long-title", 1.25);
    v.remaining = Some(725);
    save(&v, "focus", 2.);
    v.notice = Notice::Volume;
    save(&v, "volume", 2.);
    v.notice = Notice::Done;
    save(&v, "done", 2.);
}

#[test]
fn focus_finishes_once_and_can_be_cancelled() {
    use std::time::{Duration, Instant};
    let mut f = crate::app::Focus::default();
    let now = Instant::now();
    f.toggle(5, now);
    assert_eq!(f.tick(now), (Some(300), false));
    assert_eq!(
        f.tick(now + Duration::from_millis(299_800)),
        (Some(1), false)
    );
    assert_eq!(f.tick(now + Duration::from_secs(300)), (None, true));
    assert_eq!(f.tick(now + Duration::from_secs(302)), (None, false));
    f.toggle(15, now);
    f.toggle(15, now);
    assert_eq!(f.tick(now + Duration::from_secs(905)), (None, false));
}

#[test]
#[ignore = "Requires an interactive Windows session with audio hardware"]
fn live_services() {
    use crate::system::{Services, Update};
    use std::time::{Duration, Instant};
    let _engine = Engine::start();
    let services = Services::start(0);
    let deadline = Instant::now() + Duration::from_secs(4);
    let (mut audio, mut media, mut art) = (false, false, false);
    while let Ok(event) = services
        .events
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
    {
        match event {
            Update::Audio(Some(v)) => {
                audio = true;
                assert!(v.level <= 100);
            }
            Update::Track(Some(_), bytes) => {
                media = true;
                if let Some(data) = bytes {
                    let cover = crate::drawing::Cover::load(data);
                    art = cover.is_some();
                    let _frame = View {
                        cover,
                        progress: 1.,
                        ..Default::default()
                    }
                    .render(1.);
                }
            }
            _ => (),
        }
    }
    println!("Audio endpoint {audio}, media session {media}, album art {art}");
    assert!(audio);
}
#[test]
fn panel_controls() {
    let mut v = View {
        progress: 1.,
        ..Default::default()
    };
    assert_eq!(v.hit(150., 28.), Hit::Tab(Tab::Calendar));
    v.tab = Tab::Calendar;
    assert_eq!(v.hit(330., 131.), Hit::Month(1));
    assert_eq!(v.hit(293., 131.), Hit::Month(-1));
    assert_eq!(v.hit(233., 131.), Hit::Today);
    assert_eq!(v.hit(40., 191.), Hit::Blank);
    v.tab = Tab::Settings;
    for (x, y, s, i) in [
        (227., 92., Setting::Theme, 1),
        (320., 124., Setting::Size, 2),
        (230., 156., Setting::Position, 1),
        (300., 188., Setting::Compact, 1),
        (184., 246., Setting::Time, 0),
        (316., 278., Setting::Week, 1),
        (310., 310., Setting::Duration, 3),
        (321., 367., Setting::Hover, 0),
        (321., 392., Setting::Close, 0),
        (321., 417., Setting::Hide, 0),
        (321., 442., Setting::Motion, 0),
        (321., 467., Setting::Toast, 0),
        (321., 492., Setting::Startup, 0),
    ] {
        assert_eq!(v.hit(x, y), Hit::Choose(s, i));
        v.prefs.choose(s, i);
    }
    assert!(v.prefs.hover && v.prefs.half && v.prefs.clock_first && !v.prefs.motion);
    assert_eq!(v.prefs.minutes, 50);
    assert!(!v.prefs.startup);
    v.prefs.choose(Setting::Reset, 0);
    assert!(v.prefs.startup);
    assert_eq!(v.prefs, Default::default());
}
