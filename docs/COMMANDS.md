# Commands

Every command of the project in one place. Read this when you need to run something;
[RULES.md](RULES.md) section 2 says which checks a change needs and what "pass" means.
Times are on the author's PC (16 threads, RTX 5060). Say the time before a long run.

Shorthands used below (PowerShell):

```powershell
$py = "$env:USERPROFILE\.venvs\imgsound\Scripts\python.exe"      # main venv (outside OneDrive)
$ml = "$env:USERPROFILE\.venvs\imgsound-ml\Scripts\python.exe"   # PyTorch + CUDA venv (E27 only)
```

Where to run: `python/` for `$py` scripts, `core/` for `cargo`, `android/` for `gradlew.bat`.
Paths in the examples are relative to that folder.

## 1. Setup (once)

| what | command |
|---|---|
| main venv | `py -3.12 -m venv $env:USERPROFILE\.venvs\imgsound` then `& $py -m pip install -r requirements.txt` |
| PC GUI (PySide) | `& $py -m pip install PySide6 sounddevice` |
| encryption | `& $py -m pip install pynacl==1.5.0` |
| SSTV comparison | `& $py -m pip install sstv` (only `compare.py`) |
| ML venv | new venv `imgsound-ml`, `pip install torch --index-url https://download.pytorch.org/whl/cu128`, then `requirements.txt`; DIV2K photos in `%USERPROFILE%\datasets\div2k` |
| core into the main venv | `& "$env:USERPROFILE\.venvs\imgsound\Scripts\maturin.exe" develop --release -m phonon-py/Cargo.toml` (from `core/`, `VIRTUAL_ENV` set) |
| native library for Python | `& $py ../core/build_native.py` -> `python/phonon/_native/` (ctypes) |
| codec2 (comparison) | `libcodec2.dll` in `%USERPROFILE%\.venvs\codec2` (from the FreeDATA wheel, see `bench_codec2.py`); auto mode blocks loading it, the author runs it with `!` |

Environment switches: `PHONON_CORE=0` keeps the PC apps on the Python reference;
`PHONON_NATIVE=0` switches off the ctypes library; `CARGO_TARGET_DIR` (user environment)
is outside OneDrive.

## 2. Tests

| what | command | time |
|---|---|---|
| Python, all | `& $py -m pytest` | ~12 min |
| core == Python reference | `& $py -m pytest tests/test_core.py` (rebuild `phonon_core` first) | ~4 min |
| core unit tests + vectors | `cargo test --release -p phonon-core` | ~1 min |
| rewrite the test vectors (after a deliberate format change only; prints what changed) | `cargo run --release -p phonon-core --example make_vectors` | seconds |
| the format from PROTOCOL.md's text vs the core | `& $py -m pytest tests/test_spec.py` (rebuild `phonon_core` first) | seconds |
| app layer (JNI calls) | `cargo test --release -p phonon-jni` | ~1 min |
| Kotlin + UI | `.\gradlew.bat :shared:desktopTest` | ~1.5 min |
| both shells compile | `.\gradlew.bat :app:compileDebugKotlin :desktop:compileKotlin` | ~1 min |
| monkey (UI hunt) | `.\gradlew.bat :shared:desktopTest --tests "org.phonon.ui.MonkeyTest" -Pmonkey=2000 -PmonkeySeed=N` (steps in `build/reports/monkey`) | ~3 min |
| neural models' hashes | `.\gradlew.bat checkModels` (both builds run it) | seconds |

Notes for writing tests:
- `tests/conftest.py` keeps the Python library on the Python reference.
- RS tests pass `fec="rs"`; tests of a specific layout pin `fec`, `repair_fraction` and
  `SYNC_INTERVAL_S`.
- PySide GUI tests run with Qt's offscreen platform and are skipped without PySide6;
  widgets must die in the GUI thread (the `test_gui` fixture collects garbage; Job threads
  are named `workers.JOB_THREAD`).
- Kotlin tests run with their own home (`build/test-home`), never the author's.

## 3. Regressions (before and after a receiver or transmitter change)

| what | command | time |
|---|---|---|
| live recordings, core receiver | `cargo run --release -p phonon-core --example stream_regress -- run ../out/regress/NAME.json` | ~4 min |
| simulations | `... --example stream_regress -- sim ../out/regress/sim_NAME.json 60 2` | ~8 min |
| what changed | `... --example stream_regress -- compare A.json B.json` | seconds |
| one case / long | `sim OUT.json 1800 1 --only "CASE"`, `--grid CxR` (1..15), `PHONON_SPOOL=DIR` | 30-60 min |
| memory | `PHONON_HEAP=1` with `run` / `sim` (steps over 64 MB); `PHONON_NO_RX=1` = TX + channel only | as the run |
| real time | `PHONON_REALTIME=1 ... run OUT.json REC.wav` | the recording's length |
| transmitter audio | `cargo run --release -p phonon-core --example tx_check -- hash OUT.txt` (also `bench`, `analog OUT.txt [WAV]`) | a few min |
| Python receiver on live recordings | `& $py live_regress.py run ../out/regress/NAME.json`, `compare A.json B.json`; `--core` = the core; `--rev TAG` = an older receiver | ~6 min |

