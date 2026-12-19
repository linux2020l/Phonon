"""E70: the live receiver at its threshold: M-FSK touching the speaker (no echo, E68), the
SNR set low on purpose, received by the app as in use.

E69 added noise to a recording afterwards: the receiver ran offline, many seeds a point.
Here the noise is in the played file (way A) or is the phone's own microphone noise (way B),
and the app on the phone decodes live, in its streaming receiver. Live passes near E69's
"live" pass rates at the same SNR: the whole live chain holds the threshold.

  make        out/hwtest/run34/: A1 = fsk16, A2 = fsk64, A3 = fsk256; a ladder of SNRs in
              2 dB steps around E69's live threshold, two short texts a step ("E70 fsk64 -12 a",
              so the app shows which step got through); a JSON of the parts.
  make_b      B1-B3: the same ladders without noise, the signal only, played that much
              quieter: the phone's own microphone noise (and the room's) is the noise. The
              level comes from run 32 (touching, 15 %, full level: SNR 47.5-49.3 dB); a
              reference text at +20 dB first and last measures the real gain (the room's
              noise changes: the laptop's fan).
              At 15 % this failed: Windows applies the volume digitally before a 16-bit
              DAC (the only format the Realtek driver offers), so the quietest steps fell
              below one LSB and vanished (B1 / B2, run 34). Hence:
  make_b100   B1_100-B3_100: the same for Windows volume 100 %, 29.5 dB quieter (B1 played
              at 100 %: references +49.5 dB, the steps linear), with TPDF dither of +-1 LSB
              in the file: the quietest step (fsk256 -19) is ~0.3 LSB, and only dither
              keeps it linear. The dither is ~11 dB below the microphone's noise, so the
              noise is the phone's microphone + the laptop's 16-bit DAC floor: real
              hardware either way; the SNR is measured from the gaps and references.
              At 100 % nothing came out at all (B1_100: not even the references): the
              laptop mutes its output on a signal that quiet. Hence:
  make_bfar   B1_far-B3_far: the attenuation made acoustic, the phone ~30 cm from the
              speaker at 15 %: each file's quietest step at peak 0.025 (~800 LSB; at
              15 % even ~40 LSB lost 4 dB), the references at +8 dB (not to clip); the
              phone's distance must give the rest (32-40 dB re touching), the references
              measure it and a second make_bfar ADJ_DB rescales the files.
  make_c [ADJ_DB]  way C, real noise in the air from a second source: the laptop's right
              speaker plays the noise, the left one the signal, the phone between them
              (~15 cm from each, not touching). C0 = calibration (a clean text, then white
              noise alone at a known level, then a text in it): its recording gives ADJ_DB,
              how much louder the right speaker reaches the phone than meant; then
              C_<modem>_<noise>: per E69 `mix` noise (white, speech, cafeteria, kitchen, fan,
              one carrier) a ladder of 3 dB steps around its offline threshold, two texts a
              step; each file starts with a clean text (the signal's level) and has 2 s of
              noise alone before each text (the step's noise level): the SNR is measured
              from the recording, not assumed.
  cal REC     C0's recording -> ADJ_DB.  c_show NAME REC  one file's steps.
  c_all       every way-C recording of run 34 (REC_C), ~3 min.
  play NAME   plays one on "Speakers (Realtek)" MME, left only (by hand, in a live test).
  run         way A's recordings (REC_A: with the laptop's fan running, and without) cut by
              the layout and decoded offline by the core's streaming receiver (as the app);
              the narrow lines in the 1 s silences (the fan); ~2 min.
  level       way B's recordings (REC_B): per step its received gain (dB re the file), by
              correlation with the step's own signal (sees it under the noise too: a 2 s
              fsk16 text at -4 dB has ~34 dB of matched-filter SNR), and the decode. A
              linear chain gives every step the same gain.

Way A, the noise in the file: white Gaussian noise of the density that gives the step's SNR
(3 kHz, average reference, as channel.add_noise), band-limited to 150-5000 Hz. Outside the
modem's band (400-2600 Hz) it changes nothing for the receiver, and the file needs ~10 dB
less headroom, so the signal itself plays louder. Touching at 15 % the hardware's own SNR is
50-77 dB (run 31), far above the file's, so the file's SNR is the received one (the
speaker's response tilts it a little per tone: E69 shape).

Each step: 2 s noise, the text in noise, 2 s noise, 1 s silence (visible on the waterfall).

    & $py lab/experiments/e70_live_threshold.py make           (~1 min)
"""
import json
import sys
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "python"))
sys.path.insert(0, str(Path(__file__).resolve().parent))
from phonon import audio_io  # noqa: E402

