<h1 align="center">Rustland</h1>

<p align="center">
  A compact, Dynamic Island–style overlay for Windows, built in Rust.<br>
  Control playback, check the date and run a focus timer without leaving your app.
</p>

<p align="center">
  <img src="docs/images/music.png" width="420" alt="Expanded Rustland media tab showing the track Midnight Ride, playback controls, system volume and a 25-minute timer">
</p>

<p align="center">
  <a href="#get-started">Get started</a> ·
  <a href="#compact-view">Compact view</a> ·
  <a href="#media-and-sound">Media</a> ·
  <a href="#clock-and-calendar">Calendar</a> ·
  <a href="#settings">Settings</a> ·
  <a href="#development">Development</a>
</p>

Rustland sits above your windows on the primary display. Click the pill to expand it, or turn on **Open on hover**. The island uses native Windows controls and drawing APIs, runs as a single executable and keeps keyboard focus in your current app during normal playback and volume adjustments.

## Get started

If you already have **Rustland.exe**, put it in a folder you intend to keep and double-click it. Look at the top center of the primary screen. If you're in a fullscreen game or video, switch out of fullscreen to see the island.

**Launch at startup is on by default.** Turn it off in **Settings → Behavior** if you prefer to start Rustland manually. No administrator access is needed.

### Build from this repository

On 64-bit Windows, install stable Rust with the MSVC toolchain, Visual Studio C++ Build Tools and a Windows SDK. Run these commands in PowerShell.

```powershell
git clone https://github.com/f1e3xy/rustland.git
Set-Location rustland
cargo build --release --locked
Copy-Item .\target\release\rustland.exe .\Rustland.exe
.\Rustland.exe
```

The copy beside the source stays in place when you clean the Cargo build directory.

## Compact view

<p align="center">
  <img src="docs/images/idle.png" width="186" alt="Compact clock with speaker status">
  <img src="docs/images/song.png" width="264" alt="Compact now-playing view with artwork, track title and playback bars">
  <img src="docs/images/battery.png" width="186" alt="Compact clock with a green laptop battery indicator">
</p>

- **Auto** shows the clock until a player publishes a media session. A paused track can remain visible until Windows closes its session.
- **Clock** keeps the time visible while music plays. A running timer and temporary volume notices still take priority.
- On laptops, the battery indicator turns green on AC power and red when charge is low. Without a battery, the pill shows speaker status.
- Click the up arrow to collapse any tab. With automatic collapse enabled, moving the pointer away for about 1.2 seconds also closes the panel.

## Media and sound

<p align="center">
  <img src="docs/images/open.png" width="384" alt="Media tab with the nighttime landscape, time and date while no media session is active">
  <img src="docs/images/volume.png" width="246" alt="Temporary volume popup at 64 percent">
</p>

| Action | What happens |
| --- | --- |
| Click previous, play/pause or next | Control the current Windows media session. |
| Click the speaker | Mute or unmute the default audio output. |
| Click or drag the volume slider | Set system volume. Selecting a nonzero level also unmutes the output. |
| Scroll over the pill or Media tab | Adjust volume by two percentage points per wheel step. |
| Change the system volume while collapsed | See a brief volume popup, unless disabled in Settings. |

Rustland reads the title, artist, artwork and playback state exposed by the player. When artwork is unavailable, it draws a daytime or nighttime landscape. The moving bars indicate playback and do not record audio. Some players omit metadata or ignore individual playback commands. If there's no active session, Rustland forwards the media buttons to Windows.

## Focus timer

<p align="center">
  <img src="docs/images/focus.png" width="178" alt="Focus countdown at 12 minutes and 5 seconds with a circular progress indicator">
  <img src="docs/images/done.png" width="216" alt="Focus complete notification">
</p>

1. Pick **5, 15, 25 or 50 minutes** in Settings or the right-click menu. The default is 25 minutes.
2. Click the timer on the Media tab. Collapse the island to see the countdown and progress ring.
3. Hover over the active timer on the Media tab and click **Stop** to finish early. Changing the duration only affects the next session.

When time runs out, Rustland plays the Windows notification sound and briefly displays **Focus complete** if the island is visible. Hiding the island keeps the timer running. Quitting ends it.

## Clock and calendar

<p align="center">
  <img src="docs/images/calendar.png" width="384" alt="December month grid with today highlighted, a live clock with seconds, weekday and date">
</p>

The clock shows local time with seconds and the current English weekday and date. Use the arrows or scroll over the calendar to browse months. **Today** returns to the current month. The date beside the clock always refers to today, even when you browse another month.

Choose a 12-hour or 24-hour clock and start the week on Monday or Sunday. The calendar works locally without an account or event sync.

## Settings

<p align="center">
  <img src="docs/images/settings.png" width="384" alt="Settings tab with theme swatches, size, alignment, clock, focus duration, behavior and startup switches">
</p>

| Group | Options |
| --- | --- |
| Appearance | Five color themes, 85%, 100% or 115% size, top-left, top-center or top-right placement, and Auto or Clock compact mode. |
| Clock & timer | Time format, first day of the week and duration of the next focus session. |
| Behavior | Open on hover, collapse on mouse leave, hide in fullscreen, animations, volume popups and launch at startup. |

Changes apply immediately. Rustland scales with display DPI and limits the panel size to the available work area. Scrolling in Settings leaves your volume unchanged. **Reset all** restores the defaults, including startup at sign-in.

### Tray and startup

- **Left-click the tray icon** to hide or restore the island. Launching the executable again also restores the existing instance.
- **Right-click the island or tray icon** to open Calendar or Settings, toggle hiding or automatic collapse, choose a timer duration, or quit Rustland.
- Preferences are stored in `%LOCALAPPDATA%\Rustland\settings.ini`. An **Unsaved** label means Windows couldn't write those preferences. The selected month and active countdown are temporary.
- Startup uses the current user's `Rustland` value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. **Startup unavailable** means Windows couldn't apply that change.
- To move Rustland, quit it and open the executable in its new location. To uninstall it, first switch off **Launch at startup**, then quit and delete the executable. Delete the settings folder if you also want to remove preferences.

## Development

Rustland uses Win32 layered windows, GDI+ drawing, Windows media sessions and Core Audio. The interface is drawn directly by the app. The images above use the same renderer with sample data.

```powershell
cargo fmt --check
cargo clippy --release --locked --all-targets -- -D warnings
cargo test --release --locked
```

The optional read-only service test needs an interactive Windows session with an audio output device.

```powershell
cargo test --release --locked live_services -- --ignored --nocapture
```

To regenerate the UI previews, set `RUSTLAND_PREVIEWS` to an existing directory and run `cargo test --release --locked render_states`. The test renders sample views without capturing your desktop.
