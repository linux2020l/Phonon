"""Analog pictures: a LINE SCAN over OFDM (air-analog, EXPERIMENTAL, since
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
* Channels and FRONTS: the OFDM data carriers are cut into N_CHANNELS bands.
  The picture is cut into FRONTS horizontal strips; channel k works on strip
  k mod FRONTS together with the other N / FRONTS channels of that strip, which
  take its groups in turn (channel k sends, in slot j, group
  strip_start + j * N / FRONTS + k // FRONTS). While receiving, the picture
  grows in FRONTS places at once, each strip from its top down; a lost band
  costs every (N / FRONTS)-th group of one strip, filled in from the groups
  above and below (always another channel's); nothing else is touched.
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
ANALOG_MODEMS = ("air-analog",)       # the line scan
# + the neural modems, framed like it (phonon.jscc: keep = 0): their OFDM is the same
PROFILE = {m: "air" for m in ANALOG_MODEMS + ("air-jscc-c16-ml", "air-jscc-h16-ml")}
PAPR_DB = 14.0            # E15: 12 dB (the DCT analog's) left a clipping floor of ~23 dB PSNR
TRAIN_EVERY = 16          # one known symbol in 16: ~6 % of the body
BLOCK_SYMBOLS = 48        # demodulated in blocks; timing tracked between them
SEG = 32                  # DCT length along a row
BINS = (0, 1, 2, 4, 8, 16, 32)   # coefficient-index bins for the variances in Meta
N_CHANNELS = 12
FRONTS = 4                # strips scanned at the same time (N_CHANNELS / FRONTS channels each)
MIN_CHANNEL_SNR_DB = 0.0  # a channel below this is not used: its rows come from the neighbours
DEFAULT_QUALITY = 100     # % of each segment's coefficients sent
_META = struct.Struct(">BHB18B")
_FRAME_BYTES = header.PAYLOAD_SIZE - 2        # 22
_TRAIN_KEY = 0xE4E4E4E4    # training values: fmix32(_TRAIN_KEY ^ ((s << 12) | c)), PROTOCOL 12
MAX_PIXELS = 1 << 22      # analog pictures (PROTOCOL 12 / 16.3): 4.2 Mpx, ~2700 symbols


def is_analog(modem: str) -> bool:
    """Framed as an analog picture: the line scan or a neural modem (phonon.jscc)."""
    return modem in PROFILE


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
    """(which body symbols are training, their known QPSK values; 0 elsewhere).
    Spec (PROTOCOL 12): data cell c of training symbol s carries ((1 - 2 b0) + i (1 - 2 b1))
    / sqrt2, b0 / b1 = bits 0 / 1 of fmix32(0xE4E4E4E4 ^ ((s << 12) | c)). A function of
    (s, c) alone: until 2026-11-26 numpy's PCG64 made it (not portable, and the values of
    a symbol depended on the body's length)."""
    is_train = np.arange(n_sym) % TRAIN_EVERY == 0
    known = np.zeros((n_sym, n_data), complex)
    s = np.flatnonzero(is_train).astype(np.uint64)
    keys = (s[:, None] << np.uint64(12)) | np.arange(n_data, dtype=np.uint64)[None, :]
    v = modem_ofdm.fmix32_np(keys ^ np.uint64(_TRAIN_KEY))
    known[is_train] = ((1.0 - 2.0 * (v & np.uint64(1)).astype(float))
                       + 1j * (1.0 - 2.0 * ((v >> np.uint64(1)) & np.uint64(1)).astype(float))) / np.sqrt(2)
    return is_train, known


def _blocks(n_sym: int) -> list[int]:
    """Body block lengths (PROTOCOL 12): blocks of BLOCK_SYMBOLS, the remainder its own
    block if at least half a block, else added to the last one. Every block starts at a
    multiple of 48 (a multiple of the pilot period 4): the pilot pattern, which restarts
    in every block, is then the body-wide one that _cells assumes. (Until 2026-11-26:
    round() + array_split gave blocks of 42 or 50, whose pilots sat elsewhere than the
    plan in every other block, REVIEW 2.5.)"""
    q, r = divmod(n_sym, BLOCK_SYMBOLS)
    if q == 0:
        return [r]
    if r == 0:
        return [BLOCK_SYMBOLS] * q
    if 2 * r >= BLOCK_SYMBOLS:
        return [BLOCK_SYMBOLS] * q + [r]
    return [BLOCK_SYMBOLS] * (q - 1) + [BLOCK_SYMBOLS + r]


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


