"""E69: the M-FSK modems' noise threshold on real hardware: recorded touching the speaker
(no room: E68), noise added afterwards in software.

The simulator's thresholds (E63 / E66) have noise and Doppler, no real speaker, microphone or
clocks. A recording touching the laptop's speaker at low volume is a near-ideal channel with
all of those real (SNR 50-77 dB, nothing outside 8 ms: run 31); white noise or recorded
sounds added to it at a known SNR, many seeds a point, give the threshold on real hardware.
Equal to the simulator's within ~1 dB: the live losses are the room's (E68); more: the
hardware adds something.

  make        the two signals into out/hwtest/run32/: A = the audible M-FSK modems and
              narrow-bpsk (reference), B = the ultra M-FSK modems; per modem a short text and
              a file of several long blocks, 2 s apart; a JSON of the parts.
  play A|B    plays one on "Speakers (Realtek)" MME, left only (by hand, in a live test).
  run         per part the 90 % threshold of the sent signal + noise ("sent": no hardware)
              and of the recording + the same noise ("live"); a coarse 3 dB / 4-seed search,
              then 1 dB / 12 seeds around it; out/hwtest/run32/e69_noise.json (~20 min,
              all cores).
  shape       the sent fsk64 / fsk256 texts shaped by the recording's response (its tones'
              unequal levels), the same thresholds: does that explain live < sent? (~5 min)
  radio       set A's texts through the simulator's radio models (fm, ssb, hf_moderate,
              hf_poor), sent vs live (the recording scaled to the sent level); ~15 min

SNR as everywhere in the project: in 3 kHz, average reference (constant-envelope FSK: peak =
average + 3 dB).

    & $py lab/experiments/e69_live_noise.py make            (~1 min)
"""
import json
import sys
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "python"))
from phonon import audio_io  # noqa: E402

FS = 48000
OUT = ROOT / "out" / "hwtest" / "run32"
GAP_S = 2.0
# (modem, the file's longest airtime in s): the file is the longest text that fits
SETS = {
    "A": [("fsk16", 25), ("fsk64", 45), ("fsk256", 60), ("narrow-bpsk", 25)],
    "B": [("ultra-fsk16", 25), ("ultra-fsk64", 45), ("ultra-fsk256", 60)],
}
SHORT = "CQ E69 live noise"         # 17 B: still one short block (22 B is not)
_W = ("radio sound room door wall window phone signal tone echo clock quiet table chair light green "
      "river stone north south morning evening seven twelve forty paper music voice cable field").split()
_r = np.random.default_rng(69)
LONG = "E69 file. " + " ".join(_W[i] + (str(_r.integers(100)) if _r.random() < .3 else "")
                               for i in _r.integers(0, len(_W), 2000))


def signal(text, name, modem):
    from phonon import app
    app.set_file(text.encode(), name, modem, text=True)
    air = app.build(modem)["airtime"]
    x = np.concatenate([np.frombuffer(p, "<i2") for p in app.signal_pieces()]).astype(float) / 32768
    return x, air


def make():
    OUT.mkdir(parents=True, exist_ok=True)
    for set_name, modems in SETS.items():
        parts, layout, t = [np.zeros(int(GAP_S * FS))], [], GAP_S
        for modem, max_s in modems:
            # "message.txt" is the app's typed text (one short block); another name, a file
            x, air = signal(SHORT, "message.txt", modem)
            layout.append({"modem": modem, "kind": "text", "bytes": len(SHORT), "t": t, "s": len(x) / FS})
            parts += [x, np.zeros(int(GAP_S * FS))]
            t += len(x) / FS + GAP_S
            from phonon import app
            lo, hi = 30, len(LONG)
            while lo < hi:                                # the longest text that fits in max_s
                mid = (lo + hi + 1) // 2
                app.set_file(LONG[:mid].encode(), "e69.txt", modem, text=True)
                lo, hi = (mid, hi) if app.build(modem)["airtime"] <= max_s else (lo, mid - 1)
            x, air = signal(LONG[:lo], "e69.txt", modem)
            layout.append({"modem": modem, "kind": "file", "bytes": lo, "t": t, "s": len(x) / FS})
            parts += [x, np.zeros(int(GAP_S * FS))]
            t += len(x) / FS + GAP_S
        x = np.concatenate(parts)
        audio_io.write_wav(str(OUT / f"{set_name}.wav"), x, FS)
        (OUT / f"{set_name}.json").write_text(json.dumps(layout, indent=1))
        print(f"{set_name}: {len(x) / FS:.1f} s, peak {np.abs(x).max():.2f}")
        for p in layout:
            print(f"   {p['t']:6.1f} s  {p['modem']:13s} {p['kind']:4s} {p['bytes']:4d} B  {p['s']:5.1f} s")


