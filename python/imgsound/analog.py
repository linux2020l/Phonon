"""Analog pictures: a LINE SCAN over OFDM (air-scan-analog, EXPERIMENTAL, since
2026-11-26; DESIGN E15). Graceful degradation instead of the digital cliff.

It replaced the DCT analog modems narrow-analog / air-analog (2026-11-25, E4):
they spread every DCT coefficient of the whole picture over the whole band (a
permutation), so a lost part of the band (a headset mic cutting above 15 kHz,
a room's notches, a speaker's roll-off) became noise over the WHOLE picture:
"porridge" in live runs. E15 compared them with two line scans; this one won:
the same airtime and the same quality in plain noise (within ~1 dB from 15 to
30 dB), 4-9 dB better where the DCT analog broke (headset band, a 7 kHz
speaker, a measured room). An FM line scan like SSTV (12 FM channels) was
2-4x slower for the same quality and weaker in rooms (a 1.5 ms FM pixel
smears over 20-40 ms of reflections). Code of both: commit f7fa25b.

How it works
------------
* Row groups: group g = picture rows 2g and 2g+1. The two luma rows become
  their sum and difference (/sqrt 2); chroma (4:2:0) adds one Cb and one Cr
  row at half width. Values minus 128; each part padded to whole segments.
* Local compaction: a DCT over SEG = 32 pixels along each row. Only the
  lowest `keep` coefficients of each segment are sent (keep = SEG x quality %,
  "detail sent"): fewer = shorter airtime, softer horizontally.
* Channels: the OFDM data carriers are cut into N_CHANNELS bands; group g goes
  to channel g mod N, its slot g // N. A lost band costs every N-th group,
  filled in from the groups above and below; nothing else is touched.
* SoftCast power allocation per coefficient index (g ~ lambda^-1/4) and an
  LLSE receiver (x = g lambda / (g^2 lambda + sigma^2) y), sigma^2 per carrier
  from the training symbols. Echoes up to the cyclic prefix (20 ms, air
  profile) are equalized by the data modem's own channel estimate (pilots).

Signal
------
    | lead | preamble | gap | header | gap | meta frame | gap | body | tail |

* preamble + header as every segment (pipeline); the header's modem id says
  analog, its layout gives the picture size. Fast header (the air profile).
* meta frame: coded and modulated like the header (RS(34,18) + CRC-16):
  flags (bit 0 grey), n_sym (2 bytes), keep, then log2 variance of 6
  coefficient-index bins (0, 1, 2-3, 4-7, 8-15, 16-31) for each kind (luma
  sum, luma difference, chroma): byte b = 8 (log2 lambda + 4).
* body: OFDM (air profile carriers, scattered pilots, prefix), a known QPSK
  training symbol every TRAIN_EVERY-th symbol, demodulated in blocks of
  BLOCK_SYMBOLS (timing tracked between them, the clock found on the first
  block's training symbols). Data cell of symbol s on carrier j belongs to
  channel j * N // n_carriers; each channel's cells, symbol by symbol and
  carrier by carrier, carry its groups in order, two real values per cell.
"""

import binascii
import struct
from dataclasses import dataclass

import numpy as np
from PIL import Image
from scipy.fft import dct, idct, irfft

from . import fec, header, image_codec, modem_ofdm, packets, sync
from .image_codec import LAYOUT_IMAGE, Layout

FS = 48000
ANALOG_MODEMS = ("air-scan-analog",)
PROFILE = {"air-scan-analog": "air"}
PAPR_DB = 14.0            # E15: 12 dB (the DCT analog's) left a clipping floor of ~23 dB PSNR
TRAIN_EVERY = 16          # one known symbol in 16: ~6 % of the body
BLOCK_SYMBOLS = 48        # demodulated in blocks; timing tracked between them
SEG = 32                  # DCT length along a row
BINS = (0, 1, 2, 4, 8, 16, 32)   # coefficient-index bins for the variances in Meta
N_CHANNELS = 12
MIN_CHANNEL_SNR_DB = 0.0  # a channel below this is not used: its rows come from the neighbours
DEFAULT_QUALITY = 100     # % of each segment's coefficients sent
_META = struct.Struct(">BHB18B")
_FRAME_BYTES = header.PAYLOAD_SIZE - 2        # 22
_SEED_TRAIN = 0xE4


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
        self.description = (f"ANALOG picture (experimental), line scan over OFDM ({p.name} profile, "
                            f"{len(self.carriers)} carriers in {N_CHANNELS} bands of rows): noise "
                            "softens it, a lost band costs lines, never the whole picture")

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


