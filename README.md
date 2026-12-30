<h1 align="center">Rustland</h1>

<p align="center">
  A compact, Dynamic Island–style overlay for Windows, built in Rust.<br>
  Watch CPU temperature, CPU and GPU usage, memory and network activity, check device batteries and control your media app.
</p>

<p align="center">
  <img src="docs/images/stats-pill.png" width="390" alt="CPU usage and temperature, GPU, RAM and network readings in the compact island"><br>
  <img src="docs/images/music.png" width="420" alt="Expanded Rustland media tab showing the track Midnight Ride, playback controls, Spotify volume and a 25-minute timer">
</p>

<p align="center">
  <a href="https://github.com/f1e3xy/rustland/releases/latest/download/Rustland-Setup.exe">Windows x64 Setup</a> ·
  <a href="https://github.com/f1e3xy/rustland/releases/latest/download/Rustland.exe">Portable EXE</a> ·
  <a href="#get-started">Get started</a> ·
  <a href="#compact-view">Compact view</a> ·
  <a href="#live-stats">Stats</a> ·
  <a href="#rustybar-batteries">Batteries</a> ·
  <a href="#media-and-sound">Media</a> ·
  <a href="#clock-and-calendar">Calendar</a> ·
  <a href="#settings">Settings</a> ·
  <a href="#development">Development</a>
</p>

Rustland sits above your windows on the primary display. Click the pill to expand it, or turn on **Open on hover**. The island uses native Windows controls and drawing APIs, runs as a single executable and keeps keyboard focus in your current app during normal playback and volume adjustments.

## Get started

Quit any running copy from the tray before upgrading. Choose one of these downloads for Windows x64.

