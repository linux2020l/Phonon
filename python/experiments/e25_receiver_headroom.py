"""E25: how much could a better receiver (a neural one, DeepRx-like) still win on the
measured live channel? A go / no-go measurement BEFORE training anything.

The same ten live air-1024qam transmissions as E23 (2026-11-27 morning, laptop -> S23+,
left speaker; payload known, so every sent point is known). For every data point the
receiver equalized (z) and the point that was sent (s), the error z - s is split into
what a receiver could still remove and what it cannot:

  tx floor     the CLEAN transmitter output (the same .wav, no speaker, no room) through
               the same receiver: PAPR clipping noise of the transmitter itself. No
               receiver removes it (only the transmitter can, B7).
  receiver     today's receiver (RX-8) on the recording: E23's effective SNR.
  genie        the channel re-estimated from the SENT points themselves (data-aided,
               leave-one-out: the estimate at a point never uses that point), smoothed
               over a small window of neighbouring symbols and carriers. This is the
               "perfect channel estimate" bound: what better channel estimation,
               equalization and tracking (the part DeepRx learns) could reach.
  + ISI/ICI    a linear canceller on top: the residual regressed on the neighbouring
               sent points (previous / next symbol on the carrier, the adjacent
               carriers): leakage between NEIGHBOURS only (clock, Doppler). Echo beyond
               the prefix leaks every carrier of the previous symbol into every carrier,
               which this cannot see: part 2 measures that.

And the shape of what is left (a neural network only helps if it is NOT plain Gaussian):
  kurtosis     E|e|^4 / (E|e|^2)^2 of the residual per carrier: 2 for Gaussian noise,
               more = impulsive (dropouts, clicks).
  compression  gain and error of the outer points vs the inner ones (speaker AM/AM).

Every SNR is turned into "would it decode" with E23's BICM information and its GAP
(calibrated on the same runs: 1024QAM 2/3 decodes at info/bit >= 2/3 + GAP).

Part 2 (--echo): the recording against the clean transmitter output in TIME, the whole
room path measured, to find out what the error the grid part cannot remove is. Result
(DESIGN E25): it is the echo beyond the 18 ms usable prefix (late energy -27 dB): the
echo alone, without any noise, leaves the receiver the same SNR as the recording does, in
every band. Linear and deterministic, so a receiver that knows the long impulse response
and the neighbouring symbols can cancel it; a better channel estimate (genie +0.5 dB) or
a non-linear model cannot.

    python experiments/e25_receiver_headroom.py          # grid part, ~3 min (all cores) -> out/e25/run.txt
    python experiments/e25_receiver_headroom.py --echo   # time part, ~1 min (all cores) -> out/e25/echo.txt
"""
from __future__ import annotations

import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(ROOT / "experiments"))
import e23_bit_loading as e23          # noqa: E402  (RUNS, block_points, MI table)

OUT = ROOT.parent / "out" / "e25"
GAP = 0.098                            # E23 (out/e23/run.txt)
RATE = 2 / 3
WINDOWS = [(99, 0), (2, 0), (1, 1), (2, 2), (1, 4), (4, 4)]   # (+-symbols, +-carriers)


def grids(pairs, pos, n_sym, n_car):
    """Per block: Z (received, common gain removed) and S (sent) on the (symbol, carrier)
    grid, NaN at pilots."""
    g = sum(np.vdot(s, z) for z, s in pairs) / sum(np.vdot(s, s) for _, s in pairs)
    out = []
    for z, s in pairs:
        Z = np.full((n_sym, n_car), np.nan + 0j)
        S = np.full((n_sym, n_car), np.nan + 0j)
        n = len(z)
        Z[pos[0][:n], pos[1][:n]] = z / g
        S[pos[0][:n], pos[1][:n]] = s
        out.append((Z, S))
    return out


def _box_sum(a, wt, wc):
    """Sum of a (n_sym, n_car) over the window +-wt symbols, +-wc carriers (zero-padded)."""
    from scipy.ndimage import uniform_filter
    k = (2 * min(wt, a.shape[0]) + 1, 2 * wc + 1)
    # uniform_filter averages; times the window size = sum. mode constant = zero padding.
    re = uniform_filter(a.real, k, mode="constant") * k[0] * k[1]
    im = uniform_filter(a.imag, k, mode="constant") * k[0] * k[1] if np.iscomplexobj(a) else 0
    return re + 1j * im if np.iscomplexobj(a) else re