FS = 48000
OUT = ROOT / "out" / "hwtest" / "run34"
NOISE_S, GAP_S = 2.0, 1.0
NOISE_BAND = (150, 5000)
# E69 live thresholds (texts): fsk16 -8.4, fsk64 -13.0, fsk256 -17.2 dB
LADDER = {
    "A1": ("fsk16", [-4, -6, -8, -10]),
    "A2": ("fsk64", [-8, -10, -12, -14]),
    "A3": ("fsk256", [-13, -15, -17, -19]),
}
PEAK = 0.6


def noise(n, n0, rng):
    """White noise of one-sided density n0, band-limited (the passband keeps n0)."""
    from scipy import signal as sps
    sos = sps.butter(8, NOISE_BAND, "bandpass", fs=FS, output="sos")
    return sps.sosfiltfilt(sos, rng.normal(0.0, np.sqrt(n0 * FS / 2), n))


def make():
    from e69_live_noise import signal
    from phonon import channel
    OUT.mkdir(parents=True, exist_ok=True)
    rng = np.random.default_rng(70)
    for name, (modem, snrs) in LADDER.items():
        parts, layout, t = [np.zeros(int(GAP_S * FS))], [], GAP_S
        for snr in snrs:
            for rep in "ab":
                text = f"E70 {modem} {snr} {rep}"
                x, _ = signal(text, "message.txt", modem)
                n0 = channel.active_power(x) / (10 ** (snr / 10) * channel.NOISE_REF_BW_HZ)
                pad = int(NOISE_S * FS)
                z = np.concatenate([np.zeros(pad), x, np.zeros(pad)])
                z = z + noise(len(z), n0, rng)
                layout.append({"modem": modem, "snr": snr, "text": text, "t": t + NOISE_S, "s": len(x) / FS})
                parts += [z, np.zeros(int(GAP_S * FS))]
                t += len(z) / FS + GAP_S
        x = np.concatenate(parts)
        g = PEAK / np.abs(x).max()
        audio_io.write_wav(str(OUT / f"{name}.wav"), x * g, FS)
        (OUT / f"{name}.json").write_text(json.dumps({"gain": g, "parts": layout}, indent=1))
        print(f"{name} {modem}: {len(x) / FS:.0f} s, signal at {20 * np.log10(g):+.1f} dB of its full level")
        for p in layout:
            print(f"   {p['t']:6.1f} s  {p['text']:20s} {p['s']:5.1f} s")


LOW_PEAK = 0.025


def make_bfar(adj_db=0.0):
    """Way B at a distance: one gain for all three files (one phone position), the one
    that puts the quietest step of all (fsk256 -19) at LOW_PEAK; + adj_db after a
    calibration play. The other files' quietest steps then peak a little higher."""
    global REF_SNR
    REF_SNR = 8
    from e69_live_noise import signal
    extra = []
    for a_name, (modem, snrs) in LADDER.items():
        x, _ = signal(f"E70B {modem} {min(snrs)} a", "message.txt", modem)
        low = np.abs(x).max() * 10 ** (-(CAL[modem] - min(snrs)) / 20)
        extra.append(20 * np.log10(LOW_PEAK / low))
    e = max(extra) + adj_db
    print(f"all files {e:+.1f} dB re touching: the distance must take that off")
    make_b(e, False, "_far")


# run 32, touching, 15 %: SNR (3 kHz) of a text at the file's full level (peak 0.5)
CAL = {"fsk16": 48.4, "fsk64": 49.3, "fsk256": 47.5}
REF_SNR = 20


