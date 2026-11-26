"""E18 (REVIEW-2026-11-26, from DVB-T2): Active Constellation Extension for BPSK / QPSK.

Today (B7) the transmitter clips the peaks and filters out what lands outside the band:
the clipping noise that lands ON the carriers stays (it costs a little SNR). ACE keeps the
part of that noise which pushes a data point AWAY from the decision boundaries (for BPSK /
QPSK: the same sign and a larger magnitude on each axis) and removes the rest, so the
same peak level comes with points that are only ever further from the boundary. Pilots
stay exact (the receiver estimates the channel from them). TRANSMITTER ONLY: the receiver
is unchanged; any PAPR handling is compatible (PROTOCOL 6.3).

Measured: LDPC rate-1/2 codeword error rate at EQUAL PEAK POWER (what a radio's limiter or a
speaker allows): noise relative to a full-scale sine, after the transmitter's final clip.
Variants: no PAPR reduction (RMS 0.3), clip + filter at 6 / 5 / 4 dB (today: 6), ACE at
6 / 5 / 4 dB, and ACE finished by clip + filter (acef). Also the out-of-band power.

    python experiments/e18_ace.py              # ~2-3 min -> out/e18/
"""
import json
import sys
import time
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np
from scipy.fft import irfft, rfft

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from imgsound import fec, ldpc, modem_ofdm  # noqa: E402

OUT = Path(__file__).resolve().parents[2] / "out" / "e18"
K = ldpc.CODES["ldpc12"]
DEPTH = 4