def genie(Z, S, wt, wc):
    """Data-aided channel at every point from its neighbours only (leave-one-out LS:
    h = sum(z s*) / sum(|s|^2) over the window minus the point itself); the residual."""
    ok = np.isfinite(Z)
    zs = np.where(ok, Z * np.conj(S), 0)
    ss = np.where(ok, np.abs(S) ** 2, 0)
    num = _box_sum(zs, wt, wc) - zs
    den = _box_sum(ss, wt, wc) - ss
    with np.errstate(invalid="ignore", divide="ignore"):
        h = num / den
    return np.where(ok & (den > 0), Z - h * S, np.nan)


def shift(a, dt, dc):
    """a moved by (dt, dc) with NaN fill: shift(S, 1, 0)[t, c] = S[t - 1, c]."""
    out = np.full_like(a, np.nan)
    n0, n1 = a.shape
    src = a[max(0, -dt):n0 - max(0, dt), max(0, -dc):n1 - max(0, dc)]
    out[max(0, dt):max(0, dt) + src.shape[0], max(0, dc):max(0, dc) + src.shape[1]] = src
    return out


NEIGHBOURS = [(1, 0), (-1, 0), (0, 1), (0, -1)]   # previous / next symbol, lower / upper carrier


def cancel(res, gr, car_band):
    """Linear ISI / ICI canceller: per band of carriers, the residual regressed (complex
    LS) on the neighbouring SENT points; returns the residuals after cancelling. Fit and
    measured on alternate blocks (two-fold) so it cannot fit the noise."""
    out = [r.copy() for r in res]
    for band in np.unique(car_band):
        cols = car_band == band
        for fold in (0, 1):
            X, y = [], []
            for i, ((_, S), r) in enumerate(zip(gr, res)):
                if i % 2 != fold:
                    continue
                f = np.stack([shift(S, *d)[:, cols] for d in NEIGHBOURS], -1).reshape(-1, len(NEIGHBOURS))
                rr = r[:, cols].ravel()
                ok = np.isfinite(rr) & np.all(np.isfinite(f), 1)
                X.append(f[ok]); y.append(rr[ok])
            X, y = np.concatenate(X), np.concatenate(y)
            w = np.linalg.lstsq(X, y, rcond=None)[0]
            for i, ((_, S), r) in enumerate(zip(gr, res)):
                if i % 2 == fold:
                    continue          # apply to the OTHER fold
                f = np.stack([shift(S, *d)[:, cols] for d in NEIGHBOURS], -1)
                sub = out[i][:, cols]
                est = np.nan_to_num(f) @ w
                out[i][:, cols] = sub - est
    return out


def per_carrier_snr(res, gr, n_car):
    err = np.zeros(n_car)
    sig = np.zeros(n_car)
    for r, (_, S) in zip(res, gr):
        ok = np.isfinite(r)
        err += np.where(ok, np.abs(r) ** 2, 0).sum(0)
        sig += np.where(ok, np.abs(S) ** 2, 0).sum(0)
    with np.errstate(divide="ignore", invalid="ignore"):
        return 10 * np.log10(sig / err)