def make_b(extra_db=0.0, dither=False, suffix="", only=None):
    """The signal alone, each step scaled down from full level by CAL - SNR dB; 16-bit
    still has ~50 dB of quantisation SNR below the microphone's noise at -19 dB."""
    from e69_live_noise import signal
    for a_name, (modem, snrs) in LADDER.items():
        if only and a_name != only:
            continue
        name = "B" + a_name[1:] + suffix
        parts, layout, t = [np.zeros(int(GAP_S * FS))], [], GAP_S
        for snr in [REF_SNR] + [v for v in snrs for _ in "ab"] + [REF_SNR]:
            rep = "r" if snr == REF_SNR else "ab"[sum(p["snr"] == snr for p in layout)]
            text = f"E70B {modem} {snr} {rep}"
            x, _ = signal(text, "message.txt", modem)
            x = x * 10 ** ((extra_db - (CAL[modem] - snr)) / 20)
            layout.append({"modem": modem, "snr": snr, "text": text, "t": t, "s": len(x) / FS})
            parts += [x, np.zeros(int(2 * GAP_S * FS))]
            t += len(x) / FS + 2 * GAP_S
        x = np.concatenate(parts)
        if dither:      # TPDF: the difference of two uniforms, +-1 LSB of write_wav's 32767
            r = np.random.default_rng(71)
            x = x + (r.random(len(x)) - r.random(len(x))) / 32767
        audio_io.write_wav(str(OUT / f"{name}.wav"), x, FS)
        (OUT / f"{name}.json").write_text(json.dumps({"gain": 10 ** (extra_db / 20), "parts": layout}, indent=1))
        print(f"{name} {modem}: {len(x) / FS:.0f} s, peak {np.abs(x).max():.4f}")
        for p in layout:
            print(f"   {p['t']:6.1f} s  {p['text']:22s} {p['s']:5.1f} s")


def play(name):
    import sounddevice as sd
    from scipy.io import wavfile
    _, x = wavfile.read(str(OUT / f"{name}.wav"))
    x = x.astype(np.float32) / 32768
    dev = [i for i, d in enumerate(sd.query_devices()) if d["name"].startswith("Speakers (Realtek")
           and sd.query_hostapis(d["hostapi"])["name"] == "MME" and d["max_output_channels"] >= 2][0]
    if x.ndim == 2:                                        # way C: left signal, right noise
        st = x
    else:
        st = np.zeros((len(x), 2), np.float32)
        st[:, 0] = x                                       # left only (run 5: two speakers = a comb)
    sd.play(st, FS, device=dev)
    sd.wait()


# run 34 (2026-12-19), touching, 15 %
REC_A = {"fan": {"A1": "live_20261219_153934", "A2": "live_20261219_154246", "A3": "live_20261219_154601"},
         "no fan": {"A1": "live_20261219_160436", "A2": "live_20261219_160552", "A3": "live_20261219_160731"}}
# (file, recording, how it was played)
REC_B = [("B1", "live_20261219_161056", "15 %, touching"),
         ("B2", "live_20261219_161238", "15 %, touching"),
         ("B1", "live_20261219_162610", "100 %, touching (calibration)"),
         ("B1_100", "live_20261219_163608", "100 %, touching, dithered"),
         ("B1_far", "live_20261219_164637", "15 %, ~30 cm (calibration)")]


def load(name, rec):
    x = np.asarray(audio_io.read_wav(str(OUT / f"{name}.wav"))[0], float)
    y = np.asarray(audio_io.read_wav(str(OUT / f"{rec}.wav"))[0], float)
    layout = json.loads((OUT / f"{name}.json").read_text())["parts"]
    return x, y, layout


def lag_of(x, y, p):
    """The recording's lag from a 1 s piece of one part (the clock is taken as +12 ppm,
    measured on every recording of runs 31-34: way B's two references are the same text,
    so two pieces cannot give it)."""
    from scipy import signal as sps
    s = int((p["t"] + 0.2) * FS)
    # the first 25 s past it only: the app starts recording ~10 s before the play, and
    # the last reference (the same text) must not be found instead
    c = np.abs(sps.fftconvolve(y[:s + 25 * FS], x[s:s + FS][::-1], "valid"))
    return int(np.argmax(c)) - s


