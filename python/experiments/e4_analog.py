"""Experiment E4 (DESIGN 6.1): pseudo-analog image body (SoftCast-like) vs our digital chain.

NOT part of the protocol: no modem id, no header bits; everything lives in this file.

Idea
----
Digital (WebP + FEC) gives the full picture above a threshold SNR and nothing below
it (the "cliff"). An analog body degrades gracefully: the picture's DCT
coefficients are sent directly as OFDM carrier amplitudes, with no quantisation
and no FEC, so channel noise becomes picture noise, a little at high SNR and more
at low SNR, but there is always a picture.

Transmitter
  1. Picture at 320x240 (as compare.py), YCbCr; grey = Y only, colour = Y + Cb/Cr
     at 160x120 (4:2:0). Each plane minus its mean, 2D DCT over the whole plane.
  2. Chunks: each DCT plane is cut along both axes at 0, 1, 2, 4, 8, ... (log-spaced,
     since image spectra fall roughly as a power of the frequency). Per chunk the
     variance lambda is measured and quantised to a 6-bit code (1.5 dB steps).
  3. Bandwidth: the body has room for a fixed number of real values (--body-s).
     Chunks are sent in order of decreasing variance until it is full; the rest is
     dropped (the receiver sets it to 0: blur, not noise).
  4. Power: coefficient x of chunk i is sent as g_i * x with g_i ~ lambda_i^(-1/4)
     (SoftCast's MSE-optimal allocation for a fixed total power).
  5. Real values in pairs -> complex carrier values, spread over the whole body by
     a fixed pseudo-random permutation (a fade or a dropout becomes noise scattered
     over the picture instead of a missing band of frequencies).
  6. OFDM exactly as the data modem (our profile, scattered pilots, prefix, PAPR
     clipping), plus one known QPSK training symbol every TRAIN_EVERY symbols
     (measures the noise per carrier, which the receiver's LLSE estimate needs).
  7. The metadata (size, plane means, 6-bit chunk codes, ~60-200 bytes) is sent
     DIGITALLY by our normal pipeline with a robust modem, before the body. It is
     decoded through the same channel; if it is lost, there is no picture.

Receiver
  Metadata via pipeline.receive; body: preamble -> OFDM blocks with the modem's own
  channel estimation (OfdmModem.demodulate_block, its equalized points captured),
  noise per carrier from the training symbols, LLSE per coefficient:
      x_hat = g lambda / (g^2 lambda + sigma^2) * y
  then inverse DCT. Nothing is decided, so nothing "fails" except sync/metadata.

Compared with the digital chain on the same channel and SNR (peak reference, as
compare.py: a radio limits the peak), 30 ppm clock error, PSNR and SSIM.

Run from python/ (prints the plan with a run-time estimate):
    & $py experiments/e4_analog.py --band narrow     # FM radio channel, ~5-10 min
    & $py experiments/e4_analog.py --band air        # fast acoustics, measured rooms
    & $py experiments/e4_analog.py --band narrow --quick   # 2 SNRs, smoke test
Pictures of every case go to out/e4/<band>/ (contact sheet: sheet.png).
"""
import argparse
import sys
import time
from concurrent.futures import ProcessPoolExecutor
from dataclasses import dataclass, replace
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw
from scipy.fft import dctn, idctn
from scipy.ndimage import convolve1d, gaussian_filter

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from imgsound import channel, image_codec, modem_ofdm, pipeline, sync  # noqa: E402

ROOT = HERE.parents[1]
FS = 48000
REF_SIZE = (320, 240)
TRAIN_EVERY = 16          # one known symbol in 16: ~6 % of the body
BLOCK_SYMBOLS = 48        # demodulated in blocks (timing tracked between them, as the pipeline)
CODE_OFFSET = 10          # variance = 2 ** ((code - CODE_OFFSET) / 2); code 0 = chunk not sent
MAGIC = 0xE4


# --- picture <-> DCT chunks ---------------------------------------------------------

def edges(n: int) -> list[int]:
    """Log-spaced chunk boundaries along one axis: 0, 1, 2, 4, 8, ..., n."""
    e, k = [0], 1
    while k < n:
        e.append(k)
        k *= 2
    return e + [n]


def chunk_boxes(shape) -> list[tuple[int, int, int, int]]:
    ry, rx = edges(shape[0]), edges(shape[1])
    return [(y0, y1, x0, x1) for y0, y1 in zip(ry, ry[1:]) for x0, x1 in zip(rx, rx[1:])]


