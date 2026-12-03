# Roadmap (status 2026-12-04)

What is done, what is next, and what was tried and rejected. Details and numbers
are in [DESIGN.md](DESIGN.md) (section numbers below); this file is the short list.

## Release 1.0 vs 1.x (agreed 2026-11-29: ship first, then grow)

Everything below stays planned; this only says what the first release waits for.

| 1.0 (must) | 1.x (after the release) |
|---|---|
| new Compose screens (21, mockup v9), EN + UK | callsign outline / shadow / fonts |
| classic SSTV, main modes (25), Try harder for SSTV | neural codec, bigger DeepJSCC (19, 23) |
| | neural models on an NPU (below) |
| | receiver mode Auto / Phonon / SSTV (SSTV only: a more sensitive no-VIS search) and an SSTV view when SSTV arrives (manual mode, Try harder, slant, its picture history; no packet map); one Receive screen with auto-select, the two receivers stay technically separate (sstv::Live beside the Phonon receiver) (the author, 2026-11-29) |
| | MMSSTV Engine (JE3HHT's SSTV DLL, Windows only, freeware with its own terms) as a REFERENCE in the SSTV tests on the PC (decode the same recordings, compare), never shipped: our GPL-3.0 does not allow bundling it. Only if we cannot match it: a licence change / exception, the author's decision (2026-11-29) |
| | SSTV test corpus: live recordings of several encoders (MMSSTV, phone apps, QSSTV), a live_regress for SSTV, compared with Robot36 / MMSSTV decoding the same (the author tests SSTV by hand meanwhile) |
| | Android loopback (maybe never): AudioPlaybackCapture (Android 10+) could receive a WebSDR playing in the phone's browser, but needs the screen-capture consent each time and apps may forbid capture; a rare use on a phone. The PC has it (WASAPI loopback, 2026-11-29) |
| channel test, basic verdict (24) | |
| airtime estimate, crop, simple callsign | |
| system requirements, About, dated names, auto-save | |
| packet map with the FEC-margin gradient (the author: in 1.0) | |
| performance presets from a benchmark (the author: in 1.0) | |
| spectrum plot, waterfall speed, colour schemes (the author: in 1.0) | |

## Done on 2026-11-25 / 26

| Item | Result | DESIGN |
|---|---|---|
| Files and text messages (PC, GUI, app) | live both ways, bit-exact | 3.7 |
| Custom band (`narrow-qpsk@1000-2000`, header v5) | through a 1000-2000 Hz SSB filter | 4.2 |
| Modem pruning: acoustic-*, wide-*, wide-64qam removed (ids retired) | 12 modems left | 4.2 |
| Soft-bit weights per carrier (E7) | live recordings 768 -> 431 failed codewords | 6.1 E7 |
| Header v6: total_blocks + 2 reserved bytes | "blocks a-b of N, ~s left" | 6.1 |
| Android: listening with the screen off (foreground service) | live, deep Doze: picture complete | - |
| Voice messages (Opus 6 kbit/s; Android Ogg page repacking) | live both ways | 3.8 |
| 256QAM / 1024QAM (experimental ids) | **live over the air: 1024QAM 4K photo at 53.4 kbit/s net** | 6.1 E12 |
| 4096QAM (experimental); LDPC decoder 2x faster (only undecoded codewords iterate) | sim: from ~48 dB, clean BER 1e-2 from the DAC limit | 6.1 E12 |
| Near ultrasound `ultra-bpsk ... ultra-256qam` (17.4-20.4 kHz, transverter; experimental) | sim: 0.5-5.9 kbit/s net; not live yet | 3.11 |
| Analog line scan `air-analog` replaced the DCT analog (porridge live) | sim: same airtime, +4-9 dB on lost bands / rooms | 6.1 E15 |

## Done on 2026-11-28: the protocol in Rust (docs/CORE.md 11)

| Item | Result |
|---|---|
| Native hot spots through the C ABI (ABI 5): LDPC, demappers, OFDM block, preamble search, dewarper, ultra downconverter | streaming receiver on the PC 0.153 -> 0.099 s per s of audio; on the phone ("native core on") |
| All 28 test vectors in Rust | match |
| Receiver in Rust: segment decoder + echo canceller, batch, streaming | equal to Python event by event, incl. the live 50 cm recording |
| Transmitter in Rust | signal within 1e-9 of Python on 13 setups |
| Analog modem in Rust | equal from the same row groups; picture planes within 2.5 levels of PIL |
| Android on the core (step 9): crypto, signing, files, lamps, picture geometry, Ogg, WAV in Rust; `phonon-jni` = the bridge's calls; Kotlin `Core.kt` + `Pictures.kt`; no Chaquopy | equal to android_bridge.py side by side (JSON, audio within 1 LSB, events, lamps, file_info); APK "Phonon core" installs next to the old one |
| PC apps on the core: `rust_core.enable()` in desktop / encode / decode, `live_regress --core` | equal to the reference (test_rust_core, GUI tests, live_regress 0 differences) |
| Live tests of the core app (picture, text, file, sealed, analog, phone -> laptop) | all passed (`checkpoint-android-core-live`); `.core` suffix and the Chaquopy app retired |

## Studied and NOT adopted (keep the reasons)

| Idea (source) | Why not | DESIGN |
|---|---|---|
| FM line scan like SSTV, 12 channels in parallel (author's idea) | 2-4x the airtime for the same quality, smears in rooms; the same line scan over OFDM won | E15 |
| Faster 4-FSK for FM, 500-600 baud (review) | narrow-bpsk is faster at the same thresholds; same code loses 6-12 dB | E8 |
| Soft-decoded header (polar) (review) | the header never fails first; where it fails, the preamble fails too | E9 |
| Uneven QAM across the air band (Wi-Fi 8 UEQM) | same speed-for-SNR line as the uniform modes | E10 |
| DCM (Wi-Fi 6) | a repetition code; LDPC 1/4 would be stronger; codewords already span all carriers | - |
| Subband puncturing with a mask (Wi-Fi 7) | one-way: the sender cannot know the receiver's noise; custom band + E7 cover it | - |
| Zadoff-Chu preamble (LTE) | chirp: frequency offset becomes timing error (why we left chirps); sounded like a siren | - |
| Decision-directed noise estimate (E7 variant) | lost badly on HF fading | E7 |

## Next (in this order unless decided otherwise)

**Core stability rework (2026-11-30 .. 12-03, DECISIONS H, CORE.md 12, RULES.md): code done.**
No new features until it is closed (the author). Left:
- a new APK and the live checks: Kotlin progress + Cancel of the post-processing, a call
  while listening, unplugging the USB audio adapter, 8K pictures, Open recording streamed
  on the phone;
- then a `checkpoint-*` tag (TX-6 / RX-12);
- (done 2026-12-03: the four old `tests/test_core.py` tests judge the outcome, not the
  event order: `_stream_not_worse`, `_rx_both`; the whole file passes, 144 tests.)
- (done 2026-12-03, 37f0293: the neural models are in git; both builds check them against
  `android/models.sha256`.)
- B3 (faster preamble search) waits for measurements on the phone.

**UI rework (from 2026-12-04, the author: "fix the UI like the core"; RULES.md 5).** UI v2
below is paused meanwhile. Audit with numbers (`UiAuditBench`, `PHONON_AUDIT=1`), then one
fix at a time, before/after, on both platforms:
- C3 done: the crop editor works on a draft (Done applies it once, Cancel drops it), is a
  mode of its own, nothing is encoded or built while it is open; the packet map keeps its
  place (dimmed while a change is built); "Crop after picking" off by default
  (`cropAfterPick`). Tests `CropDraftTest`, `CropLayoutTest` (Compose UI test: the old rule
  moved the editor's Done from y 567 to 244 when a build finished).
- C1 done: the PC microphone came in 250 ms bursts (Java Sound's 1 s line buffer: 85 % of
  the blocks in bursts, gaps up to 266 ms; the waterfall, level and status jumped 4x a
  second). Now a 100 ms line and `ChunkPump`: the microphone thread only reads, the work
  on each block runs on "recorder-work" (both platforms), bounded, a drop counted and shown.
  After: 0 bursts in 60 s, gaps median 26 / max 79 ms, nothing lost. The phone: the
  recorder logs its timing at Stop (`adb logcat -s System.out`), to be read on the next APK.
- C2 done: the waterfall: a ring of samples (the old code shifted the whole FFT buffer by
  one per sample), window and cos/sin tables, no allocation per row: 43.1 -> 3.1 ms per
  second of sound at FFT 8192 (14x), the same rows as before (`WaterfallTest` against the
  old code kept in the tests). Its state is read while drawing, so a row redraws the
  picture without composing the waterfall again (`WaterfallDrawTest`, `UiCounters`).
- C4 done: Receive's changes go to the UI thread in one ordered queue, applied together at
  most every 50 ms (every event was a UI-thread run of its own: 566 for a Full HD picture
  on air-256qam, ~280 a second while a recording decodes; now 16); the core's status at
  most every 100 ms while listening (forced at the end). `RxBudgetTest` holds the budget:
  at most one UI-thread run per 50 ms of decoding.
- Layout check done (automated UI testing, step 2): `LayoutStabilityTest` walks Transmit
  (PC 1400x900, phone 412x900) and Receive (a picture, a file) through their states, set
  in the models without the core, and fails when an element with the same text moves or
  changes size (report + a PNG per state in `build/reports/layout-stability`). It found 8
  (L1-L8), fixed: the dimmed packet map lost its row spacing (L1); the phone's progress /
  note / packet map pushed the column (L2: one fixed status slot, the map last); four
  picture buttons squeezed Paste on a phone (L3: they wrap, Crop always there); the PC
  toolbar's Crop came and went (L4); the SNR text and progress line came with the header
  (L5: lines kept); Open recording vanished while listening (L7: Listen | Open WAV… in
  one row); the picture area vanished for a file (L8: it stays and names the file).
  Accepted: the preamble log (last card) moves as results arrive above it (L6); the phone's
  crop editor shifts what is under it. Checked: the old C3 rule fails it (Done -323 px).
- Composition budgets done (step 4): `RecomposeBudgetTest` counts, with Compose's own
  tracer (no counters in the app), the composable calls one frequent change costs
  (playback position, level, status, a packet, a log line, the picture, one airtime, a
  quality step), each with a budget (~1.5x measured) and functions that must not run.
  Fixed on the way: one airtime composed the whole modem list (189 -> 15 calls: a row
  reads its own value through derivedStateOf; a SnapshotStateMap read wakes every reader),
  a status every lamp segment (145 -> 46: LampStripOf skips equal lamps), a quality step on
  the phone the whole content section (273 -> 102: QualitySlider). Checked: the old row
  read fails it (195 > 25).
- Monkey done (step 3): `MonkeyTest` opens the whole app (every screen, the real core) and
  clicks enabled elements in a fixed-seed order, types into fields now and then, changes
  screen every 25 steps; it fails on an exception in the UI or any thread, and stops if
  anything plays or listens (a deny list keeps sound, the microphone, the clipboard, links
  and the language out). 300 steps per window in the suite; `-Pmonkey=2000 -PmonkeySeed=N`
  for a hunt. Found: "Copy my key" threw out of the click when the Windows clipboard was
  busy (now said on the card; `KeysCopyTest`). Also: the Kotlin tests wrote into the
  author's ~/Phonon (now `build/test-home`), a JVM per test class (shared models), and a
  race in RxBudgetTest (an old result ended its wait).
- Next (automated UI testing): a UI test with every new feature; Settings, Keys, Channel and
  Transmit's text / voice / file / queue states into the layout check.

**Queued for after the rework (the author agreed, 2026-12-02/03):**
- transmit: drag and drop, a Paste button (text, picture, files), many files one after
  another as separate transmissions, archiving (to discuss);
- receive: a live constellation view (the author, 2026-12-03, after SDR++'s TETRA
  demodulator; design to discuss first). The core already has the equalised points
  (`--example constellation`, `constellation.py` draws them offline). Sketch: the stream
  receiver emits a small, capped "constellation" event per OFDM block (a decimated sample
  of <= ~256 points + the modulation + the block's SNR), only while the UI asks for it
  (no cost otherwise); the Compose receive screen draws it on a Canvas with the ideal
  grid and a short fading persistence; FSK shows its tone energies instead, the analog
  modem nothing. Placement (the author, 2026-12-03): the receive screen already has the
  FFT, so the constellation is an OPTION in Settings (what the panel shows: FFT or
  constellation), not a second panel, plus a quick switch by tapping the panel (agreed).
  Live, block by block while the audio arrives (the first pass's points). Open: rate (a few per second), whether the SNR bar /
  lamps go beside it.
- the receiver's memory for very large files: completed objects on disk (~335 MB at the
  largest 81 MB file, DECISIONS H2). Measure the transmitter's own share for such a file;
- dropouts in the dense QAMs;
- FT8-style ideas (a branch);
- an audit before the repository goes public;
- simulation:
  - hundreds of rooms (pyroomacoustics) DONE (DESIGN E32, RX-13, TX-7); measured room
    impulse response sets not yet;
  - before the two-radio stage, a radio model: VOX attack and squelch tail, FM below
    threshold with discriminator clicks DONE in `channel.py` (DESIGN E33: fm_rf,
    fm_rf_wide, --cnr / --vox / --tail-ms). Found and fixed (RX-14, DECISIONS C10):
    the stream receiver's flush did not search the end of a file. A port to
    `channel.rs` only with the author's yes;
- radios: acoustic coupling through the two 433 MHz handhelds, then a cable, then two-way
  modems in branches (half-duplex first);
- an SDR receiver to measure the radios.
- **UI v2 = the mockup's look** (the author, 2026-12-04: "the old mockup is prettier"). The
  artifact the author pointed to is our own mockup (`docs/design/mockup/phonon_ui.html`).
  Plan agreed: a second set of screens in `org.phonon.ui2` on the SAME models (`TxModel`,
  `RxModel`, `SettingsStore`), a Phonon component kit from the mockup's CSS (IBM Plex Sans
  + Mono, cards with a thin line, own segments / switches / fields, buttons with icons,
  accordions with a summary, scope captions and kHz axis, a big airtime clock, preset
  cards), switched in Settings ("Interface: current / new") on both platforms, so both can
  be compared on one device and the better parts taken from either. The author's own UI
  decisions stay (lamp strip beside the waterfall, PC tabs in the title bar, compact
  meters, picture on the left, the PC Transmit layout, the modem list with airtimes, the
  queue, the Channel screen). Tag `ui-v1` before it starts; while v2 is built the old UI
  gets fixes only; the loser is deleted once the author chooses. Order: kit + Receive,
  then Transmit, Settings, Keys, Channel. Mockup items still missing in the app (the
  2026-12-04 comparison): status pill (Idle / Listening / On air), values under the lamps,
  SNR margin line, preset cards with their airtime, the clean-receiver time, the
  one-speaker reminder by the presets, tile grid over the received picture, signature card
  (shield icons, fingerprint, "another key" case), the kv table under the preamble log,
  lead-in tone (VOX) and FM pre-emphasis switches on Transmit, sending defaults and Reset
  in Settings, Try harder, the FEC-effort packet map (1.0, below).
  **Step 1 done (2026-12-04):** the kit (`ui2/Kit2.kt`: Plex bundled from `android/fonts`,
  cards, buttons with icons, segments, switches, accordions, scope, status pill), the shell
  (`Shell2.kt`) and Receive (`ReceiveScreen2.kt`); Settings -> Look and language ->
  Interface switches; the other screens are the current ones in Plex. Next: the author
  compares, then Transmit v2.
- **packet map with the FEC-margin gradient: in 1.0** (the author, again 2026-12-04), after
  Receive v2. Needs a per-codeword "how hard the LDPC worked" from the core (a new capped
  event, Rust + Python reference + test_core parity) and the advice to the sender ("LDPC
  3/4 would have done"); design first.

**Ideas kept from session notes (moved here 2026-12-04, so a new session sees them):**
- ultra-* receive much worse live than their audible twins (ultra-256qam fails, ultra-64qam
  only close): measure first (probe over 17-20.4 kHz on the phone + laptop: speaker / MEMS
  response, tweeter beaming, Doppler and clock error 8x in Hz), then decide fix or label
  "short range";
- a two-way automatic channel test that picks the modem: after the probe, a turn-taking
  exchange on the most robust modem, the receiver sends back the fastest modem the channel
  carries, the transmitter offers it as a button; pauses for radios without VOX; needs a
  small "link report" format (protocol change). Per-band bit loading can ride on the same
  exchange (the receiver reports notches; E23 modems exist);
- a typed core API instead of call-by-name + JSON, each receiver its own state, so other
  shells and community mods can embed the core; new modems must never break anything (the
  regression harness is the gate);
- neural modems: a "repeats" setting (2-4x, the receiver averages: +3 dB per doubling);
  later a model with more values per picture;
- LDPC normalisation 0.8 vs 0.75: re-check on new live dense-QAM recordings (so far 0.8
  better on 2 recordings, 0.75 on 1);
- room-* modems against heavy reverberation (E32: room-16qam data limited by late echo
  above ~-13 dB): TX changes allowed there (longer prefix, other carrier spacing);
- the header kind as a parameter (needs the kind read carried through the segment layout);
- a compact packet map in the waterfall's place when the waterfall is off.

**Neural modems in both apps (next, the author 2026-11-29; DECISIONS F3):** two modems
`air-jscc-c16-ml` and `air-jscc-h16-ml` (E27's models) in a "Neural" tab of Transmit, the
receiver finds them alone. Steps: (1) export both to ONNX (fp16), run them in the core with
tract (Rust, MIT / Apache), CPU; (2) the framing of `experiments/e27_deepjscc/live.py`
(preamble, header, meta frame, body; live-tested) into the Python reference and the core,
new modem ids, PROTOCOL.md + vector; (3) Transmit / Receive; (4) a build -> receive test
with a PSNR floor. Later: a model trained down to 0 dB (`--snr 0 45`), the NPU.
Done 2026-11-29: `air-scan-analog` renamed `air-analog`; Transmit tabs Phonon (digital +
the analog) / Neural / SSTV / ★. **Neural modems in both apps (2026-11-29, first version)**:
ONNX export (fp16, tract == onnxruntime), the framing in the reference (`phonon/jscc.py`,
PROTOCOL 12.4, ids 30 / 31) and the core (`jscc.rs`, the same signal and decoder input:
test_core), the networks in phonon-jni (`nets.rs`, models loaded on first use), Transmit
(Neural tab, the newer h16 first; the preview = the decoder without noise) and Receive (the
receiver finds them alone); NeuralTest: both modems through the core's receiver, received vs
preview 29.5 / 37.3 dB on a clean signal. Open: live test; speed on the phone (CPU, one
thread); TX_VERSION / RX_VERSION with a live_regress compare; the models' place in git;
a model trained down to 0 dB.

**Long tests (next, the author 2026-11-29; `-Plong`, run by hand, ~30-60 min):** an 8K picture
built and received in full on air-1024qam (~33 min of audio); a 10-20 MB file built and
received, compared byte for byte; the receiver's peak memory on an hour-long signal (the
phone!); the same with a clock error (--ppm 30). Done so far: BigBuildTest (1080p / 4K / 8K
build on all 20 modems, auto-tiled) and LoopbackTest (-Pbig: every modem build -> receive at
quality 90 within 120 s of airtime, a 4K auto-tiled picture through the fastest modem).

**Release goal (the author, 2026-11-28):** after the full release Phonon installs like any
ordinary app, on the phone and on the PC: an APK / store build and a Windows installer
(`.exe`), no Python or libraries to install. Route: (1) now, the PC GUI's library runs on the
Rust core (Python stays the reference and the place for experiments); (2) before the
release, one UI for both in Kotlin / Compose Multiplatform on the core (Android + desktop
JVM, packaged as an installer): a UI change is made once, both apps stay the same. Not
before the protocol settles (the Python GUI is handier while it changes).

1. ~~E11 analog picture under receiver AGC~~ done: ceiling ~21-23 dB PSNR, little loss at low SNR (DESIGN E11). Follow-up: per-symbol gain for the analog body.
2. ~~**Robust header in a reverberant room**~~ DONE (E14, receiver only): the preamble's
   timing lands 9-10 ms late there; retries 2-10 ms earlier read 24/24 headers from 0 dB.
   Left: the room-bpsk DATA in that room (~10 % codewords lost even at 30 dB) and the
   fast header + air modes (never at 2 m there).
3. **SC-FDE / DFT-s-OFDM** (review; 3-5 dB lower PAPR): a plan first, then approval.
   Easiest route: DFT precoding on top of the existing OFDM; pilots become pilot symbols.
4. **USB-C audio on Android**: reopen the stream on device disconnect / reconnect;
   needs a USB audio interface for the live test.
5. **Codec2 voice** (1.2-3.2 kbit/s, 2-5x smaller than Opus): native build for Android
   (NDK); on the PC the FreeDATA libcodec2.dll (the author runs those commands).
6. ~~**Default modem**~~ DONE 2026-11-26: narrow-bpsk (was fsk4).
7. **Old recordings**: the receiver reads header v6 only; replaying v4 recordings needs the
   d0fe4b7 code (a worktree). Optional: read old headers too.
8. **Before freezing the format**: review packet / header / segment layout once more;
   modem id rules agreed 2026-11-27 (PROTOCOL 16.2a, DECISIONS C6): remove the retired ids
   and renumber in a fixed order, experimental modems to 200-254;
   then the native core (C/C++ or Rust) for Android and PC (M11).
9. **Real radios**: two walkie-talkies, then HF SSB, after checking the rules for each band.
10. **Encryption** (DONE 2026-11-26 except the live test, DESIGN 3.9; optional, off by default): AEAD with a passphrase, only where
    legal; signing without encryption as the amateur-band alternative.
    Agreed 2026-11-26: real end-to-end encryption, right after the clean-* profiles. Plan: encrypt the whole object (WebP / file / text / voice) before the fountain code, so FEC, RxMemory and Send more stay unchanged; AEAD (ChaCha20-Poly1305 or AES-256-GCM), key from the passphrase by a memory-hard KDF (Argon2id / scrypt) with a random salt; a flag in the object so the receiver asks for the passphrase; ~44 bytes overhead. Off by default, a warning that it is illegal on amateur bands.

11. **Near ultrasound live** (DESIGN 3.11): done for ultra-bpsk (nearly inaudible, robust,
    speech next to it costs nothing; only a moving phone broke packets -> Doppler pilot,
    simulated: no losses up to 0.63 m/s). Next: live test of the pilot; ultra-256qam
    passed badly (needs ~24 dB). The air modes got the same pilot (E16, 7 kHz): no losses
    moving up to 0.63 m/s, unchanged standing still and in the measured rooms.
13. **From LRPT (Meteor-M), agreed 2026-11-26**, in this order: (a) air Doppler pilot DONE
    (E16); (b) strips DONE 2026-11-26 (mode "strips": 1 x N, top down, GUI / app / encode.py);
    (c) SC-FDE experiment (radio: +3-5 dB peak-limited; acoustics may lose 0-3 dB); (d) a
    frequent sync word: replaced by the postamble (DONE, DECISIONS C4).
14. **Review 2026-11-26** ([REVIEW-2026-11-26.md](REVIEW-2026-11-26.md)): P1 DONE (spec
    fixes, limits, newer-version message, test_spec, test vectors); P2 DONE (header v7 with
    postamble + round, 7 kHz notch everywhere, signed v2 with time, integer formulas, analog
    fmix32 training + aligned blocks, strips). P3: lead-in tone for VOX DONE in the library
    and the GUI / app (switch off / 0.5 / 1 s) DONE, timing fix DONE. Experiments
    (DESIGN E17-E19, 2026-11-27): deeper air depth alone made dropouts worse -> E19 per-
    symbol soft-bit weights DONE (receiver; air dropouts, HF fading better); depth stays.
    ACE rejected; clip target 4 dB for BPSK / QPSK (~1 dB at equal peak) to check for
    16QAM+ / FM / HF. Next: irregular LDPC, SC-FDE. Chase combining and beacon rounds
    with new symbols: in the native core, beacons to be discussed.
    The live dense-QAM "regression" of 2026-11-26: not the pilot, not the code (DESIGN
    E16, live check); the author's runs had another playback response (cause open); the
    pilot's loudness is still open.
    2026-11-27: `live_regress.py` (replay of every live recording) and E22, the first
    pass borrows the earlier blocks' channel (short blocks; DONE, receiver only).
    E23: per-band QAM on the measured live channel: +0 % while 1024QAM fits, +19-22 %
    where it fails (lowest band 64QAM); a finer code-rate ladder +12 %. Proposal: an
    experimental soft-low-band 1024QAM modem id + live A/B (waits for the author).
    E24 (RX-8): receiver 3.9x faster on live 1024QAM (cheaper clock search, LDPC), same results.
    E25 (neural receiver go / no-go): better channel estimate only +0.5 dB, residual Gaussian,
    no speaker compression; the live 1024QAM error IS echo beyond the 18 ms prefix (-27 dB).
    E26 (RX-9): that echo canceller in the receiver (second pass). Then DeepJSCC
    (E27, learned analog picture modem vs air-analog / SSTV; GPU venv imgsound-ml ready).
15. **Receiver structure** (author's question 2026-11-26, CORE 4.1): one shared front end
    (preamble + header), a back end per protocol: make it an explicit strategy per profile
    in the core; to think over.
12. **Analog line scan live** (E15): laptop <-> phone, headset mic too; then a per-symbol
    gain correction (fast AGC: 19 vs 23 dB). Live display while receiving: DONE (4 strips grow at once).
16. **Source coding and learned modems** (agreed with the author 2026-11-27; before the
    format freeze where normative). The target set:
    - Pictures, digital (packets, LDPC, CRC, fountain: the received picture is exactly the
      sent one): a codec choice of WebP (as now), a **neural image codec** (learned
      compression, Balle hyperprior / ELIC family: ~20-40 % smaller at the same quality in
      the literature) and a **lossless** codec (WebP lossless or better, whichever is
      smaller: screenshots, maps, diagrams). A codec id per object (packets.CODEC_*).
    - Files and text: lossless only. Today zlib (Deflate, level 9) when it shrinks the
      file (filedata FLAG_ZLIB). Add a compression method field and let the transmitter
      keep the smallest of Deflate, LZMA (xz) and possibly Zstandard / Brotli with a
      dictionary for short messages (Cyrillic UTF-8 compresses well). Check what
      Chaquopy's Python 3.10 has (lzma?); Rust has all of them.
    - Pictures, analog: a **neural analog transmitter + receiver** (DeepJSCC, E27): graceful
      degradation where digital fails. Order: finish the baseline (air, then FM), compare
      at equal airtime with air-analog / digital / SSTV over SNR; if it wins on weak
      signals: SwinJSCC / NTSCC (content-adaptive length), layered (DeepJSCC-l: every
      "Send more" round sharpens it). Generative decoders (they invent detail) only as an
      EXPERIMENT and only on the receiving side: the same signal decoded twice, the plain
      ("honest") picture next to a generated one marked as a reconstruction. First a GAN /
      perceptual-loss decoder (same size as today's, phone OK), then a diffusion decoder
      on the PC (DiffJSCC-like, ~1 G parameters; on the phone only natively via NPU).
17. ~~**Header in a room's echo at distance**~~ DONE in simulation 2026-11-27 (E28,
    header v8, TX-5 / RX-10): the air header + frequency offset 0 for the air modems.
    Next: live at 50 cm (abtest `fast`), then 1-2 m. The data itself at 50 cm is limited
    by the echo beyond 18 ms (~13 dB): QPSK / 16QAM there; more needs the echo canceller
    on first-pass decisions or a longer-prefix air profile for distance.
18. **air-hi: bit loading by the measured band** (after the release; the author agreed
    2026-11-27): 4096QAM passed live touching the speaker (60 kbit/s); the S/N per band
    there is 34 / 39 / 50 / 61 / 59 / 46 / 38 dB (0.3-1-2.6-5-8-12-16-20 kHz), so
    16384QAM (or denser) on 5-12 kHz, 4096QAM next to it, less at the edges: +20-30 %
    expected. First measure the per-carrier SNR after the echo canceller on the 4096QAM
    recordings, then a modem (E23 / lo64 style), then live.
    The author (2026-11-28): this modem is its own class, **eXtreme** (name to agree, e.g.
    `xtreme-*`). Earlier and simpler: **air-4096qam with sparser edges** (as air-1024qam-lo64:
    4096QAM in the clean middle, 64 / 256QAM at the 34-38 dB edges), both densities exist.

19. **Decided with the author 2026-11-28 evening** (order for the release and after):
    - **Release 1.0 (no neural parts)**: files and text keep the smallest of Deflate / LZMA /
      Zstandard / Brotli (+ a dictionary for short messages); lossless pictures the smallest
      of WebP-lossless / PNG / JPEG XL lossless; measure AVIF and JPEG XL against WebP for
      lossy photos; a **codec / compression-method field** in the format BEFORE the freeze,
      so later codecs are new ids (old receivers say "update" instead of showing garbage):
      **DONE 2026-11-29** (DECISIONS E6: codec registry PROTOCOL 8.1, wrapped file v2 with a
      method byte; TX-6 / RX-11). The method numbers wait for the measurements.
    - **Neural image codec** (1.x): integer entropy model (bit-exact on every CPU / NPU),
      modern architecture (ELIC / TCM family, larger than E27's 8 M parameters is fine),
      trained on the author's RTX 5060; channel-group latents sent in order so a cut-off
      picture is decoded from what arrived (as the partial WebP). Generated detail only as
      an EXPERIMENT, with a visible warning to the user.
    - **DeepJSCC** (E27): FIRST test the trained `air_c16` (equal airtime vs air-analog,
      digital WebP and SSTV over SNR, rooms and FM, then live); THEN train a newer, larger
      model (SwinJSCC / NTSCC family, layered DeepJSCC-l for "Send more").
    - **Phonon Lite**: an edition of both apps without the neural parts (smaller, no model
      files); the full edition adds them.
    - **air-hi** (18) stays after the release.
    - Done the same evening: video-like size limits up to 8K (`image_codec.SIZE_PRESETS`),
      the receiver's progress line ("720p · 960×720 — packets 68 of 134 needed", a file's
      name from its first packets: `rx_status.progress`), the rename to Phonon.
    - Next: streaming signal build (big pictures on slow modems crashed the APK): the core
      builds segment by segment, the buffer sized by the build speed measured on the device,
      a memory cap per device with a clear message instead of a crash; Save WAV in pieces.
    - Settings tab in the new UI (defaults: size, mode, quality, preset / modem, FEC, audio
      devices, auto-stop, theme, language, folders).

20. **Idea (the author, 2026-11-28): use the echo instead of only removing it** (RAKE /
    maximal-ratio combining). Echo inside the OFDM prefix is already combined (the channel
    estimate includes it). Echo beyond the prefix (-12 dB after 8 ms at 50 cm, E28) is
    today subtracted from the next symbol (RX-9, E26); its energy could also be added
    coherently to its own symbol: the canceller already rebuilds it from first-pass
    decisions. Gain at most the echo's energy share (~+0.3 dB at -12 dB, more in hard,
    reverberant rooms). First measure on the live recordings (live_regress), no new audio.

21. **Decided with the author 2026-11-28 night (new UI, before the release):**
    - **Saved receptions named for browsing**: date and time first (sorts by time), then what
      it is, e.g. `2026-11-28_23-14-05_720p_air-16qam_complete.png`, a file:
      `2026-11-28_23-14-05_report.pdf` (its own name kept), partial ones marked `_partial`
      with the packets (`_68of134`). Callsign of a signed one in the name.
    - **Auto-save** (on by default in Settings): leave a device listening and come back later:
      every picture / file / message heard is saved as it completes (an unfinished one also
      when its transmission ends), plus a log (time, modem, SNR, size, complete or not) and
      a "received while away" list on the Receive screen. Listening already survives the
      screen off (ListenService); the saved audio stays as it is.
    - **Test card by the size limit**: "Test card" takes `test_card_full.png` (1920x1080) when
      the chosen size limit is larger than the small card (640x480: presets above 480p and
      "original"), else `test_card.png`; changing the size switches it (both apps; the APK
      already packs both from `samples/`).
    - **Airtime estimate everywhere** (in m:ss, not seconds): on the Transmit screen BEFORE
      Build, updated live as size / quality / modem / FEC change (from the encoded size and
      the modem's rate; Build then gives the exact figure), so the user sees "~6:40 on
      narrow-bpsk, ~0:09 on air-16qam" while choosing; while sending, the time left; on the
      Receive screen, from the header, the time until the picture can be complete
      ("complete in ~1:20 if reception holds"). Two figures where they differ: the whole
      transmission and the time a CLEAN receiver needs (the K source packets' share, no
      fountain repair: "7:20, a clean receiver has it at ~6:40"); the repair packets only
      matter when some are lost. Check that the schedule lets a clean receiver complete that
      early (where the repair packets sit in pipeline.schedule), else say "at the end".
    - **Packet map for big transmissions** (thousands of packets lagged the phone):
      at most ~500 cells per object; above that a cell is a group of packets; the data a bit
      set per object (not a map of cells); redrawn at most ~5 times a second, not per
      packet. **Silhouette**: from the first header the K needed cells are drawn as an
      outline and fill as packets arrive (the repair part paler, if the header gives the
      total; else drawn as it comes). **Colours** (the author): a complete group blue; one
      packet missing = a clearly visible but soft change (not a glaring red), more missing =
      a smooth gradient further (interpolate in a perceptual colour space, e.g. OKLab, so
      the steps look even; colour-blind safe: blue -> amber, not green -> red).
    - **FEC margin per packet** (the author): each received cell shaded by how hard the FEC
      worked for it (LDPC: bits corrected / iterations of its codeword; RS: bytes
      corrected): pale = came through almost clean, deep = corrected a lot, so the user
      sees whether the FEC was needed or could be lighter (a faster transmission). The
      receiver sums it up: "FEC margin large: ldpc34 / less repair would have done", the
      transmitter's next choice; later maybe automatic over a return channel.
    - **Microphone mode: Unprocessed is the recommended default** (the author, from the live
      tests), also on phones that do not report it (the S23+); fall back to voice recognition
      only if recording with it fails. Today's app puts voice recognition first there.
    - **One speaker for the dense modes** (approved, mockup v8): a notice for every modem
      of 16QAM and denser (16, 64, 256, 1024, 4096QAM, inclusive; not BPSK / QPSK / FSK):
      "One speaker only: Output -> Left only or Right only" (two speakers cancel each other
      at some frequencies, the 2026-11-27 finding), with "Don't remind me" on the notice
      and a switch in Settings to bring it back. Its exact place may still move; it must
      not be forgotten.
    - **About = author + open source** (the author, 2026-11-29: Phonon is open source):
      author Rey.N, the GitHub profile and the project page, the licence, and "Built with open
      source" with every component's licence plus an "All licences" screen with the full
      texts (MIT / Apache-2.0 / BSD require shipping them: generate the list from Cargo and
      Gradle, e.g. cargo-about + AboutLibraries, so it never goes stale). **Licence chosen
      2026-11-29: GPL-3.0-or-later** (the author: "no closed copies of my app"; LICENSE, README,
      the Rust crates). A new dependency must be GPL-3.0-compatible (MIT / Apache-2.0 / BSD /
      zlib / OFL / LGPL are; GPL-2.0-only and proprietary ones are not).
    - **Crop before sending** (the author): after picking a picture, a crop frame dragged
      to any rectangle (free, or locked to 1:1 / 4:3 / 16:9 / the original's ratio), plus
      rotate by 90 degrees and mirror (horizontal / vertical); the size limit and quality
      then apply to the cropped part, and the preview and the airtime estimate follow it
      live. Sender side only (the protocol already carries any width x height); a smaller
      crop = less airtime. The step can be switched off in Settings (the author: "so it does
      not bother those who do not need it"): the picture then goes straight to the preview.
    - **Callsign on the picture** (the author; useful to radio amateurs, as on SSTV
      pictures): the callsign (from Keys) drawn into a corner of the sent picture before
      encoding: corner, size, colour with an outline so it reads on any background. It can
      be DRAGGED to any place on the picture and SCALED (pinch / a size slider), but that edit
      step comes up only the first time (to set it up); after that the saved style is used
      without asking, and it is changed again from Settings ("Callsign: edit"). Style: text
      colour, an optional outline of any colour and width, an optional shadow (colour, offset,
      blur), a few bundled fonts (open-licence ones, e.g. a monospace, a bold sans, a stencil
      look; their licences go into the open-source list). No custom fonts for now (the author:
      whoever wants a fancy card makes it in an image editor); maybe later. A
      Settings option, OFF by default; a hint offers it the first few times a picture is
      sent with a callsign set ("Add N0CALL to the picture?"), then stays quiet. Separate
      from the digital signature (that one proves the sender; this one is what people see).
    - **SNR marks of the ultra modems a little high** (the author, 2026-11-29, not urgent): the
      "needs ~N dB" mark (E29) of ultra-* sits above what decodes live; refit from ultra
      recordings.
    - **Colour themes** (the author, 2026-11-29): accent styles besides today's phosphor
      green, e.g. blue, violet, amber, red, each in dark and light; Settings -> Look. Only
      the accent and its tints change (Material primary / secondary containers, the mark's
      pulse); the status colours (ok / warn / bad) and the scope surfaces stay, so a lamp or
      a packet cell means the same in every theme. Windows' title bar follows (window_caption).
    - **Waterfall (FFT) colours to choose** in Settings (the author): phosphor green (today's,
      default), viridis / inferno (even steps, colour-blind safe), grey, the classic SDR
      blue-yellow-red; the scope background stays dark in every theme.
    - **README showcase with the REAL app** (not the mockup), when the new screens exist:
      screenshots (phone + PC, Transmit / Receive with a picture arriving / packet map /
      Settings) in docs/images, a short "what Phonon is good at" with measured numbers only
      (DESIGN.md), and a clickable demo on GitHub Pages after the repo rename.
    - **Language** in Settings: English and Ukrainian from the first release, more later.
      All UI texts in Compose Multiplatform string resources from the start (no hard-coded
      texts in the new screens), so a language is one translated file.
    - **Waterfall settings** (the author, 2026-11-29): scroll speed (slow / normal / fast,
      i.e. FFT lines per second) next to the colour schemes; a switch to turn the waterfall
      OFF for weak devices, marked "not recommended" (it is how one sees a signal arrive,
      its band and interference); off = the lamps and the SNR bar stay. Optional
      **spectrum plot above the waterfall** as in SDR programs (WebSDR, SDR#): the current
      spectrum as a line (with a slow peak-hold and the modem's band marked), default OFF.
      Done in the new UI (2026-11-29): the waterfall inside the receive status card, the
      lamps in a column beside it (the author); off: the lamps in a row. Next version (the
      author): with the waterfall off, a COMPACT packet map takes its place beside the
      lamps; with it on, the packet map stays below.
      The lamps became ONE strip (2026-11-29, the author): across on the PC, upright beside
      the waterfall on the phone (input at the bottom). PC receive layout (the author): the
      picture on the left as in ham radio programs (Settings: right), the controls, lamps,
      meters and waterfall in a column beside it; the RECEIVE packet map goes under the
      picture across its width (~120 dp: a row per object, a cell per packet: grey missing,
      green received, amber repaired by FEC), on the phone under the picture.
    - **Modem list order** (the author, 2026-11-29, later): fastest first for real (today
      the core table's order: air-4096qam stands third although it is the fastest); sort
      by the airtime computed for the current content.
    - **App icon choice** (the author, 2026-11-29, after a set of style variants of our icon:
      `Icons/`, not in git): Settings -> "App icon" (Android: activity-alias per icon; PC:
      the window / shortcut icon). Main stays the phosphor-green one, refined with details
      from the green-CRT variant (light glow, scanlines, the scope grid); alternatives:
      white line on black (also the base of the monochrome / notification icon), blue neon,
      amber. All drawn by `docs/design/icon/make_icons.py` (vector layers, readable at
      24 px), never pasted rasters. Not: metal / screws (mush at small sizes), radar ring.
    - **Performance presets for the post-processing** (the author): Weak / Normal /
      Powerful, separately for phones and for laptops / PCs: how much the receiver does
      live and after Stop (Try harder passes, second pass, echo canceller, Chase combining,
      waterfall rate, SSTV's deep pass). Default from a short measured benchmark on first
      start (the speed of one test block, as the streamed transmitter already measures),
      changeable in Settings; "Auto" re-measures. The presets are named by what they do
      ("live only" / "live + one deep pass" / "everything"), with the time they cost.
    - **System requirements** (README + the app's About / Help), measured, not guessed:
      CPU / RAM per preset and per modem class (which phone class keeps up live with
      which modem: from the speed benchmark on our devices); the AUDIO side is a
      requirement too: a sound card without resampling artefacts (48 kHz native), a
      microphone without forced noise suppression (Unprocessed / Voice recognition source,
      or a USB / line-in input), speakers that reproduce the modem's band (air modes need
      ~16-20 kHz; a laptop speaker that stops at 15 kHz needs a custom band or a slower
      modem: E10 run5), one speaker for 16QAM and denser; for radio: a cable interface
      (USB-C DAC/ADC or sound card + PTT/VOX). The channel test (24) checks the audio side
      on the user's own devices and says which requirement fails.

22. **Live receiver closer to the offline pass** (the author, 2026-11-28 night; which variant:
    to be discussed after the measurement). The offline pass ("Open recording", decode.py)
    pulls out transmissions with many lost packets that the live receiver gives up on. Live
    already runs the same per-block tries (timing, late-echo canceller) and, when a
    transmission ends incomplete, one batch pass, but only over the last KEEP_S = 60 s of
    audio, and it places the next segment from what it heard so far (no look ahead).
    FIRST measure: every live recording through the streaming receiver (as the apps) and the
    batch pass; list the transmissions batch completes and stream does not, and why.
    **Measured 2026-11-29** (`experiments/stream_vs_batch.py`, out/regress/stream_vs_batch.*):
    20 live transmissions in the current header format (66 older ones skipped): stream 7
    complete, batch 6; batch never completes one stream misses, and never has more packets;
    keep_all = stream. So the live receiver already does what the offline pass does on these
    recordings; the "offline pulls out more" impression is not confirmed (small sample: record
    more live tests in the current format, then measure again). The gain must come from NEW
    receiver algorithms ("Try harder", the candidates below), not from copying the batch pass.
    Choose among:
    - keep the whole transmission for the final batch pass (16-bit, not f64: 10 min = 58 MB;
      longer on disk) instead of 60 s;
    - background retries: a failed block is tried again later with the expensive tries
      while the CPU is idle (less or off on weak phones);
    - a batch pass over the audio so far every few seconds (about twice the CPU; PC and slow
      modems on a phone).
    Open to other receiver ideas on the way (the author: "maybe more elegant solutions or
    clever algorithms, we'll see"). Candidates to judge then, each measured on the live
    recordings first:
    - Chase combining across repeats: a beacon round repeats the very same codewords, so a
      codeword that failed in both rounds can be decoded from the SUM of its soft bits
      (+3 dB per doubling of the copies; the header copies are combined like this already);
    - decision-directed channel tracking: decoded codewords re-encoded as extra pilots for
      the next symbols (dense QAM in a moving room);
    - the echo combining of item 20.
    Expensive algorithms are the user's choice (the author): after Stop listening, a button
    "Try harder" runs the deep post-processing over the saved audio (progress, cancel), with
    a Settings option to do it automatically when a transmission ends incomplete (auto mode,
    with the auto-save of item 21). The live path stays light enough for weak phones.

23. **Bigger neural models later, trained for days** (the author, 2026-11-29: "a few days of
    training can be given, if it can be paused; the training material must be good too").
    Now: a hybrid DeepJSCC (convolutions at full resolution, windowed attention at 1/8 and
    1/16, ~20-30 M parameters), the same channel, ratio and frame as air_c16. Later, each
    compared at equal airtime (`equal_airtime.py`): full SwinJSCC; NTSCC (an entropy model
    spends the airtime where the picture needs it); layered DeepJSCC-l for "Send more"; the
    neural image codec of item 19.
    - **Pause / resume**: training saves model + optimizer + schedule + random state +
      step (every validation), `--resume` continues exactly; Ctrl+C or a `PAUSE` file
      stops cleanly at the next step (an audio test, the laptop needed for something else).
    - **Data**: DIV2K (800 photos) is small for a big model. Candidates, licence checked
      first: Flickr2K (2650), LSDIR (85 k high-quality), CLIC (compression benchmark), plus
      the kind of pictures people will send (phone photos, screenshots, maps, text,
      drawings) so the model is not only good at landscapes; a held-out test set never
      trained on; duplicates and tiny / blurry pictures filtered out.

24. **Channel test in the apps** (approved 2026-11-29; the author: "important"). Built on
    `phonon/probe.py` (12.8 s probe: preambles A / B, noise, 100-22000 Hz sweep, 1 kHz level
    steps; analyze = response, usable band, SNR per band, echo beyond each prefix, clock ppm,
    AGC / limiter, clipping; suggest_modems), measured in every hardware run.
    1. **The probe in the Rust core** (make + analyze + suggest), equal to the Python
       reference on the saved probe recordings (as every other port).
    2. **The Channel screen**: device A "Play test signal"; device B's normal listening
       recognizes the probe by itself (or "Analyze recording") and shows: SNR over frequency
       with the usable band, echo beyond the prefix, clock error, AGC yes / no, clipping, and
       a plain verdict ("fastest reliable: air-64qam, +6 dB margin; safe: air-16qam; nothing
       above 15 kHz: band 300-15000") with **Use this** (sets the Transmit modem and band).
       **Verdict levels** (the author), slowest to fastest, each shown only when the channel
       carries it, each with its own Use this: (1) **guaranteed**: big margin (~+6 dB) over
       the live threshold, survives a worse moment; (2) **reliable live**: the real-time
       receiver completes it with high probability (~+2-3 dB); (3) **maximum with Try
       harder**: live may miss, the deep post-processing of the saved audio very likely
       pulls it out (threshold lowered by what that pass is measured to win); (4) **at the
       edge**: may pass, Send more likely needed. The thresholds per level from the live
       results (step 3), as success probabilities per modem and SNR.
       Each direction separately (speakers and microphones differ).
       **Radio**: a probe in the radio's band (300-3400 Hz), with the legality reminder
       before it goes on air; NOT shortened at the cost of the measurement (the author):
       its length is whatever keeps the same accuracy (a narrower sweep can be as long per
       Hz as the full one; the noise and level parts keep their length).
       **Passive view** (the author: "especially interesting"): during normal reception the
       receiver already measures every carrier's SNR from the pilots: the Channel screen
       shows "the channel of the last transmission" without any probe (no echo beyond the
       modem's band, but free, and always up to date).
    3. **The verdicts proven**: on our live recordings with a probe AND transmissions, the
       predicted modem must be the one that actually decoded; a correction margin where they
       differ. The author sees transmissions decode with the SNR BELOW the receiver's "needed"
       mark, sometimes without any post-processing (the FEC, soft combining and the echo
       canceller do better than the marks assume): the "needs ~N dB" of the receiver's SNR
       bar (rx_status) and the probe's thresholds must come from what decoded live (the
       lowest SNR each modem completed at, per channel kind), not from the old simulator /
       KNOWN_WORKING_DB numbers (those still list only room-16qam, room-qpsk, narrow-qpsk and
       fsk4: no air modem); otherwise the channel test would advise slower modems than needed.
       **First pass done (E29, 2026-11-29)**: the receiver's marks now come from the live
       recordings (16QAM 11, 64QAM 19, 256QAM 21, 1024QAM 27, 4096QAM 32.5 dB; AWGN had 9.2 /
       17.9 / 24 / 30.1 / 36); the second pass completes 64QAM 1 dB under its mark. Next: a
       ladder recording (every modem at stepped levels) for real curves and the probe. Later a "quick live test": a ladder of short real transmissions of the
       candidate modems (as abtest.py), a fact instead of a prediction.
25. **Classic SSTV in the same app** (approved 2026-11-29, the author: "agree to the
    smallest detail", wants MANY modes incl. black-and-white and the high-quality ones).
    Phonon = everything about pictures and files over sound: our modems + classic SSTV
    (later maybe digital SSTV, HamDRM / EasyPAL, GPL reference in QSSTV). Not RTTY / PSK31 /
    FT8 (fldigi and WSJT-X do those well).
    1. **Modes**: a mode is a row in a timing table on a few line formats, so many are cheap.
       VIS codes, timings and resolutions come from the published specs (JL Barber's
       "Proposal for SSTV mode specifications", Dayton 2000) and are checked against an
       independent implementation (pySSTV, MIT; QSSTV, GPL) by a test, never typed from memory.
       - colour, G-B-R sequential: Martin M1 / M2 / M3 / M4, Scottie S1 / S2 / S3 / S4 /
         **DX**, Wraase SC2-60 / 120 / 180, Pasokon P3 / P5 / P7;
       - colour, Y + colour difference: Robot 12 / 24 / 36 / 72, **PD 50 / 90 / 120 / 160 /
         180 / 240 / 290** (PD 290 = 800x616), MMSSTV MP / MR / ML (16-bit extended VIS);
       - black and white: Robot BW 8 / 12 / 24 / 36 (and the B/W variants other programs
         list, if the specs define them), FAX480;
       - later (special): AVT (no sync pulse per line: needs the header's timing only),
         MMSSTV narrow modes (MN / MC, another frequency range).
    2. **Transmitter**: phase-continuous FM tone (1200 Hz sync, 1500-2300 Hz picture), VIS
       first; the picture scaled / cropped to the mode's size (crop and callsign from 21
       apply: a callsign on the picture is normal in SSTV).
    3. **Receiver, settings-free, listens to everything at once**: next to our preamble
       detector a cheap FM demodulator (instantaneous frequency) feeds (a) a VIS detector
       (300 ms 1900 Hz, 10 ms 1200, 300 ms 1900, 7 bits + parity at 30 ms: 1100 Hz = 1,
       1300 Hz = 0) and (b) a sync-period detector that finds the mode WITHOUT a VIS (a
       transmission joined in the middle: every mode has its own line period). Slant fixed
       automatically: a line fitted through the sync pulses' times (the clock error).
       Try harder on the saved audio: manual slant / shift. Lamps for SSTV: input -> sync ->
       VIS -> lines -> picture; the picture grows line by line; saved as
       `DATE_TIME_MODE.png`. Settings: "Detect SSTV" (default ON) for weak devices or false
       triggers; our modems are always decoded.
    4. **Modem picker (with 21's new screens)**: tabs per family [Phonon digital] [Phonon
       analog / neural] [SSTV] [★ favourites]; every row shows the airtime for THIS picture
       (sorted by speed) and the channel test's mark (24: passes / at the edge), with a
       filter "only modes that pass this channel". The presets stay on top (simple mode).
       Settings -> "Modes": a switch per family + a checkbox per mode; hidden = gone from
       the transmit list only (the receiver still decodes everything).
    5. **Order**: after the codec field (ROADMAP 19, before the format freeze): Python
       reference (line formats, VIS, slant) tested against pySSTV and public ISS SSTV
       recordings, then the Rust port, then the new Compose screens WITH the families.
    6. **Status 2026-11-29: Python reference DONE** (E30): 40 modes, VIS + extended VIS,
       mode without VIS, AFC, slant, SNR from the sync pulses, an SNR-adaptive pixel window
       (+6-7 dB luma PSNR at 15 dB over a single-pixel estimator); `encode.py --sstv`,
       `decode.py` falls back to SSTV. Not yet: Robot 12 / 24 colour, B/W 36, FAX480, AVT,
       MN / MC; real MMSSTV / ISS recordings.
    7. **Rust port + live receiver DONE** (2026-11-29, E30 6): sstv.rs, `sstv::Live` in the
       app's Receive, live-tested laptop -> phone (Robot 36, Martin M1, PD 120 without VIS).
       Edge smear (Robot 36's green right edge) fixed by an edge guard (E30 6); the
       decision-directed equaliser (+0.6 dB, the left edge) goes into SSTV's Try harder.
       Next:
       a no-VIS picture placed by its end; SSTV transmit in the app (with the new screens);
       Try harder. The author will compare other decoders (MMSSTV, QSSTV, Robot36) with
       ours on the same recordings.
    8. **SSTV transmit in the Android app DONE** (2026-11-29): the 40 modes after ours in
       the modem list ("sstv-<key>"), the picture scaled to cover the mode and centre-
       cropped, played like the analog modem; live: phone -> laptop mic, Robot 36 decoded
       (VIS, straight, SNR 7 dB through the phone's speaker). Next (the author, 2026-11-29):
       MMSSTV sends a preamble before the VIS (8 x 100 ms: 1900 1500 1900 1500 2300 1500
       2300 1500 Hz; our receiver ignores it, tested): send it too (default on, as MMSSTV);
       MMSSTV's FSK ID after the picture (the callsign): send it with the callsign of 21
       and show a received one.

## Later: neural models on an NPU (after 1.0; the author's idea, 2026-11-29)

The neural parts (DeepJSCC E27, a neural receiver) exported to ONNX and run by ONNX Runtime
(MIT): on an NPU where there is one, on the CPU where not (the same code). Phones: NNAPI /
LiteRT (most phones have an NPU now; it saves battery). The author's laptop: AMD Ryzen 7
250 = XDNA NPU (~16 TOPS, Windows "NPU Compute Accelerator Device"): AMD Ryzen AI's ONNX
Runtime (Vitis AI execution provider); DirectML on the Radeon 780M as the fallback. NOT for
the DSP (FFT, sync, LDPC, SSTV: fast on the CPU, branchy, long sequences) nor for training
(the RTX 5060). NPUs want fixed input shapes and usually 8-bit weights: check the quality
after quantising. Not needed for 1.0 (no neural parts in it).

## Later: SDR (not audio)

Agreed 2026-11-26: for an SDR (HackRF, PlutoSDR, RTL-SDR for receive only) the protocol
should not be audio at all, but its own RF protocols with far higher speeds: complex
baseband (I/Q), so OFDM needs no Hermitian symmetry (twice the carriers in the same
width) and none of the audio path's limits (300-3000 Hz, pre-emphasis, limiter), with
widths of 100 kHz to MHz. Steps: I/Q files (cf32 / cs16) in the simulator and GNU Radio;
receive only (RTL-SDR, nothing transmitted); then TX via SoapySDR. Needs: a coarse
frequency search over kHz (10 ppm at 433 MHz = 4.3 kHz), real RF fading models. Legal:
own waveforms need an amateur licence and the allowed emission class; martial-law
restrictions in Ukraine; no encryption on amateur bands. Steps 1-2 transmit nothing.

## Next after E12 (dense QAM)

- 256QAM live (clipped to PAPR 11 dB) vs 1024QAM (unclipped); maybe drop clipping for 64/256QAM too.
- ~~Headroom for the dense modes~~ checked: a lower RMS removes the clean floor but costs more SNR than it gains with noise; RMS 0.3 stays. The live limit is the channel (1024QAM at ~95 % of Shannon). Next for 1024QAM: repair 20 -> ~8 %, cyclic prefix 20 -> 10 ms, pilots 1/4 -> 1/8 (~x1.4 together), a better picture codec (AVIF / JPEG XL, NDK), a better mic / speaker.
- ~~Live 4096QAM~~ done: over the air no codeword (headers fine); 1024QAM (53 kbit/s) is the
  air ceiling at that distance. 4096QAM: cable, or more level + headroom.
- Which dense mode becomes the fast default for close acoustics (air-16qam today).
- Cable test (USB-C / line-in): 1024QAM with LDPC 7/8 (~70 kbit/s simulated).

## Open questions for the author

- ~~**Names**~~ DONE 2026-11-28: Phonon, AFT, PHY profiles ADP / AHP / AQP / AAP / AXP-1
  (README "Names", DECISIONS A6). Still to do: the app icon (the author draws it).
- Codec2 worth the NDK work (item 5)?
- SC-FDE: approve the plan when it is written (item 3).
- Not wanted (2026-11-26): dithering / 1-bit pictures (no saving over grey; only a display
  matter for a 1-bit screen).
