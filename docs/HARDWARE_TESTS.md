# Hardware tests

Procedure and log of tests on real audio paths. Order (DESIGN.md section 5):
acoustic speaker -> mic, then cable, then two radios. Acoustic and cable tests do
not transmit over the air; read DESIGN.md section 8 before any on-air test.

## Tools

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
Samsung Voice Recorder, Standard mode: M4A/AAC). Quiet room. Distances 0.3 / 1 / 3 m.

1. Generate the signals once (from `python/`):
   ```powershell
   python probe.py make ../out/probe.wav
   python encode.py ../samples/test_card.png ../out/tx_fsk4.wav --modem fsk4
   python encode.py ../samples/test_card.png ../out/tx_acoustic-bpsk.wav --modem acoustic-bpsk
   python encode.py ../samples/test_card.png ../out/tx_acoustic-qpsk.wav --modem acoustic-qpsk
   python encode.py ../samples/test_card.png ../out/tx_acoustic-16qam.wav --modem acoustic-16qam
   python encode.py ../samples/test_card.png ../out/tx_narrow-qpsk.wav --modem narrow-qpsk
   ```
2. Set the PC volume once (loud but undistorted) and keep it for the whole series.
   Turn off Windows "audio enhancements" / loudness equalization if present.
3. For each distance: start recording on the phone, play `probe.wav`, stop.
   Copy the file to `out/` (name it e.g. `rec_probe_1m.m4a`) and run
   `python probe.py analyze ../out/rec_probe_1m.m4a`.
   Check: no clipping warning, level steps linear (else the recorder has AGC),
   SNR per profile. The "Try first" line suggests which modems to try.
4. Then record each `tx_*.wav` the same way and run
   `python decode.py ../out/rec_qpsk_1m.m4a ../out/rx_qpsk_1m.png`.
   Exit code 0 / `RESULT: OK` = the image arrived intact.
5. Log every run in the table below (also the failures: they are the useful part).

## Log

| Date | Path | Distance | Volume | Probe: SNR acoustic / narrow (peak), SIR acoustic, ppm | Modem | Result |
|------|------|----------|--------|---------------------------------------------------------|-------|--------|
|      |      |          |        |                                                         |       |        |
