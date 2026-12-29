# Phonon

**Pictures, files, text and voice messages through sound.** From a speaker to a microphone,
or over a radio through a cable: no internet, no pairing, no settings on the receiver. A
faster, more robust digital alternative to analog SSTV, for when there is no other link.

**Made for radios** (walkie-talkies, FM / SSB, PMR, amateur bands) where there is no
internet or mobile network. **No extra hardware needed**: hold the phone to the radio's
speaker and microphone, and the sound carries the data. An audio cable between the device
and the radio makes reception much more reliable and the whole thing easier to use.

[![Release](https://img.shields.io/github/v/release/linux2020l/Phonon?include_prereleases&label=release)](../../releases)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)
![Platforms](https://img.shields.io/badge/platforms-Android%20%7C%20Windows-green)

![The PC app after receiving a picture: the picture, the packet map, the receiver's lamps and the 64QAM constellation](docs/screenshots/pc_receive.png)

<table>
  <tr>
    <td><img src="docs/screenshots/phone_receiving.png" width="260" alt="Receiving: the waterfall shows the near-ultrasound signal, the picture builds up"></td>
    <td><img src="docs/screenshots/phone_received.png" width="260" alt="Received: complete, with the 16QAM constellation and the SNR margin"></td>
    <td><img src="docs/screenshots/phone_transmit.png" width="260" alt="Transmit: recent modems, picture, file, text or voice"></td>
  </tr>
  <tr>
    <td align="center"><sub>Receiving a picture sent at 17-20 kHz (nearly inaudible)</sub></td>
    <td align="center"><sub>Complete: constellation, SNR and margin</sub></td>
    <td align="center"><sub>Transmit: picture, file, text or voice</sub></td>
  </tr>
</table>

> **Beta (v0.7.0, a pre-release): expect bugs.** This is a test version.
> - v0.7.0 has a **new on-air format**: it does not receive v0.6.0 and older, nor they it. Update
>   both sides, or stay on v0.6.0 on both.
> - The interface is **not optimised yet**: on a weaker phone or PC some screens can be slow
>   or stutter.
> - The protocol is specified but **not frozen**: the on-air format may still change, and a
>   newer version may not receive an older one. Use the same version on both sides.
> - Tested live from a laptop speaker to a phone microphone; tests with real radios have not
>   started.
>
> **Before 1.0:** the final interface with performance presets for weak and powerful
> devices, neural picture modems for radios (narrow band), the channel test with a clear
> verdict, tests with real radios, a faster first start of the PC app.
>
> **Please report what goes wrong**: in the app, **Settings -> Report a problem**, or
> [open an issue](../../issues/new/choose). See [Reporting a problem](#reporting-a-problem).

## Highlights

- **Fast.** Up to 137 kbit/s raw (`air-4096qam`); ~53 kbit/s measured live from a laptop
  speaker to a phone. `extreme-16384qam`, for the microphone right at the speaker or a cable, has 207 kbit/s raw
  (new; 166-173 kbit/s of content measured live). A 640x480 picture takes about 7 s on `air-64qam`.
- **Robust.** Own OFDM and FSK modems, LDPC with soft decisions, interleaving and a fountain
  code: any large enough share of the packets rebuilds the picture, lost pieces do not
  matter, and a second transmission completes a partly received one.
- **Nothing to set on the receiver.** The signal repeats a preamble and a protected header,
  so the receiver finds the modem itself and can join in the middle of a transmission.
- **For every distance.** Radio modems for FM / SSB, room modems that survive echoes, dense
  modems for close range, and near-ultrasound modems that are almost silent.
- **More than pictures.** A small video without sound that plays while it arrives (new), any file, text, voice messages (Opus), signatures with a callsign
  (Ed25519, allowed on amateur bands) and optional encryption (not for amateur bands).
- **Two-way link (experimental, v0.7.0).** Two phones or PCs call each other and chat through sound
  or near-ultrasound: texts, pictures, files; receipts, lost pieces sent again, and the speed
  chosen by what the partner hears ([LINK.md](docs/LINK.md)). Not encrypted, no proof of who the
  partner is, not tried by radio yet.
- **Classic SSTV built in.** 40 modes to send; received automatically when no Phonon signal
  is found, the mode read from the VIS code or, when that was missed, from the line sync
  pulses. Beside MMSSTV on a WebSDR (HARDWARE_TESTS run 21) it never picked a wrong mode
  where MMSSTV did several times, and it held sync on a clean path where MMSSTV and Black Cat
  SSTV slanted; weak HF pictures are still MMSSTV's strength (work in progress).
- **See the channel.** Live waterfall, constellation, SNR with the margin the modem needs,
  a packet map coloured by how hard the error correction had to work, and a channel test
  that tells you which modems your path can carry.
- **One app on the phone and the PC**, English and Ukrainian, free software (Apache-2.0).

![Transmit on the PC: the picture as the receiver will see it, the modem list with rates and airtimes, picture options](docs/screenshots/pc_transmit.png)

## Modems

| group | modems | raw rate | for |
|---|---|---|---|
| radio / distance | `fsk4`, `narrow-bpsk` / `qpsk` / `16qam` | 0.5 - 5.5 kbit/s | FM / SSB radios, noise, a phone far away |
| room | `room-bpsk` / `qpsk` / `16qam` | 2.5 - 10 kbit/s | speaker -> microphone across a room with echoes |
| air | `air-bpsk` ... `air-4096qam` | 12 - 137 kbit/s | the phone next to the speaker |
| extreme (experimental) | `extreme-4096qam`, `extreme-16384qam` | 194, 207 kbit/s | the microphone at the speaker or a cable, nothing moving; 800 kB in 37 s live, a picture of 13 kB in 0.95 s (simulated) |
| ultra | `ultra-bpsk` ... `ultra-256qam` | 1.6 - 13 kbit/s | 17.4 - 20.4 kHz, nearly inaudible, short range |

Plus an analog picture mode that degrades gracefully like SSTV, and experimental neural
picture modes. All modems with their ids: [PROTOCOL.md 6.5](docs/PROTOCOL.md).

## Install

Download from [Releases](../../releases), or on Android get updates automatically with
Obtainium (it installs straight from this repository's releases):

[<img src="https://raw.githubusercontent.com/ImranR98/Obtainium/main/assets/graphics/badge_obtainium.png" alt="Get it on Obtainium" height="54">](https://apps.obtainium.imranr.dev/redirect?r=obtainium://add/https://github.com/linux2020l/Phonon)

- **Windows**: `Phonon-<version>.msi`. It installs for the current user (no administrator
  rights). The installer is not code-signed, so Windows SmartScreen may say "Windows protected
  your PC": choose **More info -> Run anyway**. Uninstall from Settings -> Apps; your received
  files and settings stay.
- **Android**: `Phonon-<version>.apk`. Allow installing apps from your browser or file manager
  when Android asks; Play Protect may warn about an unknown developer: **Install anyway**.
  Updates install over the previous release.

Each release lists the SHA-256 of its files (`Get-FileHash -Algorithm SHA256 <file>` on
Windows).

### System requirements

| | needs | measured |
|---|---|---|
| Windows | 10 or 11, 64-bit (x64); tested on 11 | ~200 MB on disk; ~330 MB of memory at rest; the receiver used about 1/8 of one core (Ryzen 7 250) on a 9-minute live recording |
| Android | 7.0 or newer, 64-bit ARM (arm64-v8a) | tested on a Galaxy S23+; weaker phones not measured yet |

A microphone and a speaker (or a radio connected through a cable). The neural picture modes
are heavier than the others.

## Reporting a problem

Every report helps the beta. The easiest way is from the app:

1. **Settings -> Report a problem** (at the bottom). The app shows the diagnostics it is about
   to send: version, system, device model, audio settings and its last ~200 events. No
   pictures, messages, keys, folder names or callsign.
2. Pick **Something is wrong in the app** or **A transmission did not come through**: the
   diagnostics are copied and the matching GitHub form opens (a GitHub account is needed).
   Paste them into the form's *Diagnostics* field.
3. For a reception problem, **a recording** helps most: turn on *Settings -> Save the audio
   heard*, receive again, then **Share the last recording** (it makes a zip; GitHub takes
   files up to 25 MB). A recording is what the microphone heard: listen to it first if
   voices could be in it.

If the app crashed, it offers the same report at its next start. Questions and results are
welcome in [Discussions](../../discussions).

## How it works

```
TX: content -> codec (WebP / file / Opus) -> packets (CRC, ids) -> fountain code
    -> LDPC + interleaving -> modem (own OFDM / FSK) -> audio
RX: the same in reverse, with no settings: everything it needs is in the segment headers
```

The Rust core is the reference implementation of the whole protocol; both apps run on it
with one shared Compose Multiplatform UI. Python is the lab: channel simulator, sweeps,
experiments and comparison tests.

Phonon is the program. Under it, AFT (Acoustic Fountain Transport: objects, fountain code,
packets, FEC) is shared by every digital mode, and each modem belongs to a PHY profile:
ADP-1 (dense, `air-*`), AHP-1 (hardened, `fsk4`, `narrow-*`, `room-*`), AQP-1 (quiet,
`ultra-*`), AAP-1 (analog and neural), AXP-1 (reserved: cable / line-in). The profile is
not sent on air; the modem id implies it ([PROTOCOL.md 2](docs/PROTOCOL.md)).

## Build from source

Windows:

- **PC app**: install Rust (rustup) and JDK 17, then from `apps/`:
  `.\gradlew.bat :desktop:run` (builds the core and starts the app).
- **Android app**: additionally the Android SDK + NDK, the Android Rust targets and
  `cargo-ndk`; from `apps/`: `.\gradlew.bat assembleDebug`, then install
  `app/build/outputs/apk/debug/app-debug.apk` (it installs as "Phonon dev", beside a release).
- **Command line (Python)**: a venv with `python/requirements.txt`, the core's module
  (`maturin develop`, [docs/COMMANDS.md](docs/COMMANDS.md) 1) and `pip install -e .` from
  `python/`; then, from `python/`:

  ```powershell
  python tools/encode.py ../samples/test_card.png ../out/test.wav   # picture -> WAV
  python tools/decode.py ../out/test.wav ../out/test_rx.png         # WAV -> picture (exit 0 = CRC OK)
  ```

Every other command (tests, channel simulator, hardware tests, experiments):
[docs/COMMANDS.md](docs/COMMANDS.md).

## Repository

```
core/      the Rust core: the whole protocol (reference implementation), C ABI, JNI, Python module
apps/      the apps: shared Compose UI, Android shell, PC (desktop) shell, neural models
python/    experiments, channel simulator, test and lab tools
docs/      specification, decisions, research log, roadmap, rules, commands
samples/   synthetic test pictures
```

## Documentation

- [PROTOCOL.md](docs/PROTOCOL.md): the specification, bit by bit, with test vectors.
- [LINK.md](docs/LINK.md): the two-way link (experimental): a session step by step, its frames and times.
- [DECISIONS.md](docs/DECISIONS.md): why it is built this way, and what was rejected.
- [DESIGN.md](docs/DESIGN.md): the research log with every measurement.
- [ROADMAP.md](docs/ROADMAP.md): what comes next.
- [VERSIONS.md](docs/VERSIONS.md): transmitter and receiver versions (TX-n / RX-n).
- [COMMANDS.md](docs/COMMANDS.md): how to build, run and test.

## Help wanted

Phonon is built for people who need a link when nothing else works, and it gets better with
every person who tries it on their own gear. Most wanted now:

- **Tests with radios**: walkie-talkies, FM, SSB, PMR446: which modem got through, at what
  distance, through the air or a cable.
- **Other phones and PCs**: especially weaker ones (speed, stutter, crashes).
- **Ideas** from radio amateurs and people who work off-grid: what would you send, and how?
- **Code**: see [CONTRIBUTING.md](CONTRIBUTING.md).

Share results and ideas in [Discussions](../../discussions); problems go to
[issues](../../issues/new/choose).

## Legal note

Before transmitting on air, check the data-transmission rules for your band, radio and
country (amateur, PMR446, LPD, ...). Encryption is not allowed on amateur bands: there the
protocol stays open and documented, and no compression may hide the meaning of the data.
Acoustic and cable tests do not transmit over the air.

## License

Phonon is free software under the Apache License 2.0. See
[LICENSE](LICENSE). Versions up to v0.3.1-beta were released under GPL-3.0-or-later.

Copyright (C) 2026 Rey.N.

In short: use, change and share Phonon anywhere, also inside a closed or commercial
program; keep the license and the copyright notice, and mark the files you changed.
Improvements sent back as pull requests are very welcome. The protocol itself ([docs/PROTOCOL.md](docs/PROTOCOL.md)) may be implemented by anyone. The
components Phonon is built with keep their own (permissive) licenses: MIT, Apache-2.0, BSD,
zlib and SIL OFL.
