"""E68: what limits M-FSK in a real room: noise, the room's echo, or bursts (speech)?

Live M-FSK failed where the simulator says it should pass by ~10 dB (E67 follow-up,
2026-12-18): an fsk16 file at ~19 dB per symbol lost blocks with speech in the room, an
ultra-fsk64 file three rooms away lost 8 of 28 blocks. This script measures the channel
instead of guessing it. Three parts, all on audio that exists already:

  ir     run 30's measured impulse responses (one room, 5 cm .. 1 m): each mode's own
         echo, no noise: random symbols through the IR, then per symbol the power left
         in the PREVIOUS symbol's tone bin relative to the own tone (ISI), and the share
         of symbols whose own tone beats the strongest other one by 6 dB.
  live   the decoded blocks of live recordings (the core finds them; their Costas arrays
         are known exactly, and inside an array no tone repeats): per array the power of
         each Costas tone's bin in the next 1..6 symbols relative to its own symbol, i.e.
         how the room's echo decays in units of the mode's symbol, on the real path; the
         Costas tones' gain spread (the room's frequency selectivity); and in the data
         symbols what the strongest OTHER bin is: the previous symbol's tone (echo) or
         anywhere else (noise / speech), and how often a symbol's own noise is a burst
         (> 6 dB over the block's median noise).
  all    both.

Run 31 (HARDWARE_TESTS; 2026-12-18 / 19: three rooms away, touching, one room at 2-3 m):

  make31       writes run 31's signals into out/hwtest/run31/: the 4 ultra modems with a
               seeded text of several blocks (the longest that fits in 80 s), and the 3
               path probes (tones 0.3 s on / 0.7 s off, exponential sweeps 3 s + 1 s gap,
               peak 0.5) with a JSON of their layout.
  play N       plays out/hwtest/run31/N_*.wav on "Speakers (Realtek)" MME, left only
               (by hand, in a live test).
  path REC P   one probe recording: tone levels, SNR and decay; the Farina IR averaged over
               the sweeps, its energy by band and delay.
  genie TX REC M   one modem recording with the sent tones known: per symbol, the errors,
               the share of them that are an echo of the last 3 symbols, own tone over the
               previous one and over the noise.
  run31        all of run 31's recordings, both analyses (~3 min).
  guard        per place and band, what a guard interval of 8 .. 150 ms leaves outside
               (the IRs of run31; after it).
  rescue       the failed three-room ultra-fsk16 and the passed ultra-fsk64 decoded offline
               per block: the core's metric, echo subtraction with the sent tones known, an
               ideal echo canceller (bound), and collecting the echo's energy (rake) (~4 min).

The bins: one FFT of the symbol's 2 M samples at 4 kHz, as the core's receiver
(mfsk.rs); tone s at FC + (s - M / 2) * 2000 / M, ultra variants 17 kHz higher. The frame
as PROTOCOL 19.3 / 19.5: array i at symbol i * 7 + floor(N i / 4), N data symbols.

    & $py lab/experiments/e68_room_channel.py all          (~3 min)
    & $py lab/experiments/e68_room_channel.py run31        (~3 min)
"""
import json
import sys
from pathlib import Path

import numpy as np
from scipy import signal as sps

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "python"))
from phonon import audio_io  # noqa: E402
import phonon_core as pc  # noqa: E402

FS, FS4, B, FC = 48000, 4000, 2000.0, 1500.0
COSTAS = {"long": [[3, 1, 4, 0, 6, 5, 2], [2, 5, 6, 0, 4, 1, 3], [6, 4, 0, 1, 3, 2, 5], [1, 4, 5, 0, 2, 6, 3]],
          "short": [[0, 6, 4, 5, 2, 1, 3], [6, 3, 1, 2, 4, 0, 5], [4, 6, 3, 2, 0, 5, 1], [1, 5, 0, 2, 3, 6, 4]]}
BITS = {"long": 2040, "short": 576}
SF = {"fsk16": 4, "fsk64": 6, "fsk256": 8}
REC = ROOT / "out" / "live" / "phone" / "recordings"
# the live recordings of 2026-12-18 with M-FSK in them, and what the author said of them
LIVE = {
    "live_20261218_182702": "fsk16 file",
    "live_20261218_183125": "fsk256 text",
    "live_20261218_183443": "fsk256 one long block",
    "live_20261218_185721": "ultra-fsk64 file, three rooms, worst SNR, broadband interference",
    "live_20261218_202541": "fsk256 text",
    "live_20261218_202647": "fsk64 text",
    "live_20261218_210247": "fsk16 file, speech in the room",
    "live_20261218_210335": "fsk64 file",
}


