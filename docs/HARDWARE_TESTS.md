# Hardware tests

**What**: how live tests on real audio paths are done, what they taught, what works live
today, and the log since 2026-11-27. **Read** before a live test or when a change needs a
live check. **Not here**: commands in full ([COMMANDS.md](COMMANDS.md) 7), the first runs
1-13 ([history/hardware-tests-2026-11.md](history/hardware-tests-2026-11.md)), the
simulator studies ([DESIGN.md](DESIGN.md) E-numbers).

Stages: acoustic (speaker -> microphone) -> cable -> two radios (two Cobra MicroTalk
FRS-100 handhelds; a cable test first, through their external microphone / speaker jack).
Acoustic and cable tests do not transmit over the air; for on-air tests see CLAUDE.md 7.

## 1. How to test

**Live with the apps** (the usual way): PC app Transmit -> phone app Receive (or back),
"Save audio" on (default). Every recording is kept (PC: `out/live/live_*.wav`; phone:
`adb pull` into `out/live/phone`) and becomes part of the regression corpus that
`stream_regress` replays after every receiver change. A failure seen live is replayed on the
PC ("Open recording" or `decode.py`) before anything is changed.

**Tools** ([COMMANDS.md](COMMANDS.md) 7):
- `abtest.py`: live plans with interleaved variants, left speaker only (`all` = every modem
  once, `depth`, `lo64`, ...); `check PLAN REC.wav` gives complete / lost / SNR per
  transmission; `loop` plays and records with the PC's own microphone (one clock).
- `hwtest.py make / check / watch`: one file with the probe and a set of modems
  (`hwtest.MODEMS`: air / room 16QAM and QPSK at several code rates; `--modems` picks any
  set); `watch FOLDER` analyses every new recording into `out/hwtest/runN/`.
- `probe.py make / analyze`: a 12.8 s test signal: frequency response, SNR per profile,
  echo energy outside the cyclic prefix, clock error, level linearity / AGC, distortion,
  clipping. It and `hwtest.py` write `REC_ir.wav`, the measured impulse response (300 ms),
  which `simulate.py --ir` / `sweep.py --ir` replay (`channel.measured_model`): a change can
  be checked against a real path without recording again.
