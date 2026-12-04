# PodBoost

**An AirPods companion app for macOS, Linux and Windows, written in Rust.**

PodBoost puts everything you want from your AirPods on your computer in one window:
per-bud battery levels with low-battery alerts, one-click connect, noise
control, a system-wide equalizer with expert genre presets, audio sharing
across headphones of any brand, and firmware checks with an update assistant.

![Platform](https://img.shields.io/badge/platform-macOS%2014.2%2B%20%7C%20Linux%20%7C%20Windows%2011-black)
![Language](https://img.shields.io/badge/language-Rust%202024-orange)
![UI](https://img.shields.io/badge/UI-egui%200.38-blue)
![Version](https://img.shields.io/badge/version-1.0.0-brightgreen)
![License](https://img.shields.io/badge/license-MIT-green)

## Screenshots

<table>
  <tr>
    <td align="center" width="33%"><img src="docs/screenshots/overview.png" width="260" alt="Battery rings, noise control and audio output"><br><sub><b>Battery, noise control, output</b></sub></td>
    <td align="center" width="33%"><img src="docs/screenshots/share-audio.png" width="260" alt="Share Audio with AirPods and JBL headphones selected"><br><sub><b>Share Audio, any brand</b></sub></td>
    <td align="center" width="33%"><img src="docs/screenshots/genre-studio.png" width="260" alt="Genre Studio with Metal presets"><br><sub><b>Genre Studio</b></sub></td>
  </tr>
  <tr>
    <td align="center"><img src="docs/screenshots/equalizer.png" width="260" alt="10-band equalizer with boost"><br><sub><b>10-band EQ and boost</b></sub></td>
    <td align="center"><img src="docs/screenshots/firmware.png" width="260" alt="Firmware card with update assistant"><br><sub><b>Firmware and update assistant</b></sub></td>
    <td></td>
  </tr>
</table>

<sub>Screenshots use demo data (fictional devices). Regenerate them with
<code>--screenshots</code>, see <a href="#diagnostics">Diagnostics</a>.</sub>

---

## Contents

- [Screenshots](#screenshots)
- [Features](#features)
- [Platform support](#platform-support)
- [Requirements](#requirements)
- [Install](#install)
- [Build and run](#build-and-run)
- [Using PodBoost](#using-podboost)
- [How it works](#how-it-works)
- [Diagnostics](#diagnostics)
- [Privacy](#privacy)
- [Limitations](#limitations)
- [Troubleshooting](#troubleshooting)
- [Releasing](#releasing)
- [Project layout](#project-layout)

## Features

| | Feature | What you get |
|---|---|---|
| 🔋 | **Battery** | Left, right and case levels as rings; live while connected, last known level otherwise |
| 🔔 | **Low-battery alerts** | A desktop notification when any bud drops below your threshold (5–50%) |
| 🔗 | **Quick connect** | Connect or disconnect with one click; audio switches to the AirPods automatically |
| 🎧 | **Noise control** | Off, Noise Cancellation, Transparency and Adaptive (on supported models) |
| 🔊 | **Audio output** | Pick any output and set its volume without opening the system settings |
| 👥 | **Share Audio** | Play the same audio on two or more headphones: AirPods, Beats or any other brand |
| 🎸 | **Genre Studio** | 18 expert-tuned EQ curves for Metal, Rock and Electronic, each with a listening tip |
| 🎚️ | **Equalizer & Boost** | 10-band system-wide EQ (±12 dB) plus up to +12 dB of boost with a limiter |
| ⬆️ | **Firmware** | Installed vs latest version from Apple, plus an update assistant that tells you when it lands |

## Platform support

The Mac version is the original. Linux and Windows get the same window, with
these differences:

| | macOS | Linux | Windows 11 |
|---|---|---|---|
| Battery per bud | ✅ | ✅ while connected | ✅ in 10% steps |
| Connect / disconnect | ✅ | ✅ | ✅ |
| Noise control | ✅ | ✅ | ❌ use the stem |
| Audio output and volume | ✅ | ✅ | ✅ |
| Share Audio | ✅ | ✅ | ✅ |
| Equalizer & Genre Studio | ✅ | ✅ | ✅ through [Equalizer APO](https://sourceforge.net/projects/equalizerapo/), no limiter |
| Firmware | Installed, latest and update assistant | Latest version only | Latest version only |
| Low-battery alerts | ✅ | ✅ | ✅ |

Only Apple devices can install AirPods firmware, so on Linux and Windows the
firmware card shows Apple's latest version and how to update from an iPhone,
iPad or Mac.

## Requirements

**macOS**

- macOS **14.2 Sonoma** or later (the equalizer uses the Core Audio process tap
  introduced in 14.2)
- To build: [Rust](https://rustup.rs) (edition 2024) and the Xcode Command Line
  Tools (`xcode-select --install`)

**Linux**

- x86_64, BlueZ 5 and PulseAudio or PipeWire (with `pipewire-pulse`, the
  default on current distributions)
- To build: Rust and `pkg-config`, `libpulse-dev` and `libdbus-1-dev`
  (Fedora: `pulseaudio-libs-devel` and `dbus-devel`)

**Windows**

- Windows 11 x64 with Bluetooth
- For the equalizer: [Equalizer APO](https://sourceforge.net/projects/equalizerapo/),
  with your headphones ticked in its Configurator
- To build: Rust with the MSVC toolchain

On every system, AirPods or Beats must be paired once in the system's
Bluetooth settings. Share Audio works with any Bluetooth or wired output.

## Install

### macOS

With [Homebrew](https://brew.sh):

```bash
brew tap 1985epma/podboost
brew trust 1985epma/podboost
brew install --cask podboost
```

Or download `PodBoost-<version>.zip` from the
[latest release](https://github.com/1985epma/podboost/releases/latest), unzip it
and move `PodBoost.app` to `/Applications`.

PodBoost isn't notarized by Apple. The Homebrew cask removes the download
quarantine, so the app opens normally. If you downloaded the zip instead, macOS
blocks the first open: go to **System Settings › Privacy & Security** and click
**Open Anyway**. Prebuilt releases are for Apple Silicon; on Intel Macs, build
from source.

### Linux

Download the package for your distribution from the
[latest release](https://github.com/1985epma/podboost/releases/latest)
(Linux packages start with version 1.1.0):

```bash
# Debian, Ubuntu, Linux Mint, Pop!_OS
sudo apt install ./podboost_<version>_amd64.deb

# Fedora, openSUSE
sudo dnf install ./podboost-<version>-1.x86_64.rpm      # openSUSE: sudo zypper install …

# Any distribution, sandboxed (needs Flathub for the runtime)
flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak install --user ./PodBoost-<version>-x86_64.flatpak
```

PodBoost then shows up in your app menu. The Flatpak is allowed to talk to
BlueZ, open Bluetooth sockets, play and record audio through the sound server,
send notifications and reach the network for the firmware check.

### Windows

Download `PodBoost-<version>-x64.msi` from the
[latest release](https://github.com/1985epma/podboost/releases/latest)
(starting with version 1.1.0) and run it. PodBoost installs to
`C:\Program Files\PodBoost` and adds itself to the Start menu.

The installer isn't signed, so Windows SmartScreen warns about it: click
**More info › Run anyway**. For the equalizer, install
[Equalizer APO](https://sourceforge.net/projects/equalizerapo/) and tick your
headphones in its Configurator.

## Build and run

**macOS**

```bash
git clone https://github.com/1985epma/podboost.git
cd podboost
./build-app.sh            # builds dist/PodBoost.app (release, ad-hoc signed)
open dist/PodBoost.app
```

To keep it around, drag `dist/PodBoost.app` into `/Applications`.

**Linux and Windows**

```bash
git clone https://github.com/1985epma/podboost.git
cd podboost
cargo run --release
```

Packages are built by `.github/workflows/release.yml`: `cargo deb` and
`cargo generate-rpm` for Linux, `flatpak-builder` with
`packaging/flatpak/io.github._1985epma.PodBoost.yml`, and `wixl` with
`packaging/windows/podboost.wxs` for the MSI.

> **Always launch the `.app`** (from Finder or with `open`), not the binary in
> `target/`. macOS grants permissions per app, and a binary started from a
> terminal is treated as part of the terminal.

### Permissions (macOS)

| Permission | When it's asked | Why |
|---|---|---|
| Bluetooth | First launch | Read battery, connect and change noise control |
| Screen & System Audio Recording | When you turn on the equalizer | Capture system audio to equalize it |

Notifications are sent through `osascript`, so macOS lists them under
**Script Editor** in **System Settings › Notifications**. Allow it there if
alerts don't appear.

## Using PodBoost

### Battery and connection

The top card shows the selected headphones with three rings (left, right,
case). Rings are green above 40%, orange at 40% or less and red at or below
your alert threshold. If you have several headphones paired, chips at the top let you pick
which one to show. **Connect** opens the Bluetooth link and makes the AirPods
the audio output as soon as they show up.

### Noise control

Switch between **Off**, **Noise Cancel**, **Transparency** and **Adaptive**.
Adaptive only appears on models that support it (AirPods Pro 2, AirPods Pro 3
and AirPods 4 with ANC).

### Audio output

Choose the output from the menu or tap **Play on <your AirPods>**. The slider
sets the output volume.

### Share Audio

Listen together on two or more outputs at once:

1. Tick the outputs you want in the **Share Audio** card. Paired headphones
   that aren't connected are listed below with a **Connect** button.
2. Tap **Start sharing to N outputs**. PodBoost creates a shared output called
   *PodBoost Share* and makes it the system output.
3. Set each headphone's volume with its own slider. On the Mac the volume keys
   don't control a shared output.
4. Tap **Stop sharing** (or pick another output) to go back to the previous one.

New headphones from any brand need to be paired once in the system's
Bluetooth settings; the card has a shortcut.

### Genre Studio

Expert curves that load into the equalizer with one tap. Each one comes with a
suggested boost and a short tip explaining what it does.

| Metal | Rock | Electronic |
|---|---|---|
| Heavy Metal: classic V, heavy and bright | Classic Rock: warm, analog, '70s | EDM / Festival: huge drops, maximum energy |
| Thrash: tight, fast picking | Hard Rock: big riffs, hard-hitting drums | House: four-on-the-floor groove |
| Death / Djent: low tunings, deep low end | Grunge: raw, gritty and full | Techno: hypnotic, dry kick and sub |
| Doom / Stoner: slow, warm wall of fuzz | Punk: fast, direct, mids in your face | Drum & Bass: fast breaks and reese bass |
| Melodic Metal: solos and vocals up front | Indie / Alternative: airy and detailed | Dubstep / Bass: wobbles and extreme sub-bass |
| | Acoustic: natural guitars and vocals | Trance: wide pads, bright leads |
| | | Synthwave: warm, retro '80s |

### Equalizer & Boost

- Turn it on with the switch; it applies to **all audio on the computer**.
  On Windows it drives Equalizer APO, which applies it to the outputs ticked in
  its Configurator.
- Presets: Flat, Bass Boost, Vocal / Podcast, Treble Boost and Classical, plus
  any Genre Studio curve. Moving a band turns the preset into **Custom**.
- 10 bands: 32, 64, 125, 250, 500 Hz and 1, 2, 4, 8, 16 kHz, ±12 dB each.
  Double-click a band to reset it.
- **Boost** adds up to +12 dB; on macOS and Linux a limiter keeps loud
  passages from distorting.

### Firmware

The card shows the firmware on the buds (and on the case, if different), the
latest version Apple publishes for your model, and a status: **Up to date**,
**Update available** or **Beta firmware**.

macOS installs AirPods firmware by itself, and no app can force it. On Linux
and Windows the card shows the latest version and explains how to update from
an Apple device. When an
update is available, the **Update assistant** walks you through Apple's
conditions:

- [x] AirPods connected to this Mac *(detected)*
- [x] Mac is online *(detected)*
- [ ] AirPods in the case, lid closed, case charging *(you do this)*
- [ ] Mac awake for about 30 minutes *(PodBoost keeps it awake while watching)*

**Start update watch** checks the version every 20 seconds for up to 90
minutes and sends a notification as soon as it changes. PodBoost also tells
you whenever it notices a firmware change at any other time.

### Alerts

Turn low-battery notifications on or off and choose the threshold. Each bud is
announced once per discharge; the alert re-arms after it charges 5% above the
threshold.

## How it works

| Area | Technology |
|---|---|
| UI | [eframe/egui](https://github.com/emilk/egui) with hand-drawn widgets and the SF Pro system font |
| Bluetooth | `IOBluetooth` via [objc2](https://github.com/madsmtm/objc2): public calls for connect/disconnect, private ones for per-bud battery and noise control |
| Cached device data | `system_profiler SPBluetoothDataType -json` (custom names, last known battery, model and firmware) |
| Audio devices | Core Audio through a small hand-written FFI |
| Equalizer | Core Audio process tap → ring buffer → resampler → biquad filters → boost → limiter → [cpal](https://github.com/RustAudio/cpal) output |
| Share Audio | A public multi-output device (stacked aggregate) with drift correction |
| Latest firmware | Apple's support page *About firmware updates for AirPods* |
| Settings | JSON in `~/Library/Application Support/PodBoost/settings.json` |

That table is the Mac. On the other systems:

| Area | Linux | Windows |
|---|---|---|
| Bluetooth | BlueZ over D-Bus ([zbus](https://github.com/dbus2/zbus)) for devices and connect/disconnect; Apple's AAP protocol over an L2CAP socket for per-bud battery and noise control | WinRT for paired devices and the radio; Apple's BLE broadcasts for battery; the Bluetooth audio driver for connect/disconnect |
| Audio devices | PulseAudio API (works on PipeWire too) | WASAPI and the system's default-endpoint interface |
| Equalizer | A virtual sink → its monitor → the same DSP as macOS → the real output | Writes the curve to Equalizer APO's configuration |
| Share Audio | `module-combine-sink` | Loopback capture of one output, played on the others |
| Settings | `~/.config/podboost/settings.json` | `%APPDATA%\PodBoost\settings.json` |

### Equalizer pipeline

```mermaid
flowchart LR
    A[Apps playing audio] --> B[Core Audio process tap<br/>original muted while tapped]
    B --> C[Ring buffer]
    C --> D[Resampler]
    D --> E[10 biquad bands<br/>low shelf · 8 peaks · high shelf]
    E --> F[Boost]
    F --> G[Limiter]
    G --> H[Default output<br/>AirPods or PodBoost Share]
```

PodBoost's own output is excluded from the tap, so there is no feedback loop.
The tap's aggregate device holds only the tap, which keeps the AirPods
microphone off: otherwise Bluetooth would drop to the low-quality call
profile. If PodBoost quits or crashes, macOS unmutes the original audio on its
own.

## Diagnostics

Run these from the project folder after `./build-app.sh`. They print to the
terminal and open no window:

```bash
open -W --stdout /dev/stdout dist/PodBoost.app --args --probe       # headphones, battery, outputs
open -W --stdout /dev/stdout dist/PodBoost.app --args --eq-test     # run the EQ for 4 s, count captured frames
open -W --stdout /dev/stdout dist/PodBoost.app --args --fw-test     # installed vs published firmware
open -W --stdout /dev/stdout dist/PodBoost.app --args --share-test  # create and remove a shared output
```

On Linux and Windows, run the same flags on the program itself, for example
`podboost --probe` (Windows: `podboost.exe --probe` from a terminal).

README screenshots come from a demo mode with fictional devices: it touches no
Bluetooth or audio settings, scrolls to each card, saves a PNG per card and quits:

```bash
open -W -n dist/PodBoost.app --args --screenshots "$PWD/docs/screenshots"
```

Unit tests (firmware versions, Apple's page, the EQ and the AirPods protocols):

```bash
cargo test
```

## Privacy

- Everything runs locally. PodBoost has no accounts, analytics or telemetry.
- Audio is processed in memory and never recorded or stored. On Windows the
  only thing written is the EQ curve in Equalizer APO's configuration.
- The only network request is a download of Apple's public firmware page at
  launch, every 6 hours, or when you tap **Check now**.

## Limitations

- **Private APIs.** Per-bud battery and noise control use undocumented
  `IOBluetooth` methods. Each call is checked first, so a macOS update that
  removes one just hides that feature instead of crashing.
- **Noise mode at launch.** macOS only reports the current mode after it
  changes, so no mode is highlighted until you pick one.
- **Equalizer latency.** About 40 ms: unnoticeable for music, sometimes visible
  as lip-sync drift in video.
- **Firmware.** Updates can't be forced. The latest versions come from Apple's
  support page; if Apple changes the page, the check says it couldn't read it.
  Beats models aren't on that page, so only the installed version is shown.
- **Share Audio.** Bluetooth headphones may be a few milliseconds apart, the
  volume keys don't act on a shared output, and two Bluetooth headphones at
  once can stutter when the Bluetooth link is busy.
- **Signing.** The Mac app is ad-hoc signed and not notarized (see
  [Install](#macos)); the Windows installer isn't signed either, so SmartScreen
  warns once.
- **Linux and Windows are new.** They build and are tested in CI, but their
  Bluetooth parts have been tried on few machines. Please
  [open an issue](https://github.com/1985epma/podboost/issues) if something
  doesn't work.
- **Windows.** Noise control isn't available, battery comes in 10% steps from
  the AirPods' Bluetooth broadcasts (nearby AirPods of the same model can be
  confused), and the equalizer has no limiter, so a large boost can clip.

## Troubleshooting

| Problem | Fix |
|---|---|
| App closes right after launch | Launch the `.app`, not the binary in `target/` |
| Equalizer error about audio capture | Allow PodBoost in **System Settings › Privacy & Security › Screen & System Audio Recording**, then toggle the EQ again |
| Battery shows only the last known level | Connect the AirPods; live levels need an active connection |
| "Couldn't connect" | Open the case near the Mac and try again |
| Firmware says "Couldn't check" | Check the internet connection and tap **Check now** |
| Permissions got stuck | Reset them, then relaunch: `tccutil reset All app.podboost.PodBoost` |
| Linux: "Bluetooth is off" | Check that `bluetooth.service` is running and the adapter is on |
| Windows: equalizer error | Install Equalizer APO and tick your output in its Configurator, then toggle the EQ again |

## Releasing

One command publishes a new version: it bumps the version, runs the tests,
builds and zips the app, commits and tags, creates the GitHub release and
updates the Homebrew tap.

```bash
scripts/release.sh 1.1.0 --dry-run   # everything locally, nothing published
scripts/release.sh 1.1.0             # publish
```

Add `--notes FILE` to put your own text above the generated list of changes.
The script needs a clean `main` branch that isn't behind `origin` and `gh`
logged in with push access to this repository and the tap.

Publishing the release starts `.github/workflows/release.yml`, which builds
the `.deb`, `.rpm`, Flatpak and MSI and attaches them to the same release.

## Project layout

```
podboost/
├── build.rs              # embeds Info.plist (macOS) or the icon (Windows)
├── build-app.sh          # builds and signs dist/PodBoost.app
├── scripts/release.sh    # publishes a new version (GitHub + Homebrew)
├── Info.plist            # bundle ID, minimum macOS, permission prompts
├── .github/workflows/    # CI on all three systems; Linux/Windows packages
├── packaging/            # icons, .desktop/metainfo, Flatpak manifest, MSI (.wxs)
├── docs/screenshots/     # README images (made with --screenshots)
└── src/
    ├── main.rs           # app state, background jobs and the cards
    ├── ui_kit.rs         # theme and widgets (rings, segmented control, tiles…)
    ├── platform.rs       # per-system paths, notifications, opening settings
    ├── bluetooth/        # shared types + macos.rs, linux.rs, windows.rs
    │   ├── aap.rs        #   AirPods protocol over L2CAP (Linux)
    │   └── apple_ble.rs  #   AirPods BLE battery broadcasts (Windows)
    ├── audio/            # outputs, volume, shared output: macos.rs, linux.rs, windows.rs
    ├── eq/               # DSP, presets, Genre Studio + one engine per system
    ├── firmware.rs       # firmware versions, Apple's list, keep-awake helper
    ├── demo.rs           # demo data and the --screenshots tour
    └── settings.rs       # preferences on disk
```

## License

Released under the [MIT License](LICENSE).

---

*AirPods and Beats are trademarks of Apple Inc. PodBoost is an independent
project and is not affiliated with or endorsed by Apple.*