# --- Meta ---------------------------------------------------------------------------

@dataclass(frozen=True)
class Meta:
    grey: bool
    n_sym: int
    keep: int                 # coefficients sent per segment, 1..SEG
    lam: tuple                # 18 bytes: 3 kinds x 6 bins

    def pack(self) -> bytes:
        return _META.pack(int(self.grey), self.n_sym, self.keep, *self.lam)

    @staticmethod
    def unpack(b: bytes) -> "Meta":
        v = _META.unpack(b[: _META.size])
        return Meta(bool(v[0] & 1), v[1], v[2], tuple(v[3:21]))


def _lam_table(meta_lam) -> np.ndarray:
    """(3 kinds, SEG) variances from the 18 bytes."""
    b = np.asarray(meta_lam, float).reshape(3, len(BINS) - 1)
    return (2.0 ** (b / 8 - 4))[:, np.searchsorted(BINS, np.arange(SEG), side="right") - 1]


def _lam_bytes(table: np.ndarray) -> tuple:
    out = []
    for kind in table:
        for lo, hi in zip(BINS, BINS[1:]):
            v = max(float(kind[lo:hi].mean()), 1e-6)
            out.append(int(np.clip(round(8 * (np.log2(v) + 4)), 0, 255)))
    return tuple(out)


def keep_for(quality: int) -> int:
    return int(np.clip(int(np.ceil(SEG * min(max(quality, 1), 100) / 100)), 1, SEG))


# --- picture <-> row groups -----------------------------------------------------------

