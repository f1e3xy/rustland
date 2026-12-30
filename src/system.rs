use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::Duration,
};
use windows::{
    Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Storage::Streams::{Buffer, DataReader, InputStreamOptions},
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::Result,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::{collector, metrics, mixer, models::Snapshot, prefs::Prefs};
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
    Audio(mixer::Mixer),
    Sample(metrics::Sample),
    Batteries(Box<Snapshot>),
    Scanning,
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
    pub audio: Sender<mixer::Request>,
    pub monitor: Sender<u64>,
    pub batteries: Sender<(u64, bool)>,
    pub media: Sender<Transport>,
}
impl Services {
    pub fn start(hwnd: usize, prefs: Prefs) -> Self {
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
        let (monitor, rx) = mpsc::channel();
        let (batteries, commands) = mpsc::channel();
        let deliver = post.clone();
        thread::spawn(move || metrics::run(rx, prefs.interval, |s| deliver(Update::Sample(s))));
        let deliver = post.clone();
        thread::spawn(move || {
            apartment(|| {
                let (mut secs, mut preview) = (prefs.scan, prefs.preview);
                loop {
                    deliver(Update::Scanning);
                    let snapshot = collector::collect(preview);
                    deliver(Update::Batteries(Box::new(snapshot)));
                    match commands.recv_timeout(Duration::from_secs(secs)) {
                        Ok(request) => {
                            (secs, preview) = request;
                            while let Ok(next) = commands.try_recv() {
                                (secs, preview) = next;
                            }
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                        Err(RecvTimeoutError::Timeout) => (),
                    }
                }
            })
        });
        let notify = post.clone();
        let origin = audio.clone();
        thread::spawn(move || apartment(|| mixer::run(a, notify)));
        thread::spawn(move || apartment(|| music(m, origin, post)));
        Self {
            events,
            monitor,
            batteries,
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
fn music(rx: Receiver<Transport>, origin: Sender<mixer::Request>, post: impl Fn(Update)) {
    let mut manager = None;
    let mut previous = None;
    let mut last_source = String::new();
    let mut was_playing = false;
    let mut command = None;
    loop {
        if manager.is_none() {
            manager = Manager::RequestAsync().and_then(|op| op.join()).ok();
        }
        let session = manager.as_ref().and_then(|m| m.GetCurrentSession().ok());
        let source = session
            .as_ref()
            .and_then(|s| s.SourceAppUserModelId().ok())
            .map(|id| id.to_string_lossy())
            .unwrap_or_default();
        if source != last_source {
            let _ = origin.send(mixer::Request::Source(source.clone()));
            command = None;
            last_source = source;
        }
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
