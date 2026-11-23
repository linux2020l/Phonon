# Hardware tests

Procedure and log of tests on real audio paths. Order (DESIGN.md section 5):
acoustic speaker -> mic, then cable, then two radios. Acoustic and cable tests do
not transmit over the air; read DESIGN.md section 8 before any on-air test.

## Tools

- `hwtest.py make` / `hwtest.py check`: the whole test in one file (below).
- `probe.py make` / `probe.py analyze`: a 12.8 s test signal and its analysis
  (frequency response, SNR per profile, echo energy outside the cyclic prefix,
  clock error, level linearity / AGC, distortion, clipping). See `imgsound/probe.py`.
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
test card sent with acoustic-16qam, acoustic-qpsk, acoustic-bpsk, narrow-qpsk and fsk4,
with 3 s gaps. ~3.3 min.

1. Once (from `python/`): `python hwtest.py make` -> `out/hwtest/hwtest.wav` + `out/hwtest/hwtest.json`
   (the schedule `check` needs; keep it together with the WAV you play).
2. Set the PC volume once (loud but undistorted) and keep it for the whole series.
   Turn off Windows "audio enhancements" / loudness equalization if present.
3. Per distance: start recording on the phone, play `hwtest.wav` to the end, stop.
   Copy the recording to `out/hwtest/` (e.g. `rec_1m.m4a`).
4. `python hwtest.py check ../out/hwtest/rec_1m.m4a` (a few seconds). It prints the channel
   report (SNR per profile, echoes, clock, AGC, clipping), one line per modem
   (`OK, picture intact` / `FAILED: n/m codewords`), and saves `rec_1m_probe.png` and
   `rec_1m_<modem>.png` for every picture that arrived.
5. Log the run in the table below (also the failures: they are the useful part).

Single parts can still be done by hand: `probe.py make/analyze` for the probe alone,
`encode.py` + `decode.py` for one modem.

## Log

| Date | Path | Distance | Volume | Probe: SNR acoustic / narrow (peak), SIR acoustic, ppm | Modem | Result |
|------|------|----------|--------|---------------------------------------------------------|-------|--------|
|      |      |          |        |                                                         |       |        |