def planes_of(img: Image.Image, grey: bool) -> list[np.ndarray]:
    ycc = np.asarray(img.convert("YCbCr"), dtype=float)
    out = [ycc[..., 0]]
    if not grey:
        small = img.convert("YCbCr").resize((img.width // 2, img.height // 2), Image.Resampling.BOX)
        s = np.asarray(small, dtype=float)
        out += [s[..., 1], s[..., 2]]
    return out


def picture_of(planes: list[np.ndarray], size) -> Image.Image:
    y = np.clip(planes[0], 0, 255).astype(np.uint8)
    if len(planes) == 1:
        return Image.fromarray(y, "L").convert("RGB")
    c = [Image.fromarray(np.clip(p, 0, 255).astype(np.uint8), "L").resize(size, Image.Resampling.BILINEAR)
         for p in planes[1:]]
    return Image.merge("YCbCr", [Image.fromarray(y, "L")] + c).convert("RGB")


@dataclass
class Meta:
    """Everything the receiver needs besides the body (sent digitally)."""
    width: int
    height: int
    grey: bool
    n_sym: int
    means: list[int]            # per plane, 0..255
    codes: list[int]            # per chunk, all planes in order; 0 = not sent

    def pack(self) -> bytes:
        head = bytes([MAGIC, int(self.grey)]) + self.width.to_bytes(2, "big") \
            + self.height.to_bytes(2, "big") + self.n_sym.to_bytes(2, "big") + bytes(self.means)
        bits = np.unpackbits(np.array(self.codes, np.uint8)[:, None], axis=1)[:, 2:]  # 6 bits each
        return head + np.packbits(bits.ravel()).tobytes()

    @staticmethod
    def unpack(b: bytes) -> "Meta":
        if b[0] != MAGIC:
            raise ValueError("not E4 metadata")
        grey = bool(b[1])
        w, h, n_sym = (int.from_bytes(b[i:i + 2], "big") for i in (2, 4, 6))
        n_pl = 1 if grey else 3
        means = list(b[8:8 + n_pl])
        n_chunks = sum(len(chunk_boxes(s)) for s in plane_shapes(w, h, grey))
        bits = np.unpackbits(np.frombuffer(b[8 + n_pl:], np.uint8))[:6 * n_chunks].reshape(-1, 6)
        codes = list(np.packbits(np.pad(bits, ((0, 0), (2, 0))), axis=1)[:, 0])
        return Meta(w, h, grey, n_sym, means, [int(c) for c in codes])


def plane_shapes(w, h, grey):
    return [(h, w)] if grey else [(h, w), (h // 2, w // 2), (h // 2, w // 2)]


def chunk_list(shapes):
    """[(plane, box)] in metadata order; the DC chunk (1x1 at 0,0) is never sent
    as analog (the plane mean is in the metadata)."""
    return [(p, box) for p, s in enumerate(shapes) for box in chunk_boxes(s)]


def var_of(code):
    return 2.0 ** ((np.asarray(code, float) - CODE_OFFSET) / 2)


def order_and_gains(meta: Meta):
    """Sent chunks in send order + their gains (same on both sides: from the CODES)."""
    chunks = chunk_list(plane_shapes(meta.width, meta.height, meta.grey))
    sent = [i for i, c in enumerate(meta.codes) if c > 0]
    sent.sort(key=lambda i: (-meta.codes[i], i))
    return chunks, sent


# --- the OFDM part: the data modem with analog values ------------------------------

class AnalogOfdm(modem_ofdm.OfdmModem):
    """OfdmModem whose data carriers take complex values directly. The receiver is
    the data modem's own demodulate_block; its equalized points z and channel
    powers |H|^2 are captured where it would demap them into bits."""

    def __init__(self, profile, papr_db):
        super().__init__(profile, "qpsk", papr_db)

    def modulate_values(self, values: np.ndarray) -> np.ndarray:
        p = self.profile
        n_sym = len(values) // self.n_data
        mask = self._pilot_mask(n_sym)
        grid = np.zeros((n_sym, len(self.carriers)), dtype=complex)
        grid[~mask] = values
        grid[mask] = self._pilot_values(n_sym)[mask]
        spectrum = np.zeros((n_sym, p.fft_size // 2 + 1), dtype=complex)
        spectrum[:, self.carriers] = grid
        from scipy.fft import irfft
        body = irfft(spectrum, n=p.fft_size, axis=1)
        rms = modem_ofdm.OUTPUT_RMS if self.papr_db is None else 10 ** (-self.papr_db / 20)
        body *= rms * p.fft_size / np.sqrt(2 * len(self.carriers))
        if self.papr_db is not None:
            body = self._reduce_papr(body)
        return np.clip(np.concatenate([body[:, -p.cp:], body], axis=1).ravel(), -1, 1)

    # capture hooks (called by demodulate_block)
    def _demap(self, z):
        self._z = z
        return np.zeros(len(z) * self.bpc, np.uint8)

    def _soft_demap(self, z, h2):
        self._h2 = h2
        return np.zeros(len(z) * self.bpc)

    def demodulate_values(self, samples, start, n_sym, df):
        n_bytes = n_sym * self.bits_per_symbol // 8
        assert self.n_symbols(n_bytes) == n_sym
        r = self.demodulate_block(samples, start, n_bytes, df)
        return self._z.reshape(n_sym, self.n_data), self._h2.reshape(n_sym, self.n_data), r.timing_offset


def blocks_of(n_sym):
    n = max(1, round(n_sym / BLOCK_SYMBOLS))
    return [len(b) for b in np.array_split(np.arange(n_sym), n)]


def training(n_sym, n_data):
    is_train = np.arange(n_sym) % TRAIN_EVERY == 0
    rng = np.random.default_rng(0xE4)
    known = (rng.choice([-1, 1], (n_sym, n_data)) + 1j * rng.choice([-1, 1], (n_sym, n_data))) / np.sqrt(2)
    return is_train, known


def permutation(n):
    return np.random.default_rng(0xE4E4).permutation(n)


# --- transmitter ------------------------------------------------------------------

def make_body(img: Image.Image, grey: bool, m: AnalogOfdm, body_s: float):
    """-> (meta, analog section audio)."""
    shapes = [p.shape for p in planes_of(img, grey)]
    planes = planes_of(img, grey)
    means = [int(round(np.clip(p.mean(), 0, 255))) for p in planes]
    coeffs = [dctn(p - mu, norm="ortho") for p, mu in zip(planes, means)]
    chunks = chunk_list(shapes)
    codes = []
    for p, (y0, y1, x0, x1) in chunks:
        v = np.mean(coeffs[p][y0:y1, x0:x1] ** 2)
        dc = (y0, x0) == (0, 0) and y1 == 1 and x1 == 1
        codes.append(0 if dc else int(np.clip(np.round(2 * np.log2(max(v, 1e-9))) + CODE_OFFSET, 1, 63)))

    n_sym = max(TRAIN_EVERY, int(round(body_s * FS / m.profile.symbol)))
    is_train, known = training(n_sym, m.n_data)
    budget = 2 * m.n_data * int((~is_train).sum())               # real values that fit
    # Greedy: by decreasing variance, every chunk that still fits.
    used, keep = 0, [0] * len(codes)
    for i in sorted(range(len(codes)), key=lambda i: (-codes[i], i)):
        y0, y1, x0, x1 = chunks[i][1]
        size = (y1 - y0) * (x1 - x0)
        if codes[i] and used + size <= budget:
            keep[i], used = codes[i], used + size
    meta = Meta(img.width, img.height, grey, n_sym, means, keep)

    chunks, sent = order_and_gains(meta)
    lam = var_of([meta.codes[i] for i in sent])
    sizes = np.array([(b[1] - b[0]) * (b[3] - b[2]) for _, b in (chunks[i] for i in sent)])
    # g ~ lambda^(-1/4), total power = 0.5 per real slot of the WHOLE budget
    # (mean |carrier|^2 = 1, as the data modem's QPSK / 16QAM points).
    g = lam ** -0.25
    g *= np.sqrt(0.5 * budget / np.sum(sizes * g ** 2 * lam))
    stream = np.zeros(budget)
    pos = 0
    for i, gi in zip(sent, g):
        p, (y0, y1, x0, x1) = chunks[i]
        c = coeffs[p][y0:y1, x0:x1].ravel()
        stream[pos:pos + len(c)] = gi * c
        pos += len(c)
    slots = np.zeros(budget)
    slots[permutation(budget)] = stream
    values = known.copy()
    values[~is_train] = (slots[0::2] + 1j * slots[1::2]).reshape(-1, m.n_data)
    audio, s0 = [], 0
    for nb in blocks_of(n_sym):
        audio.append(m.modulate_values(values[s0:s0 + nb].ravel()))
        s0 += nb
    gap = np.zeros(int(pipeline.GAP_S * FS))
    section = np.concatenate([sync.make_preamble(FS, True), gap, *audio,
                              np.zeros(int(pipeline.TAIL_SILENCE_S * FS))])
    return meta, pipeline.AMPLITUDE * section


def transmit(img, grey, m, body_s, meta_modem):
    meta, section = make_body(img, grey, m, body_s)
    # Depth 1: the metadata is one codeword or two; depth 4 would only pad it
    # (fsk4: 11.4 s instead of 19.5 s, most of it header + one LDPC codeword).
    meta_p = replace(pipeline.params_from_spec(meta_modem), interleave_depth=1)
    meta_tx = pipeline.transmit(meta.pack(), params=meta_p)
    return np.concatenate([meta_tx, section]), meta, len(meta_tx)


# --- receiver ---------------------------------------------------------------------

def receive_body(y, meta: Meta, m: AnalogOfdm, after: int):
    """-> picture (or None if the body's preamble is not found)."""
    pre = [s for s in sync.find_all_preambles(y[after:], FS)]
    if not pre:
        return None
    s = max(pre, key=lambda r: r.score)
    start = after + s.start + len(sync.make_preamble(FS, True)) + int(pipeline.GAP_S * FS)
    n_sym = meta.n_sym
    zs, h2s, pos = [], [], start
    for nb in blocks_of(n_sym):
        z, h2, t = m.demodulate_values(y, pos, nb, s.freq_offset_hz)
        zs.append(z)
        h2s.append(h2)
        pos += nb * m.profile.symbol + int(round(np.clip(t, -48, 48)))
    z, h2 = np.concatenate(zs), np.concatenate(h2s)
    is_train, known = training(n_sym, m.n_data)

    # Noise: N0 per data position from the training symbols (error power x |H|^2,
    # i.e. before equalization), smoothed over +-4 positions in frequency; then
    # sigma^2 after equalization = N0 / |H|^2 everywhere (follows fades in time).
    err = np.abs(z[is_train] - known[is_train]) ** 2 * h2[is_train]
    n0 = convolve1d(err.mean(axis=0), np.ones(9) / 9, mode="nearest")
    sigma2 = n0[None, :] / np.maximum(h2, 1e-12) / 2              # per real value
    rx_slots = np.empty(2 * z[~is_train].size)
    rx_slots[0::2], rx_slots[1::2] = z[~is_train].real.ravel(), z[~is_train].imag.ravel()
    noise_slots = np.repeat(sigma2[~is_train].ravel(), 2)
    budget = len(rx_slots)
    perm = permutation(budget)
    rx, noise = rx_slots[perm], noise_slots[perm]

    shapes = plane_shapes(meta.width, meta.height, meta.grey)
    chunks, sent = order_and_gains(meta)
    lam = var_of([meta.codes[i] for i in sent])
    sizes = np.array([(b[1] - b[0]) * (b[3] - b[2]) for _, b in (chunks[i] for i in sent)])
    g = lam ** -0.25
    g *= np.sqrt(0.5 * budget / np.sum(sizes * g ** 2 * lam))
    coeffs = [np.zeros(sh) for sh in shapes]
    pos = 0
    for i, gi, li, n in zip(sent, g, lam, sizes):
        p, (y0, y1, x0, x1) = chunks[i]
        yv, nv = rx[pos:pos + n], noise[pos:pos + n]
        coeffs[p][y0:y1, x0:x1] = (gi * li / (gi ** 2 * li + nv) * yv).reshape(y1 - y0, x1 - x0)
        pos += n
    planes = [idctn(c, norm="ortho") + mu for c, mu in zip(coeffs, meta.means)]
    return picture_of(planes, (meta.width, meta.height))


def receive(y, m):
    try:
        r = pipeline.receive(y)
    except pipeline.ReceiveError:
        return None
    if not r.ok:
        return None
    try:
        meta = Meta.unpack(r.payload)
    except (ValueError, IndexError):
        return None
    # The body starts after the metadata transmission; the receiver does not know
    # where exactly, so it looks for the strongest preamble after the first one.
    first = sync.find_all_preambles(y, FS)
    after = first[0].start + int(0.5 * FS) if first else 0
    return receive_body(y, meta, m, after)


# --- quality ----------------------------------------------------------------------

def ssim(a: Image.Image, b: Image.Image) -> float:
    """SSIM on luma (Wang et al. 2004, Gaussian window sigma 1.5)."""
    x = np.asarray(a.convert("L"), float)
    y = np.asarray(b.convert("L"), float)
    c1, c2 = (0.01 * 255) ** 2, (0.03 * 255) ** 2
    f = lambda v: gaussian_filter(v, 1.5)  # noqa: E731
    mx, my = f(x), f(y)
    sxx, syy, sxy = f(x * x) - mx ** 2, f(y * y) - my ** 2, f(x * y) - mx * my
    s = ((2 * mx * my + c1) * (2 * sxy + c2)) / ((mx ** 2 + my ** 2 + c1) * (sxx + syy + c2))
    return float(s.mean())


def quality(ref, pic, grey):
    if pic is None:
        return None
    r = ref.convert("L").convert("RGB") if grey else ref
    return image_codec.psnr(r, pic), ssim(r, pic)


# --- the experiment ---------------------------------------------------------------

BANDS = {
    # band: OFDM profile, SNRs (peak, 3 kHz), analog variants (grey, body s, PAPR
    #       target dB or None = no clipping beyond full scale, ~10.5 dB natural),
    #       digital modes, metadata modem
    "narrow": dict(profile="narrow", snrs=[0, 4, 8, 12, 16, 20, 25, 30, 40],
                   analog=[(True, 8.0, 8.0), (True, 8.0, None), (False, 8.0, 8.0),
                           (False, 16.0, 8.0), (False, 16.0, None)],
                   digital=["fsk4", "narrow-bpsk", "narrow-qpsk"], meta="fsk4"),
    "air": dict(profile="air", snrs=[5, 10, 15, 20, 25, 30, 40],
                analog=[(False, 1.0, 8.0), (False, 3.0, 8.0), (False, 3.0, None)],
                digital=["air-qpsk", "air-16qam"], meta="air-bpsk"),
}


def channels(band):
    if band == "narrow":
        return {"fm": channel.MODELS["fm"]}
    h = channel.load_impulse_response(ROOT / "out" / "hwtest" / "ir" / "run11_ir.wav")
    good = h.copy()
    p0 = int(np.argmax(np.abs(h)))
    good[p0 + 24:] *= 10 ** (-8 / 20)
    ideal = channel.MODELS["ideal"]
    return {"ideal": ideal, "good room": replace(ideal, impulse_response=good),
            "bad room": replace(ideal, impulse_response=h)}


def reference(path):
    return Image.open(path).convert("RGB").resize(REF_SIZE, Image.Resampling.LANCZOS)


_TX = {}


def build(band, image, kind, spec):
    """TX signal for one system (cached per process)."""
    key = (band, str(image), kind, spec)
    if key not in _TX:
        ref = reference(image)
        if kind == "analog":
            grey, body_s, papr = spec
            m = AnalogOfdm(modem_ofdm.PROFILES[BANDS[band]["profile"]], papr)
            _TX[key] = transmit(ref, grey, m, body_s, BANDS[band]["meta"])[0], m
        else:
            modem_name, grey = spec
            layout, objs = image_codec.encode_layers(ref, "whole", REF_SIZE,
                                                     image_codec.DEFAULT_QUALITY, None, grey=grey)
            _TX[key] = pipeline.transmit_objects(objs, layout,
                                                 params=pipeline.params_from_spec(modem_name)), None
    return _TX[key]


def job(a):
    band, image, kind, spec, ch_name, snr, trial, ppm = a
    ref = reference(image)
    x, m = build(band, image, kind, spec)
    model = replace(channels(band)[ch_name], clock_ppm=ppm)
    rng = np.random.default_rng(1000 * trial + int(snr))
    y = channel.simulate(x, model, FS, snr, rng, "peak")
    grey = spec[0] if kind == "analog" else spec[1]
    if kind == "analog":
        pic = receive(y, m)
    else:
        try:
            r = pipeline.receive(y)
            pic = image_codec.compose(r.layout, r.objects).image if r.ok else None
        except pipeline.ReceiveError:
            pic = None
    return a, len(x) / FS, quality(ref, pic, grey), pic


def label(kind, spec):
    if kind == "analog":
        papr = "noclip" if spec[2] is None else f"papr{spec[2]:g}"
        return f"analog {'grey' if spec[0] else 'colour'} {spec[1]:g}s {papr}"
    return f"digital {spec[0]}{' grey' if spec[1] else ''}"


def main():
    ap = argparse.ArgumentParser(description="E4: pseudo-analog body vs digital")
    ap.add_argument("--band", choices=list(BANDS), default="narrow")
    ap.add_argument("--image", type=Path, default=ROOT / "samples" / "test_card.png")
    ap.add_argument("--trials", type=int, default=2)
    ap.add_argument("--ppm", type=float, default=30.0)
    ap.add_argument("--quick", action="store_true", help="2 SNRs, 1 trial (smoke test)")
    ap.add_argument("--workers", type=int, default=12)
    a = ap.parse_args()
    cfg = BANDS[a.band]
    snrs = [cfg["snrs"][2], cfg["snrs"][-2]] if a.quick else cfg["snrs"]
    trials = 1 if a.quick else a.trials
    systems = [("analog", s) for s in cfg["analog"]] + [("digital", (d, False)) for d in cfg["digital"]]
    systems.append(("digital", (cfg["digital"][-1], True)))
    jobs = [(a.band, a.image, k, s, ch, snr, t, a.ppm)
            for ch in channels(a.band) for k, s in systems for snr in snrs for t in range(trials)]
    print(f"Plan: {len(jobs)} runs ({len(systems)} systems x {len(channels(a.band))} channels x "
          f"{len(snrs)} SNRs x {trials} trials) on {a.workers} processes; "
          "first estimate after 1/8 of the runs.", flush=True)

    out = ROOT / "out" / "e4" / a.band
    out.mkdir(parents=True, exist_ok=True)
    res, airtime, t0 = {}, {}, time.time()
    with ProcessPoolExecutor(a.workers) as ex:
        for i, (args, air, q, pic) in enumerate(ex.map(job, jobs), 1):
            _, _, kind, spec, ch, snr, trial, _ = args
            res.setdefault((ch, kind, spec, snr), []).append(q)
            airtime[(kind, spec)] = air
            if trial == 0 and pic is not None:
                pic.save(out / f"{ch.replace(' ', '_')}_{label(kind, spec).replace(' ', '_')}_{snr:g}dB.png")
            if i % max(1, len(jobs) // 8) == 0 or i == len(jobs):
                el = time.time() - t0
                print(f"  {i}/{len(jobs)}, {el / 60:.1f} min, ~{el / i * (len(jobs) - i) / 60:.1f} min left",
                      flush=True)

    lines = [f"E4 {a.band}: {a.image.name} at {REF_SIZE[0]}x{REF_SIZE[1]}, peak SNR in 3 kHz, "
             f"{a.ppm:g} ppm, {trials} trial(s), metadata by {cfg['meta']} (in the airtime).",
             "Cells: PSNR dB / SSIM (mean of the trials that gave a picture; '*' = not all; "
             "'-' = no picture). Grey rows are scored against the grey original."]
    for ch in channels(a.band):
        lines.append(f"\n{ch}:")
        lines.append(f"  {'system':30s} {'airtime':>8s} " + " ".join(f"{s:>11g}" for s in snrs))
        for kind, spec in systems:
            cells = []
            for snr in snrs:
                got = [q for q in res[(ch, kind, spec, snr)] if q is not None]
                c = "-" if not got else f"{np.mean([g[0] for g in got]):.1f}/{np.mean([g[1] for g in got]):.2f}"
                cells.append(f"{c + ('*' if got and len(got) < trials else ''):>11s}")
            lines.append(f"  {label(kind, spec):30s} {airtime[(kind, spec)]:7.1f}s " + " ".join(cells))
    text = "\n".join(lines)
    print("\n" + text)
    (out / "results.txt").write_text(text + "\n")
    contact_sheet(out, snrs, systems, list(channels(a.band)))
    print(f"\nPictures: {out}")


def contact_sheet(out, snrs, systems, chans):
    """One picture per system (rows) and SNR (columns), first channel... per channel."""
    w, h = 160, 120
    for ch in chans:
        sheet = Image.new("RGB", (150 + w * len(snrs), 20 + h * len(systems)), "white")
        d = ImageDraw.Draw(sheet)
        for j, snr in enumerate(snrs):
            d.text((150 + j * w + 4, 4), f"{snr:g} dB", fill="black")
        for i, (kind, spec) in enumerate(systems):
            d.text((4, 20 + i * h + h // 2), label(kind, spec), fill="black")
            for j, snr in enumerate(snrs):
                f = out / f"{ch.replace(' ', '_')}_{label(kind, spec).replace(' ', '_')}_{snr:g}dB.png"
                if f.exists():
                    sheet.paste(Image.open(f).resize((w, h)), (150 + j * w, 20 + i * h))
        sheet.save(out / f"sheet_{ch.replace(' ', '_')}.png")


if __name__ == "__main__":
    main()