def cutter(x, y, layout):
    lag, ppm = lag_of(x, y, layout[0]), 12e-6

    def cut(t0, t1, z=y):
        a = int(t0 * FS)
        ra = int(round(a + lag + a * ppm))
        return z[max(ra, 0):max(ra, 0) + int((t1 - t0) * FS)]
    return cut


def run():
    from e69_live_noise import decodes
    from scipy import signal as sps
    for label, recs in REC_A.items():
        for name, rec in recs.items():
            x, y, layout = load(name, rec)
            cut = cutter(x, y, layout)
            res = [f"{p['snr']}{p['text'][-1]}{'+' if decodes(cut(p['t'] - NOISE_S, p['t'] + p['s'] + NOISE_S)) else '-'}"
                   for p in layout]
            sil = np.concatenate([cut(p["t"] + p["s"] + NOISE_S + 0.1, p["t"] + p["s"] + NOISE_S + 0.9) for p in layout])
            f, P = sps.welch(sil, FS, nperseg=8192)
            db = 10 * np.log10(P + 1e-20)
            ex = db - sps.medfilt(db, 61)
            lines = [f"{f[i]:.0f}(+{ex[i]:.0f})" for i in range(2, len(ex) - 2)
                     if ex[i] > 8 and ex[i] == ex[i - 2:i + 3].max() and 150 < f[i] < 6000]
            print(f"{label:6s} {name} {rec}: " + " ".join(res))
            print(f"          lines in the silences: {' '.join(lines)}")


def level():
    from e69_live_noise import decodes
    from scipy import signal as sps
    for name, rec, how in REC_B:
        x, y, layout = load(name, rec)
        lag = lag_of(x, y, layout[0])
        out = []
        for p in layout:
            a, b = int(p["t"] * FS), int((p["t"] + p["s"]) * FS)
            ra = int(round(a + lag + a * 12e-6))
            seg, w = x[a:b], y[max(ra - 2400, 0):ra + (b - a) + 2400]
            if len(w) < b - a + 4800:
                out.append(f"{p['snr']}{p['text'][-1]}: (not recorded)")
                continue
            g = np.abs(sps.fftconvolve(w, seg[::-1], "valid")).max() / np.dot(seg, seg)
            ok = decodes(y[max(ra - FS, 0):ra + (b - a) + FS])
            out.append(f"{p['snr']}{p['text'][-1]}:{20 * np.log10(g):.1f}{'+' if ok else '-'}")
        print(f"{name} {rec} ({how}): step:gain dB, decoded")
        print("   " + " ".join(out))


# way C: (modem, noise, the offline threshold E69 `mix`, dB) -> a ladder c+3 .. c-6
C_SET = [("fsk64", "white", -12), ("fsk64", "speech", -5), ("fsk64", "cafeteria", -7),
         ("fsk64", "kitchen", -3), ("fsk64", "fan", 0), ("fsk64", "tone1", 1),
         ("fsk16", "white", -8), ("fsk16", "speech", -4), ("fsk16", "tone1", -1),
         ("fsk256", "white", -17), ("fsk256", "speech", -8), ("fsk256", "tone1", 1)]
C_CODE = {"white": "wh", "speech": "sp", "cafeteria": "ca", "kitchen": "ki", "fan": "fa", "tone1": "t1"}
C_PEAK = 0.6


def c_noise(kind, n, n0_band, band, rng):
    """One E69 noise, its in-band power that of white noise of density n0_band, then
    band-limited to NOISE_BAND (outside the modem's band it changes nothing)."""
    from e69_live_noise import noise_cut
    from scipy import signal as sps
    x = noise_cut(kind, n, rng, band) * np.sqrt(n0_band * (band[1] - band[0]))
    sos = sps.butter(8, NOISE_BAND, "bandpass", fs=FS, output="sos")
    return sps.sosfiltfilt(sos, x)


def write_stereo(path, left, right):
    from scipy.io import wavfile
    st = np.stack([left, right], 1)
    wavfile.write(str(path), FS, np.round(np.clip(st, -1, 1) * 32767).astype(np.int16))


