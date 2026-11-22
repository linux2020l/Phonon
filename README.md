# Image Over Sound

A digital protocol for sending images over an audio channel (radio, speaker->mic,
USB-C audio cable). It is meant as a faster, more robust alternative to analog SSTV.

Status: **M3 prototype**. Image -> WebP -> packets with CRC -> Reed-Solomon FEC +
interleaving -> 4-FSK audio (500 bit/s) -> WAV, and back. Plus a channel simulator (FM,
FM with fading, SSB, acoustic, cable) and BER / packet-loss / success-vs-SNR measurements.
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

`encode.py` and `decode.py` accept `--rs-parity N` (0 = no FEC) and `--depth D`
(interleaving); both sides must use the same values.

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