def play(name):
    import sounddevice as sd
    x = np.asarray(audio_io.read_wav(str(OUT / f"{name}.wav"))[0], np.float32)
    dev = [i for i, d in enumerate(sd.query_devices()) if d["name"].startswith("Speakers (Realtek")
           and sd.query_hostapis(d["hostapi"])["name"] == "MME" and d["max_output_channels"] >= 2][0]
    st = np.zeros((len(x), 2), np.float32)
    st[:, 0] = x                                           # left only (run 5: two speakers = a comb)
    print(f"playing {name}.wav ({len(x) / FS:.1f} s), left", flush=True)
    sd.play(st, FS, device=dev)
    sd.wait()


# ------------------------------------------------------------------ the noise runs

REC = {"A": "live_20261219_014227", "B": "live_20261219_014626"}   # run 32, touching, 15 %
SEEDS = 12
PAD_S = 1.5          # noise before and after: the receiver must find the signal in it too


def band_of(modem):
    lo, hi = (400, 2600) if not modem.startswith("ultra") else (17000, 20000)
    return lo, hi


def align(x, y, layout):
    """Lag (samples) and clock (ppm) of the recording y against the sent x, from 1-s pieces
    of the first and the last part (1 s stays coherent on an ultrasonic path)."""
    from scipy import signal as sps
    found = []
    for p in (layout[0], layout[-1]):
        s = int((p["t"] + 0.2) * FS)
        piece = x[s:s + FS]
        c = np.abs(sps.fftconvolve(y, piece[::-1], "valid"))
        found.append((s, int(np.argmax(c)) - s))
    (s0, l0), (s1, l1) = found
    return l0, (l1 - l0) / (s1 - s0)


def segments(name):
    """Per part: (modem, kind, the sent cut, the recorded cut, the recorded in-band power)."""
    from scipy import signal as sps
    layout = json.loads((OUT / f"{name}.json").read_text())
    x = np.asarray(audio_io.read_wav(str(OUT / f"{name}.wav"))[0], float)
    y = np.asarray(audio_io.read_wav(str(OUT / f"{REC[name]}.wav"))[0], float)
    lag, ppm = align(x, y, layout)
    out = []
    for p in layout:
        a, b = int((p["t"] - PAD_S) * FS), int((p["t"] + p["s"] + PAD_S) * FS)
        ra = int(round(a + lag + a * ppm))
        xs, ys = x[a:b], y[ra:ra + (b - a)]
        sos = sps.butter(4, band_of(p["modem"]), "bandpass", fs=FS, output="sos")
        on = slice(int(PAD_S * FS), int((PAD_S + p["s"]) * FS))
        px = np.mean(sps.sosfiltfilt(sos, xs)[on] ** 2)
        py = np.mean(sps.sosfiltfilt(sos, ys)[on] ** 2)
        out.append((p["modem"], p["kind"], xs, ys, px, py))
    return out, ppm


