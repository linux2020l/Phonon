# Roadmap

**What**: what is being done now, what the 1.0 release waits for, what comes after, the
ideas to research, and what was studied and not adopted. Only OPEN items. **Read** when
choosing the next step. **Not here**: what is done (git history, [DECISIONS.md](DECISIONS.md),
[VERSIONS.md](VERSIONS.md)); the details and the author's decisions behind each item are in
the snapshot [history/roadmap-2026-12-04.md](history/roadmap-2026-12-04.md), cited as
"snapshot N". A numbered reference "ROADMAP N" (e.g. "ROADMAP 21", "ROADMAP 24.3") in the code
or in other docs means item N of that snapshot.

Updated 2026-12-06. A finding on the side of a step goes in here, not into the step
(RULES 3). An item is removed when done; its record lives in DECISIONS / VERSIONS / git.

## 1. Now (in this order, agreed with the author 2026-12-04)

1. **Final UI polish**; UI v2 (the mockup's look, `org.phonon.ui2`) is paused until the
   author decides; the loser of v1 / v2 is deleted then (snapshot "UI v2").
   At its very end: details and icons to redraw, which look better in the mockup artifact
   (the author will list them, 2026-12-04).
2. **Notifications**: done 2026-12-05 (`Notices` in apps/shared; Android `TransmitService`,
   a media-playback foreground service with file n of m, a bar and Stop, and
   `ReceivedNotice`, one sounding notification for what came in while the app was away; the
   PC: a tray icon, a Windows notification per reception, the share on the taskbar button).
   Left: the phone check (HARDWARE_TESTS 4).
3. **APK + live checks + checkpoint tag TX-8 / RX-15** (when the author is home with the
   phone): HARDWARE_TESTS.md section 4.

## 2. Release 1.0

**Beta first** (the author 2026-12-05): v0.3.0-beta as a GitHub pre-release with the MSI and
the signed APK, the repository renamed to `Phonon` and made public; performance presets and
the ML radio step 3 come after the beta.

Agreed 2026-11-29: ship first, then grow. Neural modems are in 1.0 as experimental
(DECISIONS F3).

| item | status |
|---|---|
| new Compose screens, EN + UK | in use on both platforms; UI rework ongoing; UI v2 paused |
| **final UI polish** (the author: in 1.0, 2026-12-04) | open: section 1 item 1; before it the author decides UI v1 or v2 (the other is deleted); the UI tests cover every screen |
| classic SSTV, main modes | done (40 modes, live) |
| channel test with a verdict (snapshot 24) | Channel screen and verdict in the apps; verdict levels proven on live recordings (24.3): open, needs the ladder recording (every modem at stepped levels: real SNR curves instead of E29's single marks); in 1.0 only levels 1 guaranteed, 2 reliable live and 4 at the edge (level 3 "maximum with Try harder" comes with Try harder, after 1.0) |
| airtime estimate, crop, simple callsign on the picture | done |
| About (author, licences), dated names, auto-save | done; **system requirements** (measured, README + About): open |
| waterfall speed, spectrum plot, colour themes | done |
| **packet map with the FEC-margin gradient** (the author: in 1.0) | done 2026-12-05: each packet coloured by the bytes its FEC corrected (green / yellow-green / yellow, `rx::margin_class`, DESIGN E34), one line of advice after a reception; not yet seen live |
| **performance presets from a benchmark** (the author: in 1.0) | open: Weak / Normal / Powerful per device class, what runs live and after Stop, default from a short benchmark (snapshot 21) |
| **installers in GitHub Releases** (the author 2026-12-05: no paid code signing; they must install normally from a release) | open: the Windows MSI (`:desktop:packageMsi`, WiX 3) unsigned, so SmartScreen asks once ("More info -> Run anyway"): said in the README and the release notes; the Android release APK signed with our own key (free; the keystore outside git and backed up: a lost key means no update can install over the app); a release checklist: install, update over the previous version, uninstall, on a clean Windows and on a phone |
| PC app's slow first start after an update (the author noticed; later starts 1.7 s) | open: measure the cause (unpacking, JIT, the core DLL, Windows Defender's first scan) |
| **live constellation view** on Receive (the author: in 1.0, 2026-12-04) | done (live check on the phone: next APK); FSK tone energies in its place: an idea |
| typed core API (DECISIONS I2) | done |
| **ML modems for the radios, narrow band** (the author: in 1.0, 2026-12-05) | steps 1 and 2 DONE (E35: the air networks work on narrow + FM unchanged, -0.4 dB from 8 dB CNR, ~20.5 dB at 4 dB; the receiver must follow the clock; V2rf = V2 fine-tuned: +3-5 dB at 0-2 dB CNR, the green / magenta edges sharp, worse on a clean channel, so its own id); next: step 3. Steps: (1) the existing networks over the narrow grid (~400-2600 Hz, ~9x the air airtime: 640x480 in ~10 s) through the FM model (E33), at equal airtime against SSTV PD120 and narrow digital, no training; (2) if needed, fine-tuning from the trained weights on narrow + FM (~1-2 h GPU), down to 0 dB, and against the green bar's blurred edges (E27's observation: a loss in luma/chroma or synthetic colour patches); (3) the modem ids, the narrow header: PROTOCOL + vector + DECISIONS |

