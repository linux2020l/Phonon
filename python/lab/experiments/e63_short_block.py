"""E63: a short M-FSK block for short texts (ROADMAP "Short texts" (b), DESIGN E62).

E62 measured the 5G NR short codes on BPSK (fec-lab short): K 128 loses 1.0 dB at rate 1/2,
0.35 at 1/3, against our ldpc12 (K 1016). This experiment asks what a SHORT M-FSK block
really needs, with E60's real receiver (Costas search, refinement, local soft levels): the
code's loss plus whatever the sync loses when the block is short and the symbols weaker.

Block (as PROTOCOL 19.2, only shorter): 4 Costas arrays A B A B, each followed by a quarter
of the data symbols; the data = the sent bits of a 5G NR code (fec-lab export: BG2, rate-
matched as PROTOCOL 7.2), interleaved by a fixed random permutation, SF bits a symbol, Gray.
The code's message is random here; "decoded" = the decoder's word equals the sent message
(the real block would carry a CRC inside K: a decode to another valid codeword is counted
as "wrong", which a CRC would reject).

Codes (fec-lab export K N OUT, into ../out/e63/): nr_128_256 (rate 1/2), nr_128_384 (1/3),
nr_400_800 (1/2) and nr_1016_2040 = our ldpc12 (the reference, through the SAME Python
decoder, so the comparison is fair); nr_192_576 and nr_256_768 (rate 1/3): the short block's
capacity question (ROADMAP "Short texts" (b)).

Decoder: layered normalized min-sum, factor 0.8, up to 50 iterations, stopping when every
check holds: phonon-core's algorithm (ldpc.rs), vectorised over the Z checks of a row block
(a quasi-cyclic code's row block touches every column at most once). Checked against fec-lab
on BPSK (`bpsk` mode): the FER-1 % Es/N0 must match fec-lab's nms50 within ~0.2 dB.

Run from python/ (results in ../out/e63/):
  & $py lab/experiments/e63_short_block.py bpsk          # the Python codec vs fec-lab (~2 min)
  & $py lab/experiments/e63_short_block.py run [--quick] [--codes a,b] [--n N] [--step DB]  # thresholds (SF 4 / 6 / 8, 3 channels)
      (--codes: only these codes, log run_<codes>.txt; the seeds depend only on the point, so
      a code's results do not change with which other codes run)
  & $py lab/experiments/e63_short_block.py false [N]     # false codewords from noise / the live corpus

"false": how often does the decoder return a VALID codeword (every check holds) from a block
that holds no block of ours: white noise, and windows of the live corpus (speech, music,
fsk4 / OFDM transmissions) at random places and at the places where the Costas search fires
hardest. Such a codeword is a false text unless the CRC inside K rejects it (CRC-16: 1 in
65536 passes). N windows per (code, SF, source); the rate x the detector's false starts an
hour (E60: up to 111 / h on the corpus) x 2^-CRC = false texts an hour.
"""
import json
import sys
import time
import zlib
from multiprocessing import Pool
from pathlib import Path

import numpy as np

sys.path.insert(0, ".")
sys.path.insert(0, str(Path(__file__).parent))
from phonon import channel  # noqa: E402
import e59_chirp as e59     # noqa: E402
import e60_mfsk_sync as e60  # noqa: E402

OUT = Path("../out/e63")
CODES = ("nr_128_256", "nr_128_384", "nr_400_800", "nr_1016_2040", "nr_192_576", "nr_256_768")
BIG = 50.0
FACTOR = 0.8
MAX_ITER = 50


# ---------------------------------------------------------------- the code