- **[Rustland-Setup.exe](https://github.com/f1e3xy/rustland/releases/latest/download/Rustland-Setup.exe)** installs for your Windows account and adds a Start menu shortcut. On Ryzen PCs, Setup offers an optional CPU temperature component. It downloads the monitoring SDK from AMD, verifies it and opens AMD's installer if needed. Review AMD's license and approve the Windows prompts. The signed AMD utility registers the V32 driver to start with Windows.
- **[Rustland.exe](https://github.com/f1e3xy/rustland/releases/latest/download/Rustland.exe)** runs from the folder where you save it. The portable version uses an existing monitoring SDK or MSI Afterburner. All other features work without these tools.

[Release notes and SHA-256 checksums](https://github.com/f1e3xy/rustland/releases/latest). Look at the top center of the primary screen. If you're in a fullscreen game or video, switch out of fullscreen to see the island.

**Launch at startup is on by default.** Turn it off in **Settings → Behavior** if you prefer to start Rustland manually. The island runs as a normal user. The optional AMD sensor reader requires administrator approval each time you start it.

### Build from this repository

On 64-bit Windows, install stable Rust with the MSVC toolchain, Visual Studio C++ Build Tools and a Windows SDK. Run these commands in PowerShell.

```powershell
git clone https://github.com/f1e3xy/rustland.git
Set-Location rustland
cargo build --release --locked
Copy-Item .\target\release\rustland.exe .\Rustland.exe
.\Rustland.exe
```

The copy beside the source stays in place when you clean the Cargo build directory. To build AMD support, install [AMD Ryzen Master Monitoring SDK 3.1.1.5478](https://www.amd.com/en/developer/ryzen-master-monitoring-sdk.html) before compiling. If the SDK is outside its default directory, set `RUSTLAND_RYZEN_SDK` to the folder containing `include`. Without the headers the build supports Afterburner only. The SDK libraries and drivers are never bundled.

For the Windows installer, build the AMD-enabled release above and run `makensis installer\setup.nsi` with NSIS 3.13. The output is `target\release\Rustland-Setup.exe`.

## Compact view

<p align="center">
  <img src="docs/images/idle.png" width="186" alt="Compact clock with speaker status">
  <img src="docs/images/song.png" width="264" alt="Compact now-playing view with artwork, track title and playback bars">
  <img src="docs/images/battery.png" width="186" alt="Compact clock with a green laptop battery indicator">
</p>

Select a mode under **Settings → Monitoring → Compact view**.

- **Auto** shows live stats until a player publishes a media session. A paused track can remain visible until Windows closes its session.
- **Stats** keeps your choice of CPU usage, CPU temperature, GPU usage, RAM, download speed, upload speed, lowest battery and clock visible even while a track plays. Changing any stat switch selects this mode. At least one field stays visible.
- **Power** shows the four lowest battery devices, their percentages and a count of additional devices.
- **Clock** keeps the time visible while music plays. A running timer and temporary volume notices still take priority.
- On laptops, the battery indicator turns green on AC power and red when charge is low. Without a battery, the pill shows speaker status.
- Click the up arrow to collapse any tab. With automatic collapse enabled, moving the pointer away for about 1.2 seconds also closes the panel.

## Live stats

<p align="center">
  <img src="docs/images/stats.png" width="370" alt="CPU temperature and history charts for CPU, GPU, physical memory, downloads and uploads">
  <img src="docs/images/monitor.png" width="370" alt="Monitoring settings with individual compact fields and refresh intervals">
</p>

Open **Stats** for recent usage charts. Click **Customize compact stats** to choose the readings in the pill and a sample interval of 1, 2 or 5 seconds. The default is 2 seconds. The charts keep a short history in memory.

| Reading | What it measures |
| --- | --- |
| CPU | Busy time across processors reported by Windows. |
| CPU temperature | Live °C reading from AMD's monitoring SDK or MSI Afterburner. If Afterburner supplies only individual cores, Stats labels the hottest core. |
| GPU | Utilization of the busiest engine across GPUs, summed across processes per engine. A dash means the Windows GPU counters have no reading yet or the driver doesn't expose them. |
| RAM | Used physical memory as a percentage and used versus total capacity. |
| Download and upload | Current received and sent bytes per second. Active physical network adapters take priority over virtual ones. Local traffic counts too. This is a throughput monitor, not a speed test. |

### Show CPU temperature

<p align="center">
  <img src="docs/images/start-amd.png" width="370" alt="Start AMD sensor action in the Stats tab">
</p>

**On Ryzen** select **AMD Ryzen CPU temperature** in Setup. In Rustland open **Stats → Start AMD sensor (admin)** and approve the Windows prompt. The temperature row shows **AMD Ryzen Master SDK** when connected. You can close MSI Afterburner and the Ryzen Master desktop app. The separate Rustland reader polls once per second, sends only a temperature and timestamp to the island and exits when you quit Rustland. The next time you open Rustland, start the reader again from Stats. Rustland never changes tuning settings.

**With MSI Afterburner** enable **CPU temperature** in Afterburner's **Settings → Monitoring** and leave it running. Rustland can use this source when AMD readings are unavailable. Missing or stale readings show a dash. If the AMD installation was interrupted, run Setup again to retry.

**Settings → Monitoring → CPU temperature (°C)** controls the compact **TEMP** field. Select **Stats** as the compact mode to keep it visible during playback. Stats shows one decimal place and the pill shows whole degrees.

## RustyBar batteries

<p align="center">
  <img src="docs/images/power-pill.png" width="330" alt="Compact Power mode with four sample devices"><br>
  <img src="docs/images/devices.png" width="384" alt="RustyBar sample battery overview with average charge and five device cards">
</p>

The **Battery** tab integrates the native device readers from [RustyBar](https://github.com/f1e3xy/rustybar/tree/efa86aba4b24b6843502f08ee4227f4b34f6bcf5/src-tauri/src). It runs inside the island. You don't need a second dock or a separate app.

- Check the PC battery, supported Bluetooth LE accessories, Windows battery-class devices, USB and wireless HID receivers, and XInput controllers. Includes the Xenta mouse and GameSir receiver readers. XInput levels can be coarse estimates.
- Devices are sorted by charge. Red marks levels below 20%. Amber marks discharging devices below 40%. The ring averages numeric readings only. **Last known** marks cached readings. Use the wheel or page buttons to see more devices.
- Click **Refresh**, use the tray menu or set the automatic scan interval to 15 seconds, 30 seconds, 1 minute or 5 minutes. Hover over the tray icon for a battery summary.
- If a device is missing, wake it and refresh. Support depends on its driver and reported battery data. Enable **Show sample batteries** to preview five labeled example devices. Sample readings are excluded from the lowest battery field in Stats.

## Media and sound

<p align="center">
  <img src="docs/images/open.png" width="384" alt="Media tab with the nighttime landscape, time and date while no media session is active">
  <img src="docs/images/volume.png" width="246" alt="Temporary volume popup at 64 percent">
</p>

| Action | What happens |
| --- | --- |
| Click previous, play/pause or next | Control the current Windows media session. |
| Click the speaker | Mute or unmute the selected app. |
| Click or drag the volume slider | Set the selected volume. Selecting a nonzero level also unmutes the selected session. |
| Scroll over the pill or Media tab | Adjust the selected volume by two percentage points per wheel step. |
| Change the selected volume while collapsed | See a brief volume popup, unless disabled in Settings. |

**App volume is the default.** Start a track in Spotify and check that the bottom row on **Media** says **Spotify**. The slider, mute button and wheel then adjust Spotify’s Windows mixer session. Your system volume and other apps stay unchanged. The separate volume slider inside Spotify may not move.

Click the volume row to select **Follow media app**, a particular Windows audio app or **System volume**. Switching to a different media source restores automatic matching. If Rustland cannot match a player, choose an app manually. It never falls back to master volume automatically. A web player shares the browser's audio session with other tabs. The volume picker controls sound only. Playback buttons still follow the Windows media session.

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

Open **Date** to see the calendar. The clock shows local time with seconds and the current English weekday and date. Use the arrows or scroll over the calendar to browse months. **Today** returns to the current month. The date beside the clock always refers to today, even when you browse another month.

Choose a 12-hour or 24-hour clock and start the week on Monday or Sunday. The calendar works locally without an account or event sync.

## Settings

<p align="center">
  <img src="docs/images/settings.png" width="384" alt="Settings tab with theme swatches, size, alignment, clock, focus duration, behavior and startup switches">
</p>

| Group | Options |
| --- | --- |
| Appearance | Five color themes, 85%, 100% or 115% size, top-left, top-center or top-right placement, and Auto, Clock, Stats or Power compact mode. |
| Monitoring | Individual stats, metrics interval, battery interval and sample batteries. |
| Clock & timer | Time format, first day of the week and duration of the next focus session. |
| Behavior | Open on hover, collapse on mouse leave, hide in fullscreen, animations, volume popups and launch at startup. |

Changes apply immediately. Rustland scales with display DPI and limits the panel size to the available work area. Scrolling in Settings leaves your volume unchanged. **Reset all** restores the defaults, including startup at sign-in.

### Tray and startup

- **Left-click the tray icon** to hide or restore the island. Launching the executable again also restores the existing instance.
- **Right-click the island or tray icon** to open Stats, Battery, Calendar or Settings, refresh batteries, toggle hiding or automatic collapse, choose a timer duration, or quit Rustland.
- Preferences are stored in `%LOCALAPPDATA%\Rustland\settings.ini`. An **Unsaved** label means Windows couldn't write those preferences. The selected month and active countdown are temporary.
- Startup uses the current user's `Rustland` value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. **Startup unavailable** means Windows couldn't apply that change.
- Quit Rustland and remove the installed version from **Windows Settings → Apps**. For portable copies, switch off **Launch at startup**, quit and delete the executable. Uninstalling Rustland keeps your preferences and leaves AMD's SDK and driver in place. You can manage AMD software separately in Windows Settings.

## Development

Rustland uses Win32 layered windows, GDI+ drawing, Windows media sessions and Core Audio. The interface is drawn directly by the app. The images above use the same renderer with sample data.

```powershell
cargo fmt --check
cargo clippy --release --locked --all-targets -- -D warnings
cargo test --release --locked
```

The optional hardware tests need an interactive Windows session with an audio output device. Start Rustland and its AMD sensor first for the `live_ryzen` test. Other tests sample counters and battery devices, then exercise volume and mute using a private silent audio session and check that the master volume stays unchanged.

```powershell
cargo test --release --locked -- --ignored --nocapture --test-threads=1
```

To regenerate the UI previews, set `RUSTLAND_PREVIEWS` to an existing directory and run `cargo test --release --locked render_states`. The test renders sample views without capturing your desktop.
