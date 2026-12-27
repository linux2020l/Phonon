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
| [docs/LINK.md](docs/LINK.md) | changing the two-way link: its frames, times, choice of speed; its own version LINK-x.y |
| [docs/DECISIONS.md](docs/DECISIONS.md) | before changing what a decision covers: why, what was rejected, cost, evidence |
| [docs/RULES.md](docs/RULES.md) | before changing the core, the apps or the tools: never-list, change checklist with times, how work is done, UI rules |
| [docs/COMMANDS.md](docs/COMMANDS.md) | to run anything: setup, tests, regressions, apps, CLI, simulator, hardware, experiments |
| [docs/VERSIONS.md](docs/VERSIONS.md) | a change of the sent audio (TX_VERSION) or of what the receiver decodes (RX_VERSION, with `stream_regress compare`); `checkpoint-*` tags of live successes; current baselines |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | where the code is, the layers, threads and who owns what, before crossing a layer |
| [docs/ROADMAP.md](docs/ROADMAP.md) | what is next, what was rejected |
| [docs/IDEAS.md](docs/IDEAS.md) | possible uses the project was not designed for (IoT control, a microcontroller port): not plans |
| [docs/DESIGN.md](docs/DESIGN.md) | the research log with every measurement (index, then M / T / O / E entries) |
| [docs/HARDWARE_TESTS.md](docs/HARDWARE_TESTS.md) | live tests: procedure and results |
| `notes/` (local, not in git; may be absent) | the author's research notes; a ROADMAP item citing a code (U1, S4, ...) has its details in `notes/related-projects.md` |

DESIGN.md, DECISIONS.md, ROADMAP.md and PROTOCOL.md are long (85-400 KB): find the entry by grep (its id, e.g.
`E32`, `C9`) and read only that part.

A change to anything normative updates PROTOCOL.md, its test vector and DECISIONS.md in
the same commit.

## 3. How to work

**Personal setup** (who you are, chat language, git habits, your machine) goes in
`CLAUDE.local.md`: ignored by git, loaded beside this file. Template:
`CLAUDE.local.example.md`. The maintainer's name in the project is **"Rey.N"**.

- **Never** put personal data (real name, email, callsign, location, a user path) into the
  project.
- Code, comments, docs, commit messages and issues in **English**; the UI in English and
  Ukrainian.
- **Design first** for anything beyond a small fix: problem with numbers, concrete change,
  cost, how it is checked; code after it is agreed. No silent scope growth.
- **Say how to run and verify** what you wrote (exact commands, expected result), and how
  long a long command takes (COMMANDS.md and RULES 2 list times).
- **Testing**: while working, run the tests of what changed; the full `verify` once, before
  the commit. A change of the receiver or the transmitter is compared with the baseline:
  the recordings catch what the unit tests do not.
- Comment the *why* of non-obvious code; simplest working approach first.
- **Git**: never commit `out/`, recordings or anything personal.
- **License** Apache-2.0 (DECISIONS A11): a new dependency must be permissive (MIT, Apache-2.0,
  BSD, zlib, OFL: yes; GPL, AGPL, proprietary: no; LGPL / MPL only as a separate library)
  and goes into the app's open-source list.

## 4. Never (RULES.md 1)

- hold a whole transmission or recording in memory, or raw audio as f64;
- recompute everything for every new piece;
- do long work under a shared lock, on the UI thread or on the microphone thread;
- leave a queue unbounded, start a thread per event, or leave a resource open;
- trust a size read from the air before its cap;
- swallow an error;
- change the on-air format without PROTOCOL.md + vector + DECISIONS;
- fix a test to match the code;
- let a test touch the user's files, clipboard, speaker or microphone.

## 5. Environment

- Windows, PowerShell (the commands assume it). Python venv **outside the repository**
  (`$py`, setup in COMMANDS.md 1; never a `.venv` in the project); a separate ML venv with
  PyTorch for the neural experiments: the protocol library must not depend on torch. GPU
  training makes fan noise: never during an audio test.
- Keep `CARGO_TARGET_DIR` and venvs out of a synced folder (OneDrive, Dropbox). JDK 17,
  Android SDK + NDK for the phone app.
- **Pinned versions** (on purpose): AGP 8.13.2, Kotlin 2.2.21, Compose BOM 2025.10.01,
  Compose Multiplatform 1.9.3. BOM 2026.x needs AGP 9.1 + compileSdk 37: no upgrade
  without moving to AGP 9.
- Rules that load by themselves with the files they are about (`.claude/rules/`): `memory` (core and apps).
- Project skills (`.claude/skills/`): `verify` (the RULES 2 checks a change needs, one
  table), `ship-step` (commit the project's way; push only when asked), `pc-app` (rebuild + install the PC
  app), `apk` (started by hand, needs a phone: build, install, pull recordings). A hook
  (`.claude/hooks/precommit_check.py`) blocks a `git commit` with CRLF files or `out/`.

Most used (full list: [docs/COMMANDS.md](docs/COMMANDS.md)):

```powershell
cargo test --release -p phonon-core                         # (core/) ~1 min
cargo run --release -p phonon-core --example stream_regress -- run ../out/regress/NAME.json   # (core/) 5-8 min alone, ~15 beside other work
cargo run --release -p phonon-core --example stream_regress -- compare A.json B.json
cargo run --release -p phonon-core --example margin -- quick ../out/regress/margin_NAME.json      # (core/) sensitivity of every modem, ~45 s; then `margin -- compare A B`
.\gradlew.bat :shared:desktopTest                           # (apps/) Kotlin + UI, ~5 min
.\gradlew.bat :desktop:createDistributable -Pdev; & $py ../python/tools/make_shortcut.py --dev   # (apps/) rebuild + install "Phonon dev"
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
  `None` in its place.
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
