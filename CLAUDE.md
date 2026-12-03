# CLAUDE.md

Guidance for Claude Code when working in this repository.

## Project

**Phonon**: a digital protocol for sending images over an audio channel. It is meant
as a faster, more robust alternative to analog SSTV. The use case is sending pictures over
walkie-talkies and radios when there is no internet.

- **Final target:** an Android app that works as a transceiver, either acoustically
  (speaker/mic) or through a USB-C audio DAC/ADC connected to a radio.
- **Current phase:** design and prototype the **protocol only**, in Python on a PC.
  Radio hardware and Android come later.
- Documentation (read before changing the protocol):
  - [docs/PROTOCOL.md](docs/PROTOCOL.md): the specification, bit by bit (normative vs
    transmitter policy vs receiver behaviour), identifiers, test vectors, known gaps.
  - [docs/DECISIONS.md](docs/DECISIONS.md): one record per decision: why, what was rejected,
    the cost, the evidence. Read the record before changing what it covers.
  - [docs/CORE.md](docs/CORE.md): plan of the native core (C/C++ or Rust).
  - [docs/DESIGN.md](docs/DESIGN.md): the research log with all measurements (E1-E27).
  - [docs/ROADMAP.md](docs/ROADMAP.md): done / next / rejected, short.
  - [docs/VERSIONS.md](docs/VERSIONS.md): protocol (header) vs transmitter (TX-n) vs receiver
    (RX-n) versions, `phonon/versions.py`, and the `checkpoint-*` tags of setups that worked
    live. A change of the sent audio bumps TX_VERSION, a change of what the receiver decodes
    bumps RX_VERSION with its `stream_regress compare` result (live + sim); a new live
    success gets a tag.
  - [docs/RULES.md](docs/RULES.md): what never to do (memory, threads, caps, tests), the
    checklist of a change with commands and times, how work is done. Read before changing
    the core, the apps or the tools.
  A change to anything normative updates PROTOCOL.md, its test vector and DECISIONS.md in
  the same commit.

Pipeline (TX): image -> codec (WebP) -> packets (CRC, IDs) -> fountain code -> FEC +
interleaving -> modem (own OFDM / MFSK) -> audio. RX is the reverse.

## About the author / how to work

- The author (use the name **"Rey.N"** wherever an author name is needed) is strong in
  electronics, embedded, and DSP-adjacent hardware (STM32, CAN, RTOS, power electronics).
  **Do not explain basic electronics or signal concepts at an introductory level.**
- The author is a **beginner in programming**:
  - Explain code and design decisions, especially Python/software idioms.
  - Comment non-obvious parts of the code (the *why*, not the obvious *what*).
  - Prefer the simplest working approach first. Add complexity one step at a time.
  - **Always say how to run and verify** anything you write (exact commands and the
    expected result).
- **Before any long-running command** (sweeps, big test runs), tell the author how long
  it is expected to take. `sweep.py` prints a plan with an expected run time and a
  remaining-time estimate on every line; quote it.
- **Language:** chat explanations in **Ukrainian**. Code, comments, README, CLAUDE.md,
  docs, and commit messages in **English**.
- **Privacy:** never put the author's personal data (real name, email, callsign, location)
  into the project. Use "Rey.N" if an author name is needed (the author, 2026-11-29; "Reyni" before).
- Propose the structure or plan and wait for approval before large changes. Don't
  silently expand the scope.
- **License:** GPL-3.0-or-later (`LICENSE`, chosen 2026-11-29: no closed copies). Any new
  dependency must be GPL-3.0-compatible (MIT, Apache-2.0, BSD, zlib, OFL, LGPL: yes;
  GPL-2.0-only or proprietary: no); its licence goes into the app's open-source list.
- **Git:** at the end of each milestone (or a self-contained step), commit and push to
  `origin main` without asking (the author approved this). Commit author is set locally:
  `Reyni` with a GitHub noreply email. Never commit `out/` or anything personal.

