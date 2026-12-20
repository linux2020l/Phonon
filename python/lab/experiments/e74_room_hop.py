"""E74: echo-USING room modems: frequency-hopped M-FSK with a noncoherent RAKE.

The room's echo is what breaks M-FSK live (E68, run 36: fsk64 at the far end of a room,
26-38 % symbol errors, the previous symbol's tone only 4-5 dB under the own one). E68
reading 6: summing a tone's energy over the next symbols (a RAKE) makes plain M-FSK WORSE,
because the echo of symbol n lies under the next symbols' own direct sound. Frequency
hopping (FH-MFSK, as underwater modems: Green & Rice 2000, JANUS, WHOI's FH-FSK) moves
consecutive symbols to disjoint tone groups, so a symbol's echo lands on bins nobody uses
for K-1 symbols, and the receiver can ADD it to the symbol instead of fighting it.

The modem "hopM/K": M tones at 2000 / M Hz in 500-2500 Hz (the M-FSK grid, symbol
M / 2000 s), K groups; symbol n uses group g = n mod K, tone g + K s (groups interleaved
over the band), log2(M / K) bits. K = 1 is plain M-FSK (fsk16 / 64 / 256). The receiver
(timing known, as after the Costas sync): per symbol window an FFT (the core's bins); for
symbol n, tone s: R = sum_k w_k P[n + k, g + K s], k = 0 .. K-1, with w the echo's power
profile in symbol steps, measured on PILOT symbols (32 known tones a block, the Costas
arrays' role); "norake" = w = (1, 0, ...). Soft bits as mfsk.rs (ln I0, Gray, E68's
soft_bits), one ldpc12 codeword (2040 bits) a block through the core's decoder.

Channels: measured impulse responses (laptop speaker -> phone, device response included):
run 31 touching / one room 2-3 m / three rooms (the low band probe), run 30 at 1 m; white
noise at an SNR in 3 kHz (average). Per point 12 blocks; the threshold = the lowest SNR of
the sweep from which every block decodes.

    & $py lab/experiments/e74_room_hop.py run        (~12 min, all cores)
    & $py lab/experiments/e74_room_hop.py run2       around the frontier (~13 min)
    & $py lab/experiments/e74_room_hop.py profile    the echo profile per place and symbol length
    & $py lab/experiments/e74_room_hop.py costas     the room block's 4 Costas arrays (E65's descent, ~2 min)
    & $py lab/experiments/e74_room_hop.py core       the core end to end: fsk64 / fsk256 / room-fsk64 /
                                                     room-fsk256 through the same rooms (~25 min)

Results of the night of 2026-12-20: DESIGN E74.
"""
import sys
from multiprocessing import Pool
from pathlib import Path

import numpy as np
from scipy import signal as sps
from scipy import special

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "python"))
import phonon_core as pc  # noqa: E402

FS, FS4, B, FC = 48000, 4000, 2000.0, 1500.0
NBITS = 2040
PILOTS = 32
BLOCKS = 12
SNRS = list(range(-24, 34, 2))

IRS = {
    "touching": ("run31", "ir_touching_7_low_probe.npy"),
    "1 m": ("run30", "probe_100cm_ir.wav"),
    "room 2-3 m": ("run31", "ir_one_room_2-3_m_7_low_probe.npy"),
    "3 rooms": ("run31", "ir_three_rooms_7_low_probe.npy"),
}

# (name, M, K, rake, contiguous groups)
MODEMS = [
    ("fsk16", 16, 1, False, False), ("fsk64", 64, 1, False, False), ("fsk256", 256, 1, False, False),
    ("hop32/4", 32, 4, True, False), ("hop32/4c", 32, 4, True, True),
    ("hop64/4", 64, 4, True, False), ("hop64/4 norake", 64, 4, False, False),
    ("hop64/4c", 64, 4, True, True), ("hop64/4c norake", 64, 4, False, True),
    ("hop64/8c", 64, 8, True, True), ("hop128/4c", 128, 4, True, True),
]
# run 2: around the frontier (python e74_room_hop.py run2)
MODEMS2 = [
    ("fsk64", 64, 1, False, False), ("fsk256", 256, 1, False, False),
    ("hop16/2c", 16, 2, True, True), ("hop16/4c", 16, 4, True, True),
    ("hop32/2c", 32, 2, True, True), ("hop32/4c", 32, 4, True, True), ("hop32/8c", 32, 8, True, True),
    ("hop64/2c", 64, 2, True, True), ("hop64/4c", 64, 4, True, True),
    ("hop128/4c", 128, 4, True, True), ("hop128/8c", 128, 8, True, True), ("hop256/4c", 256, 4, True, True),
]


