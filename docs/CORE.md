# Phonon: the native core (plan)

Status: **started 2026-11-28 in Rust** (the author's decision; stage plan in section 11). The protocol is developed in Python
(`python/phonon/`, the reference); Android runs the same Python through Chaquopy for
testing. That is too slow on a phone (the analog decoder, LDPC of the dense modes, the
streaming receiver at full rate) and drags 118 MB of Python into the APK. The native
core replaces the Python protocol code on both Android and the PC. Milestone M11 in
DESIGN.md; specification in [PROTOCOL.md](PROTOCOL.md); reasons in
[DECISIONS.md](DECISIONS.md).

## 1. Goals and non-goals

Goals:
- the same bits on air as the Python reference (every normative part of PROTOCOL.md);
- a receiver that decodes at least what the Python receiver decodes, on the same
  recordings, in real time on a mid-range phone;
- one code base for Android (NDK) and PC (Windows / Linux / macOS), callable from Kotlin
  and from Python (so the existing test suite can test it);
- no UI, no audio devices, no file system in the core.

Non-goals (stay on the platform): audio I/O (Oboe / AAudio, PortAudio / sounddevice),
image codecs (Android's WebP decoder, libwebp / Pillow on the PC), Opus (MediaCodec /
PyAV), the UI, key storage, files.

## 2. When to start

Decided 2026-11-28: **now, before the format freeze**. The phone is the bottleneck (a
10-minute live test took ~20 minutes to decode on it), so the port goes ahead with the
parts that will not change first (section 11). Protocol changes after that cost twice
(Python reference first, then the core); that is kept small by making the core
data-driven: an OFDM profile, a modem, a code rate are TABLE entries in the core as in
Python (`modem_ofdm` profiles, `header.MODEM_IDS`), so a new profile (e.g. a longer prefix
for distance) is a new row, not new code. New algorithms (SC-FDE, bit loading, learned
codecs) are developed and proven in Python first, then ported. The freeze checklist below
still decides when the format gets version 1.0:
1. PROTOCOL.md section 18 resolved, and [REVIEW-2026-11-26.md](REVIEW-2026-11-26.md)
   worked through.
2. The pending experiments that may change the format decided: strips (13b), SC-FDE
   (13c), a per-block marker for late join (C4 in DECISIONS), a picture codec beyond
   WebP (new codec id, not a format break).
3. All test vectors of PROTOCOL.md section 17 exist.
4. A set of **golden recordings** (live WAVs of every modem, rooms, phone <-> laptop,
   moving phone, ultrasound) with the expected result, stored outside git (they are
   large) with checksums in the repo.

## 3. Language

**Rust** (decided by the author 2026-11-28). The comparison that led to it:

| | Rust | C++ |
|---|---|---|
| Memory safety (a receiver parses untrusted bytes from the air) | yes, by default | by discipline |
| Android | cargo-ndk, JNI via `jni` / UniFFI (Kotlin bindings generated) | NDK native, JNI by hand |
| Python bindings for the test suite | PyO3 / maturin | pybind11 |
| FFT, linear algebra | RustFFT, ndarray / plain slices | pocketfft, KissFFT, Eigen |
| Existing C libraries (libsodium, libwebp, codec2) | via FFI (all have Rust crates) | direct |
| WebAssembly (a web receiver later) | first class | Emscripten |

Recommendation: **Rust** with a C ABI and generated Kotlin / Python bindings: the
receiver is a parser of hostile input, and the build for Android + PC + Python is the
simplest. C++ is the safer choice if a contributor knows C++ but not Rust.

## 4. Module boundaries (mirror the Python modules)

| core module | Python reference | notes |
|---|---|---|
| `hash` | fmix32 (fountain, modem_ofdm) | one function, used everywhere |
| `crc` | zlib.crc32, binascii.crc_hqx | |
| `rs` | fec.py (reedsolo) | own implementation of RS(255, k) + shortened + erasures |
| `ldpc` | ldpc.py | H construction (spec), systematic encoder, min-sum decoder; the hot spot |
| `interleave` | fec.interleave | trivial |
| `packet` | packets.py | |
| `fountain` | fountain.py | GF(2) elimination with bit-packed rows |
| `fsk` | modem_fsk.py | fsk4 + the hopping header modem |
| `ofdm` | modem_ofdm.py | TX exact; RX: channel estimation, timing, CPE, LLR weights |
| `sync` | sync.py | Costas + blip detector |
| `header` | header.py | |
| `doppler` | doppler.py | pilot tracker, dewarper (windowed sinc) |
| `ultra` | ultra.py | shift up / down (FIRs, overlap-save) |
| `analog` | analog.py | line scan TX / RX |
| `tx` | pipeline.transmit_objects | segments, parts, schedule, pilot |
| `rx` | pipeline.receive + stream.py | batch and streaming receivers, RxMemory |
| `layout` | image_codec.Layout | object numbering, tile boxes, send order (no codec) |
| `file` | filedata.py | wrap / unwrap, split into objects (crypto / signing via libsodium on the platform or in the core) |

### 4.1 One front end, a back end per profile

The receiver has ONE front end shared by every protocol (the preamble search and the
segment header: it cannot know what comes, the receiver has no settings; one detector,
one false-alarm rate, one CPU budget) and then, chosen by the header's modem id, a back end
per protocol: fsk4; OFDM with the profile's receiver strategy; analog; the ultra band's own
path (down-converter + its own band receiver). In the Python reference part of the
back-end logic is still generic (clock search, second pass, robust-header retries,
channel prior); the core makes it an explicit `RxStrategy` per profile (e.g. header
retries for room, HF tracking for narrow, Doppler / clock search for air), with no
format change (author's question, 2026-11-26).

## 5. API (sketch)

```
// Transmit: objects -> PCM (float32, 48 kHz, mono)
tx = Transmitter::new(params)                 // modem, fec, depth, repair, mode...
pcm = tx.build(objects, layout, codec)        // or tx.chunks() for long signals
pcm_more = tx.build_more(round)               // "send more"
airtime = tx.airtime(objects, layout)

// Receive: PCM in pieces -> events
rx = Receiver::new(options)                   // bands: audible, ultra; memory (RxMemory)
rx.feed(pcm_chunk) -> [Event]
rx.flush() -> [Event]
Event = Preamble{t, score, df, header?} | Layout{...} | Packet{obj, esi, k, block}
      | CodewordFailed{block} | Object{obj, bytes} | Partial{obj, bytes, length}
      | AnalogProgress{rgb?/planes} | Memory{...} | Done{result | reason}
```

The events are those of `pipeline.receive` / `stream.StreamReceiver` today; the
Kotlin UI already consumes them as JSON (`android_bridge.py`), so the app changes only
in `Py.kt` (the one glue file). Picture decoding stays on the platform: the core
returns object bytes (WebP) and, for analog, raw planes.

## 6. Performance targets (mid-range phone, one core)

- Streaming receiver, idle (preamble search on two bands): < 10 % CPU.
- air-16qam / air-1024qam while receiving: keeps up in real time with < 50 % CPU
  (LDPC: only undecoded codewords iterate; early stop; SIMD min-sum).
- Analog: the picture complete < 0.5 s after the body ends; progress every ~0.3 s.
- Fountain: K = 2048 solved < 50 ms (bit-packed GF(2) elimination).
- Transmit: a 30 kB picture built in < 0.2 s.

## 7. Bit-exact vs equivalent

- **Bit-exact** (byte for byte, or the same complex value per OFDM cell): every normative
  part of PROTOCOL.md: headers, FEC codewords, packets, fountain symbols, interleaving,
  scrambler, pilots, constellation points, the cell grid of every OFDM block, wrapped /
  sealed / signed blobs (except the zlib bytes and the random salt / nonce: policy), analog
  meta frame and value placement.
- **Float tolerance** (|difference| < 1e-9 of full scale): the SAMPLES of fsk4 / OFDM
  (without PAPR reduction, at the nominal RMS), preamble, pilot tone. They come from float
  math (FFT, sin); the reference and the spec agree to 6e-16 (`tests/test_spec.py`).
- **Policy with a mask** (any implementation that meets the stated filter / level): ultra
  shift-up FIR, PAPR reduction, AMPLITUDE, analog colour conversion and resizes.
- **Equivalent** (different numbers allowed, same results): PAPR reduction, every
  receiver algorithm. Judged on the golden recordings and the simulator: the core must
  decode at least every recording the reference decodes, and match its success-vs-SNR
  curves within 0.5 dB (`sweep.py`).

## 8. Porting order (each step tested before the next)

1. hash, crc, packet, interleave, fountain (vectors: fountain coefficients, packets).
2. RS and LDPC (vectors: codewords; decode tests with erasures / LLRs from Python).
3. OFDM and fsk4 TX (vectors: block samples per modulation, header modulations,
   preamble).
4. OFDM / fsk4 RX on blocks cut from the golden recordings (bytes and LLRs close to
   Python's; decode results identical).
5. sync + header (preamble positions and headers on the golden recordings).
6. Batch receiver (`receive`), then the streaming receiver (stream equals batch, as the
   Python tests require).
7. doppler + ultra (moving-phone simulations, live ultrasound recordings).
8. analog (E15 channels, live recordings).
9. Android: replace Chaquopy for the protocol (keep it as a fallback build until the
   core passes everything); the APK should drop from ~118 MB to a few MB.

## 9. Testing harness

- Python bindings of the core; the existing pytest suite runs against a backend switch
  (`PHONON_BACKEND=python|core`), so every test written so far tests the port.
- Cross tests: Python TX -> core RX and core TX -> Python RX through the simulator for
  every modem and channel model.
- Fuzzing of every parser (headers, packets, wrapped / sealed / signed blobs, analog
  meta) with random and mutated input: none may crash or allocate without bound.
- CI: Linux + Windows + an Android emulator (ARM64 image or a device farm).

## 10. Risks

- **LDPC encoder**: resolved (REVIEW 2.2): defined by H alone (pivots = columns not in the
  span of earlier ones; all H full rank), no elimination order involved.
- **numpy-specific behaviour** hidden in the reference: `round()` is banker's rounding in
  Python 3 (on-air values now use integer formulas, REVIEW 2.4), inclusive `cumsum` for
  phases (PROTOCOL 4), `array_split`. A new `round()` on an on-air value is a bug.
- **Unbounded paths**: the receiver limits of PROTOCOL 16.3 come first; do not port a path
  that allocates from an on-air number without its limit.
- **Float differences** between platforms in the TX path: keep TX bit-exactness checks
  at a tolerance where the math is float (ultra FIR, pilot), exact where it is integer.
- **Scope creep**: the core must not grow features the Python reference does not have;
  new features go into Python first.

## 11. Work plan (2026-11-28)

Each stage ends with a commit, its tests green, and a line in this section ("done
YYYY-MM-DD, commit"). A stage that the next session picks up starts by reading this
section.

**Stage 0: tools** (once, on the author's PC; ~30 min, mostly downloads).
- Rust via rustup (`winget install Rustlang.Rustup`), stable toolchain, MSVC target.
- Microsoft C++ Build Tools (the MSVC linker Rust uses on Windows; `winget install
  Microsoft.VisualStudio.2022.BuildTools` with the "Desktop development with C++"
  workload, ~3-6 GB).
- Android NDK through the existing SDK (`sdkmanager "ndk;27.x"`, ~1 GB) and
  `cargo install cargo-ndk`; Rust targets `aarch64-linux-android` (the phone) and
  `x86_64-linux-android` (emulator).
- `maturin` in the main venv (builds the Python module of the core).
- Done 2026-11-28: rustc 1.100.1, VS 2022 Build Tools, NDK 27.2.12479018 (unpacked from
  Google's zip: the SDK's sdkmanager is blocked on this PC), cargo-ndk 4.1.2, maturin 1.16.
  Smart App Control had to be switched off (it blocked Cargo's build scripts).
  `CARGO_TARGET_DIR` (user environment) points outside OneDrive: build output is GBs.

**Stage 1: workspace and the format-stable leaves** (porting order 1).
- `core/` at the repository root (beside `python/` and `android/`), a Cargo workspace:
  - `core/phonon-core/`: the library (no I/O, no allocation from on-air numbers
    without a limit), modules as in section 4;
  - `core/phonon-py/`: PyO3 bindings, built with maturin into the venv as
    `phonon_core`;
  - later `core/phonon-ffi/`: the C ABI + UniFFI Kotlin bindings for Android.
- Modules: `hash` (fmix32), `crc`, `interleave`, `packet`, `fountain` (bit-packed GF(2)).
- Tests: Rust unit tests against the vectors of `tests/vectors.json` (read at test time,
  never copied by hand), plus Python tests that run the same inputs through
  `phonon` and `phonon_core` and compare.

Done 2026-11-28: `hash`, `crc` (CRC-32, CRC-16-CCITT), `interleave`, `packet`,
`fountain` (bit-packed elimination: K = 1500 solved in 0.01 s vs 0.42 s in Python).
The `packet` and `fountain_repair_symbol` vectors match; `python/tests/test_core.py`
compares every function with the reference on random input (23 tests). The
`interleaved_block` vector needs RS codewords: checked in stage 2.

**Stage 2: FEC** (porting order 2). `ldpc` (H construction, encoder, min-sum decoder with
early stop; SIMD later) and `rs`. Equal codewords to Python for every rate; the decoder
equal to Python's on the same LLRs (decode success identical, iterations close).

Done 2026-11-28: `ldpc` (H built by the normative steps, encoder, min-sum decoder in
the reference's float order: the same bits, failures and iteration counts as numpy) and
`rs` (reedsolo's algorithm step by step: the same result also beyond the capacity). All
vectors of section 17 for these layers match (rs_codeword, interleaved_block, ldpc_*);
tests/test_core.py 33 tests. One 48-codeword block: 2x faster at a good SNR, 8x where
codewords fail (50 iterations); the Python list -> Rust copy still costs part of it.

**Stage 2b: the first phone win, before the whole receiver is native.** Python on the
phone stays the receiver, but its hot spots call the core through **ctypes** (in
Chaquopy's standard library; no Python wheel for Android needed): the core is built with
`cargo ndk` as a `.so` with a small C ABI (`ldpc_decode`, later `ofdm_demod`, `echo`),
put into the APK's jniLibs, and `phonon` picks it when present (a backend switch with
the Python code as fallback). FIRST measure where the phone's time goes (profile the
receiver on the PC with the 50 cm recording; scale by the phone's ~3x slowdown) so that
the first native function is the one that matters.

Done 2026-11-28 (LDPC): `core/phonon-ffi` (C ABI, `phonon_ldpc_decode`, all cores in
parallel threads), `python/phonon/native.py` (ctypes loader; `ldpc.decode` uses it when
present, `ldpc.decode_python` is the reference), `core/build_native.py` (PC build into
`phonon/_native/`), the Gradle task `buildRustLibs` (cargo-ndk, arm64-v8a + x86_64, into
the APK). The app's top line says "native core on / OFF". Profile of the streaming
receiver on the 50 cm live recording (PC, s per s of audio, before -> after): air-16qam
0.12 -> 0.11, air-64qam 1.58 -> 0.24, air-1024qam 5.0 -> 0.54, air-4096qam 8.1 -> 0.92;
before, LDPC was 85-91 % of the time. Next hot spots: the soft QAM demapper
(`modem_ofdm._soft_demap_cfg`, now ~35 % on 4096QAM) and the Doppler dewarper's sinc
interpolation (`doppler.read_sinc`). 493 tests pass with the native core on.

Then (same day): the soft / hard QAM demapper (two nearest levels per Gray subset instead
of all: the same floats), the dewarper's sinc reading, the SNR estimate's nearest-level
search, all native (ABI 3). 4096QAM at 50 cm on the PC: 8.1 -> 0.56 s per s of audio. The
whole 10-min 50 cm recording (`abtest check fast`): 19 min -> 1 min 53 s, per-row table
identical; live_regress python vs native: 0 transmissions differ; 502 tests pass.

**Stage 3, started 2026-11-28:** `ofdm` (profiles and modulations as tables, the
transmitter with PAPR reduction: all 8 `ofdm_*` vectors match; every OFDM modem incl.
custom bands within 1e-9 of Python, test_core.py) and `ofdm_rx` (demodulate_block, step by
step as the reference; clean loopback of every modulation decodes).

Later that day: `ofdm_rx` wired in (`phonon_ofdm_demodulate`, ABI 4): OfdmModem.
demodulate_block runs natively for a standard profile with the default receiver settings
(else Python: subclasses such as the analog modem, profiles registered at run time,
experiments switching NOISE_WEIGHTING ...). Outputs within 1e-14 of numpy; the 50 cm
recording's table identical; 524 tests pass. 4096QAM at 50 cm: 0.39 s per s of audio
(8.1 in the morning). `signals` (4-FSK TX / RX, preamble, Doppler pilot, ultra shift-up),
`header` (fields, encode / decode with the receiver limits, the three kinds' TX) and
`tables.rs` (filter taps generated from Python by `core/make_filter_tables.py`, a test keeps it
current): 24 of the 28 vectors match (left: analog x3, wrapped_file).

Night 2026-11-28 (commits 0271d69 .. fd11ec1; the session ran out of its limit before
this section was updated): the 4-FSK receiver, `sync` (the preamble search: coarse search,
joint lag / offset refinement, tone turn, blip timing and kind; equal to
`sync.find_all_preambles` down to 0 dB and on a live recording), the header receiver for
the three kinds (`header.demodulate` equal from 30 to -8 dB) and `doppler` (PilotTracker +
Dewarper, within 1e-10 of `doppler.dewarp`, whole or in pieces). Checked through the PyO3
module only: not yet in the C ABI, so the receiver still ran them in Python.

Done 2026-11-28 (day), ABI 5: wired in through the C ABI (`phonon_find_preambles`, a
dewarper handle `phonon_dewarper_*`, a pilot tracker handle `phonon_tracker_*`):
`sync.find_all_preambles` (48 kHz), `doppler.dewarp` / `doppler.make_dewarper()` (used by
`stream`) and the ultra band's tracker in `ultra.Downconverter` run natively when the
library is there; `*_python` are the references (`find_all_preambles_python`,
`dewarp_python`, the Python classes). Measured first: the Rust preamble search was SLOWER
than Python's (its refinement ran 34 linear FFT correlations of 65536 points); now one
circular correlation of length >= the segment (enough for "valid" outputs) with the
segment's spectrum computed once, and the Costas pattern by phasor rotation per tone: one
preamble 78 ms (Python) -> 17 ms. Streaming receiver on 3 min of the 50 cm recording (PC):
0.153 -> 0.109 s per s of audio; what is left in Python is < 15 % of the time. The header
receiver and the 4-FSK receiver stay unwired: they do not show in the profile.
tests/test_native.py: native == Python for these (16 tests).

Then (porting order 7): `ultra` (Downconverter: high-pass by FFT overlap-save, as the
reference, complex mix, low-pass, Doppler undo, cubic reading). The C ABI has one
front-end handle for both bands (`phonon_frontend_*`, kind dewarp / ultra);
`ultra.make_downconverter()` (stream) and `ultra.to_baseband` run natively, within 1e-9
of the Python class. A first direct-FIR version was measured slower than numpy's FFT and
replaced. Streaming receiver on the 50 cm recording: 0.099 s per s of audio.

Then the last four vectors: `analog` (the meta frame, training values, block lengths:
the parts of the analog modem a port must reproduce; the modem itself comes with the
receiver) and `filedata` (wrap / unwrap / split / safe_name; flate2 on the C zlib, as
Python's zlib module, so level 9 gives the same bytes; libz-sys builds for Android with
the NDK). All 28 vectors of vectors.json match. safe_name / wrap / unwrap / split equal
to Python on 410 stress names (test_core.py).

**Stage 3 continued: the receiver in Rust (porting order 6), in steps:** 3a the chain after
demodulation (FEC block -> packets -> fountain objects), 3b the segment decoder (blocks,
clock, offset, channel prior, second pass + `echo`), 3c `receive_band` (preambles,
headers, postambles, parts, RxMemory), 3d the streaming receiver, 3e the analog modem.

3a done 2026-11-28: `rx.rs` (fec_decode_block, ObjectState, RxState.add_codeword with the
live events, RxMemory, channel_prior). test_core.py feeds a real two-object
transmission's blocks with noisy soft bits through both: the same messages, corrected
counts, events, counters, object data and prefixes for rs / ldpc / ldpc23 / ldpc12.

3b done 2026-11-28: `segment.rs` (RxModem = OFDM or 4-FSK, SegmentDecoder: step with the
offset fix, clock search, first-pass prior and timing tracking; finish = second pass) and
`echo.rs` (rebuild, impulse response as sum conj(X) Y / sum |X|^2 over scipy's Welch
segments: the density scaling cancels in csd / welch; cancel). test_core.py wraps
pipeline._decode_segment so every segment the real receiver decodes is decoded by both
on a fresh state: the same events (block SNR to 1e-9), counters and raw blocks on six
simulated channels (clock error, noise, a room tail beyond the prefix) and on the live
50 cm recording (air-64qam: 92 codewords lost after the echo canceller in both).

3c done 2026-11-28: `receiver.rs` (receive: dewarp, then the ultra band; receive_band:
preambles, headers with the kind / ultra rules and the robust retries, postambles moved
to their segment's start, parts, segment grid and inferred segments, clock line or
preamble + postamble guess, RxMemory, the result). The analog branch answers "not in the
native core yet" (3e). test_core.py: core.receive == pipeline.receive (every result field,
every event in order) on simple, RS, a long transmission with a lost and a missed
preamble, hybrid (two parts), a multi-object fsk4 file, ultra, a postamble segment,
silence / noise, and two transmissions through RxMemory; and on 15 live windows (the 50
cm recording in 30 s windows, phone recordings). PC speed: 10-30 % faster than the
Python receiver with its native parts (the heavy parts were native already); the point
is a receiver without Python for Android.

3d done 2026-11-28: `stream.rs` (StreamReceiver with the two bands, the reference's state
machine: idle search, header wait, segments while the audio arrives, next segment /
part / picture, inferred segment after a lost preamble, cut-off rule, postamble end and
late join, the final batch pass with the news filter). Receiver states are shared
(`rx::SharedState` = Rc<RefCell<RxState>>) because the reference's RxMemory hands out the
SAME object the live session holds: the batch pass resets its counters in place, and the
live result depends on that. The main part is kept by its parameters (Python's
main_params), not by an index. test_core.py: core.StreamReceiver == stream.StreamReceiver
fed the same pieces (every event in order, each "done" with its result and source) on
seven simulated cases and on 3.5 min of the live 50 cm recording (identical up to its
analog picture, stage 3e).

3e done 2026-11-28: `analog.rs` (row groups, DCT, variances, SoftCast gains, channels and
cells, meta frame, transmitter, receiver with its clock search and LLSE estimate, lost
channels filled) wired into the batch and streaming receivers; `image.rs` (RGB <-> YCbCr,
PIL's BOX / BILINEAR resampling in its fixed point, PNG via the `png` crate); OFDM's
modulate_block split (bits -> grid, `modulate_grid`), `demodulate_values` returns the
equalised points and weights the analog receiver uses. test_core.py: from the same row
groups the same meta frame, grid, preview and signal, every partial and final picture
(groups to 1e-6, SNR); picture <-> planes within 2.5 levels of PIL; the receivers equal on
simulated analog pictures (finished, cut off, lost) and on the live 50 cm recording with
its analog picture. 575 tests pass.

**Stage 4: the transmitter in Rust** (done 2026-11-28): `tx.rs` (TxParams with the
defaults by modem, schedule, send order, object repairs, parts: hybrid preview and "send
more", the blocks, segments with headers, postamble, lead-in tone, FM pre-emphasis
compensation, air pilot / ultra shift-up, the timeline, airtime). test_core.py: the
signal within 1e-9 of pipeline.transmit_objects, the same timeline and airtime on 13
setups (single, several segments, fsk4 file, two hybrid pictures, spread scheduling,
uneven QAM, postamble, custom band, lead-in + FM, ultra, send-more round 2).

**Step 9 part A** (done 2026-11-28, plan approved by the author: A Rust for what the app
still took from Python, B a JNI layer with the bridge's calls, C Kotlin on it with a
Chaquopy build flavour kept as a fallback until the live tests pass, D checks): `crypto.rs`
(Argon2id + XChaCha20-Poly1305, RustCrypto crates = libsodium's standards; the test vector
matches byte for byte), `signing.rs` (Ed25519, key file / trusted keys as text, trust
status and text), `filedata` opens sealed / signed files (need / wrong passphrase / bad,
as the reference) and encodes them, `peek`; `rx_status.rs` (lamps, need_db, text);
`picture.rs` (Pillow's thumbnail size, tile borders, preview size, plan of
encode_layers, object labels; the pixels stay with the app: Bitmap on Android); `ogg.rs`
(compact_ogg, same bytes). The "block" event now carries modem and FEC as in Python.
test_core.py: both directions for crypto, every trust status, every file kind with and
without seal / signature, random event runs for the lamps, 38 sizes x 4 boxes x 7 modes
for the geometry. 109 core tests pass.

**Step 9 parts B and C** (done 2026-11-28): `core/phonon-jni` (cdylib for the APK +
rlib for the PC tests): `app.rs` = android_bridge's transmit calls and keys (modem table
from `table.json`, written from Python by `make_modem_table.py`), `rxapp.rs` = its Receiver (one
World behind a Mutex holds every receiver and the shared RxMemory; events are taken one by
one under the lock and handed to Kotlin without it, since the listener calls back),
`lib.rs` = JNI (`callStr` / `callBytes` with a JSON array of arguments and byte arrays,
`rxNew` / `rxFeed` / `rxFeedWav` / `rxFlush` / `rxCallStr` / `rxCallBytes` / `rxFree`;
errors and panics become a RuntimeException). The core gained `wav.rs` (read / write WAV,
scipy's resample_poly filter exactly), `TxParams::label` / `airtime_for_blocks`,
`segment_label`, and the preamble event's blip direction. Kotlin: `Core.kt` replaces
`Py.kt`, `Pictures.kt` replaces Pillow (EXIF, halving + bilinear, BT.601 grey, WebP,
compose with ImageDecoder for partial parts); Chaquopy is gone from the build; the APK
has the id suffix `.core` until the live tests pass (the last Chaquopy build stays
installed: tag `android-chaquopy-last`). test_core.py runs android_bridge and the JNI
layer side by side: every static call, keys (one side's files read by the other), files
and pictures with every build setting incl. sealed / signed (JSON equal, audio within 1
LSB: the signals agree to 1e-12), the receive screen on a sealed + signed message, a
hybrid picture cut off then completed from memory, an analog picture and a 44.1 kHz
stereo WAV (events, lamps after every piece, file_info, parts). Analog TX from the app's
RGB: planes within the documented 2.5 levels, so its audio is checked by decoding it.

**The PC apps on the core** (2026-11-28): `phonon/rust_core.py` maps pipeline.receive,
pipeline.transmit_objects and stream.StreamReceiver to the PyO3 module (samples as bytes;
results and events converted back to the reference's objects and keyword arguments);
`pipeline.USE_CORE`, set by `rust_core.enable()` in desktop.py / encode.py / decode.py and by
`live_regress.py --core`. The PyO3 receivers and RxMemory share one lock (RX_LOCK) and take
&self (the GUI makes a receiver in one thread and feeds it in another; PyO3's per-object
borrow flag refused the GUI's `receiving` while feeding); the GIL is released while
decoding. tests/test_rust_core.py: results, events, errors, memory, a receiver fed from
another thread equal to the reference; GUI tests pass with the core on; live_regress core
vs reference: 0 differences. Left: pipeline.receive on the core reports its events at the
end (a file's progress in the GUI shows at once when done).

**Step 9 part D, live** (2026-11-28, tag `checkpoint-android-core-live`): the core app
("Phonon core") on the S23+ next to the laptop: laptop -> phone a picture (air-qpsk; air-16qam
SNR 22.5 dB, 48/48), a text message, a file (byte-equal), a sealed message (wrong passphrase
refused, the right one opens it), an analog picture (carrier SNR 28.9 dB); phone -> laptop a
picture built on the phone (air-16qam, 48/48, decoded by decode.py on the core).

The `.core` id suffix and the old (Chaquopy) app were retired the same evening: the app is
"Phonon" (`org.phonon.app`) again, on the core.

**Where it stands (2026-11-28 night):** porting order 1-9 done and live-tested; the
Android app and the PC apps run on the core, Python is the reference and the place for
experiments. Before the release: one UI for both (Compose Multiplatform) and installers
(ROADMAP, release goal).

**Classic SSTV** (2026-11-29, ROADMAP 25, DESIGN E30): `sstv.rs` = `phonon/sstv.py` line by
line (40 modes, transmitter, receiver: VIS / extended VIS / no VIS, AFC, slant, SNR from the
sync pulses, the SNR-adaptive pixel window). The colour conversion is written out in both
(full-range JPEG YCbCr, not PIL's tables) so they agree. PyO3: `sstv_modes`,
`sstv_transmit` (RGB at the mode's size), `sstv_receive`; `tests/test_core.py -k sstv`: the
same audio to 1e-5 for 9 modes, the same pictures (at most 2 levels on a few pixels),
mode, timing, tuning and SNR (1e-6) clean, noisy and without a VIS. Speed: PD 120 (126 s
of audio) 1.3 s vs Python 4.2 s, single thread; most of it the 255-tap input filter (an FFT
filter if the phone needs it). Next: the JNI calls, a live SSTV receiver in the stream.

**Stage 3 and on (the original plan):** porting order 3-9 (section 8): modems TX, modems RX, sync + header,
batch and streaming receiver, doppler + ultra, analog; then Android without Chaquopy for
the protocol. The pytest backend switch (section 9) runs the whole suite against the
core as it grows.

Rules for the port:
- (Until 2026-11-30: Python stays the reference; the core never gets a feature Python does
  not have. Superseded by section 12: the core is the reference, Python is for experiments.)
- Every on-air table (modem ids, profiles, code rates, constellations) has ONE source of
  truth; the core gets a test that compares its tables with Python's.
- `unsafe` only in the FFI layer; parsers fuzzed (`cargo fuzz`) before the Android switch.
- The author is new to Rust: code commented where Rust idioms are not obvious (ownership,
  `Result`, iterators), and every stage says how to build and test it.

## 12. The stability rework (2026-11-30 .. 12-03)

The ported core behaved like the numpy prototype it was copied from: whole arrays, work
redone from scratch for every new piece, nothing bounded. Fine on short tests, not in an
app that listens for hours. The rework (DECISIONS H, the rules in [RULES.md](RULES.md)):

| plan | what | main commits |
|---|---|---|
| A | memory and blocking of the receiver: feed >= 100 ms, incremental fountain, preamble ring, raw store in the source format + spool, post-processing in windows on its own thread, segment second pass on its own thread, results once, buffer trimmed, file mode for replays | 21272d8 .. f158000 |
| B | speed: LDPC layered normalized min-sum (0.8) in 8 f32 lanes; front-end benchmarks (the incremental search B3 waits for phone measurements) | a3830bd, 0496c1a, 16bc736 |
| C | audits and fixes: JNI threads (C1), neural size cap 480p and decoder thread (C2), cancel flags (C3), Kotlin recorder / workers / picture thread (C4), transmitter readers and airtime (C5), sealing and receiver caps (C6) | 324ef39 .. 164e1a9 |
| E | transmitters stream: size limits by speed dropped (E1), lazy coding + ultra table + FM scale (E2), auto-build (E3), neural preview off the Send path (E4), analog and SSTV generated while read (E5, E6) | e35c337 .. 23f4fa3 |
| after | analog receiver memory (7b5ea9a, eefe150, b5d0141, 0b7579c), SSTV live buffer 16-bit (16bbb57), small defects (b2584d1, 07163f6, 6c5d61c, d41cff7) | |

Tools made for it (`core/phonon-core/examples/`): `stream_regress` (live recordings and
simulations through the streaming receiver, `compare`, `trace`, `PHONON_HEAP`,
`PHONON_REALTIME`, `PHONON_SPOOL`, `PHONON_NO_RX`, `--only`, `--grid`), `tx_check` (the
transmitter's audio hashes and speed), `ldpc_bench`, `front_bench`, `fountain_bench`,
`constellation`; the channel simulator `channel.rs`.

Still open (ROADMAP): the live checks with a new APK (Kotlin progress + Cancel of the
post-processing, a call while listening, unplugging the USB audio adapter, 8K) and a
checkpoint tag. (The four Python `test_core` tests that compared event lists with the old
reference now judge the outcome: 2026-12-03.)
