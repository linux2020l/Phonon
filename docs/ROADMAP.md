# Roadmap

**What**: what is being done now, what the 1.0 release waits for, what comes after, the
ideas to research, and what was studied and not adopted. Only OPEN items. **Read** when
choosing the next step. **Not here**: what is done (git history, [DECISIONS.md](DECISIONS.md),
[VERSIONS.md](VERSIONS.md)); the details and the author's decisions behind each item are in
the snapshot [history/roadmap-2026-12-04.md](history/roadmap-2026-12-04.md), cited as
"snapshot N". A numbered reference "ROADMAP N" (e.g. "ROADMAP 21", "ROADMAP 24.3") in the code
or in other docs means item N of that snapshot.

Updated 2026-12-04. A finding on the side of a step goes in here, not into the step
(RULES 3). An item is removed when done; its record lives in DECISIONS / VERSIONS / git.

## 1. Now (in this order, agreed with the author 2026-12-04)

1. **Architecture changes** agreed 2026-12-04 ([ARCHITECTURE.md](ARCHITECTURE.md) 7,
   DECISIONS I1-I8), in this order: I1 receivers without the global lock (done
   2026-12-04) -> I4 "Python only on the core" in 4 steps (1 vectors + `test_spec` on the
   core: done; 2 `sweep.py` on the core: done; 3a the GUI, the parity tests and the finished
   experiments out: done; 3b every tool on `phonon-py`, then the whole Python protocol and
   `phonon-ffi` (I3) out: done; `python/` split into `tools/` + `lab/` (I7): done; the core's
   comments cite the spec: done) -> I5
   remove the old Android screens (parity list first): done -> I6 rename `android/` to `apps/`: done
   -> I2 the typed core API, step by step (steps 1-3 done 2026-12-04; step 4 next).
   I8 (one executor for one-shot Kotlin jobs): done 2026-12-04.
2. **Automated UI tests** (UI rework, RULES 5): a UI test with every new feature;
   Settings, Keys, Channel and Transmit's text / voice / file / queue states into
   `LayoutStabilityTest`.
