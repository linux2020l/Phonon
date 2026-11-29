"""Neural picture modems (DeepJSCC, DESIGN E27; DECISIONS F3): the reference of their
framing. The networks themselves are NOT here (the protocol library does not depend on
torch): a transmitter hands over the encoder's latent, a receiver gets the decoder's
input; the apps run the networks in the core (phonon-jni nets.rs, ONNX via tract), the
experiments in PyTorch (experiments/e27_deepjscc).

On air a neural picture is framed exactly as the analog line scan (phonon.analog,
PROTOCOL 12): preamble, AIR header (its modem id names the model), the meta frame with
keep = 0 and n_sym, then the OFDM body with a training symbol every TRAIN_EVERY and blocks
of BLOCK_SYMBOLS. Only the data cells differ: they carry the latent values in sending
order, one complex value per cell, data symbols in order, cells ascending; the cells after
the last value are 0.

  * picture: width and height multiples of 16 (the transmitter crops); the networks
    work on the whole picture, (3, H, W) in 0..1;
  * latent (C, H/16, W/16), C = 16 -> C/2 complex values per place: value k (k in
    (channel, row, column) order) = lat[c] + i lat[c + C/2]; scaled to mean power 1;
  * sending order: v[i] = z[permutation(n)[i]] (spreads neighbouring places over time
    and frequency: a fade or a dead carrier hits scattered pieces);
  * receiver: the equalized value and its reliability |H|^2 / noise per cell (noise per
    carrier from the training symbols, averaged over +-4 carriers, as the line scan);
    the decoder's input (C + C/2, H/16, W/16): re and im back in place, each clipped at
    +-4, then log10 of the reliability (at least 1e-3).
"""
from __future__ import annotations

import numpy as np

# the neural modems: name -> latent channels C (the model is in the name, DECISIONS F3)
MODEMS = {"air-jscc-h16-ml": 16, "air-jscc-c16-ml": 16}   # the newer model first (lists)
NEURAL_KEEP = 0            # the meta frame's keep: 0 = latent values, not a line scan
PATCH = 16                 # the networks downsample by 16
CLIP = 4.0                 # the decoder's input values are clipped at +-CLIP
MIN_REL = 1e-3             # reliability floor before the log
_PERM_KEY = 0xE27


def is_neural(modem: str) -> bool:
    return modem in MODEMS