def decodes(z):
    """The core's streaming receiver, as the app: True when the object (the file) is done."""
    import phonon_core as pc
    pcm = (np.clip(z, -1, 1) * 32767).astype("<i2")
    h = pc.rx_new()
    try:
        ev = []
        for i in range(0, len(pcm), 4800):
            ev += pc.rx_feed(h, pcm[i:i + 4800].tobytes())
        ev += pc.rx_flush(h)
    finally:
        pc.rx_free(h)
    return any(k == "object" for k, _ in ev)


_CACHE = {}


def trial(args):
    """One decode; the worker cuts the recordings once (passing 40 s arrays to each job
    would cost more than the decode)."""
    name, part, label, snr, seed = args
    from phonon import channel
    if name not in _CACHE:
        _CACHE[name] = segments(name)[0]
    _, _, xs, ys, px, py = _CACHE[name][part]
    sig, power = (xs, px) if label == "sent" else (ys, py)
    return decodes(channel.add_noise(sig, snr, FS, np.random.default_rng(seed), signal_power=power))


def threshold(snrs, ok, target=0.9):
    """The lowest SNR from which every point passes target, interpolated (+-0.5 dB)."""
    i = len(snrs) - 1
    while i >= 0 and ok[i] >= target:
        i -= 1
    if i == len(snrs) - 1:
        return None
    if i < 0:
        return float(snrs[0])
    f = (target - ok[i]) / (ok[i + 1] - ok[i])
    return float(snrs[i] + f * (snrs[i + 1] - snrs[i]))


def run():
    from multiprocessing import Pool
    rows = []
    with Pool() as pool:
        for name in REC:
            segs, ppm = segments(name)
            print(f"== {name} ({REC[name]}): clock {ppm * 1e6:+.0f} ppm")
            for part, (modem, kind, *_) in enumerate(segs):
                res = {}
                for label in ("sent", "live"):
                    # coarse (3 dB, 4 seeds) to find it, then fine (1 dB, SEEDS) around it
                    coarse = np.arange(-24, 5, 3.0)
                    jobs = [(name, part, label, v, 7000 * k + int(v * 10) + 300000) for v in coarse for k in range(4)]
                    okc = np.array(pool.map(trial, jobs)).reshape(len(coarse), 4).mean(1)
                    c = threshold(coarse, okc, 0.75)
                    c = 4.0 if c is None else np.round(c)
                    fine = np.arange(max(-26, c - 4), min(8, c + 4) + 1, 1.0)
                    jobs = [(name, part, label, v, 1000 * k + int(v * 10) + 100000) for v in fine for k in range(SEEDS)]
                    ok = np.array(pool.map(trial, jobs)).reshape(len(fine), SEEDS).mean(1)
                    res[label] = (threshold(fine, ok), dict(zip(fine.tolist(), ok.tolist())))
                ts, tl = res["sent"][0], res["live"][0]
                d = f"{tl - ts:+5.1f}" if ts is not None and tl is not None else "  n/a"
                print(f"   {modem:13s} {kind:4s} threshold (90 %): sent {ts}  live {tl}  live - sent {d} dB", flush=True)
                rows.append({"modem": modem, "kind": kind, "sent": ts, "live": tl,
                             "ok_sent": res["sent"][1], "ok_live": res["live"][1]})
                (OUT / "e69_noise.json").write_text(json.dumps(rows, indent=1))


RADIO = ["fm", "ssb", "hf_moderate", "hf_poor"]


def radio_trial(args):
    """One decode through a simulator radio model (channel.simulate, its own noise at snr).
    The recording is scaled to the sent signal's in-band power first: fm's limiter and
    emphasis act on the absolute level, which the 15 % volume lowered by ~23 dB."""
    name, part, label, model, snr, seed = args
    from phonon import channel
    if name not in _CACHE:
        _CACHE[name] = segments(name)[0]
    _, _, xs, ys, px, py = _CACHE[name][part]
    sig = xs if label == "sent" else ys * np.sqrt(px / py)
    z = channel.simulate(sig, channel.MODELS[model], FS, snr_db=snr, rng=np.random.default_rng(seed))
    return decodes(z)