class Code:
    """A 5G NR code from fec-lab's export: encoder (GF(2) solve for the non-message
    columns) and the layered min-sum decoder."""

    def __init__(self, name: str):
        d = json.loads((OUT / f"{name}.json").read_text())
        self.name, self.k, self.n_tx = name, d["k"], d["n_tx"]
        kinds = np.array(list(d["kinds"]))
        self.n = len(kinds)
        self.tx = np.flatnonzero(kinds == "T")          # sent columns, in order
        self.known = np.flatnonzero(kinds == "K")
        checks = d["checks"]
        # layers: consecutive checks whose columns are disjoint (a row block of Z)
        self.layers, cur, used = [], [], set()
        for c in checks:
            if cur and (used & set(c) or len(c) != len(cur[0])):
                self.layers.append(np.array(cur))
                cur, used = [], set()
            cur.append(c)
            used |= set(c)
        self.layers.append(np.array(cur))
        # encoder: H_u x_u = H_m m over GF(2), u = the columns that are neither message nor known
        h = np.zeros((len(checks), self.n), np.uint8)
        for r, c in enumerate(checks):
            h[r, c] = 1
        self.h = h
        msg = np.arange(self.k)
        self.unknown = np.setdiff1d(np.arange(self.n), np.concatenate([msg, self.known]))
        hu = h[:, self.unknown]
        assert hu.shape[0] == hu.shape[1], (self.name, hu.shape)
        self.hu_inv = gf2_inv(hu)
        self.hm = h[:, msg]
        # the air order of the sent bits (as PROTOCOL 19.2's perm, but any fixed one will do)
        self.perm = np.random.default_rng(63 + self.n_tx).permutation(self.n_tx)

    def encode(self, m: np.ndarray) -> np.ndarray:
        """The sent bits (n_tx, in air order) of message bits m."""
        cw = np.zeros(self.n, np.uint8)
        cw[:self.k] = m
        cw[self.unknown] = (self.hu_inv @ ((self.hm @ m) % 2)) % 2
        assert not ((self.h @ cw) % 2).any()
        return cw[self.tx][self.perm]

    def decode(self, llr_air: np.ndarray) -> np.ndarray | None:
        """Message bits from the sent bits' LLRs (air order, positive = 0), None if the checks
        never all hold."""
        L = np.zeros(self.n)
        tx_llr = np.empty(self.n_tx)
        tx_llr[self.perm] = llr_air
        L[self.tx] = tx_llr
        L[self.known] = BIG
        R = [np.zeros(lay.shape) for lay in self.layers]
        for _ in range(MAX_ITER):
            for li, lay in enumerate(self.layers):
                q = L[lay] - R[li]
                a = np.abs(q)
                s = np.where(q < 0, -1.0, 1.0)
                sp = s.prod(axis=1, keepdims=True)
                i1 = np.argmin(a, axis=1)
                m1 = a[np.arange(len(a)), i1]
                a2 = a.copy()
                a2[np.arange(len(a)), i1] = np.inf
                m2 = a2.min(axis=1)
                mag = np.repeat(m1[:, None], a.shape[1], axis=1)
                mag[np.arange(len(a)), i1] = m2
                R[li] = FACTOR * sp * s * mag
                L[lay] = q + R[li]
            hard = (L < 0).astype(np.uint8)
            if not ((self.h @ hard) % 2).any():
                return hard[:self.k]
        return None


def gf2_inv(a: np.ndarray) -> np.ndarray:
    n = len(a)
    m = np.concatenate([a % 2, np.eye(n, dtype=np.uint8)], axis=1)
    for col in range(n):
        piv = col + np.flatnonzero(m[col:, col])
        assert len(piv), "H_u is singular"
        p = piv[0]
        if p != col:
            m[[col, p]] = m[[p, col]]
        rows = np.flatnonzero(m[:, col])
        rows = rows[rows != col]
        m[rows] ^= m[col]
    return m[:, n:]


_codes: dict = {}


def code(name: str) -> Code:
    if name not in _codes:
        _codes[name] = Code(name)
    return _codes[name]


# ---------------------------------------------------------------- BPSK check against fec-lab

FECLAB = {"nr_128_256": -0.53, "nr_128_384": -2.93, "nr_400_800": -1.21, "nr_1016_2040": -1.53}


def _bpsk(args):
    name, esn0, frames, seed = args
    c = code(name)
    rng = np.random.default_rng(seed)
    sigma = np.sqrt(1 / (2 * 10 ** (esn0 / 10)))
    err = 0
    for _ in range(frames):
        m = rng.integers(0, 2, c.k).astype(np.uint8)
        x = 1.0 - 2.0 * c.encode(m)
        y = x + sigma * rng.normal(size=len(x))
        got = c.decode(2 * y / sigma ** 2)
        err += got is None or not np.array_equal(got, m)
    return name, esn0, err, frames