def analyze_run(run):
    from imgsound import pipeline
    from imgsound.modem import get_modem
    label, result, pairs, note, pos, chans = e23.block_points(run)
    if pairs is None:
        return {"label": label, "result": result, "note": note}
    m = get_modem(e23.MODEM)
    n_car = len(m.carriers)
    params = pipeline.ProtocolParams(modem=e23.MODEM, interleave_depth=run[3])
    n_sym = m.n_symbols(params.block_bytes)
    gr = grids(pairs, pos, n_sym, n_car)
    out = {"label": label, "result": result, "note": note}
    out["receiver"] = per_carrier_snr([Z - S for Z, S in gr], gr, n_car)

    # clean transmitter output through the same receiver: the TX floor
    clean = pipeline.transmit(np.random.default_rng(42).bytes(30000),
                              params=pipeline.ProtocolParams(modem=e23.MODEM, interleave_depth=run[3]))
    _, _, cpairs, _, _, _ = e23.block_points(run, audio=np.concatenate([np.zeros(24000), clean, np.zeros(24000)]))
    cg = grids(cpairs, pos, n_sym, n_car)
    out["tx floor"] = per_carrier_snr([Z - S for Z, S in cg], cg, n_car)

    best, best_w = None, None
    for wt, wc in WINDOWS:
        res = [genie(Z, S, wt, wc) for Z, S in gr]
        snr = per_carrier_snr(res, gr, n_car)
        out[f"genie {wt},{wc}"] = snr
        if best is None or np.nanmedian(snr) > np.nanmedian(out[best]):
            best, best_res, best_w = f"genie {wt},{wc}", res, (wt, wc)
    out["best genie"] = best
    hz = m.carriers * m.profile.spacing_hz
    band = np.minimum((hz // 2000).astype(int), 9)
    canc = cancel(best_res, gr, band)
    out["+ ISI/ICI"] = per_carrier_snr(canc, gr, n_car)

    # shape of the residual after the genie
    r = np.concatenate([x[np.isfinite(x)] for x in best_res])
    a = np.concatenate([np.abs(S[np.isfinite(x)]) for x, (_, S) in zip(best_res, gr)])
    kurt = []
    for c in range(n_car):
        e = np.concatenate([x[:, c][np.isfinite(x[:, c])] for x in best_res])
        if len(e) > 20:
            kurt.append(np.mean(np.abs(e) ** 4) / np.mean(np.abs(e) ** 2) ** 2)
    out["kurtosis"] = np.array(kurt)
    # compression: radial gain and error power vs |s| (quintiles of the sent amplitude)
    zz = np.concatenate([Z[np.isfinite(x)] for x, (Z, _) in zip(best_res, gr)])
    ss = np.concatenate([S[np.isfinite(x)] for x, (_, S) in zip(best_res, gr)])
    edges = np.quantile(a, [0, .2, .4, .6, .8, 1])
    comp = []
    for lo, hi in zip(edges[:-1], edges[1:]):
        k = (a >= lo) & (a <= hi)
        comp.append((float(np.mean(a[k])), float(np.real(np.vdot(ss[k], zz[k]) / np.vdot(ss[k], ss[k]))),
                     float(-10 * np.log10(np.mean(np.abs(r[k]) ** 2)))))   # error vs MEAN power
    out["compression"] = comp
    out["window"] = best_w
    return out


# --- part 2 (--echo): the recording against the CLEAN transmitter output, in time --------
#
# The grid part above found an error that does not depend on the playback level (the
# +3 dB and -6 dB runs have the same SNR): not noise but something the signal makes
# itself. The candidate is echo longer than the cyclic prefix (air: 20 ms, 18 ms usable),
# which leaks every carrier of the previous symbol into this one: Gaussian-looking and
# invisible to a per-carrier channel estimate. Here the whole room path is measured:
#   1. the recording is put on the clean signal's timeline (the phone's clock: delay
#      tracked every 0.125 s against the predicted recording, windowed-sinc resampling;
#      _align);
#   2. one long impulse response h (H1 estimate, Welch cross-spectrum, 0.68 s window)
#      from clean to recorded;
#   3. linear SNR per band: the part h * clean explains vs what is left (noise, the
#      room changing, anything non-linear): a receiver cannot beat this one;
#   4. the receiver on SYNTHETIC audio: clean * h (the echo alone, no noise) and clean *
#      h cut at the usable prefix: the SNR the echo alone leaves the receiver.

SR_ = 48000
H_PRE, H_LEN = 512, 16000   # impulse response taps kept: 10.7 ms before the main path, 333 ms after
WARP_ITER = 3


def _track(ref, y, chunk, curve, search):
    """Delay (y index - ref index) every chunk / 2 samples: cross-correlation of each
    chunk of `ref` with y around the current guess `curve`, parabolic sub-sample peak."""
    from scipy.signal import correlate
    t, d = [], []
    for p in range(0, len(ref) - chunk, chunk // 2):
        seg = ref[p:p + chunk]
        if np.std(seg) < 1e-4:
            continue                       # silence (lead / gaps)
        lo = p + int(round(curve[p + chunk // 2])) - search
        if lo < 0 or lo + chunk + 2 * search > len(y):
            continue
        c = np.abs(correlate(y[lo:lo + chunk + 2 * search], seg, mode="valid", method="fft"))
        k = int(np.argmax(c))
        if 0 < k < len(c) - 1:
            a, b, e = c[k - 1], c[k], c[k + 1]
            k = k + 0.5 * (a - e) / (a - 2 * b + e)
        t.append(p + chunk / 2)
        d.append(lo + k - p)
    return np.array(t), np.array(d)


def _fit_h(x, yw):
    """H1 estimate of the path x -> yw (Welch, 0.68 s), as taps -H_PRE .. H_LEN - 1."""
    from scipy.signal import csd, welch
    f, pxy = csd(x, yw, SR_, nperseg=32768)          # scipy: E[conj(X) Y]
    _, pxx = welch(x, SR_, nperseg=32768)
    H = np.where((f >= 250) & (f <= 20200), pxy / np.maximum(pxx, 1e-30), 0)
    return np.roll(np.fft.irfft(H, n=32768), H_PRE)[: H_PRE + H_LEN]


def _apply(x, h):
    from scipy.signal import fftconvolve
    return fftconvolve(x, h)[H_PRE: H_PRE + len(x)]


def _align(x, y):
    """Put y on x's timeline. The phone's clock is not linear (DESIGN E16), and plain
    cross-correlation in a reverberant room jumps between paths (+-2.5 samples from one
    0.5 s chunk to the next), so: a straight line through a coarse track first, then
    WARP_ITER rounds of (impulse response from the warped audio -> track again against
    the PREDICTED recording x * h, which has the room's echoes in it: one clear peak ->
    a smoothed curve). Returns (y warped, h, scatter of the last track in samples)."""
    from scipy.signal import correlate
    from imgsound.doppler import read_sinc
    n0 = min(len(x), 3 * SR_)
    d0 = int(np.argmax(np.abs(correlate(y[: n0 + 3 * SR_], x[:n0], mode="valid", method="fft"))))
    idx = np.arange(len(x))
    t, d = _track(x, y, 24000, np.full(len(x), float(d0)), 2400)
    line = np.polyfit(t, d, 1)
    keep = np.abs(d - np.polyval(line, t)) < 4
    curve = np.polyval(np.polyfit(t[keep], d[keep], 1), idx)
    for _ in range(WARP_ITER):
        yw = read_sinc(y, idx + curve)
        h = _fit_h(x, yw)
        t, d = _track(_apply(x, h), y, 12000, curve, 48)
        d = np.convolve(np.pad(d, 1, mode="edge"), np.ones(3) / 3, "valid")
        curve = np.interp(idx, t, d)
    yw = read_sinc(y, idx + curve)
    return yw, _fit_h(x, yw), float(np.median(np.abs(np.diff(d)))), curve


def _band_power(sig, edges):
    """Power per band, the Doppler pilot's notch (its tone, which no fixed path predicts:
    the phone's clock moves it) left out."""
    from scipy.signal import welch
    from imgsound.modem_ofdm import PILOT_NOTCH_HZ
    f, p = welch(sig, SR_, nperseg=4096)
    p = np.where((f > PILOT_NOTCH_HZ[0] - 100) & (f < PILOT_NOTCH_HZ[1] + 100), 0, p)
    return np.array([p[(f >= lo) & (f < hi)].sum() for lo, hi in zip(edges[:-1], edges[1:])])


def echo_run(run):
    from imgsound import pipeline
    from imgsound.modem import get_modem
    label = run[2]
    m = get_modem(e23.MODEM)
    p = m.profile
    usable = p.cp - p.backoff
    x = pipeline.transmit(np.random.default_rng(42).bytes(30000),
                          params=pipeline.ProtocolParams(modem=e23.MODEM, interleave_depth=run[3]))
    y = e23.run_audio(run)
    yw, h, jitter, curve = _align(x, y)
    ppm = 1e6 * np.polyfit(np.arange(len(x)), curve, 1)[0]
    main = int(np.argmax(np.abs(h)))
    e = h ** 2
    # energy after the usable prefix (counted from the main path), and the decay
    late = e[main + usable:].sum() / e.sum()
    decay = [10 * np.log10(e[main + a: main + b].sum() / e.sum() + 1e-20)
             for a, b in ((0, 96), (96, usable), (usable, 2400), (2400, 4800), (4800, 9600), (9600, H_LEN))]
    yhat = _apply(x, h)
    r = yw - yhat
    edges = np.array([300] + list(range(2000, 20001, 2000)))   # the carriers start at 300 Hz
    lin_snr = 10 * np.log10(_band_power(yhat, edges) / _band_power(r, edges))
    # echo-only audio through the real receiver
    pad = np.zeros(24000)
    h_cut = h.copy()
    h_cut[main + usable:] = 0
    out = {"label": label, "ppm": ppm, "jitter": jitter, "late": late, "decay": decay,
           "lin_snr": lin_snr, "main": main - H_PRE}
    n_car = len(m.carriers)
    params = pipeline.ProtocolParams(modem=e23.MODEM, interleave_depth=run[3])
    n_sym = m.n_symbols(params.block_bytes)
    _, _, pairs, _, pos, _ = e23.block_points(run)          # today's receiver on the recording
    if pairs is not None:
        gr = grids(pairs, pos, n_sym, n_car)
        out["receiver"] = per_carrier_snr([Z - S for Z, S in gr], gr, n_car)
    for name, hh in (("echo", h), ("echo cut", h_cut)):
        sim = _apply(x, hh)
        sim *= 0.3 / np.max(np.abs(sim))
        _, res, pairs, note, pos, _ = e23.block_points(run, audio=np.concatenate([pad, sim, pad]))
        if pairs is None:
            out[name] = None
            out[name + " result"] = f"{res} ({note})"
            continue
        gr = grids(pairs, pos, n_sym, n_car)
        out[name] = per_carrier_snr([Z - S for Z, S in gr], gr, n_car)
        out[name + " result"] = res
    return out


def main_echo():
    OUT.mkdir(parents=True, exist_ok=True)
    with ProcessPoolExecutor(len(e23.RUNS)) as ex:
        got = list(ex.map(echo_run, e23.RUNS))
    from imgsound.modem import get_modem
    m = get_modem(e23.MODEM)
    hz = m.carriers * m.profile.spacing_hz
    usable_ms = (m.profile.cp - m.profile.backoff) / SR_ * 1000
    print(f"room impulse response from the clean signal (usable prefix {usable_ms:.0f} ms):")
    print("  energy (dB of the total) at 0-2 ms, 2 ms-prefix, prefix-50 ms, 50-100, 100-200, 200-333 ms;")
    print("  clock: ppm and the delay curve's scatter (samples)")
    for o in got:
        print(f"  {o['label']:22} " + " ".join(f"{v:6.1f}" for v in o["decay"])
              + f"   late {10 * np.log10(o['late']):6.1f} dB   {o['ppm']:+6.1f} ppm  +-{o['jitter']:.2f}")
    # A real room decays; an impulse response that stays flat at -25..-35 dB out to 333 ms
    # is the alignment smearing (the phone's clock not followed), not the room. Only runs
    # whose response decays below -35 dB after 100 ms go into the budget.
    good = [o for o in got if max(o["decay"][4:]) < -35 and o["echo"] is not None
            and "receiver" in o]
    print("\nusable alignment (response below -35 dB after 100 ms): "
          + ", ".join(o["label"] for o in good))
    print("per 2 kHz band, median over those runs (dB): today's receiver; the echo ALONE through")
    print("the receiver; the echo cut at the prefix (+ tx floor); the linear residual (noise,")
    print("motion, non-linear); what both leave without the echo")
    print(f"  {'band kHz':9} {'receiver':>9} {'echo only':>10} {'echo cut':>9} {'linear':>7} {'no echo':>8}")
    for i, lo in enumerate(range(0, 20000, 2000)):
        k = (hz >= lo) & (hz < lo + 2000)
        if not k.any() or not good:
            continue
        rx = np.nanmedian(np.concatenate([o["receiver"][k] for o in good]))
        ec = np.nanmedian(np.concatenate([o["echo"][k] for o in good]))
        cu = np.nanmedian(np.concatenate([o["echo cut"][k] for o in good]))
        ln = np.median([o["lin_snr"][i] for o in good])
        rest = -10 * np.log10(10 ** (-ln / 10) + 10 ** (-cu / 10))
        print(f"  {lo // 1000:2}-{lo // 1000 + 2:<6} {rx:9.1f} {ec:10.1f} {cu:9.1f} {ln:7.1f} {rest:8.1f}")
    print("\nper run, median over carriers (dB): echo only / echo cut at the prefix; results")
    for o in got:
        cell = lambda k: f"{np.nanmedian(o[k]):6.1f}" if o[k] is not None else "     -"
        print(f"  {o['label']:22} {cell('echo')} {cell('echo cut')}   "
              f"{o['echo result']} / {o['echo cut result']}")
    np.savez(OUT / "echo.npz", **{f"{o['label']}|{k}": np.asarray(o[k], dtype=float)
                                   for o in got for k in ("decay", "lin_snr", "echo", "echo cut")
                                   if o[k] is not None})


def info_per_bit(tab, snr):
    ok = np.isfinite(snr)
    return float(np.mean(e23._mi(tab, 10, np.clip(snr[ok], -10, 50))) / 10)


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    with ProcessPoolExecutor(len(e23.RUNS)) as ex:
        got = list(ex.map(analyze_run, e23.RUNS))
    print("building the BICM information table ...", flush=True)
    tab = e23.qam_mi_table()
    need = RATE + GAP
    keys = ["tx floor", "receiver"] + [f"genie {wt},{wc}" for wt, wc in WINDOWS] + ["+ ISI/ICI"]
    print(f"\nmedian effective SNR per carrier, dB (1024QAM 2/3 decodes at info/bit >= {need:.3f}):")
    print(f"  {'run':22} {'result':16} " + " ".join(f"{k:>10}" for k in keys))
    rows = []
    for o in got:
        if "receiver" not in o:
            print(f"  {o['label']:22} {o['result']:16} {o['note']}")
            continue
        print(f"  {o['label']:22} {o['result'][:16]:16} "
              + " ".join(f"{np.nanmedian(o[k]):10.1f}" for k in keys))
        rows.append(o)
    print("\n1024QAM info per bit (would it decode?):")
    print(f"  {'run':22} {'receiver':>14} {'genie':>14} {'+ ISI/ICI':>14} {'tx floor':>14}  window")
    n_ok = {k: 0 for k in ("receiver", "genie", "+ ISI/ICI", "tx floor")}
    for o in rows:
        vals = {"receiver": o["receiver"], "genie": o[o["best genie"]],
                "+ ISI/ICI": o["+ ISI/ICI"], "tx floor": o["tx floor"]}
        cells = []
        for k, v in vals.items():
            ib = info_per_bit(tab, v)
            n_ok[k] += ib >= need
            cells.append(f"{ib:.3f} {'yes' if ib >= need else 'NO ':>3}")
        print(f"  {o['label']:22} " + " ".join(f"{c:>14}" for c in cells) + f"  +-{o['window']}")
    print("  decodes: " + ", ".join(f"{k} {v}/{len(rows)}" for k, v in n_ok.items()))
    print("\nper 2 kHz band, median dB (receiver -> genie -> + ISI/ICI), all runs pooled:")
    from imgsound.modem import get_modem
    m = get_modem(e23.MODEM)
    hz = m.carriers * m.profile.spacing_hz
    for lo in range(0, 20000, 2000):
        k = (hz >= lo) & (hz < lo + 2000)
        if not k.any():
            continue
        v = np.nanmedian(np.concatenate([o["receiver"][k] for o in rows]))
        g = np.nanmedian(np.concatenate([o[o["best genie"]][k] for o in rows]))
        c = np.nanmedian(np.concatenate([o["+ ISI/ICI"][k] for o in rows]))
        t = np.nanmedian(np.concatenate([o["tx floor"][k] for o in rows]))
        print(f"  {lo / 1000:4.0f}-{(lo + 2000) / 1000:<4.0f} kHz  {v:5.1f} ->{g:5.1f} -> {c:5.1f}"
              f"   (tx floor {t:5.1f})")
    print("\nresidual shape after the genie (Gaussian: kurtosis 2.0; per carrier median / p90);")
    print("gain and error power (dB vs the mean point power) of the inner, middle, outer fifth")
    print("of the sent points (speaker compression: outer gain < 1, outer error larger):")
    for o in rows:
        k = o["kurtosis"]
        comp = "  ".join(f"|s| {a:.2f}: gain {g:.3f} err {-s:5.1f} dB" for a, g, s in o["compression"][::2])
        print(f"  {o['label']:22} kurt {np.median(k):4.2f} / {np.percentile(k, 90):4.2f}   {comp}")
    np.savez(OUT / "e25.npz", **{f"{o['label']}|{k}": o[k] for o in rows for k in keys})


if __name__ == "__main__":
    main_echo() if "--echo" in sys.argv else main()
