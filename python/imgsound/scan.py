"""Parallel line-scan analog pictures (SSTV-like FM, N channels at once).

Why (2026-11-26): the DCT analog modems (analog.py) spread every coefficient
over the whole band (a permutation). Live, a lost part of the band (a headset
mic cutting above 15 kHz, a room's notches) then became noise over the WHOLE
picture: "porridge". Here each pixel has its own place in time and frequency,
as in SSTV: a lost channel or a click spoils a few lines or pixels, never all.

Signal
------
    | lead | preamble | gap | header | gap | meta frame | gap | body | tail |

preamble + header as every segment (pipeline); the meta frame is coded and
modulated like the header (RS(34,18) + CRC-16, the header's modem). Body:

* N_CHANNELS FM channels, centres spaced evenly over the profile band; channel
  k sends brightness v (0..255) as the frequency
      f = centre_k + dev * (v / 127.5 - 1)
  continuous phase, PIXEL_S per pixel, the frequency path smoothed by a Hann
  window one pixel long (limits the spectrum to ~ +-(dev + 1 / (2 PIXEL_S))).
  Constant envelope per channel: the frequency response of a speaker / room
  changes a channel's level, not the picture (FM ignores the amplitude), and an
  AGC does not matter.
* A PILOT tone (plain sine, below the first channel). The receiver follows its
  phase to map recording time to transmitter time: clock error AND a phone
  moving while it listens (acoustic Doppler = a time warp), so the lines do not
  slant. No sync pulses per line (SSTV spends ~10 % of its time on them).
* Picture: YCbCr. Grey: one row = one "group". Colour: a group = two Y rows +
  one Cb + one Cr row at half width (4:2:0, like Robot 36). Groups go to the
  channels in turn (group g on channel g mod N, its slot g // N): the picture
  fills from the top, N groups at a time, and a lost channel costs every N-th
  group, which the receiver fills in from the groups above and below.

Receiver: the body is cut out (from the meta frame's timing), one FFT, then per
channel the bins around its centre shifted to 0 and transformed back at a
lower rate (a filter bank in one go); the pixel's frequency is the phase turn
over its middle part divided by its duration (a discriminator). Pixels whose
channel is weak or whose frequency is far outside the swing (clicks: the FM
threshold) are flagged and filled in from their vertical neighbours.
"""

import binascii
import struct
from dataclasses import dataclass

import numpy as np
from PIL import Image

from . import fec, header, image_codec, packets, sync
from .image_codec import LAYOUT_IMAGE, Layout

FS = 48000


@dataclass(frozen=True)
class ScanProfile:
    name: str
    band_hz: tuple[float, float]   # the channels' band
    n_channels: int
    pilot_hz: float
    guard: float = 0.16            # share of the channel spacing kept free (both sides)
    rms: float = 0.3               # body RMS before pipeline.AMPLITUDE (= the OFDM modems')

    @property
    def spacing_hz(self) -> float:
        return (self.band_hz[1] - self.band_hz[0]) / self.n_channels

    def centres(self) -> np.ndarray:
        return self.band_hz[0] + (np.arange(self.n_channels) + 0.5) * self.spacing_hz

    def deviation(self, pixel_samples: int) -> float:
        """Peak deviation for a pixel length: Carson's bandwidth 2 (dev + fm)
        filling the channel minus the guard."""
        fm = FS / (2 * pixel_samples)
        return 0.5 * (1 - self.guard) * self.spacing_hz - fm


PROFILES = {
    # 1-15 kHz: inside a headset mic (cuts above ~15 kHz) and a phone speaker.
    "air-scan": ScanProfile("air-scan", (1000.0, 15000.0), 12, 800.0),
}
DEFAULT_QUALITY = 50
META_SIZE = 16
_META = struct.Struct(">BBHB")          # flags (bit 0 grey), channels, pixel samples, version
_FRAME_BYTES = header.PAYLOAD_SIZE - 2


def pixel_samples(quality: int) -> int:
    """quality 1..100 -> samples per pixel: 1.5 ms (fast, noisier) .. 4 ms."""
    q = min(max(int(quality), 1), 100)
    return int(round((1.5 + 2.5 * (q - 1) / 99) * FS / 1000))


@dataclass(frozen=True)
class Meta:
    grey: bool
    n_channels: int
    pixel_samples: int

    def pack(self) -> bytes:
        return _META.pack(int(self.grey), self.n_channels, self.pixel_samples, 1).ljust(META_SIZE, b"\0")

    @staticmethod
    def unpack(b: bytes) -> "Meta":
        flags, n, px, _version = _META.unpack(b[: _META.size])
        return Meta(bool(flags & 1), n, px)