def bpsk():
    """FER at fec-lab's FER-1 % point and 0.5 dB either side: about 1 % at the middle one."""
    jobs = [(n, FECLAB[n] + d, 400, zlib.crc32(f"{n} {d}".encode())) for n in CODES for d in (-0.5, 0.0, 0.5)
            for _ in range(5)]
    jobs = [(n, e, f, s + i) for i, (n, e, f, s) in enumerate(jobs)]
    tot: dict = {}
    with Pool(15) as pool:
        for name, esn0, err, fr in pool.imap_unordered(_bpsk, jobs):
            e, f = tot.get((name, esn0), (0, 0))
            tot[(name, esn0)] = (e + err, f + fr)
    print("code            Es/N0  FER     (fec-lab nms50: FER 1 % at the middle point)")
    for (name, esn0), (e, f) in sorted(tot.items()):
        print(f"{name:14s} {esn0:6.2f}  {e / f:.4f}  ({e}/{f})")


# ---------------------------------------------------------------- M-FSK trials

def set_code(name: str):
    """E60's frame with this code's length: n_data and 4 arrays (PROTOCOL 19.2)."""
    n_tx = code(name).n_tx
    e60.n_data = lambda sf: -(-n_tx // sf)
    e60.N_ARRAYS = 4


def symbols_of(bits: np.ndarray, sf: int) -> np.ndarray:
    bits = np.concatenate([bits, np.zeros((-len(bits)) % sf, np.uint8)]).reshape(-1, sf)
    vals = (bits.astype(np.int64) << np.arange(sf - 1, -1, -1)).sum(axis=1)
    return e59.gray_inv(vals)


def decode_powers(c: Code, power: np.ndarray, sf: int, est: str):
    llr = np.clip(e60.soft_bits(power, sf, est)[:c.n_tx], -BIG, BIG)
    return c.decode(llr)


def trial(name: str, sf: int, ch: str, snr: float, seed: int) -> dict:
    set_code(name)
    c = code(name)
    rng = np.random.default_rng(seed)
    m_bits = rng.integers(0, 2, c.k).astype(np.uint8)
    sym = e60.frame_symbols(symbols_of(c.encode(m_bits), sf), sf)
    lead = int(rng.uniform(1.0, 2.0) * e60.FS)
    x = np.concatenate([np.zeros(lead), e60.modulate(sym, sf), np.zeros(e60.FS)])
    f0, drift = 0.0, 0.0
    if ch in e60.RADIO_OFFSET:
        f0 = rng.uniform(-e60.OFFSET_HZ, e60.OFFSET_HZ)
        drift = rng.choice([-1, 1]) * e60.DRIFT_HZ_PER_MIN / 60
        x = e60.offset_drift(x, f0, drift)
    y = channel.simulate(x, e60.model_for(ch), e60.FS, snr, rng)
    z4 = e60.baseband(y)
    out = {"snr": snr, "real": False, "wrong": False}
    cands = e60.receive(z4, sf)
    for a, _ in cands:                        # first that decodes wins (a CRC would confirm it)
        ta, tb, fa, fb = a
        _, pos = e60.layout(sf)
        got = decode_powers(c, e60.symbol_powers(z4, sf, lambda p: ta + tb * p, lambda p: fa + fb * p, pos), sf, "local")
        if got is not None:
            out["real"] = bool(np.array_equal(got, m_bits))
            out["wrong"] = not out["real"]
            break
    return out


def point(args):
    name, sf, ch, snr, n = args
    seed0 = zlib.crc32(f"e63 {name} {sf} {ch} {snr}".encode()) % 100000 * 1000
    return name, sf, ch, snr, [trial(name, sf, ch, snr, seed0 + k) for k in range(n)]


# start of each walk: E60's real thresholds (ideal, fm, hf_moderate) for ldpc12, minus 3 dB
START = {4: {"ideal": -6, "fm": -6, "hf_moderate": -2}, 6: {"ideal": -11, "fm": -11, "hf_moderate": -7},
         8: {"ideal": -16, "fm": -16, "hf_moderate": -12}}


def airtime(name: str, sf: int) -> float:
    n_sym = -(-code(name).n_tx // sf) + 4 * e60.K
    return n_sym * (1 << sf) / e60.B


def run(quick: bool, codes=CODES, n_blocks=None, step=1.0):
    sfs = [4, 6] if quick else [4, 6, 8]
    chs = ["ideal", "fm"] if quick else ["ideal", "fm", "hf_moderate"]
    n = n_blocks or (10 if quick else 30)
    OUT.mkdir(parents=True, exist_ok=True)
    tag = "" if codes == CODES else "_" + "_".join(codes)
    if n_blocks or step != 1.0:
        tag += f"_n{n}_step{step:g}"
    log = open(OUT / f"run{'_quick' if quick else ''}{tag}.txt", "w")

    def say(s):
        print(s, flush=True)
        log.write(s + "\n")
        log.flush()
    say(f"E63 run: {n} blocks a point, step {step:g} dB, clock {e60.PPM} ppm, 4 Costas arrays, local levels, real sync")
    t0 = time.time()
    state = {(nm, sf, ch): {"next": START[sf][ch] - 3.0, "res": {}, "done": False}
             for nm in codes for sf in sfs for ch in chs}
    with Pool(15) as pool:
        while not all(s["done"] for s in state.values()):
            jobs = [(nm, sf, ch, s["next"], n) for (nm, sf, ch), s in state.items() if not s["done"]]
            for nm, sf, ch, snr, rs in pool.imap_unordered(point, jobs):
                s = state[(nm, sf, ch)]
                s["res"][snr] = rs
                ok, bad = sum(r["real"] for r in rs), sum(r["wrong"] for r in rs)
                say(f"  {nm:13s} SF{sf} {ch:12s} {snr:6.1f}  ok {ok:2d}/{n}  wrong {bad}")
                passed = [sum(r["real"] for r in s["res"][x]) >= 0.9 * n for x in sorted(s["res"])]
                if (len(passed) >= 2 and passed[-1] and passed[-2]) or snr >= START[sf][ch] + 12:
                    s["done"] = True
                s["next"] = snr + step
    say(f"\n{time.time() - t0:.0f} s. SNR (dB, 3 kHz, average) from which >= 90 % of {n} blocks decode "
        f"(and every higher point); airtime of one block")
    say(f"{'code':13s} {'SF':>3} {'airtime':>8} " + " ".join(f"{c:>12}" for c in chs) + "  wrong")
    for nm in codes:
        for sf in sfs:
            cells, wrong = [], 0
            for ch in chs:
                s = state[(nm, sf, ch)]
                best = None
                for x in sorted(s["res"], reverse=True):
                    if sum(r["real"] for r in s["res"][x]) >= 0.9 * n:
                        best = x
                    else:
                        break
                wrong += sum(r["wrong"] for x in s["res"] for r in s["res"][x])
                cells.append(f"{best if best is not None else 'never':>12}")
            say(f"{nm:13s} {sf:3d} {airtime(nm, sf):7.2f}s " + " ".join(cells) + f"  {wrong}")


# ---------------------------------------------------------------- false codewords

CORPUS = ["../out/live/live_*.wav", "../out/live/phone/*live_*.wav", "../out/live/morning/rec*.wav",
          "../out/live/ab_pilot/rec*.wav", "../out/live/ab_pilot/*_rec.wav"]


def _corpus_files():
    import glob
    return sorted({f for g in CORPUS for f in glob.glob(g) if "probe" not in f and not f.endswith("_ir.wav")})


def _block_powers(z4, sf, t0):
    """The data symbols' tone powers of a block starting at baseband sample t0, offset 0."""
    m = 1 << sf
    L = 2 * m
    _, pos = e60.layout(sf)
    return e60.symbol_powers(z4, sf, lambda p: t0 + p * L, lambda p: 0.0 * p, pos)


def _false(args):
    name, sf, source, n, seed = args
    import soundfile as sf_
    from scipy.signal import resample_poly
    set_code(name)
    c = code(name)
    rng = np.random.default_rng(seed)
    m = 1 << sf
    L = 2 * m
    arrays, pos = e60.layout(sf)
    span = (int(pos[-1]) + 1) * L                     # baseband samples of one block
    hits = zero = 0
    files = _corpus_files() if source != "noise" else []
    for _ in range(n):
        if source == "noise":
            z4 = e60.baseband(rng.normal(0, 1, (span // e60.FS4 + 2) * e60.FS))
            got = decode_powers(c, _block_powers(z4, sf, 0), sf, "local")
        else:
            f = files[rng.integers(len(files))]
            info = sf_.info(f)
            need = (span / e60.FS4 + 1.0) * (60 if source == "corpus_best" else 1)
            if info.duration <= need + 1:
                continue
            start = rng.uniform(0, info.duration - need - 0.5)
            x, fs = sf_.read(f, start=int(start * info.samplerate), frames=int(need * info.samplerate),
                             dtype="float32", always_2d=True)
            x = resample_poly(x[:, 0].astype(np.float64), e60.FS, fs)
            z4 = e60.baseband(x)
            t0 = 0
            if source == "corpus_best":                # where the Costas search fires hardest in 60 blocks' time
                cands = e60.receive(z4, sf, n_cand=1)
                if not cands:
                    continue
                a = cands[0][0]
                ta, tb, fa, fb = a
                got = decode_powers(c, e60.symbol_powers(z4, sf, lambda p: ta + tb * p, lambda p: fa + fb * p, pos), sf, "local")
            else:
                got = decode_powers(c, _block_powers(z4, sf, t0), sf, "local")
        if got is not None:
            # the all-zero word: what silence (every power 0, the soft bits 0 / NaN) gives;
            # a CRC with a non-zero start value rejects it, so it is counted apart
            if got.any():
                hits += 1
            else:
                zero += 1
    return name, sf, source, hits, zero, n


def false_codewords(n: int):
    OUT.mkdir(parents=True, exist_ok=True)
    log = open(OUT / "false.txt", "w")

    def say(s):
        print(s, flush=True)
        log.write(s + "\n")
        log.flush()
    say(f"E63 false codewords: valid codewords decoded from blocks that hold none (local levels, 50 iterations)")
    jobs = []
    for name in CODES:
        for sf in (4, 6):
            for source, k in (("noise", n), ("corpus", n), ("corpus_best", max(n // 20, 50))):
                per = max(1, k // 15)
                jobs += [(name, sf, source, per, zlib.crc32(f"{name}{sf}{source}{i}".encode())) for i in range(15)]
    tot: dict = {}
    t0 = time.time()
    with Pool(15) as pool:
        for name, sf, source, hits, zero, cnt in pool.imap_unordered(_false, jobs):
            h, z, c = tot.get((name, sf, source), (0, 0, 0))
            tot[(name, sf, source)] = (h + hits, z + zero, c + cnt)
    say(f"{time.time() - t0:.0f} s")
    say(f"{'code':13s} {'SF':>3} {'source':12s} {'valid':>6} {'zero':>6} {'of':>7}   (valid = a non-zero codeword)")
    for (name, sf, source), (h, z, c) in sorted(tot.items()):
        say(f"{name:13s} {sf:3d} {source:12s} {h:6d} {z:6d} {c:7d}")


def main():
    mode = sys.argv[1] if len(sys.argv) > 1 else "run"
    if mode == "bpsk":
        bpsk()
    elif mode == "run":
        codes = CODES
        if "--codes" in sys.argv:
            codes = tuple(sys.argv[sys.argv.index("--codes") + 1].split(","))
        arg = lambda k, d: type(d)(sys.argv[sys.argv.index(k) + 1]) if k in sys.argv else d
        run("--quick" in sys.argv, codes, arg("--n", 0) or None, arg("--step", 1.0))
    elif mode == "false":
        false_codewords(int(sys.argv[2]) if len(sys.argv) > 2 else 3000)


if __name__ == "__main__":
    main()