## Development approach

1. Python prototype (numpy/scipy), WAV files in and out, for fast iteration.
2. Channel simulator: per-profile band-pass, pre/de-emphasis, soft clipping (limiter),
   AWGN, frequency offset.
3. Written protocol specification (frame format), so that porting is mechanical.
4. Later: a core library in C/C++ or Rust, shared by Android (NDK) and PC.
5. Later: an Android wrapper in Kotlin (Oboe/AAudio, 48 kHz).

Testing order: WAV loopback -> simulator -> acoustic speaker->mic -> two real radios.

Add one feature at a time (modulation, then FEC, then fountain codes, then OFDM), and
keep a working end-to-end encode/decode at every step.

## Conventions

- Audio sample rate: 48 kHz, mono, unless the design says otherwise.
- Use existing, well-tested libraries for the image codec and FEC (LDPC/Reed-Solomon).
  The **modem is our own implementation**: that is the main novelty of the project.
- Bandwidth is a **configurable profile**, never a hard-coded constant.
- Keep the prototype deterministic and testable: fixed random seeds in the simulator,
  and round-trip tests (encode -> channel -> decode -> compare).
- **Never** (RULES.md 1, from the core's stability rework):
  - hold a whole transmission or recording in memory, or raw audio as f64;
  - recompute everything for every new piece;
  - do long work under a shared lock, on the UI thread or on the microphone thread;
  - leave a queue unbounded, start a thread per event, or leave a resource open;
  - trust a size read from the air before its cap;
  - swallow an error;
  - change the on-air format without PROTOCOL.md + vector + DECISIONS;
  - fix a test to match the code.
  The Rust core is the reference; Python is for experiments (DECISIONS H1).

## Commands

The Python venv lives **outside OneDrive** at `%USERPROFILE%\.venvs\imgsound` (do not
create `.venv` inside the project). Run everything from `python/`:

```powershell
$py = "$env:USERPROFILE\.venvs\imgsound\Scripts\python.exe"
& $py -m pytest                                              # all tests
& $py encode.py ../samples/test_card.png ../out/test.wav    # image -> WAV
& $py decode.py ../out/test.wav ../out/test_rx.png          # WAV -> image, exit 0 = CRC OK
& $py encode.py ../docs/DESIGN.md ../out/f.wav --file --modem air-16qam   # any file (or --text "msg")
& $py encode.py SPEECH.wav ../out/v.wav --voice --modem air-16qam          # a voice message (Opus 6 kbit/s)
& $py encode.py ../samples/test_card.png ../out/e.wav --modem air-16qam --encrypt  # encrypted (asks a passphrase; NOT on amateur bands)
& $py decode.py ../out/e.wav ../out/e_rx.png --passphrase PASS               # open an encrypted one (else asked)
& $py keys.py new CALLSIGN                                    # signing key pair (once; kept in %USERPROFILE%\.phonon, never in the repo)
& $py encode.py "CQ de CALL" ../out/s.wav --text --sign     # signed (legal on amateur bands); keys.py trust "CALL KEY" on the RX side
& $py encode.py ../samples/test_card.png ../out/b.wav --modem narrow-qpsk --band 1000-2000  # custom band
& $py encode.py ../samples/test_card.png ../out/u.wav --modem ultra-16qam   # near ultrasound 17.4-20.4 kHz (experimental; decode.py finds it alone)
& $py encode.py ../samples/test_card.png ../out/s.wav --sstv pd-120   # classic SSTV (40 modes, phonon/sstv.py; DESIGN E30)
& $py decode.py ../out/s.wav ../out/s_rx.png                 # no Phonon found -> tried as SSTV (--sstv: SSTV only)
& $py decode.py ../out/f.wav ../out/received/               # a file / message: saved under its name
& $py make_test_card.py                                      # regenerate samples/test_card.png
& $py simulate.py ../out/test.wav ../out/test_fm.wav --channel fm --snr 8   # channel sim
& $py sweep.py --trials 3                                    # BER / success vs SNR -> out/sweeps/sweep.png
& $py hwtest.py make                                         # hardware test file (2.1 min, left speaker only)
& $py hwtest.py check ../out/hwtest/rec_1m.m4a                     # analyze a recording of it
& $py hwtest.py watch FOLDER                                  # check every new recording in FOLDER -> out/hwtest/runN/
& $py live_regress.py run ../out/regress/NAME.json           # replay every live recording, per transmission (~6 min)
& $py live_regress.py compare ../out/regress/A.json ../out/regress/B.json   # what a receiver change did on real sound
& $py live_regress.py run ../out/regress/cp.json --rev checkpoint-1024qam-live   # an older receiver (docs/VERSIONS.md)
& $py live_regress.py run ../out/regress/core.json --core    # the Rust core's receiver (what the apps run); compare with a Python run
& $py abtest.py list                                         # live plans (left speaker): clip, depth, all
& $py abtest.py make all; & $py abtest.py play all            # every modem once, fsk4 ... 4096QAM, ultra, analog (6.0 min)
& $py abtest.py make clip; & $py abtest.py play clip          # build + play (5.1 min); the phone records
& $py abtest.py check clip REC.wav                           # per level and variant: complete / lost / SNR
& $py spectrum.py REC.wav [REC2.wav] --from 5 --to 55              # high-res spectrogram + average spectrum (notches, out-of-band) -> out/fft/ (--format svg: vector copies)
cargo run --release -p phonon-core --example constellation -- out/live/phone/REC.wav   # (from core/) the core receiver's equalised points -> out/constellation/REC.bin+.json
& $py constellation.py REC [REC2]                                  # constellation, SNR per carrier, |H|, SNR per block -> out/constellation/REC_txN.png
& $py probe.py make ../out/hwtest/probe.wav                         # channel probe signal (12.8 s)
& $py probe.py analyze ../out/hwtest/rec_probe.m4a                 # analyze a real recording of it
& $py simulate.py IN.wav OUT.wav --channel ideal --ir ../out/hwtest/REC_ir.wav --snr 30  # measured path
& $py simulate.py IN.wav OUT.wav --channel ideal --hand 0.5,0.32,10,1 --snr 30 --ppm 30   # waved hand (moving echo)
& $py experiments/e4_analog.py --band narrow                # E4 (historic: the DCT analog, run at commit f7fa25b)
& $py experiments/hf_study.py                               # E6: HF fading (Watterson) vs modem (~11 min) -> out/hf/
& $py experiments/e7_noise_weights.py                       # E7: soft-bit weights per carrier (~12 min) -> out/e7/
& $py experiments/e8_fast_fsk.py                            # E8: faster 4-FSK for FM vs fsk4 / narrow-bpsk (~7 min) -> out/e8/
& $py experiments/e9_header_margin.py                       # E9: does the header fail before the data? (~7 min) -> out/e9/
& $py experiments/e10_uneven_qam.py                         # E10: uneven QAM across the air band (~60 min) -> out/e10/
& $py experiments/e11_analog_agc.py                         # E11 (historic: the DCT analog, run at commit f7fa25b)
& $py experiments/e15_line_scan.py                          # E15: analog line scan vs DCT analog (~1 min; at commit f7fa25b) -> out/e15/
& $py experiments/e12_dense_qam.py --quick                  # E12: 256 / 1024QAM on a cable (~3 min; full grid ~20 min) -> out/e12/
& $py experiments/e17_air_depth.py                          # E17: air interleaving depth vs dropouts (~18 min) -> out/e17/
& $py experiments/e18_ace.py                                # E18: ACE vs clip + filter at equal peak (~2 min) -> out/e18/
& $py experiments/e19_dropout_llr.py                        # E19: per-symbol soft-bit weights vs dropouts (~18 min) -> out/e19/
& $py experiments/e23_bit_loading.py                         # E23: per-band QAM on the measured live channel (~5 min) -> out/e23/
& $py experiments/e25_receiver_headroom.py                   # E25: what a better (neural) receiver could win (~3 min) -> out/e25/
& $py experiments/e25_receiver_headroom.py --echo            # E25 part 2: room path vs the clean signal, echo budget (~1 min)
& $py experiments/e29_snr_marks.py                           # E29: the SNR bar's "needs ~N dB" marks from live recordings (~3 min) -> out/e29/
& $py experiments/e32_rooms.py                              # E32: 100 simulated rooms (pyroomacoustics) x 6 modems, echo canceller off/on (~3 min) -> out/e32/
& $ml experiments/e27_deepjscc/train.py --name air_c16 --profile air --kind air --c 16   # E27 DeepJSCC (GPU, ~1.8 h) -> out/e27/NAME/
& $py simulate.py IN.wav OUT.wav --channel hf_poor --snr 10  # HF skywave: hf_good/moderate/poor/disturbed
& $py simulate.py IN.wav OUT.wav --channel fm_rf --cnr 8 --vox 150,500 --ppm 30   # FM radio link: RF noise (CNR), VOX, squelch tail (fm_rf_wide: 25 kHz)
& $py experiments/e33_radio.py                              # E33: narrow modems over the FM link, CNR threshold + VOX lead-in (~2 min) -> out/e33/
& $py desktop.py                                             # desktop GUI (PySide6): transmit, receive (live / file)
& $py make_shortcut.py                                       # Desktop + Start menu shortcuts: "Phonon (new UI)" (copies the built :desktop:createDistributable to %LOCALAPPDATA%\Programs\Phonon; rerun after a rebuild) + "Phonon" (PySide GUI)
& $py ../docs/design/icon/make_icons.py                     # the Phonon icon -> Android res (adaptive, themed, notification) + phonon_gui/icon.ico
& $py compare.py --ir ../out/hwtest/ir/run5_ir.wav             # ours vs SSTV (~20 min) -> out/compare/
& $py compare.py --systems codec2 --ir ../out/hwtest/ir/run5_ir.wav --out ../out/compare/codec2  # vs codec2
```

Rust core (`core/`, docs/CORE.md; stage plan and log in its section 11): a Cargo workspace,
`phonon-core` (the library) + `phonon-py` (Python module `phonon_core`, PyO3, for the
comparison tests) + `phonon-ffi` (the C ABI that `phonon/native.py` and the APK load).
Since 2026-11-28 the whole protocol is in the core and equal to the Python reference:
transmitter (`tx.rs`), batch receiver (`receiver.rs`), streaming receiver (`stream.rs`),
analog modem (`analog.rs`, picture planes in `image.rs`), below them `segment.rs` /
`echo.rs` / `rx.rs` (segment decoder, echo canceller, FEC -> fountain objects), `sync`,
`header`, `ofdm`, `ofdm_rx`, `signals`, `doppler`, `ultra`, `ldpc`, `rs`, `fountain`, `probe` (the channel probe, ROADMAP 24),
`packet`, `filedata`, `sstv` (classic SSTV, DESIGN E30). The apps run on the core: Android through `phonon-jni`, the PC apps
(`desktop.py`, `encode.py`, `decode.py`) through `phonon/rust_core.py`, which they switch on
with `rust_core.enable()`: `pipeline.receive`, `pipeline.transmit_objects` and
`stream.StreamReceiver` then run in the core (PyO3 module `phonon_core`, usable across
threads), with the same results and events (`tests/test_rust_core.py`). The library itself
stays on the Python reference (tests, experiments, sweeps; `tests/conftest.py` keeps it so);
`PHONON_CORE=0` keeps the apps on it too. On the core `pipeline.receive` reports its events
at the end, not while decoding. Through the C ABI (ABI 5) LDPC, demapping, OFDM block
demodulation, preamble search and the two front ends are native in the reference too. `tests/test_core.py` runs every Rust part
against the reference on the same input (simulated channels and live recordings, event
by event); a port is measured before and after (two first ports were slower than numpy).
`CARGO_TARGET_DIR` is set (user environment) outside OneDrive. From `core/`:

```powershell
cargo test -p phonon-core                                   # Rust unit tests + vectors.json
& "$env:USERPROFILE\.venvs\imgsound\Scripts\maturin.exe" develop --release -m phonon-py/Cargo.toml  # build into the venv (VIRTUAL_ENV set)
& $py -m pytest tests/test_core.py                            # (from python/) core == Python reference
& $py ../core/build_native.py                                 # the C library for this PC -> python/phonon/_native/ (ldpc.decode then runs in Rust)
```

`phonon/native.py` loads that library through ctypes (PC) or by name from the APK
(Android: the Gradle task `buildRustLibs` runs cargo-ndk); without it everything runs in
Python with the same results. `PHONON_NATIVE=0` switches it off.

Machine learning (neural receivers, DeepJSCC) has its own venv with PyTorch + CUDA 12.8
(RTX 5060, sm_120), outside OneDrive: `%USERPROFILE%\.venvs\imgsound-ml` (`pip install torch
--index-url https://download.pytorch.org/whl/cu128`, then `requirements.txt`). The protocol
library must not depend on torch. `$ml` = that venv's python.exe; DIV2K photos in
`%USERPROFILE%\datasets\div2k` (downloaded, outside OneDrive). GPU training makes fan noise too: never during an audio test.

`desktop.py` (package `phonon_gui/`) needs `pip install PySide6 sounddevice`; its tests run
with Qt's offscreen platform and are skipped without PySide6.
Live listening saves everything heard ("Save audio", on by default; `audio_io.WavWriter`):
the GUI to `out/live/live_*.wav`, the Android app to its external files dir, fetched with
`adb pull /sdcard/Android/data/org.phonon.app/files/recordings ../out/live/phone`.
A failure seen live is then replayed on the PC (`decode.py` or the GUI's "Open recording").
Before and after a receiver change, `live_regress.py` replays all of them (each transmission of
a recording on its own) and `compare` lists what changed; recordings older than header v7 are skipped.
`compare.py` needs `pip install sstv` (SSTV test tool only).

Android app (`android/`): Kotlin + Jetpack Compose UI on the Rust core (since 2026-11-28,
docs/CORE.md 11 step 9): `core/phonon-jni` = the calls of the former Python bridge
(`python/tests/android_bridge.py`, kept for the parity tests) with the same names and JSON (`app.rs`
transmit / keys, `rxapp.rs` the receive screen, `lib.rs` the JNI glue), `Core.kt` /
`CoreReceiver` call it, `Pictures.kt` does the pixels (EXIF, scaling, grey, WebP, composing
tiles, partial WebP via ImageDecoder); the numbers come from the core (`picture_plan`).
Modem texts and versions: `core/phonon-jni/src/table.json`, written from Python by
`& $py ../core/phonon-jni/make_table.py` (test_core fails when it is stale).
`tests/test_core.py` runs the bridge and the JNI layer side by side (JSON, audio, events,
lamps, file_info). Live tests passed 2026-11-28 (`checkpoint-android-core-live`); the last
Chaquopy build is the tag `android-chaquopy-last` (Python 3.10 / numpy 1.23.3 / scipy 1.8.1
only matter for rebuilding it: the `%USERPROFILE%\.venvs\imgsound310` venv). Build and install (JDK 17, Android SDK in
`%LOCALAPPDATA%\Android\Sdk`, from `android/`): `.\gradlew.bat assembleDebug` (runs cargo-ndk)
-> `app/build/outputs/apk/debug/app-debug.apk`; `adb install -r` it over wireless debugging.
The redesign (docs/design: mockup `mockup/phonon_ui.html`, brief `REDESIGN_PROMPT.md`) moves both
apps onto ONE Compose Multiplatform UI in `android/shared` (commonMain = UI, `jvmCommonMain` = `Core.kt`,
the same JNI calls on Android and the PC) with two shells: `android/app` (its old screens, already on the shared `Core.kt`, audio and `SignalPlayback`, until the
new ones reach parity) and `android/desktop` (the PC app: `phonon_jni.dll` in its resources, no Python;
replaces the PySide GUI when done). From `android/`: `.\gradlew.bat :desktop:run` (the PC app),
`:shared:desktopTest` (the core in a plain JVM), `:desktop:packageMsi` (installer; needs WiX 3). UI v2 (the mockup's
look, ROADMAP "UI v2"): `android/shared/.../org/phonon/ui2` on the same models, chosen in Settings ->
Interface (`Settings.ui` = v1 | v2); IBM Plex fonts in `android/fonts` (OFL).
Compose Multiplatform 1.9.3 (built for Kotlin 2.2). Versions are pinned on purpose: AGP 8.13.2, Kotlin 2.2.21, Compose BOM 2025.10.01 (BOM
2026.x needs AGP 9.1 and compileSdk 37: do not upgrade without moving to AGP 9). `--systems codec2` needs
`libcodec2.dll` in `%USERPROFILE%\.venvs\codec2` (from the FreeDATA wheel, see
`bench_codec2.py`); Claude Code's auto mode blocks loading it, so the author runs that
command with `!`.

Library layout: `python/phonon/` has one module per layer (`image_codec`, `filedata` (files, text and voice messages; `voice` = Opus encode / decode, Android Ogg page repacking;
CODEC_FILE, LAYOUT_FILE; DESIGN 3.7, 3.8; `crypto` = optional passphrase encryption of the whole
wrapped file, Argon2id + XChaCha20-Poly1305 via PyNaCl 1.5.0 (`pip install pynacl==1.5.0`), DESIGN 3.9),
`signing` (Ed25519 signatures with a callsign, `keys.py`; DESIGN 3.10), `doppler` (Doppler pilot:
`PilotTracker` + `Dewarper`; air modes 7 kHz in a carrier notch, the audible receiver always dewarps;
DESIGN E16), `ultra` (near-ultrasonic
transverter: the ultra-* modems are narrow-band transmissions in a 400-3400 Hz baseband shifted up by
17 kHz; `pipeline.receive` = `receive_band` on the audio, then on the shifted-down copy; `StreamReceiver`
runs one `_BandReceiver` per band; `get_modem("ultra-*")` is the BASEBAND modem; DESIGN 3.11), `fountain`,
`packets`, `fec`, `sync`, `modem` (interface + `get_modem`), `modem_fsk`, `modem_ofdm`,
`pipeline`, `header`, `ldpc`, `audio_io`, `stream` (streaming receiver: decodes while the audio arrives), `rx_status` (the receiver's lamps + SNR bar for the GUI and the app; DESIGN E21), `echo` (late-echo canceller, a second-pass try: the room's echo beyond the prefix rebuilt from the decisions and subtracted; DESIGN E26)), plus `channel` (simulator), `measure` (BER,
packet loss, theory curves) `probe` (measures a real audio path) and `hwtest` (one-file hardware test). Hardware test
procedure and results: `docs/HARDWARE_TESTS.md`. `audio_io.load_recording` reads any
format (PyAV) at any rate and resamples to 48 kHz (stereo: the louder channel). `write_wav(...,
speaker="left"|"right")` writes a one-speaker stereo file (`--speaker` in encode/probe/hwtest). A new modem subclasses `modem.Modem`, is registered in
`get_modem`, and gets a FIXED id appended to `header.MODEM_IDS` (never reorder: the id
is on air; a removed modem leaves `None` in its place: acoustic-*, wide-* and wide-64qam since 2026-11-26). The segment header has its own modulation, `header-fsk4` (4-FSK 62.5 baud
with frequency hopping, `modem_fsk.HEADER_PARAMS`, 2.18 s); it is not a data modem and not in
`MODEMS`. Custom band (header v5): an OFDM modem name may end in `@LO-HI`
(`narrow-qpsk@1000-2000`, `modem.split_band` / `band_problem`: 100 Hz steps, must contain
1000-2000 Hz); the band travels in the header, everything else passes the full name through
(use `split_band(name)[0]` for rules by modem). Since header v4, 16QAM and air modes use a fast header instead (the same bytes in
`narrow-bpsk`, 0.24 s, `pipeline.uses_fast_header`); since v8 the air modems (own band) use
the AIR header (and the room modems since TX-7, E32) (`header.AIR`: 8 symbols air BPSK, 29 copies, 0.8 s; `uses_fast_header`
returns the kind False / True / "air", truthy = fast) and are read with frequency offset 0
(`pipeline.data_freq_offset`, E28); the preamble's blip direction (up = robust, down = fast
or air) tells the receiver which one follows. The receiver is settings-free;
`ProtocolParams` matters on the TX side. `pipeline.RxMemory` keeps partly received pictures by
image_id (GUI / app: one per run), so a later transmission of the same picture completes them;
`transmit_objects(more=r)` is a "Send more" round of new repair symbols; the GUI / app also
have a beacon (repeat until Stop). DESIGN 3.3. Experimental modems (test version, ids fixed
anyway): `air-64qam`, `air-256qam`, `air-1024qam` (E12: 1024QAM 53 kbit/s live over the air), and the analog picture modem
`air-analog` (`phonon/analog.py`: a line scan over OFDM, row groups in 12 bands of carriers, no
packets or FEC, the quality setting = % of each 32-pixel row segment's DCT coefficients sent;
`pipeline.receive` and `stream` branch on the header's modem; it replaced the DCT analog
narrow-analog / air-analog on 2026-11-26, ids retired). DESIGN 6, E3 / E4 / E15. GUI tests: Qt widgets must die in the GUI thread (`test_gui` fixture collects
garbage after each test; Job threads are named `workers.JOB_THREAD`).

When comparing modems, state the SNR reference: `average` (default) favours OFDM by its
PAPR; `peak` is what a peak-limited radio sees. Simulations should normally include a
clock error (`--ppm 30`), real devices always have one.

`pipeline.ProtocolParams` holds the transmission settings, chosen on the TX side
(`encode.py --modem/--mode/--grey/--fec/--rs-parity/--depth/--repair/--fm-comp`; defaults: narrow-bpsk (fsk4 before 2026-11-26),
whole, LDPC rate by modem (`pipeline.default_fec`: fsk4 7/8, BPSK/QPSK 1/2, 16QAM 2/3),
10 % repair, 30 s segments, interleaving depth by modem: `pipeline.default_depth`, 4, or for
a profile with `min_block_symbols` (air) enough codewords for that many OFDM symbols per
block; 0 / None = auto in the GUI, the app and `--depth`). RS-specific tests must pass `fec="rs"` explicitly; tests
of a specific layout pin `fec` / `repair_fraction` / `SYNC_INTERVAL_S` explicitly. The RX reads them from the
segment headers (`decode.py` only has `--no-erasures`).

Anything a port must reproduce bit-exactly (packet format, fountain coefficients,
interleaver order) is specified in the module docstring and locked by a test vector.
Test vectors must be computed by running code (ideally an independent
re-implementation), never typed in by hand.

Every new modem or FEC must be compared with `sweep.py` against the previous one. The
ideal-channel BER must match theory (`tests/test_channel.py`); if it does not, the
measurement is wrong, not the theory. SNR is always quoted in a 3 kHz bandwidth.

## Legal note

Before **any on-air test**, check the data-transmission rules for the specific band and
radio type. In Ukraine, martial-law restrictions apply. Encryption is not allowed on
amateur bands. Acoustic and cable tests do not transmit over the air.
