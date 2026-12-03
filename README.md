# Phonon

A digital protocol for sending images over an audio channel (radio, speaker->mic,
USB-C audio cable). It is meant as a faster, more robust alternative to analog SSTV.

Status: **M7 prototype**. Image -> WebP -> fountain code -> packets with CRC ->
LDPC (soft decisions) or Reed-Solomon FEC + interleaving -> modem -> WAV, and back.

- Modems: 4-FSK (500 bit/s, most robust) or OFDM BPSK / QPSK / 16QAM in three profiles:
  `narrow` (FM/SSB radio, 400-2600 Hz), `acoustic` (speaker -> mic, 800-6000 Hz, long
  cyclic prefix against echoes), `wide` (audio cable, 300-15000 Hz, up to 40 kbit/s),
  `room` (speaker -> mic in a real room: 80 ms symbols, 45 ms prefix against ~40 ms of reflections).
  A 320x240 image: ~104 s (4-FSK), ~20 s (narrow-qpsk), ~11 s (acoustic-qpsk), ~3 s (wide-16qam).
- Every ~10 s the signal repeats a preamble and a protected header (slow frequency-hopping
  4-FSK, robust against room echoes), so the receiver needs
  **no settings**, can **join in the middle** of a transmission and survives lost preambles.
- One-way link: the receiver needs any ~K of the transmitted packets and never answers.
- Image modes (`encode.py --mode`): `whole` (default, shortest airtime), `tiles` (a lost
  tile is a hole), `hybrid` (a preview sent with a more robust modem, then the picture:
  with a weak signal you still get a blurry preview, at ~+50 % airtime). `experiments/degrade.py`
  shows what arrives at each SNR.
- Both modems track the clock drift between the two sound cards.
- FEC: LDPC(2040,1784) with soft decisions (default) or Reed-Solomon (`encode.py --fec rs`,
  2-4 dB worse on OFDM); the receiver reads which one from the headers.
- Plus a channel simulator (FM, FM with fading/dropouts, SSB, acoustic, cable) and BER /
  packet-loss / success-vs-SNR measurements.
See [docs/DESIGN.md](docs/DESIGN.md) for the design and roadmap.

## Names

**Phonon** is the program (desktop and Android). Its layers, from the top:

```
Phonon -> AFT (Acoustic Fountain Transport: objects, fountain code, packets, FEC;
           shared by every digital mode) -> PHY profile -> modulation (air-4096qam, ...)
```

| PHY profile | Stands for | Modulations | For |
|---|---|---|---|
| **ADP-1** | Acoustic Dense Protocol | air-bpsk ... air-4096qam, air-1024qam-lo64 | full band next to the speaker: up to 60 kbit/s live today (4096QAM), ~140 kbit/s the goal |
| **AHP-1** | Acoustic Hardened Protocol | fsk4, narrow-\*, room-\* | noise, distance, radios (FM / SSB): slow, strong FEC |
| **AQP-1** | Acoustic Quiet Protocol | ultra-\* | near ultrasound 17.4-20.4 kHz: nearly inaudible |
| **AAP-1** | Acoustic Analog Protocol | air-analog (DeepJSCC experimental) | analog pictures, the idea of SSTV: degrades gracefully, no cliff; does not use AFT |
| **AXP-1** | Acoustic eXtreme Protocol | none yet (reserved) | cable / line-in, a nearly ideal channel: denser QAM, wider band |

N in XXP-N is the revision of that profile's specification. A full name: **Phonon TX-5 /
RX-10 · ADP-1 · air-4096qam**. The PHY profile is NOT sent on air: the modem id in the
header implies it (docs/PROTOCOL.md 2). In the code, "profile" still means the band
(narrow / room / air / ultra); the PHY profiles are groups across them.

## Setup (Windows, once)

The virtual environment lives outside the OneDrive folder, so OneDrive does not sync it:

```powershell
py -3.12 -m venv $env:USERPROFILE\.venvs\imgsound
& $env:USERPROFILE\.venvs\imgsound\Scripts\python.exe -m pip install -r python\requirements.txt
```

Activate it in each new terminal (the prompt then starts with `(phonon)`):

```powershell
& $env:USERPROFILE\.venvs\imgsound\Scripts\Activate.ps1
```