def _strip(n_groups: int) -> int:
    return -(-n_groups // FRONTS)


def _slots(n_groups: int) -> int:
    return -(-_strip(n_groups) // (N_CHANNELS // FRONTS))


def _channel_groups(k: int, n_groups: int) -> np.ndarray:
    """Group sent by channel k in each slot (-1: none, padding)."""
    per = N_CHANNELS // FRONTS
    strip = _strip(n_groups)
    j = np.arange(_slots(n_groups))
    within = j * per + k // FRONTS
    g = (k % FRONTS) * strip + within
    return np.where((within < strip) & (g < n_groups), g, -1)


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
            if n > 65535:                    # n_sym is 16 bits in the meta frame
                raise ValueError(f"analog picture needs {n} symbols (at most 65535): "
                                 "make it smaller or send less detail")
            return n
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
    if img.width * img.height > MAX_PIXELS:
        raise ValueError(f"analog picture of {img.width} x {img.height} (at most {MAX_PIXELS} pixels)")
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
        idx = _channel_groups(k, n_groups)
        mine = np.where(idx[:, None] >= 0, vals[np.maximum(idx, 0)], 0.0).ravel()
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
                          header.modulate_coded(_meta_coded(meta), fast), gap, *body,
                          np.zeros(int(pipeline.TAIL_SILENCE_S * FS))])
    sig = sig + pipeline.air_pilot(modem, len(sig))    # Doppler pilot (doppler.py)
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
        d = header.demodulate_coded(samples, start, df, fast)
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


CLOCK_SYMBOLS = 33        # the clock search uses the first symbols (3 training symbols)
PROGRESS_SYMBOLS = 8      # a partial picture after at least this many new symbols


def _expected_symbols(m, layout, meta, modem: str = "air-analog") -> int:
    if layout.width * layout.height > MAX_PIXELS:
        return -1
    from . import jscc
    if jscc.is_neural(modem):              # a neural picture: its values decide (keep = 0)
        if meta.keep != jscc.NEURAL_KEEP or (layout.width, layout.height) != jscc.fit_size(layout.width, layout.height):
            return -1
        return jscc.body_symbols(m, jscc.n_values(modem, layout.width, layout.height))
    try:
        return n_symbols(m, _reals_per_channel(layout.width, layout.height, meta.grey, meta.keep))
    except ValueError:
        return -1


