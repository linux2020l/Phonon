"""The command-line tools end to end (DECISIONS I4): encode.py -> WAV -> decode.py, and
keys.py, run as the user runs them (a new Python process each), on the apps' calls on the
core. Keys live in a temporary PHONON_HOME, files in pytest's tmp_path: nothing touches the
author's own keys or folders (RULES 1).
"""
import os
import subprocess
import sys
import wave
from pathlib import Path

import numpy as np
import pytest
from PIL import Image

from phonon import ROOT, app, pictures

TOOLS = ROOT / "python" / "tools"                       # the scripts (they import phonon: pip install -e)
CARD = ROOT / "samples" / "test_card.png"
MODEM = "air-16qam"                                     # fast: a picture in ~5 s of sound


def run(tool: str, *args, home: Path, check_code: int | None = 0) -> subprocess.CompletedProcess:
    env = {**os.environ, "PHONON_HOME": str(home), "PYTHONIOENCODING": "utf-8"}
    p = subprocess.run([sys.executable, str(TOOLS / tool), *map(str, args)], cwd=TOOLS, env=env,
                       capture_output=True, text=True, encoding="utf-8", timeout=300)
    if check_code is not None:
        assert p.returncode == check_code, p.stdout + p.stderr
    return p


@pytest.fixture
def home(tmp_path):
    return tmp_path / "keys"


def test_whole_picture_comes_back_bit_exact(tmp_path, home):
    """A complete single picture written as .webp is the sent WebP itself."""
    run("encode.py", CARD, tmp_path / "a.wav", "--modem", MODEM, home=home)
    run("decode.py", tmp_path / "a.wav", tmp_path / "a.webp", home=home)
    sent = app.set_picture(pictures.open_upright(CARD), MODEM)["objects"][0]   # WebP is deterministic
    assert (tmp_path / "a.webp").read_bytes() == sent


def test_hybrid_tiles_composed(tmp_path, home):
    run("encode.py", CARD, tmp_path / "h.wav", "--modem", MODEM, "--mode", "hybrid", "--grid", "2x2",
        "--size", "360p", home=home)
    p = run("decode.py", tmp_path / "h.wav", tmp_path / "h.png", home=home)
    got = Image.open(tmp_path / "h.png")
    assert got.size == (480, 360), p.stdout
    assert pictures.psnr(got, Image.open(CARD)) > 25