If PowerShell refuses to run the script, allow local scripts once:
`Set-ExecutionPolicy -Scope CurrentUser RemoteSigned`.

## Usage

All commands are run from the `python/` folder with the venv active:

```powershell
cd python
python make_test_card.py                                     # creates ../samples/test_card.png
python encode.py ../samples/test_card.png ../out/test.wav   # image -> WAV
python decode.py ../out/test.wav ../out/test_rx.png         # WAV -> image
python -m pytest                                             # run all tests

# Channel simulator (M2): fm, ssb, acoustic, cable, ideal; SNR in dB in 3 kHz
python simulate.py ../out/test.wav ../out/test_fm.wav --channel fm --snr 8
python decode.py ../out/test_fm.wav ../out/test_fm_rx.png
python sweep.py                                              # BER vs SNR -> ../out/sweeps/sweep.png
python sweep.py --channels ideal fm_fading --configs 0/1 32/1 32/4   # compare FEC settings
```

`encode.py` accepts `--modem` (`fsk4`, `narrow-qpsk`, `acoustic-16qam`, `wide-bpsk`, ...),
`--mode whole|tiles|hybrid`, `--fec ldpc|rs`, `--rs-parity N` (with `--fec rs`; 0 = no FEC),
`--depth D` (interleaving), `--repair P` and `--fm-comp`.
`decode.py` needs none of them: the segment headers announce the mode.

`simulate.py` and `sweep.py` accept `--ppm` (sound-card clock error) and
`--snr-ref peak` (SNR against the peak level, as a deviation-limited FM radio sees it;
the default `average` is the modem-intrinsic view). In `sweep.py` a config may start with
a modem: `--configs fsk4:32/4e+20 qpsk:32/4e+20`. `encode.py --repair P` sets the
fountain repair symbols in % of K (default 20; more survives more loss, costs airtime).

`decode.py` prints `CRC: OK` and exits with code 0 when the image was received intact.

### Real audio paths (hardware tests)

```powershell
python hwtest.py make                               # one test file: probe + acoustic modems (2.1 min)
python hwtest.py check ../out/hwtest/rec_1m.m4a            # record it, then: report + table per modem
python hwtest.py watch FOLDER                               # same for every new recording in FOLDER
python desktop.py                                          # desktop GUI (PySide6, sounddevice): transmit tab
python probe.py make ../out/hwtest/probe.wav               # 12.8 s test signal: play it through the path
python probe.py analyze ../out/hwtest/rec_probe.m4a        # SNR per profile, echoes, clock, AGC -> plot
python decode.py ../out/hwtest/rec_qpsk.m4a ../out/hwtest/rx.png  # recordings may be M4A/MP3/WAV, any rate
# probe.py / hwtest.py also write REC_ir.wav, the measured impulse response; replay the
# real path in the simulator with it:
python simulate.py ../out/test.wav ../out/test_ir.wav --channel ideal --ir ../out/hwtest/REC_ir.wav --snr 30
python sweep.py --channels ideal --ir ../out/hwtest/REC_ir.wav --configs qpsk:32/4e+20
```

Procedure and results log: [docs/HARDWARE_TESTS.md](docs/HARDWARE_TESTS.md).

## Layout

```
docs/            design document (and later the protocol spec)
python/phonon/ the protocol library, one module per layer
python/tests/    round-trip tests
samples/         synthetic test images (no personal photos)
out/             generated files (not in git):
  hwtest/        hardware test file + schedule; put recordings here
  sweeps/        sweep.py / experiments/degrade.py results (csv + png)
  milestones/    example WAVs and decoded images from M1-M7
                 (ad-hoc files from encode/simulate/decode go to out/ itself)
```

## Legal note

Check the data-transmission rules for your band and radio type before any on-air test.
See [docs/DESIGN.md](docs/DESIGN.md#8-legal-note).

## License

Phonon is free software: you can redistribute it and/or modify it under the terms of the
GNU General Public License as published by the Free Software Foundation, either version 3
of the License, or (at your option) any later version. See [LICENSE](LICENSE).

Copyright (C) 2026 Rey.N.

Anyone who distributes a modified Phonon must publish its source under the same license.
The components Phonon is built with keep their own (permissive) licenses: MIT, Apache-2.0,
BSD, zlib and SIL OFL; all are compatible with the GPL-3.0.