def _pad(w: int) -> int:
    return -(-w // SEG) * SEG


def _parts(width: int, grey: bool) -> list[tuple[int, int]]:
    """(width, kind) of each part of a group: 0 luma sum, 1 luma difference, 2 chroma."""
    if grey:
        return [(width, 0), (width, 1)]
    return [(width, 0), (width, 1), (width // 2, 2), (width // 2, 2)]


def _layout(width, height, grey):
    """(groups, segments per group, kind of each segment)."""
    kinds = np.concatenate([np.full(_pad(w) // SEG, k) for w, k in _parts(width, grey)])
    return -(-height // 2), len(kinds), kinds


def _groups(img: Image.Image, grey: bool) -> np.ndarray:
    ycc = img.convert("YCbCr")
    y = np.asarray(ycc, dtype=float)[..., 0] - 128
    if len(y) % 2:                                   # odd height: repeat the last row
        y = np.vstack([y, y[-1:]])
    rows = [(y[0::2] + y[1::2]) / np.sqrt(2), (y[0::2] - y[1::2]) / np.sqrt(2)]
    if not grey:
        small = np.asarray(ycc.resize((max(1, img.width // 2), len(rows[0])), Image.Resampling.BOX),
                           dtype=float) - 128
        rows += [small[..., 1], small[..., 2]]
    out = []
    for r in rows:
        pw = _pad(r.shape[1])
        out.append(np.concatenate([r, np.repeat(r[:, -1:], pw - r.shape[1], axis=1)], axis=1)
                   if pw > r.shape[1] else r)
    return np.concatenate(out, axis=1)


def _picture(groups: np.ndarray, width: int, height: int, grey: bool) -> Image.Image:
    rows, x = [], 0
    for w, _ in _parts(width, grey):
        rows.append(groups[:, x:x + w])
        x += _pad(w)
    s, d = rows[0], rows[1]
    y = np.empty((2 * len(s), width))
    y[0::2], y[1::2] = (s + d) / np.sqrt(2), (s - d) / np.sqrt(2)
    yi = Image.fromarray(np.clip(np.round(y[:height] + 128), 0, 255).astype(np.uint8), "L")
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
    for col in range(g.shape[1]):
        g[bad, col] = np.interp(idx[bad], idx[~bad], g[~bad, col])
    return g


# --- the plan both sides compute --------------------------------------------------------

def _training(n_sym: int, n_data: int):
    is_train = np.arange(n_sym) % TRAIN_EVERY == 0
    rng = np.random.default_rng(_SEED_TRAIN)
    known = (rng.choice([-1, 1], (n_sym, n_data)) + 1j * rng.choice([-1, 1], (n_sym, n_data))) / np.sqrt(2)
    return is_train, known


def _blocks(n_sym: int) -> list[int]:
    n = max(1, round(n_sym / BLOCK_SYMBOLS))
    return [len(b) for b in np.array_split(np.arange(n_sym), n)]


def _cells(m: AnalogOfdm, n_sym: int, is_train: np.ndarray):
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


def _slots(n_groups: int) -> int:
    return -(-n_groups // N_CHANNELS)


def _reals_per_channel(width, height, grey, keep) -> int:
    n_groups, n_seg, _ = _layout(width, height, grey)
    return _slots(n_groups) * n_seg * keep


def n_symbols(m: AnalogOfdm, need_reals: int) -> int:
    """Body symbols (training included) so that every channel has room for need_reals."""
    data_sym = int(np.ceil(need_reals / (m.n_data / N_CHANNELS * 2))) + 1
    while True:
        n = data_sym + int(np.ceil(data_sym / (TRAIN_EVERY - 1))) + 1
        is_train, _ = _training(n, m.n_data)
        if min(len(c) for c in _cells(m, n, is_train)) * 2 >= need_reals:
            return min(n, 65535)
        data_sym += 1


def _gains(lam: np.ndarray) -> np.ndarray:
    """SoftCast: g ~ lambda^-1/4, mean power g^2 lambda = 0.5 per real (unit complex)."""
    g = np.maximum(lam, 1e-6) ** -0.25
    return g * np.sqrt(0.5 / np.mean(g ** 2 * lam))


# --- transmitter ----------------------------------------------------------------------

def encode(img: Image.Image, grey: bool, quality: int, modem: str):
    """-> (Meta, body grid n_sym x n_data, preview = what a receiver sees without noise)."""
    m = get_modem(modem)
    keep = keep_for(quality)
    n_groups, n_seg, kinds = _layout(img.width, img.height, grey)
    coef = dct(_groups(img, grey).reshape(n_groups, n_seg, SEG), norm="ortho", axis=2)
    table = np.ones((3, SEG))
    for k in range(3):
        if (kinds == k).any():
            table[k] = np.mean(coef[:, kinds == k] ** 2, axis=(0, 1))
    n_sym = n_symbols(m, _reals_per_channel(img.width, img.height, grey, keep))
    meta = Meta(grey, n_sym, keep, _lam_bytes(table))
    lam = _lam_table(meta.lam)[kinds][:, :keep]                # segments x keep
    sent = coef[:, :, :keep]
    vals = (sent * _gains(lam)[None]).reshape(n_groups, n_seg * keep)
    is_train, known = _training(n_sym, m.n_data)
    grid = known.copy()
    for k, c in enumerate(_cells(m, n_sym, is_train)):
        mine = vals[k::N_CHANNELS].ravel()
        stream = np.zeros(2 * len(c))
        stream[: len(mine)] = mine
        grid[c[:, 0], c[:, 1]] = stream[0::2] + 1j * stream[1::2]
    kept = np.zeros_like(coef)
    kept[:, :, :keep] = sent
    preview = _picture(idct(kept, norm="ortho", axis=2).reshape(n_groups, -1),
                       img.width, img.height, grey)
    return meta, grid, preview


def _meta_coded(meta: Meta) -> bytes:
    payload = meta.pack().ljust(_FRAME_BYTES, b"\0")
    payload += struct.pack(">H", binascii.crc_hqx(payload, 0xFFFF))
    return fec.encode_short(payload, header.HEADER_PARITY)


def transmit(source, max_size=image_codec.DEFAULT_MAX_SIZE, grey: bool = False,
             quality: int = DEFAULT_QUALITY, params=None):
    """Picture -> (audio signal, Layout, preview). params: pipeline.ProtocolParams
    with an analog modem."""
    from . import pipeline
    modem = params.modem
    img = image_codec._load(source, max_size)                 # RGB, sized like WebP
    meta, grid, preview = encode(img, grey, quality, modem)
    m = get_modem(modem)
    layout = Layout(LAYOUT_IMAGE, img.width, img.height, 1, 1)
    image_id = packets.make_image_id(meta.pack(), np.asarray(img.resize((16, 12))).tobytes())
    h = header.Header(modem, "ldpc", 0, 1, 1, 0, image_id, layout)
    fast = pipeline.uses_fast_header(modem)
    gap = np.zeros(int(pipeline.GAP_S * FS))
    body, s0 = [], 0
    for nb in _blocks(meta.n_sym):
        body.append(m.modulate_values(grid[s0:s0 + nb].ravel()))
        s0 += nb
    sig = np.concatenate([np.zeros(int(pipeline.LEAD_SILENCE_S * FS)), sync.make_preamble(FS, fast),
                          gap, header.modulate(h, fast), gap,
                          header._modem(fast).modulate_block(_meta_coded(meta)), gap, *body,
                          np.zeros(int(pipeline.TAIL_SILENCE_S * FS))])
    return pipeline.AMPLITUDE * sig, layout, preview


def airtime(width, height, grey, quality, modem) -> float:
    from . import pipeline
    m = get_modem(modem)
    fast = pipeline.uses_fast_header(modem)
    n = n_symbols(m, _reals_per_channel(width, height, grey, keep_for(quality)))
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
    """Decode the analog picture whose header was read; data_start = the sample
    where the meta frame begins. Returns (picture, median channel SNR dB) or
    None (meta frame lost). Raises NeedMoreAudio if the body is not all there."""
    from . import pipeline
    fast = pipeline.uses_fast_header(h.modem)
    m = get_modem(h.modem)
    step = header.n_samples(fast) + int(pipeline.GAP_S * FS)
    if data_start + step > len(samples):
        raise NeedMoreAudio
    raw, timing = _meta_decode(samples, data_start, df, fast)
    if raw is None:
        return None
    meta = Meta.unpack(raw)
    if not 1 <= meta.keep <= SEG:
        return None
    pos = data_start + step + int(round(np.clip(timing, -48, 48)))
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
    n_groups, n_seg, kinds = _layout(w, hh, meta.grey)
    keep = meta.keep
    lam = _lam_table(meta.lam)[kinds][:, :keep]
    g = _gains(lam)
    slots = _slots(n_groups)
    coef = np.zeros((slots * N_CHANNELS, n_seg, SEG))
    bad = np.zeros(slots * N_CHANNELS, bool)
    snrs = []
    need = slots * n_seg * keep
    for k, c in enumerate(_cells(m, meta.n_sym, is_train)):
        zc, sc = z[c[:, 0], c[:, 1]], sigma2[c[:, 0], c[:, 1]]
        y = np.empty(2 * len(zc))
        y[0::2], y[1::2] = zc.real, zc.imag
        nv = np.repeat(sc, 2)
        y = y[:need].reshape(slots, n_seg, keep)
        nv = nv[:need].reshape(slots, n_seg, keep)
        gl = g[None] * lam[None]
        coef[k::N_CHANNELS, :, :keep] = gl / (g[None] * gl + nv) * y
        snrs.append(10 * np.log10(0.5 / max(float(np.median(sc)), 1e-12)))
        if snrs[-1] < MIN_CHANNEL_SNR_DB:
            bad[k::N_CHANNELS] = True
    groups = idct(coef, norm="ortho", axis=2).reshape(slots * N_CHANNELS, -1)[:n_groups]
    groups = _fill_groups(groups, bad[:n_groups])
    return _picture(groups, w, hh, meta.grey), float(np.median(snrs))


CLOCK_GRID_PPM = np.arange(-120, 121, 10)


def _clock(samples, pos, m, nb, df, is_train, known):
    """The clock drift (recording samples per sent sample) that gives the
    smallest error on the first block's training symbols. The digital receiver
    learns the drift from decoded blocks or a search when codewords fail; an
    analog block decodes "something" at any drift, so the known training symbols
    judge instead. Unknown drift cost the DCT analog ~16 dB of carrier SNR at
    30 ppm (one 2.8 s block). A grid of 10 ppm, then +-5 ppm around the best in 2.5 ppm."""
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
    return layout, [picture_png(pic)], (f"analog line scan: {keep_for(quality)}/{SEG} of each "
                                        f"segment's detail ({'grey' if grey else 'colour'}), "
                                        f"{secs:.1f} s on air")
