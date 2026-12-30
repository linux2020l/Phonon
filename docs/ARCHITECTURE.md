# Architecture

**What**: the layers of Phonon's code, what each owns and must not do, where the threads
are, how the layers talk, where the code is, and the agreed changes to this structure.
**Read** before adding a module, a thread, a binding or an app feature that crosses a
layer. **Not here**: the on-air format ([PROTOCOL.md](PROTOCOL.md)), why each decision was
taken ([DECISIONS.md](DECISIONS.md)), how work is done ([RULES.md](RULES.md)), the history of
the port to Rust ([history/core-plan-2026-11.md](history/core-plan-2026-11.md), cited in
the code as "core plan N").

Updated 2026-12-04 (agreed with the author in the architecture discussion of that day).

## 1. Layers

```
┌──────────────────────────────────────────────────────────────────────────┐
│ shells      apps/app      Activity, Listen/TransmitService, pickers   │
│             apps/desktop  the PC window (Main.kt)                      │
├──────────────────────────────────────────────────────────────────────────┤
│ UI          shared/ui        Compose screens, one set for both platforms │
│             shared/ui2       UI v2: the shell, Receive, the kit (Kit2)    │
├──────────────────────────────────────────────────────────────────────────┤
│ models      RxModel, TxModel (ModemList: the list of modems, Airtimes),  │
│             ChannelModel: screen state, threads, the                    │
│ (Kotlin)    core's handles; Audio, ChunkPump, RxQueue, LatestWorker,     │
│             Playback, Pictures; Core.kt = the one door to the core       │
├═══════════════════════════════ JNI ══════════════════════════════════════┤
│ binding     phonon-jni: the API by name for Kotlin, plus the PC's        │
│ (Rust)      platform: Windows file dialogs, WASAPI loopback, caption     │
├──────────────────────────────────────────────────────────────────────────┤
│ API         phonon-api: Station (home, keys, the receivers' shared       │
│ (Rust)      memory), Transmitter, Receiver, the modem table, the probe,  │
│             the neural networks (ONNX, tract); json.rs = it by name      │
├──────────────────────────────────────────────────────────────────────────┤
│ protocol    phonon-core: the whole protocol, TX and RX; no files, no     │
│ (Rust)      devices, no UI                                                │
└──────────────────────────────────────────────────────────────────────────┘
beside:  python/   the CLI, the lab (sweeps, experiments, tools) and the format check
                   from PROTOCOL.md's text, on the core through phonon-py (the CLI
                   through phonon-api, as the apps)
```