class Receiver:
    """The analog picture after its header, decoded while the body arrives.
    step(samples), called with the recording so far (the same positions, more
    audio each time), returns a new partial picture when enough new audio came
    (rows not received yet are grey), else None. Then: lost (the meta frame is
    not decodable), finished and result = (picture, median channel SNR dB)."""

    def __init__(self, h, data_start: int, df: float):
        from . import pipeline
        self.h, self.df = h, df
        self.fast = pipeline.uses_fast_header(h.modem)
        self.m = get_modem(h.modem)
        self.data_start = data_start
        self.step_len = header.n_samples(self.fast) + int(pipeline.GAP_S * FS)
        self.meta = None
        self.neural = False        # a neural picture (phonon.jscc), known with the meta frame
        self.lost = self.finished = False
        self.result = None
        self.ratio = None
        self.z, self.h2 = [], []
        self.done_sym = 0          # symbols in complete blocks
        self.block = 0
        self.shown_sym = 0

    def step(self, samples) -> "Image.Image | None":
        if self.lost or self.finished:
            return None
        m, sym = self.m, self.m.profile.symbol
        if self.meta is None:
            if self.data_start + self.step_len > len(samples):
                return None
            raw, timing = _meta_decode(samples, self.data_start, self.df, self.fast)
            meta = Meta.unpack(raw) if raw is not None else None
            # n_sym follows from the picture size, grey and keep (PROTOCOL 12): a meta
            # frame that disagrees is garbage (REVIEW 3: n_sym 0 crashed, 65535 asked
            # for 2.5 GB), and the check adds 16 bits to its CRC-16.
            from . import jscc
            self.neural = jscc.is_neural(self.h.modem)
            if meta is None or not (self.neural or 1 <= meta.keep <= SEG) or meta.n_sym != _expected_symbols(
                    m, self.h.layout, meta, self.h.modem):
                self.lost = True
                return None
            self.meta = meta
            self.pos = self.data_start + self.step_len + int(round(np.clip(timing, -48, 48)))
            self.is_train, self.known = _training(meta.n_sym, m.n_data)
            self.blocks = _blocks(meta.n_sym)
        n_sym = self.meta.n_sym
        if self.pos + (n_sym - self.done_sym) * sym + 2 * sym <= len(samples):
            avail = n_sym                                  # the body is all here
        else:                                              # 2 symbols margin: drift, timing steps
            avail = min(n_sym, self.done_sym + max(0, (len(samples) - self.pos) // sym - 2))
        if self.ratio is None:
            nc = min(self.blocks[0], CLOCK_SYMBOLS)
            if avail < nc:
                return None
            self.ratio = _clock(samples, self.pos, m, nc, self.df, self.is_train, self.known)
        while self.block < len(self.blocks) and self.done_sym + self.blocks[self.block] <= avail:
            nb = self.blocks[self.block]
            z, h2, t = m.demodulate_values(samples, self.pos, nb, self.df, self.ratio)
            self.z.append(z)
            self.h2.append(h2)
            self.pos += nb * sym + int(round(np.clip(t, -48, 48)))
            self.done_sym += nb
            self.block += 1
        if self.done_sym == n_sym:
            self.finished = True
            self.result = self._picture(np.concatenate(self.z), np.concatenate(self.h2), n_sym)
            return self.result[0]
        if self.neural or avail - self.shown_sym < PROGRESS_SYMBOLS:
            return None                                    # neural: the picture at the end only
        z, h2 = list(self.z), list(self.h2)
        extra = avail - self.done_sym
        if extra >= 4:                                     # the block that is still arriving
            try:
                pz, ph, _ = m.demodulate_values(samples, self.pos, extra, self.df, self.ratio)
                z.append(pz)
                h2.append(ph)
            except ValueError:
                extra = 0
        else:
            extra = 0
        n = self.done_sym + extra
        if n == 0:
            return None
        self.shown_sym = avail
        return self._picture(np.concatenate(z), np.concatenate(h2), n)[0]

    def _picture(self, z, h2, n):
        """Picture from the first n body symbols (the rest: not received = grey)."""
        m, meta = self.m, self.meta
        if self.neural:                                    # the whole body: the decoder network
            from . import jscc
            v, rel, snr = jscc.received_values(m, z, h2, n)
            w, hh = self.h.layout.width, self.h.layout.height
            return jscc.picture(self.h.modem, w, hh, v, rel), snr
        is_train, known = self.is_train[:n], self.known[:n]
        if not is_train.any():
            return Image.new("RGB", (self.h.layout.width, self.h.layout.height), (128,) * 3), float("nan")
        mask = m._pilot_mask(n)
        n_car = len(m.carriers)
        car_of = np.array([np.flatnonzero(~mask[s]) for s in range(n)])
        # Noise per CARRIER from the training symbols (before equalization: x |H|^2),
        # averaged over +-4 carriers; per data cell sigma^2 = N0 / |H|^2.
        err = np.abs(z - known) ** 2 * h2
        acc = np.bincount(car_of[is_train].ravel(), err[is_train].ravel(), n_car)
        cnt = np.bincount(car_of[is_train].ravel(), None, n_car)
        k9 = np.ones(9)
        n0 = np.convolve(acc, k9, "same") / np.maximum(np.convolve(cnt, k9, "same"), 1)
        sigma2 = n0[car_of] / np.maximum(h2, 1e-12) / 2           # per real value

        w, hh = self.h.layout.width, self.h.layout.height
        n_groups, n_seg, kinds = _layout(w, hh, meta.grey)
        keep = meta.keep
        lam = _lam_table(meta.lam)[kinds][:, :keep]
        g = _gains(lam)
        gl = g * lam
        slots = _slots(n_groups)
        coef = np.zeros((n_groups, n_seg, SEG))
        bad = np.zeros(n_groups, bool)
        snrs = []
        need = slots * n_seg * keep
        if not hasattr(self, "_cells"):
            self._cells = _cells(m, meta.n_sym, self.is_train)
        for k, c in enumerate(self._cells):
            c = c[c[:, 0] < n]                                   # the cells received so far
            if not len(c):
                continue
            zc, sc = z[c[:, 0], c[:, 1]], sigma2[c[:, 0], c[:, 1]]
            got = min(2 * len(zc), need)
            y = np.zeros(need)
            nv = np.full(need, np.inf)                            # not received: LLSE gives 0
            y[0:got:2], y[1:got:2] = zc.real[: (got + 1) // 2], zc.imag[: got // 2]
            nv[:got] = np.repeat(sc, 2)[:got]
            y, nv = y.reshape(slots, n_seg, keep), nv.reshape(slots, n_seg, keep)
            est = gl[None] / (g[None] * gl[None] + nv) * y
            snrs.append(10 * np.log10(0.5 / max(float(np.median(sc)), 1e-12)))
            idx = _channel_groups(k, n_groups)
            ok = idx >= 0
            coef[idx[ok], :, :keep] = est[ok]
            if snrs[-1] < MIN_CHANNEL_SNR_DB:
                bad[idx[ok]] = True
        groups = idct(coef, norm="ortho", axis=2).reshape(n_groups, -1)
        groups = _fill_groups(groups, bad)
        return _picture(groups, w, hh, meta.grey), (float(np.median(snrs)) if snrs else float("nan"))


def receive(samples, data_start: int, h, df: float):
    """Decode the analog picture whose header was read; data_start = the sample
    where the meta frame begins. Returns (picture, median channel SNR dB) or
    None (meta frame lost). Raises NeedMoreAudio if the body is not all there."""
    r = Receiver(h, data_start, df)
    r.step(samples)
    if r.lost:
        return None
    if not r.finished:
        raise NeedMoreAudio
    return r.result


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