3. **Live constellation view** on Receive (design first; snapshot "Queued for after the
   rework"): a capped per-block event from the core while the UI asks for it, drawn on the
   waterfall's panel (FFT or constellation, a Settings option + a tap to switch).
4. **Final UI polish**; UI v2 (the mockup's look, `org.phonon.ui2`) is paused until the
   author decides; the loser of v1 / v2 is deleted then (snapshot "UI v2").
   At its very end: details and icons to redraw, which look better in the mockup artifact
   (the author will list them, 2026-12-04).
5. **Notifications, done properly** (the author, 2026-12-04; design first): one while
   transmitting too, with the files of the queue, a progress bar and Stop, next to the
   listening one; one for everything received (pictures, files, messages, voice). To check
   with it: Android has no foreground service for transmitting
   (`ListenService` is for the microphone only), so a long transmission with the screen off
   may be stopped by the system.
6. **APK + live checks + checkpoint tag TX-7 / RX-15** (when the author is home with the
   phone): HARDWARE_TESTS.md section 4.

## 2. Release 1.0

Agreed 2026-11-29: ship first, then grow. Neural modems are in 1.0 as experimental
(DECISIONS F3).

| item | status |
|---|---|
| new Compose screens, EN + UK | in use on both platforms; UI rework ongoing; UI v2 paused |
| **final UI polish** (the author: in 1.0, 2026-12-04) | open: section 1 item 4; before it the author decides UI v1 or v2 (the other is deleted) and the UI tests of item 2 cover every screen |
| classic SSTV, main modes | done (40 modes, live) |
| channel test with a verdict (snapshot 24) | Channel screen and verdict in the apps; verdict levels proven on live recordings (24.3): open; in 1.0 only levels 1 guaranteed, 2 reliable live and 4 at the edge (level 3 "maximum with Try harder" comes with Try harder, after 1.0) |
| airtime estimate, crop, simple callsign on the picture | done |
| About (author, licences), dated names, auto-save | done; **system requirements** (measured, README + About): open |
| waterfall speed, spectrum plot, colour themes | done |
| **packet map with the FEC-margin gradient** (the author: in 1.0) | open: a per-codeword "how hard the LDPC worked" event from the core, the advice to the sender; design first (snapshot 21, "FEC margin per packet") |
| **performance presets from a benchmark** (the author: in 1.0) | open: Weak / Normal / Powerful per device class, what runs live and after Stop, default from a short benchmark (snapshot 21) |
| microphone source Unprocessed by default | to check: the app takes "the first offered" (snapshot 21) |
| a Windows installer | `:desktop:packageMsi` exists (WiX 3); a signed release build: open |
| **live constellation view** on Receive (the author: in 1.0, 2026-12-04) | open: design first (section 1 item 3) |
| **typed core API, I2** (the author: in 1.0, 2026-12-04, carefully) | tag `i2-before`; steps 1 + 2 done 2026-12-04 (crate `phonon-api`, jni + py thin over it: one move, as the call names and the JSON did not change; undone by one `git revert`). Steps 3 (Kotlin classes + contract test) and 4 (a transmitter per TxModel / TxQueue): one group of calls per commit, the old call kept beside the new one until desktopTest, pytest and stream_regress (identical) pass on the new one, then the old one removed in its own commit (DECISIONS I2) |

## 3. After 1.0

- **SSTV**: receiver mode Auto / Phonon / SSTV and an SSTV view (snapshot 1.0 table); the
  missing modes (Robot 12 / 24 colour, B/W 36, FAX480, AVT, MN / MC); MMSSTV's preamble
  before the VIS and its FSK ID with the callsign; a no-VIS picture placed by its end; an
  SSTV test corpus of several encoders, MMSSTV's engine as a PC-only test reference, never
  shipped (snapshot 25).
- **Neural**: models on an NPU (snapshot "Later: NPU"); a neural image codec with an
  integer entropy model (snapshot 19); bigger DeepJSCC trained for days with pause / resume
  and better data (snapshot 23); a model trained down to 0 dB; neural modems' live test and
  speed on the phone; a "repeats" setting (2-4x, +3 dB per doubling).
- **air-hi / eXtreme**: bit loading by the measured band, 16384QAM in 5-12 kHz (snapshot 18);
  earlier and simpler: air-4096qam with sparser edges.
- **Try harder** after Stop (moved out of 1.0 by the author 2026-12-04): deep
  post-processing of the saved audio on request or automatically. A plain batch pass over
  the saved audio wins nothing over the live receiver (measured 2026-11-29, 20 live
  transmissions), so it needs new receiver algorithms, each measured on live recordings
  first: Chase combining across beacon repeats, decision-directed channel tracking, echo
  combining (snapshot 22, 20). With it: the channel test's verdict level 3 (snapshot 24.2)
  and Try harder for SSTV.
- **Phonon Lite**: both apps without the neural parts (snapshot 19).
- App icon choice in Settings (snapshot 21); callsign style (outline, shadow, fonts).
- README showcase with the real app: screenshots, measured numbers, a demo page.
- Android loopback (AudioPlaybackCapture): maybe never (snapshot 1.0 table).

## 4. Research and ideas (each: measure first, then a design for the author)

**Apps**
- SSTV picture fitting (the author's idea 2026-12-04, still to think over, not agreed): a
  choice **Fill** (cover the mode's native frame, edges cut, today's only way) or **Fit**
  (the whole picture scaled down, black bars). It must work together with the crop editor
  (Settings "Crop after picking"): order photo -> crop (turn, mirror, frame) -> Fill / Fit
  to the mode's native size -> callsign. Proposed: a "SSTV" ratio in the editor (the
  mode's own, e.g. 5:4 for Martin M1) chosen by itself with Fill, so the frame is exactly
  what goes on air and Fill cuts nothing more; Fit keeps the editor as it is; a mode
  change never rewrites the user's crop (the preview shows the difference). No core or
  on-air change (SSTV gets RGB at its size). `compare.py` then gives each SSTV mode its
  native size too (today one 320x240 reference, Martin M1 padded to 320x256).

**Receiver**
- Chase combining of repeats (DECISIONS D5; the header's `round` is ready).
- Decision-directed channel tracking: decoded codewords as extra pilots (dense QAM, motion).
- Use the echo beyond the prefix instead of only removing it (RAKE-like; snapshot 20).
- Header kind as a parameter (the read kind carried through the segment layout).
- B3: a faster preamble search, waits for measurements on the phone.
- Very large files: completed objects on disk (~335 MB held at the largest file, DECISIONS
  H2); measure the transmitter's share too.
- Dropouts in the dense QAMs.
- LDPC normalisation 0.8 vs 0.75 on new live dense-QAM recordings (so far 2 : 1 for 0.8).

**Modems and format**
- SC-FDE / DFT-s-OFDM for radios (3-5 dB lower PAPR): a plan first (snapshot 3, 13c).
- Lower PAPR targets (DECISIONS B7): a PAPR-target option in the core's transmitter (design
  first), then an `abtest.py` plan for the live A/B (the old `clip` plan went with the
  Python twin, DECISIONS I4).
- room-\* against heavy reverberation (E32: room-16qam limited by late echo above ~-13 dB):
  longer prefix, other carrier spacing (TX changes allowed for room-\*).
- Bit loading / skipping notched carriers (E23, HARDWARE_TESTS run 17).
- FT8 / FT4 ideas on a branch: a-priori header decoding, WSJT-X-compatible FT8 / FT4 for
  short text, a slow FT8-style FSK for pictures; SC-FDMA vs ACE (radio stage).
- A two-way automatic channel test that picks the modem (a "link report" format; per-band
  bit loading can ride on it).
- ultra-\* receive much worse live than their audible twins: measure (probe over 17-20.4
  kHz, speaker / MEMS response, beaming, Doppler), then fix or label "short range"; their
  SNR marks sit high (refit from ultra recordings).
- Which dense mode becomes the fast default for close acoustics (air-16qam today).
- Cable test (USB-C / line-in): 1024QAM with LDPC 7/8 (~70 kbit/s simulated).

**Content**
- Compression methods for files and text (Deflate / LZMA / Zstandard / Brotli + a dictionary
  for short messages) and lossless pictures (WebP-lossless / PNG / JPEG XL); AVIF / JPEG XL
  vs WebP for photos: measure, then give them numbers (DECISIONS E6).
- Codec2 voice (1.2-3.2 kbit/s; NDK on Android, FreeDATA's DLL on the PC): worth the work?
- Bilevel documents (JBIG2 / G4) for text, maps, schemes.

**Core and apps**
- A typed core API instead of call-by-name + JSON, each receiver its own state, so other
  shells and mods can embed the core; new modems must never break anything.
- USB-C audio on Android: reopen the stream when the device is unplugged / plugged.
- Long tests by hand (`-Plong`): an 8K picture on air-1024qam (~33 min), a 10-20 MB file,
  the receiver's peak memory over an hour on the phone, with `--ppm 30` (BigBuildTest and
  LoopbackTest exist; these runs: to check).
- A compact packet map in the waterfall's place when the waterfall is off.
- Archiving several files into one transmission (to discuss).
- Simulation: measured room impulse response sets; a port of the radio model to
  `channel.rs` only with the author's yes.

## 5. Hardware

- The two radios (Cobra MicroTalk FRS-100): a cable test first, then two-way modems on
  branches (half-duplex first). HARDWARE_TESTS.md section 4.
- An SDR receiver to measure the radios.
- Later, SDR as its own RF protocols (complex baseband, 100 kHz - MHz wide), receive-only
  first (snapshot "Later: SDR").

## 6. Before the format freeze

- Review the packet / header / segment layout once more.
- Modem ids (DECISIONS C6): remove the retired ids, renumber in a fixed order, experimental
  modems to 200-254.
- Reading older header versions: optional (today a receiver reads its own version only).

## 7. Studied and NOT adopted (keep the reasons)

| idea (source) | why not | where |
|---|---|---|
| FM line scan like SSTV, 12 channels in parallel (author's idea) | 2-4x the airtime for the same quality, smears in rooms; the same line scan over OFDM won | E15, DECISIONS F1 |
| Faster 4-FSK for FM, 500-600 baud (review) | narrow-bpsk is faster at the same thresholds; same code loses 6-12 dB | E8 |
| Soft-decoded header (polar) (review) | the header never fails first; where it fails, the preamble fails too | E9 |
| Uneven QAM across the air band (Wi-Fi 8 UEQM) | same speed-for-SNR line as the uniform modes | E10 |
| DCM (Wi-Fi 6) | a repetition code; LDPC 1/4 would be stronger; codewords already span all carriers | - |
| Subband puncturing with a mask (Wi-Fi 7) | one-way: the sender cannot know the receiver's noise; custom band + E7 cover it | DECISIONS B8 |
| Zadoff-Chu preamble (LTE) | chirp: frequency offset becomes timing error; sounded like a siren | DECISIONS C1 |
| Decision-directed noise estimate (E7 variant) | lost badly on HF fading | E7 |
| A frequent sync word (LRPT) | replaced by the postamble | DECISIONS C4 |
| ACE for PAPR | 0.1-0.5 dB more than clipping harder | E18, DECISIONS B7 |
| Lower RMS as headroom for the dense modes | removes the clean floor but costs more SNR than it gains | E12 |
| "clean-\*" presets | not worth it (the author) | DECISIONS B11 |
| Deeper air interleaving alone | dropouts got worse without per-symbol weights; with them a 1 s dropout costs more | E17, DECISIONS D3 |
| Dithering / 1-bit pictures | no saving over grey; only a display matter | DECISIONS E5 |
| Public-key encryption, size padding | "military radio level, not needed" | DECISIONS E3 |
| An early stop for hopeless LDPC codewords | nothing separates them safely from late decoders | DECISIONS D1 |
| Tiling the neural networks over a big picture | borders, untested quality | DECISIONS F4 |