## 3. After 1.0

- Asked by the author 2026-12-05, each a design first: switching to a connected audio device
  (USB-C, headset, Bluetooth) with a "use this device?" question, on the phone and the PC
  (covers the USB-C item in 4); a custom sound for the received notification.

- **Voice messages on the PC**: recording needs an Opus encoder there (today "cannot",
  `apps/desktop` Main.kt); playing works.
- **SSTV**: the smear at the right edge in a room (Robot 36's green stripe: an echo
  equaliser from the sync pulses, DESIGN E30 6); receiver mode Auto / Phonon / SSTV and an SSTV view (snapshot 1.0 table); the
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
- **E37, picture codecs against packet loss** (approved by the author 2026-12-05, postponed
  by him the same day): python/lab, 5 pictures 640x480, PSNR vs bytes and vs packet loss
  0/1/2/5/10/20 % and "first 3 lost", the real symbol size; whole WebP (today), strips 4 / 8,
  JPEG with RST markers, our own packet-aligned codec (8x8 DCT, the entropy coder restarted
  per packet, blocks scattered over packets, concealment from neighbours; app-internal,
  saved as PNG / JPEG). A codec id in PROTOCOL 8.1 only if it wins.
- **Damaged-picture preview**: branch `exp/damaged-preview` (pushed, checks green, kept
  apart by the author): an incomplete whole WebP shown with its missing symbols
  zero-filled and a "damaged" mark (garbage after the hole: VP8's arithmetic coder,
  out/e36). Decide together with E37.

**Core and apps**
- USB-C audio on Android: reopen the stream when the device is unplugged / plugged.
- Long tests by hand (`-Plong`): an 8K picture on air-1024qam (~33 min), a 10-20 MB file,
  the receiver's peak memory over an hour on the phone, with `--ppm 30` (BigBuildTest and
  LoopbackTest exist; these runs: to check).
- A compact packet map in the waterfall's place when the waterfall is off.
- Archiving several files into one transmission (to discuss).
- Simulation: measured room impulse response sets; a port of the radio model to
  `channel.rs` only with the author's yes.

- **Compare the radio modems with an outside reference** (approved 2026-12-06):
  ProjectUltra's published HF table (peak SNR in 3 kHz; AWGN 20 dB -> 5.1 kbit/s, ITU Good
  20 dB -> 2.1 kbit/s, 16-FSK to -12 dB) against `fsk4` / `narrow-*` in `sweep.py` on the
  same channels (AWGN, ITU Good / Moderate, peak SNR, `--ppm 30`).
- **Receiver ideas for radio noise** (approved 2026-12-06, from ProjectUltra): per-carrier
  erasures for notches and in-band interference (check against our per-carrier weights,
  E7 / DECISIONS D3 first) and an impulse blanker for static crashes on SSB / AM.
- **Ideas from ggwave, to analyse later** (the author 2026-12-06: all of them, one at a
  time): a browser demo (the core in WASM + Web Audio, receive-only first: try Phonon with
  no install); a video / GIF with sound at the top of the README (best from the radio test);
  `pip install phonon` for makers (phonon-py wheels in CI); measure the airtime of a short
  text (20 bytes on `fsk4` / `room-bpsk`) against ggwave's ~1-2 s, then maybe a short-message
  path; receiving ggwave messages.
- **Measure ggwave against our FSK** (the author 2026-12-06: important, later): ggwave in a
  scratch venv (not a dependency) through our simulator (AWGN, room, SSB, FM, `--ppm 30`)
  beside `fsk4` / `narrow-bpsk`, same text, SNR sweep. Paper estimate: Normal ~-9 dB,
  Fastest ~-4 dB (3 kHz average) at 90-270 bit/s; the question is whether a 16-FSK modem
  beats 4-FSK per bit for Phonon (FT8-style ideas).
