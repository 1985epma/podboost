# PodBoost

A macOS app, written in Rust, that makes AirPods (and Beats) better on the Mac.

| Feature | How it works |
|---|---|
| Battery (left, right, case) and low-battery alerts | IOBluetooth, live while connected; last known value (`system_profiler`) otherwise |
| One-click connect / disconnect | IOBluetooth; after connecting, the audio output switches to the AirPods |
| Noise control (Off, Noise Cancel, Transparency, Adaptive) | **private** IOBluetooth methods (`listeningMode` / `setListeningMode:`) |
| Audio output and volume | Core Audio |
| Genre Studio: expert EQ presets for Metal, Rock and Electronic | 18 hand-tuned curves, each with a suggested boost and a listening tip |
| 10-band equalizer + up to +12 dB boost | system audio tap (Core Audio, macOS 14.2+) → biquads → limiter → default output |
| Share Audio: the same audio on two or more headphones of any brand | a public multi-output device (Core Audio "stacked" aggregate) with drift correction and per-output volume |
| Firmware: installed vs latest version, update assistant | `system_profiler` (installed), Apple's support page (latest), a checklist and a watch that keeps the Mac awake and notifies when the version changes |

## Build and run

```bash
./build-app.sh          # builds dist/PodBoost.app
open dist/PodBoost.app
```

Always launch it through the `.app` (Finder or `open`). That way macOS asks for
permissions on behalf of PodBoost: **Bluetooth** on first launch and **audio
capture** when you turn on the equalizer.

Diagnostics (no window): `open -W --stdout /dev/stdout dist/PodBoost.app --args --probe`
lists headphones, battery levels and outputs; `--eq-test` runs the EQ for 4 s and
counts the captured frames; `--fw-test` compares installed and published firmware;
`--share-test` creates and removes a shared output without changing the default one.
`cargo test` checks the firmware version comparison and page parsing.

## Limitations

- Noise control uses private Apple APIs: a macOS update may disable it (the app
  detects this and just hides the feature). macOS only reports the current mode
  after it changes, so no mode is highlighted when the app opens until you pick one.
- The equalizer adds about 40 ms of latency, which is unnoticeable for music but
  may be noticeable with video.
- Firmware can't be forced: macOS installs it by itself (private UARP service).
  PodBoost compares versions, guides you through Apple's conditions and watches
  for the update. The latest versions come from Apple's support page; if Apple
  changes that page, the check reports that it couldn't read it.
- Share Audio: Bluetooth headphones may be a few milliseconds apart, the Mac's
  volume keys don't act on a shared output (use the per-output sliders), and
  two Bluetooth headphones at once can stutter if the Bluetooth link is busy.
  Other-brand headphones must be paired in System Settings › Bluetooth first.
- Ad-hoc signature: on another Mac, Gatekeeper asks you to open it with
  right-click › Open.

## Layout

- `src/bluetooth.rs`: AirPods via IOBluetooth (objc2) and `system_profiler`
- `src/coreaudio.rs`: Core Audio FFI: outputs, volume and the system tap
- `src/firmware.rs`: firmware versions, Apple's list and the keep-awake helper
- `src/eq.rs`: DSP (biquads, boost, limiter), genre presets and the tap → output bridge (cpal)
- `src/ui_kit.rs`: theme and widgets (rings, segmented control, toggles, EQ curve, genre tiles)
- `src/main.rs`: the app (eframe/egui)
- `src/settings.rs`: preferences in `~/Library/Application Support/PodBoost/`