- `spectrum.py`, `constellation.py` (with the core's `constellation` example): notches,
  out-of-band energy, equalised points and SNR per carrier of a recording.

**Rules for a test** (each learned from a failure, section 2):
- Play from ONE speaker (the files are stereo with the right channel silent:
  `--speaker left`, the default). Windows audio enhancements off.
- Record with the Unprocessed (or Voice recognition) source; the apps do.
- Phone lifted so that its bottom-edge microphone aims at the speaker grille, not flat on
  the desk. Note the placement and the distance of every run.
- Keep the volume the same for the probe and the transmissions. The probe's SNR is in
  3 kHz, **peak reference** (a sine with the transmission's peak, `pipeline.AMPLITUDE`).
- Nobody moving near the phone or the speaker unless that is the test; no GPU training
  (fan noise).
- Log the run below, failures included: they are the useful part.

## 2. What we know (the lasting findings)

| finding | run |
|---|---|
| Two laptop speakers playing together make a two-path channel (2nd arrival 0.1-0.5 ms later at -0.3..-1.7 dB): a comb filter with ~20 dB notches every ~2 kHz that killed single FSK tones. One speaker only. | 5 |
| A phone recorder app may process the sound (expander, multi-band compressor) in a way the probe does not show; with the Unprocessed source the path is linear. | 1, 3, 4 |
| Reverberation, not noise, limits acoustic links: energy beyond the guard interval is interference that no SNR removes. At ~2 m: SIR limit -0.2 dB with an 8 ms guard, 14.3 dB with 42 ms, 29 dB with 90 ms (RT60 ~200 ms). | 1, 9 |
| The robust hopping header decides whether anything is received in a room; the fast header broke on a room's echo at 50 cm, the air header (v8) reads there. | 1-4, 15 |
| air is a close-range profile (fails at ~2 m); room is for distance. | 12, 9 |
| At 50 cm the data SNR stops at ~18 dB whatever the modem (the room's echo beyond the 20 ms prefix); touching the speaker: ~31 dB. 64QAM is the densest that passes at 50 cm. | 15 |
| The phone's microphone hole is in its bottom edge: flat on the desk it loses 15-20 dB at 5-12 kHz, which kills everything above 16QAM. | 15 |
| air-4096qam needs a median carrier SNR of ~32 dB; the typical position (laptop speaker, volume 50 %) gave 27.6 dB with room notches at 7.8 / 9.2 / 12.1 kHz. | 17 |
| A waved hand = a step in the channel's phase for ~0.5 s: a lost block. One notification sound = one lost block (1.1 s for air-16qam); the repair covers one. | 11, 12 |
| A few centimetres of placement change the echo pattern decisively (same "next to the speaker", -2.3 vs -0.6 dB direct energy). | 11 |
| The laptop's codec has a fixed speaker EQ (high-pass, -15 dB notch near 2.8 kHz); no AGC or noise suppression on its microphone. | 14 |
| The 7 kHz Doppler pilot is worth +5.6 dB of data SNR live (dense QAM, phone at the speaker). | 15 |
| Run-to-run spread at the same placement is about a factor of 2 in raw BER: a mode that decodes once near its code's limit is not yet safe. | 7 |
| The laptop cannot play a very quiet signal: Windows applies the volume digitally before a 16-bit DAC (the only format offered), so a file a few tens of LSB loud at 15 % arrives low or not at all, and at 100 % sub-LSB audio is dropped even with dither. A low SNR live is made with noise in the file, or with acoustic distance. | 34 |
| Switch-mode supplies fill the ultra band with broad hash: +20 dB by the laptop's supply, +28 dB by a cheap 5 V charger; on the laptop itself it is clean. The audible band stays flat and quiet. | 33 |
| M-FSK touching the speaker holds its simulated noise threshold live within ~1 dB, received by the app as in use. | 32, 34 |
| A phone being charged picks up its charger: a comb of lines ~527 Hz apart up to 23 kHz, the strongest at 18.98 kHz (-88 dBFS, +39 dB over the noise), gone on battery. Ultra tests: on battery. | 44 |
| A phone moving in a hand (30-50 cm, ~0.06 m/s) costs air ~10-20 dB of SNR: the echo's notches above ~12 kHz move within 0.1-0.2 s, each path by its own amount, which the Doppler pilot cannot undo. 16QAM is the densest that passed. | 44 |
| Closed doors stop the ultra band (at least ~17 dB, nothing noticed); the audible room-fsk64 passes them, three rooms away. | 44 |
| Ultra reaches, laptop at 70 %, open air: qpsk 10 m, bpsk 16 m, qpsk-x5 / -x11 (experimental) 35-39 m, fsk64 42 m and more. The air takes 0.5 dB/m. | 47 |
| Walking, only the M-FSK pass in ultra (fsk64, room-fsk64): many paths, each with its own Doppler. Standing with the phone in the hand is no problem. | 47 |

## 3. What works live today

Laptop left speaker -> Galaxy S23+ (app), unless noted. Complete = picture byte-identical.

| modems | touching, phone lifted | 50 cm | ~2 m | laptop -> own mic (reverberant) |
|---|---|---|---|---|
| fsk4, narrow-\*, room-\* | complete (run 15) | | room-bpsk only (run 9, old header) | complete (run 14) |
| air-bpsk / qpsk / 16qam | complete | air-16qam complete, SNR 15 (run 15) | fails (run 12) | complete |
| air-64qam | complete | complete, SNR 18 | | 190/320 lost |
| air-256qam ... 4096qam, 1024qam-lo64 | complete, SNR 29-31; 4096qam 60 kbit/s net | headers only (SNR 17-19, need 24-36) | | nothing |
| ultra-\* | complete | | | up to 64qam complete |
| air-analog, neural (DeepJSCC) | PSNR 34 / 31 dB at 720p | PSNR 25.5 / 29.7 dB | | analog PSNR 24 dB |

Through a radio (runs 23 and 46, two FRS handhelds, acoustic at both ends): narrow-16qam and -64qam
complete every time, room-16qam and room-64qam (once each; these radios pass up to ~5 kHz), narrow-256qam 2 of 5
(a low battery, run 46), fsk16, fsk64, SSTV; air-\* does not fit. Not yet live: room-\* with the air header (TX-7) at 2-3 m;
a radio through a cable; SSB.

## 4. Waiting for a live test

- The 5G NR codes (TX-11 / RX-22, DECISIONS D1): an A/B of old (`--fec ldpc12-reg` etc., a
  tool's choice only) against new codes through the two FRS handhelds and acoustically at
  the edge SNR; the decode speed on the S23+ (`ldpc_bench`) before stage B's default. Both
  apps must be updated together (an older receiver refuses fec ids 4-6).

- room-\* with the air header (TX-7, DECISIONS C9) at 2-3 m; new room recordings for the
  corpus; then a checkpoint tag for TX-8 / RX-15 (TX-8: the BPSK carrier turn, DECISIONS B14).
- The apps' robustness (DECISIONS H5): a phone call while listening, unplugging a USB audio
  adapter, an 8K picture.
- The phone's windows and sound (2026-12-23, compiled and not tried; ~12 min):
  1. Open Phonon, Home; Gallery -> a picture -> Share -> Phonon; Back until the Gallery is gone; Phonon from
     its icon; Transmit -> choose a picture: the picture comes, the app does not close. The same from two other apps.
  2. Listen with "Save the audio heard" on; a call of 20 s: the line says the microphone is silent, then no
     longer; listening goes on.
  3. Receive -> "Save picture as...", turn the phone while the system's window is open, Save: the file is not
     empty. The same with Transmit -> choose a picture, and with a voice message being recorded.
  4. Send for 30 s by cable, a message comes meanwhile: its tone is not in the sound. Then a call. Then pull the
     cable out: sending stops and says so.
- New app features: drop, paste and the transmit queue on the PC; share, paste and the queue
  on the phone.
- The constellation on the receive panel, live on the PC (the phone: run 19); the round
  cloud of a BPSK modem since TX-8 (ultra-bpsk).
- The packet map's FEC-margin colours and the advice line (DESIGN E34; M-FSK: E86), on both apps.
- Transmit's recent-modem grid (3 x 2, a modem keeps its place) on the phone.
- The neural modems live on the phone: reception and decode time.
- The PC's loopback input ("Loopback: <output>" in Settings -> Input): receive a WebSDR
  or another program playing on the PC.
- Listening that ends by itself: the end after "Stop when nothing is received for" (Settings ->
  Receiving; at least 1 h) and the notification that says why. The rest was checked on the phone
  on 2026-12-04 (add4078): the permission is asked on the first Listen; the notification's Stop
  ends it; a swiped notification comes back; the app swiped from the recent apps stops
  listening, the Home button and the screen off (20 s) do not.
- Notifications (2026-12-05): on the phone, a 10-min transmission with the screen off, first
  with the old APK (does Android stop it?), then with TransmitService; Stop from the shade; a
  queue's "Sending n of m" and its bar; the received notification (sound, one picture shown,
  several listed, gone when the app opens, the lock screen shows only the count). On the PC:
  the tray menu, a Windows notification when the window has no focus, the taskbar bar.
- Lower PAPR targets (TX-10, DECISIONS B7, DESIGN E37 item 8) through a radio, acoustic
  coupling (speaker -> the radio's microphone, the other radio -> a microphone; no cable
  yet): narrow-16qam at 7 vs 8 dB around its threshold (18-20 dB in the FM model; 8 is the
  default until this test), and narrow-bpsk / -qpsk at 4 dB (TX-10) vs 6 (TX-9).
  `abtest.py make papr`, `play papr` into the radio, the other radio recorded (Save audio),
  `check papr REC.wav` (12 min, 36 transmissions, A B at 0 / -6 / -12 dB, twice). Compare
  complete / codewords lost, not the SNR column: it includes the variant's own clipping
  noise (the plan's own WAV: 16qam 21.3 / 18.2 dB at 8 / 7, bpsk / qpsk 12.3 / 15.7 at
  4 / 6; all 36 complete). Run 24 did it at 0 ... -30 dB: no variant failed alone; still
  to do, near the thresholds: 16qam 8 vs 7 at -19 ... -23 dB in 1 dB steps, qpsk / bpsk
  4 vs 6 at -34 / -38 dB (the same setup, ~11 min).
- The two radios: a cable test first (`probe.py` through the radio's jack, then the narrow
  modems and fsk4 with `--fm-comp` and a lead-in tone; E33's VOX findings).
  The radios: Cobra MicroTalk FRS-100 (FCC ID BBOFRS100, 1998). Two jacks on top: Mic 2.5 mm, Spkr 3.5 mm (mono), 10 mm
  apart, as Icom's two-pin plug has them; Kenwood's (Baofeng, AIOC) has the two the other way round and must not go in.
  To measure before a cable is made: the contacts of the Mic jack, its voltage, what keys the transmitter (33 kOhm to
  ground as in Icom's, or 2 kOhm), whether the radio's own PTT button sends the jack's sound.
  The author's interface (2026-12-27; a proposal by calculation, NOT built yet): a USB sound card, three 600:600 ohm
  transformers (the radio is wholly apart from the computer's ground), PTT by the tone in the right channel (ROADMAP "PTT
  tone on the other channel"), the plug and its cord cut from an Icom two-pin headset:

  ```
  L out --T1-- 10k --+                                      T1, T2, T3: 600:600 ohm audio transformers
                  [1k trimmer]--wiper-- 1u --+--------> Mic tip (2.5 mm)
                     |                       |              GND here = the Mic jack's sleeve only
                    GND                     Rptt            Rptt: 33k (Icom's way) or 2.2k (Cobra's later sets),
                                             |               to be found: the largest that keys, then half of it
                                             +--- push button to GND (PTT by hand, beside the transistor)
                                             C
  R out --T2-- 1u --+--|>|--+---- 10k ------B  BC547C
                    |  D2   |                E
                 D1 ^      1u // 100k        |
                    |       |                |              D1, D2: BAT85 (Schottky)
                   GND     GND              GND             1 nF from the Mic tip to GND, at the plug

  Spkr tip, sleeve (3.5 mm) --T3-- 10k --+-- 1u --> card's mic input
                                        1k
                                         +--------> card's ground
  ```

  The same with a ready-made box (the author: ideally only wires to move; NOT tried yet): BTECH APRS-K1 PRO ($39.49: USB-C
  sound card, keys PTT by itself when there is sound), its Kenwood plug cut off, the Icom headset's put on:
  its 2.5 tip (speaker) -> Spkr tip; its 2.5 sleeve (ground) -> both sleeves; its 3.5 ring (mic) -> 1u -> Mic tip; its 3.5
  sleeve (PTT, joined to the 2.5 sleeve to key) -> Rptt -> Mic tip; its 3.5 tip (+V) is left alone, isolated. First see that
  the radio's two sleeves are one ground. Buyers tell of the transmitter getting into it: ferrite, the box away from the radio.

## 5. Log (since 2026-11-27; runs 1-13 in history)

### Run 14 (2026-11-27): the laptop's own speaker -> its own microphone (`abtest.py loop`)

Remote session, nobody in the room, fans stopped before each playback. Left speaker only,
the GUI's path (default MME devices), Windows volume as in the phone tests.

**Path check first** (`probe.py`; recordings in `out/hwtest/laptop/`): Windows audio
enhancements are off for both devices (registry `DisableSysFx = 1`; the Nahimic and Realtek
services run, their APOs are not loaded). Output, recorded through the Stereo Mix: linear
(level error 0.0 dB per step, THD 0.0 %), flat +-0.6 dB from 150 Hz to 20 kHz except a
fixed high-pass (-20 dB at 100 Hz) and a narrow notch (-15 dB near 2.8 kHz, -1.6 dB at
400 Hz) BEFORE the Stereo Mix tap: the codec's own speaker EQ ("HAP"), present in every
earlier laptop test too. Microphone: linear (+0.1 dB), THD 0.3 %, noise 47-52 dB below
the peak (3 kHz): no AGC, compressor or noise suppression. But the path is reverberant:
the speakers face the desk, the microphone sits in the screen bezel, so a smooth tail of
room reflections runs to ~90 ms; the energy beyond air's 20 ms prefix is only 13 dB down.

**Every modem once** (`abtest.py loop all`, 6.2 min):

| modems | result |
|---|---|
| fsk4, narrow-bpsk / qpsk / 16qam, room-bpsk / qpsk / 16qam | all complete, 0 lost |
| air-bpsk / qpsk / 16qam | complete, 0 lost (air-16qam 17.6 kbit/s with the overheads of an 8 s test) |
| air-64qam | 190 / 320 lost |
| air-256qam / 1024qam / 4096qam / 1024qam-lo64 | nothing |
| ultra-bpsk / qpsk / 16qam / 64qam | complete (ultra-64qam: 7 / 44 lost, the repair covered them) |
| ultra-256qam | nothing |
| air-scan-analog | picture, PSNR 24.1 dB vs the sender's preview (training SNR 14.4 dB) |

1. No processing in the laptop's audio path that our tests must work around; the
   codec's fixed speaker EQ is linear and costs a few carriers near 2.8 kHz.
2. This placement is a reverberant room channel (~13 dB echo SIR for air): air-16qam is
   the limit there, the dense modes need the phone close to the speaker (direct sound).
3. The laptop self-test has one clock (no clock error) and cannot replace the phone tests;
   it is good for the robust modes and for regressions of the whole chain.

### Run 15 (2026-11-27 / 28): every picture modem, two distances, phone placement

Laptop (left speaker only, `abtest.py play`) -> Galaxy S23+ app (Receive, Listen, Save
audio), analysed on the PC with `abtest.py check` (recordings and check outputs in
`out/abtest/live/`). Pictures by modem (the author's choice): 16QAM-1024QAM a Full HD
photo, 4096QAM a 4K photo, the analog line scan and DeepJSCC (E27) a 720p photo, ultra-qpsk
and slower the test card at 320x240, the rest the test card at its own size. `fast` = 3
rounds of the fast modems, `slow` = 2 rounds (the slowest once). TX-4 / RX-9 unless noted.

**Position 1: phone touching the left speaker, bottom edge lifted by its charging cable**
(`pos1_*`, 19:24): **61 of 61 transmissions complete.**

| modem | rounds | SNR (dB) | note |
|---|---|---|---|
| air-16qam / 64qam / 256qam, Full HD | 3/3 each | 22.7 / 25.4 / 28.7 | 0 lost |
| air-1024qam, Full HD | 3/3 | 24.7-30.8 | 39-242 first-pass failures, the echo canceller (RX-9) fixed them |
| air-1024qam-lo64, Full HD | 3/3 | 31 | 0-6 first-pass failures |
| air-4096qam, 4K (202 kB WebP) | 3/3 | 31 | **26.9 s = 60 kbit/s net, byte-identical**; the first pass loses ~1590 of 1600 codewords, the echo canceller recovers all (tag `checkpoint-4096qam-live`) |
| air-scan-analog, 720p | 2/2 | - | PSNR 34 dB, 65 s |
| DeepJSCC, 720p | 3/3 | - | PSNR 31.1 dB (the model's ceiling) in 4.2 s |
| `slow`: air-qpsk / bpsk, room-16qam / qpsk / bpsk, narrow-16qam / qpsk / bpsk, ultra-256qam ... bpsk, fsk4 | 22/22 | 9-22 | 0 lost |

**Position 2: 50 cm from the left speaker, parallel to it, propped up on a mug.**

| modem | header v7 (TX-4, 19:51, `pos2_*`) | header v8 (TX-5 / RX-10, 11-28 00:15, `pos2v8_*`) |
|---|---|---|
| air-16qam, Full HD | 2/3 (48 lost each) | **3/3**, 0 lost, SNR 15.2, 19.3 kbit/s |
| air-64qam, Full HD | 0/3 (no header) | **3/3**, SNR 17.9, 26.5 kbit/s; ~450 of 512 codewords fail the first pass, 33-93 lost after the echo canceller |
| air-256qam / 1024qam / lo64 / 4096qam | 0/12 | 0/12, every header read, SNR 17-19 (needs 24-36) |
| air-scan-analog, 720p | 0/2 (no header) | **2/2**, PSNR 25.5 dB |
| DeepJSCC, 720p | 0/3 (no header) | **3/3**, PSNR 29.5-29.9 dB |
| total | 2/23 | **11/23** |

1. Header v8 (the air header, E28) works live: every header of the 23 transmissions at 50 cm
   is read (v7: most were lost to the echo and the echo-biased frequency offset).
2. At 50 cm the data SNR stops at ~18 dB whatever the modem: the room's echo beyond the
   20 ms prefix, not noise (touching: 31 dB on the same modems). 64QAM is the densest that
   passes; 256QAM and up need a longer guard or a better echo canceller there (next step).
3. DeepJSCC degrades least with distance (31.1 -> 29.7 dB); the line scan 34 -> 25.5 dB.
4. The phone decodes dense QAM ~3x slower than real time (Python on the phone): the 10 min
   test needed ~20 min before the app's recording file was complete. Fixed for the file in
   8406bdc (the WAV is written on the recorder side); decoding speed: the apps run on the
   Rust core since 2026-11-28 (run 16).

**Phone placement (lifted vs flat, `abtest.py lift`, 23:44, touching the speaker, TX-5 /
RX-10, 3 rounds per placement with 15 s pauses to move the phone):**

| modem (30 kB) | lifted (bottom edge on the cable) | flat on the desk |
|---|---|---|
| air-16qam | **3/3**, SNR 22.9 | **3/3**, SNR 18.8 |
| air-256qam | **3/3**, SNR 30.2 | 0/3, SNR 18.4 |
| air-1024qam | **3/3**, SNR 31.2 | 0/3, SNR 23.2 |
| air-1024qam-lo64 | **3/3**, SNR 32.5 | 0/3, SNR 22.8 |
| air-4096qam | **2/3**, SNR 31.5 | 0/3, SNR 22.4 |

5. The microphone hole is in the bottom edge: flat on the desk it loses 15-20 dB at 5-12 kHz
   (the low carriers are unchanged), which kills everything above 16QAM. Lifted, it aims at
   the speaker grille. This, not a transmitter change, was why 1024QAM "got worse" in the
   evening: the A/B test of transmitters (`abtest.py tx1024`, 23:14, phone flat) failed
   alike for every one of them, TX-1 of 2026-11-26 included. That run also measured the
   7 kHz Doppler pilot: +5.6 dB data SNR (TX-4 23.3 dB vs 17.7 dB without the pilot).
6. With the phone lifted the author received air-4096qam on the phone itself (RX-10, live).

**DeepJSCC on one of the author's photos** (720x1280, touching, 23:59): PSNR 24.5 dB
(value SNR 20.6 dB, clock -17.5 ppm), 5.35 s on air; a detailed photo, so below the
31 dB of the smoother 720p test photo.

### Run 16 (2026-11-28): the Android app on the Rust core, both ways

The core app on the S23+ next to the laptop (tag `checkpoint-android-core-live`, TX-5 /
RX-10; from core plan 11 step 9 D, history/core-plan-2026-11.md):

| direction | content | result |
|---|---|---|
| laptop -> phone | picture, air-qpsk; air-16qam | complete; air-16qam SNR 22.5 dB, 48/48 |
| laptop -> phone | text message | received |
| laptop -> phone | file | byte-equal |
| laptop -> phone | sealed message | wrong passphrase refused, the right one opens it |
| laptop -> phone | analog picture | carrier SNR 28.9 dB |
| phone -> laptop | picture built on the phone, air-16qam | 48/48, decoded by `decode.py` on the core |

### Run 17 (2026-12-01): air-4096qam almost stopped passing

Laptop speaker -> S23+ app, several distances and speakers (`out/live/phone/live_20261201_2143*`
.. `2150*`); the phone's APK had the core of the stability rework (before the P7a echo fix).

1. In the typical position (laptop speaker, volume 50 %) air-4096qam failed in every block
   (`live_20261201_214914`: 0 of 64 per block, median carrier SNR 27.6 dB, lost 2909 of
   3008 codewords). With the microphone held into the speaker at volume 15 %
   (`215026`) it decoded perfectly (SNR ~36 dB). It never needed that before: the margin
   was tiny (+0.4 dB on 11-30).
2. **Not a receiver regression** (bisect 2026-12-02): `stream_regress` on 11 recordings at
   the commit before the clock fix, at the APK's core and at HEAD: the APK's core and HEAD
   are equal everywhere, the older one the same or worse; 214914 fails identically
   everywhere. The transmitter was unchanged since 11-28. 4096QAM successes are at median
   SNR 32.0-36.3 dB (`live_20261130_191037` 32.0 dB: 10 of 2944 lost, marginal). Results:
   `out/regress/bisect4096/`.
3. Cause: the channel. `spectrum.py` shows deep irregular notches in 214914 (12.1 kHz
   ~-20 dB, 9.2 and 7.8 kHz, smaller at 2.3, 4.6 and 16.5-17 kHz) and only weak spurs out of
   band (room reflections, not distortion); 215026 is smooth. The constellation tool
   (made for this, `constellation.py`): pilot SNR median 28.4 dB in 214914 with the same
   notches, uniform in time; 37.1 dB in 215026. 4096QAM's decision-directed EVM saturates
   at ~36 dB.
4. Idea from it (after the rework): bit loading / skipping notched carriers (E23).

### Run 18 (2026-12-04): ultra through the laptop's speaker, the new app

Laptop's own speaker (the output device named: Windows' default was the headphones) -> S23+
app (add4078), the author at the PC. The distance was not noted. Signals: `out/hwtest/run18/`.

| content | result |
|---|---|
| pictures, ultra-bpsk / qpsk / 16qam / 64qam | all complete on the first try; ultra-64qam at SNR 19.6 dB, margin only +0.6 dB |
| text message, file | received |

1. Movement near the devices gives Doppler in the ultra band: repeat a failed transmission
   before calling it a bug.
2. Three app bugs found and fixed, each with a test: a picture saved under the first modem's
   name (a62b743), a file shown under the old picture (d99bf5d), the contrast slider reversed
   (a7dd6e1). The phone gets them with the next APK.

### Run 19 (2026-12-05): the constellation view, ultra to the phone

Laptop's left speaker -> S23+ app, driven and photographed over adb; the distance was not
noted. Signals (nothing audible: -84 dB below 16 kHz) in `out/hwtest/run19/`.

| signal | result | SNR (margin) |
|---|---|---|
| picture, ultra-64qam | complete | 30.2 dB (+11.2) |
| picture, ultra-16qam | complete | 23.9 dB (+12.9) |
| picture, ultra-qpsk | complete | 17.1 dB (+15.4) |
| picture, ultra-bpsk | complete | 17.5 dB (+19.0) |
| file, ultra-16qam | complete | 22.6 dB (+11.6) |

1. All on the first try, each picture saved under its own modem's name (a62b743 checked live).
2. The constellation follows every block; after a reception it shows by itself for 10 s, a new
   transmission or a tap ends it, one chosen by hand stays.
3. Found live only: the postamble (a header after "done") looked like a new transmission and
   hid the points at once; now told apart, with a test on the real core.
4. BPSK's clouds are flat: the transmitter's clipping noise is all on the data axis (ROADMAP 4).

### Run 81 (2026-12-31 01:31-01:46): two links driven by script, by air and by ultrasound (TX-47 / RX-87 / LINK-2.2)

The phone (volume 7 of 15) and the laptop (35 %) at opposite ends of a room, both at rest; `out/hwtest/run81/`.

1. By air: linked, `/ping` 4.2 s both ways, a picture of 11 kB by air-qpsk in 13 s, one of 15 kB back; after `/test` both sides sent by air-16qam (11 kB in 9.3 s). Every message and picture arrived, every burst of data at the first try.
2. By ultrasound: linked in 10 s, `/ping` 5.4 s, 5 kB by ultra-room-16qam in 22 s, 15 kB back in 43 s (a short burst by 16QAM, the rest by 64QAM: 100 of 100 codewords).
3. The same picture sent twice. The phone asked what the PC has of it, the PC said "nothing", and took the picture that then came for a sign that its receipt had not been heard (`Station::data`: whole before, and told of last): the next frames went by room-fsk16. Cured in LINK-2.3 (J36).
4. The phone's goodbye by room-fsk16 was not read, though strong: found by its start mark (8.7), the echo of the far wall fills the next tones. The second, by room-fsk64, was; 13 s more. The recording gives the same offline.
5. Small, both changed after it: a picture that came again kept the modem of the first time in the chat; on the PC's Transmit screen "4096QAM · eXtreme" ran into its speed.
6. Memory: the PC 410 MB at the start, 840-898 during both links; the phone 130 MB at the start, 264-304 during them, 382-415 on Transmit after them.

### Run 80 (2026-12-30 23:18-23:39): a talk by ultrasound, then from another room (TX-47 / RX-86 / LINK-2.1)

The phone and the laptop, the author; `out/hwtest/run80/`. The laptop hears the phone at 5-8 dB from the far room, the phone hears the laptop at -6 .. -8.

1. Side by side: a picture of 32.6 kB by ultra-room-64qam, 276 codewords of 276; its last 21 packets went in a burst of their own (the author: that could be without a break). Cured in LINK-2.2 (J35).
2. From the far room everything arrived, with 30-70 s for some messages: the laptop's receipts were not heard. Of those heard "all of it": ultra-qpsk-x7 (0.9 s) 18 of 21 (13 of 16 to the phone), ultra-room-fsk16 7 of 12, ultra-room-fsk64 9 of 9. Cured in LINK-2.2 (J35).
3. ultra-room-qpsk lost three single blocks at 1.7, 4.2 and 7.3 dB where ultra-qpsk-x3 came each time (the author: x3 seemed sturdier; it was).
4. The author's notes: the waterfall could show the ultrasonic band alone in this mode; `/test` does not say whether the channel moves (by ultrasound nothing measures that).

### Run 79 (2026-12-30 22:53-23:09): two links by air side by side (TX-47 / RX-86 / LINK-2.1)

`out/hwtest/run79/`. Receipts of 0.9 s: 37 of 37 heard, everything arrived, 1024QAM both ways. A probe with 24 of 24 codewords was thrown away for its short header: cured in RX-87 (B54). 1024QAM only after a burst of 256QAM though 64QAM came at 39 dB, and told on after it lost half: cured in LINK-2.2 (J34). Once the PC's receiver was 1.2 s behind: not looked into.

### Run 78 (2026-12-30 22:41-22:53): a link by air, the phone at a low volume (TX-47 / RX-86 / LINK-2.1)

`out/hwtest/run78/`. Receipts of 0.72 s: 10 of 10 heard, fsk16 3 of 3, fsk64 3 of 3. One text took 70 s: air-qpsk was told at frames of -3 dB (cured in LINK-2.2, J34); a room-fsk64 block at -7.5 dB lost to the room's low noise (cured in RX-87, B54).

### Run 77 (2026-12-30): two old Cobra radios, speaker to radio to speaker to phone (TX-47 / RX-86)

`out/hwtest/run77/`. One way. No direct path from the laptop to the phone (nothing over -47 dB before the main arrival). The limit is distortion, not noise: residual -17 dB after a linear fit, noise -37 dB, third harmonic about -16 dB. narrow-16qam 40 of 40 codewords, narrow-64qam 26 of 48,
narrow-256qam and denser none. The baseline for radios with a cable.

### Run 76 (2026-12-30 20:36-20:55): a talk by air, the phone carried away and turned down (TX-47 / RX-85 / LINK-2.0)

The phone and the laptop, the author; the recordings and logs of both in `out/hwtest/run76/`.

1. The call that rings, an answer by a tap, three pictures and some 20 messages: all arrived. The receipts of 0.9 s: 17 of 17 heard; of 0.72 s only one was sent (the setting of the side that answers counts).
2. Away from the PC 4 bursts were not heard at all: 2 by their start mark alone, 2 too weak. Cured in RX-86 (B53).
3. A picture at 16QAM for nothing, slow receipts from a PC that was heard well, a receipt over the end of a burst. Cured in LINK-2.1 (J33).
4. The author's note: an edited message is to show one tick until the partner has it. Done.

**Open**: receipts of 0.72 s, the ultrasonic link.

### Run 75 (2026-12-30 09:16-09:31): two links by air (TX-46 / RX-81 / LINK-5.0)

The phone and the laptop, the author; logs, the phone's recording and pictures in `out/hwtest/run75/`.

1. Everything arrived; `/signal`, `/test`, the beacon and a deletion for both worked. `/test`: phone to PC whole up to air-256qam, PC to phone up to 64QAM.
2. Both at once, after a probe at air-256qam: the phone said "missing all", 0.6 s later had it whole and said so too, over the PC's text (10 s lost; the test called 256QAM 0 % for it). Cured in LINK-5.1 (J26).
3. The author's notes: a message deleted for both is to stay until the partner has answered; the pictures in the chat are coarse; the words beside "End the link" are cut on the phone. All three changed after it.

### Run 74 (2026-12-30 00:43-01:18): 35 minutes of a talk by air (TX-46 / RX-81 / LINK-4.4)

The phone and the laptop, the author; a recording and both logs in `out/hwtest/run74/`.

1. Everything arrived, also many messages one after another, and at the phone's volume 5 of 15 with fans on.
2. A receipt said "53 of 144 missing" a second before the picture was whole: 20 s of packets nobody needed. And 9 s of silence after a room-fsk64 block. Both cured in LINK-4.5 (J21).
3. The author's notes: a picture did not keep its place among the words sent after it; the map of packets only over the first of the messages that go together; the question before a text after a silence is dear. All in LINK-5.0 (J22, J23).

### Run 73 (2026-12-29 23:29-23:41): the new live camera, eXtreme files (TX-45 / RX-80)

PC to phone, the author; recordings and block lists in `out/hwtest/run73/`. Analysed in DESIGN E108.

- **Live near the speaker**: 1024QAM, 4096QAM and extreme-16384QAM all shown, "better than it was, but very unpredictable delays". Starts of pieces 3, 5, 8 of 13 not found at 30 dB, 4 s of film each.
- **Live 16QAM across the room**: nothing for 33 s at 9-12 dB (it needs ~13; run 71 had 13-15 there), then 20-24 dB and every block whole, but two pieces with a header and no blocks.
- **Files, the phone at the speaker**: extreme-16384qam 4 kB whole (40.6 dB) and 1.35 MB whole (39.6 dB, 285 of 6355 codewords failed first); extreme-4096qam 1.35 MB not whole (36.7 dB, 3 of 4 objects). The block before each new start lost most.
- Led to E18 (the next piece known, a constant delay) and B53 (the mark).

### Run 72 (2026-12-29 21:08-21:43): texts by air-qpsk live, the PC's camera (TX-44 / RX-79 / LINK-4.3)

The phone and the laptop. Recordings: out/hwtest/run72.

1. **The link, 11 minutes**: every message came at the first try. 12 texts by air-qpsk, 79-3697 B, 17.2-25.8 dB: no codeword lost; ~5.5 s from the send to "delivered" for one block, 3697 B 8.8 s. A file and a picture by air-16qam: 144 and 240 codewords, none lost, the picture from the room's far side with people talking.
2. **A slow beginning**: one frame heard at 3.2 dB (those before it 7.2 and 6.5, those after 14.3 and 10) made the first burst of a picture go by room-fsk64: 17.8 s for one packet of 129. Open (ROADMAP 1).
3. **The order**: a text sent after that burst stood before the picture in the receiver's talk. That burst is told only with its end, so the picture was not "coming" yet. Fixed, `a_text_after_a_slow_beginning`.
4. **The PC's camera** works. To the phone: narrow-16qam 3 of 3 blocks whole; extreme-4096qam 7 of 10; extreme-16384qam 0 of 6.
5. The author: the new start is very good; the longest texts might go faster than air-qpsk (open).

### Run 71 (2026-12-29 19:26-19:45): the short start across a room, the link, the live camera (TX-44 / RX-79 / LINK-4.2)

The laptop and the phone. Recordings: out/hwtest/run71.

1. **One way, the phone at the other end of the room**: 4 of 4 air-16qam transmissions whole (4389 B the largest, 48 of 48 codewords), 13.2-14.9 dB. Two starts were found with a score of 0.47-0.48, near the threshold.
2. **The link**, 5 minutes: 77 kB in 51 s, a picture of 47.7 kB by air-64qam in 15.2 s, no packet lost; one word in frames 5.4 s.
3. **The live camera**, the phone in a hand, 170 s, three streams: air-64qam 10 of ~19 pieces whole, then 0 of 10 and 3 of 17 (air-256qam seen). Whole while the path changed by less than ~1 cm/s, nothing above ~1.3 cm/s; air-256qam nothing even at rest at 29 dB. In the third 0.6-1.7 s of silence between pieces: the phone did not encode in time. The author: long delays, breaks all the time (DECISIONS E16).
4. The author: a picture sent again was shown again by its sender only (J18); the switch of a modem's kinds does not belong in the list (I14).

### Run 70 (2026-12-29 08:56-09:19): video, and files of minutes (TX-41 / RX-75)

The laptop's speaker, the phone's microphone at it. Recordings: out/hwtest/run70. Analysis: DESIGN E102.

- **Video while it is received**: 548 kB on extreme-4096qam and on air-1024qam, received three times; it played while it arrived, faster than needed (the author: looks surprisingly good). Its bitrate follows the modem since (E15).
- **7 MB on extreme-16384qam**, 5.5 minutes: 99.6 % of the codewords live, 33183 of 33184 packets in the end, and yet no file: the one missing packet was never sent again, for "send more" began with the other parts. Fixed: DECISIONS B48.
- The volume was changed during one transmission: 5 blocks lost. Leave it alone while it plays.

### Run 69 (2026-12-29 02:20-02:28): the short start live, and which volume (TX-40 / RX-74)

The PC app -> the S23+ at the speaker, extreme-16384qam, 16 recordings in `out/hwtest/run69/` (not in git). The start of 0.12 s was read
in all 16.

**One picture at six volumes** (1080 x 1920, AV1, 2367 + 99 177 bytes, 4 blocks, 620 codewords); the two right columns: white noise
added to the recording afterwards, at -52 / -50 dBFS:

| volume | codewords | SNR shown | level, rms | peak | with noise -52 | -50 |
|---|---|---|---|---|---|---|
| 10 % | 0 | 33.1 dB | -43.6 dBFS | | | |
| 20 % | 620 | 39.1 | -33.5 | | 359 | 68 |
| **30 %** | 620 | 40.5 | -27.5 | -6 dBFS | 588 | 318 |
| 40 % | 620 | 40.3 | -22.4 | -0.2 | 446 | 167 |
| 50 % | 620 | 40.1 | -19.4 | 0 (18 samples at the limit) | 577 | 284 |
| 60 % | 617 | 38.9 | -16.5 | 0 (80 clipped) | 336 | 46 |

Take about 30 %: louder brings nothing (the modem's own ceiling is 44-47 dB), and from 50 % the microphone's side clips.

**Long ones** (770-804 kB, 24 blocks, ~37 s on air, 166-173 kbit/s of content): two of 3720 / 3720 codewords, one of 3719. Two
failed: too quiet (-37.8 dBFS: 1874 of 3720), and the loudest (-14.4 dBFS), which broke off after 19 s. **One block** (129 codewords): two whole at
41 dB, two too quiet (none).

Run 68 was at -14.1 dBFS: too loud (another speaker had been turned down by mistake).

### Run 68 (2026-12-29): extreme-16384qam for the first time (TX-39 / RX-73)

The PC app -> the S23+ at the speaker, one picture: 1080 x 1920, AV1, a preview of 2367 bytes and 99 177 of the picture.
Recording: `out/hwtest/run68/a_extreme_first.wav` (not in git).

620 of 620 codewords at the first pass, the SNR shown 38.8-39.7 dB. With noise of the signal's own spectrum added: at -50 dB still
every codeword, -46 96 %, -44 67 %, -42 11 %: about 5 dB to spare. Found beside it: an 8K picture could not be sent, its preview
did not fit the header (fixed: TX-40).

### Run 67 (2026-12-28 20:00-22:08): dense modems near, room-move-16qam, a hand and what is behind the microphone (TX-38 / RX-71)

The laptop's left speaker -> the S23+. Files, recordings, scripts: `out/hwtest/run67/` (not in git).

| | what | result |
|---|---|---|
| A | the phone on the laptop, 50 % | 9 of 9, air-4096qam 3 of 3; noise in hand 12 dB (4096QAM), 18 (1024QAM, lo64) |
| D, E | the microphone at the speaker, 20 and 50 % | 9 of 9; the fastest: 4096QAM with ldpc(7/8), 84 kbit/s |
| B, H | the far corner, lying, nobody walks | air-qpsk, air-16qam whole; room-move-16qam half its codewords (B) |
| F | the same, somebody walks fast | air-qpsk whole by the last pass only, the rest lost |
| G | the same, a gentle walk | air-qpsk, room-qpsk, room-move-qpsk whole; air-16qam lost |
| I | 1 m, in a hand, the microphone to the BODY | air-qpsk, air-16qam (by the second pass) whole; room-move-16qam lost |
| L | the same signal, the microphone to the LAPTOP | 6 of 6, no codeword lost |
| J, K | as I; air-qpsk with a pilot in every 6th, 4th, 3rd cell | all whole; 1 in 3 against 1 in 6: +0.02, -0.03, +0.06 of information a bit (K): 1 in 6 stays |

1. **Where the microphone points matters more than the modem.** In I the known signal shows two arrivals (`paths.py`): the direct sound, still, and ~0.5 ms later, 9 cm behind the phone, the body's reflection, as strong or stronger, moving with the breath. Together they make fades every ~2 kHz that wander: the moving stripes on the waterfall. In L the reflection is not seen, the level is 4-6 dB higher.
2. The LDPC works at its limit: 2/3 needs 0.70-0.71 of information a bit and got 0.715-0.736 in the far corner. What looked like a margin was the SNR shown, blind to the fades (DECISIONS B44).
3. What saves air-qpsk in F is the second pass and its soft rounds (92 of 96 codewords lost at first, then 21, then 0). They run only at the end of a transmission.
4. Open: air-qpsk's points are 5-6 dB worse than air-16qam's in the same channel. Its stronger clipping explains about 4 at rest; in the moving hand some 5 dB have no explanation.

### Run 66 (2026-12-27 20:35-22:01): a room; still, held, somebody walking, the phone swung; the first link of LINK-4.0 (TX-36 / RX-68)

The laptop's left speaker -> the S23+, the far end of the room if not said otherwise. Files, recordings, scripts: `out/hwtest/run66/` (not in git). Codewords received of sent:

| audible | lying | in the hand, standing | lying, somebody walks between | swung by hand to the laptop and back |
|---|---|---|---|---|
| air-16qam (ldpc23) | 144 / 144 | 144 / 144 | **0 / 144** | 0 |
| air-qpsk | 96 / 96 | 96 / 96 | 94 / 96 | 0 / 96 |
| room-qpsk | 40 / 40 | 40 / 40 | 48 / 48 | 0 |
| room-move-qpsk | 42 / 42 | 42 / 42 | 42 / 42 | **0 / 60** |
| room-firm-qpsk | 16 / 16 | 16 / 16 | 16 / 16 | **0 / 16** |
| room-qpsk-x3 | 4 / 4 | 4 / 4 | 4 / 4 | 4 / 4 |

room-fsk64 was heard lying and swung; the link's frames (room-qpsk-x7, room-fsk16, room-fsk64) 6 of 6 each, lying and swung. The swing: 0.19 m/s in the median, 0.36 at the most (95 %), by the Doppler shift. The two
steps for movement (J15) do not pass it: the simulated hand was too kind.
With the room's own noise added to the still recording, whole up to: air-16qam +6 dB, room-move +15, air-qpsk +18, room-qpsk and room-firm +24, x3 +27; the frames +33. The strip's colours say otherwise (yellow for
modems with 15-24 dB in hand): the limits were measured on noise, an echo corrects many bytes too.

| ultrasound | far, still | 1 m, still | swung |
|---|---|---|---|
| ultra-room-qpsk | 16 / 16 | 16 / 16 | 0 |
| ultra-room-16qam, -64qam, -256qam | 28 / 28, 0 / 48, 0 / 60 | 28 / 28, 40 / 40, 51 / 52 | - |
| ultra-16qam, -64qam, -256qam | 1 / 32, 0 / 48, 0 / 60 | 28 / 28, 33 / 48, 0 / 60 | - |
| ultra-room-bpsk, ultra-move-bpsk | 12 / 12, 8 / 8 | - | 0, 0 |
| ultra-room-fsk16, ultra-fsk64 | 3 / 3, heard | - | 3 / 3, heard |

**The link**, a picture of 21 kB each time, PC -> phone:

| | time | how |
|---|---|---|
| still | 35 s | room-qpsk (short), then air-qpsk, nothing again |
| somebody walks between | 19 s | air-16qam (ldpc12) at once: live 78 of 240 codewords, the last pass made it whole |
| swung | 348 s | 16QAM, air-qpsk, room-qpsk twice for nothing; room-bpsk, whole once the swinging stopped |

The faults of the third one are J16's. Not explained yet: room-move-qpsk's third block told 13-15 dB lower with the channel steady (the receiver's own); a false "moves fast" (14.6 rad/s) in the last blocks of a clean file.

### Run 47 (2026-12-24 21:12-22:27): ultra in a house, in a yard up to 42 m, and walking (the experimental build eee8be0)

"Phonon exp" (branch exp/slow-ofdm: the next format, the slow OFDM; its modems ultra-slow400 / 200 / 100 / 50 are
called ultra-qpsk-x3 / x5 / x11 / x21 since 2026-12-25, the number = how many times every bit is sent) on the S23+ with Save audio on; files played through the
laptop's left speaker, volume 70 %; texts of 60 characters, each with its own letters. Files, recordings, scripts and every table:
`out/hwtest/run47/` (not in git).

**In the house, the phone still or held** (received of sent; five places: 2-3 m; the next room without line of sight; covered with
pillows; the worst place found; in the hand of a person who stands):

| | ultra | ultra-room |
|---|---|---|
| qpsk | 7 of 11 | **9 of 11** |
| bpsk | 9 of 11 | **11 of 11** |
| 16qam | 0 of 8 | 2 of 8 |

slow400 / 200 / 100, fsk64, room-fsk64: all received in every place where they were sent. At the worst place ultra-qpsk was lost at 12-13 dB
(it needs 2-4): 73 % of the energy came later than its 16 ms prefix, 20 % later than ultra-room's 32 ms.

**In the yard, still**: the farthest place 42 m, +-1 m (from landmarks on a satellite picture), the others from steps (~0.65 m each):

| distance | SNR | received | lost |
|---|---|---|---|
| 3 m, 10 m | 17-22, 11-14 dB | all eight: ultra-qpsk, -bpsk, ultra-room-qpsk, -bpsk, slow400 / 200 / 100, fsk64 | - |
| 16 m | 1-7 dB | both bpsk, slow, fsk64 | both qpsk |
| 23 m | 0 to -5 dB | slow, fsk64 | bpsk too |
| 29 m | under -10 dB, a bang in the middle | fsk64 | slow: a bad place, ~6 dB weaker than at 42 m |
| 35-39 m | -4 to -12 dB | slow200, slow100, fsk64 2 of 2; slow400 1 of 2 | |
| 42 m | about -11 dB | fsk64 2 of 2, slow100 1 of 2 | slow200, slow400 |

The SNR follows spreading plus 0.5 dB/m of the air (6, 0, -10, -15 dB computed at 16, 23, 35, 42 m).

**Walking**: every OFDM and slow modem lost, in the house (0 of 18 at 30-38 dB) and in the yard (0 of 12 at 7-11 dB). ultra-fsk64 4 of 4,
ultra-room-fsk64 2 of 2, ultra-fsk16 0 of 2.

1. ultra-room was never worse than ultra at the same speed, and better wherever the two differed.
2. **Walking is lost to many moving paths, not to the motion.** The sent file moved by the walker's measured motion, one path: all received
   (18 of 18, 14 of 14). The recordings with that motion taken out: still none. The tone fades as Rayleigh says (1 / 10 / 90 %: -18 / -9 / +6 dB):
   many paths of like strength and no main one. In a model of 16 such paths nothing but one slow200 passes; with a direct path as strong as the
   rest together bpsk and slow pass, 6 dB stronger: qpsk too. (The model is harder on fsk64 than the house was: 0 of 2.) A better Doppler tracker does not help here.
3. The yard has an echo: one reflection 15 ms (5 m) late at four of the distances, 11-20 dB under the direct sound: something ~2.5 m behind the
   laptop. 5-20 % of the energy comes later than 3 ms, in the house 60 %.

**Next**: walking with the phone's microphone kept towards the laptop (is the direct path weak because of the body and the hand?);
fsk64's and slow100's limit beyond 42 m; one or two tries of each modem at a distance are few.

### Run 46 (2026-12-23 22:26 - 2026-12-24 00:03): twenty transmissions through two FRS handhelds (TX-28 / RX-57)

The author's test. "Phonon dev" on the laptop -> its speaker -> one Cobra FRS-100 -> over the air -> the other's speaker -> the
S23+ (APK 9ccb0fb, Save audio on), nothing moved between the transmissions; the distance was not noted. The picture: 736x736,
AV1 at quality 50 with a preview, 14.8 kB. Recordings and what the phone saved: `out/hwtest/run46/` (not in git). Every count is of
one recording alone in a fresh receiver (the phone itself completed a picture with packets kept from the try before it).

| modem | result alone | airtime | SNR read |
|---|---|---|---|
| room-64qam | received, 2 of 108 codewords lost | **20.6 s** | 17.6 dB |
| narrow-256qam | **2 of 5**: 104 of 104, 104 of 104; 88 of 112, 50 of 80 (cut off), 32 of 112 | 22.8 s | 19.9-21.9 dB |
| room-16qam | received, none lost | 27.6 s | 14.6 dB |
| narrow-64qam | received 3 of 3, none lost | 30.2 s | 18.3-20.3 dB |
| narrow-16qam (the 480p test card) | received, none lost | 25.7 s | 18.7 dB |
| air-16qam, air-bpsk | header read, every codeword lost | | |
| air-analog | about the upper three quarters of the picture | 21 s | |
| fsk16, fsk64 (144x144) | received, none lost | | |
| SSTV Robot 36, B/W 8, Pasokon P7 | received | P7: ~400 s | |

1. **These radios pass up to ~5 kHz**, not 3: signal over hiss 22-26 dB up to 3.8 kHz, 17-19 at 4, 10-13 at 4.7. So room's
   800-6000 Hz goes through, and room-64qam was the fastest that passed. air-\* keeps a quarter of its band: nothing can help it.
2. **What stopped 256QAM was the receiving radio's audio amplifier on a low battery** (the author: it began to oscillate by itself,
   the volume had to go down). The hiss was ~30 dB under the signal, but second-order distortion (the sent signal taken out of the recording, the
   rest compared with its square: up to 65 %, with its cube under 1 %) lay on 400-1000 Hz:

   | time | modem | level | distortion over the hiss, 400-1000 Hz | codewords |
   |---|---|---|---|---|
   | 23:31 | narrow-64qam | -62 dB | 1-2 dB | 104 of 104 |
   | 23:32 | narrow-256qam | -60 | 8 | 88 of 112 |
   | 23:34 | narrow-256qam | -64 | 3 | 104 of 104 |
   | 23:35 | narrow-256qam | -62 | 12 | 50 of 80 |
   | 23:36 | narrow-256qam | -64 | 4 | 104 of 104 |
   | 23:37 | narrow-256qam | -64 | 10 | 32 of 112 |
   | 23:49 | narrow-64qam | -69 | 11 | 104 of 104 |

   Louder is worse, and at the same volume it grows with time. The oscillation itself is in the recordings: a buzz of
   ~190-213 Hz with a comb of harmonics, the third (560-640 Hz) the strongest, 10 dB and more over the signal, twice right after a bad 256QAM. (The tones
   "wandering over 520-770 Hz" of run 24, source not found, may be the same.)
3. In four transmissions the phone also played the sound itself (Remote Desktop): air-jscc and the second air-analog whole, the first air-analog for 7 s,
   air-16qam (21 dB weaker, 165 ms late). Not counted, except air-16qam, which could not pass anyway. In narrow and room no second copy (under -30 dB).
4. RX-58 on the same recordings: the same ones complete; 256QAM 139 -> 134 codewords lost, room-64qam 7 -> 2 in the first pass.

**Next**: fresh batteries: narrow-256qam three times, narrow-1024qam, room-64qam and room-256qam.

### Run 44 (2026-12-23 18:31-19:31): the block's depth, a moving hand, ultra through three rooms (TX-28 / RX-57)

The laptop's left speaker (MME, left only) -> the S23+, APK from 9ccb0fb ("Phonon dev"); files of
random bytes; the volume 50 % for parts 1-3, 70 % from part 4 on. SNR in parts 1-3: the
receiver's own. Recordings and sent WAVs in `out/hwtest/run44/` (not in git).

**1. On the laptop, by the left speaker** (the phone on its charger, see 6). Depth 4 (before
TX-28) against 8 (the default now; DECISIONS D3, DESIGN E85), 10 kB each:

| modem | depth 4 | depth 8 |
|---|---|---|
| room-256qam | received, 23.0 dB | received, 30.1 dB |
| room-1024qam | received, 24.1 dB, 4 / 72 codewords lost in the first pass | received, 31.8 dB, none lost |
| room-4096qam | **nothing, 72 / 72 lost** | **received, 36.4 dB, none lost** |

air-1024qam ldpc12, 280 kB (2 objects): received, 0 / 2736 lost, 30.7 dB. The received files
on the phone are identical to the sent ones.

**2. Two copies at two volumes** (the second 10 dB quieter). narrow-1024qam: neither copy (18.9 dB;
too dense for the place). narrow-256qam: received, but each copy alone is enough too (19.8 and
19.9 dB: the echo limits, not the volume), so the joining of two copies (DECISIONS B26) is
**not shown live**. Noise added to the two recordings found no level where only the pair decodes.

**3. The phone in a hand, 30-50 cm.** Moving about +-5 cm once a second (asked for; the 7 kHz
pilot's shift says 0.06 m/s rms, 95 % under 0.10 m/s) against still in the same place:

| modem | still | moving |
|---|---|---|
| air-1024qam-lo64 | 25.9 dB, 239 of 257 symbols: just not enough | 5-13 dB a block, nothing (0 of 3) |
| air-64qam | received, 20.0 dB | 6-12 dB, 4 of 128 codewords |
| air-16qam | received, 17.7 dB | received, 7-10 dB, 22 of 96 lost |
| air-qpsk | received, 11.5 dB | received, 5-8 dB, none lost |
| ultra-qpsk, ultra-bpsk | - | received, 2 of 2 each, -1..6 dB, none lost |

The author saw the cause on the waterfall: the dark notches above 12 kHz bend into arcs. The
likeness of the spectrum's shape to itself 0.2 s later: 0.80 at 2-6 kHz, 0.61 at 8-11, 0.48 at
12-16, 0.34 at 16-20 (still: 0.76-0.89); after 0.8 s 0.65 / 0.30 / 0.09 / 0. air averages its
channel over up to +-12 symbols (+-1.2 s). `channel.moving_source` moves all the paths alike, so the
pilot removes it whole: the simulator is too kind to a moving phone (E16: air-1024qam passes there
at 0.31 m/s).

**4. Through three rooms, on battery** (the far room; all doors open; 70 %). SNR: 3 kHz,
from the band's median power against the silence's. 300 bytes each, 4 codewords:

| modem | the room's near end | its far end |
|---|---|---|
| ultra-qpsk | seen, 0 of 4 (-0.1 dB) | seen, 0 of 4 (0.8 dB) |
| ultra-room-qpsk | not noticed (0.2 dB) | not noticed (0.9 dB) |
| ultra-fsk64 | **4 of 4** (2.1 dB) | **4 of 4** (3.1 dB) |
| ultra-room-fsk64 | **4 of 4** (1.5 dB), the last block 8.2 % wrong symbols | **4 of 4** (2.1 dB), 6.1 % |

Then one block of each FSK at -3 / -6 / -9 dB (near end; SNR ~3.4 / 1.3 / -2.5 dB): all six received,
ultra-room-fsk64 at -9 dB with 27.5 % wrong symbols.

**5. Where the two FSK fail**: white noise added to the two recordings of part 4 (the echo real),
blocks decoded of 8:

| SNR | -4 dB | -6 dB | -8 dB | -10 dB |
|---|---|---|---|---|
| ultra-fsk64 | 8 | 2 | 0 | 0 |
| ultra-room-fsk64 | 8 | 8 | 7 | 0 |

ultra-room-fsk64 (DECISIONS B24, its first live test) is ~3 dB more robust here at 2 / 3 of
the rate. E77's simulation gave 6 dB (0 and -6 dB): ultra-fsk64 does better in this room.

**6. Tones in the silence.** On its charger the phone hears the ~527 Hz comb of DESIGN E69 (18 984 Hz
at -88 dBFS, drifting ~25 Hz in minutes); the author found the charger, and on battery it is
gone. In the far room, on battery, a weak comb 600 Hz apart, 16.2-22.8 kHz, -112..-123 dBFS: some
device there, ~14 dB under the noise of the FSK's band, harmless.

**7. The same place, the doors closed** (one block each, 70 %; stopped by the author before the end):

| modem | SNR in 3 kHz | result |
|---|---|---|
| ultra-room-fsk64, ultra-fsk64, ultra-fsk256 | under -15 dB, not told from the silence | nothing, not noticed |
| room-fsk64 (audible) | about -3 dB | **received** |
| room-fsk256 (audible) | - | cut off before its block ended: not tested |

With the doors open the ultra band had about +2 dB: closed doors take at least ~17 dB of it.

**Open**: why ultra-room-qpsk is not even noticed (cut out of the recording alone: the same); air's
channel average for a moving phone (cured after the run: RX-58, DESIGN E87; these recordings: air-64qam in
the hand is received, not yet repeated live); the packet map's colours said "easily" for every M-FSK block, so
the advice line proposed a faster modem at any margin (cured after the run: DESIGN E86, not yet seen live).

### Run 43 (2026-12-21 23:09): two files, audible, PC -> phone (TX-26 / RX-47)

The laptop's left speaker -> the S23+; files of random text, recording and sent WAVs in
`out/hwtest/run43/` (not in git).

| modem | file | result |
|---|---|---|
| room-qpsk | 614 B | received, bytes identical |
| fsk64 | 244 B, 3 blocks (2 source + 1 repair) | complete after block 2, bytes identical |

Found on the Receive screen, both fixed after the run and **not yet seen live**: "1x0" as the
block count under a file (fbbe8e1); a false "fsk256 · block in 30 s" while the file's own
repair block still sounded (8248d32, DESIGN E76).

### Runs 41-42 (2026-12-20 20:54-21:58): ultrasound pictures and texts, near and far (TX-26 / RX-47)

Recordings, traces and spectrograms in `out/hwtest/run41/` and `run42/` (not in git),
analysed offline. The places and the direction were not noted. SNR: 3 kHz, average, from the
band's power against the same band's noise; blocks as the core decodes them.

| recording | sent | SNR | result |
|---|---|---|---|
| 205426 | ultra-bpsk, 320x240 | 33 dB | complete, 24 / 24 packets |
| 205534 | fsk16, 320x240 | 19 dB | complete |
| 205809 | fsk16 text | 18 dB | received |
| 205858 | ultra-fsk256 short text | 22 dB | received |
| 210001 | ultra-fsk16 short text | 28 dB | received |
| 210029 | ultra-fsk16 text, then ultra-16qam 640x480 | 25, 16 dB | both complete |
| 210418 | ultra-16qam 640x480 | 19.5 dB | complete |
| 213450 | ultra-16qam 640x480, twice | -0.1, 23 dB | the first: nothing; the second complete |
| 213813 | ultra-fsk16 640x480 | 19 dB | complete |
| 214651 | ultra-fsk16 240x240, then again | 12, 57 dB | 22 packets (k = 22) and not solved; complete with 3 of the repeat |
| 215058 | ultra-fsk64 240x240 | 4 dB | 22 packets (k = 22), not solved |
| 215638 | ultra-16qam 240x240 | 20.5 dB | complete, 16 / 16 |
| 215730 | ultra-16qam 144x144 | 26 dB | complete, 8 / 8 |

1. **Two far pictures had exactly k packets and could not be solved**: a random GF(2) system
   of k equations solves only ~29 % of the time; ~1-2 more are needed. In 214651 3 of 25
   blocks (12 %) were lost, more than the 10 % repair covers. Agreed, not done: M-FSK repair
   of 20-30 % (ROADMAP).
2. The lost blocks go with sudden events (steps in the room), not slow fades.
3. One missed block ends an M-FSK transmission ("the picture's description was not heard");
   the rest starts as another one. Agreed, not done: keep it open over missed blocks.
4. ultra-fsk64 decodes at ~4 dB with 38 % raw symbol errors (the echo, E68; RX-47's
   sequence estimator).
5. ultra-16qam's own block SNR stops at 12.5-14.7 dB (margin 1.5-3.7 dB) although the band
   has 16-23 dB: not explained.
6. At the far place something else sounds at 18.05 and 19.6 kHz, inside the ultra band.
7. `decode.py` cannot draw these pictures (layouts 4 and 5); the apps can.

Next time: write down the places and who sends.

### Run 40 (2026-12-20 13:49-15:04): through three rooms, audible and ultrasound (RX-47, E75)

The laptop's left speaker (MME, left only, the PC's volume 70 %) -> the S23+ through three
rooms, APK and Phonon dev from the RX-47 working copy, UI v2; a 106-character text of its
own per modem; recordings in `out/hwtest/run40/` (not in git; `bedroom.wav`,
`smallroom_ultra.wav`). Outcome on the phone's screen, then the recordings through the core
on the PC (`mfsk_hint zoomlag`): the same. Symbol errors against the transmitted file.

| modem | net bit/s | far bedroom | far small room (same distance) | symbol errors (bedroom) |
|---|---|---|---|---|
| fsk64 | 73.4 | no block | - | 38 % (all 64 tones) |
| room-fsk64 | 50.2 | received (2 blocks) | - | 8 % |
| fsk256 | 23.9 | received | - | 10 % |
| room-fsk256 | 18.3 | received | - | 1 % |
| ultra-fsk16 | 200.7 | - | no block (+14 dB over the noise in its band) | - |
| ultra-fsk64 | 73.4 | received (2 blocks) | received (1 block) | - |
| ultra-fsk256 | 23.9 | received | received | - |

1. Through three rooms the hopping decides: fsk64 38 % symbol errors (66 % of them the
   previous symbol's tone), room-fsk64 8 %. RX-47's sequence estimator (E75) is not enough
   here: by hand, with a finer sync, it reads 26 % and decodes 1 of 3 blocks; the core 0.
2. The ultrasound modems pass three rooms at both places (the ultrasound's echo is shorter:
   the rooms absorb it more); ultra-fsk16's 8 ms symbols do not (E74 / E75: no receiver gives
   fsk16 a room).
3. What the author saw: every fsk64 symbol plain on the waterfall, the receiver still wrong.
   `e75_live_tail.py figure` draws the sent and the recorded symbols aligned
   (`out/hwtest/run40/fft_compare.png`): almost every wrong pick is the previous symbol's
   tone, its tail stronger over the 32 ms window than a new tone in a dip of the room's
   response (DESIGN E75 6).
4. The first try played with Phonon not listening (the app not in front): the script now
   checks adb and the "Stop listening" button before it plays. The audible part had household
   noise; the balcony / far-ends points and a quiet repeat postponed (the author).

### Runs 38-39 (2026-12-20 10:15-11:23): room-fsk64 / room-fsk256 live, the phone in the far room (TX-26 / RX-46, E74)

The laptop's left speaker (MME, left only) -> the S23+ in the next room (the far one), APK
from fd86fdb, UI v1; a 106-character text per modem; recordings in `out/hwtest/run38..39/`
(not in git). Outcome read from the recordings through the core on the PC (`mfsk_hint
zoomlag`), symbol errors against the transmitted file (true tone vs the strongest tone of
its group).

| modem | net bit/s | run 38 | run 39 | symbol errors (run 39) | true tone over the group's median |
|---|---|---|---|---|---|
| fsk64 | 73.4 | no block | no block | 29 % (run 38: 28 %) | 21 dB |
| room-fsk64 | 50.2 | received | received (2 blocks) | 8 % | 18 dB |
| fsk256 | 23.9 | - | received | 6 % | 31 dB |
| room-fsk256 | 18.3 | decoded, not shown | received | 3 % (run 38: 2 %) | 30 dB |

1. At the same place and level the hopping cuts fsk64's symbol errors 29 % -> 8 %: the
   room-fsk64 block decodes where fsk64 never does, 3x faster than fsk256 (E74's claim, live).
2. Run 38 sent the same text on every modem: room-fsk256's three blocks decoded (LDPC in 2
   iterations, echo profile w[1] 0.02) but the object was already complete from room-fsk64,
   so the receiver skipped it as a repeat (by design). Run 39: a text of its own per modem.
3. **Misleading UI**: in run 38 the phone showed "RECEIVED · AUTO-SAVED" after fsk64's
   blocks, but no fsk64 block decoded (the core on the PC agrees): the banner of the
   previous reception came back. To check in UI v2.
4. The recording stops when another app takes the screen (run 38 stopped after 205 s when
   the author opened another app): a phone test needs Phonon in front.

### Runs 35-37 (2026-12-20 00:34-02:40): the M-FSK zoom live, then the far end of a room (E73, E74)

The laptop's left speaker (MME, left only) -> the S23+ running the app (UI v2 from the
second APK on), recordings in `out/hwtest/run35..37/` (not in git).

- **Run 35** (near the laptop, fsk64 texts, screenshots every 0.5 s): the "zoom ~15 s late"
  was the waterfall cleared on a band change (fixed, 015b095); with the first-array hint
  (E73) the zoom came 0.8-2.2 s after the start. Symbol errors 2 %, the previous tone's echo
  -16 dB under the own one.
- **Run 36** (the phone at the far end of the room, fsk64 long text, 3 blocks): hinted
  0.8-1.3 s after each block's start, **no block decoded**. Every tone was clear on the
  waterfall and by ear (the author), but 26-38 % of the symbols were wrong, 61-86 % of the
  errors the previous symbol's tone, that echo only -4.3..-5.2 dB under the own tone; the
  rest in the room's notches. Not the hint, not the noise: the echo (E68 again). Rescued by
  no receiver change tried (E74 4: the strong-signal ceiling does not help at that error
  rate): the reason for room-fsk64 (E74, B20).
- **Run 37** (same place): fsk64 short text, fsk256 short text, fsk256 long text (2
  blocks): all received with margin (the shorter, slower blocks ride the echo). The long
  fsk256 text 5 s after the short one got no hint (taken for the short one's tail): fixed
  in 5dc46fb (the hint then 3.0 s after its start).

Next: room-fsk64 against fsk64 at run 36's place, then three rooms.

### Run 34 (2026-12-19 15:39-18:29): M-FSK at its threshold live: noise in the file, then from a second speaker (E70)

The laptop's left speaker (MME, left only), the S23+ touching it, the app receiving and
recording. `e70_live_threshold.py make`: A1 / A2 / A3 = fsk16 / fsk64 / fsk256, an SNR ladder
in 2 dB steps (two texts a step) with white noise in the file; PC volume 15 %. Recordings in
`out/hwtest/run34/`: A with the laptop's fan running `live_20261219_153934` / `154246` /
`154601`, stopped `160436` / `160552` / `160731`; way B (`make_b`, the signal alone, quiet)
`161056`, `161238` (15 %), `162610` (100 %, calibration), `163608` (100 %, dithered; stopped
early), `164637` (15 %, ~30 cm, calibration). Way C (`make_c`: the right speaker plays the
noise, the phone between the speakers ~15 cm from each): `171816` (C0, 15 %), `172415`
(fsk64 white at 15 %, the room's talk added 4-8 dB), at ~55 %: `173652` fsk64 white,
`174542` speech, `174846` cafeteria, `175221` kitchen, `175536` fan, `180133` carrier,
`181115` fsk16 white, `181917` the other five in a row (started
fsk16 speech 18:19:57, carrier 18:20:45, fsk256 white 18:21:33, speech 18:24:04, carrier
18:26:35; the recording runs ~2 s behind the PC's clock; `c_all` cuts it). The author's own dense OFDM,
touching: `153616`, `153718` narrow-4096qam and `153800` air-4096qam, a 1920x1080 picture
each, all 192/192 codewords.

1. A: received fsk16 -4 / -6, fsk64 -8 / -10, fsk256 -13 / -15 dB, not the steps below; the
   same with the fan and without, and offline on the recordings (the app showed fsk64 up to
   "-10 b"). E69's thresholds without hardware within ~1 dB.
2. B failed on the laptop's output: at 15 % the digital volume before a 16-bit DAC drops
   the quiet steps; at 100 % with dither too (the references arrived, the steps 15-20 dB
   low). Linear only at ~30 cm (all steps -51.2 +-0.5 dB), short of the ~40 dB needed;
   dropped.
3. The fan's lines (580 / 2045 / 2432 Hz) sit in the audible modems' band, +16..+27 dB over
   the quiet floor; under the added noise they cost nothing.
4. In continuous listening the last reception stays on the screen (as meant, the author);
   which step arrived is read from the recordings. The zoom and mode came only once a
   block had decoded (fsk256 ~13 s late): ROADMAP 4, an early hint.
5. C: white noise from the right speaker gives the same thresholds as in the file (fsk16
   -5 / fsk64 -9 / fsk256 -14 received, -8 / -12 / -17 not); speech, cafeteria, kitchen and
   the fan are 3-6 dB milder than offline (the small speaker cuts their low part); one
   carrier costs fsk64 ~8 dB, fsk256 >= ~12 dB.
6. During fsk64 + a carrier the app showed "SSTV PD 160" and drew noise: a false VIS
   (the author's screenshot).

### Run 33 (2026-12-19 15:21-15:24): the room's background, no transmission (E69)

The S23+ recording with the app, nothing played, seven short recordings (10-26 s) in
`out/hwtest/run33/`: `live_20261219_152125` the author's room, phone under the desk;
`152158` the room; `152230` by the laptop's power supply; `152248` on the laptop (where the
live tests are made); `152305` by a cheap 5 V charger (its whine audible); `152335` the room,
away from switch-mode sources; `152420` the balcony (no such source).

1. The ultra band (17-20 kHz): +20 dB by the laptop's supply, +28 dB by the charger (broad
   banded hash from 5.5 kHz up, not lines), +1 dB on the laptop, the room within 2 dB of the
   balcony.
2. Bands at 20-22 kHz and a 15 kHz line are absent on the balcony: the room's devices. The hump at
   8-10 kHz is there too (+6.6 dB over 4-6 kHz, in the rooms +7..+10): the phone's own microphone
   (corrected 2026-12-24; it was written down as the room's).
3. The audible band (0.4-2.6 kHz) is flat everywhere (-129..-131 dB per bin), the balcony
   +8 dB (the street).

### Run 32 (2026-12-19 01:42-01:49): every M-FSK touching the speaker, for noise added later (E69)

The laptop's left speaker (MME, left only), PC volume 15 %, the S23+ touching it, the app
recording. `e69_live_noise.py make`: A = fsk16 / fsk64 / fsk256 / narrow-bpsk (156 s), B =
ultra-fsk16 / 64 / 256 (129 s), each a 17 B text and a file of long blocks, 2 s apart.
Recordings `live_20261219_014227` (A) and `014626` (B) in `out/hwtest/run32/`.

1. Everything received live (the author); the recordings decode clean, clock +11 / +12 ppm.
2. Noise added to them afterwards (E69): every M-FSK threshold live equals the transmitted
   signal's or beats it by up to 1.4 dB; narrow-bpsk loses 1.2-2.0 dB.

### Run 31 (2026-12-18 21:39 - 12-19 00:31): ultra modems and path probes, three rooms / touching / one room (RX-43)

Why live M-FSK fails where the simulator passes (DESIGN E68). The laptop's left speaker
(MME, left only) to the S23+ app recording. Signals made by `e68_room_channel.py make31`,
played one at a time on the author's word: the 4 ultra modems with a text of several blocks
(<= 80 s: ultra-fsk16 16 blocks, ultra-fsk64 5, ultra-fsk256 1, ultra-bpsk 13), and 3 probes:
5 = tones 7-23 kHz (1 kHz steps, twice) + 6 sweeps 7-23.5 kHz (62 s); 6 = 20 sweeps 16-23.5
kHz (84 s); 7 = tones 0.5-7 kHz + 4 sweeps 0.1-7 kHz (34 s). `out/hwtest/run31/`: the
signals, the recordings (`live_*.wav`; their map is `REC31` in the script) and the IRs.

| place (PC volume) | ultra-fsk16 | ultra-fsk64 | ultra-fsk256 | ultra-bpsk |
|---|---|---|---|---|
| three rooms, quiet (room -75 dB, a clock) (70 %) | failed (61.5 % symbol errors) | 5 / 5 (35.8 %) | text, ~1.3 s after the end (3.0 %) | failed, preamble seen |
| one room, 2-3 m (70 %) | 16 / 16 (0 %) | 5 / 5 (0 %) | text, ~1 s after the end (0 %) | 13 / 13 |

Probes also touching the speaker (15 %). Symbol errors from the per-symbol genie analysis.

1. Three rooms away the room's echo is the limit: ultra-fsk16 7.0 dB over the noise but
   2.8 dB over the previous symbol's tone, half its errors an echo of the last 3 symbols.
   At 2-3 m no symbol errors at all (E68).
2. Touching, the devices ring for nothing (-50 dB at 8 ms) and fall steeply above 11 kHz
   (re 1 kHz: 18 kHz -13 dB, 20 kHz -24, 22 kHz -30); the room's holes (+-6..10 dB between
   nearby frequencies, the author's "unevenness" on the waterfall) and its ~70-80 ms decay
   are the room's. 0.5-2 kHz echoes even in one room (half the energy after 8 ms), 17-19
   kHz least (6 % at 2-3 m).
3. The author on the waterfall: ultra-fsk16 blurred at 2-3 m, in the zoom too: that is the
   waterfall's FFT window (longer than its 8 ms symbols), not a proof of echo; the probes
   measure the echo.
4. Empty recordings among them (false starts), told apart by their content; the app's own
   recordings between (an ultra-16qam test) are not part of the run.
5. Postponed: the audible modems three rooms away at 50 %, until the simulator's room
   channel predicts them (a blind check).

### Run 30 (2026-12-17 20:09-20:14): the probe at five distances (why run 29's dense modems fail)

`tools/probe.py`'s probe from the laptop's left speaker (PC volume 50 %) to the S23+ app
recording (unprocessed), the phone at 5 / 15 / 30 / 50 / 100 cm, one probe each (the 5 cm one
from a 4-probe file whose pauses were too short to move the phone). Windows' audio
enhancements were off. `out/hwtest/run30/`: the recording, the cuts `probe_*cm.wav` and their
reports / IRs.

| distance | SNR (peak, 3 kHz) narrow / room / air | echo SIR narrow / room / air | THD |
|---|---|---|---|
| 5 cm | 54 / 64 / 72 dB | 17 / 27 / 34 dB | 0.3 % |
| 15 cm | 47 / 56 / 64 | 11 / 24 / 25 | 0.2 % |
| 30 cm | 43 / 51 / 59 | 8 / 19 / 21 | 0.4 % |
| 50 cm | 40 / 49 / 54 | 3 / 17 / 14 | 0.4 % |
| 1 m | 37 / 41 / 31 | 1 / 11 / 5 | 0.3 % |

1. Noise (30-70 dB of margin), the speaker's / microphone's distortion (THD ~0.3 %) and the
   level (linear within 0.1 dB, no AGC) are not the limit; the echo outside the prefix is,
   and it grows fast with distance: dense reflections at 10-40 ms, -20 ... -35 dB at 50 cm,
   decaying by ~80 ms. Touching, the direct sound wins by 30+ dB (the author: dense modes
   pass there, even beyond 4096QAM).
2. The probe's SIR is a raw energy ratio, more pessimistic than what OFDM loses (a path past
   the prefix leaks only part of its power; run 29's narrow measured ~25 dB where the probe
   says 3): its trend carries over, not its value.
3. Correction of a first look the same evening: a coherence analysis of run 29 (played vs
   recorded) seemed to say "not a fixed echo"; that analysis was unreliable (OFDM's
   periodic structure made the alignment jitter by 2-3 samples), the probe settles it.
4. Remedy: the receiver's late-echo canceller (ROADMAP 4, narrow item b / c) for the long
   tail: postponed, no date (the author); closer, or air, meanwhile.
5. The author's "mirror" on the phone's spectrum at 5 cm (a weaker copy shifted in frequency
   during the probe's long sweep): the sweep's HARMONICS (2f, 3f, ... above the main line,
   ~-45 ... -50 dB, as the probe's THD ~0.3 %: the speaker's / microphone's distortion), seen
   on a spectrogram (`fft_sweep_5cm.png`, FFT 2048). A first reading the same evening called
   them echoes; the picture shows them ABOVE the sweep, so not (an echo trails BELOW, hidden in
   the line's blurred lower edge). Harmless for the modems: 20+ dB under the echo. A
   follow-up file (`mirror_test_left.wav`: silence, a 1 kHz tone, narrow-qpsk, ultra-qpsk,
   air-16qam at 5 cm; recording `live_20261217_202816.wav`, `fft_mirror_test.png`, phone
   screenshots in `screens/`): the tone's strongest product its 3rd harmonic at -66 dB, no
   mixing products; narrow-qpsk leaks -31 dB into 2.6-6 kHz; ultra-qpsk shows a demodulated
   copy in 0.4-2.6 kHz at ~-50 dB (negligible); nothing of air-16qam above 20.5 kHz (the
   20-23 kHz band on the screenshot is the display). Steady lines in the silent gaps
   (21.0-21.9 kHz, next to the ultra band) are power supplies (checked by the author); absent in the follow-up recording.

### Run 29 (2026-12-17 18:44-19:04): every modem, then the densest at three levels (TX-19 / RX-35)

Laptop's left speaker ("Speakers (Realtek)", MME) -> S23+ app (315dee9, source unprocessed),
the usual place on the desk. `abtest.py` plans `all` (PC volume 50 %) and the new `dense`
(35 %, each modem at 0 / -6 / -12 dB in turn). Recordings in `out/hwtest/run29/`
(`live_20261217_184400.wav` = all, `..._185850.wav` = dense; the two short ones are a start
the author stopped).

**all** (50 %): 29 of 33 complete with 0 codewords lost, fsk4 (TX-18 scrambler, TX-19 LDPC 1/2)
included; the analog and neural pictures PSNR 22-38 dB; every air-* complete up to
air-4096qam (48.1 kbit/s, SNR 31.7 dB, 62 of 576 codewords repaired after the first pass).
Lost: narrow-1024qam (0 / 56, SNR 25.7), narrow-4096qam and room-4096qam (no packet),
ultra-4096qam (51 / 80 lost, SNR 31.4).

**dense** (35 %; SNR in dB, + complete, - not):

| modem | 0 dB | -6 dB | -12 dB |
|---|---|---|---|
| narrow-1024qam | - 25.5 | - 25.2 | - 24.8 |
| narrow-4096qam | - 24.8 | - 24.7 | - 21.7 |
| room-4096qam | - 23.6 | - 23.4 | - 23.1 |
| room-1024qam | + 24.6 | + 24.2 | - 23.7 (17 / 88 lost) |
| ultra-1024qam | + 29.6 | - 23.0 | - 19.8 |
| ultra-4096qam | - 29.2 | - 23.2 | - 19.5 |
| air-4096qam | + 30.6 (552 / 576 repaired) | - 29.0 | - 25.8 |

1. narrow and room stop at ~24-25 dB whatever the level: an impairment proportional to the
   signal (not noise, which would fall with the level; not the speaker's distortion, which
   would ease), most likely the room's late echo beyond the prefix (as run 20's ~18 dB at
   50 cm and run 27). Not yet split by carrier / position in the block.
2. ultra and air are noise-limited (~6 dB SNR per 6 dB of level): louder is better for them;
   50 % beat 35 % (air-4096qam nearly clean at 50 %, barely at 35 %).
3. The volume is not the lever for 4096QAM in narrow / room here.

### Run 27 (2026-12-14 10:47-10:54): narrow in a room, volume and distance (TX-14, analysed with RX-27)

The question from run 26: is narrow's remaining loss in a room the room's echo or the
laptop speaker's distortion? Acoustic, the laptop's "Speakers (Realtek)" (left only) ->
the S23+ (release app, used only to record). WAVs from `encode.py` (test card, 360p, a
different quality each), played by a script that sets the level in the samples; the
recordings cut by their energy and analysed on the PC (decision-directed MER of the data
points per 200 Hz, from the receiver's block dumps). Recordings: out/hwtest/run27/.

Volume (phone where it was in run 26, Windows volume 50 %, level set in the samples; the
recorded level fell exactly 6 / 12 dB):

| modem | level | MER 800-2400 Hz | MER 400 Hz | codewords |
|---|---|---|---|---|
| narrow-1024qam | 0 dB | ~29.6 | 23.8 | 56 / 56 |
| narrow-1024qam | -6 dB | ~29.4 | 26.1 | 56 / 56 |
| narrow-1024qam | -12 dB | ~29.3 | 24.5 | 56 / 56 |
| narrow-4096qam | 0 dB | ~35.0 | 30.2 | 56 / 56 |
| narrow-4096qam | -6 dB | ~35.1 | 29.2 | 54 / 56 |
| narrow-4096qam | -12 dB | ~34.6 | 28.4 | 54 / 56 |

Distance (phone ~10 cm from the speaker, Windows volume 20 % against clipping, recorded
level 7.5 dB above the volume test's 0 dB): narrow-1024qam MER 37-40 in the middle, 30.3 at
400 Hz, 48 / 48. The narrow-4096qam transmission after it was spoiled near its end by a
phone notification sound (53 / 56; its MER, averaged over all blocks, only a lower bound:
36-37.7 in the middle, 20-23 at the lows): not used for the conclusions.

1. 12 dB less signal changes the MER by less than 1 dB: neither noise nor the speaker's
   distortion limits narrow here (distortion would fall with the level, the lows rising).
2. Closer to the speaker (more direct sound against the room) the MER rises ~8 dB in the
   middle and 5-6 dB at the lows: the limit is linear, the room's echo, also at the lows.
   The receiver-side echo work (ROADMAP "narrow live below air in a room", 1b-1d) has a
   live target: ~30-35 dB now, ~38 close, 42 simulated without echo.
3. narrow-4096qam complete at 0 dB, failed in run 26: not attributed (RX-27, position and
   Windows volume all differ).

### Run 26 (2026-12-13 23:43-23:49): air against narrow in a room (TX-13)

Acoustic, the laptop's speaker -> the S23+ (release app), one position, the same picture in
air-4096qam / -1024qam / -256qam and narrow-16qam / -256qam / -1024qam / -4096qam.
Recordings: out/hwtest/run26/. All complete except narrow-4096qam (nothing); narrow-1024qam
complete with 7 lost codewords (RX-26). The receiver's SNR looked 8-10 dB lower on narrow;
at the same QAM the data's MER is only 1-3 dB lower (DESIGN E47): the room's echo past
narrow's shorter guard, and the channel estimate's frequency smoothing (fixed by RX-27).

### Run 25 (2026-12-11 01:00-01:02): the 5G NR codes live, air-4096qam 8K picture (TX-11 / RX-22)

The first live reception with the 5G NR codes (b7affd0), both apps freshly installed
(PC app and S23+ APK, TX-11 / RX-22). Acoustic, the laptop's speaker -> the S23+, a
7680x4320 picture in air-4096qam (default code `ldpc23`, rate 2/3 as before: only the code
changed, not the rate). Recordings: out/hwtest/run25/.

| try | result |
|---|---|
| 1 (01:00, 11 s) | stopped by the author: too far; the header was read (an 8K picture found), no packet |
| 2 (01:01, 87 s) | complete on the phone; on the PC (`decode.py`): 2 preambles, 2 headers, codewords 3840 / 3840, offset -0.02 Hz |

1. The author: the SNR margin looked larger than before. Not attributable to the code yet
   (the expected gain at 2/3 is ~0.3-0.4 dB; distance and level were not controlled): the
   A/B `ldpc23-reg` vs `ldpc23` in the same place is in section 4.
2. The picture refreshed at the same rate as before (expected: the code does not set it).
3. After the successful reception the "picture" lamp was red and "data" grey: an old visual
   bug of the lamps, not of the codes (ROADMAP 4, Apps).
4. No SSTV lamp lit during the Phonon transmission (the false Martin M2 fixed in b7affd0).

### Run 24 (2026-12-10 14:48-15:50): the PAPR targets through two FRS handhelds (TX-10)

`abtest.py` plan "papr" (DECISIONS B7): each pair of variants sent one after the other, the
same payload (random bytes: no picture is shown, only the constellation). The laptop's left
speaker -> one Cobra FRS-100's microphone, laptop volume 25 %, PTT taped down for the whole
plan (a constant carrier) -> over the air, indoors -> the second handheld in another room ->
the S23+ ("Phonon dev", TX-10 / RX-20, Save audio on). Decoded on the PC by `abtest check`
(each transmission cut out by the plan's timing). Recordings: out/hwtest/run24/.

| modem, level | TX-10 (8 / 4 dB) | other (7 / 6 dB) |
|---|---|---|
| 16qam 0, -6, -12 dB | 2/2 each, 0 lost, SNR 19.6 / 19.4 / 17.7 | 2/2 each, 0 lost, SNR 16.8 / 16.9 / 16.1 |
| 16qam -18 dB | 2/2, 0 lost, SNR 13.4 | 2/2, 0 lost, SNR 13.1 |
| 16qam -24, -30 dB | 0/2, 0/2 | 0/2, 0/2 |
| qpsk 0 ... -12 dB | 2/2 each, 0 lost, SNR ~11.8 | 2/2 each, 0 lost, SNR ~14.8 |
| qpsk -18 / -24 / -30 dB | 2/2 each, SNR 10.6 / 8.0 / 3.8 | 2/2 each, SNR 12.2 / 8.1 / 3.0 |
| bpsk 0 ... -12 dB | 2/2 each, 0 lost, SNR ~11.8 | 2/2 each, 0 lost, SNR ~14.8 |
| bpsk -18 / -24 / -30 dB | 2/2 each, SNR 10.6 / 7.7 / 2.5 | 2/2 each, SNR 12.2 / 8.0 / 2.0 |

(-18 ... -30 dB: the plan played 18 dB quieter, the receiving handheld moved to a quieter
room between the two runs, so their SNR are not comparable with each other's.)

1. Every transmission of both variants complete down to -18 dB; 16QAM fails at -24 dB in
   both variants, QPSK / BPSK still pass at -30 dB. The handheld has no microphone AGC:
   -12 dB in the file gave -11.6 dB in the recording.
2. BPSK / QPSK at 4 dB: on a strong signal the SNR is lower (the variant's own clipping
   noise, the plan's clean WAV shows the same: 12.3 vs 15.7), on a weak one higher: +0.8
   (qpsk) and +0.5 dB (bpsk) at -30 dB, as simulated. No failure yet to compare.
3. narrow-16qam 8 vs 7: not told apart (both pass at -18, both fail at -24; SNR within
   +-0.5 dB). A finer run waits (section 4).
4. Tones on the channel with the carrier on and no sound: a pair wandering over 520-770 Hz
   (inside narrow's 400-2600 Hz, ~+29 dB over the noise floor, the main in-band noise of a
   pause), 2165 Hz steady (in band, weak), 4049 Hz steady (out of band; present without
   the carrier too: the receiving side). Source of the wandering pair not found (the
   transmitting handheld's room or its oscillator).
5. The whole recording through one stream receiver reports only the first of each pair
   (18 of 36): the second carries the same payload, so the same image id, and is skipped
   as a repeat of a complete picture (Event::Repeat, by design since 2026-12-05). Not a
   loss: `abtest check` judges each cut on its own.

### Run 23 (2026-12-07 17:52-18:06): narrow-16qam through two FRS handhelds

The author's test, written down 2026-12-10 from the author's account and the phone's
`received` folder. Laptop (the PC app) -> close to one Cobra FRS-100's microphone, low
volume -> over the air, indoors -> the second handheld's speaker -> close to the S23+ (app).
No cable at either end; how the transmitter was keyed (VOX or PTT by hand) was not noted.
Save audio was off: no recordings, so no SNR.

| picture | modem | result |
|---|---|---|
| 1920x1080 (WebP 96 kB) | narrow-16qam | complete |
| 1080x1050 (WebP 37 kB), three times | narrow-16qam | complete (the third saved as `picture.webp`) |

1. The author: pictures of 10 s to 5 min on air, narrow-16qam passed every time.
2. The author remembers a "64qam" passing unsteadily; no narrow 64QAM modem exists (narrow
   is bpsk / qpsk / 16qam) and no such picture was saved: not counted.
3. Next time: Save audio on, to measure the margin (ROADMAP: profile and modulation chosen
   apart, narrow up to 4096QAM).

### Run 22 (2026-12-09 evening): SSTV on 80 m through a WebSDR, beside MMSSTV and Black Cat

The PC app (TX-8 / RX-16), input "Loopback: default output", Save audio on; the WebSDR on
80 m (LSB, ~3.73 MHz) in a browser. MMSSTV could not take the loopback (its "Stereo Mix" gave
silence), so MMSSTV and Black Cat SSTV heard the saved audio played from the phone into the
laptop's microphone (a worse input than Phonon's). Audio and clips in `out/hwtest/run22/`
(`clip_scottie2_weak_vis_2036.wav` 80 s, `clip_scottie2_dark_novis_2013.wav` 42 s).

| picture | signal | Phonon RX-16 | RX-17 (bug 4) | others |
|---|---|---|---|---|
| 20:13, Scottie S2, joined mid-picture (no VIS), a dark picture | strong; FSK-ID at 2117/2144 Hz | found by its sync pulses after 20 s, tuning **+217 Hz** (true +11..+44) | tuning +62 Hz | - |
| 20:36, Scottie S2 with VIS, weak (~-3 dB) | VIS leader at 1919 Hz (+19), FSK-ID +17 | VIS **not read** (leader read -45 Hz); found by its pulses, tuning 0, 188 of 256 rows, noise | VIS read, tuning +19.9, 256 rows, the scene's shape in place (darker and noisier than the others; RX-18: as bright as Black Cat's) | MMSSTV and Black Cat: the whole scene (sky, horizon, dark ground) from the worse input |

Cause (bug 4): freq() (the power-weighted frequency) is pulled toward the middle of the
noise the receiver's SSB filter lets through (here up to ~2300 Hz), so the leader and the
sync pulses read tens to ~200 Hz off and the VIS's tone checks looked at the wrong
frequencies. Fixed in RX-17 (tone_peak).

Later the same evening the author installed VB-CABLE, so MMSSTV and Black Cat heard the weak
clip digitally: both showed a brighter scene than RX-17 (Black Cat a little the best; what
the picture shows is unclear: blurred letters, something green top right). The cause was
the same pull in the pixels (the noise's middle ~1300 Hz, below black): RX-18 narrows the
pixel band with the SNR; the clip's mean brightness 22 -> 70 of 255, the scene now as
bright as Black Cat's. Control: a clean Robot 36 (BBC test card F, from the Signal
Identification Wiki, 19 dB, `control_robot36_wiki_2057.wav`) decodes the same. Left: a
picture joined mid-way starts at row 0 (ROADMAP 1 item 4b).

### Run 21 (2026-12-09): SSTV beside MMSSTV and Black Cat SSTV, a WebSDR and the author's own

The PC app (v0.3.1, TX-8 / RX-15), MMSSTV 1.13A and Black Cat SSTV side by side. Pictures from
the 20 m SSTV calling frequency (14.230 MHz) through the Twente WebSDR in a browser, and the
author's own Martin M2 test picture with and without real HF noise. The input was meant to be
the loopback, but the app heard the laptop's speaker through its microphone (ROADMAP 4). Six
screenshots in `out/hwtest/run21/screens/`; no audio saved (Settings: Save audio off).

| screen | signal | Phonon | others |
|---|---|---|---|
| 1 | Robot 36, WebSDR | 240 / 240 rows, 8.5 dB, -4231 ppm; the bottom turned into mush | MMSSTV also poor |
| 2-3 | Martin M2, WebSDR | readable at row 224, mush after the end's re-render (-3736 -> -3280 ppm) | MMSSTV better |
| 4 | Martin M2, WebSDR | better than MMSSTV | - |
| 5 | own Martin M2, no noise | the only one that held sync | MMSSTV, Black Cat slanted |
| 6 | own Martin M2, real HF noise | not detected at all; the previous picture stayed | both received it |

Mode detection (the author, over the whole session): MMSSTV picked the wrong mode several
times; Phonon never did (every picture it caught was decoded in the mode sent).

Findings in ROADMAP 4 (Receiver: SSTV from a WebSDR; Apps: loopback input, live refresh).