| layer | folder | owns | must not |
|---|---|---|---|
| protocol | `core/phonon-core` | the protocol's state: transmitter plans, receivers, RxMemory, the caps on on-air numbers | open files or devices, know about Kotlin / Python, keep global state, start a thread outside the list in section 4 |
| API | `core/phonon-api` | what a shell does with the core, typed: a `Station` (home folder, keys and trusted keys on disk, the memory of unfinished pictures its receivers share), `Transmitter`s, `Receiver`s, the modem table, the probe, the ONNX networks; `json.rs` = the same by name for the bindings | decide protocol behaviour (that belongs in the core), keep process-wide state (one exception: the networks, the core's decoder hook is process-wide), do long work under a lock shared by handles (RULES 1, DECISIONS I1) |
| bindings | `core/phonon-jni`, `core/phonon-py` | one `json::Session` each (the app's or the Python process's), the conversion of arguments and events; jni also the PC's platform: dialogs, loopback capture, window caption | hold app logic (it belongs in phonon-api) |
| models | `apps/shared/src/jvmCommonMain` (`org.phonon.app`, `*Model.kt`) | threads, the lifetime of each core handle, the audio devices, files the user picks | call the core or do heavy work on the UI or microphone thread (DECISIONS H5) |
| UI | `apps/shared/src/*/org/phonon/ui` | nothing but what is on screen | call `Core` directly, block, start threads |
| shells | `apps/app`, `apps/desktop` | the platform's entry point, permissions, system pickers (`UiHooks`) | hold app logic (the old Android screens still do: I5) |
| Python | `python/` | the CLI, the lab (`sweep.py`, experiments, hardware tools), `tests/test_spec.py` (the format from PROTOCOL.md's text, checked against the core) | be what the apps run; hold a second implementation of the protocol (being removed: I4) |

One rule across all of them: the receiver has no settings (DECISIONS A2), so nothing above
the core may need to tell it what is coming.

## 2. The core's rules

- **No I/O.** The core takes and returns bytes and samples; files, devices, clocks and
  dialogs are above it. Audio kept for post-processing goes to an `AudioStore` whose chunks
  the caller places (`store.rs`; the app spools them to disk).
- **Bounded.** Every size read from the air has its cap before it allocates (PROTOCOL 16.3,
  DECISIONS A5); every queue has a bound; long signals are built and read in pieces
  (`tx_stream.rs`, `stream.rs`, DECISIONS H2 / H3).
- **The reference.** The core is the reference implementation (DECISIONS H1): a change is
  judged by `stream_regress` ("not worse" on every live recording and the simulations),
  the on-air format by `vectors.json` and `test_spec.py`.
- **Bit-exact vs equivalent** (what a second implementation, including Python, must match):
  - *bit-exact*: every normative part of PROTOCOL.md: headers, FEC codewords, packets,
    fountain symbols, interleaving, scrambler, pilots, constellation points, the cell grid
    of every OFDM block, wrapped / sealed / signed blobs (except the zlib bytes and the
    random salt / nonce), the analog meta frame and value placement;
  - *float tolerance* (|difference| < 1e-9 of full scale): the samples of fsk4 / OFDM
    (without PAPR reduction, at the nominal RMS), preamble, pilot tone;
  - *policy with a mask* (any implementation meeting the stated filter / level): the ultra
    shift-up FIR, PAPR reduction, AMPLITUDE, the analog colour conversion and resizes;
  - *equivalent* (other numbers allowed, results judged): every receiver algorithm.
- **No `round()` on an on-air value** (Python rounds half to even, Rust does not; RULES).
- **A new modem** is a table row where it can be (an OFDM profile, a rate), has a row in `modems.rs` (what it
  can do: DECISIONS H6, never read out of its name), gets a fixed id
  appended to `header.MODEM_IDS` (PROTOCOL 16, DECISIONS C6), a vector, and a
  `stream_regress` run against the previous modem.
- **One front end, a back end per modem.** One preamble search and header reader for
  everything (the receiver cannot know what comes); the header's modem id picks the back
  end: fsk4, OFDM, analog / neural, the ultra band's down-converter. Not yet done: the
  per-profile receiver strategy as an explicit `RxStrategy` (header retries for room, HF
  tracking for narrow, clock search for air); today these are branches in `segment.rs` and
  `receiver.rs`.

## 3. Data flow

**Transmit** (`tx.rs` plans, `tx_stream.rs` builds while it plays):

```
content (picture WebP / file / text / Opus voice; wrap, seal, sign: filedata, crypto, signing)
 -> objects + layout (picture.rs: tiles, preview)          app: pixels, WebP, Opus
 -> packets (packet.rs, CRC, ids) -> fountain (fountain.rs)
 -> FEC (ldpc.rs) + interleaving -> modem (ofdm.rs, signals.rs fsk4, analog.rs,
    jscc.rs, ultra.rs, sstv.rs) -> preamble + headers (sync.rs, header.rs) -> PCM pieces
```

**Receive** (`stream.rs`, the streaming receiver; `receiver.rs` is the batch one for files
and tests):

```
PCM >= 100 ms per feed -> front end: preamble search (sync.rs), Doppler / ultra
(doppler.rs, ultra.rs), header (header.rs)
 -> segment decoder (segment.rs: ofdm_rx.rs, wiener.rs (the channel), demap.rs, echo.rs, second pass)
 -> FEC -> packets -> fountain objects (rx.rs), whole? (whole.rs) -> events (StreamEvent)
 -> RxMemory: unfinished pictures, kept across transmissions while the app runs (at most 8,
    64 MB beside the one being received)
 -> after Stop: post-processing in windows over the stored audio (store.rs)
```

The M-FSK modems (experimental, PROTOCOL 19) have no preamble or segments: `stream_mfsk.rs`
listens beside the bands on the raw audio (`mfsk.rs` detectors, one per mode) and feeds the
same rx.rs objects, memory and events.

Events go up as they happen; pictures and files are decoded to pixels above the core.

**Video** (DECISIONS E15) is a file for the pipeline. Making one: the platform's reader (`openMovie`: Media Foundation in
`phonon-jni/movie.rs`, MediaCodec on Android) -> frames -> `video.rs` `Encoder` (AV1, stretches of 2 s) -> an `.ivf` file.
Playing one while it arrives: rx.rs reports the known parts -> `video.rs` `Player` in the core -> `VideoModel` (Kotlin) shows
the frames by its clock.

**The live camera** (DECISIONS E17). Sent: `PhoneCamera` (Camera2) -> `CameraModel` (Kotlin; the pace) -> `PhoneAv1` (the system's encoder; without one `OnePass` in the core) -> `live.rs` `Sender` (blocks and sound on its own thread) -> the player reads `live_read`.
Seen: `stream.rs` `next_live` (each piece from the one before) -> `live.rs` `Watch` (the blocks) -> `Shower` (decodes) -> `LiveModel` (Kotlin; the pace: a constant delay, E18).

## 4. Threads and ownership

**Receive** (one listening session):

```
"recorder" (platform)  reads only, offers blocks; the system's buffer holds 1 s on both
  -> SoundClock counts what the system dropped before that (less sound than time)
  -> ChunkPump  bounded (2 s), a dropped block is counted, never silent
  -> "decoder"  RxQueue joins blocks to >= 100 ms -> Core.rxFeed -> core stream.rs
                   core threads: phonon-second (segment second pass)
                                 phonon-post   (post-processing after Stop, cancellable;
                                                and the look back: the audio before a
                                                transmission's first header heard, RX-33)
                                 phonon-neural (neural picture decoder)
                 events -> RxListener on "decoder" -> RxModel -> UI thread (Main)
  "picture"     LatestWorker: draws the picture being received, newest request only
```

Each session (a listening, an opened recording) has a receiver of its own, made on its own thread and
passed along as a value; `RxModel.receiver` only says which one the screen shows, and an event of
a session that was replaced is dropped. "Decode" while listening is refused with words. The recorder
is a `PcmSource`, so a test gives RxModel its own sound (`RxRig`, `ListenTest`).

A listening nobody needs ends by itself (`IdleStop`, asked by "decoder" after each piece; its
clock is the sound heard): nothing received and the app not used for the time in Settings.

**Transmit**: `LatestWorker`s "encode", "airtimes", "neural-preview", "build" (the newest
setting wins, one at a time) -> Playback ("signal-prepare" / "signal-build" read PCM
pieces) -> "player" (platform). `TxQueue` sends queued files on
"tx-queue" with a transmitter and player of its own (`QueueTransmitter`).

**Other**: one-shot jobs (save-as, save-file-as, trust, open-sealed, save-wav,
net-rates, probe-analyse, neural-load, report-zip) run on `Jobs`, one pool of 2 threads with a queue of
16 that refuses when full (I8); the self-test's waits are timers on the UI scope. Threads
of their own are only long-lived loops (player, recorder, decoder, file-decoder, ChunkPump,
tx-position, tx-queue, incoming, the PC title bar) and `LatestWorker`s. In the core, the LDPC
decoder splits a block across cores inside one call (`thread::scope`), `cancel.rs` serves
the post-processing.

**Bug reports**: `AppLog` keeps the last 200 events and errors in memory (any thread, one
short lock; a repeat folds into a count) and goes into `crash.txt` (`CrashReport`) when the
app dies. Settings -> Report a problem (`ReportDialog`) shows `BugReport.diagnostics`
(version, system, audio settings, the log, the last crash; `scrub` removes the home folder,
the account name and the callsign), copies it and opens a GitHub issue form
(`.github/ISSUE_TEMPLATE`); the last `live_*.wav` goes out as a zip through
`UiHooks.shareFile` (Android: FileProvider `report/` only; the PC: Explorer). A 0.x version
shows `BetaNotice` once per version.

**Files on disk**: what must not be lost (received files, settings, keys) is written beside its place and
renamed when whole: `writeWhole` (`Files.kt`; `write_whole` in phonon-api). A save that failed is
shown on the card and tried again. The recordings limit deletes only what the recorder named itself
(`live_YYYYMMDD_HHMMSS.wav`). One copy of the PC app per data folder: `OnlyCopy`, a lock on `phonon.lock`.

**Who owns what**: a Kotlin model owns its core handle from `rxNew` to `rxFree` and the
threads that use it; phonon-api owns the receiver's state behind the handle; a binding's
session owns the station (home folder, keys, the receivers' shared memory) and the
transmitters by handle (plus one without a handle, for the Python CLI); the networks are the process's (phonon-api `nets.rs`). A handle is used by
one feeding thread; other threads only ask for its status.

**Locks** (DECISIONS I1): each receiver handle has its own lock, held for one call; the
table of handles is locked only to find one; the memory of unfinished pictures and each
picture's state are `rx::Locked` (`Arc<Mutex>`), locked for one step. Order: the memory
before a picture's state. No `unsafe` holds any of this together.

## 5. How the layers talk

- **Kotlin -> Rust**: JNI, all through `Core.kt` (`org.phonon.app.Core`; the JNI function
  names follow that class, so it keeps its name and package). On the wire the calls go by
  name with JSON (about 50 names in phonon-api `json.rs`, the platform's few in phonon-jni
  `lib.rs`); the JSON is phonon-api's typed results serialized (serde). In Kotlin they are
  typed (I2 step 3): `CorePictures`, `CoreKeys`, `CoreModems`, `CoreProbe`, `CoreStation`,
  `CoreNets` (`Core.kt`), `CorePc` (desktopMain; the file dialogs through `PcDialogs`), the transmitter `CoreTransmitter`
  (a handle: `txNew` / `txFree`) and the receiver `CoreReceiver` (a handle:
  `rxNew` / `rxFeed` / `rxFlush` / `rxFree`) with events through `RxListener`, parsed by
  `RxEvent.parse`; the classes in `CoreTypes.kt` mirror the serde structs and
  `CoreContractTest` holds the two sides together. `Core.str` & co. are `internal`: the
  shells cannot call by name.
- **Python -> Rust**: `phonon-py` only (PyO3 module `phonon_core`). The CLI goes through
  the apps' calls (`phonon/app.py`, the same names as `Core.kt`), the lab tools through
  the protocol functions (`phonon/measure.py`, `phonon/recordings.py`).
- **Errors**: a core error comes up as an exception with the core's message; nothing is
  swallowed (RULES 1).

## 6. Code map

**Rust** (`core/`, a Cargo workspace):
- `phonon-core`, the protocol. Transmitter `tx.rs` + `tx_stream.rs`; streaming receiver
  `stream.rs`, batch receiver `receiver.rs`; below them `segment.rs` (segment decoder),
  `echo.rs` (late-echo canceller, E26), `rx.rs` (FEC -> fountain objects), `whole.rs` (which packets
  belong together, when a picture is complete: DECISIONS D7), `rx_status.rs`
  (lamps, SNR bar, E21); `modems` (what each modem can do, H6); `sync`, `header`, `ofdm`, `ofdm_rx`, `demap`, `signals` (fsk4,
  preamble, pilot), `mfsk` + `stream_mfsk` (the experimental M-FSK modems, PROTOCOL 19), `doppler`, `ultra`, `resample`, `ldpc`, `rs`, `interleave`, `fountain`,
  `packet`, `crc`, `hash`, `filedata`, `crypto`, `signing`, `ogg`, `picture`, `image`,
  `jbig2` + `bilevel_picture` (black-and-white documents, DECISIONS E12),
  `av1` (AV1 pictures by dav1d, patched: `core/third_party/dav1d`, DECISIONS E8) +
  `analog` (analog modem), `jscc` (neural framing), `sstv` (classic SSTV, E30), `probe`
  (channel probe), `store` + `wav` (audio store, WAV bytes), `cancel`, `profile` (stage
  timers), `tables` (filter taps from `core/make_filter_tables.py`), `channel` (simulator).
  Examples: `stream_regress`, `tx_check`, `constellation`, benches ([COMMANDS.md](COMMANDS.md)).
- `phonon-api`, the typed API (I2): `station.rs` (home, keys, signatures), `transmitter.rs`
  (content, build, the signal read in pieces), `receiver.rs` (events, parts, file, lamps),
  `modems.rs` (+ `table.json` generated by `make_modem_table.py`), `pictures.rs`,
  `probe.rs`, `nets.rs` (ONNX), `spool.rs` (audio chunks on disk), `json.rs` (by name).
- `phonon-jni`, the JNI glue over `json.rs` (`lib.rs`) and the PC's platform:
  `dialogs.rs`, `loopback.rs`, `window.rs`.
- `phonon-py` (PyO3), Python's only way into the core.

**Apps** (`apps/`, Gradle, Compose Multiplatform; named `android/` until I6):
- `shared`: `commonMain` (strings, theme, the app frame), `jvmCommonMain` (`Core.kt`, the
  models, the screens, both platforms), `desktopMain` / `androidMain` (audio, pictures,
  files per platform), `desktopTest` (unit, layout, recomposition budget, monkey tests).
- `app`: the Android shell (`NewUiActivity`: permissions, pickers, the listening service,
  voice; the screens are all in `shared`).
- `desktop`: the PC shell (`phonon_jni.dll` in its resources, no Python).
- `models/*.onnx` + `models.sha256`: the neural modems' networks, checked by both builds.
- `fonts` (IBM Plex, OFL), `brand`.

**Python** (`python/`, no protocol of its own: everything on the core through `phonon-py`):
`phonon/` = `app` + `pictures` (the apps' calls, as `Core.kt` / `Pictures.kt`), `measure`
(sweeps), `recordings` (transmissions in a recording), `channel` (lab simulator),
`hwtest`, `probe`, `voice`, `audio_io`, `versions`, `ROOT` (the repository's folder);
`tools/` (the CLI and the hardware tools), `lab/` (sweeps, simulator, comparisons,
`lab/experiments/`), `tests/` ([COMMANDS.md](COMMANDS.md)). `pyproject.toml` makes
`phonon` importable from all of them (`pip install -e .`).

## 7. Agreed changes (2026-12-04)

The author's answers to the architecture discussion; the reasons are in DECISIONS group I,
the order in [ROADMAP.md](ROADMAP.md) 1.

| id | change | status |
|---|---|---|
| I1 | Receivers stop sharing one global lock: each handle its own state and lock (`rx::Locked`); the shared RxMemory locked only for a moment | done 2026-12-04 |
| I2 | A typed core API (`phonon-api` crate: handles, no globals), `phonon-jni` and `phonon-py` thin wrappers over it; the JSON = its typed results serialized + a Kotlin contract test (option A) | steps 1 + 2 done 2026-12-04 (crate, thin bindings); 3 (Kotlin classes + contract test) done 2026-12-04 (3a receiver, 3b transmitter, 3c keys, 3d modems + probe, 3e the rest + events, calls by name internal); 4 (a transmitter per TxModel / TxQueue) done 2026-12-04 |
| I3 | `phonon-ffi` removed; Python reaches the core through `phonon-py` only | done 2026-12-04 (I4 step 3) |
| I4 | Python only on the core: the CLI, the lab and `test_spec.py` stay; the Python protocol (TX and RX), the PySide GUI and the finished experiments go | done 2026-12-04 (every tool on the core, the Python protocol, `phonon-ffi` and the unused `phonon-py` wrappers removed; the core's comments cite the spec) |
| I5 | The old Android screens are removed after a parity list | done 2026-12-04 |
| I6 | `android/` renamed `apps/` (it holds the PC app too) | done 2026-12-04 |
| I7 | `python/` split into CLI and lab (`tools/`, `lab/`) | done 2026-12-04 |
| I8 | One-shot Kotlin jobs (save-as, trust, open-sealed, probes) on one bounded executor | done 2026-12-04 (`Jobs.kt`, JobsTest) |

## 8. Known gaps

- No fuzzing of the parsers (headers, packets, wrapped / sealed / signed blobs, analog
  meta) yet; the caps are tested by unit tests only.
- No CI: the checks of RULES 2 run on the author's PC.
- Performance targets (a mid-range phone, one core), not all measured on a phone yet:
  idle listening on two bands < 10 % CPU; air-16qam / air-1024qam in real time with
  < 50 % CPU; an analog picture complete < 0.5 s after its end; fountain K = 2048 < 50 ms;
  a 30 kB picture built < 0.2 s.
- The neural networks are process-wide (phonon-api `nets.rs`): the core calls the decoder
  through a process-wide hook (`jscc::set_decoder`). Two stations in one process share them;
  making them a station's needs the core's receiver to take a decoder (I2, later).