The current baselines are named in [VERSIONS.md](VERSIONS.md).

## 4. Apps

| what | command |
|---|---|
| PC app (Compose, no Python) | `.\gradlew.bat :desktop:run` |
| PC app, installed copy | `.\gradlew.bat :desktop:createDistributable` then `& $py make_shortcut.py` (copies it to `%LOCALAPPDATA%\Programs\Phonon`, makes "Phonon (new UI)" + "Phonon" shortcuts; rerun after every rebuild) |
| PC installer | `.\gradlew.bat :desktop:packageMsi` (needs WiX 3) |
| Android APK | `.\gradlew.bat assembleDebug` (runs cargo-ndk) -> `app/build/outputs/apk/debug/app-debug.apk`; `adb install -r` it (only when the author asks) |
| phone recordings | `adb pull /sdcard/Android/data/org.phonon.app/files/recordings ../out/live/phone` |
| old PySide GUI | `& $py desktop.py` |
| modem table for the apps | `& $py ../core/phonon-jni/make_modem_table.py` (test_core fails when it is stale) |
| filter tables of the core | `& $py ../core/make_filter_tables.py` |
| icons | `& $py ../docs/design/icon/make_icons.py` -> Android res + `phonon_gui/icon.ico` |

## 5. Transmit and receive from the command line

```powershell
& $py encode.py ../samples/test_card.png ../out/test.wav                    # picture -> WAV
& $py decode.py ../out/test.wav ../out/test_rx.png                         # WAV -> picture, exit 0 = CRC OK
& $py encode.py ../docs/DESIGN.md ../out/f.wav --file --modem air-16qam      # any file (or --text "msg")
& $py decode.py ../out/f.wav ../out/received/                              # a file / message: saved under its name
& $py encode.py SPEECH.wav ../out/v.wav --voice --modem air-16qam           # voice message (Opus 6 kbit/s)
& $py encode.py ../samples/test_card.png ../out/e.wav --modem air-16qam --encrypt   # NOT on amateur bands
& $py decode.py ../out/e.wav ../out/e_rx.png --passphrase PASS
& $py keys.py new CALLSIGN                                                  # key pair, kept in %USERPROFILE%\.phonon
& $py encode.py "CQ de CALL" ../out/s.wav --text --sign                     # signed (legal on amateur bands)
& $py keys.py trust "CALL KEY"                                              # on the RX side
& $py encode.py ../samples/test_card.png ../out/b.wav --modem narrow-qpsk --band 1000-2000   # custom band
& $py encode.py ../samples/test_card.png ../out/u.wav --modem ultra-16qam   # near ultrasound 17.4-20.4 kHz
& $py encode.py ../samples/test_card.png ../out/s.wav --sstv pd-120         # classic SSTV (40 modes)
& $py decode.py ../out/s.wav ../out/s_rx.png                               # no Phonon found -> tried as SSTV (--sstv: only SSTV)
& $py make_test_card.py                                                     # regenerate samples/test_card.png (--full: all cards)
```

`encode.py` settings (all optional; the receiver reads them from the headers): `--modem`,
`--mode whole|tiles|hybrid`, `--grey`, `--quality`, `--size` / `--width --height`,
`--fec ldpc|rs`, `--rs-parity N`, `--depth D` (0 = auto), `--repair P`, `--fm-comp`,
`--speaker left|right` (one-speaker stereo file). `decode.py` has only `--no-erasures`,
`--passphrase`, `--sstv`. Recordings may be WAV, M4A, MP3, any rate.

## 6. Channel simulator and sweeps

```powershell
& $py simulate.py IN.wav OUT.wav --channel fm --snr 8                       # profiles: --help
& $py simulate.py IN.wav OUT.wav --channel hf_poor --snr 10                 # HF: hf_good/moderate/poor/disturbed
& $py simulate.py IN.wav OUT.wav --channel fm_rf --cnr 8 --vox 150,500 --ppm 30   # FM radio link (fm_rf_wide: 25 kHz)
& $py simulate.py IN.wav OUT.wav --channel ideal --ir ../out/hwtest/REC_ir.wav --snr 30   # measured path
& $py simulate.py IN.wav OUT.wav --channel ideal --hand 0.5,0.32,10,1 --snr 30 --ppm 30  # waved hand
& $py sweep.py --trials 3                                                   # BER / success vs SNR -> out/sweeps/sweep.png
& $py sweep.py --channels ideal fm_fading --configs qpsk:32/4e+20 fsk4:32/4e+20   # compare settings
```

