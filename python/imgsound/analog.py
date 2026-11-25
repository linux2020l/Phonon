"""Analog picture modems (EXPERIMENTAL, 2026-11-25): narrow-analog (radio) and
air-analog (fast acoustics). Graceful degradation instead of the digital cliff.

How it differs from the digital modes
-------------------------------------
Digital: WebP -> packets -> fountain -> LDPC -> QAM. Above a threshold SNR the
picture is perfect, below it there is nothing.
Analog (SoftCast-like, experiment E4 in DESIGN 6.1): the picture's DCT
coefficients go straight onto the OFDM carriers as amplitudes, with no
quantisation and no FEC. Channel noise becomes picture noise: a little at high
SNR, more at low SNR, but there is always a picture. Its ceiling is lower than
digital's (dropped coefficients = blur); on FM it beat SSTV at half the airtime.

Signal
------
    | lead | preamble | gap | header | gap | meta frame | gap | body | tail |

* preamble + header: as every segment (pipeline). The header's modem id says
  "analog"; its layout gives the picture size. narrow-analog uses the robust
  header (radio), air-analog the fast one.
* meta frames (2): 2 x 16 bytes (Meta) + CRC-16 each, Reed-Solomon RS(34,18)
  and modulated exactly like the header (same modem, same length).
* body: OFDM with the profile's carriers, scattered pilots and prefix (the data
  modem's own receiver estimates the channel); data carriers carry pairs of
  scaled DCT coefficients. One known QPSK training symbol in TRAIN_EVERY
  measures the noise per carrier for the receiver's LLSE estimate.

Picture -> body (transmitter)
-----------------------------
1. Picture at the size limit (as WebP would be sent), YCbCr; grey = Y only,
   colour = Y + Cb/Cr at half size (4:2:0). Each plane minus its mean (sent in
   Meta), 2D DCT over the whole plane (orthonormal).
2. Chunks: each DCT plane is cut along both axes at 0, 1, 2, 4, 8, ...
   (log-spaced; image spectra fall roughly as a power of the frequency).
3. Spectrum model, 3 numbers per plane (frame 1):
       log2(variance of chunk) = c0 - c1 * log2(1 + u) - c2 * log2(1 + v)
   u, v = the chunk's centre (horizontal, vertical DCT index); least squares,
   weighted by sqrt(variance) (the strong chunks matter). Alone it was off by 3x
   (median) to 10x in the variance of the strongest chunks on real pictures; their
   gains then over-drive the carriers (clipped, the coarse picture spoiled; a
   picture 28 dB vs the preview with no noise at all). Frame 2: a 4-bit correction
   (log2 steps of 1/2, -4..+3.5) for the CORR strongest chunks by the model. E4 sent
   a 6-bit variance per chunk: 77-187 bytes.
4. Bandwidth: quality = % of the coefficients sent. Chunks by decreasing model
   variance until the body is full; the rest is dropped (receiver: 0 = blur).
5. Power: chunk i is sent as g_i * x, g_i ~ lambda_i^(-1/4) (SoftCast's
   MSE-optimal allocation for a fixed power); total = the data modem's power.
6. A fixed pseudo-random permutation spreads the values over the whole body: a
   fade becomes noise scattered over the picture, not a missing band.
Receiver: x_hat = g lambda / (g^2 lambda + sigma^2) * y (LLSE) per coefficient,
sigma^2 per carrier from the training symbols, then inverse DCT.
"""

import binascii
import struct
from dataclasses import dataclass

import numpy as np
from PIL import Image
from scipy.fft import dctn, idctn, irfft
from scipy.ndimage import convolve1d

from . import fec, header, image_codec, modem_ofdm, packets, sync
from .image_codec import LAYOUT_IMAGE, Layout

ANALOG_MODEMS = ("narrow-analog", "air-analog")
PROFILE = {"narrow-analog": "narrow", "air-analog": "air"}
PAPR_DB = 12.0         # Gaussian-like values: clipping to 8 dB left a ~20 dB floor
TRAIN_EVERY = 16          # one known symbol in 16: ~6 % of the body
BLOCK_SYMBOLS = 48        # demodulated in blocks; timing tracked between them
META_SIZE = 16           # bytes per meta frame (2 frames)
# A meta frame is sent exactly like the segment header (same RS code, same
# length on air), so its payload is padded with zeros to the header's size
# minus the CRC: 18 bytes since header v5 (16 before).
_FRAME_BYTES = header.PAYLOAD_SIZE - 2
CORR = 32                # chunks with a correction in frame 2 (4 bits each)
BLIND_MIN = 16           # chunks this big: the receiver measures their variance itself
DEFAULT_QUALITY = 50      # % of the DCT coefficients sent
_META = struct.Struct(">BH3B9B")   # flags, n_sym, 3 plane means, 3 x (c0, c1, c2)
_SEED_TRAIN, _SEED_PERM = 0xE4, 0xE4E4


