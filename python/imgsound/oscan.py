"""Line-scan analog pictures over OFDM (E15 candidate B, 2026-11-26).

The line scan of scan.py (row groups dealt to N channels in turn, a lost
channel = lost rows, filled in from their neighbours), but each channel is a
contiguous range of the air profile's OFDM carriers instead of an FM tone:
  * echoes up to the cyclic prefix (20 ms) are equalized per carrier (pilots),
    where an FM pixel of 1.5 ms smears over a room's 20-40 ms of reflections;
  * analog amplitudes (2 values per carrier) instead of FM: twice the values
    per Hz, so the whole picture fits in the DCT analog's airtime;
  * LOCAL energy compaction with SoftCast power allocation (g ~ lambda^-1/4)
    and an LLSE receiver, as analog.py, but nothing leaves its row group:
    the group's two luma rows become their sum and difference (/sqrt 2), then
    a DCT over SEG = 32 pixels along each row. (Compaction gain over plain
    pixels on the test card: 8-pixel rows 4.6 dB, this 7.8 dB, the whole-
    picture DCT of analog.py ~10.7 dB.)

    | lead | preamble | gap | header | gap | meta frame | gap | body | tail |

Group g (two picture rows 2g, 2g+1): [Y sum | Y diff | Cb row g | Cr row g]
(grey: no chroma), each part padded to whole segments by repeating its last
pixel; values minus 128. Odd height: the last row is repeated.

Meta frame (21 bytes in a header-sized frame): flags (bit 0 grey), n_sym,
then log2 variance of 6 coefficient-index bins (0, 1, 2-3, 4-7, 8-15, 16-31)
for each kind (Y sum, Y diff, chroma): byte b = 8 (log2 lambda + 4).

Body: analog.py's OFDM (training symbol every 16th, blocks of 48 symbols,
clock search on the training symbols). The data cell of symbol s on carrier
j belongs to channel j * N // n_carriers; each channel's cells, symbol by
symbol and carrier by carrier, carry its groups (k, k + N, ...) in order, two
real values per cell. A channel whose SNR is below MIN_CHANNEL_SNR_DB (a mic
cut-off, a notch) is not used: its rows are filled from the rows around.
"""

import binascii
import dataclasses
import struct
from dataclasses import dataclass

import numpy as np
from PIL import Image
from scipy.fft import dct, idct

from . import analog, fec, header, image_codec, modem_ofdm, packets, sync
from .image_codec import LAYOUT_IMAGE, Layout

FS = 48000
SEG = 32                      # DCT length along a row
BINS = (0, 1, 2, 4, 8, 16, 32)   # coefficient-index bins for the variances
N_CHANNELS = 12
DEFAULT_QUALITY = 50
BAND_HZ = (300.0, 20000.0)    # the air profile's band
PAPR_DB = 14.0                # E15: 12 dB left a clipping floor of ~23 dB PSNR
MIN_CHANNEL_SNR_DB = 0.0
_META = struct.Struct(">BH18B")
_FRAME_BYTES = header.PAYLOAD_SIZE - 2        # 22


class _Ofdm(analog.AnalogOfdm):
    def __init__(self, name: str, band=BAND_HZ):
        prof = dataclasses.replace(modem_ofdm.PROFILES["air"], band_hz=band)
        modem_ofdm.OfdmModem.__init__(self, prof, "qpsk", PAPR_DB)
        self.name = name
        self.description = (f"ANALOG picture, line scan over OFDM ({len(self.carriers)} carriers in "
                            f"{N_CHANNELS} channels of rows): a lost band costs lines, not the picture")


_modems: dict = {}


def get_modem(name: str) -> _Ofdm:
    if name not in _modems:
        _modems[name] = _Ofdm(name)
    return _modems[name]


@dataclass(frozen=True)
class Meta:
    grey: bool
    n_sym: int
    lam: tuple                # 18 bytes: 3 kinds x 6 bins

    def pack(self) -> bytes:
        return _META.pack(int(self.grey), self.n_sym, *self.lam)

    @staticmethod
    def unpack(b: bytes) -> "Meta":
        v = _META.unpack(b[: _META.size])
        return Meta(bool(v[0] & 1), v[1], tuple(v[2:20]))


def _bin_of() -> np.ndarray:
    return np.searchsorted(BINS, np.arange(SEG), side="right") - 1


