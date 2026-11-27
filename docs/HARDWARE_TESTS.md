# Hardware tests

Procedure and log of tests on real audio paths. Order (DESIGN.md section 5):
acoustic speaker -> mic, then cable, then two radios. Acoustic and cable tests do
not transmit over the air; read DESIGN.md section 8 before any on-air test.

## Tools

- `hwtest.py make` / `hwtest.py check`: the whole test in one file (below).
- `probe.py make` / `probe.py analyze`: a 12.8 s test signal and its analysis
  (frequency response, SNR per profile, echo energy outside the cyclic prefix,
  clock error, level linearity / AGC, distortion, clipping). See `imgsound/probe.py`.
- Both write `REC_ir.wav`, the measured impulse response (300 ms). `simulate.py --ir` and
  `sweep.py --ir` replay that real path in the simulator (`channel.measured_model`), so a
  protocol change can be checked against a real path without recording again.
- `live_regress.py run OUT.json` / `compare A.json B.json`: every saved live recording
  (out/live/), cut into its transmissions, decoded with the current receiver: complete or
  not, codewords lost, first-pass failures, block SNR. Run before and after a receiver
  change: the regression check on real sound. Recordings older than header v7 (2026-11-26)
  have no readable header and are not counted. Baseline 71d10bd: 10 / 34 transmissions
  complete (most of the rest are the both-speakers and pilot A/B files of 2026-11-26).
- `abtest.py make / play / check PLAN`: live A/B with the variants interleaved, LEFT
  speaker only; `loop` plays and records with the PC's own microphone (one clock: no clock
  error). Plans: `clip` (PAPR targets, 4 levels per pair), `depth` (air-1024qam 48 / 24 / 96).
- `decode.py` and `probe.py analyze` read WAV or compressed recordings (M4A from a
  phone voice recorder, MP3, ...) at any sample rate (PyAV, resampled to 48 kHz).

SNR from the probe is in 3 kHz, **peak reference**: against a sine with the same
peak as the transmission, i.e. the same convention as the M5-M7 simulator tables.
The probe and transmissions have the same peak level (`pipeline.AMPLITUDE`), so keep
the playback volume the same for both.

## H2: acoustic, PC speaker -> phone microphone

Setup: PC speakers play, a phone records with its voice recorder app (e.g. the stock
Samsung Voice Recorder, Standard mode, high quality: M4A/AAC). Quiet room.
Distances 0.3 / 1 / 3 m.

One file holds everything (`hwtest.py`, see `imgsound/hwtest.py`): the probe, then the
test card sent once per mode (`hwtest.MODEMS`), with 3 s gaps, ~2.1 min (earlier runs
used other sets, see below; `hwtest.py make --modems ...` picks any set, e.g. with fsk4
for radio tests).

Folder `out/hwtest/` (not in git):
- `hwtest.wav` + `hwtest.json`: the current test file and its schedule (play this one);
  a new recording goes here too until it has been analyzed;
- `runN/`: one folder per logged run: the recording and what `check` wrote next to it;
- `ir/runN_ir.wav`: the measured impulse response of each run (for `--ir`);
- `old_test_files/`: the test files earlier runs were recorded from (with schedules);
- `diag/`: one-off diagnostic plots.

1. Once (from `python/`): `python hwtest.py make` -> `out/hwtest/hwtest.wav` + `out/hwtest/hwtest.json`
   (the schedule `check` needs; keep it together with the WAV you play). Since run 6 the
   file is stereo with the right channel silent (`--speaker left`, the default), so a
   laptop plays it from its left speaker only, without touching the Windows balance
   (two speakers = a comb filter, see run 5). `--speaker both` writes the old mono file.
2. Set the PC volume once (loud but undistorted) and keep it for the whole series.
   Turn off Windows "audio enhancements" / loudness equalization if present.