def c_file(name, modem, kind, snrs, adj_db, rng):
    """Left: the clean text, then the texts; right: silence under the clean text, then per
    step 2 s of noise alone, the text in noise, 1 s more. One gain for the whole file,
    set by its loudest noise (peak <= C_PEAK)."""
    from e69_live_noise import signal, band_of
    from phonon import channel
    band = band_of(modem)
    lefts, rights, layout, t = [np.zeros(FS)], [np.zeros(FS)], [], 1.0
    x, _ = signal(f"C {modem} ref", "message.txt", modem)
    ps = channel.active_power(x)
    layout.append({"modem": modem, "noise": None, "snr": None, "text": f"C {modem} ref", "t": t, "s": len(x) / FS})
    lefts += [x, np.zeros(FS)]
    rights += [np.zeros(len(x) + FS)]
    t += len(x) / FS + 1
    for snr in snrs:
        for rep in "ab":
            text = f"C {modem} {C_CODE[kind]}{snr}{rep}"
            x, _ = signal(text, "message.txt", modem)
            pre, post = int(NOISE_S * FS), FS
            # the right speaker reaches the phone adj_db louder than the left: send it less
            n0 = ps / (10 ** (snr / 10) * channel.NOISE_REF_BW_HZ) * 10 ** (-adj_db / 10)
            r = c_noise(kind, pre + len(x) + post, n0, band, rng)
            layout.append({"modem": modem, "noise": kind, "snr": snr, "text": text,
                           "t": t + NOISE_S, "s": len(x) / FS})
            lefts += [np.zeros(pre), x, np.zeros(post)]
            rights += [r]
            t += (pre + len(x) + post) / FS
    L, R = np.concatenate(lefts), np.concatenate(rights)
    g = C_PEAK / max(np.abs(R).max(), 1e-9)
    g = min(g, C_PEAK / np.abs(L).max())
    write_stereo(OUT / f"{name}.wav", L * g, R * g)
    (OUT / f"{name}.json").write_text(json.dumps({"gain": g, "adj_db": adj_db, "parts": layout}, indent=1))
    return len(L) / FS, g * np.abs(L).max()


def make_c(adj_db=None):
    rng = np.random.default_rng(72)
    if adj_db is None:
        # C0: clean fsk64 text; white noise alone meant at SNR 0 (5 s); a text in it
        n, s = c_file("C0", "fsk64", "white", [0], 0.0, rng)
        print(f"C0: {n:.0f} s, signal peak {s:.3f}: play it, then `make_c ADJ_DB` from `cal`")
        return
    for modem, kind, c in C_SET:
        name = f"C_{modem}_{kind}"
        n, s = c_file(name, modem, kind, [c + 3, c, c - 3, c - 6], adj_db, rng)
        print(f"{name}: {n:5.0f} s, signal peak {s:.3f}")


def c_measure(name, rec, y=None):
    """Per part of a way-C file: the SNR from the recording and the decode. The signal's
    power by correlation with its own text (the quiet signal is lost in the room's floor
    for a power measurement: run 34, the clean text only ~0 dB above it), the noise's
    from the 2 s of noise alone before each text (the room's sounds included)."""
    from e69_live_noise import decodes, band_of
    from phonon import channel
    from scipy import signal as sps
    from scipy.io import wavfile
    if y is None:
        _, y, layout = load(name, rec)
    else:
        layout = json.loads((OUT / f"{name}.json").read_text())["parts"]
    x = wavfile.read(str(OUT / f"{name}.wav"))[1][:, 0].astype(float) / 32768   # the signal
    lag = lag_of(x, y, layout[0])
    lo, hi = band_of(layout[0]["modem"])
    yb = sps.sosfiltfilt(sps.butter(4, (lo, hi), "bandpass", fs=FS, output="sos"), y)

    def at(t0, t1, z):
        a = int(t0 * FS)
        ra = int(round(a + lag + a * 12e-6))
        return z[ra:ra + int((t1 - t0) * FS)]
    out = []
    for p in layout:
        a, b = int(p["t"] * FS), int((p["t"] + p["s"]) * FS)
        seg, w = x[a:b], at(p["t"] - 0.05, p["t"] + p["s"] + 0.05, y)
        g = np.abs(sps.fftconvolve(w, seg[::-1], "valid")).max() / np.dot(seg, seg)
        ps = g ** 2 * channel.active_power(seg)
        quiet = (p["t"] + p["s"] + 0.2, p["t"] + p["s"] + 0.9) if p["noise"] is None else (p["t"] - NOISE_S + 0.2, p["t"] - 0.1)
        pn = np.mean(at(*quiet, yb) ** 2)
        snr = 10 * np.log10(ps / (pn / (hi - lo) * 3000))
        ok = decodes(at(p["t"] - min(NOISE_S, 1.0), p["t"] + p["s"] + 1, y))
        out.append((p, snr, ok))
    return out