class ScanModem:
    """The bits of a modem the rest of the program asks for (name, description)."""

    def __init__(self, profile: ScanProfile):
        self.profile = profile
        self.name = profile.name
        self.sample_rate = FS
        lo, hi = profile.band_hz
        self.description = (f"ANALOG picture, line scan (FM like SSTV): {profile.n_channels} "
                            f"channels in parallel, {lo / 1000:g}-{hi / 1000:g} kHz, pilot "
                            f"{profile.pilot_hz:g} Hz; noise and lost channels spoil lines, "
                            "not the whole picture")


def get_modem(name: str) -> ScanModem:
    return ScanModem(PROFILES[name])


# --- picture <-> groups ------------------------------------------------------------

def _planes(img: Image.Image, grey: bool) -> list[np.ndarray]:
    ycc = img.convert("YCbCr")
    out = [np.asarray(ycc, dtype=float)[..., 0]]
    if not grey:
        w, h = max(1, img.width // 2), max(1, img.height // 2)
        small = np.asarray(ycc.resize((w, h), Image.Resampling.BOX), dtype=float)
        out += [small[..., 1], small[..., 2]]
    return out


def _group_shape(width: int, height: int, grey: bool) -> tuple[int, int]:
    """(number of groups, pixels per group)."""
    if grey:
        return height, width
    return height // 2, 2 * width + 2 * (width // 2)


def _to_groups(planes, grey: bool) -> np.ndarray:
    if grey:
        return planes[0]
    y, cb, cr = planes
    g = y.shape[0] // 2
    return np.concatenate([y[0:2 * g:2], y[1:2 * g:2], cb[:g], cr[:g]], axis=1)


def _from_groups(groups: np.ndarray, width: int, height: int, grey: bool) -> Image.Image:
    if grey:
        y = groups
        return Image.fromarray(np.clip(np.round(y), 0, 255).astype(np.uint8), "L").convert("RGB")
    g, w2 = groups.shape[0], width // 2
    y = np.zeros((height, width))
    y[0:2 * g:2], y[1:2 * g:2] = groups[:, :width], groups[:, width:2 * width]
    if height > 2 * g:                       # odd height: repeat the last row
        y[2 * g:] = y[2 * g - 1]
    cb = groups[:, 2 * width:2 * width + w2]
    cr = groups[:, 2 * width + w2:]
    planes = [Image.fromarray(np.clip(np.round(p), 0, 255).astype(np.uint8), "L") for p in (y, cb, cr)]
    planes[1:] = [p.resize((width, height), Image.Resampling.BILINEAR) for p in planes[1:]]
    return Image.merge("YCbCr", planes).convert("RGB")


def _slots(n_groups: int, n_channels: int) -> int:
    return -(-n_groups // n_channels)


# --- body: modulate / demodulate ----------------------------------------------------

def modulate(groups: np.ndarray, prof: ScanProfile, px: int) -> np.ndarray:
    """Groups (n_groups x pixels, 0..255) -> body audio."""
    n_groups, per = groups.shape
    n, slots = prof.n_channels, _slots(n_groups, prof.n_channels)
    dev = prof.deviation(px)
    total = slots * per * px
    win = np.hanning(px + 2)[1:-1]
    win /= win.sum()
    body = np.zeros(total)
    for k, fc in enumerate(prof.centres()):
        mine = groups[k::n]
        v = np.full((slots, per), 127.5)
        v[: len(mine)] = mine
        f = fc + dev * (v.ravel() / 127.5 - 1)
        path = np.convolve(np.repeat(f, px), win, mode="same")
        body += np.cos(2 * np.pi * np.cumsum(path) / FS)
    body += 0.5 * np.cos(2 * np.pi * prof.pilot_hz * np.arange(total) / FS)
    body *= prof.rms / np.sqrt(np.mean(body ** 2))
    return np.clip(body, -1, 1)


def _baseband(spec: np.ndarray, m: int, f0: float, half_bw: float, dec: int):
    """Bins within f0 +- half_bw of a length-m FFT, moved to 0, back at rate
    FS / dec (a raised-cosine edge over the outer 20 %). Returns (z, the mixing
    frequency actually used = a whole bin)."""
    k0 = int(round(f0 * m / FS))
    md = -(-m // dec)
    half = int(half_bw * m / FS)
    k = np.arange(-half, half + 1)
    taper = np.clip((half + 1 - np.abs(k)) / (0.2 * half + 1), 0, 1)
    taper = np.sin(np.pi / 2 * taper) ** 2
    out = np.zeros(md, dtype=complex)
    out[k % md] = spec[k0 + k] * taper
    return np.fft.ifft(out), k0 * FS / m


def demodulate(samples: np.ndarray, start: int, n_groups: int, per: int, prof: ScanProfile,
               px: int):
    """Body at `start` (recording samples) -> (groups 0..255, bad mask, channel SNR dB)."""
    n, slots = prof.n_channels, _slots(n_groups, prof.n_channels)
    total = slots * per * px
    pad = 2048
    lo = max(start - pad, 0)
    x = samples[lo: start + int(total * 1.003) + pad]
    if len(x) < start - lo + total:
        raise ValueError("body incomplete")
    m = len(x)
    spec = np.fft.fft(x)
    b0 = start - lo                                     # body start within x

    # Pilot: its phase maps recording samples to transmitter samples (tau).
    dec_p = 240                                         # 200 Hz
    zp, fmix = _baseband(spec, m, prof.pilot_hz, 40.0, dec_p)
    rx_idx = np.arange(len(zp)) * dec_p
    phase = np.unwrap(np.angle(zp)) + 2 * np.pi * fmix * rx_idx / FS
    phase -= np.interp(b0, rx_idx, phase)
    tau = phase * FS / (2 * np.pi * prof.pilot_hz)       # transmitter samples since the body start
    if not np.all(np.diff(tau) > 0):                     # pilot lost: assume no clock error
        tau = rx_idx - float(b0)

    dev = prof.deviation(px)
    dec = 16                                            # 3 kHz complex: +-1.5 kHz >= half a channel
    edges = np.arange(slots * per) * px                 # pixel starts, transmitter samples
    a = np.interp(edges + 0.2 * px, tau, rx_idx) / dec   # its middle 60 %, in z samples
    b = np.interp(edges + 0.8 * px, tau, rx_idx) / dec
    groups = np.full((slots * n, per), 127.5)
    bad = np.zeros((slots * n, per), dtype=bool)
    level = np.zeros(n)
    snr = np.zeros(n)
    noise_bins = _guard_noise(spec, m, prof)
    for k, fc in enumerate(prof.centres()):
        z, fmk = _baseband(spec, m, fc, prof.spacing_hz / 2, dec)
        ph = np.unwrap(np.angle(z))
        t = np.arange(len(z))
        pa, pb = np.interp(a, t, ph), np.interp(b, t, ph)
        f = (pb - pa) * FS / (2 * np.pi * 0.6 * px) + fmk * (b - a) * dec / (0.6 * px)
        v = (np.clip((f - fc) / dev, -1.5, 1.5) + 1) * 127.5
        amp = np.interp((a + b) / 2, t, np.abs(z))
        level[k] = np.median(amp)
        sig_bins = np.abs(spec[_bins(m, fc, prof.spacing_hz / 2 * (1 - prof.guard))]) ** 2
        snr[k] = 10 * np.log10(max(sig_bins.sum() / (noise_bins * len(sig_bins)) - 1, 1e-3))
        rows = slice(k, slots * n, n)
        groups[rows] = v.reshape(slots, per)
        bad[rows] = (np.abs(f - fc) > 1.25 * dev).reshape(slots, per) | \
                    (amp < 0.25 * level[k]).reshape(slots, per)
    # A channel far below the others (a notch, a mic's cut-off): all of it is bad.
    weak = level < 0.1 * np.median(level)
    for k in np.flatnonzero(weak):
        bad[k::n] = True
    return groups[:n_groups], bad[:n_groups], float(np.median(snr))


def _bins(m: int, f0: float, half_bw: float) -> np.ndarray:
    return np.arange(int((f0 - half_bw) * m / FS), int((f0 + half_bw) * m / FS) + 1)


def _guard_noise(spec, m, prof: ScanProfile) -> float:
    """Noise power per bin, from the guards between the channels (median)."""
    c, s = prof.centres(), prof.spacing_hz
    gaps = [_bins(m, ci + s / 2, s * prof.guard / 4) for ci in c[:-1]]
    p = np.abs(spec[np.concatenate(gaps)]) ** 2
    return float(np.median(p)) + 1e-30


def _fill(groups: np.ndarray, bad: np.ndarray) -> np.ndarray:
    """Bad pixels from the nearest good ones above and below (same column)."""
    g = groups.copy()
    if not bad.any():
        return g
    rows = np.arange(len(g))
    for col in np.flatnonzero(bad.any(axis=0)):
        ok = ~bad[:, col]
        if ok.sum() >= 2:
            g[~ok, col] = np.interp(rows[~ok], rows[ok], g[ok, col])
        elif ok.sum() == 1:
            g[~ok, col] = g[ok, col][0]
    return g


# --- transmitter / receiver in the program's terms (as analog.py) -------------------

def _meta_coded(meta: Meta) -> bytes:
    payload = meta.pack().ljust(_FRAME_BYTES, b"\0")
    payload += struct.pack(">H", binascii.crc_hqx(payload, 0xFFFF))
    return fec.encode_short(payload, header.HEADER_PARITY)


def encode(img: Image.Image, grey: bool, quality: int, modem: str):
    """-> (Meta, groups)."""
    prof = PROFILES[modem]
    meta = Meta(grey, prof.n_channels, pixel_samples(quality))
    return meta, _to_groups(_planes(img, grey), grey)


def transmit(source, max_size=image_codec.DEFAULT_MAX_SIZE, grey: bool = False,
             quality: int = DEFAULT_QUALITY, params=None, profile: ScanProfile | None = None):
    """Picture -> (audio, Layout, preview = the picture itself, sized and in 4:2:0)."""
    from . import pipeline
    modem = params.modem
    prof = profile or PROFILES[modem]
    img = image_codec._load(source, max_size)
    meta, groups = encode(img, grey, quality, modem)
    layout = Layout(LAYOUT_IMAGE, img.width, img.height, 1, 1)
    image_id = packets.make_image_id(meta.pack(), np.asarray(img.resize((16, 12))).tobytes())
    h = header.Header(modem, "ldpc", 0, 1, 1, 0, image_id, layout)
    fast = pipeline.uses_fast_header(modem)
    gap = np.zeros(int(pipeline.GAP_S * FS))
    sig = np.concatenate([np.zeros(int(pipeline.LEAD_SILENCE_S * FS)), sync.make_preamble(FS, fast),
                          gap, header.modulate(h, fast), gap,
                          header._modem(fast).modulate_block(_meta_coded(meta)), gap,
                          modulate(groups, prof, meta.pixel_samples),
                          np.zeros(int(pipeline.TAIL_SILENCE_S * FS))])
    preview = _from_groups(groups, img.width, img.height, grey)
    return pipeline.AMPLITUDE * sig, layout, preview


def body_samples(width, height, grey, quality, modem) -> int:
    prof = PROFILES[modem]
    n_groups, per = _group_shape(width, height, grey)
    return _slots(n_groups, prof.n_channels) * per * pixel_samples(quality)


def airtime(width, height, grey, quality, modem) -> float:
    from . import pipeline
    fast = pipeline.uses_fast_header(modem)
    return (pipeline.LEAD_SILENCE_S + pipeline.TAIL_SILENCE_S
            + pipeline._sync_samples(FS, fast) / FS + header.n_samples(fast) / FS + pipeline.GAP_S
            + body_samples(width, height, grey, quality, modem) / FS)


class NeedMoreAudio(Exception):
    pass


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


def receive(samples, data_start: int, h, df: float, profile: ScanProfile | None = None):
    """The picture after its header; data_start = where the meta frame begins.
    (picture, channel SNR dB) or None (meta frame lost); NeedMoreAudio if the
    body has not all arrived."""
    from . import pipeline
    prof = profile or PROFILES[h.modem]
    fast = pipeline.uses_fast_header(h.modem)
    step = header.n_samples(fast) + int(pipeline.GAP_S * FS)
    if data_start + step > len(samples):
        raise NeedMoreAudio
    raw, timing = _meta_decode(samples, data_start, df, fast)
    if raw is None:
        return None
    meta = Meta.unpack(raw)
    w, hh = h.layout.width, h.layout.height
    n_groups, per = _group_shape(w, hh, meta.grey)
    start = data_start + step + int(round(np.clip(timing, -48, 48)))
    total = _slots(n_groups, prof.n_channels) * per * meta.pixel_samples
    if start + int(total * 1.003) + 2048 > len(samples):
        raise NeedMoreAudio
    groups, bad, snr = demodulate(samples, start, n_groups, per, prof, meta.pixel_samples)
    return _from_groups(_fill(groups, bad), w, hh, meta.grey), snr