def rate(m, k):
    """Raw bits a second (before the code)."""
    return np.log2(m // k) / (m / B)


def raw_ir(place):
    run, name = IRS[place]
    p = ROOT / "out" / "hwtest" / run / name
    if p.suffix == ".npy":
        h = np.load(p)
    else:
        import soundfile as sf
        h, _ = sf.read(p)
    h = np.asarray(h, float)
    i = int(np.argmax(np.abs(h)))
    return h[max(0, i - 48):]                   # from 1 ms before the strongest arrival


def load_ir(place):
    """The IR, energy 1. Run 31's carry the probe's own tilt (~25 dB over 0.5-2.5 kHz, the
    same in "touching", where the path is ~flat): divided by "touching"'s spectrum in the
    band (regularised, 0.3-2.8 kHz), so they keep the room and lose the probe. Run 30's
    (another method) is used as measured."""
    h = raw_ir(place)
    if IRS[place][0] == "run31" and place != "touching":
        nf = 1 << 16
        t = raw_ir("touching")
        H, T = np.fft.rfft(h, nf), np.fft.rfft(t, nf)
        f = np.fft.rfftfreq(nf, 1 / FS)
        band = (f > 300) & (f < 2800)
        G = np.where(band, H * np.conj(T) / (np.abs(T) ** 2 + 1e-3 * np.max(np.abs(T[band])) ** 2), 0)
        h = np.fft.irfft(G, nf)[:len(h)]
        i = int(np.argmax(np.abs(h[:4800])))
        h = h[max(0, i - 48):]
    return h / np.sqrt(np.sum(h ** 2))


def bins_of(m):
    return (np.arange(m) - m // 2) % (2 * m)


def group_tones(m, k, g, contiguous):
    """The tones of group g: interleaved (g + K s: each group spans the band) or contiguous
    (a sub-band of M / K tones: the previous symbol's echo lies far from this symbol's tones,
    where a cut tone's leakage (a sinc) has decayed)."""
    s = np.arange(m // k)
    return g * (m // k) + s if contiguous else g + k * s


def tones_of(m, k, sym, contiguous=False):
    """The tone of each symbol: group n mod K."""
    g = np.arange(len(sym)) % k
    return np.array([group_tones(m, k, gi, contiguous)[si] for gi, si in zip(g, sym)])


def modulate(tone, m):
    """Continuous phase, 48 kHz: tone t at FC + (t - M / 2) B / M."""
    ns = 24 * m
    f = FC + (tone - m / 2) * B / m
    inc = np.repeat(2 * np.pi * f / FS, ns)
    ph = np.concatenate([[0.0], np.cumsum(inc)[:-1]])
    return np.cos(ph)


def powers(y, m, nsym):
    """Tone powers (nsym x M), the core's way: baseband, 4 kHz, an FFT of 2 M per symbol."""
    z = sps.resample_poly(y * np.exp(-2j * np.pi * FC * np.arange(len(y)) / FS), 1, FS // FS4)
    L = 2 * m
    z = z[:nsym * L]
    if len(z) < nsym * L:
        z = np.concatenate([z, np.zeros(nsym * L - len(z), complex)])
    return (np.abs(np.fft.fft(z.reshape(nsym, L), axis=1)) ** 2)[:, bins_of(m)]


def rolling(x, w, f):
    w = max(1, min(w, len(x))) | 1
    xp = np.pad(x, w // 2, mode="edge")
    return np.array([f(xp[i:i + w]) for i in range(len(x))])


def soft_bits(P, sf, t):
    """E68 / mfsk.rs: ln I0 per tone with local noise and signal, log-sum-exp per Gray bit."""
    m = 1 << sf
    s2 = rolling(np.median(P, 1) / np.log(2), int(round(2 / t)) | 9, np.median)
    a2 = rolling(np.maximum(P.max(1) - s2, 0.01 * s2), max(3, int(round(0.25 / t))), np.mean)
    x = 2 * np.sqrt(a2[:, None] * np.maximum(P, 0)) / s2[:, None]
    ll = np.log(special.ive(0, x)) + x
    gray = np.arange(m) ^ (np.arange(m) >> 1)
    out = np.empty((len(P), sf))
    for b in range(sf):
        one = ((gray >> (sf - 1 - b)) & 1).astype(bool)
        out[:, b] = special.logsumexp(ll[:, ~one], 1) - special.logsumexp(ll[:, one], 1)
    return out.reshape(-1)


def gray_symbols(bits, sf):
    """SF bits a symbol MSB first = a Gray label; the tone s with gray(s) = label."""
    n = -(-len(bits) // sf)
    b = np.concatenate([bits, np.zeros(n * sf - len(bits), int)]).reshape(n, sf)
    lab = b @ (1 << np.arange(sf - 1, -1, -1))
    inv = np.empty(1 << sf, int)
    s = np.arange(1 << sf)
    inv[s ^ (s >> 1)] = s
    return inv[lab]


def profile_from_pilots(P, tone, k, n0):
    """The echo's power at 0 .. K-1 symbols after each pilot, on the pilot's own tone, less the
    row's noise (median), relative to the direct one; clipped at 0."""
    noise = np.median(P, 1)
    w = np.zeros(k)
    for d in range(k):
        v = [P[i + d, tone[i]] - noise[i + d] for i in range(n0, n0 + PILOTS) if i + d < len(P)]
        w[d] = max(np.mean(v), 0.0)
    return w / w[0] if w[0] > 0 else np.eye(k)[0]


def block(args):
    """One block: (place, modem, snr, seed) -> decoded?"""
    place, (name, m, k, rake, contig), snr, seed = args
    rng = np.random.default_rng(seed)
    h = load_ir(place)
    sf_data = int(np.log2(m // k))
    msg = bytes(rng.integers(0, 256, 127, dtype=np.uint8))
    cw = np.unpackbits(np.frombuffer(pc.ldpc_encode(msg, "ldpc12"), np.uint8))[:NBITS]
    perm = rng.permutation(NBITS)               # a fixed interleaver is not the question here
    air = cw[perm]
    data = gray_symbols(air, sf_data)
    pil = rng.integers(0, m // k, PILOTS)
    sym = np.concatenate([pil, data, np.zeros(k, int)])     # k idle symbols: the last ones' echo
    tone = tones_of(m, k, sym, contig)
    x = modulate(tone, m)
    y = sps.fftconvolve(x, h)[48:48 + len(x)]           # the receiver is synced to the strongest arrival
    ps = np.mean(y[: len(x) - 24 * m * k] ** 2)
    y = y + rng.normal(0, np.sqrt(ps * 8 / 10 ** (snr / 10)), len(y))
    nsym = len(sym)
    P = powers(y, m, nsym)
    w = profile_from_pilots(P, tone, k, 0) if rake else np.eye(k)[0]
    n = len(data)
    R = np.zeros((n, m // k))
    for d in range(k):
        rows = np.arange(PILOTS, PILOTS + n) + d
        g = np.arange(PILOTS, PILOTS + n) % k
        cols = np.array([group_tones(m, k, gi, contig) for gi in g])
        R += w[d] * P[rows[:, None], cols]
    llr = soft_bits(R, sf_data, m / B)[:NBITS]
    cwl = np.empty(NBITS)
    cwl[perm] = np.clip(llr, -50, 50)
    out = pc.ldpc_decode(list(cwl), "ldpc12")
    return out[0] == msg if isinstance(out, list) else out == msg


def run(modems=None):
    global MODEMS
    MODEMS = modems or MODEMS
    jobs = [(p, md, s, 1000 * i + 7 * j + b) for i, p in enumerate(IRS) for j, md in enumerate(MODEMS)
            for s in SNRS for b in range(BLOCKS)]
    print(f"{len(jobs)} blocks ({len(IRS)} places x {len(MODEMS)} modems x {len(SNRS)} SNRs x {BLOCKS})")
    with Pool() as pool:
        ok = pool.map(block, jobs, chunksize=4)
    res = {}
    for (p, md, s, _), o in zip(jobs, ok):
        res.setdefault((p, md[0]), {}).setdefault(s, []).append(bool(o))
    print("\nthreshold: the lowest SNR (3 kHz, average) from which all 12 blocks decode; '-' = never")
    print(f"{'modem':16s} {'raw b/s':>8s} | " + " | ".join(f"{p:>10s}" for p in IRS))
    for name, m, k, rake, _ in MODEMS:
        cells = []
        for p in IRS:
            r = res[(p, name)]
            thr = None
            for s in sorted(r, reverse=True):
                if all(r[s]):
                    thr = s
                else:
                    break
            cells.append(f"{thr:>+7d} dB" if thr is not None else f"{'-':>10s}")
        print(f"{name:16s} {rate(m, k):8.1f} | " + " | ".join(cells))
    # the full curves, for the record
    print("\nblocks decoded of 12, per SNR:")
    for p in IRS:
        print(f"  {p}")
        for name, *_ in MODEMS:
            r = res[(p, name)]
            print(f"    {name:16s} " + " ".join(f"{sum(r[s]):3d}" for s in SNRS))
    print("    SNR              " + " ".join(f"{s:3d}" for s in SNRS))


def profile():
    """The echo's power in symbol steps after a symbol's own window, per place and symbol length."""
    for p in IRS:
        h = load_ir(p)
        e = np.cumsum(h ** 2)
        e /= e[-1]
        cells = []
        for ms in (8, 16, 32, 64, 128):
            n = int(ms * FS / 1000)
            steps = [e[min(len(e) - 1, (i + 1) * n)] - e[min(len(e) - 1, i * n)] for i in range(5)]
            cells.append(f"{ms:3d} ms: " + " ".join(f"{10 * np.log10(max(s, 1e-6)):5.1f}" for s in steps))
        print(f"{p:11s} energy per symbol step 0..4 (dB of the total)")
        for c in cells:
            print("   ", c)


# ------------------------------------------------------------------ the core, end to end

CORE_MODEMS = ["fsk64", "fsk256", "room-fsk64", "room-fsk256"]
CORE_SNRS = list(range(-20, 31, 2))
CORE_TRIALS = 6
_TX = {}


def core_tx(modem):
    """A 100-character text (one long block; too long for fsk's short block) as the apps send
    it (encode_file + build + the sound), by the core."""
    if modem not in _TX:
        from phonon import app
        text = "E74 room test: " + "".join(chr(65 + i % 26) for i in range(85))
        app.set_file(text.encode(), "message.txt", modem, text=True)
        app.build(modem)
        pcm = b"".join(app.signal_pieces())
        _TX[modem] = (None, np.frombuffer(pcm, "<i2").astype(float) / 32768)
    return _TX[modem]


def core_trial(args):
    """One trial: the core's signal through a place's IR, white noise at snr (3 kHz, average
    power of the signal heard), the core's stream receiver; True = the payload came out."""
    place, modem, snr, seed = args
    payload, x = core_tx(modem)
    rng = np.random.default_rng(seed)
    h = load_ir(place)
    x = np.concatenate([np.zeros(int(0.7 * FS)), x, np.zeros(2 * FS)])
    y = sps.fftconvolve(x, h)[:len(x)]
    on = np.abs(y) > 0.01 * np.max(np.abs(y))
    ps = np.mean(y[on] ** 2)
    y = y + rng.normal(0, np.sqrt(ps * 8 / 10 ** (snr / 10)), len(y))
    rx = pc.StreamReceiver(True, False, None)
    done = []
    for i in range(0, len(y), 4800):
        rx.feed_bytes(np.ascontiguousarray(y[i:i + 4800], dtype="<f8").tobytes())
        done += [t for t in rx.take_events() if t[0] == "done"]
    rx.flush()
    done += [t for t in rx.take_events() if t[0] == "done"]
    # (the object's CRC-32 in its packet: a complete object is the text sent)
    return any(t[1] is not None and t[1]["objects"].get(0) is not None for t in done)


def core_run():
    """The core end to end (transmitter -> measured room -> stream receiver): fsk64 /
    fsk256 against room-fsk64 / -fsk256, the threshold per place (all trials decoded from it
    up)."""
    jobs = [(p, m, s, 100 * i + 7 * j + k) for i, p in enumerate(IRS) for j, m in enumerate(CORE_MODEMS)
            for s in CORE_SNRS for k in range(CORE_TRIALS)]
    print(f"{len(jobs)} trials", flush=True)
    with Pool() as pool:
        ok = pool.map(core_trial, jobs, chunksize=2)
    res = {}
    for (p, m, s, _), o in zip(jobs, ok):
        res.setdefault((p, m), {}).setdefault(s, []).append(bool(o))
    print(f"\nthe core: threshold (all {CORE_TRIALS} trials decoded from it up; '-' never), SNR 3 kHz average")
    print(f"{'modem':12s} | " + " | ".join(f"{p:>10s}" for p in IRS))
    for m in CORE_MODEMS:
        cells = []
        for p in IRS:
            r = res[(p, m)]
            thr = None
            for s in sorted(r, reverse=True):
                if all(r[s]):
                    thr = s
                else:
                    break
            cells.append(f"{thr:>+7d} dB" if thr is not None else f"{'-':>10s}")
        print(f"{m:12s} | " + " | ".join(cells))
    print(f"\ndecoded of {CORE_TRIALS} per SNR:")
    for p in IRS:
        print(f"  {p}")
        for m in CORE_MODEMS:
            print(f"    {m:12s} " + " ".join(f"{sum(res[(p, m)][s]):3d}" for s in CORE_SNRS))
    print(f"    {'SNR':12s} " + " ".join(f"{s:3d}" for s in CORE_SNRS))


# ------------------------------------------------------------------ the room block's arrays

def costas_room():
    """The room block's own 4 Costas arrays (E65's method): its frame has ceil(2040 / (SF - 2))
    data symbols (K = 4 groups: SF - 2 bits a symbol), so its arrays sit elsewhere than the
    long / short blocks'. Coordinate descent over all 200 arrays of order 7 for the room
    block's 4 slots, the long and short sets fixed (PROTOCOL 19.2 / 19.5): the worst of
    (room template over room + room, true alignments out; room template over the others'
    cells; the others' templates over room cells), every SF, then how many points reach it."""
    sys.path.insert(0, str(Path(__file__).parent))
    import e65_costas_cd as e65
    long_ = ((3, 1, 4, 0, 6, 5, 2), (2, 5, 6, 0, 4, 1, 3), (6, 4, 0, 1, 3, 2, 5), (1, 4, 5, 0, 2, 6, 3))
    short = ((0, 6, 4, 5, 2, 1, 3), (6, 3, 1, 2, 4, 0, 5), (4, 6, 3, 2, 0, 5, 1), (1, 5, 0, 2, 3, 6, 4))

    def n_tx(kind, sf):
        # e65.cells counts data symbols as ceil(n_tx / sf): the room block's as ceil(2040 / (sf - 2))
        return {"long": 2040, "short": 576}[kind] if kind != "room" else -(-2040 // (sf - 2)) * sf

    def figure(room):
        kinds = {"long": long_, "short": short, "room": room}
        worst = count = 0
        for sf in e65.SFS:
            def cl(kind, t0=0):
                return e65.cells(kinds[kind], n_tx(kind, sf), sf, t0)

            def blen(kind):
                return e65.block_len(n_tx(kind, sf), sf)
            cases = []
            lr = blen("room")
            cases.append((cl("room"), np.concatenate([cl("room"), cl("room", lr)]), {0, lr * 4096}))
            for o in ("long", "short"):
                lo = blen(o)
                # room template over o + o, o + room, room + o: the other kind's cells only
                cases.append((cl("room"), np.concatenate([cl(o), cl(o, lo)]), set()))
                # o's template over room + room
                cases.append((cl(o), np.concatenate([cl("room"), cl("room", lr)]), set()))
            for tmpl, sig, ex in cases:
                w, c = e65.coincide(tmpl, sig, sf, ex)
                if w > worst:
                    worst, count = w, c
                elif w == worst:
                    count += c
        return worst, count

    arrays = e65.costas_arrays()
    used = set(long_) | set(short)
    rng = np.random.default_rng(74)
    best_room, best = None, (99, 0)
    for start in range(6):
        room = [arrays[i] for i in rng.choice(len(arrays), 4, replace=False)]
        cur = figure(tuple(room))
        changed = True
        while changed:
            changed = False
            for i in range(4):
                for a in arrays:
                    if a in used or a in room:
                        continue
                    t = list(room)
                    t[i] = a
                    f = figure(tuple(t))
                    if f < cur:
                        cur, room, changed = f, t, True
        print(f"  start {start}: worst {cur[0]} cells ({cur[1]} points): {room}", flush=True)
        if cur < best:
            best, best_room = cur, room
    print(f"best: worst {best[0]} cells ({best[1]} points)")
    for a in best_room:
        print("   ", list(a))


if __name__ == "__main__":
    {"run": run, "run2": lambda: run(MODEMS2), "profile": profile, "costas": costas_room, "core": core_run}[sys.argv[1] if len(sys.argv) > 1 else "run"]()