def is_analog(modem: str) -> bool:
    return modem in ANALOG_MODEMS


class NeedMoreAudio(Exception):
    """The analog body has not arrived completely yet (streaming receiver)."""


class AnalogOfdm(modem_ofdm.OfdmModem):
    """The data modem's OFDM with analog values on the data carriers. Receiving
    uses the data modem's own demodulate_block (channel estimate, timing,
    frequency); its equalized points z and channel powers |H|^2 are captured
    where it would turn them into bits."""

    def __init__(self, name: str):
        super().__init__(modem_ofdm.PROFILES[PROFILE[name]], "qpsk", PAPR_DB)
        self.name = name
        p = self.profile
        self.description = (f"ANALOG picture (experimental) over OFDM ({p.name} profile, "
                            f"{len(self.carriers)} carriers x {p.spacing_hz:g} Hz): the picture "
                            "degrades gracefully with noise instead of failing")

    def modulate_values(self, values: np.ndarray) -> np.ndarray:
        """Complex values for the data cells (symbol by symbol) -> audio."""
        p = self.profile
        n_sym = len(values) // self.n_data
        mask = self._pilot_mask(n_sym)
        grid = np.zeros((n_sym, len(self.carriers)), dtype=complex)
        grid[~mask] = values
        grid[mask] = self._pilot_values(n_sym)[mask]
        spectrum = np.zeros((n_sym, p.fft_size // 2 + 1), dtype=complex)
        spectrum[:, self.carriers] = grid
        body = irfft(spectrum, n=p.fft_size, axis=1)
        body *= 10 ** (-self.papr_db / 20) * p.fft_size / np.sqrt(2 * len(self.carriers))
        body = self._reduce_papr(body)
        return np.clip(np.concatenate([body[:, -p.cp:], body], axis=1).ravel(), -1, 1)

    def _demap(self, z):                       # capture hooks (demodulate_block)
        self._z = z
        return np.zeros(len(z) * self.bpc, np.uint8)

    def _soft_demap(self, z, h2):
        self._h2 = h2
        return np.zeros(len(z) * self.bpc)

    def demodulate_values(self, samples, start, n_sym, df, clock_ratio=None):
        n_bytes = n_sym * self.bits_per_symbol // 8
        r = self.demodulate_block(samples, start, n_bytes, df, clock_ratio)
        return (self._z.reshape(n_sym, self.n_data), self._h2.reshape(n_sym, self.n_data),
                r.timing_offset)


_modems: dict = {}


def get_modem(name: str) -> AnalogOfdm:
    if name not in _modems:
        _modems[name] = AnalogOfdm(name)
    return _modems[name]


# --- picture <-> DCT chunks ------------------------------------------------------

def _edges(n: int) -> list[int]:
    e, k = [0], 1
    while k < n:
        e.append(k)
        k *= 2
    return e + [n]


def plane_shapes(width: int, height: int, grey: bool) -> list[tuple[int, int]]:
    full, half = (height, width), (max(1, height // 2), max(1, width // 2))
    return [full] if grey else [full, half, half]


def chunks(shapes) -> list[tuple[int, tuple[int, int, int, int]]]:
    """(plane, (y0, y1, x0, x1)) of every chunk except each plane's DC coefficient."""
    out = []
    for p, (h, w) in enumerate(shapes):
        ry, rx = _edges(h), _edges(w)
        for y0, y1 in zip(ry, ry[1:]):
            for x0, x1 in zip(rx, rx[1:]):
                if (y0, y1, x0, x1) != (0, 1, 0, 1):
                    out.append((p, (y0, y1, x0, x1)))
    return out


def _planes(img: Image.Image, grey: bool) -> list[np.ndarray]:
    ycc = img.convert("YCbCr")
    out = [np.asarray(ycc, dtype=float)[..., 0]]
    if not grey:
        w, h = max(1, img.width // 2), max(1, img.height // 2)
        small = np.asarray(ycc.resize((w, h), Image.Resampling.BOX), dtype=float)
        out += [small[..., 1], small[..., 2]]
    return out


def _picture(planes: list[np.ndarray], size) -> Image.Image:
    y = Image.fromarray(np.clip(np.round(planes[0]), 0, 255).astype(np.uint8), "L")
    if len(planes) == 1:
        return y.convert("RGB")
    c = [Image.fromarray(np.clip(np.round(p), 0, 255).astype(np.uint8), "L").resize(
        size, Image.Resampling.BILINEAR) for p in planes[1:]]
    return Image.merge("YCbCr", [y] + c).convert("RGB")


# --- Meta: everything the receiver needs besides the header (16 bytes) ------------

@dataclass(frozen=True)
class Meta:
    grey: bool
    n_sym: int
    means: tuple[int, int, int]
    params: tuple       # per plane (c0, c1, c2) as bytes 0..255 (see _model)
    corr: tuple = (0,) * CORR   # -8..7: log2 corrections x 2 of the strongest chunks

    def pack(self) -> bytes:
        """2 x META_SIZE bytes (frame 1, frame 2)."""
        p = list(self.params) + [(0, 0, 0)] * (3 - len(self.params))
        raw = _META.pack(int(self.grey), self.n_sym, *self.means, *[v for t in p for v in t])
        nib = [(c + 8) & 0xF for c in self.corr]
        f2 = bytes((nib[2 * i] << 4) | nib[2 * i + 1] for i in range(CORR // 2))
        return raw + bytes(META_SIZE - len(raw)) + f2

    @staticmethod
    def unpack(b: bytes) -> "Meta":
        v = _META.unpack(b[: _META.size])
        grey = bool(v[0] & 1)
        params = tuple(tuple(v[5 + 3 * i: 8 + 3 * i]) for i in range(1 if grey else 3))
        f2 = b[META_SIZE: 2 * META_SIZE]
        corr = tuple(n - 8 for x in f2 for n in (x >> 4, x & 0xF))
        return Meta(grey, v[1], tuple(v[2:5]), params, corr)


def _model(params, box) -> float:
    """log2 variance of a chunk from the plane's 3 bytes: c0 in steps of 1/4,
    the two slopes in steps of 1/32."""
    c0, c1, c2 = params[0] / 4, params[1] / 32, params[2] / 32
    y0, y1, x0, x1 = box
    u, v = (x0 + x1 - 1) / 2, (y0 + y1 - 1) / 2
    return c0 - c1 * np.log2(1 + u) - c2 * np.log2(1 + v)


def _fit(coeffs: np.ndarray, plane_chunks) -> tuple[int, int, int]:
    rows, ys, ws = [], [], []
    for y0, y1, x0, x1 in plane_chunks:
        var = np.mean(coeffs[y0:y1, x0:x1] ** 2)
        u, v = (x0 + x1 - 1) / 2, (y0 + y1 - 1) / 2
        rows.append([1.0, -np.log2(1 + u), -np.log2(1 + v)])
        ys.append(np.log2(var + 1e-6))
        ws.append(np.sqrt(var) + 1e-3)
    a, y, w = np.array(rows), np.array(ys), np.array(ws)
    c, *_ = np.linalg.lstsq(a * w[:, None], y * w, rcond=None)
    return (int(np.clip(round(c[0] * 4), 0, 255)), int(np.clip(round(c[1] * 32), 0, 255)),
            int(np.clip(round(c[2] * 32), 0, 255)))


# --- the plan both sides compute from (header layout + Meta) ----------------------

def _training(n_sym: int, n_data: int):
    is_train = np.arange(n_sym) % TRAIN_EVERY == 0
    rng = np.random.default_rng(_SEED_TRAIN)
    known = (rng.choice([-1, 1], (n_sym, n_data)) + 1j * rng.choice([-1, 1], (n_sym, n_data))) / np.sqrt(2)
    return is_train, known


def _blocks(n_sym: int) -> list[int]:
    n = max(1, round(n_sym / BLOCK_SYMBOLS))
    return [len(b) for b in np.array_split(np.arange(n_sym), n)]


def _log2_model(shapes, params):
    """Model log2 variance of every chunk, and the CORR strongest by it (the
    chunks frame 2 corrects, in that order)."""
    ch = chunks(shapes)
    lg = np.array([_model(params[p], box) for p, box in ch])
    top = sorted(range(len(ch)), key=lambda i: (-lg[i], i))[:CORR]
    return ch, lg, top


def _plan(width, height, meta: Meta, n_data: int):
    """Chunks sent (in send order), their model variance and gain, and the number
    of real values the body has room for."""
    shapes = plane_shapes(width, height, meta.grey)
    ch, lg, top = _log2_model(shapes, meta.params)
    lg = lg.copy()
    for j, i in enumerate(top):
        lg[i] += meta.corr[j] / 2
    lam = 2.0 ** lg
    size = np.array([(b[1] - b[0]) * (b[3] - b[2]) for _, b in ch])
    is_train, _ = _training(meta.n_sym, n_data)
    budget = 2 * n_data * int((~is_train).sum())
    used, sent = 0, []
    for i in sorted(range(len(ch)), key=lambda i: (-lam[i], i)):
        if used + size[i] <= budget:
            sent.append(i)
            used += size[i]
    g = lam[sent] ** -0.25
    g *= np.sqrt(0.5 * budget / max(np.sum(size[sent] * g ** 2 * lam[sent]), 1e-12))
    return shapes, ch, sent, lam[sent], g, size[sent], budget


def n_symbols(width, height, grey, quality, n_data) -> int:
    """Body length (OFDM symbols) for sending `quality` % of the coefficients."""
    total = sum((b[1] - b[0]) * (b[3] - b[2]) for _, b in chunks(plane_shapes(width, height, grey)))
    need = int(np.ceil(total * min(max(quality, 1), 100) / 100))
    data_sym = int(np.ceil(need / (2 * n_data)))
    n = data_sym + int(np.ceil(data_sym / (TRAIN_EVERY - 1))) + 1
    return min(n, 65535)


# --- transmitter ------------------------------------------------------------------

def encode(img: Image.Image, grey: bool, quality: int, modem: str):
    """-> (Meta, complex values of the body's data cells, preview picture = what a
    receiver sees without noise)."""
    m = get_modem(modem)
    planes = _planes(img, grey)
    means = [int(round(np.clip(p.mean(), 0, 255))) for p in planes]
    coeffs = [dctn(p - mu, norm="ortho") for p, mu in zip(planes, means)]
    shapes = [p.shape for p in planes]
    ch = chunks(shapes)
    params = tuple(_fit(coeffs[p], [b for q, b in ch if q == p]) for p in range(len(planes)))
    n_sym = n_symbols(img.width, img.height, grey, quality, m.n_data)
    _, lg, top = _log2_model(shapes, params)
    actual = [np.log2(np.mean(coeffs[ch[i][0]][ch[i][1][0]:ch[i][1][1], ch[i][1][2]:ch[i][1][3]] ** 2)
                      + 1e-6) for i in top]
    corr = tuple(int(np.clip(round(2 * (a - lg[i])), -8, 7)) for a, i in zip(actual, top))
    corr += (0,) * (CORR - len(corr))
    meta = Meta(grey, n_sym, tuple(means + [128] * (3 - len(means))), params, corr)

    shapes, ch, sent, lam, g, sizes, budget = _plan(img.width, img.height, meta, m.n_data)
    stream = np.zeros(budget)
    kept = [np.zeros(s) for s in shapes]
    pos = 0
    for i, gi in zip(sent, g):
        p, (y0, y1, x0, x1) = ch[i]
        c = coeffs[p][y0:y1, x0:x1]
        stream[pos:pos + c.size] = gi * c.ravel()
        kept[p][y0:y1, x0:x1] = c
        pos += c.size
    slots = np.zeros(budget)
    slots[np.random.default_rng(_SEED_PERM).permutation(budget)] = stream
    is_train, known = _training(n_sym, m.n_data)
    values = known.copy()
    values[~is_train] = (slots[0::2] + 1j * slots[1::2]).reshape(-1, m.n_data)
    preview = _picture([idctn(k, norm="ortho") + mu for k, mu in zip(kept, means)], img.size)
    return meta, values, preview


def _meta_coded(meta: Meta) -> list[bytes]:
    """The two meta frames, each RS-coded like the header."""
    raw = meta.pack()
    out = []
    for k in range(2):
        payload = raw[k * META_SIZE:(k + 1) * META_SIZE].ljust(_FRAME_BYTES, b"\0")
        payload += struct.pack(">H", binascii.crc_hqx(payload, 0xFFFF))
        out.append(fec.encode_short(payload, header.HEADER_PARITY))
    return out


def transmit(source, max_size=image_codec.DEFAULT_MAX_SIZE, grey: bool = False,
             quality: int = DEFAULT_QUALITY, params=None):
    """Picture -> (audio signal, Layout, preview). params: pipeline.ProtocolParams
    with an analog modem (fm_emphasis_comp is honoured)."""
    from . import pipeline
    modem = params.modem
    img = image_codec._load(source, max_size)                 # RGB, sized like WebP
    meta, values, preview = encode(img, grey, quality, modem)
    m = get_modem(modem)
    layout = Layout(LAYOUT_IMAGE, img.width, img.height, 1, 1)
    image_id = packets.make_image_id(meta.pack(), np.asarray(img.resize((16, 12))).tobytes())
    h = header.Header(modem, "ldpc", 0, 1, 1, 0, image_id, layout)
    fast = pipeline.uses_fast_header(modem)
    sr = 48000
    gap = np.zeros(int(pipeline.GAP_S * sr))
    body, s0 = [], 0
    for nb in _blocks(meta.n_sym):
        body.append(m.modulate_values(values[s0:s0 + nb].ravel()))
        s0 += nb
    sig = np.concatenate([np.zeros(int(pipeline.LEAD_SILENCE_S * sr)), sync.make_preamble(sr, fast),
                          gap, header.modulate(h, fast), gap,
                          *[x for c in _meta_coded(meta)
                            for x in (header._modem(fast).modulate_block(c), gap)], *body,
                          np.zeros(int(pipeline.TAIL_SILENCE_S * sr))])
    if params.fm_emphasis_comp:
        sig = pipeline._fm_emphasis_compensation(sig, sr)
    return pipeline.AMPLITUDE * sig, layout, preview


def airtime(width, height, grey, quality, modem) -> float:
    from . import pipeline
    m = get_modem(modem)
    fast = pipeline.uses_fast_header(modem)
    n = n_symbols(width, height, grey, quality, m.n_data)
    return (pipeline.LEAD_SILENCE_S + pipeline.TAIL_SILENCE_S
            + pipeline._sync_samples(48000, fast) / 48000
            + 2 * (header.n_samples(fast) / 48000 + pipeline.GAP_S) + n * m.profile.symbol / 48000)


# --- receiver ---------------------------------------------------------------------

def _meta_decode(samples, start, df, fast):
    try:
        d = header._modem(fast).demodulate_block(samples, start, header.CODED_SIZE, df)
    except ValueError:
        return None, 0.0
    weak = np.flatnonzero(d.quality < 0.4)
    for erasures in (weak, None):
        payload = fec.decode_short(d.data, header.HEADER_PARITY, erasures)
        if payload is None:
            continue
        body, crc = payload[:_FRAME_BYTES], payload[_FRAME_BYTES:_FRAME_BYTES + 2]
        if struct.unpack(">H", crc)[0] == binascii.crc_hqx(body, 0xFFFF):
            return body[:META_SIZE], d.timing_offset
    return None, d.timing_offset


def receive(samples, data_start: int, h, df: float):
    """Decode the analog picture whose header was read; data_start = the sample
    where the meta frame begins. Returns (picture, estimated carrier SNR dB) or
    None (meta frame lost). Raises NeedMoreAudio if the body is not all there."""
    from . import pipeline
    fast = pipeline.uses_fast_header(h.modem)
    m = get_modem(h.modem)
    step = header.n_samples(fast) + int(pipeline.GAP_S * 48000)   # one meta frame + gap
    if data_start + 2 * step > len(samples):
        raise NeedMoreAudio
    f1, timing = _meta_decode(samples, data_start, df, fast)
    shift = int(round(np.clip(timing, -48, 48)))
    f2, _ = _meta_decode(samples, data_start + step + shift, df, fast)
    if f1 is None:
        return None
    # Frame 2 lost: the model alone (no corrections; worse, still a picture).
    meta = Meta.unpack(f1 + (f2 if f2 is not None else bytes([0x88] * META_SIZE)))
    pos = data_start + 2 * step + shift
    if pos + meta.n_sym * m.profile.symbol > len(samples):
        raise NeedMoreAudio
    is_train, known = _training(meta.n_sym, m.n_data)
    ratio = _clock(samples, pos, m, _blocks(meta.n_sym)[0], df, is_train, known)
    zs, h2s = [], []
    for nb in _blocks(meta.n_sym):
        z, h2, t = m.demodulate_values(samples, pos, nb, df, ratio)
        zs.append(z)
        h2s.append(h2)
        pos += nb * m.profile.symbol + int(round(np.clip(t, -48, 48)))
    z, h2 = np.concatenate(zs), np.concatenate(h2s)
    # Noise per carrier position: training error x |H|^2 (= before equalization),
    # smoothed over +-4 positions; after equalization sigma^2 = N0 / |H|^2.
    err = np.abs(z[is_train] - known[is_train]) ** 2
    n0 = convolve1d((err * h2[is_train]).mean(axis=0), np.ones(9) / 9, mode="nearest")
    snr_db = float(-10 * np.log10(max(err.mean(), 1e-12)))
    sigma2 = n0[None, :] / np.maximum(h2, 1e-12) / 2                  # per real value
    data = z[~is_train]
    rx = np.empty(2 * data.size)
    rx[0::2], rx[1::2] = data.real.ravel(), data.imag.ravel()
    noise = np.repeat(sigma2[~is_train].ravel(), 2)
    perm = np.random.default_rng(_SEED_PERM).permutation(len(rx))
    rx, noise = rx[perm], noise[perm]
    w, hh = h.layout.width, h.layout.height
    shapes, ch, sent, lam, g, sizes, budget = _plan(w, hh, meta, m.n_data)
    coeffs = [np.zeros(s) for s in shapes]
    pos = 0
    for i, gi, li, n in zip(sent, g, lam, sizes):
        p, (y0, y1, x0, x1) = ch[i]
        y, nv = rx[pos:pos + n], noise[pos:pos + n]
        # The LLSE needs the chunk's real variance; the model (+ corrections) is
        # only rough for the many weaker chunks, and where it says too much the
        # noise passes into the picture. A chunk with many coefficients tells its
        # own variance: E[y^2] = g^2 lambda + sigma^2.
        if n >= BLIND_MIN:
            li = max(float(np.mean(y ** 2) - np.mean(nv)), 0.0) / gi ** 2
        coeffs[p][y0:y1, x0:x1] = (gi * li / (gi ** 2 * li + nv) * y).reshape(y1 - y0, x1 - x0)
        pos += n
    planes = [idctn(c, norm="ortho") + mu for c, mu in zip(coeffs, meta.means)]
    return _picture(planes, (w, hh)), snr_db


CLOCK_GRID_PPM = np.arange(-120, 121, 10)


def _clock(samples, pos, m, nb, df, is_train, known):
    """The clock drift (recording samples per sent sample) that gives the
    smallest error on the first block's training symbols. The digital receiver
    learns the drift from decoded blocks or a search when codewords fail; an
    analog block decodes "something" at any drift, so the known training symbols
    judge instead. Unknown drift cost air-analog ~16 dB of carrier SNR at 30 ppm
    (one 2.8 s block). A grid of 10 ppm, then +-5 ppm around the best in 2.5 ppm."""
    tr = is_train[:nb]

    def err(ppm):
        ratio = None if ppm is None else 1.0 / (1.0 + ppm * 1e-6)
        try:
            z, _, _ = m.demodulate_values(samples, pos, nb, df, ratio)
        except ValueError:
            return np.inf
        return float(np.mean(np.abs(z[tr] - known[:nb][tr]) ** 2))

    grid = {p: err(p) for p in CLOCK_GRID_PPM}
    best = min(grid, key=grid.get)
    fine = {p: err(p) for p in (best - 5, best - 2.5, best + 2.5, best + 5)}
    fine[best] = grid[best]
    best = min(fine, key=fine.get)
    return 1.0 / (1.0 + best * 1e-6)


def picture_png(img: Image.Image) -> bytes:
    import io
    buf = io.BytesIO()
    img.save(buf, "PNG")
    return buf.getvalue()


def preview(source, max_size, grey: bool, quality: int, modem: str):
    """For a transmit screen: (Layout, [PNG of what a receiver sees with no
    noise], one-line description)."""
    img = image_codec._load(source, max_size)
    _, _, pic = encode(img, grey, quality, modem)
    layout = Layout(LAYOUT_IMAGE, img.width, img.height, 1, 1)
    secs = airtime(img.width, img.height, grey, quality, modem)
    return layout, [picture_png(pic)], (f"analog: {quality} % of the picture's detail "
                                        f"({'grey' if grey else 'colour'}), {secs:.1f} s on air")