3. Per distance: start recording on the phone, play `hwtest.wav` to the end, stop.
   Copy the recording to `out/hwtest/` (e.g. `rec_1m.m4a`).
   Or let `python hwtest.py watch FOLDER` pick it up: it watches a folder (e.g. where
   the phone's files arrive on the PC), copies every NEW recording to
   `out/hwtest/runN/` (next free N) and runs step 4 on it (impulse response to
   `out/hwtest/ir/runN_ir.wav`). Files already in the folder are ignored; Ctrl+C stops.
4. `python hwtest.py check ../out/hwtest/rec_1m.m4a` (a few seconds). It prints the channel
   report (SNR per profile, echoes, clock, AGC, clipping), one line per modem
   (`OK, picture intact` / `FAILED: n/m codewords`), and saves `rec_1m_probe.png` and
   `rec_1m_<modem>.png` for every picture that arrived.
5. Log the run in the table below (also the failures: they are the useful part).

Single parts can still be done by hand: `probe.py make/analyze` for the probe alone,
`encode.py` + `decode.py` for one modem.

## Summary (acoustic, laptop speakers -> phone right under the laptop)

OK = picture intact; hdr = header decoded but data lost (n/24 codewords);
no hdr = not even a header decoded. Airtime for the test card with the v3 header.

| Modem          | Raw rate   | Airtime | Run 1: enh. on, Samsung M4A | Run 2: enh. off, Samsung M4A | Run 3: other app, default source | Run 4: Unprocessed, header v3 | Run 5: Costas, left speaker only | Run 6: one-speaker file, rate 1/2  | Run 7: speed ceiling (raw BER) | Run 8: header v4 (raw BER)   |
|----------------|------------|---------|-----------------------------|------------------------------|----------------------------------|-------------------------------|----------------------------------|------------------------------------|--------------------------------|------------------------------|
| room-16qam     | 9984 b/s   | 8.5 s   | -                           | -                            | -                                | -                             | hdr 7/24                         | -                                  | **OK** (1.7 %)                 | **OK** 6.5 s (0.60 %)        |
| room-qpsk      | 4992 b/s   | 13.7 s  | -                           | -                            | -                                | -                             | **OK**                           | -                                  | **OK** (0.17 %)                | **OK** (0.20 %)              |
| room-bpsk      | 2496 b/s   | 26.1 s  | -                           | -                            | -                                | -                             | hdr 16/24 (channel moved, run 5) | -                                  | -                              | -                            |
| acoustic-16qam | 10400 b/s  | 8.3 s   | no hdr                      | no hdr                       | hdr 0/24                         | hdr 0/24                      | no hdr                           | -                                  | hdr 0/24 (no packet)           | 13/24 (2.3 %)                |
| acoustic-qpsk  | 5200 b/s   | 12.9 s  | no hdr                      | hdr 6/24                     | no hdr                           | **OK**                        | **OK**                           | **OK** (24/24)                     | **OK** (1.3 %)                 | **OK** (0.46 %)              |
| acoustic-bpsk  | 2600 b/s   | 24.9 s  | **OK**                      | **OK**                       | no hdr                           | **OK**                        | **OK**                           | -                                  | -                              | -                            |
| narrow-qpsk    | 2750 b/s   | 23.7 s  | hdr 0/24                    | hdr 0/24                     | no hdr                           | hdr 0/24                      | -                                | -                                  | -                              | -                            |
| fsk4           | 500 b/s    | 114 s   | hdr 0/24                    | **OK**                       | no hdr                           | hdr 0/24                      | -                                | -                                  | -                              | -                            |
| room-16qam/ldpc12 | 9984 b/s    | 12.8 s   | -                            | -                             | -                                 | -                              | -                                 | **OK** (44/44)                     | **OK** (1.3 %)                 | **OK** 10.0 s (0.63 %)       |
| acoustic-16qam/ldpc12 | 10400 b/s   | 12.4 s   | -                            | -                             | -                                 | -                              | -                                 | **OK** (44/44)                     | **OK** (4.7 %)                 | **OK** 9.7 s (2.6 %)         |
| acoustic-qpsk/ldpc12 | 5200 b/s    | 23.6 s   | -                            | -                             | -                                 | -                              | -                                 | **OK** (44/44)                     | -                              | -                            |
| room-qpsk/ldpc12 | 4992 b/s    | 25.1 s   | -                            | -                             | -                                 | -                              | -                                 | **OK** (44/44)                     | -                              | -                            |
| acoustic-bpsk/ldpc12 | 2600 b/s    | 46.0 s   | -                            | -                             | -                                 | -                              | -                                 | **OK** (36/36)                     | -                              | -                            |
| narrow-qpsk/ldpc12 | 2750 b/s    | 43.8 s   | -                            | -                             | -                                 | -                              | -                                 | **OK** (36/36)                     | -                              | -                            |
| room-16qam/ldpc23 | 9984 b/s | 10.2 s | - | - | - | - | - | - | **OK** (1.7 %) | **OK** 7.4 s (0.66 %)        |
| acoustic-16qam/ldpc23 | 10400 b/s | 9.9 s | - | - | - | - | - | - | **OK** (4.6 %) | **OK** 7.2 s (2.4 %)         |

wide-* (cable profile) is not in the acoustic test file. "-" = not in that run's test file
(runs 1-4: the v2/v3 files with narrow-qpsk and fsk4; run 5: the Costas file with room-*; run 6: the rate-1/2 file; run 7: the speed-ceiling file; run 8: the same modes with header v4; run 9: the distance file, see its log rows).

## Log

| Date | Path | Distance | Volume | Probe: SNR acoustic / narrow (peak), SIR acoustic, ppm | Modem | Result |
|------|------|----------|--------|---------------------------------------------------------|-------|--------|
| 2026-11-23 | laptop speakers -> Samsung S23+ stock recorder (M4A 48 kHz) | ~0 (phone right under the laptop) | ? | 53 / 43 dB (not trustworthy, see 1), SIR 16.5 (narrow 5.7), +24 ppm | acoustic-bpsk | OK |
| | | | | | acoustic-16qam, acoustic-qpsk | no header decoded |
| | | | | | narrow-qpsk | 1 header, no packet |
| | | | | | fsk4 | 2 headers, no packet |
| 2026-11-24 | same, laptop audio enhancements OFF | ~0 (same position) | ? | 50 / 47 dB (not trustworthy), SIR 11.6 (narrow 7.6), -12 ppm | acoustic-bpsk, fsk4 | OK |
| | | | | | acoustic-qpsk | headers OK, 6/24 codewords |
| | | | | | acoustic-16qam | no header decoded |
| | | | | | narrow-qpsk | 2 headers, no packet |
| 2026-11-24 | same, another recorder app, WAV 44.1 kHz | ~0 (same position) | ? | 59 / 53 dB (not trustworthy), SIR 15.5 (narrow 11.2), -8 ppm | all five | no header (one 16qam header) |
| 2026-11-24 | same app, audio source **Unprocessed**, WAV 44.1 kHz, **header v3** | ~0 (same position) | ? | 42 / 38 dB, SIR 13.1 (narrow 9.9), -12 ppm | acoustic-qpsk, acoustic-bpsk | **OK** |
| | | | | | acoustic-16qam, narrow-qpsk, fsk4 | all headers OK, data lost |
| 2026-11-24 | same, **left speaker only** (Windows balance L100/R0), Costas preamble | ~0 (same position) | ? | 33 / 29 dB, SIR 13.9 (narrow 11.1, room 19.8), +11 ppm (fit over all preambles; the probe said -14) | room-qpsk, acoustic-qpsk, acoustic-bpsk | **OK** |
| | | | | | room-bpsk | headers OK, 16/24 codewords (channel moved) |
| | | | | | room-16qam, acoustic-16qam | 7/24, no packet |
| 2026-11-24 | same, **one-speaker test file** (stereo, right channel silent; Windows balance centred), rate-1/2 modes | ~0 (same position) | ? | 37 / 34 dB, SIR 16.6 (narrow 13.5, room 21.9), -18 ppm (probe) | all seven (both 16QAM modes, narrow-qpsk, rate 1/2 and 7/8) | **OK**, every codeword in the first pass |
| 2026-11-24 | same, speed-ceiling test file (16QAM at 7/8, 2/3, 1/2) | ~0 (same position) | ? | 40 / 35 dB, SIR 16.7 (narrow 13.9, room 22.0), -12 ppm (probe) | room-16qam (7/8, 2/3, 1/2), acoustic-16qam (2/3, 1/2), acoustic-qpsk, room-qpsk | **OK** |
| | | | | | acoustic-16qam (7/8) | header, no packet |
| 2026-11-24 | same, header v4 (30 s segments, 10 % repair, fast header for 16QAM) | ~0 (same position) | ? | 39 / 36 dB, SIR 16.7 (narrow 13.0, room 22.8), -10 ppm (probe) | room-16qam (7/8, 2/3, 1/2), acoustic-16qam (2/3, 1/2), acoustic-qpsk, room-qpsk | **OK** |
| | | | | | acoustic-16qam (7/8) | fast header lost (fixed in the receiver, then 13/24) |
| 2026-11-24 | same laptop and level, **phone ~2 m away in the middle of the room**, distance test file | ~2 m | same as run 8 | 29 / 27 dB, SIR 4.1 (narrow -3.8, room 11.5), -12 ppm (probe) | room-bpsk/ldpc12 | **OK** (39.6 s) |
| | | | | | room-qpsk/ldpc12, acoustic-bpsk/ldpc12 | 8/40, 16/40 codewords |
| | | | | | acoustic-qpsk/ldpc12 | header, no packet |
| | | | | | room-16qam/ldpc23, acoustic-16qam/ldpc12, narrow-qpsk/ldpc12 | no header |

### Findings, run 1 (2026-11-23, phone right under the laptop)

1. **The recorder processes the sound.** Gaps between sections are at -77 dBFS, the room
   before playback at -60 dBFS, and quiet level steps come out 2-3 dB too low: a noise
   suppressor / downward expander. So the probe's SNR (noise measured in the gaps) is
   too optimistic here; the spectrogram still shows the signal well above the room.
2. **Level is not the problem.** The recording is quiet (peak -23 dBFS, RMS -45 dBFS),
   but normalizing it to -1 dBFS gives exactly the same result: the receiver is
   level-independent (normalized sync correlation, per-carrier equalizer).
3. **Reverberation in the path is the problem.** The impulse response has a dense tail out to
   ~80 ms; in the 400-2600 Hz band only 5.7 dB more energy arrives inside 4 ms than
   after it. Offline replay (the clean test file convolved with the MEASURED impulse
   response + the real noise from the recording's gaps) fails exactly like the real
   recording; the same with the impulse response cut to its first 4 ms decodes all five
   modems 100 %. So noise and the recorder's processing are not what breaks it.
4. **The 4-FSK header is the weak link.** It uses 4 ms symbols in the narrow band, where
   the reverb is worst; without a header even modems whose data would survive
   (acoustic-qpsk, SIR 16.5 dB) receive nothing. acoustic-bpsk got through because one
   of its two headers happened to decode.
5. The simulator's `acoustic` model (three discrete echoes, SIR ~12 dB narrow) is
   more optimistic than this path.
6. At ~0 distance the room hardly matters (the direct sound dominates), so the long
   tail most likely comes from the laptop itself: audio "enhancements" (virtual
   surround / spatializer DSP adds artificial delays), the cavity between the laptop's
   bottom-firing speakers and the desk, chassis resonances. Next runs change one thing
   at a time: enhancements off (same position), then the phone 20-30 cm in front.
7. Replay check: `simulate.py --channel ideal --ir ir/run1_ir.wav --snr 35 --ppm 24` on the
   test file gives the same SIR (5.8 / 16.4 dB) and the same failure (no header),
   so the measured response is enough to reproduce this path offline.
   (Audio enhancements were the laptop's defaults in run 1; turned off for run 2.)

### Findings, run 2 (2026-11-24, enhancements off, same position)

1. Better: fsk4 now decodes, acoustic-qpsk gets its headers. The early part of the
   impulse response (0-4 ms) is cleaner: narrow SIR 5.7 -> 7.6 dB. The recording is
   6 dB quieter (the enhancements included a loudness boost).
2. Still limiting: a distinct reflection hump at ~18-40 ms, ~-30 dB (7-12 m extra path:
   room walls / ceiling). It lies beyond even the acoustic prefix window (17 ms), so
   acoustic SIR is 11.6 dB: too low for 16QAM and marginal for QPSK.
3. The recorder's expander is still there (quiet steps -3 dB).
4. Conclusion: a real acoustic path has echoes out to ~40 ms. The protocol needs
   (a) an echo-robust header (the 4-FSK header decides whether anything is received)
   and (b) an acoustic profile whose guard interval covers ~40 ms. Both can now be
   compared offline with `sweep.py --ir out/hwtest/ir/run1_ir.wav out/hwtest/ir/run2_ir.wav`.

### Findings, run 3 (2026-11-24, WAV recorder app, same position)

1. (App's default audio source, not Unprocessed.) The probe looks better than run 2
   (narrow SIR 11.2 dB, no clipping, 14 dB louder),
   but almost nothing decodes. The timing is clean (all 14 preambles where the schedule
   puts them, no dropped buffers) and an offline replay through run 3's own measured
   response decodes acoustic-qpsk, acoustic-bpsk and fsk4.
2. So this recorder app processes the audio in a way an impulse response does not
   describe: in the headers the 1000 Hz tone is strong while 1500-1750 Hz are much
   weaker than in the replay (header level spread 11 dB vs 7 dB in the replay). Likely a
   frequency-dependent dynamic processor (multi-band noise suppressor / compressor).
   The stock Samsung recorder (run 2) did this much less.
3. Lesson: a recorder's processing can break decoding without showing in the probe.
   The final app must record with the unprocessed / voice-recognition source (no AGC,
   no noise suppression), DESIGN.md section 5.
4. Replay of all three measured responses with the v3 header (DESIGN.md, hardware
   tests): every header in every section now decodes (v2: none in run 1). The remaining
   failures are the OFDM data (echoes beyond the cyclic prefix).

The test file changed with the v3 header (`hwtest.wav`, 3.6 min); the v2 file and its
schedule are kept as `old_test_files/hwtest_v2.*` for the old recordings (run 4:
`old_test_files/hwtest_v3_run4.*`).
Since the Costas preamble the test file starts with beeps instead of a siren-like sweep;
recordings made with the chirp preamble need the code before that commit to analyze.
After run 5 the test file changed again (3.6 min): the modes now use the rate-1/2 LDPC
code (room-16qam/ldpc12, acoustic-16qam/ldpc12, acoustic-qpsk/ldpc12, room-qpsk/ldpc12, acoustic-bpsk/ldpc12,
narrow-qpsk/ldpc12) plus acoustic-qpsk with the old rate 7/8 as the link to earlier runs.
The run-5 file and schedule are kept as `old_test_files/hwtest_v4_run5.*` (`hwtest.py
check REC --schedule ../out/hwtest/old_test_files/hwtest_v4_run5.json`).
After run 6 (all seven modes decoded) the file looks for the speed ceiling (2.1 min):
acoustic-16qam and room-16qam each with rate 7/8, 2/3 and 1/2 (`ldpc`, `ldpc23`,
`ldpc12`), fastest first, plus acoustic-qpsk and room-qpsk (7/8) as the fallback. The
run-6 file is kept as `old_test_files/hwtest_v5_run6.*`; to make it again:
`hwtest.py make --modems room-16qam/ldpc12 acoustic-16qam/ldpc12 acoustic-qpsk/ldpc12
room-qpsk/ldpc12 acoustic-bpsk/ldpc12 narrow-qpsk/ldpc12 acoustic-qpsk`.
With header v4 (30 s segments, 10 % repair, the fast header for 16QAM) the same modes
became faster (1.9 min file; acoustic-16qam/ldpc 6.3 s ... room-qpsk/ldpc 13.7 s). The
run-7 file is kept as `old_test_files/hwtest_v6_run7.*` (header v3: it needs the code
before header v4 to analyze, as do all recordings up to run 7).

### Findings, run 4 (2026-11-24, same app, audio source Unprocessed, header v3)

1. With the Unprocessed source the path is linear (level steps within 0.3 dB, no
   expander), so the probe's SNR is trustworthy: 38-51 dB. The recording is quiet
   (peak -25 dBFS), which does not matter.
2. First real-path success of **acoustic-qpsk**; acoustic-bpsk too.
3. The v3 header decoded in every section (1/1, 1/1, 2/2, 2/2, 6/6).
4. The remaining failures are echo-limited data: acoustic SIR 13.1 dB is too low for
   16QAM; narrow-qpsk (4 ms guard) and the fsk4 DATA modem (4 ms symbols) cannot
   ride out the reverberation. Next: an OFDM profile with a ~45 ms guard interval.
5. For acoustic tests use the Unprocessed (or Voice recognition) source from now on.

### Findings, run 5 (2026-11-24, left speaker only, Costas preamble)

1. **The two laptop speakers made a two-path channel.** With both playing (runs 1-4)
   the impulse response has a second arrival 0.1-0.5 ms after the first at only
   -0.3 to -1.7 dB: a comb filter with ~20 dB notches every ~2 kHz (run 4: near 1, 3
   and 5 kHz). These notches are what killed single FSK tones. With the right speaker
   muted the second arrival is gone; what is left (-8 dB at +0.3 ms) is most likely the
   desk. Acoustic SIR 13.1 -> 13.9 dB. A phone has one speaker, so runs 1-4 were
   pessimistic in this respect. 92-99 % of the response energy is in its first 3 ms.
2. **Costas preamble on a real path:** all 10 preambles found, scores 0.74-0.76,
   frequency offset 0.0-0.1 Hz.
3. **room-bpsk failed because the acoustic channel moved, not because of the receiver.**
   Raw BER per block 1.3 / 1.5 / 2.4 % in its first segment, 0.2-0.3 % in the second.
   The true channel (received / re-modulated known data, per symbol and carrier)
   changes by -23 dB per symbol (noise floor) most of the time, but by -4 to -6 dB per
   symbol for ~1 s twice, about 53-57 s into the recording: something moved near the
   laptop or the phone. Clock (+9.8 vs true +11.2 ppm) and frequency offset changed
   nothing (BER identical with any of them). Lesson: the room profile's 80 ms symbols
   and sparse pilots in time trade motion tolerance for echo tolerance; a phone held
   by hand will move. To keep in mind for the profile choice in the app.
4. The probe's clock estimate (one preamble pair, 11 s apart) was off by 25 ppm in this
   room; a fit over all preambles of the recording gives +11.2 ppm (residuals within
   +-2 samples). The receiver measures its own clock per transmission, so this only
   affects the probe report.

### Findings, run 6 (2026-11-24, one-speaker test file, rate-1/2 LDPC)

1. **Everything decoded**, for the first time both 16QAM modes and narrow-qpsk on a
   real path: 7 of 7 sections, every codeword already in the receiver's first pass
   (the second pass had nothing to do). Fastest: acoustic-16qam/ldpc12 12.4 s and
   room-16qam/ldpc12 12.8 s for the test card (run 5, rate 7/8: 7/24 and no header).
2. Raw bit error rate before LDPC (from the known transmitted blocks): room-qpsk 0.03 %,
   acoustic-bpsk 0.09 %, acoustic-qpsk 0.10 % (7/8) / 0.21 %, room-16qam 0.67 %,
   narrow-qpsk 1.0 %, acoustic-16qam 2.2 %. Rate 1/2 corrects ~8-10 % (soft
   decisions), so there is a wide margin: room-16qam and the QPSK modes are even under
   the ~1.5 % that rate 7/8 corrects, acoustic-16qam under the ~5 % of rate 2/3.
3. The path was better than in run 5: SNR 37 vs 33 dB, echo SIR acoustic 16.6 vs
   13.9 dB, room 21.9 vs 19.8 dB (same position; the one-speaker file instead of
   the Windows balance). Part of run 5's room-16qam failure is therefore run-to-run
   spread, not only the code rate.
4. The probe's "Try first" hint used simulator thresholds whose echoes the effective
   SNR counts a second time, and suggested only fsk4. Replaced after this run by the
   effective SNR at which each mode worked in a real run (`probe.KNOWN_WORKING_DB`).
5. Next acoustic step: distance (0.3 / 1 / 3 m) and a phone as the transmitter; and a
   faster code (2/3, 7/8) for the 16QAM modes where the margin allows.

### Findings, run 7 (2026-11-24, speed ceiling)

1. **Fastest mode that worked: room-16qam with rate 7/8, 8.5 s for the test card**
   (3884 bytes), raw BER 1.7 %, i.e. right at what rate 7/8 corrects. With margin:
   room-16qam/ldpc23, 10.2 s (rate 2/3 corrects ~5 %). acoustic-16qam: rate 7/8
   failed (header, no packet), 2/3 and 1/2 worked at a raw BER of 4.6 %: in this room
   the 45 ms guard of the room profile is worth more than acoustic's 15 % higher rate.
2. Exactly as predicted from the run-6 impulse response in the simulator
   (`out/compare/experiments/predict_run7.log`: acoustic-16qam/ldpc failed at 30 dB, the
   rest decoded).
3. Same position and level as run 6 (SNR 40 vs 37 dB, SIR 16.7 vs 16.6 dB), yet the
   16QAM raw BER doubled (room 1.3 vs 0.67 %, acoustic 4.7 vs 2.2 %): the
   run-to-run spread is about a factor of 2, so a mode that decodes once with a raw
   BER near its code's limit is not yet a safe choice.
4. At 8.5 s the preamble + header (2.6 s, fixed) are 30 % of the airtime: for faster
   pictures the per-segment overhead is now the lever, not the modem.
5. Recordings can now be picked up automatically: `hwtest.py watch FOLDER` (below).

### Findings, run 8 (2026-11-24, header v4: fast header, 30 s segments, 10 % repair)

1. **The fast header works on a real path**: decoded in 5 of the 6 16QAM sections, and
   the blip direction was right in all 8 (fast / robust). Fastest picture so far:
   **room-16qam/ldpc 6.5 s** (raw BER 0.60 %, rate 7/8 has margin this time), with a
   comfortable margin room-16qam/ldpc23 7.4 s and acoustic-16qam/ldpc23 7.2 s.
2. The lost fast header (acoustic-16qam/ldpc) had ONE wrong byte, but 16 correct bytes
   were flagged weak (carriers below 0.4 x the median of the room's uneven response,
   still right at 35 dB) and taken as erasures: 16 erasures + 1 error is beyond
   RS(34,18). Even the headers that decoded had 13-15 such flags. Fixed in the receiver
   (`header.decode` retries with the 8 weakest bytes as erasures, then with none; the
   CRC-16 rejects a wrong correction); re-checked: the header decodes, the data then
   gets 13/24 codewords (rate 7/8 at its limit for acoustic-16qam, as in run 7).
3. Raw BER as in runs 6-7: room-16qam 0.60-0.66 %, acoustic-16qam 2.3-2.6 %,
   acoustic-qpsk 0.46 %, room-qpsk 0.20 %.

### Findings, run 9 (2026-11-24, phone ~2 m away in the middle of the room)

Test file: room-16qam/ldpc23, acoustic-16qam/ldpc12, room-qpsk/ldpc12, acoustic-qpsk/ldpc12,
narrow-qpsk/ldpc12, room-bpsk/ldpc12, acoustic-bpsk/ldpc12 (3.4 min; kept as the current
`hwtest.wav`; the run-8 file is `old_test_files/hwtest_v7_run8.*`).

1. **Only room-bpsk/ldpc12 decoded** (39.6 s, raw BER 2.4 %). room-qpsk/ldpc12 9 %
   (8/40 codewords), acoustic-bpsk/ldpc12 11 % (16/40); the rest got no packet.
2. **Noise is not the problem, the room is.** SNR 27-29 dB (only ~10 dB below run 8),
   but the direct sound now holds only 31 % of the impulse response's energy in its
   first 3 ms (run 8: 97 %), 79 % within 20 ms, 96 % within 42 ms; RT60 ~200 ms (run 8:
   ~100 ms). Energy outside a guard interval = interference that no SNR removes:

   | Guard interval | 8 ms (narrow) | 17 ms (acoustic) | 42 ms (room) | 60 ms | 90 ms |
   |---|---|---|---|---|---|
   | SIR limit | -0.2 dB | 4.8 dB | 14.3 dB | 19.9 dB | 29.1 dB |

   (from `ir/run9_ir.wav`, 300 ms long). The probe measured SIR 11.5 dB for room.
3. Headers: the robust header decoded for 4 of 7 sections (it failed before
   narrow-qpsk), the fast header for none of the two 16QAM sections - expected at
   SIR 4-11 dB, where 16QAM cannot work anyway.
4. Next: a profile with a ~90 ms guard (e.g. 160 ms FFT, 6.25 Hz spacing) would raise the
   SIR limit at this distance to ~29 dB, at the same 36 % guard share as `room`; its
   risks are a moving channel (250 ms symbols, pilots 1 s apart per carrier) and
   frequency offsets (6.25 Hz spacing). To be simulated with this impulse response
   before any decision.

### Run 10 (2026-11-24): first app-to-app test, PC -> phone, live

Desktop app (Transmit) on the laptop -> the Android app (Receive, Listen) on the
Galaxy S23+, acoustic, close range (exact distance and level not noted). A Full HD
picture with **wide-16qam / LDPC 2/3: 580 packets (~98 kB) in 37 s, ~21 kbit/s of
picture data**, decoded live by the streaming receiver on the phone (Python via
Chaquopy); 2 preambles, 2 fast headers, frequency offset -0.23 Hz.

1. The wide profile (300-15000 Hz, 4 ms guard) works acoustically at close range;
   so far it was only simulated on a cable.
2. No margin: 584 packets sent for K = 580, 4 codewords lost (the first three of the
   transmission and one more), so the picture completed exactly at K. Large pictures
   need more repair than the 10 % default rounds to for them.
3. The first codewords of a transmission were lost again (as in runs 5-8): to be
   looked into.


### Run 11 (2026-11-25): live recordings from the app, a waved hand, onset test

Laptop (left speaker) -> Galaxy S23+ app (Receive, Listen, "Save audio": the first
run with the phone's own live recordings, `run11/live_*.wav`). No audio processing on
either side (all enhancements the author found were switched off).

1. **Three live transmissions decoded completely on the phone**: wide-16qam / LDPC 2/3
   100 s (48 of 640 codewords lost), wide-16qam ~3160 packets in 213 s (151 of 3476
   lost), wide-bpsk / LDPC 1/2 66 s (15 of 256). The streaming receiver kept going
   after every loss; replayed on the PC, live and batch receivers agree.
2. **Lost codewords = the moments the author deliberately waved a hand** near the
   laptop or the phone. A loss shows as a step in the channel's phase (20-50 deg per
   band, |H| within 1 dB) during ~0.5 s, the timing jumping by 3-6 samples, then a
   new steady channel. The same picture in the simulator: `simulate.py --hand`
   (DESIGN 6.1).
3. **Onset test** (`onset_left.wav`: the same wide-16qam transmission after 10 s of
   silence, after 1 s, and after 4 s of noise, then the 22 kHz probe; nobody moving):
   no codeword decoded in any section. Placement: the phone next to the speaker, the
   author out of the room. Not the laptop's DSP: the probe at the end shows
   a clean, linear path (THD 0.1 %, level steps within 0.1 dB, SNR 39-44 dB in every
   band) but **strong echoes for this placement**: echo SIR 8 dB for `wide` (it
   tolerates only 2 ms of echo), 12 for `acoustic`, 20 for `room`. The echo pattern
   repeats with the data, so the three sections fail identically. SIR limit vs the
   echo the guard interval tolerates (from `ir/run11_ir.wav`):

   | Band | 2 ms | 4 ms | 8 ms | 17 ms | 25 ms | 42 ms | 60 ms |
   |---|---|---|---|---|---|---|---|
   | 300-15000 | 8.0 | 13.7 | 14.2 | 15.2 | 17.1 | 22.4 | 26.9 |
   | 300-20000 | 8.0 | 13.7 | 14.2 | 15.2 | 17.2 | 22.5 | 27.0 |
   | 800-6000 | 7.7 | 10.0 | 10.7 | 12.2 | 13.9 | 19.0 | 21.6 |
   | 15000-20000 | 6.9 | 17.5 | 20.0 | 20.8 | 21.9 | 26.1 | 27.2 |

   The same placement "next to the speaker" is not the same channel: the impulse
   response estimated from the OFDM pilots (first 10 blocks) of the earlier, successful
   recordings vs the onset recording, share of the energy:

   | Recording | main +-1 ms | 1-2 ms | 2-4 ms | 4-8 ms | 8-20 ms | 20-35 ms |
   |---|---|---|---|---|---|---|
   | 11:00:46 (decoded) | -0.6 dB | -9.5 | -18.2 | -29.7 | -25.5 | -26.5 |
   | 11:02:27 (decoded) | -0.8 dB | -8.1 | -22.2 | -29.7 | -26.6 | -26.0 |
   | 11:22:20 onset (nothing) | -2.3 dB | -5.7 | -9.7 | -22.2 | -18.3 | -18.4 |

   A reflection ~1 ms after the direct sound at only -4 dB (~35 cm more path) and a
   late tail 8 dB stronger: the direct sound reached the microphone weaker (the phone's
   orientation or position at the speaker). A few centimetres decide whether `wide`
   (2 ms of echo tolerated) works.

4. **Above 15 kHz** (first probe with the 22 kHz sweep): SNR 43 dB at 15-18 kHz,
   40.5 dB at 18-20 kHz, 32.5 dB at 20-21.3 kHz, laptop speaker -> S23+ microphone.
   The high band also echoes less (15-20 kHz: 17.5 dB SIR at a 4 ms guard). Plot:
   `run11/onset_probe.png`.

### Run 12 (2026-11-25): the new air profile, laptop -> phone, live

Desktop app (Transmit, left speaker) -> Galaxy S23+ app (Receive, Listen, Save audio),
`run12/live_*.wav`. Default code and depth unless noted (air-16qam: LDPC 2/3, depth 24 =
1.1 s blocks).

| Recording | Mode | Placement | Picture | On air | Picture data | Codewords lost | Live |
|---|---|---|---|---|---|---|---|
| 12:45:39 | air-16qam / 2/3 | close | 224 kB | ~75 s | **24.0 kbit/s** | 25 / 1584 | OK |
| 12:47:28 | air-16qam / 2/3 | close | 90 kB | ~30 s | **23.8 kbit/s** | 8 / 648 | OK |
| 12:48:49 | air-16qam / 1/2 | 40-50 cm | 90 kB | ~42 s | 17.2 kbit/s | **0** / 888 | OK |
| 12:49:48 | air-16qam / 1/2 | ~2 m, middle of the room | - | - | - | all | no header |

1. **air-16qam with the default code: ~24 kbit/s of picture data live**, against ~21 with
   wide-16qam in run 10 (+14 %); 224 kB in 75 s.
2. 24 of the 25 codewords lost at 12:45:39 are ONE block: a notification sound on the
   phone. A 1.1 s block is lost as a whole to a burst; the 10 % repair covered it.
3. At ~2 m the fast header failed (blip direction unclear, preamble score 0.55 vs 0.74
   close), and so does the data: with the right settings forced and the start tried
   +-200 samples, 0 of 144 codewords. An 18 ms guard is too short for a room at 2 m (run 9:
   even 42 ms leaves ~14 dB SIR). air is a close-range profile; at a distance use room.

### Run 13 (2026-11-25): air-16qam with other codes and speakers

Laptop -> phone (app, live, `run13/`), phone next to the laptop's left speaker; the author
played from both speakers / the right one (which recording is which is not noted, except
the last one: right speaker).

| Recording | Mode | Codewords lost | Result | Late echo (8-35 ms) |
|---|---|---|---|---|
| 12:54:45 | air-16qam / Reed-Solomon | 159 / 264 | incomplete (15 s recording) | -27 dB |
| 12:55:06 | air-16qam / LDPC 7/8 | 8 / 456 | **OK: 90 kB in ~22 s = 33.5 kbit/s of picture** | -27 dB |
| 12:57:16 | air-16qam / LDPC 7/8 | 66 / 456 | 43 packets short | -23 dB |
| 12:59:24 | air-16qam / LDPC 7/8, right speaker | all | nothing | -11...-12 dB, level -21 dBFS |

1. The fastest live result so far: air-16qam with rate 7/8, 33.5 kbit/s of picture data
   (1.6x wide-16qam in run 10), in a good placement.
2. Rate 7/8 has no margin: slightly worse placement and the picture stays incomplete;
   hence 2/3 by default. Reed-Solomon (hard bytes) far behind LDPC on OFDM, as simulated.
3. The far (right) speaker: sound around the laptop, 13 dB weaker, 15 dB more late echo.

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
   415444c (the WAV is written on the recorder side); decoding speed waits for the native core.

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
