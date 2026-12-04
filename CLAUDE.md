# CLAUDE.md

Loaded in every session: kept short. Details live in `docs/` (table below).

## 1. Project

**Phonon**: a digital protocol for sending pictures, files, text and voice messages over an
audio channel (speaker -> microphone, or a radio through a cable): a faster, more robust
alternative to analog SSTV, for when there is no internet.

State (2026-12): the protocol is specified (`docs/PROTOCOL.md`, **not frozen**: format
changes are welcome, no backward compatibility until the author says "frozen"). The Rust
core (`core/`) is the reference implementation (DECISIONS H1); the Android app and the PC
app run on it with one shared Compose UI (`apps/`). Python (`python/`) is for
experiments, tools and comparison tests. Goal of the 1.0 release: an ordinary installable
app on the phone and the PC. Tests so far: WAV, simulator, acoustic; two real radios next.

Pipeline (TX): content -> codec (WebP / file / Opus) -> packets (CRC, ids) -> fountain
code -> LDPC + interleaving -> modem (own OFDM / FSK) -> audio. RX is the reverse, with no
settings: everything it needs is in the segment headers.

## 2. Where to read

| doc | read it when |
|---|---|
| [docs/PROTOCOL.md](docs/PROTOCOL.md) | changing anything on air; bit by bit, normative vs transmitter policy vs receiver behaviour, test vectors, known gaps |
| [docs/DECISIONS.md](docs/DECISIONS.md) | before changing what a decision covers: why, what was rejected, cost, evidence |
| [docs/RULES.md](docs/RULES.md) | before changing the core, the apps or the tools: never-list, change checklist with times, how work is done, UI rules |
| [docs/COMMANDS.md](docs/COMMANDS.md) | to run anything: setup, tests, regressions, apps, CLI, simulator, hardware, experiments |
| [docs/VERSIONS.md](docs/VERSIONS.md) | a change of the sent audio (TX_VERSION) or of what the receiver decodes (RX_VERSION, with `stream_regress compare`); `checkpoint-*` tags of live successes; current baselines |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | where the code is, the layers, threads and who owns what, before crossing a layer |
| [docs/ROADMAP.md](docs/ROADMAP.md) | what is next, what was rejected |
| [docs/DESIGN.md](docs/DESIGN.md) | the research log with every measurement (index, then M / T / O / E entries) |
| [docs/HARDWARE_TESTS.md](docs/HARDWARE_TESTS.md) | live tests: procedure and results |

A change to anything normative updates PROTOCOL.md, its test vector and DECISIONS.md in
the same commit.

## 3. The author and how to work

- Author name in the project: **"Rey.N"** (git commits: `Reyni` + GitHub noreply email).
  **Never** put personal data (real name, email, callsign, location) into the project.
- Strong in electronics, embedded, DSP-adjacent hardware (STM32, CAN, RTOS, power):
  **no introductory explanations of electronics or signals.**
- **Beginner in programming**: explain code and design decisions, especially software
  idioms; comment the *why* of non-obvious code; simplest working approach first, then one
  step at a time.
- **Always say how to run and verify** what you wrote: exact commands, expected result.
- **Before a long command**, say how long it takes (COMMANDS.md and RULES 2 list times;
  `sweep.py` prints its own plan).
- **Language**: chat in **Ukrainian**; code, comments, docs, commit messages in **English**.
- **Design first**: problem with numbers, concrete change, cost, how it is checked; code
  only after the author's "yes", also for planned steps. No silent scope growth.
- **Git**: at the end of each self-contained step, commit and push to `origin main` without
  asking. Never commit `out/` or anything personal.
- **License** GPL-3.0-or-later: a new dependency must be compatible (MIT, Apache-2.0, BSD,
  zlib, OFL, LGPL: yes; GPL-2.0-only, proprietary: no) and goes into the app's open-source list.

## 4. Never (RULES.md 1)