# way C at ~55 %: (file, recording, where the play starts in it in s; None: alone in it).
# The first fsk64 white file (`_v1`, at 15 %, calibration -0.4 dB) is kept for its
# recording. 181917 holds five files played in a row (the PC's log; the recording runs ~2 s
# behind it: each is cut from 1 s before its logged start).
REC_C = [("C_fsk64_white_v1", "live_20261219_172415", None),
         ("C_fsk64_white", "live_20261219_173652", None),
         ("C_fsk64_speech", "live_20261219_174542", None),
         ("C_fsk64_cafeteria", "live_20261219_174846", None),
         ("C_fsk64_kitchen", "live_20261219_175221", None),
         ("C_fsk64_fan", "live_20261219_175536", None),
         ("C_fsk64_tone1", "live_20261219_180133", None),
         ("C_fsk16_white", "live_20261219_181115", None),
         ("C_fsk16_speech", "live_20261219_181917", 39.9),
         ("C_fsk16_tone1", "live_20261219_181917", 88.3),
         ("C_fsk256_white", "live_20261219_181917", 136.2),
         ("C_fsk256_speech", "live_20261219_181917", 287.0),
         ("C_fsk256_tone1", "live_20261219_181917", 437.8)]


def c_all():
    for name, rec, start in REC_C:
        y = None
        if start is not None:
            y = np.asarray(audio_io.read_wav(str(OUT / f"{rec}.wav"))[0], float)
            dur = max(p["t"] + p["s"] for p in json.loads((OUT / f"{name}.json").read_text())["parts"])
            y = y[int((start - 1) * FS):int((start + dur + 15) * FS)]
        print(f"{name} ({rec}{'' if start is None else f' at {start:.0f} s'})")
        c_show(name, rec, y)


def c_show(name, rec, y=None):
    out = c_measure(name, rec, y)
    for p, snr, ok in out:
        meant = "ref" if p["snr"] is None else f"{p['snr']:+d}"
        print(f"   {p['text']:18s} meant {meant:>4s}  measured {snr:+6.1f}  {'decoded' if ok else '-'}")
    return out


def cal(rec):
    out = c_show("C0", rec)[1:]
    adj = np.mean([p["snr"] - snr for p, snr, _ in out])
    print(f"ADJ_DB = {adj:+.1f}  (make_c {adj:.1f})")


if __name__ == "__main__":
    if sys.argv[1] == "make":
        make()
    elif sys.argv[1] == "make_b":
        make_b()
    elif sys.argv[1] == "make_bfar":
        make_bfar(float(sys.argv[2]) if len(sys.argv) > 2 else 0.0)
    elif sys.argv[1] == "make_b100":
        make_b(-29.5, True, "_100")
    elif sys.argv[1] == "play":
        play(sys.argv[2])
    elif sys.argv[1] == "run":
        run()
    elif sys.argv[1] == "make_c":
        make_c(float(sys.argv[2]) if len(sys.argv) > 2 else None)
    elif sys.argv[1] == "cal":
        cal(sys.argv[2])
    elif sys.argv[1] == "c_all":
        c_all()
    elif sys.argv[1] == "c_show":
        c_show(sys.argv[2], sys.argv[3])
    elif sys.argv[1] == "level":
        level()