def radio():
    """Set A's texts (the radio's usual message) through the radio models, sent vs live."""
    from multiprocessing import Pool
    rows = []
    with Pool() as pool:
        segs, _ = segments("A")
        for part, (modem, kind, *_) in enumerate(segs):
            if kind != "text":
                continue
            for model in RADIO:
                th = {}
                for label in ("sent", "live"):
                    coarse = np.arange(-24, 9, 3.0)
                    jobs = [("A", part, label, model, v, 7000 * k + int(v * 10) + 300000) for v in coarse for k in range(4)]
                    okc = np.array(pool.map(radio_trial, jobs)).reshape(len(coarse), 4).mean(1)
                    c = threshold(coarse, okc, 0.75)
                    c = 8.0 if c is None else np.round(c)
                    fine = np.arange(max(-26, c - 4), min(12, c + 4) + 1, 1.0)
                    jobs = [("A", part, label, model, v, 1000 * k + int(v * 10) + 100000) for v in fine for k in range(SEEDS)]
                    ok = np.array(pool.map(radio_trial, jobs)).reshape(len(fine), SEEDS).mean(1)
                    th[label] = threshold(fine, ok)
                d = f"{th['live'] - th['sent']:+5.1f}" if None not in th.values() else "  n/a"
                print(f"   {modem:12s} {model:12s} sent {th['sent']}  live {th['live']}  live - sent {d} dB", flush=True)
                rows.append({"modem": modem, "model": model, **th})
                (OUT / "e69_radio.json").write_text(json.dumps(rows, indent=1))


_SHAPED = {}


def shaped(part):
    """Set A's part, the sent signal filtered by the recording's in-band response (welch
    ratio, live / sent): the hardware's tone levels without its clock or anything else."""
    from scipy import signal as sps
    _, _, xs, ys, _, _ = segments("A")[0][part]
    n0, n1 = int(PAD_S * FS), len(xs) - int(PAD_S * FS)
    f, Px = sps.welch(xs[n0:n1], FS, nperseg=2048)
    _, Py = sps.welch(ys[n0:n1], FS, nperseg=2048)
    g = np.sqrt(Py / np.maximum(Px, 1e-20))
    inside = (f > 450) & (f < 2550)
    g[~inside] = np.median(g[inside])
    z = np.fft.irfft(np.fft.rfft(xs) * np.interp(np.fft.rfftfreq(len(xs), 1 / FS), f, g), len(xs))
    sos = sps.butter(4, band_of("fsk64"), "bandpass", fs=FS, output="sos")
    return z, np.mean(sps.sosfiltfilt(sos, z)[n0:n1] ** 2)


def shaped_trial(args):
    part, snr, seed = args
    from phonon import channel
    if part not in _SHAPED:
        _SHAPED[part] = shaped(part)
    z, pz = _SHAPED[part]
    return decodes(channel.add_noise(z, snr, FS, np.random.default_rng(seed), signal_power=pz))


def shape():
    from multiprocessing import Pool
    with Pool() as pool:
        for part, lo in ((2, -15.0), (4, -20.0)):       # fsk64 text, fsk256 text
            snrs = np.arange(lo, lo + 7, 1.0)
            jobs = [(part, v, 1000 * k + int(v * 10) + 100000) for v in snrs for k in range(SEEDS)]
            ok = np.array(pool.map(shaped_trial, jobs)).reshape(len(snrs), SEEDS).mean(1)
            print(f"   part {part}: shaped sent threshold {threshold(snrs, ok)} dB "
                  + " ".join(f"{v:.0f}:{o:.2f}" for v, o in zip(snrs, ok)))


if __name__ == "__main__":
    if sys.argv[1] == "make":
        make()
    elif sys.argv[1] == "play":
        play(sys.argv[2])
    elif sys.argv[1] == "run":
        run()
    elif sys.argv[1] == "shape":
        shape()
    elif sys.argv[1] == "radio":
        radio()
