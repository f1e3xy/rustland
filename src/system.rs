use std::{
    ptr::null,
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::{Duration, Instant},
};
use windows::{
    Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Storage::Streams::{Buffer, DataReader, InputStreamOptions},
    Win32::{
        Media::Audio::{
            Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia,
            eRender,
        },
        System::{
            Com::{CLSCTX_ALL, CoCreateInstance},
            WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        },
    },
    core::Result,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const UPDATE: u32 = WM_APP + 1;
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Volume {
    pub level: u8,
    pub muted: bool,
}
#[derive(Default, PartialEq, Eq, Clone)]
pub struct Song {
    pub title: String,
    pub artist: String,
}
pub enum Update {
    Audio(Option<Volume>),
    Track(Option<Song>, Option<Vec<u8>>),
    Playing(bool),
}
#[derive(Clone, Copy)]
pub enum Transport {
    Back,
    Toggle,
    Next,
}
pub enum Audio {
    Level(u8),
    Adjust(i32),
    Mute,
}
pub struct Services {
    pub events: Receiver<Update>,
    pub audio: Sender<Audio>,
    pub media: Sender<Transport>,
}
impl Services {
    pub fn start(hwnd: usize) -> Self {
        let (tx, events) = mpsc::channel();
        let (audio, a) = mpsc::channel();
        let (media, m) = mpsc::channel();
        let post = move |event| {
            if tx.send(event).is_ok() {
                unsafe {
                    PostMessageW(hwnd as _, UPDATE, 0, 0);
                }
            }
        };
        let notify = post.clone();
        thread::spawn(move || apartment(|| sound(a, notify)));
        thread::spawn(move || apartment(|| music(m, post)));
        Self {
            events,
            audio,
            media,
        }
    }
}
fn apartment(f: impl FnOnce()) {
    unsafe {
        if RoInitialize(RO_INIT_MULTITHREADED).is_ok() {
            f();
            RoUninitialize();
        }
    }
}
fn endpoint() -> Result<IAudioEndpointVolume> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        devices
            .GetDefaultAudioEndpoint(eRender, eMultimedia)?
            .Activate(CLSCTX_ALL, None)
    }
}
fn read_volume(device: &IAudioEndpointVolume) -> Result<Volume> {
    unsafe {
        Ok(Volume {
            level: (device.GetMasterVolumeLevelScalar()? * 100.).round() as u8,
            muted: device.GetMute()?.as_bool(),
        })
    }
}
fn sound(rx: Receiver<Audio>, post: impl Fn(Update)) {
    let mut previous = None;
    let mut device = endpoint().ok();
    let mut refreshed = Instant::now();
    loop {
        let volume = device.as_ref().and_then(|d| read_volume(d).ok());
        if volume != previous {
            post(Update::Audio(volume));
            previous = volume;
        }
        let command = match rx.recv_timeout(Duration::from_millis(500)) {
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => None,
            Ok(c) => Some(c),
        };
        if refreshed.elapsed() >= Duration::from_secs(5) || command.is_some() && volume.is_none() {
            device = endpoint().ok();
            refreshed = Instant::now();
        }
        if let (Some(d), Some(c)) = (&device, command) {
            unsafe {
                match c {
                    Audio::Level(_) | Audio::Adjust(_) => {
                        let v = match c {
                            Audio::Level(v) => v,
                            Audio::Adjust(steps) => {
                                let Ok(current) = read_volume(d) else {
                                    continue;
                                };
                                (current.level as i32 + steps).clamp(0, 100) as u8
                            }
                            _ => unreachable!(),
                        };
                        if d.SetMasterVolumeLevelScalar(v.min(100) as f32 / 100., null())
                            .is_ok()
                            && v > 0
                            && d.GetMute().is_ok_and(|m| m.as_bool())
                        {
                            let _ = d.SetMute(false, null());
                        }
                    }
                    Audio::Mute => {
                        if let Ok(m) = d.GetMute() {
                            let _ = d.SetMute(!m.as_bool(), null());
                        }
                    }
                }
            }
        }
    }
}
fn thumbnail(props: &Properties) -> Result<Vec<u8>> {
    let stream = props.Thumbnail()?.OpenReadAsync()?.join()?;
    let size = stream.Size()?;
    if size == 0 || size > 4 * 1024 * 1024 {
        return Ok(vec![]);
    }
    let size = size as u32;
    let buf = stream
        .ReadAsync(&Buffer::Create(size)?, size, InputStreamOptions::None)?
        .join()?;
    let mut bytes = vec![0; buf.Length()? as usize];
    DataReader::FromBuffer(&buf)?.ReadBytes(&mut bytes)?;
    Ok(bytes)
}
fn music(rx: Receiver<Transport>, post: impl Fn(Update)) {
    let mut manager = None;
    let mut previous = None;
    let mut was_playing = false;
    let mut command = None;
    loop {
        if manager.is_none() {
            manager = Manager::RequestAsync().and_then(|op| op.join()).ok();
        }
        let session = manager.as_ref().and_then(|m| m.GetCurrentSession().ok());
        let mut playing = false;
        let mut song = None;
        let mut cover = None;
        if let Some(s) = session {
            if let Some(c) = command {
                let op = match c {
                    Transport::Toggle => s.TryTogglePlayPauseAsync(),
                    Transport::Back => s.TrySkipPreviousAsync(),
                    Transport::Next => s.TrySkipNextAsync(),
                };
                let _ = op.and_then(|op| op.join());
            }
            playing =
                s.GetPlaybackInfo().and_then(|v| v.PlaybackStatus()).ok() == Some(Status::Playing);
            if let Ok(props) = s.TryGetMediaPropertiesAsync().and_then(|v| v.join()) {
                let read = |s: Result<windows::core::HSTRING>| {
                    s.unwrap_or_default()
                        .to_string_lossy()
                        .chars()
                        .take(300)
                        .collect::<String>()
                };
                let title = read(props.Title());
                let artist = read(props.Artist());
                song = Some(Song {
                    title: if title.trim().is_empty() {
                        "Media".into()
                    } else {
                        title
                    },
                    artist,
                });
                if song != previous {
                    cover = thumbnail(&props).ok();
                }
            }
        }
        if previous != song {
            previous = song.clone();
            post(Update::Track(song, cover));
        }
        if was_playing != playing {
            was_playing = playing;
            post(Update::Playing(playing));
        }
        let delay = if command.is_some() { 300 } else { 1800 };
        command = match rx.recv_timeout(Duration::from_millis(delay)) {
            Ok(c) => Some(c),
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => None,
        };
    }
}