- **From sonance** (the closest analogue: OFDM + LDPC + fountain in Rust; approved by the
  author 2026-12-06, the first two singled out):
  - **Fuzzing the receiver** (`cargo fuzz`): targets for the header parser, the segment /
    packet parser and the streaming receiver: random audio and frames until something
    crashes or allocates without a cap (SECURITY.md, RULES 1 "a size from the air").
    Runs on demand, not in the normal test.
  - **A sync % / ok % split in live and radio test results** (preamble found but data
    failed vs nothing found), and the rule that a simulated result is labelled and never
    goes into a real-air table (HARDWARE_TESTS).
  - `cargo-deny`: dependency licences (GPL-compatible), advisories, duplicates checked
    automatically; one file + a row in `verify`.
  - A warning when the OS voice processing (AEC, noise suppression, AGC) is on: the PC
    side and a visible note in the app and in the bug report's diagnostics (Android
    already picks UNPROCESSED).
  - Ideas: CSS (chirp spread spectrum, LoRa-like) as a robust radio profile; chirp-code
    preambles so several senders can overlap.
  - **Try sonance against Phonon**, in the simulator and live (the author: the most direct
    analogue): same payload, same channels and devices, threshold and goodput.

## 5. Hardware

- **Radio test plan** (the author 2026-12-06: the next big step, also for the community: a
  short video "a picture through a radio" is the strongest thing to show). Each step a plan
  for the author first:
  1. Legality first: the Cobra MicroTalk FRS-100 work on FRS 462/467 MHz, not a band allowed
     for such radios in Ukraine (and martial law applies). So first **a cable test with no
     transmission**: audio out of the PC / phone -> the radio's mic input, the other radio's
     speaker out -> mic input, or a line-level loop through the radios' audio stages only.
  2. On air only with radios and a band that are allowed (PMR446 / LPD), after checking the
     rules.
  3. What to measure: every modem group through the radio's audio path, the channel test's
     verdict, the airtime of a 640x480 picture; then two-way modems on branches
     (half-duplex first). Results to HARDWARE_TESTS.md section 4.
- **PTT control** (the author 2026-12-06: a cable to the radio that keys PTT makes reception
  and the experience much better; today VOX or by hand). A design first: the options (a
  USB-serial RTS / DTR line, a CM108 USB sound card GPIO, a VOX tone ahead of the
  preamble, on the phone a headset-button / audio-tone interface), what each costs on the
  PC and on Android, the lead time before the preamble and the tail after the postamble.
  Approved takes from ProjectUltra (the author 2026-12-06): one PTT interface with
  kinds None (VOX) / serial RTS-DTR (with "inverted") / CAT through Hamlib's `rigctld` (TCP,
  hundreds of radios without own code), and a "test" button that keys the radio briefly;
  the lead and tail measured on the real radios (a radio is deaf 0.1-2 s after it stops
  sending: matters for two-way modems).
- **Radio passband measurement** (approved 2026-12-06, from ProjectUltra's bench
  checklist): radios in data mode, speech processing / EQ off, ALC not moving; 60 s of the
  receiver's own noise gives its RX shape, 60 s of white noise through the other radio
  divided by it gives the TX shape; the curve becomes a filter for the radio model (E33)
  and shows which `narrow-*` carriers survive. Part of the cable test; later the channel
  test could show it.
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

## 8. Related projects (checked 2026-12-06, GitHub)

Similar open projects, to learn from and to point people to; none has the whole of Phonon
(pictures + files + voice, radios and rooms, phone + PC, no receiver settings, SSTV).

| project | what | close to Phonon in | different |
|---|---|---|---|
| ggerganov/ggwave (~8k stars), wave-share | data-over-sound library (MFSK) | the idea, popular | ~100 bit/s, small messages, no radio focus |
| quiet/quiet (~1.7k) | data-over-sound library (liquid-dsp, OFDM / GMSK) | modem profiles, C library | no app, no pictures, quiet since years |
| secup/ProjectUltra (MIT, pre-alpha) | adaptive HF data modem over SSB, 16-FSK to ~5 kbit/s OFDM, TNC + desktop GUI | radio files, OFDM, constellation + waterfall, testers wanted | HF SSB only, PC only, needs a TNC client |
| sjqtentacles/sonance (MIT) | Rust acoustic modem: adaptive OFDM, LDPC, RaptorQ, WASM | the same building blocks | a library, rooms only, bit-loading needs a return channel |
| vladislav-n228/LOMP (GPL-3.0) | browser acoustic modem, files and photos, OFDM up to 64QAM, ultrasound mode | the closest app idea for rooms | one HTML file, rooms only, Russian UI |
| Thong66-arch/OpenPal (GPL-3.0) | EasyPal-like digital pictures over radio, 16-carrier OFDM + RS, GPIO PTT | pictures over radio | Raspberry Pi scripts, fixed modem |
| matveyb9/AudioModem (Apache-2.0) | Rust core + Flutter app, text and files | the architecture | early: WAV only, no live audio yet |
| ThomasHabets/hamtransfer | file transfer protocol over AX.25 | fountain-style transfer on radio | not a modem, needs a TNC |

Not on GitHub but the field: EasyPal / KG-STV (digital SSTV over DRM OFDM, closed),
VARA (closed), ARDOP, FreeDV / Codec2 data, fldigi + flamp, JS8Call. A look at what they do
for PTT and for radio audio levels belongs to the PTT design above.