def costas_tone(c, m):
    return (2 * c + 1) * m // 14


def array_starts(sf, kind):
    n = -(-BITS[kind] // sf)
    return [i * 7 + n * i // 4 for i in range(4)], n


def bins_of(m):
    """FFT bin (of 2 M at 4 kHz) of each tone 0..M."""
    return (np.arange(m) - m // 2) % (2 * m)


def powers(z, s0, nsym, m):
    """Tone powers (nsym x M) of nsym symbols from baseband sample s0."""
    L = 2 * m
    seg = z[s0:s0 + nsym * L]
    if len(seg) < nsym * L:
        return None
    return (np.abs(np.fft.fft(seg.reshape(nsym, L), axis=1)) ** 2)[:, bins_of(m)]


def baseband(x, fc):
    return sps.resample_poly(x * np.exp(-2j * np.pi * fc * np.arange(len(x)) / FS), 1, FS // FS4)


# ------------------------------------------------------------------ part 1: run 30's IRs

def modulate(sym, m):
    ns = 24 * m
    n = np.arange(ns)
    return np.concatenate([np.cos(2 * np.pi * (FC + (s - m / 2) * B / m) * n / FS) for s in sym])


def part_ir():
    print("== ir: run 30's impulse responses (one room, laptop speaker -> phone), no noise ==")
    print("   ISI = power in the previous symbol's tone bin / own tone (median, dB);"
          " clear = own tone > every other by 6 dB")
    rng = np.random.default_rng(68)
    print(f"   {'dist':>6s} | " + " | ".join(f"{k:>18s}" for k in SF))
    for d in ["05", "15", "30", "50", "100"]:
        h, fs = audio_io.read_wav(str(ROOT / f"out/hwtest/run30/probe_{d}cm_ir.wav"))
        h = np.asarray(h, float)
        h = h[max(0, np.argmax(np.abs(h)) - 48):]          # from 1 ms before the direct sound
        cells = []
        for name, sf in SF.items():
            m = 1 << sf
            sym = rng.integers(0, m, 400)
            y = sps.fftconvolve(modulate(sym, m), h)[:400 * 24 * m]
            P = powers(baseband(y, FC), 0, 400, m)[2:]         # (the first symbols have no past)
            s = sym[2:]
            own = P[np.arange(len(s)), s]
            prev = P[np.arange(len(s)), sym[1:-1]]
            ch = s != sym[1:-1]
            other = P.copy()
            other[np.arange(len(s)), s] = 0
            isi = np.median(10 * np.log10(prev[ch] / own[ch]))
            clear = np.mean(own > 4 * other.max(1))
            cells.append(f"ISI {isi:5.1f} clear {clear:4.0%}")
        print(f"   {d + ' cm':>6s} | " + " | ".join(f"{c:>18s}" for c in cells))


# ------------------------------------------------------------------ part 2: live recordings

def blocks_of(path):
    """The core's decoded blocks of a recording: (t, df, header) per block whose header was read."""
    x, fs = audio_io.read_wav(str(path))
    pcm = (np.clip(np.asarray(x, float), -1, 1) * 32767).astype("<i2")
    h = pc.rx_new()
    ev = []
    try:
        for i in range(0, len(pcm), 4800):
            ev += pc.rx_feed(h, pcm[i:i + 4800].tobytes())
        ev += pc.rx_flush(h)
    finally:
        pc.rx_free(h)
    out = []
    for k, j in ev:
        if k == "preamble":
            d = json.loads(j)
            if d.get("header"):
                out.append(d)
    return np.asarray(x, float), out


def refine(z, t0, m, starts, costas):
    """The baseband sample of the block start nearest t0 that maximises the Costas energy."""
    L = 2 * m
    best = (-1, 0)
    for d in range(-L // 2, L // 2 + 1, max(1, L // 32)):
        s0 = int(round(t0 * FS4)) + d
        e = 0.0
        for p0, pat in zip(starts, costas):
            P = powers(z, s0 + p0 * L, 7, m)
            if P is None:
                return None
            e += sum(P[k, costas_tone(c, m)] / P[k].sum() for k, c in enumerate(pat))
        if e > best[0]:
            best = (e, s0)
    return best[1]


def part_live():
    print("\n== live: decoded blocks of the 2026-12-18 recordings ==")
    print("   echo k = a Costas tone's bin k symbols after it, / its own symbol (median dB, k = 1 2 3 6);"
          "\n   spread = Costas tones' gain, max - min of 7 (median over arrays, dB);"
          "\n   2nd = of the data symbols' strongest OTHER bin: share that is the previous symbol's tone;"
          "\n   clear = own (strongest) tone > every other by 6 dB; burst = symbol noise > 6 dB over the block's")
    for name, what in LIVE.items():
        f = REC / f"{name}.wav"
        if not f.exists():
            print(f"   {name}: missing")
            continue
        x, blocks = blocks_of(f)
        print(f"-- {name}: {what}; {len(blocks)} blocks decoded")
        zs = {}
        rows = []
        for d in blocks:
            hdr = d["header"]
            mode = hdr.split(",")[0].strip()
            ultra = mode.startswith("ultra-")
            sf = SF[mode.removeprefix("ultra-")]
            m = 1 << sf
            kind = "short" if "short192" in hdr else "long"
            fc = FC + (17000 if ultra else 0) + d.get("df", 0.0)
            key = round(fc, 1)
            if key not in zs:
                zs[key] = baseband(x, fc)
            z = zs[key]
            starts, n = array_starts(sf, kind)
            costas = COSTAS[kind]
            s0 = refine(z, d["t"], m, starts, costas)
            if s0 is None:
                continue
            L = 2 * m
            echo = {k: [] for k in (1, 2, 3, 6)}
            spread = []
            for p0, pat in zip(starts, costas):
                P = powers(z, s0 + p0 * L, 7, m)
                tone = [costas_tone(c, m) for c in pat]
                own = np.array([P[k, tone[k]] for k in range(7)])
                spread.append(10 * np.log10(own.max() / own.min()))
                for j in range(7):
                    for k in echo:
                        if j + k < 7:
                            echo[k].append(10 * np.log10(P[j + k, tone[j]] / own[j]))
            # the data symbols (the strongest tone taken as sent: right for most of them, a
            # decoded block)
            Ptot = powers(z, s0, n + 28, m)
            data = np.ones(n + 28, bool)
            for p0 in starts:
                data[p0:p0 + 7] = False
            P = Ptot[data]
            a = P.argmax(1)
            Q = P.copy()
            Q[np.arange(len(a)), a] = 0
            b2 = Q.argmax(1)
            ch = a[1:] != a[:-1]
            is_prev = np.mean((b2[1:] == a[:-1])[ch])
            clear = np.mean(P.max(1) > 4 * Q.max(1))
            noise = np.median(np.sort(P, 1)[:, :-2], 1)
            burst = np.mean(noise > 4 * np.median(noise))
            esn0 = 10 * np.log10(np.median(P.max(1)) / np.median(noise))
            rows.append((d["t"], hdr.split(",")[0], kind, esn0, [np.median(echo[k]) for k in echo],
                         np.median(spread), is_prev, clear, burst))
        for t, mode, kind, esn0, e, sp, ip, cl, bu in rows:
            print(f"   t {t:6.1f} {mode:12s} {kind:5s} Es/N0 {esn0:5.1f} | echo " + " ".join(f"{v:5.1f}" for v in e)
                  + f" | spread {sp:4.1f} | 2nd=prev {ip:4.0%} | clear {cl:4.0%} | burst {bu:4.0%}")


# ------------------------------------------------------------------ part 3: run 31

R31 = ROOT / "out" / "hwtest" / "run31"
MODES31 = ["ultra-fsk16", "ultra-fsk64", "ultra-fsk256", "ultra-bpsk"]
# name: (f1, f2 of the sweeps, sweeps, tone step, lowest, highest tone, tone rows)
PROBES31 = {"5_path_probe": (7000, 23500, 6, 1000, 7000, 23000, 2),
            "6_ultra_sweeps": (16000, 23500, 20, 0, 0, 0, 0),
            "7_low_probe": (100, 7000, 4, 500, 500, 7000, 1)}
# place: {what: recording stamp} (the app's recordings, copied into out/hwtest/run31/)
REC31 = {
    "three rooms (70 %)": {"silence": "20261218_213942", "1": "20261218_214205", "2": "20261218_214656",
                           "3": "20261218_214935", "4": "20261218_215131", "5_path_probe": "20261218_220739",
                           "6_ultra_sweeps": "20261218_222350", "7_low_probe": "20261218_223538"},
    "touching (15 %)": {"5_path_probe": "20261219_000519", "6_ultra_sweeps": "20261219_000646",
                        "7_low_probe": "20261219_000840"},
    "one room, 2-3 m (70 %)": {"5_path_probe": "20261219_002005", "6_ultra_sweeps": "20261219_002133",
                               "7_low_probe": "20261219_002327", "1": "20261219_002451",
                               "2": "20261219_002803", "3": "20261219_002934", "4": "20261219_003034"},
}


def fade(x, ms):
    r = int(FS * ms / 1000)
    g = 0.5 - 0.5 * np.cos(np.pi * np.arange(r) / r)
    x[:r] *= g
    x[-r:] *= g[::-1]
    return x


def make_probe(name, f1, f2, nsw, tstep, tlo, thi, rows, amp=0.5, T=3.0):
    """3 s silence; the tones; the sweeps; 1 s silence. Writes NAME.wav / _sweep.npy / .json."""
    parts, t = [np.zeros(3 * FS)], 3.0
    lay = {"silence": [0.0, 3.0], "tones": [], "sweeps": []}
    for _ in range(rows):
        for f in range(tlo, thi + 1, tstep):
            n = int(0.3 * FS)
            parts += [fade(amp * np.sin(2 * np.pi * f * np.arange(n) / FS), 5), np.zeros(int(0.7 * FS))]
            lay["tones"].append([f, t])
            t += 1.0
    n = int(T * FS)
    kc = T / np.log(f2 / f1)
    sweep = fade(amp * np.sin(2 * np.pi * f1 * kc * (np.exp(np.arange(n) / FS / kc) - 1)), 20)
    for _ in range(nsw):
        lay["sweeps"].append(t)
        parts += [sweep, np.zeros(FS)]
        t += T + 1.0
    x = np.concatenate(parts + [np.zeros(FS)])
    audio_io.write_wav(str(R31 / f"{name}.wav"), x, FS)
    np.save(R31 / f"{name}_sweep.npy", sweep)
    (R31 / f"{name}.json").write_text(json.dumps(lay | {"f1": f1, "f2": f2, "T": T, "amplitude": amp}, indent=1))
    print(f"{name}: {len(x) / FS:.1f} s")


def make31():
    from phonon import app
    R31.mkdir(parents=True, exist_ok=True)
    words = ("radio sound room door wall window phone signal tone echo clock quiet table chair light green "
             "river stone north south morning evening seven twelve forty paper music voice cable field").split()
    r = np.random.default_rng(31)
    base = "Run 31 through three rooms. " + " ".join(
        words[i] + (str(r.integers(100)) if r.random() < .3 else "") for i in r.integers(0, len(words), 3000))

    def build(m, n):
        app.set_file(base[:n].encode(), "message.txt", m, text=True)
        return app.build(m)["airtime"]
    for i, m in enumerate(MODES31, 1):
        lo, hi = 30, len(base)
        while lo < hi:                                     # the longest text that fits in 80 s
            mid = (lo + hi + 1) // 2
            lo, hi = (mid, hi) if build(m, mid) <= 80 else (lo, mid - 1)
        air = build(m, lo)
        x = np.concatenate([np.frombuffer(p, "<i2") for p in app.signal_pieces()]).astype(float) / 32768
        audio_io.write_wav(str(R31 / f"{i}_{m}.wav"), x, FS)
        print(f"{i} {m}: text {lo} B, airtime {air:.1f} s")
    for name, p in PROBES31.items():
        make_probe(name, *p)


def play(n):
    import sounddevice as sd
    f = sorted(R31.glob(f"{n}_*.wav"))[0]
    x = np.asarray(audio_io.read_wav(str(f))[0], np.float32)
    dev = [i for i, d in enumerate(sd.query_devices()) if d["name"].startswith("Speakers (Realtek")
           and sd.query_hostapis(d["hostapi"])["name"] == "MME" and d["max_output_channels"] >= 2][0]
    st = np.zeros((len(x), 2), np.float32)
    st[:, 0] = x                                           # left only (run 5: two speakers = a comb)
    print(f"playing {f.name} ({len(x) / FS:.1f} s), left", flush=True)
    sd.play(st, FS, device=dev)
    sd.wait()


def path(rec, name):
    """A probe recording: tone level / SNR / decay, and the sweeps' averaged IR by band."""
    y = np.asarray(audio_io.read_wav(str(rec))[0], float)
    lay = json.loads((R31 / f"{name}.json").read_text())
    sw = np.load(R31 / f"{name}_sweep.npy")
    c = np.abs(sps.fftconvolve(y, sw[::-1], "valid"))
    # the sweeps are identical, so the strongest match may be any of them: the EARLIEST strong one
    s0 = np.where(c > 0.5 * c.max())[0][0]
    s0 += np.argmax(c[s0:s0 + 4800])
    off = s0 - int(lay["sweeps"][0] * FS)
    span = lay["sweeps"][-1] - lay["sweeps"][0]
    w6 = int(lay["sweeps"][-1] * FS) + off
    ppm = (np.argmax(c[w6 - 4800:w6 + 4800]) - 4800) / (span * FS)   # the clock, from the last sweep
    print(f"   probe at {off / FS:.2f} s; clock {ppm * 1e6:+.0f} ppm")

    def at(t):
        return int(round(off + t * FS * (1 + ppm)))
    if lay["tones"]:
        print("   tone | level dB | SNR (100 Hz) | to -10/-20/-30 dB after its end (ms) | at +8/+32/+128 ms (dB)")
    L, hop = 480, 48                                       # 10 ms frames every 1 ms
    for f in sorted({ff for ff, _ in lay["tones"]}):
        w, ph = np.hanning(L), np.exp(-2j * np.pi * f * np.arange(L) / FS)
        curves = []
        for ff, t in lay["tones"]:
            if ff == f:
                seg = y[at(t) - L:at(t + 1.0)]
                curves.append([abs(np.sum(seg[i * hop:i * hop + L] * w * ph)) ** 2
                               for i in range((len(seg) - L) // hop)])
        p = np.mean(curves, 0)
        tms = np.arange(len(p)) * hop / FS * 1000 - 5
        on, nf = p[(tms > 50) & (tms < 250)].mean(), p[tms > 850].mean()
        rel = 10 * np.log10(p / on)

        def drop(db):
            i = np.where((tms > 305) & (rel < db))[0]
            return tms[i[0]] - 300 if len(i) else np.nan
        lv = [rel[np.argmin(abs(tms - 300 - ms))] for ms in (8, 32, 128)]
        print(f"  {f / 1000:5.1f}k | {10 * np.log10(on):6.1f} | {10 * np.log10(on / nf):5.1f} | "
              f"{drop(-10):5.0f} {drop(-20):5.0f} {drop(-30):5.0f} | " + " ".join(f"{v:6.1f}" for v in lv))
    # Farina: the time-reversed sweep with -6 dB / octave makes the sweep an impulse
    T, f1, f2 = lay["T"], lay["f1"], lay["f2"]
    n = len(sw)
    inv = sw[::-1] * np.exp(-np.arange(n)[::-1] / FS / (T / np.log(f2 / f1)))
    acc = None
    for t in lay["sweeps"]:
        ir = sps.fftconvolve(y[at(t) - FS // 2:at(t) + n + FS], inv)
        acc = ir if acc is None else acc[:len(ir)] + ir[:len(acc)]
    k = np.argmax(np.abs(acc))
    ir = acc[k - int(0.05 * FS):k + int(0.6 * FS)]
    print("   IR band | before peak | 0-2 ms | 2-8 | 8-32 | 32-128 | >128 ms | -10 dB at (ms) | peak/floor dB")
    edges = [100, 250, 500, 1000, 2000, 3000, 4000, 5500, 7000] if f2 <= 7000 else \
        [e for e in range(7000, 23001, 2000) if e >= f1 - 1000]
    for lo, hi in zip(edges[:-1], edges[1:]):
        e = sps.sosfiltfilt(sps.butter(4, [lo, hi], "bandpass", fs=FS, output="sos"), ir) ** 2
        e = np.convolve(e, np.ones(48) / 48, "same")
        pk, floor = np.argmax(e), np.median(e[-int(0.1 * FS):])
        e2 = (e - floor).clip(0)
        tot = e2.sum()

        def sh(a, b):
            return e2[pk + int(a * FS / 1000):pk + int(b * FS / 1000)].sum() / tot
        edc = np.cumsum(e2[pk:][::-1])[::-1]
        t10 = np.argmax(10 * np.log10(edc / edc[0] + 1e-12) < -10) / FS * 1000
        print(f"   {lo / 1000:5.2f}-{hi / 1000:<5.2f}k | {e2[:pk].sum() / tot:4.0%} | {sh(0, 2):4.0%} | {sh(2, 8):4.0%} |"
              f" {sh(8, 32):4.0%} | {sh(32, 128):4.0%} | {sh(128, 600):4.0%} | {t10:5.0f} | {10 * np.log10(e[pk] / floor):5.1f}")
    return ir


def genie(tx, rec, m, seg_s=4.0, fc=FC + 17000):
    """Per symbol with the sent tones known: the sent file and the recording are matched in
    seg_s pieces (one complex correlation each: an FSK signal's envelope is flat, it does not
    align), the symbol phase refined by the known tones."""
    X = baseband(np.asarray(audio_io.read_wav(str(tx))[0], float), fc)
    Y = baseband(np.asarray(audio_io.read_wav(str(rec))[0], float), fc)
    L, N = 2 * m, int(seg_s * FS4)
    err = tot = echo = clear = 0
    sir, snr = [], []
    for s in range(0, len(X) - N, N):
        xs = X[s:s + N]
        if np.mean(np.abs(xs) ** 2) < 0.5 * np.mean(np.abs(X) ** 2):
            continue

        def purity(d):
            P = powers(X, s + d, N // L - 1, m)
            return np.mean(P.max(1) / (P.sum(1) + 1e-30))
        best = max(range(0, L, max(1, L // 16)), key=purity)
        P0 = powers(X, s + best, N // L - 1, m)
        tr, ok = P0.argmax(1), P0.max(1) / (P0.sum(1) + 1e-30) > 0.9   # whole symbols only
        c = np.abs(sps.fftconvolve(Y, np.conj(xs[::-1]), "valid"))
        q = np.argmax(c)
        if c[q] / np.median(c) < 6:
            continue

        def score(d):
            P = powers(Y, q + best + d, N // L - 1, m)
            return -1 if P is None else np.mean(P[np.arange(len(tr)), tr][ok] / P.sum(1)[ok])
        dd = max(range(-L // 2, L // 2 + 1, max(1, L // 32)), key=score)
        P = powers(Y, q + best + dd, N // L - 1, m)
        if P is None:
            continue
        for n in range(3, len(tr)):
            if not (ok[n] and ok[n - 1]):
                continue
            t, prev = tr[n], set(tr[n - 3:n]) - {tr[n]}
            tot += 1
            clear += P[n, t] > 4 * np.delete(P[n], [t]).max()
            mask = np.ones(m, bool)
            mask[list(prev | {t})] = False
            snr.append(P[n, t] / np.median(P[n][mask]))
            if tr[n - 1] != t:
                sir.append(P[n, t] / P[n, tr[n - 1]])
            if P[n].argmax() != t:
                err += 1
                echo += P[n].argmax() in prev
    print(f"   {tx.stem:15s} symbols {tot:5d}: errors {err / tot:5.1%}, of them an echo of the last 3 symbols "
          f"{echo / max(err, 1):4.0%} (chance {3 / (m - 1):3.0%}); clear {clear / tot:4.0%}; own / previous tone "
          f"{10 * np.log10(np.median(sir)):5.1f} dB; own / noise {10 * np.log10(np.median(snr)):5.1f} dB")


def interleaver(n):
    """mfsk.rs permutation: Fisher-Yates driven by xorshift32 (air bit i = codeword bit p[i])."""
    p, x = list(range(n)), (0xE60 * 2654435761 + n) & 0xFFFFFFFF
    for i in range(n - 1, 0, -1):
        x ^= (x << 13) & 0xFFFFFFFF
        x ^= x >> 17
        x ^= (x << 5) & 0xFFFFFFFF
        j = x % (i + 1)
        p[i], p[j] = p[j], p[i]
    return np.array(p)


def rolling(x, w, f):
    w = max(1, min(w, len(x))) | 1
    xp = np.pad(x, w // 2, mode="edge")
    return np.array([f(xp[i:i + w]) for i in range(len(x))])


def soft_bits(P, sf):
    """mfsk.rs soft_bits: ln I0 per tone with local noise (median bin / ln 2 over ~2 s) and
    signal (strongest bin less noise over ~0.25 s), then per bit a log-sum-exp over Gray labels."""
    from scipy import special
    m, t = 1 << sf, (1 << sf) / B
    s2 = rolling(np.median(P, 1) / np.log(2), int(round(2 / t)) | 9, np.median)
    a2 = rolling(np.maximum(P.max(1) - s2, 0.01 * s2), int(round(0.25 / t)), np.mean)
    x = 2 * np.sqrt(a2[:, None] * np.maximum(P, 0)) / s2[:, None]
    ll = np.log(special.ive(0, x)) + x
    gray = np.arange(m) ^ (np.arange(m) >> 1)
    out = np.empty((len(P), sf))
    for b in range(sf):
        one = ((gray >> (sf - 1 - b)) & 1).astype(bool)
        out[:, b] = special.logsumexp(ll[:, ~one], 1) - special.logsumexp(ll[:, one], 1)
    return out.reshape(-1)


def rescue(tx, rec, m, kmax=16):
    """Offline decoding of a long-block M-FSK recording, each block with the core's LDPC:
    plain (the core's metric); sub (each previous K symbols' echo subtracted from its tone's
    bin, the sent tones known: decision feedback with perfect decisions); bound (those bins
    replaced by the row's noise: an echo canceller as good as it gets; it even keeps the own
    tone's bin untouched); rake K (a tone's power summed over the next K symbols with the
    echo profile's weights: collecting the echo's energy, no knowledge of the sent tones)."""
    sf = m.bit_length() - 1
    L, fc = 2 * m, FC + 17000
    perm = interleaver(BITS["long"])

    def decode(llr):
        cw = np.empty(BITS["long"])
        cw[perm] = np.clip(llr[:BITS["long"]], -50, 50)
        return pc.ldpc_decode(list(cw), "ldpc12")[0]
    X = baseband(np.asarray(audio_io.read_wav(str(tx))[0], float), fc)
    Y = baseband(np.asarray(audio_io.read_wav(str(rec))[0], float), fc)
    _, blocks = blocks_of(tx)
    starts, n = array_starts(sf, "long")
    nsym = n + 28
    data = np.ones(nsym, bool)
    for p0 in starts:
        data[p0:p0 + 7] = False

    def score(q, tr):
        P = powers(Y, q, nsym, m)
        return -1 if P is None else np.mean(P[np.arange(nsym), tr] / P.sum(1))
    # pass 1: each block's sent tones; a coherent correlation finds some blocks in the recording
    # (4 s of an ultrasonic tone sequence lose coherence on a drifting path): their lag, the
    # median of the consistent ones, places all blocks
    sent, pairs = [], []
    for d in blocks:
        s0 = refine(X, d["t"], m, starts, COSTAS["long"])
        tr = powers(X, s0, nsym, m).argmax(1)
        q = int(np.argmax(np.abs(sps.fftconvolve(Y, np.conj(X[s0:s0 + nsym * L][::-1]), "valid"))))
        q = max(range(q - L // 2, q + L // 2 + 1, max(1, L // 32)), key=lambda v: score(v, tr))
        sent.append((s0, tr))
        pairs.append((score(q, tr), q - s0))
    lag0 = max(pairs)[1]
    lag = float(np.median([g for _, g in pairs if abs(g - lag0) < 2 * L]))
    res = {}
    for s0, tr in sent:
        ref = decode(soft_bits(powers(X, s0, nsym, m)[data], sf))
        q = int(round(s0 + lag))
        q = max(range(q - 3 * L, q + 3 * L + 1, max(1, L // 32)), key=lambda v: score(v, tr))
        PX = powers(Y, q, nsym + kmax, m)
        if PX is None:
            continue
        P = PX[:nsym]
        own = P[np.arange(nsym), tr]
        alpha = []                              # echo at lag k / that symbol's own tone
        for k in range(1, kmax + 1):
            idx = np.array([i for i in range(k, nsym) if tr[i - k] not in tr[i - k + 1:i + 1]])
            alpha.append(np.median(P[idx, tr[idx - k]] / own[idx - k]))
        noise = np.median(P, 1)
        Q, R = P.copy(), P.copy()
        for i in range(nsym):
            for k in range(1, min(kmax, i) + 1):
                j = tr[i - k]
                if j != tr[i]:
                    Q[i, j] = max(Q[i, j] - alpha[k - 1] * own[i - k], 0.05 * noise[i])
                    R[i, j] = noise[i]
        rows = {"plain": P, "sub": Q, "bound": R}
        for kr in (2, 4, 8, 16):
            if kr <= kmax:
                rows[f"rake{kr}"] = P + sum(alpha[k - 1] * PX[k:k + nsym] for k in range(1, kr + 1))
        cells = []
        for name, S in rows.items():
            ok = decode(soft_bits(S[data], sf)) == ref
            res[name] = res.get(name, 0) + ok
            cells.append(f"{name} {np.mean(S.argmax(1)[data] != tr[data]):4.0%}{'+' if ok else '-'}")
        print("   echo k=1..4 (dB) " + " ".join(f"{10 * np.log10(a):5.1f}" for a in alpha[:4])
              + " | symbol errors, +decoded: " + "  ".join(cells))
    print(f"   {tx.stem}: blocks decoded " + ", ".join(f"{k} {v}/{len(sent)}" for k, v in res.items()))


def guard(cps_ms=(8, 16, 20, 45, 90, 150)):
    """What a guard interval of c ms keeps, from the sweeps' IRs (run31 saves them): per place
    and band, the share of the IR's energy outside the best c-ms window (where a receiver's
    timing would put it): the interference an OFDM symbol with that prefix sees, as SIR."""
    print("   share of the IR's energy outside the best window of CP ms, and the SIR it leaves")
    print(f"   {'place, band':32s} | " + " | ".join(f"CP {c:3d} ms" for c in cps_ms))
    for place in ("touching", "one_room_2-3_m", "three_rooms"):
        for probe, lo, hi in (("7_low_probe", 500, 2500), ("7_low_probe", 800, 6000),
                              ("6_ultra_sweeps", 17200, 19300)):
            f = R31 / f"ir_{place}_{probe}.npy"
            if not f.exists():
                continue
            h = np.load(f)
            e = sps.sosfiltfilt(sps.butter(4, [lo, hi], "bandpass", fs=FS, output="sos"), h) ** 2
            e = (e - np.median(e[-int(0.1 * FS):])).clip(0)       # less the noise floor
            tot = e.sum()
            cells = []
            for c in cps_ms:
                win = np.convolve(e, np.ones(int(c * FS / 1000)), "valid").max() / tot
                cells.append(f"{1 - win:4.0%} {10 * np.log10(win / max(1 - win, 1e-4)):5.1f}")
            print(f"   {place + f', {lo}-{hi} Hz':32s} | " + " | ".join(f"{c:>10s}" for c in cells))


def run31():
    for place, recs in REC31.items():
        print(f"\n== run 31, {place} ==")
        for what, stamp in recs.items():
            f = R31 / f"live_{stamp}.wav"
            if not f.exists():
                print(f"   {f.name}: missing")
            elif what in PROBES31:
                print(f"-- {what} ({f.name})")
                np.save(R31 / f"ir_{place.split(' (')[0].replace(' ', '_').replace(',', '')}_{what}.npy", path(f, what))
            elif what in "123":
                m = {"1": 16, "2": 64, "3": 256}[what]
                genie(sorted(R31.glob(f"{what}_*.wav"))[0], f, m, seg_s=8.0 if m == 256 else 4.0)


if __name__ == "__main__":
    what = sys.argv[1] if len(sys.argv) > 1 else "all"
    if what in ("ir", "all"):
        part_ir()
    if what in ("live", "all"):
        part_live()
    if what == "make31":
        make31()
    elif what == "play":
        play(sys.argv[2])
    elif what == "path":
        path(Path(sys.argv[2]), sys.argv[3])
    elif what == "genie":
        genie(Path(sys.argv[2]), Path(sys.argv[3]), int(sys.argv[4]), seg_s=8.0 if int(sys.argv[4]) >= 256 else 4.0)
    elif what == "run31":
        run31()
    elif what == "guard":
        guard()
    elif what == "rescue":
        rescue(R31 / "1_ultra-fsk16.wav", R31 / "live_20261218_214205.wav", 16)
        rescue(R31 / "2_ultra-fsk64.wav", R31 / "live_20261218_214656.wav", 64)
