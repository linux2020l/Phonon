# Phonon

Phonon sends pictures, files, text and voice messages through sound: from a speaker to a
microphone, or over a radio through a cable. It works without internet, one way (the receiver
never answers), and is meant as a faster, more robust alternative to analog SSTV.

## Status

**Beta (v0.3.0).** The protocol is specified but **not frozen**: the on-air format may still
change, and a newer version may not receive an older one. There are apps for Android and
Windows; they share one core (Rust) and one UI (Compose Multiplatform). Tested live from a
laptop speaker to a phone microphone; tests with real radios have not started.

## What it does

- **Three groups of modems** (own OFDM and FSK modems, LDPC with soft decisions):

  | group | modems | raw rate | for |
  |---|---|---|---|
  | radio / distance | `fsk4`, `narrow-bpsk` / `qpsk` / `16qam` | 0.5 - 5.5 kbit/s | FM / SSB radios, noise, a phone far away |
  | room | `room-bpsk` / `qpsk` / `16qam` | 2.5 - 10 kbit/s | speaker -> microphone across a room with echoes |
  | air | `air-bpsk` ... `air-4096qam` | 12 - 141 kbit/s | the phone next to the speaker; ~53 kbit/s measured live (`air-1024qam`) |

  Plus `ultra-*` (near ultrasound, 17.4-20.4 kHz, nearly inaudible), an analog picture mode
  that degrades gracefully like SSTV, and experimental neural picture modes. All modems
  with their ids: [PROTOCOL.md 6.5](docs/PROTOCOL.md).
- **No settings on the receiver**: the signal repeats a preamble and a protected header
  every 30 s, so the receiver finds the modem and the settings itself, can join in the
  middle of a transmission and survives lost pieces.
- **Fountain code**: any large enough share of the packets is enough. A second, later
  transmission of the same picture completes a partly received one; "Send more" sends only
  new repair packets.
- **Content**: pictures (whole, tiles, or a robust preview first), any file, text, voice
  messages (Opus 6 kbit/s), signatures with a callsign (Ed25519, allowed on amateur bands),
  optional encryption (NOT allowed on amateur bands).
- **Classic SSTV** too: 40 modes to send, and received automatically when no Phonon signal
  is found.

## Names

Phonon is the program. Under it, AFT (Acoustic Fountain Transport: objects, fountain code,
packets, FEC) is shared by every digital mode, and each modem belongs to a PHY profile:

| profile | stands for | modems |
|---|---|---|
| ADP-1 | Acoustic Dense Protocol | `air-*` |
| AHP-1 | Acoustic Hardened Protocol | `fsk4`, `narrow-*`, `room-*` |
| AQP-1 | Acoustic Quiet Protocol | `ultra-*` |
| AAP-1 | Acoustic Analog Protocol | `air-analog`, neural (no AFT) |
| AXP-1 | Acoustic eXtreme Protocol | reserved: cable / line-in |

The profile is not sent on air; the modem id implies it ([PROTOCOL.md 2](docs/PROTOCOL.md)).
Transmitter and receiver versions (TX-n / RX-n): [VERSIONS.md](docs/VERSIONS.md).

## Install

Download from [Releases](../../releases):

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
apps/   the apps: shared Compose UI, Android shell, PC (desktop) shell, neural models
python/    the Python version of the protocol: experiments, simulator, test and lab tools
docs/      specification, decisions, research log, roadmap, rules, commands
samples/   synthetic test pictures
```

## Documentation

- [PROTOCOL.md](docs/PROTOCOL.md): the specification, bit by bit, with test vectors.
- [DECISIONS.md](docs/DECISIONS.md): why it is built this way, and what was rejected.
- [DESIGN.md](docs/DESIGN.md): the research log with every measurement.
- [ROADMAP.md](docs/ROADMAP.md): what comes next.
- [COMMANDS.md](docs/COMMANDS.md): how to build, run and test.

## Legal note

Before transmitting on air, check the data-transmission rules for your band, radio and
country (amateur, PMR446, LPD, ...). Encryption is not allowed on amateur bands: there the
protocol stays open and documented, and no compression may hide the meaning of the data.
Acoustic and cable tests do not transmit over the air.

## License

Phonon is free software: you can redistribute it and/or modify it under the terms of the
GNU General Public License as published by the Free Software Foundation, either version 3
of the License, or (at your option) any later version. See [LICENSE](LICENSE).

Copyright (C) 2026 Rey.N.

Anyone who distributes a modified Phonon must publish its source under the same license.
The components Phonon is built with keep their own (permissive) licenses: MIT, Apache-2.0,
BSD, zlib and SIL OFL; all are compatible with the GPL-3.0.