- hold a whole transmission or recording in memory, or raw audio as f64;
- recompute everything for every new piece;
- do long work under a shared lock, on the UI thread or on the microphone thread;
- leave a queue unbounded, start a thread per event, or leave a resource open;
- trust a size read from the air before its cap;
- swallow an error;
- change the on-air format without PROTOCOL.md + vector + DECISIONS;
- fix a test to match the code;
- let a test touch the author's files, clipboard, speaker or microphone.

## 5. Environment

- Windows, PowerShell. Python venv **outside OneDrive**: `$py =
  "$env:USERPROFILE\.venvs\imgsound\Scripts\python.exe"` (never a `.venv` in the
  project); ML venv `imgsound-ml` (PyTorch + CUDA 12.8, RTX 5060); the protocol library
  must not depend on torch. GPU training makes fan noise: never during an audio test.
- `CARGO_TARGET_DIR` is set outside OneDrive. JDK 17, Android SDK in
  `%LOCALAPPDATA%\Android\Sdk`.
- **Pinned versions** (on purpose): AGP 8.13.2, Kotlin 2.2.21, Compose BOM 2025.10.01,
  Compose Multiplatform 1.9.3. BOM 2026.x needs AGP 9.1 + compileSdk 37: no upgrade
  without moving to AGP 9.
- Build the APK only when the author asks.
- Project skills (`.claude/skills/`): `verify` (the RULES 2 checks a change needs, one
  table), `ship-step` (commit + push the project's way), `pc-app` (rebuild + install the PC
  app), `apk` (the author starts it: build, install on the phone, pull recordings). A hook
  (`.claude/hooks/precommit_check.py`) blocks a `git commit` with CRLF files or `out/`.

Most used (full list: [docs/COMMANDS.md](docs/COMMANDS.md)):

```powershell
cargo test --release -p phonon-core                         # (core/) ~1 min
cargo run --release -p phonon-core --example stream_regress -- run ../out/regress/NAME.json   # (core/) ~4 min
cargo run --release -p phonon-core --example stream_regress -- compare A.json B.json
.\gradlew.bat :shared:desktopTest                           # (apps/) Kotlin + UI, ~1.5 min
.\gradlew.bat :desktop:createDistributable; & $py ../python/tools/make_shortcut.py   # (apps/) rebuild + install the PC app
& $py -m pytest                                             # (python/) ~2 min
& $py tools/encode.py ../samples/test_card.png ../out/test.wav    # (python/) picture -> WAV
& $py tools/decode.py ../out/test.wav ../out/test_rx.png          # WAV -> picture, exit 0 = CRC OK
```

## 6. Conventions that are easy to get wrong

- Audio 48 kHz mono. SNR is always quoted in a **3 kHz** bandwidth and with its reference:
  `average` (default, favours OFDM by its PAPR) or `peak` (what a peak-limited radio
  sees). Simulations include a clock error (`--ppm 30`); real devices always have one.
- Bandwidth is a configurable **profile**, never a hard-coded constant.
- Modem ids are on air: **append only** to `header.MODEM_IDS`; a retired modem leaves
  `None` in its place. Use `modem.split_band(name)[0]` for rules by modem (a name may end
  in `@LO-HI`).
- Anything a port must reproduce bit-exactly is specified in the module docstring and
  locked by a test vector. **Vectors are computed by running code**, never typed by hand.
- A new modem or FEC is compared with `sweep.py` against the previous one. The ideal-channel
  BER must match theory; if not, the measurement is wrong, not the theory.
- Deterministic: fixed seeds in the simulator, round-trip tests (encode -> channel ->
  decode -> compare).
- The modem is our own (the project's novelty); codecs (WebP, Opus) and crypto are
  well-tested libraries.
- A problem found on the PC is checked on the phone and the other way round (RULES 3).

## 7. Legal

Before **any on-air test**, check the data-transmission rules for that band and radio. In
Ukraine, martial-law restrictions apply. Encryption is not allowed on amateur bands.
Acoustic and cable tests do not transmit over the air.
