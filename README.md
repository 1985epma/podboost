# PodBoost

**A native macOS companion app for AirPods, written in Rust.**

PodBoost puts everything you want from your AirPods on the Mac in one window:
per-bud battery levels with low-battery alerts, one-click connect, noise
control, a system-wide equalizer with expert genre presets, audio sharing
across headphones of any brand, and firmware checks with an update assistant.

![Platform](https://img.shields.io/badge/platform-macOS%2014.2%2B-black)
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
| 🔔 | **Low-battery alerts** | macOS notification when any bud drops below your threshold (5–50%) |
| 🔗 | **Quick connect** | Connect or disconnect with one click; audio switches to the AirPods automatically |
| 🎧 | **Noise control** | Off, Noise Cancellation, Transparency and Adaptive (on supported models) |
| 🔊 | **Audio output** | Pick any output and set its volume without opening System Settings |
| 👥 | **Share Audio** | Play the same audio on two or more headphones: AirPods, Beats or any other brand |
| 🎸 | **Genre Studio** | 18 expert-tuned EQ curves for Metal, Rock and Electronic, each with a listening tip |
| 🎚️ | **Equalizer & Boost** | 10-band system-wide EQ (±12 dB) plus up to +12 dB of boost with a limiter |
| ⬆️ | **Firmware** | Installed vs latest version from Apple, plus an update assistant that tells you when it lands |

## Requirements

- macOS **14.2 Sonoma** or later (the equalizer uses the Core Audio process tap
  introduced in 14.2)
- AirPods or Beats paired with the Mac; Share Audio works with any Bluetooth
  or wired output
- To build: [Rust](https://rustup.rs) (edition 2024) and the Xcode Command Line
  Tools (`xcode-select --install`)

## Install

With [Homebrew](https://brew.sh):

```bash
brew tap 1985epma/podboost
brew trust 1985epma/podboost
brew install --cask podboost
```

Or download `PodBoost-<version>.zip` from the
[latest release](https://github.com/1985epma/podboost/releases/latest), unzip it
and move `PodBoost.app` to `/Applications`.

**First launch:** PodBoost isn't notarized by Apple, so macOS blocks the first
open. Go to **System Settings › Privacy & Security** and click **Open Anyway**.
Prebuilt releases are for Apple Silicon; on Intel Macs, build from source.

## Build and run

```bash
git clone https://github.com/1985epma/podboost.git
cd podboost
./build-app.sh            # builds dist/PodBoost.app (release, ad-hoc signed)
open dist/PodBoost.app
```

To keep it around, drag `dist/PodBoost.app` into `/Applications`.

> **Always launch the `.app`** (from Finder or with `open`), not the binary in
> `target/`. macOS grants permissions per app, and a binary started from a
> terminal is treated as part of the terminal.

### Permissions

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
3. Set each headphone's volume with its own slider. The Mac's volume keys don't
   control a shared output.
4. Tap **Stop sharing** (or pick another output) to go back to the previous one.

New headphones from any brand need to be paired once in
**System Settings › Bluetooth**; the card has a shortcut.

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

- Turn it on with the switch; it applies to **all audio on the Mac**.
- Presets: Flat, Bass Boost, Vocal / Podcast, Treble Boost and Classical, plus
  any Genre Studio curve. Moving a band turns the preset into **Custom**.
- 10 bands: 32, 64, 125, 250, 500 Hz and 1, 2, 4, 8, 16 kHz, ±12 dB each.
  Double-click a band to reset it.
- **Boost** adds up to +12 dB; a limiter keeps loud passages from distorting.

### Firmware

The card shows the firmware on the buds (and on the case, if different), the
latest version Apple publishes for your model, and a status: **Up to date**,
**Update available** or **Beta firmware**.

macOS installs AirPods firmware by itself, and no app can force it. When an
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

README screenshots come from a demo mode with fictional devices: it touches no
Bluetooth or audio settings, scrolls to each card, saves a PNG per card and quits:

```bash
open -W -n dist/PodBoost.app --args --screenshots "$PWD/docs/screenshots"
```

Unit tests (firmware version comparison and Apple page parsing):

```bash
cargo test
```

## Privacy

- Everything runs locally. PodBoost has no accounts, analytics or telemetry.
- Audio is processed in memory and never recorded or stored.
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
- **Signing.** The app is ad-hoc signed. On another Mac, Gatekeeper asks you to
  open it with right-click › Open.

## Troubleshooting

| Problem | Fix |
|---|---|
| App closes right after launch | Launch the `.app`, not the binary in `target/` |
| Equalizer error about audio capture | Allow PodBoost in **System Settings › Privacy & Security › Screen & System Audio Recording**, then toggle the EQ again |
| Battery shows only the last known level | Connect the AirPods; live levels need an active connection |
| "Couldn't connect" | Open the case near the Mac and try again |
| Firmware says "Couldn't check" | Check the internet connection and tap **Check now** |
| Permissions got stuck | Reset them, then relaunch: `tccutil reset All app.podboost.PodBoost` |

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

## Project layout

```
podboost/
├── build.rs            # embeds Info.plist into the binary
├── build-app.sh        # builds and signs dist/PodBoost.app
├── scripts/release.sh  # publishes a new version (GitHub + Homebrew)
├── Info.plist          # bundle ID, minimum macOS, permission prompts
├── docs/screenshots/   # README images (made with --screenshots)
└── src/
    ├── main.rs         # app state, background jobs and the cards
    ├── ui_kit.rs       # theme and widgets (rings, segmented control, tiles…)
    ├── bluetooth.rs    # AirPods and paired audio devices via IOBluetooth
    ├── coreaudio.rs    # outputs, volume, process tap, multi-output device
    ├── eq.rs           # DSP, presets, Genre Studio and the tap → output bridge
    ├── firmware.rs     # firmware versions, Apple's list, keep-awake helper
    ├── demo.rs         # demo data and the --screenshots tour
    └── settings.rs     # preferences on disk
```

## License

Released under the [MIT License](LICENSE).

---

*AirPods and Beats are trademarks of Apple Inc. PodBoost is an independent
project and is not affiliated with or endorsed by Apple.*
