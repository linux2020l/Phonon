# Commands

Every command of the project in one place. Read this when you need to run something;
[RULES.md](RULES.md) section 2 says which checks a change needs and what "pass" means.
Times are on the author's PC (16 threads, RTX 5060). Say the time before a long run.

Shorthands used below (PowerShell):

```powershell
$py = "$env:USERPROFILE\.venvs\imgsound\Scripts\python.exe"      # main venv (outside OneDrive)
$ml = "$env:USERPROFILE\.venvs\imgsound-ml\Scripts\python.exe"   # PyTorch + CUDA venv (E27 only)
```

Where to run: `python/` for `$py` scripts, `core/` for `cargo`, `apps/` for `gradlew.bat`.
Paths in the examples are relative to that folder. Python: `tools/` = the CLI and the
hardware tools, `lab/` = sweeps, simulator, comparisons, `lab/experiments/`.

## 1. Setup (once)

| what | command |
|---|---|
| main venv | `py -3.12 -m venv $env:USERPROFILE\.venvs\imgsound` then `& $py -m pip install -r requirements.txt` |
| audio devices (only `abtest.py`) | `& $py -m pip install sounddevice` |
| encryption | `& $py -m pip install pynacl==1.5.0` |
| picture codecs lab (only `lab/codec_loss.py`: JPEG 2000, JPEG XL) | `& $py -m pip install imagecodecs` |
| SSTV comparison | `& $py -m pip install sstv` (only `compare.py`) |
| ggwave comparison | `& $py -m pip install ggwave` (only `lab/bench_ggwave.py`; compiles with MSVC) |
| ML venv | new venv `imgsound-ml`, `pip install torch --index-url https://download.pytorch.org/whl/cu128`, then `requirements.txt`, then the core's module into it (its training channel takes the OFDM grid from the core: from `core/`, `$env:VIRTUAL_ENV = "$env:USERPROFILE\.venvs\imgsound-ml"; & "$env:USERPROFILE\.venvs\imgsound\Scripts\maturin.exe" develop --release -m phonon-py/Cargo.toml`); DIV2K photos in `%USERPROFILE%\datasets\div2k` |
| core into the main venv | `& "$env:USERPROFILE\.venvs\imgsound\Scripts\maturin.exe" develop --release -m phonon-py/Cargo.toml` (from `core/`, `VIRTUAL_ENV` set) |
| the `phonon` package into a venv (`tools/`, `lab/` import it) | from `python/`: `& $py -m pip install -e .` (editable: an edit needs no reinstall); the ML venv too: `& $ml -m pip install -e .` |
| dav1d for the core (AV1 pictures, DECISIONS E8; needs git, the MSVC Build Tools, the NDK) | `& $py core/third_party/dav1d/build.py` (PC + both Android ABIs into `%CARGO_TARGET_DIR%\dav1d`, ~1 min; the core's build stops with this command when they are missing) |
| nasm for the core (rav1e's x86_64 assembly, DECISIONS E10; the PC and the Android x86_64 ABI) | `winget install --id NASM.NASM -e`, then add `%LOCALAPPDATA%\bin\NASM` to the user PATH (the installer does not); without it the core's build stops in `rav1e` |
| codec2 (comparison) | `libcodec2.dll` in `%USERPROFILE%\.venvs\codec2` (from the FreeDATA wheel, see `bench_codec2.py`); auto mode blocks loading it, the author runs it with `!` |

`CARGO_TARGET_DIR` (user environment) is outside OneDrive.

## 2. Tests

| what | command | time |
|---|---|---|
| Python, all | `& $py -m pytest` | ~2 min |
| core vs generated tables, libsodium, Pillow | `& $py -m pytest tests/test_core_checks.py` (rebuild `phonon_core` first) | ~15 s |
| core unit tests + vectors | `cargo test --release -p phonon-core` | ~1 min |
| rewrite the test vectors (after a deliberate format change only; prints what changed) | `cargo run --release -p phonon-core --example make_vectors` | seconds |
| the format from PROTOCOL.md's text vs the core | `& $py -m pytest tests/test_spec.py` (rebuild `phonon_core` first) | seconds |
| app layer (JNI calls) | `cargo test --release -p phonon-jni` | ~1 min |
| Kotlin + UI | `.\gradlew.bat :shared:desktopTest` | ~5 min |
| both shells compile | `.\gradlew.bat :app:compileDebugKotlin :desktop:compileKotlin` | ~1 min |
| monkey (UI hunt) | `.\gradlew.bat :shared:desktopTest --tests "org.phonon.ui.MonkeyTest" -Pmonkey=2000 -PmonkeySeed=N` (steps in `build/reports/monkey`) | ~3 min |
| neural models' hashes | `.\gradlew.bat checkModels` (both builds run it) | seconds |

Notes for writing tests:
- A test of a specific layout pins `fec`, `depth` and `repair` in its
  `measure.Config`.
- Kotlin tests run with their own home (`build/test-home`), never the author's.

## 3. Regressions (before and after a receiver or transmitter change)

| what | command | time |
|---|---|---|
| live recordings, core receiver | `cargo run --release -p phonon-core --example stream_regress -- run ../out/regress/NAME.json` (`run --whole`: a recording of hours in one piece) | 5-8 min alone, ~15 beside other work |
| simulations | `... --example stream_regress -- sim ../out/regress/sim_NAME.json 60 2` | ~9 min |
| what changed | `... --example stream_regress -- compare A.json B.json`: every transmission that differs, lost codewords and SNR per modem, a verdict (exit code 1 = FAIL) | seconds |
| the receiver's margin, quick | `cargo run --release -p phonon-core --example margin -- quick ../out/regress/margin_NAME.json`, then `... margin -- compare A.json B.json`: sees 0.25-0.5 dB in one modem | ~45 s |
| the margin in dB | `... --example margin -- db ../out/regress/db_NAME.json MODEM ...` (no modem: all), then `compare`: the SNR at 10 % and 2 % codewords lost, still / echo / moving phone (one delay for all paths) / phone in a hand in a room (the paths move apart) | ~25 s a modem and channel; all: ~50 min |
| calibrate the quick table (after a new modem, or a receiver much better) | `... --example margin -- cal [PART OF A NAME]`, `... margin -- starts DB.json`: rewrite `examples/margin_cal.json`; then a new baseline | ~9 min; seconds |
| one case / long | `sim OUT.json 1800 1 --only "CASE"`, `--grid CxR` (1..15), `PHONON_SPOOL=DIR` | 30-60 min |
| memory | `PHONON_HEAP=1` with `run` / `sim` (steps over 64 MB); `PHONON_NO_RX=1` = TX + channel only | as the run |
| real time | `PHONON_REALTIME=1 ... run OUT.json REC.wav` | the recording's length |
| damaged and hostile input | `cargo run --release -p phonon-core --example fuzz -- all --secs 60` (or one target: `fuzz -- packets`; `fuzz -- TARGET --seed N` = that input again): panics, the slowest input, the largest memory; exit code 1 = a panic. After a change of a parser | a minute per target (14) |
| transmitter audio | `cargo run --release -p phonon-core --example tx_check -- hash OUT.txt` (also `bench`, `analog OUT.txt [WAV]`) | a few min |

The current baselines are named in [VERSIONS.md](VERSIONS.md).

## 4. Apps

| what | command |
|---|---|
| PC app (Compose, no Python) | `.\gradlew.bat :desktop:run` |
| PC app, its window's memory | `& $py tools/app_memory.py [EXE]` (from `python/`; the built program by default, silent, a home of its own); `--java=-Dskiko.renderApi=DIRECT3D` = with other options. Exit code 1: it grows (E94) |
| PC app, installed copy | test build: `.\gradlew.bat :desktop:createDistributable -Pdev` then `& $py ../python/tools/make_shortcut.py --dev` (copies it to `%LOCALAPPDATA%\Programs\Phonon dev`, the "Phonon dev" shortcut; its own data `~/Phonon dev`, keys `~/.phonon-dev`, no automatic update check; beside a release from GitHub, as on the phone). A release build (no `-Pdev`) by hand: `make_shortcut.py` without `--dev` -> "Phonon". Rerun after every rebuild |
| PC installer | `.\gradlew.bat :desktop:packageMsi` (needs WiX 3; ~1-2 min) -> `desktop/build/compose/binaries/main/msi/Phonon-<VERSION>.msi` |
| Android APK | `.\gradlew.bat assembleDebug` (runs cargo-ndk) -> `app/build/outputs/apk/debug/app-debug.apk` = "Phonon dev", `org.phonon.app.dev` (beside a release, `org.phonon.app`); `adb install -r` it (only when the author asks) |
| phone recordings | `adb pull /sdcard/Android/data/org.phonon.app.dev/files/recordings ../out/live/phone` (a release: `org.phonon.app`) |
| modem table for the apps | `& $py ../core/phonon-api/make_modem_table.py` (`tests/test_core_checks.py` fails when it is stale) |
| filter tables of the core | `& $py ../core/make_filter_tables.py` |
| icons | `& $py ../docs/design/icon/make_icons.py` -> Android res + `apps/desktop/icon.ico` + the PC window icons |

### 4.1 Release (GitHub Releases)

The version is the file `VERSION` (MAJOR.MINOR.PATCH, MINOR and PATCH < 100): both apps read
it (Android versionCode = MAJOR * 10000 + MINOR * 100 + PATCH); after changing it run
`make_modem_table.py` (the About line comes from the table).

The Android release key, once (the author; keep a backup copy of the folder outside the PC:
with a lost key no update installs over the app):

```powershell
mkdir $env:USERPROFILE\.phonon-release
keytool -genkeypair -v -keystore $env:USERPROFILE\.phonon-release\phonon-release.jks -alias phonon -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=Rey.N"
```

and `%USERPROFILE%\.phonon-release\signing.properties` (never in git):

```
storeFile=phonon-release.jks
storePassword=...
keyAlias=phonon
keyPassword=...
```

| what | command |
|---|---|
| signed release APK | `.\gradlew.bat assembleRelease` -> `app/build/outputs/apk/release/app-release.apk` (unsigned `app-release-unsigned.apk` without the key) |
| check the APK's signature | `& "$env:LOCALAPPDATA\Android\Sdkuild-tools\<ver>pksigner.bat" verify --print-certs app-release.apk` |
| installer | `.\gradlew.bat :desktop:packageMsi` (unsigned: SmartScreen asks once, "More info -> Run anyway") |
| sums for the release page | `Get-FileHash -Algorithm SHA256 <file>` |

**Without this computer's paths** (they hold the user's name): rustc writes the full path of every source
file into the libraries. In the shell that builds a release, with a target folder of its own:

```powershell
$h = $env:USERPROFILE
$env:RUSTFLAGS = "--remap-path-prefix=$(Resolve-Path ..)=phonon --remap-path-prefix=$h\.cargo=cargo --remap-path-prefix=$h\.rustup=rustup"
$env:CARGO_TARGET_DIR = "$h\.cargo-target\release-VERSION"
.\gradlew.bat :app:buildRustLibs --rerun :shared:buildRustDll --rerun assembleRelease :desktop:packageMsi   # (Gradle does not see RUSTFLAGS change: --rerun)
```

Then unpack the APK (a zip) and the MSI (`msiexec /a FILE /qn TARGETDIR=FOLDER`) and search all files for the
user's name: nothing may be found.

Checklist before a release: the RULES 2 checks green; no user path in the files (above); install, update over the previous
release and uninstall, on Windows (another user account is close to a clean PC) and on a
phone; the release marked pre-release while the version is 0.x.

## 5. Transmit and receive from the command line

The tools make the apps' own calls on the core (`phonon/app.py`, DECISIONS I4): what they
do, the apps do. Check: `& $py -m pytest tests/test_cli.py` (~20 s).

```powershell
& $py tools/encode.py ../samples/test_card.png ../out/test.wav                    # picture -> WAV
& $py tools/decode.py ../out/test.wav ../out/test_rx.png                         # WAV -> picture, exit 0 = CRC OK
& $py tools/encode.py ../docs/DESIGN.md ../out/f.wav --file --modem air-16qam      # any file (or --text "msg")
& $py tools/decode.py ../out/f.wav ../out/received/                              # a file / message: saved under its name
& $py tools/encode.py SPEECH.wav ../out/v.wav --voice --modem air-16qam           # voice message (Opus 6 kbit/s)
& $py tools/encode.py ../samples/test_card.png ../out/e.wav --modem air-16qam --encrypt   # NOT on amateur bands
& $py tools/decode.py ../out/e.wav ../out/e_rx.png --passphrase PASS
& $py tools/keys.py new CALLSIGN                                                  # key pair, kept in %USERPROFILE%\.phonon
& $py tools/encode.py "CQ de CALL" ../out/s.wav --text --sign                     # signed (legal on amateur bands)
& $py tools/keys.py trust "CALL KEY"                                              # on the RX side (untrust, list [--lines])
& $py tools/encode.py ../samples/test_card.png ../out/u.wav --modem ultra-16qam   # near ultrasound 17.4-20.4 kHz
& $py tools/encode.py ../samples/test_card.png ../out/s.wav --modem sstv-pd-120  # classic SSTV (40 modes: --help lists them)
& $py tools/decode.py ../out/s.wav ../out/s_rx.png                               # hears Phonon and SSTV at once (--sstv: only SSTV)
& $py tools/encode.py ../samples/test_card.png ../out/an.wav --modem air-analog   # the analog line scan
& $py tools/make_test_card.py                                                     # regenerate samples/test_card.png (--full: all cards)
```

`encode.py` settings (all optional; the receiver reads them from the headers): `--modem`
(the apps' list, sstv-MODE included), `--mode whole|tiles|strips|hybrid`,
`--grid CxR`, `--grey`, `--quality`, `--size` / `--width --height`, `--fec
ldpc|ldpc23|ldpc12|rs`, `--rs-parity N`, `--depth D`, `--repair P`, `--fm-comp`, `--speaker
left|right` (one-speaker stereo file), `--file` / `--text` / `--voice`, `--encrypt` /
`--passphrase`, `--sign`. `decode.py` has only `--passphrase` and `--sstv`; several
transmissions in one recording give OUT_1, OUT_2, ... Recordings may be WAV (read in
pieces), M4A, MP3, any rate. Keys: `%USERPROFILE%\.phonon`, the PC app's too.

## 6. Channel simulator and sweeps

```powershell
& $py lab/simulate.py IN.wav OUT.wav --channel fm --snr 8                       # profiles: --help
& $py lab/simulate.py IN.wav OUT.wav --channel hf_poor --snr 10                 # HF: hf_good/moderate/poor/disturbed
& $py lab/simulate.py IN.wav OUT.wav --channel fm_rf --cnr 8 --vox 150,500 --ppm 30   # FM radio link (fm_rf_wide: 25 kHz)
& $py lab/simulate.py IN.wav OUT.wav --channel ideal --ir ../out/hwtest/REC_ir.wav --snr 30   # measured path
& $py lab/simulate.py IN.wav OUT.wav --channel ideal --hand 0.5,0.32,10,1 --snr 30 --ppm 30  # waved hand
& $py lab/sweep.py --trials 3                                                   # BER / success vs SNR -> out/sweeps/sweep.png
& $py lab/sweep.py --channels ideal fm_fading --configs qpsk:ldpc12/4+20 fsk4:ldpc/4+20   # compare settings
& $py lab/codec_loss.py PIC.png [PIC.png ...]   # picture codecs under lost symbols, equal bytes (DESIGN E51), ~40 s / 5 photos
& $py lab/bilevel_pictures.py ../out/bilevel [PHOTO.jpg ...]   # black-and-white test documents as .pbm (DESIGN E52), ~5 s; then from core/bilevel-lab: cargo run --release -- size | loss | rule ../../out/bilevel/text.pbm ...
```

`codec_loss.py` needs imagecodecs (section 1) and the core example built first
(`cargo build --release -p phonon-core --example av1_lab` in `core/`); `PRE_SHARE=0.1`
in the environment changes the AV1 thumbnail's share.

`--snr` is in 3 kHz; `--snr-ref average` (default, favours OFDM) or `peak` (what a
peak-limited radio sees); always add `--ppm 30`. `sweep.py` prints a plan with the expected
run time and a remaining-time estimate on every line. It sends and receives with the core
(`phonon_core`, built into the venv: section 1), the channel models are `channel.py`'s.
The 3-channel x 2-config x 15-SNR x 3-trial sweep takes ~10 min.

## 7. Real audio paths (hardware, live)

| what | command | time |
|---|---|---|
| one-file hardware test | `& $py tools/hwtest.py make` (left speaker), `check ../out/hwtest/REC.m4a`, `watch FOLDER` -> `out/hwtest/runN/` | 2.1 min file |
| channel probe | `& $py tools/probe.py make ../out/hwtest/probe.wav`, `analyze REC.m4a` (also writes `REC_ir.wav`) | 12.8 s file |
| live A/B plans | `& $py tools/abtest.py list`; `make PLAN`, `play PLAN`, `check PLAN REC.wav`; `loop` = PC records itself. `all` = every modem once, analog and neural included; `depth`, `lo64`, `fast` (`make fast --photo PHOTO`), `slow`, `lift`, `papr` (PAPR targets through a radio, 12 min) | as listed |
| two devices' logs of a link: did both speak at once | `& $py tools/link_logs.py ../out/hwtest/runN` (its `pc/` and `phone/`), or two logs; exit 1 = yes | seconds |
| spectrogram | `& $py tools/spectrum.py REC.wav [REC2.wav] --from 5 --to 55` -> `out/fft/` (`--format svg`) | seconds |
| constellation | `cargo run --release -p phonon-core --example constellation -- out/live/phone/REC.wav` then `& $py tools/constellation.py REC [REC2]` -> `out/constellation/` | seconds |
| ours vs SSTV | `& $py lab/compare.py --ir ../out/hwtest/ir/run5_ir.wav` -> `out/compare/` | ~20 min |
| ours vs codec2 | `& $py lab/compare.py --systems codec2 --ir ../out/hwtest/ir/run5_ir.wav --out ../out/compare/codec2` (the author, with `!`) | |
| ours vs ggwave (texts) | `& $py lab/bench_ggwave.py check` (~20 s); `& $py lab/bench_ggwave.py run --channels ideal --refs average` -> `out/ggwave/` (DESIGN E61; ~15 min per channel and reference on 16 cores, fsk256 the slowest); `summarize` / `plot` from its CSVs | ~15 min |
| ours vs COFDMTV | once: `& $py lab/bench_cofdmtv.py build` (clones aicodix's apps into the ignored `lab/cofdmtv/`, needs MSVC Build Tools + the NDK); then `& $py lab/compare.py --systems ours cofdmtv --radio fsk4 narrow-qpsk narrow-16qam` (DESIGN E41) | ~30 min |
| another program through our channels | VB-Cable; `& $py lab/loopback_bench.py record NAME` (the program sends once), `play NAME --channels fm ssb --snrs ... --trials 3`, `check NAME RX_FOLDER [--ref PICTURE]` | real time |

Live listening saves what it hears: the PC apps to `out/live/live_*.wav`, the phone to its
files dir (pull above). A failure seen live is replayed on the PC (`decode.py` or "Open
recording") and becomes part of the regression corpus. Procedure and log:
[HARDWARE_TESTS.md](HARDWARE_TESTS.md).

## 8. Experiments (DESIGN.md E-numbers)

All from `python/`, results under `out/eN/` unless noted. They may use all cores. The
finished ones (E3, E5, E6 `hf_study`, E7-E10, E12, E17-E19, E23, E25, `stream_vs_batch`, M7
`degrade`, E27's `live` / `equal_airtime` / `save_irs`) were removed on 2026-12-04 (DECISIONS
I4); their results are in DESIGN.md, their scripts in git history (most at the tag
`python-reference-last`: `git show python-reference-last:python/experiments/NAME.py`).

| E | command | time |
|---|---|---|
| E27 | `& $ml lab/experiments/e27_deepjscc/train.py --name air_c16 --profile air --kind air --c 16` (GPU; never during an audio test: fan noise); export: `& $ml lab/experiments/e27_deepjscc/export_onnx.py air_c16 ../apps/models/jscc_c16` | ~1.8 h |
| E29 | `& $py lab/experiments/e29_snr_marks.py` | ~3 min |
| E32 | `& $py lab/experiments/e32_rooms.py` (`--modems`, `--name`; rooms on <= 4 processes) | ~3 min |
| E33 | `& $py lab/experiments/e33_radio.py` | ~2 min |
| E39 | from `core/fec-lab` (its own Cargo workspace): `cargo run --release -- check` (tables), `-- quick` (AWGN), `-- full` (3 channels), `-- factors` (min-sum factor), `-- long` (5G NR 8160, DVB-S2 16200); results `out/fec_lab/` by redirect | seconds / 2 / 25 / 8 / 28 min |
| E74 | from `python/`: `& $py lab/experiments/e74_room_hop.py run` / `run2` (hopped M-FSK simulated on run 30 / 31's IRs, all cores), `profile` (echo per symbol step), `costas` (the room block's arrays), `core` (the core end to end on the same rooms, after `maturin develop`); results `out/e74/` by redirect; the core's white thresholds: `cargo test --release -p phonon-core --lib measure_room -- --ignored --nocapture` (core/) | 12 / 13 min, seconds, 2 min, ~25 min; ~15 min |
| E75 | from `python/`: `& $py lab/experiments/e75_fsk_mlse.py live` (the far-room fsk64 blocks of runs 36-40: symbol by symbol vs BCJR vs BCJR + PSP), `sim [sfs] [depth]` (E74's rooms + white noise, all cores; results by redirect into `out/e75/`); `& $py lab/experiments/e75_live_tail.py tones run40` / `window run40` / `figure` (run 40's analysis; the spectrograms into `out/hwtest/run40/`); `& $py lab/experiments/e75_turbo.py check` / `live [core]` / `sim [sf] [core]` (turbo equalization: the numpy LDPCs vs the core, the live blocks, E74's rooms; `core` = the core's math, max-log BCJR + min-sum; `$env:E75_ONCE_SCALE = 0.3` scales sim's first-pass LLRs; caches `out/e75/blocks.pkl`); the core: `cargo test --release -p phonon-core --lib echo_sequence_estimator_in_a_room` (core/) | ~30 s; sim ~1 h (fsk64 + fsk256), fsk16 depths ~40 min; ~30 s each, figure ~1 min; turbo check ~1 min, live ~3 min, sim 6 ~40 min; ~10 s |
| E77 | from `python/`: `& $py lab/experiments/e77_room_ultra.py 3 > ../out/e77/run.txt` (room-fsk64 / -256 shifted to 17-20 kHz through run 31's responses, all cores; after `maturin develop`) | ~1.5 min (3 trials) |
| E78 | from `python/`: `& $py lab/experiments/e78_room_ofdm.py 3 > ../out/e78/run.txt` (ultra / room OFDM, the echo as measured and cut after the prefix); `prefix` needs a throwaway core (its docstring) | ~2 min (3 trials) |
| E80 | from `python/`: `& $py lab/experiments/e80_ultra_room.py 6 > ../out/e80/run.txt` (the ultra-room modems against the plain ultra ones in run 31's rooms, all cores) | ~2.5 min |