class AceModem(modem_ofdm.OfdmModem):
    """OfdmModem whose PAPR reduction is ACE instead of clip + filter."""

    def __init__(self, profile, modulation, papr_db, iterations=6, finish=False):
        super().__init__(profile, modulation, papr_db)
        self.iterations = iterations
        # finish: end with today's clip + filter passes, so that the last step is the
        # same band filter as "clip" (without it the final hard clip spreads the
        # regrown peaks out of the band: 6-8 dB more out-of-band power).
        self.finish = finish

    def modulate_block(self, data: bytes) -> np.ndarray:
        p = self.profile
        n_sym = self.n_symbols(len(data))
        n_bits = self._bits_in(n_sym)
        padded = np.frombuffer(data, np.uint8).copy()
        padded.resize(-(-n_bits // 8))
        bits = np.unpackbits(padded ^ self._scrambler(len(padded)))[:n_bits]
        mask = self._pilot_mask(n_sym)
        grid = np.zeros((n_sym, len(self.carriers)), complex)
        grid[~mask] = self._map(bits)
        grid[mask] = self._pilot_values(n_sym)[mask]
        scale = 10 ** (-self.papr_db / 20) * p.fft_size / np.sqrt(2 * len(self.carriers))
        x0 = grid.copy()
        g = grid.copy()
        for _ in range(self.iterations):
            spec = np.zeros((n_sym, p.fft_size // 2 + 1), complex)
            spec[:, self.carriers] = g
            body = irfft(spec, n=p.fft_size, axis=1) * scale
            body = np.clip(body, -1.0, 1.0)
            c = rfft(body, axis=1)[:, self.carriers] / scale
            # keep only outward moves of the data points (per axis, same sign, larger)
            re = np.where((np.sign(c.real) == np.sign(x0.real)) & (np.abs(c.real) > np.abs(x0.real)),
                          c.real, x0.real)
            im = np.where((np.sign(c.imag) == np.sign(x0.imag)) & (np.abs(c.imag) > np.abs(x0.imag)),
                          c.imag, x0.imag) if self.modulation != "bpsk" else np.zeros_like(re)
            g = np.where(mask, x0, re + 1j * im)
        spec = np.zeros((n_sym, p.fft_size // 2 + 1), complex)
        spec[:, self.carriers] = g
        body = irfft(spec, n=p.fft_size, axis=1) * scale
        if self.finish:
            body = self._reduce_papr(body)
        sym = np.concatenate([body[:, -p.cp:], body], axis=1)
        return np.clip(sym.ravel(), -1.0, 1.0)


def make(profile, mod, variant):
    prof = modem_ofdm.PROFILES[profile]
    if variant == "none":
        return modem_ofdm.OfdmModem(prof, mod, None)
    kind, db = variant.split()
    if kind == "clip":
        return modem_ofdm.OfdmModem(prof, mod, float(db))
    return AceModem(prof, mod, float(db), finish=(kind == "acef"))


def trial(args):
    profile, mod, variant, peak_snr_db, seed = args
    rng = np.random.default_rng(seed)
    m = make(profile, mod, variant)
    msgs = [rng.integers(0, 256, K // 8, dtype=np.uint8).tobytes() for _ in range(DEPTH)]
    block = fec.interleave([ldpc.encode(x, K) for x in msgs])
    x = m.modulate_block(block)
    # peak reference: a full-scale sine has power 0.5; SNR in 3 kHz of the 24 kHz band
    n0 = 0.5 / 10 ** (peak_snr_db / 10) * (24000 / 3000)
    pad = np.zeros(4000)
    y = np.concatenate([pad, x, pad]) + rng.normal(0, np.sqrt(n0), len(x) + 8000)
    d = m.demodulate_block(y, 4000, len(block))
    rows = fec.deinterleave_values(np.arange(len(block)), DEPTH)
    llr = d.llr.reshape(len(block), 8)
    cw = np.stack([llr[r].ravel() for r in rows])
    out = ldpc.decode(cw, K)
    bad = sum(res[0] != msg for res, msg in zip(out, msgs))
    papr = 10 * np.log10(np.max(x ** 2) / np.mean(x ** 2))
    spec = np.abs(np.fft.rfft(x)) ** 2
    f = np.fft.rfftfreq(len(x), 1 / 48000)
    lo, hi = m.profile.band_hz
    oob = ((f < lo - 200) | (f > hi + 200)) & (f > 50)
    oob_db = 10 * np.log10(spec[oob].sum() / spec[(f >= lo) & (f <= hi)].sum())
    return profile, mod, variant, peak_snr_db, bad, DEPTH, (papr, oob_db)


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    # Peak SNR grids around each mode's threshold (air spreads its power over 20 kHz,
    # the SNR is quoted in 3 kHz: it needs ~8 dB more than narrow).
    cases = {("narrow", "qpsk"): (1.0, 2.0, 3.0, 4.0, 5.0), ("narrow", "bpsk"): (-2.0, -1.0, 0.0, 1.0, 2.0),
             ("air", "qpsk"): (13.0, 14.0, 15.0, 16.0, 17.0)}
    variants = ("none", "clip 6", "clip 5", "clip 4", "ace 6", "ace 5", "ace 4",
                "acef 6", "acef 5", "acef 4")
    trials = 64
    jobs = [(pr, mo, v, snr, 500 + t) for (pr, mo), snrs in cases.items() for v in variants
            for snr in snrs for t in range(trials)]
    print(f"E18: {len(jobs)} blocks (expected ~2-3 min)")
    t0 = time.time()
    agg = {}
    with ProcessPoolExecutor() as pool:
        for pr, mo, v, snr, bad, n, papr in pool.map(trial, jobs, chunksize=8):
            a = agg.setdefault((pr, mo, v, snr), [0, 0, []])
            a[0] += bad
            a[1] += n
            a[2].append(papr)
    print(f"({time.time() - t0:.0f} s)\n{'mode':13} {'variant':8} " +
          "  ".join(f"peak SNR {s:4.1f}" for s in (0, 1, 2)))
    table = []
    for (pr, mo) in cases:
        for v in variants:
            cells = []
            for snr in cases[(pr, mo)]:
                bad, n, paprs = agg[(pr, mo, v, snr)]
                cells.append(f"{snr:4.1f}: {bad / n:5.3f}")
                table.append(dict(mode=f"{pr}-{mo}", variant=v, peak_snr_db=snr,
                                  fer=bad / n, papr_db=float(np.mean([q[0] for q in paprs])),
                                  oob_db=float(np.mean([q[1] for q in paprs]))))
            q = agg[(pr, mo, v, cases[(pr, mo)][0])][2]
            print(f"{pr + '-' + mo:13} {v:8} " + "  ".join(cells)
                  + f"   PAPR {np.mean([a[0] for a in q]):4.1f} dB, out of band {np.mean([a[1] for a in q]):5.1f} dB")
    (OUT / "e18.json").write_text(json.dumps(table, indent=1), encoding="utf-8")


if __name__ == "__main__":
    main()