def _lam_table(meta_lam) -> np.ndarray:
    """(3 kinds, SEG) variances from the 18 bytes."""
    b = np.asarray(meta_lam, float).reshape(3, len(BINS) - 1)
    return (2.0 ** (b / 8 - 4))[:, _bin_of()]


def _lam_bytes(table: np.ndarray) -> tuple:
    """(3, SEG) measured variances -> 18 bytes (mean per bin)."""
    out = []
    for kind in table:
        for lo, hi in zip(BINS, BINS[1:]):
            v = max(float(kind[lo:hi].mean()), 1e-6)
            out.append(int(np.clip(round(8 * (np.log2(v) + 4)), 0, 255)))
    return tuple(out)


# --- picture <-> groups ---------------------------------------------------------------

def _pad(w: int) -> int:
    return -(-w // SEG) * SEG


def _parts(width: int, grey: bool) -> list[tuple[int, int]]:
    """(width, kind) of each part of a group."""
    if grey:
        return [(width, 0), (width, 1)]
    return [(width, 0), (width, 1), (width // 2, 2), (width // 2, 2)]


def _layout(width, height, grey):
    """(groups, padded values per group, kind of each segment)."""
    parts = _parts(width, grey)
    kinds = np.concatenate([np.full(_pad(w) // SEG, k) for w, k in parts])
    return -(-height // 2), sum(_pad(w) for w, _ in parts), kinds


def _groups(img: Image.Image, grey: bool) -> np.ndarray:
    ycc = img.convert("YCbCr")
    y = np.asarray(ycc, dtype=float)[..., 0] - 128
    if len(y) % 2:
        y = np.vstack([y, y[-1:]])
    rows = [(y[0::2] + y[1::2]) / np.sqrt(2), (y[0::2] - y[1::2]) / np.sqrt(2)]
    if not grey:
        w, h = max(1, img.width // 2), len(rows[0])
        small = np.asarray(ycc.resize((w, h), Image.Resampling.BOX), dtype=float) - 128
        rows += [small[..., 1], small[..., 2]]
    out = []
    for r in rows:
        pw = _pad(r.shape[1])
        out.append(np.concatenate([r, np.repeat(r[:, -1:], pw - r.shape[1], axis=1)], axis=1)
                   if pw > r.shape[1] else r)
    return np.concatenate(out, axis=1)


def _picture(groups: np.ndarray, width: int, height: int, grey: bool) -> Image.Image:
    parts, x, rows = _parts(width, grey), 0, []
    for w, _ in parts:
        rows.append(groups[:, x:x + w])
        x += _pad(w)
    s, d = rows[0], rows[1]
    y = np.empty((2 * len(s), width))
    y[0::2], y[1::2] = (s + d) / np.sqrt(2), (s - d) / np.sqrt(2)
    y = y[:height] + 128
    yi = Image.fromarray(np.clip(np.round(y), 0, 255).astype(np.uint8), "L")
    if grey:
        return yi.convert("RGB")
    c = [Image.fromarray(np.clip(np.round(p + 128), 0, 255).astype(np.uint8), "L").resize(
        (width, height), Image.Resampling.BILINEAR) for p in rows[2:]]
    return Image.merge("YCbCr", [yi] + c).convert("RGB")


def _fill_groups(groups: np.ndarray, bad: np.ndarray) -> np.ndarray:
    """Groups of lost channels from the nearest good groups above and below."""
    if not bad.any() or bad.all():
        return groups
    g = groups.copy()
    idx = np.arange(len(g))
    ok = ~bad
    for col in range(g.shape[1]):
        g[bad, col] = np.interp(idx[bad], idx[ok], g[ok, col])
    return g


# --- cells ----------------------------------------------------------------------------

def _cells(m: _Ofdm, n_sym: int, is_train: np.ndarray):
    """Per channel: (symbol, data-cell column) of its cells, symbol by symbol."""
    mask = m._pilot_mask(n_sym)
    n_car = len(m.carriers)
    chan_of = np.arange(n_car) * N_CHANNELS // n_car
    out = [[] for _ in range(N_CHANNELS)]
    for s in np.flatnonzero(~is_train):
        ch = chan_of[np.flatnonzero(~mask[s])]
        for k in range(N_CHANNELS):
            cols = np.flatnonzero(ch == k)
            out[k].append(np.c_[np.full(len(cols), s), cols])
    return [np.concatenate(c) if c else np.zeros((0, 2), int) for c in out]


def _n_symbols(m: _Ofdm, need_reals: int) -> int:
    """Symbols (training included) so that every channel has room for need_reals."""
    per = m.n_data / N_CHANNELS * 2
    data_sym = int(np.ceil(need_reals / per)) + 1
    while True:
        n = data_sym + int(np.ceil(data_sym / (analog.TRAIN_EVERY - 1))) + 1
        is_train, _ = analog._training(n, m.n_data)
        if min(len(c) for c in _cells(m, n, is_train)) * 2 >= need_reals:
            return n
        data_sym += 1


def _slots(n_groups: int) -> int:
    return -(-n_groups // N_CHANNELS)


def _gains(lam: np.ndarray) -> np.ndarray:
    """SoftCast: g ~ lambda^-1/4, mean power g^2 lambda = 0.5 per real (unit complex)."""
    g = np.maximum(lam, 1e-6) ** -0.25
    return g * np.sqrt(0.5 / np.mean(g ** 2 * lam))


# --- transmitter ----------------------------------------------------------------------

def encode(img: Image.Image, grey: bool, modem: str):
    """-> (Meta, OFDM grid of the body: n_sym x n_data complex)."""
    m = get_modem(modem)
    n_groups, per, kinds = _layout(img.width, img.height, grey)
    coef = dct(_groups(img, grey).reshape(n_groups, -1, SEG), norm="ortho", axis=2)
    table = np.ones((3, SEG))
    for k in range(3):
        if (kinds == k).any():
            table[k] = np.mean(coef[:, kinds == k] ** 2, axis=(0, 1))
    n_sym = _n_symbols(m, _slots(n_groups) * per)
    meta = Meta(grey, n_sym, _lam_bytes(table))
    lam = _lam_table(meta.lam)[kinds]                       # segments x SEG
    vals = (coef * _gains(lam)[None]).reshape(n_groups, per)
    is_train, known = analog._training(n_sym, m.n_data)
    grid = known.copy()
    for k, c in enumerate(_cells(m, n_sym, is_train)):
        mine = vals[k::N_CHANNELS].ravel()
        stream = np.zeros(2 * len(c))
        stream[: len(mine)] = mine
        grid[c[:, 0], c[:, 1]] = stream[0::2] + 1j * stream[1::2]
    return meta, grid


def _meta_coded(meta: Meta) -> bytes:
    payload = meta.pack().ljust(_FRAME_BYTES, b"\0")
    payload += struct.pack(">H", binascii.crc_hqx(payload, 0xFFFF))
    return fec.encode_short(payload, header.HEADER_PARITY)


def transmit(source, max_size=image_codec.DEFAULT_MAX_SIZE, grey: bool = False,
             quality: int = DEFAULT_QUALITY, params=None):
    """Picture -> (audio, Layout, the picture as sent: sized, 4:2:0)."""
    from . import pipeline
    modem = params.modem
    img = image_codec._load(source, max_size)
    meta, grid = encode(img, grey, modem)
    m = get_modem(modem)
    layout = Layout(LAYOUT_IMAGE, img.width, img.height, 1, 1)
    image_id = packets.make_image_id(meta.pack(), np.asarray(img.resize((16, 12))).tobytes())
    h = header.Header(modem, "ldpc", 0, 1, 1, 0, image_id, layout)
    fast = pipeline.uses_fast_header(modem)
    gap = np.zeros(int(pipeline.GAP_S * FS))
    body, s0 = [], 0
    for nb in analog._blocks(meta.n_sym):
        body.append(m.modulate_values(grid[s0:s0 + nb].ravel()))
        s0 += nb
    sig = np.concatenate([np.zeros(int(pipeline.LEAD_SILENCE_S * FS)), sync.make_preamble(FS, fast),
                          gap, header.modulate(h, fast), gap,
                          header._modem(fast).modulate_block(_meta_coded(meta)), gap, *body,
                          np.zeros(int(pipeline.TAIL_SILENCE_S * FS))])
    preview = _picture(_groups(img, grey), img.width, img.height, grey)
    return pipeline.AMPLITUDE * sig, layout, preview


def airtime(width, height, grey, quality, modem) -> float:
    from . import pipeline
    m = get_modem(modem)
    fast = pipeline.uses_fast_header(modem)
    n_groups, per, _ = _layout(width, height, grey)
    n = _n_symbols(m, _slots(n_groups) * per)
    return (pipeline.LEAD_SILENCE_S + pipeline.TAIL_SILENCE_S
            + pipeline._sync_samples(FS, fast) / FS + header.n_samples(fast) / FS + pipeline.GAP_S
            + n * m.profile.symbol / FS)


# --- receiver -------------------------------------------------------------------------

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
            return body, d.timing_offset
    return None, d.timing_offset


def receive(samples, data_start: int, h, df: float):
    """(picture, median channel SNR dB) or None (meta frame lost); raises
    analog.NeedMoreAudio while the body has not all arrived."""
    from . import pipeline
    fast = pipeline.uses_fast_header(h.modem)
    m = get_modem(h.modem)
    step = header.n_samples(fast) + int(pipeline.GAP_S * FS)
    if data_start + step > len(samples):
        raise analog.NeedMoreAudio
    raw, timing = _meta_decode(samples, data_start, df, fast)
    if raw is None:
        return None
    meta = Meta.unpack(raw)
    pos = data_start + step + int(round(np.clip(timing, -48, 48)))
    if pos + meta.n_sym * m.profile.symbol > len(samples):
        raise analog.NeedMoreAudio
    is_train, known = analog._training(meta.n_sym, m.n_data)
    ratio = analog._clock(samples, pos, m, analog._blocks(meta.n_sym)[0], df, is_train, known)
    zs, h2s = [], []
    for nb in analog._blocks(meta.n_sym):
        z, h2, t = m.demodulate_values(samples, pos, nb, df, ratio)
        zs.append(z)
        h2s.append(h2)
        pos += nb * m.profile.symbol + int(round(np.clip(t, -48, 48)))
    z, h2 = np.concatenate(zs), np.concatenate(h2s)

    # Noise per CARRIER from the training symbols (before equalization: x |H|^2),
    # averaged over +-4 carriers; per data cell sigma^2 = N0 / |H|^2.
    mask = m._pilot_mask(meta.n_sym)
    n_car = len(m.carriers)
    car_of = np.array([np.flatnonzero(~mask[s]) for s in range(meta.n_sym)])
    err = np.abs(z - known) ** 2 * h2
    acc = np.bincount(car_of[is_train].ravel(), err[is_train].ravel(), n_car)
    cnt = np.bincount(car_of[is_train].ravel(), None, n_car)
    k9 = np.ones(9)
    n0 = np.convolve(acc, k9, "same") / np.maximum(np.convolve(cnt, k9, "same"), 1)
    sigma2 = n0[car_of] / np.maximum(h2, 1e-12) / 2           # per real value

    w, hh = h.layout.width, h.layout.height
    n_groups, per, kinds = _layout(w, hh, meta.grey)
    lam = _lam_table(meta.lam)[kinds]
    g = _gains(lam)
    slots = _slots(n_groups)
    coef = np.zeros((slots * N_CHANNELS, per // SEG, SEG))
    bad = np.zeros(slots * N_CHANNELS, bool)
    snrs = []
    for k, c in enumerate(_cells(m, meta.n_sym, is_train)):
        zc, sc = z[c[:, 0], c[:, 1]], sigma2[c[:, 0], c[:, 1]]
        y = np.empty(2 * len(zc))
        y[0::2], y[1::2] = zc.real, zc.imag
        nv = np.repeat(sc, 2)
        need = slots * per
        y = y[:need].reshape(slots, per // SEG, SEG)
        nv = nv[:need].reshape(slots, per // SEG, SEG)
        gl = g[None] * lam[None]
        coef[k::N_CHANNELS] = gl / (g[None] * gl + nv) * y
        snrs.append(10 * np.log10(0.5 / max(float(np.median(sc)), 1e-12)))
        if snrs[-1] < MIN_CHANNEL_SNR_DB:
            bad[k::N_CHANNELS] = True
    groups = idct(coef, norm="ortho", axis=2).reshape(slots * N_CHANNELS, per)[:n_groups]
    groups = _fill_groups(groups, bad[:n_groups])
    return _picture(groups, w, hh, meta.grey), float(np.median(snrs))