def fit_size(width: int, height: int) -> tuple[int, int]:
    """The picture size sent: each side down to a multiple of 16 (at least 16)."""
    return max(PATCH, width // PATCH * PATCH), max(PATCH, height // PATCH * PATCH)


def n_values(modem: str, width: int, height: int) -> int:
    return (width // PATCH) * (height // PATCH) * MODEMS[modem] // 2


def permutation(n: int) -> np.ndarray:
    """The sending order of n values: Fisher-Yates (i from n-1 down to 1, j = r % (i + 1))
    driven by xorshift32 (x ^= x << 13; x ^= x >> 17; x ^= x << 5, 32 bits) seeded with
    (0xE27 * 2654435761 + n) mod 2^32 (1 if that is 0). Normative (PROTOCOL 12.4)."""
    p = np.arange(n, dtype=np.int64)
    x = (_PERM_KEY * 2654435761 + n) & 0xFFFFFFFF or 1
    for i in range(n - 1, 0, -1):
        x ^= (x << 13) & 0xFFFFFFFF
        x ^= x >> 17
        x ^= (x << 5) & 0xFFFFFFFF
        j = x % (i + 1)
        p[i], p[j] = p[j], p[i]
    return p


def values_from_latent(lat: np.ndarray) -> np.ndarray:
    """The encoder's latent (C, h, w) -> the values in sending order (complex, power 1)."""
    c2 = lat.shape[0] // 2
    z = (lat[:c2].astype(np.float64) + 1j * lat[c2:].astype(np.float64)).ravel()
    z = z / np.sqrt(np.mean(np.abs(z) ** 2) + 1e-9)
    return z[permutation(len(z))]


def decoder_input(z: np.ndarray, rel: np.ndarray, c: int, h: int, w: int) -> np.ndarray:
    """Received values + reliability in sending order -> the decoder's input (C + C/2, h, w)
    float32."""
    n = h * w * c // 2
    p = permutation(n)
    zz = np.zeros(n, complex)
    rr = np.full(n, MIN_REL)
    zz[p] = z[:n]
    rr[p] = rel[:n]
    re = np.clip(zz.real, -CLIP, CLIP).reshape(c // 2, h, w)
    im = np.clip(zz.imag, -CLIP, CLIP).reshape(c // 2, h, w)
    r = np.log10(np.maximum(rr, MIN_REL)).reshape(c // 2, h, w)
    return np.concatenate([re, im, r]).astype(np.float32)


def body_symbols(m, n: int) -> int:
    """Body symbols (training symbols included) with room for n data cells."""
    from . import analog
    nd = m.n_data
    s = 1
    while (s - int(np.sum(np.arange(s) % analog.TRAIN_EVERY == 0))) * nd < n:
        s += 1
    return s


def grid(m, values: np.ndarray):
    """(meta, body grid (n_sym, n_data)): training symbols known, data cells = values then 0."""
    from . import analog
    n_sym = body_symbols(m, len(values))
    is_train, known = analog._training(n_sym, m.n_data)
    g = known.copy()
    cells = np.zeros(int((~is_train).sum()) * m.n_data, complex)
    cells[: len(values)] = values
    g[~is_train] = cells.reshape(-1, m.n_data)
    return analog.Meta(False, n_sym, NEURAL_KEEP, (0,) * 18), g


def values_digest(values: np.ndarray) -> bytes:
    """The bytes the picture's id is made from (with the meta frame): the first 64 values,
    re and im interleaved, x 64 rounded, clipped to int8."""
    v = values[:64]
    q = np.empty(2 * len(v))
    q[0::2], q[1::2] = v.real, v.imag
    return np.clip(np.round(q * 64), -128, 127).astype(np.int8).tobytes()


def transmit(values: np.ndarray, width: int, height: int, modem: str):
    """Values in sending order -> (audio at pipeline.AMPLITUDE, Layout)."""
    from . import analog, header, packets, pipeline, sync
    from .image_codec import LAYOUT_IMAGE, Layout
    if (width, height) != fit_size(width, height) or len(values) != n_values(modem, width, height):
        raise ValueError(f"{len(values)} values do not fit a {width}x{height} picture of {modem}")
    m = analog.get_modem(modem)
    meta, g = grid(m, values)
    layout = Layout(LAYOUT_IMAGE, width, height, 1, 1)
    image_id = packets.make_image_id(meta.pack(), values_digest(values))
    h = header.Header(modem, "ldpc", 0, 1, 1, 0, image_id, layout)
    fast = pipeline.uses_fast_header(modem)
    gap = np.zeros(int(pipeline.GAP_S * analog.FS))
    body, s0 = [], 0
    for nb in analog._blocks(meta.n_sym):
        body.append(m.modulate_values(g[s0:s0 + nb].ravel()))
        s0 += nb
    sig = np.concatenate([np.zeros(int(pipeline.LEAD_SILENCE_S * analog.FS)), sync.make_preamble(analog.FS, fast),
                          gap, header.modulate(h, fast), gap,
                          header.modulate_coded(analog._meta_coded(meta), fast), gap, *body,
                          np.zeros(int(pipeline.TAIL_SILENCE_S * analog.FS))])
    sig = sig + pipeline.air_pilot(modem, len(sig))
    return pipeline.AMPLITUDE * sig, layout


def airtime(modem: str, width: int, height: int) -> float:
    from . import analog, header, pipeline
    m = analog.get_modem(modem)
    fast = pipeline.uses_fast_header(modem)
    w, h = fit_size(width, height)
    return (pipeline.LEAD_SILENCE_S + pipeline.TAIL_SILENCE_S + pipeline._sync_samples(analog.FS, fast) / analog.FS
            + header.n_samples(fast) / analog.FS + pipeline.GAP_S
            + body_symbols(m, n_values(modem, w, h)) * m.profile.symbol / analog.FS)


def received_values(m, z: np.ndarray, h2: np.ndarray, n_sym: int):
    """The body's equalized cells z and channel powers h2 (n_sym, n_data) -> (values,
    reliability) of the data cells in order, and the median SNR (dB) of those."""
    from . import analog
    is_train, known = analog._training(n_sym, m.n_data)
    mask = m._pilot_mask(n_sym)
    n_car = len(m.carriers)
    car_of = np.array([np.flatnonzero(~mask[s]) for s in range(n_sym)])
    err = np.abs(z - known) ** 2 * h2
    acc = np.bincount(car_of[is_train].ravel(), err[is_train].ravel(), n_car)
    cnt = np.bincount(car_of[is_train].ravel(), None, n_car)
    k9 = np.ones(9)
    n0 = np.convolve(acc, k9, "same") / np.maximum(np.convolve(cnt, k9, "same"), 1)
    var = n0[car_of] / np.maximum(h2, 1e-12)
    rel = 1.0 / np.maximum(var, 1e-6)
    v, r = z[~is_train].ravel(), rel[~is_train].ravel()
    return v, r, float(np.median(10 * np.log10(r)))


# The decoder network, set by whoever can run it (the experiments: PyTorch; the apps run
# their own in the core): f(modem, decoder input (C + C/2, h, w)) -> picture (3, H, W) in
# 0..1. Without it a received neural picture is grey (the framing is still checked).
DECODER = None


def picture(modem: str, width: int, height: int, values: np.ndarray, rel: np.ndarray):
    """The received picture (PIL RGB): the decoder on the values, grey without one."""
    from PIL import Image
    h, w = height // PATCH, width // PATCH
    if DECODER is None:
        return Image.new("RGB", (width, height), (128, 128, 128))
    out = np.asarray(DECODER(modem, decoder_input(values, rel, MODEMS[modem], h, w)))
    rgb = (np.clip(out, 0, 1) * 255).round().astype(np.uint8).transpose(1, 2, 0)
    return Image.fromarray(np.ascontiguousarray(rgb), "RGB")