def test_cut_off_transmission_gives_a_partial_picture(tmp_path, home):
    """Strips from the top down: the first part of the sound gives the top strips (exit 1)."""
    run("encode.py", CARD, tmp_path / "s.wav", "--modem", MODEM, "--mode", "strips", "--size", "480p",
        "--repair", "0", home=home)
    with wave.open(str(tmp_path / "s.wav")) as w:
        params, frames = w.getparams(), w.readframes(w.getnframes())
    with wave.open(str(tmp_path / "cut.wav"), "wb") as w:
        w.setparams(params)
        w.writeframes(frames[:len(frames) * 3 // 5])
    p = run("decode.py", tmp_path / "cut.wav", tmp_path / "cut.png", home=home, check_code=1)
    assert "PARTIAL" in p.stdout
    got = np.asarray(Image.open(tmp_path / "cut.png").convert("L"), dtype=float)
    assert got[:40].std() > 10                       # the top: picture
    assert np.abs(got[-20:] - 128).max() < 1          # the bottom: grey, nothing arrived


def test_file_into_a_new_folder_never_overwritten(tmp_path, home):
    """A file goes into OUT as a folder (created on a first run: found by the author),
    under its own name; a second copy becomes "name (1).ext"."""
    data = bytes(range(256)) * 20
    (tmp_path / "a.bin").write_bytes(data)
    run("encode.py", tmp_path / "a.bin", tmp_path / "f.wav", "--file", "--modem", MODEM, home=home)
    out = tmp_path / "received"
    run("decode.py", tmp_path / "f.wav", out, home=home)
    run("decode.py", tmp_path / "f.wav", out, home=home)
    assert (out / "a.bin").read_bytes() == data
    assert (out / "a (1).bin").read_bytes() == data


def test_text_message_printed(tmp_path, home):
    run("encode.py", "CQ CQ, test ✓", tmp_path / "t.wav", "--text", "--modem", MODEM, home=home)
    p = run("decode.py", tmp_path / "t.wav", tmp_path / "rx", home=home)
    assert "Message:  CQ CQ, test ✓" in p.stdout
    assert (tmp_path / "rx" / "message.txt").read_text(encoding="utf-8") == "CQ CQ, test ✓"


def test_voice_message(tmp_path, home):
    pytest.importorskip("av")
    t = np.arange(48000 * 2) / 48000
    speech = 0.3 * np.sin(2 * np.pi * 300 * t) * np.sin(2 * np.pi * 3 * t) ** 2
    from phonon import audio_io
    audio_io.write_wav(tmp_path / "speech.wav", speech, 48000)
    run("encode.py", tmp_path / "speech.wav", tmp_path / "v.wav", "--voice", "--modem", MODEM, home=home)
    p = run("decode.py", tmp_path / "v.wav", tmp_path / "rx", home=home)
    assert "Voice:" in p.stdout
    (opus,) = (tmp_path / "rx").glob("voice_*.opus")
    assert opus.read_bytes()[:4] == b"OggS"


def test_encrypted_needs_the_passphrase(tmp_path, home):
    run("encode.py", CARD, tmp_path / "e.wav", "--modem", MODEM, "--passphrase", "right horse", home=home)
    p = run("decode.py", tmp_path / "e.wav", tmp_path / "bad.png", "--passphrase", "wrong", home=home,
            check_code=1)
    assert "ENCRYPTED, not opened" in p.stdout and not (tmp_path / "bad.png").exists()
    run("decode.py", tmp_path / "e.wav", tmp_path / "e.webp", "--passphrase", "right horse", home=home)
    assert (tmp_path / "e.webp").read_bytes() == app.set_picture(pictures.open_upright(CARD), MODEM)["objects"][0]


def test_keys_and_a_signed_message(tmp_path, home):
    p = run("keys.py", "show", home=home, check_code=1)
    assert "No key yet" in p.stdout
    run("keys.py", "new", "T3ST", home=home)
    run("keys.py", "new", "OTHER", home=home, check_code=1)             # never overwritten silently
    line = next(s for s in run("keys.py", "show", home=home).stdout.splitlines()
                if s.startswith("Public key:")).split(":", 1)[1].strip()
    run("encode.py", "signed hello", tmp_path / "s.wav", "--text", "--sign", "--modem", MODEM, home=home)
    p = run("decode.py", tmp_path / "s.wav", tmp_path / "rx", home=home)
    assert "Signed:" in p.stdout and "T3ST" in p.stdout and "not in your list" in p.stdout, p.stdout
    run("keys.py", "trust", line, home=home)
    assert "T3ST" in run("keys.py", "list", home=home).stdout
    p = run("decode.py", tmp_path / "s.wav", tmp_path / "rx", home=home)
    assert "Signed:" in p.stdout and "not in your list" not in p.stdout and "valid" in p.stdout, p.stdout
    run("keys.py", "untrust", line, home=home)
    assert "No trusted keys" in run("keys.py", "list", home=home).stdout


def test_sstv(tmp_path, home):
    run("encode.py", CARD, tmp_path / "r.wav", "--modem", "sstv-robot-36", home=home)
    p = run("decode.py", tmp_path / "r.wav", tmp_path / "r.png", "--sstv", home=home)
    assert "Robot 36" in p.stdout
    got = Image.open(tmp_path / "r.png")
    assert got.size == (320, 240) and pictures.psnr(got, Image.open(CARD)) > 18


def test_analog_line_scan(tmp_path, home):
    run("encode.py", CARD, tmp_path / "an.wav", "--modem", "air-analog", "--size", "144p", home=home)
    run("decode.py", tmp_path / "an.wav", tmp_path / "an.png", home=home)
    got = Image.open(tmp_path / "an.png")
    assert pictures.psnr(got, Image.open(CARD)) > 20


def test_neural_picture(tmp_path, home):
    # RX-15: a file of a neural transmission hung the apps' receiver (and so decode.py and
    # the apps' "open recording"): the finished decoder thread was never taken in. The
    # subprocess timeout catches a hang. (19.6 dB measured: the c16 network at 144p.)
    run("encode.py", CARD, tmp_path / "n.wav", "--modem", "air-jscc-c16-ml", "--size", "144p", home=home)
    run("decode.py", tmp_path / "n.wav", tmp_path / "n.png", home=home)
    got = Image.open(tmp_path / "n.png")
    assert got.size == (192, 144) and pictures.psnr(got, Image.open(CARD)) > 17


def test_phone_recorder_m4a_44k1(tmp_path, home):
    """What a phone's voice recorder makes of a transmission: 44.1 kHz, AAC 128 kbit/s in
    an M4A (PyAV); air-qpsk comes through it whole."""
    av = pytest.importorskip("av")
    from phonon import audio_io
    run("encode.py", CARD, tmp_path / "a.wav", "--modem", "air-qpsk", home=home)
    x, _ = audio_io.load_recording(tmp_path / "a.wav")
    y = audio_io.resample(x, 48000, 44100).astype(np.float32)
    with av.open(str(tmp_path / "a.m4a"), "w") as out:
        st = out.add_stream("aac", rate=44100, layout="mono")
        st.bit_rate = 128000
        for i in range(0, len(y), 1024):
            frame = av.AudioFrame.from_ndarray(y[None, i:i + 1024], format="fltp", layout="mono")
            frame.rate = 44100
            for pkt in st.encode(frame):
                out.mux(pkt)
        for pkt in st.encode(None):
            out.mux(pkt)
    p = run("decode.py", tmp_path / "a.m4a", tmp_path / "f.webp", home=home)
    assert "44100 Hz" in p.stdout
    assert (tmp_path / "f.webp").read_bytes() == app.set_picture(pictures.open_upright(CARD), MODEM)["objects"][0]


def test_nothing_received(tmp_path, home):
    from phonon import audio_io
    audio_io.write_wav(tmp_path / "quiet.wav", np.zeros(48000 * 3), 48000)
    p = run("decode.py", tmp_path / "quiet.wav", tmp_path / "x.png", home=home, check_code=2)
    assert "nothing received" in p.stdout


def test_refusals_are_messages_not_tracebacks(tmp_path, home):
    p = run("encode.py", CARD, tmp_path / "x.wav", "--modem", "fsk4", "--band", "1000-2000", home=home,
            check_code=2)
    assert "ERROR" in p.stdout and "Traceback" not in p.stderr
    p = run("encode.py", "hi", tmp_path / "x.wav", "--text", "--sign", home=home, check_code=2)
    assert "no signing key" in p.stdout