`--snr` is in 3 kHz; `--snr-ref average` (default, favours OFDM) or `peak` (what a
peak-limited radio sees); always add `--ppm 30`. `sweep.py` prints a plan with the expected
run time and a remaining-time estimate on every line. It sends and receives with the core
(`phonon_core`, built into the venv: section 1), the channel models are `channel.py`'s.
The 3-channel x 2-config x 15-SNR x 3-trial sweep takes ~10 min.

## 7. Real audio paths (hardware, live)

| what | command | time |
|---|---|---|
| one-file hardware test | `& $py hwtest.py make` (left speaker), `check ../out/hwtest/REC.m4a`, `watch FOLDER` -> `out/hwtest/runN/` | 2.1 min file |
| channel probe | `& $py probe.py make ../out/hwtest/probe.wav`, `analyze REC.m4a` (also writes `REC_ir.wav`) | 12.8 s file |
| live A/B plans | `& $py abtest.py list`; `make PLAN`, `play PLAN`, `check PLAN REC.wav`; `loop` = PC records itself. `all` = every modem once (6.0 min), `clip` (5.1 min), `depth` | as listed |
| spectrogram | `& $py spectrum.py REC.wav [REC2.wav] --from 5 --to 55` -> `out/fft/` (`--format svg`) | seconds |
| constellation | `cargo run --release -p phonon-core --example constellation -- out/live/phone/REC.wav` then `& $py constellation.py REC [REC2]` -> `out/constellation/` | seconds |
| ours vs SSTV | `& $py compare.py --ir ../out/hwtest/ir/run5_ir.wav` -> `out/compare/` | ~20 min |
| ours vs codec2 | `& $py compare.py --systems codec2 --ir ../out/hwtest/ir/run5_ir.wav --out ../out/compare/codec2` (the author, with `!`) | |

Live listening saves what it hears: the PC apps to `out/live/live_*.wav`, the phone to its
files dir (pull above). A failure seen live is replayed on the PC (`decode.py` or "Open
recording") and becomes part of the regression corpus. Procedure and log:
[HARDWARE_TESTS.md](HARDWARE_TESTS.md).

## 8. Experiments (DESIGN.md E-numbers)

All from `python/`, results under `out/eN/` unless noted. They may use all cores.

| E | command | time |
|---|---|---|
| E3 | `& $py experiments/e3_air64qam.py` (`--wav FILE`: live-test file) | 3-5 min |
| E5 | `& $py experiments/e5_image_modes.py` (photos in `out/photos/`) | ~1 min |
| E6 | `& $py experiments/hf_study.py` -> `out/hf/` | ~11 min |
| E7 | `& $py experiments/e7_noise_weights.py` | ~12 min |
| E8 | `& $py experiments/e8_fast_fsk.py` | ~7 min |
| E9 | `& $py experiments/e9_header_margin.py` | ~7 min |
| E10 | `& $py experiments/e10_uneven_qam.py` | ~60 min |
| E12 | `& $py experiments/e12_dense_qam.py --quick` (full grid ~20 min) | ~3 min |
| E17 | `& $py experiments/e17_air_depth.py` | ~18 min |
| E18 | `& $py experiments/e18_ace.py` | ~2 min |
| E19 | `& $py experiments/e19_dropout_llr.py` | ~18 min |
| E23 | `& $py experiments/e23_bit_loading.py` | ~5 min |
| E25 | `& $py experiments/e25_receiver_headroom.py` (`--echo`: part 2, ~1 min) | ~3 min |
| E27 | `& $ml experiments/e27_deepjscc/train.py --name air_c16 --profile air --kind air --c 16` (GPU; never during an audio test: fan noise); export: `& $ml experiments/e27_deepjscc/export_onnx.py air_c16 ../android/models/jscc_c16` | ~1.8 h |
| E29 | `& $py experiments/e29_snr_marks.py` | ~3 min |
| E32 | `& $py experiments/e32_rooms.py` (`--modems`, `--name`; rooms on <= 4 processes) | ~3 min |
| E33 | `& $py experiments/e33_radio.py` | ~2 min |
| M7 | `& $py experiments/degrade.py` (picture quality vs SNR per image mode) -> `out/sweeps/degrade` | |
| ROADMAP 22 | `& $py experiments/stream_vs_batch.py` (`--limit 20`: smoke test) | 15-30 min |
