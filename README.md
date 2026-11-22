# Image Over Sound

A digital protocol for sending images over an audio channel (radio, speaker->mic,
USB-C audio cable). It is meant as a faster, more robust alternative to analog SSTV.

Status: **M5 prototype**. Image -> WebP -> fountain code -> packets with CRC ->
Reed-Solomon FEC (with erasure decoding) + interleaving -> modem -> WAV, and back.
Modems: 4-FSK (500 bit/s, robust) or OFDM BPSK / QPSK / 16QAM (1375 / 2750 / 5500 bit/s)
in 400-2600 Hz. A 320x240 image takes ~99 s with 4-FSK, ~19 s with OFDM QPSK.
Both modems track clock drift between the two sound cards. The link is one-way: the receiver needs any ~K of the transmitted packets and
never sends anything back. Plus a channel simulator (FM, FM with fading/dropouts, SSB,
acoustic, cable) and BER / packet-loss / success-vs-SNR measurements.
See [docs/DESIGN.md](docs/DESIGN.md) for the design and roadmap.

## Setup (Windows, once)

The virtual environment lives outside the OneDrive folder, so OneDrive does not sync it:

```powershell
py -3.12 -m venv $env:USERPROFILE\.venvs\imgsound
& $env:USERPROFILE\.venvs\imgsound\Scripts\python.exe -m pip install -r python\requirements.txt
```

Activate it in each new terminal (the prompt then starts with `(imgsound)`):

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
python sweep.py                                              # BER vs SNR -> ../out/sweep.png
python sweep.py --channels ideal fm_fading --configs 0/1 32/1 32/4   # compare FEC settings
```

`encode.py` and `decode.py` accept `--modem` (`fsk4`, `ofdm-bpsk`, `ofdm-qpsk`,
`ofdm-16qam`), `--rs-parity N` (0 = no FEC) and `--depth D` (interleaving); both sides
must use the same values until automatic mode detection (M6).

`simulate.py` and `sweep.py` accept `--ppm` (sound-card clock error) and
`--snr-ref peak` (SNR against the peak level, as a deviation-limited FM radio sees it;
the default `average` is the modem-intrinsic view). In `sweep.py` a config may start with
a modem: `--configs fsk4:32/4e+20 qpsk:32/4e+20`. `encode.py --repair P` sets the
fountain repair symbols in % of K (default 20; more survives more loss, costs airtime).

`decode.py` prints `CRC: OK` and exits with code 0 when the image was received intact.

## Layout

```
docs/            design document (and later the protocol spec)
python/imgsound/ the protocol library, one module per layer
python/tests/    round-trip tests
samples/         synthetic test images (no personal photos)
out/             generated files (not in git)
```

## Legal note

Check the data-transmission rules for your band and radio type before any on-air test.
See [docs/DESIGN.md](docs/DESIGN.md#8-legal-note).
