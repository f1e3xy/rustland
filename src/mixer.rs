use crate::system::{Audio, Update, Volume};
use std::{
    ptr::null,
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Media::Audio::{Endpoints::IAudioEndpointVolume, *},
        System::Com::{CLSCTX_ALL, CoCreateInstance},
    },
    core::{Interface, Result},
};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    Storage::Packaging::Appx::GetApplicationUserModelId,
    System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    },
};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Target {
    #[default]
    Follow,
    App(String),
    System,
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Mixer {
    pub target: Target,
    pub label: String,
    pub apps: Vec<String>,
    pub volume: Option<Volume>,
}
pub enum Request {
    Source(String),
    Select(Target),
    Change(Target, String, Audio),
}

struct Session {
    name: String,
    id: String,
    active: bool,
    volume: ISimpleAudioVolume,
}
fn identity(pid: u32) -> Option<(String, String)> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut exe = [0u16; 2048];
        let mut n = exe.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, exe.as_mut_ptr(), &mut n);
        let mut app = [0u16; 256];
        let mut len = app.len() as u32;
        let code = GetApplicationUserModelId(process, &mut len, app.as_mut_ptr());
        CloseHandle(process);
        if ok == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&exe[..n as usize]);
        let name = path
            .rsplit('\\')
            .next()?
            .trim_end_matches(".exe")
            .to_string();
        let id = if code == 0 && len > 0 {
            String::from_utf16_lossy(&app[..len as usize - 1])
        } else {
            String::new()
        };
        Some((name, id))
    }
}
fn enumerate(devices: &IMMDeviceEnumerator) -> Result<Vec<Session>> {
    let mut sessions = Vec::new();
    unsafe {
        let outputs = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for i in 0..outputs.GetCount()? {
            let Ok(list) = outputs
                .Item(i)
                .and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None))
                .and_then(|m| m.GetSessionEnumerator())
            else {
                continue;
            };
            for n in 0..list.GetCount().unwrap_or(0) {
                let Ok(session) = list
                    .GetSession(n)
                    .and_then(|s| s.cast::<IAudioSessionControl2>())
                else {
                    continue;
                };
                let Ok(state) = session.GetState() else {
                    continue;
                };
                if state == AudioSessionStateExpired {
                    continue;
                }
                let pid = session.GetProcessId().unwrap_or(0);
                if pid == 0 {
                    continue;
                }
                let Some((name, id)) = identity(pid) else {
                    continue;
                };
                let Ok(volume) = session.cast::<ISimpleAudioVolume>() else {
                    continue;
                };
                sessions.push(Session {
                    name,
                    id,
                    active: state == AudioSessionStateActive,
                    volume,
                });
            }
        }
    }
    sessions.sort_by_key(|s| !s.active);
    Ok(sessions)
}
fn source_name(id: &str) -> String {
    let lower = id.to_ascii_lowercase();
    let file = lower
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .trim_end_matches(".exe");
    let mapped = match file {
        s if s.starts_with("spotifyab.spotifymusic_")
            || s == "spotify"
            || s == "spotify.spotify" =>
        {
            "Spotify"
        }
        "google.chrome" | "chrome" | "google chrome" => "chrome",
        "microsoft.msedge" | "msedge" | "microsoft edge" => "msedge",
        "mozilla.firefox" | "firefox" => "firefox",
        "org.videolan.vlc" | "vlc" => "vlc",
        "brave" | "bravesoftware.brave" => "brave",
        "discord" | "com.squirrel.discord.discord" => "Discord",
        _ => file,
    };
    mapped.to_owned()
}
fn matches(source: &str, name: &str, id: &str) -> bool {
    !source.is_empty()
        && ((!id.is_empty() && id.eq_ignore_ascii_case(source))
            || source_name(source).eq_ignore_ascii_case(name))
}
enum Control {
    App(ISimpleAudioVolume),
    System(IAudioEndpointVolume),
}
impl Control {
    fn read(&self) -> Result<Volume> {
        unsafe {
            let (level, muted) = match self {
                Self::App(d) => (d.GetMasterVolume()?, d.GetMute()?),
                Self::System(d) => (d.GetMasterVolumeLevelScalar()?, d.GetMute()?),
            };
            Ok(Volume {
                level: (level * 100.).round() as u8,
                muted: muted.as_bool(),
            })
        }
    }
    fn mute(&self, value: bool) -> Result<()> {
        unsafe {
            match self {
                Self::App(d) => d.SetMute(value, null()),
                Self::System(d) => d.SetMute(value, null()),
            }
        }
    }
    fn apply(&self, action: Audio) -> Result<()> {
        let current = self.read()?;
        let v = match action {
            Audio::Mute => return self.mute(!current.muted),
            Audio::Adjust(n) => (current.level as i32 + n).clamp(0, 100) as u8,
            Audio::Level(level) => level.min(100),
        };
        unsafe {
            let level = v as f32 / 100.;
            match self {
                Self::App(d) => d.SetMasterVolume(level, null())?,
                Self::System(d) => d.SetMasterVolumeLevelScalar(level, null())?,
            }
        }
        if current.muted && v > 0 {
            self.mute(false)?;
        }
        Ok(())
    }
}
fn resolve(
    devices: &IMMDeviceEnumerator,
    sessions: &[Session],
    target: &Target,
    source: &str,
) -> (String, Option<Control>) {
    if target == &Target::System {
        let device = unsafe {
            devices
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .and_then(|d| d.Activate(CLSCTX_ALL, None))
        };
        return ("System".into(), device.ok().map(Control::System));
    }
    let matched = sessions.iter().find(|s| match target {
        Target::App(name) => s.name == *name,
        Target::Follow => matches(source, &s.name, &s.id),
        Target::System => false,
    });
    if let Some(s) = matched {
        return (s.name.clone(), Some(Control::App(s.volume.clone())));
    }
    // Never fall back to the endpoint when a session disappears or can't be identified.
    let name = match target {
        Target::App(name) => name.clone(),
        _ => source_name(source),
    };
    (
        if name.is_empty() || name.contains('!') || name.len() > 32 {
            "Choose app".into()
        } else {
            name
        },
        None,
    )
}
pub fn run(rx: Receiver<Request>, post: impl Fn(Update)) {
    let Ok(devices) = (unsafe {
        CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
    }) else {
        return;
    };
    let mut target = Target::Follow;
    let mut source = String::new();
    let mut previous = None;
    let mut refreshed = None::<Instant>;
    let mut control = None;
    let mut view = Mixer::default();
    loop {
        if refreshed.is_none_or(|t| t.elapsed() >= Duration::from_secs(2)) {
            let sessions = enumerate(&devices).unwrap_or_default();
            (view.label, control) = resolve(&devices, &sessions, &target, &source);
            view.target = target.clone();
            view.apps = sessions.iter().map(|s| s.name.clone()).collect();
            view.apps.sort();
            view.apps.dedup();
            refreshed = Some(Instant::now());
        }
        view.volume = control.as_ref().and_then(|d| d.read().ok());
        if previous.as_ref() != Some(&view) {
            post(Update::Audio(view.clone()));
            previous = Some(view.clone());
        }
        match rx.recv_timeout(Duration::from_millis(500)) {
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => (),
            Ok(Request::Source(id)) => {
                if source != id {
                    target = Target::Follow;
                    source = id;
                    refreshed = None;
                }
            }
            Ok(Request::Select(t)) => {
                target = t;
                refreshed = None;
            }
            Ok(Request::Change(t, label, command)) => {
                if t == target
                    && label == view.label
                    && let Some(d) = &control
                    && d.apply(command).is_err()
                {
                    refreshed = None;
                }
            }
        }
    }
}
#[test]
fn match_apps() {
    assert!(matches(
        "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify",
        "Spotify",
        ""
    ));
    assert!(matches(r"C:\Apps\Spotify.exe", "Spotify", ""));
    assert!(matches("Chrome", "chrome", ""));
    assert!(matches("App!Player", "host", "app!player"));
    assert!(!matches("Spotify", "SpotifyHelper", ""));
    assert!(!matches("", "chrome", ""));
}
#[test]
#[ignore = "Uses a private, silent Windows audio session. Never writes to the endpoint."]
fn private_mixer_test() {
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED).unwrap();
        {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let output = devices
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .unwrap();
            let endpoint = Control::System(output.Activate(CLSCTX_ALL, None).unwrap());
            let master = endpoint.read().unwrap();
            let manager: IAudioSessionManager2 = output.Activate(CLSCTX_ALL, None).unwrap();
            let guid = windows::core::GUID::new().unwrap();
            let private = manager.GetSimpleAudioVolume(Some(&guid), 0).unwrap();
            let sessions = [Session {
                name: "Spotify".into(),
                id: String::new(),
                active: true,
                volume: private,
            }];
            let (_, control) = resolve(
                &devices,
                &sessions,
                &Target::Follow,
                "SpotifyAB.SpotifyMusic_test!Spotify",
            );
            let c = control.unwrap();
            let old = c.read().unwrap();
            c.apply(Audio::Level(31)).unwrap();
            c.apply(Audio::Adjust(4)).unwrap();
            let after = c.read().unwrap();
            c.apply(Audio::Mute).unwrap();
            let muted = c.read().unwrap();
            c.apply(Audio::Level(old.level)).unwrap();
            c.mute(old.muted).unwrap();
            assert_eq!(after.level, 35);
            assert!(muted.muted);
            assert_eq!(endpoint.read().unwrap(), master);
            assert!(
                resolve(&devices, &sessions, &Target::Follow, "Unknown.exe")
                    .1
                    .is_none()
            );
        }
        RoUninitialize();
    }
}
