"""OFDM modem: many slow, closely spaced carriers in parallel (M5, profiles in M6).

Why OFDM
--------
4-FSK sends one tone at a time: ~0.5 bit/s per Hz. OFDM fills the whole band
with carriers that each carry a QAM symbol, all at once. Each carrier is slow
(one symbol per ~50 ms), so echoes shorter than the cyclic prefix do no harm,
and the receiver equalizes each carrier with a single complex gain.

Profiles (bandwidth is a protocol parameter, not a constant; DESIGN.md 4.2)
--------------------------------------------------------------------------
fs = 48 kHz. FFT size 1920 -> carrier spacing 25 Hz (room, air: 3840 -> 12.5 Hz).
PROTOCOL.md 6.3 is the normative description (exact carrier bins included).

| profile  | band (carrier bins)   | carriers | cyclic prefix | for                          |
|----------|-----------------------|----------|---------------|------------------------------|
| narrow   | 400-2575 Hz           | 88       | 8 ms          | FM / SSB radios              |
| room     | 800-5987 Hz           | 416      | 45 ms         | speaker -> mic in a real room|
| air      | 300-19987 Hz - notch  | 1564     | 20 ms         | fast speaker -> mic, close   |
| ultra    | 400-3375 Hz baseband  | 120      | 16 ms         | near ultrasound (ultra.py)   |

(acoustic and wide were removed on 2026-11-26.) air: 12.5 Hz carriers (80 ms) like
room, 300-20000 Hz, 20 ms prefix (18 ms of echo tolerated), a 150 Hz notch at 7 kHz
for the Doppler pilot. Its blocks need a deeper interleaving (min_block_symbols).

room (hardware tests): real rooms reflect for ~40 ms (walls, ceiling), beyond
acoustic's 17 ms, which caps 16QAM. A 45 ms prefix on a 40 ms symbol would
waste half the airtime, so the symbol is doubled to 80 ms (12.5 Hz spacing):
the prefix share stays ~1/3 and the bit rate drops only ~4 %. Longer symbols
are more sensitive to frequency offset and to a channel that changes within
a symbol; neither matters for a static speaker -> mic path.

The FFT window starts `backoff` samples before the end of the prefix. Echoes up
to (prefix - backoff) cause no interference; timing errors up to +-backoff are
harmless. Narrow: backoff 4 ms (FM/SSB have little echo, timing tolerance
matters); room: 3 ms (echoes up to 42 ms tolerated); air: 2 ms (18 ms).

Scattered pilots
----------------
1 carrier in 4 is a pilot (known BPSK value, pseudo-random sign), and the
pilot positions shift by one carrier every symbol: carrier j of symbol s is a
pilot if (j + s) mod 4 == 0. Within one symbol the pilots are 100 Hz apart
(used for timing and the common phase); over 4 symbols EVERY carrier has been
a pilot, so the channel is estimated per carrier, averaged over +-SMOOTH
symbols, with no interpolation across frequency. That matters for echoes: a
15 ms echo makes the channel response ripple every ~67 Hz, finer than any
fixed pilot comb could follow.

Data carriers: BPSK (1 bit), QPSK (2), 16 ... 4096QAM (4 ... 12), Gray mapped.

Receiver, per block
-------------------
1. Correct the frequency offset measured by the preamble (Hilbert shift).
2. FFT every symbol; undo the known phase slope of the backoff.
3. Timing: a delay rotates carrier k by -2*pi*k*d/N, a phase SLOPE. Measured
   from neighbouring pilots of each symbol, smoothed, removed. The block mean
   tells the pipeline how far the block start drifted (clock error).
4. Common phase per symbol (residual frequency offset) measured and removed.
5. Per-carrier channel = average of that carrier's pilot observations over
   +-SMOOTH symbols (symbols inside a dropout excluded).
6. Equalize Z = Y / H, nearest constellation point -> bits.
7. Quality per byte = |H| / median |H| x symbol level: ~0 in a dropout or a
   deep frequency notch -> Reed-Solomon erasure.

A scrambler (XOR with a fixed pseudo-random byte sequence) makes the data look
random, so runs of equal bytes do not line up all carriers in phase.

PAPR: OFDM's natural peak-to-average ratio is ~10.5 dB (FSK: 3 dB). Iterative
clip + out-of-band filtering brings it to 6-8 dB (see DEFAULT_PAPR_DB).
"""

import dataclasses
from dataclasses import dataclass
from functools import cached_property

import numpy as np
from scipy.fft import irfft, rfft
from scipy.ndimage import convolve1d
from scipy.signal import hilbert

from . import native
from .modem import DemodResult, Modem

SAMPLE_RATE = 48000
OUTPUT_RMS = 0.3       # without PAPR reduction: peak ~1.0 for the natural ~10.5 dB
CLIP = 1.0             # full scale
SMOOTH = 12            # channel averaged over +-12 symbols (~6 pilot looks per carrier)
PAPR_ITERATIONS = 4

_MASK32 = np.uint64(0xFFFFFFFF)


def fmix32_np(h: np.ndarray) -> np.ndarray:
    """Vectorized MurmurHash3 fmix32 (same as fountain.fmix32), on uint64 arrays."""
    h = h.astype(np.uint64) & _MASK32
    h ^= h >> np.uint64(16)
    h = (h * np.uint64(0x85EBCA6B)) & _MASK32
    h ^= h >> np.uint64(13)
    h = (h * np.uint64(0xC2B2AE35)) & _MASK32
    h ^= h >> np.uint64(16)
    return h


@dataclass(frozen=True)
class OfdmProfile:
    name: str
    band_hz: tuple[float, float]
    cp: int                  # cyclic prefix, samples
    backoff: int             # FFT window starts this many samples before the prefix ends
    freq_smooth: int = 2     # channel estimate also averaged over +-this many carriers
    fft_size: int = 1920
    pilot_spacing: int = 4
    # Fewest OFDM symbols per block the transmitter's default interleaving depth
    # must give (pipeline.default_depth); 0 = no rule, depth 4. Needed for many
    # carriers: air-16qam at depth 4 fills only 2 symbols, and with a pilot on
    # every 4th carrier, shifting each symbol, half the carriers then never see
    # a pilot inside the block (99 % lost in the 2026-11-25 profile study).
    min_block_symbols: int = 0
    # Channel tracking in time (HF, 2026-11-25): the per-carrier channel is
    # averaged over +-time_smooth symbols, and the timing (phase slope over
    # frequency) is measured per symbol (smoothed) or once for the whole block.
    # A static path (room, cable) wants the long average (less noise). An HF
    # path (Watterson model, channel.MODELS["hf_*"]) changes within ~0.3 s at
    # 1 Hz Doppler spread, and with two paths 2 ms apart the per-symbol slope
    # jumps whenever the stronger path changes: narrow-qpsk without noise on
    # hf_poor had a BER of 14 % (nothing decoded) with +-12 and per-symbol
    # timing, 2.8 % (all decoded) with +-4 and one slope per block; on a plain
    # SSB channel at 4 dB both 6 %. The clock drift term stays either way.
    time_smooth: int = 12
    timing_per_symbol: bool = True
    # Carriers left out for a Doppler pilot tone (doppler.py), Hz; None = none.
    notch_hz: tuple[float, float] | None = None

    @property
    def spacing_hz(self) -> float:
        return SAMPLE_RATE / self.fft_size

    @property
    def symbol(self) -> int:
        return self.fft_size + self.cp

    @cached_property
    def carriers(self) -> np.ndarray:
        """FFT bins used; count rounded down to a multiple of pilot_spacing."""
        lo = int(np.ceil(self.band_hz[0] / self.spacing_hz))
        hi = int(self.band_hz[1] // self.spacing_hz)
        bins = np.arange(lo, hi + 1)
        if self.notch_hz is not None:
            f = bins * self.spacing_hz
            bins = bins[(f < self.notch_hz[0]) | (f > self.notch_hz[1])]
        return bins[: len(bins) // self.pilot_spacing * self.pilot_spacing]

    @property
    def pilot_hz(self) -> float | None:
        """The Doppler pilot inside this band (the notch's centre), or None."""
        if self.notch_hz is None:
            return None
        c = (self.notch_hz[0] + self.notch_hz[1]) / 2
        return c if self.band_hz[0] < c < self.band_hz[1] else None


# The Doppler pilot's notch (doppler.AIR_PILOT_HZ = 7 kHz) in EVERY profile (PROTOCOL 6.3,
# DECISIONS B12): it removes carriers only where a band contains it (air; a custom band
# of narrow / room up to 7 kHz, which then also sends the pilot). Before 2026-11-26 only
# air had it, and a custom band could put a data carrier where the dewarper's gate
# listens for the pilot.
PILOT_NOTCH_HZ = (6925.0, 7075.0)

PROFILES = {
    "narrow": OfdmProfile("narrow", (400.0, 2600.0), cp=384, backoff=192,
                          time_smooth=4, timing_per_symbol=False,      # HF fading
                          notch_hz=PILOT_NOTCH_HZ),
    # Real rooms (hardware tests): ~40 ms of reflections. 80 ms symbols, 45 ms prefix.
    # At ~2 m room-bpsk was the only mode that decoded (run 9); air failed there (run 12).
    "room": OfdmProfile("room", (800.0, 6000.0), cp=2160, backoff=144, freq_smooth=0,
                        fft_size=3840, notch_hz=PILOT_NOTCH_HZ),
    # Fast acoustic laptop <-> phone (2026-11-25 profile study, DESIGN 6.1): up to
    # 20 kHz (speaker -> S23+ measured 40 dB SNR at 18-20 kHz), 12.5 Hz carriers
    # (80 ms) with a 20 ms prefix: 18 ms of echo tolerated (wide: 2 ms), still
    # only 20 % of the airtime. +19 % over wide-16qam in a good placement, and it
    # keeps working (rate 1/2) where a 1 ms reflection kills wide. No smoothing
    # across carriers: a 15 ms echo ripples the response every ~67 Hz (5 carriers);
    # averaging neighbours would flatten exactly what we must follow.
    # The profiles acoustic (800-6000 Hz, 25 Hz, 20 ms) and wide (300-15000 Hz,
    # 25 Hz, 4 ms) were removed on 2026-11-26: air beat both in the hardware
    # tests (DESIGN 4.2).
    # Since 2026-11-26 a 150 Hz notch at 7 kHz for the Doppler pilot (doppler.py):
    # 1576 -> 1564 carriers (0.8 %); air broke from 0.03 m/s of phone movement without it.
    "air": OfdmProfile("air", (300.0, 20000.0), cp=960, backoff=96, freq_smooth=0,
                       fft_size=3840, min_block_symbols=8, notch_hz=PILOT_NOTCH_HZ),
    # EXPERIMENTAL (2026-11-26): near ultrasound. The band is the BASEBAND: the
    # pipeline shifts the whole transmission up by 17 kHz (phonon.ultra) to
    # 17.4-20.4 kHz. 25 Hz carriers like narrow (a moving phone shifts 19 kHz by
    # ~5.5 Hz per 0.1 m/s: wider carriers tolerate more of it than air's 12.5 Hz),
    # a 16 ms prefix for room echoes (narrow: 8 ms), channel followed over +-4
    # symbols (a hand changes the path quickly at 1.8 cm wavelength).
    "ultra": OfdmProfile("ultra", (400.0, 3400.0), cp=768, backoff=192,
                         time_smooth=4, timing_per_symbol=False),
}

# --- constellations: per-axis Gray-coded PAM levels --------------------------
# QPSK = 2-PAM on I and on Q; 16QAM = 4-PAM on I and on Q.
_PAM2 = (np.array([1.0, -1.0]), np.array([[0], [1]]))                 # bit 0 -> +1
_PAM4 = (np.array([-3.0, -1.0, 1.0, 3.0]), np.array([[0, 0], [0, 1], [1, 1], [1, 0]]))
# 64QAM = 8-PAM per axis, Gray: neighbouring levels differ in one bit.
_PAM8 = (np.arange(-7.0, 8.0, 2.0),
         np.array([[0, 0, 0], [0, 0, 1], [0, 1, 1], [0, 1, 0],
                   [1, 1, 0], [1, 1, 1], [1, 0, 1], [1, 0, 0]]))


def _gray_pam(bits: int):
    """2**bits-PAM levels -(L-1)..(L-1) step 2, Gray-coded MSB first: level i
    carries the bits of i ^ (i >> 1) (the same rule as _PAM4 / _PAM8)."""
    n = 1 << bits
    g = np.arange(n) ^ (np.arange(n) >> 1)
    return (np.arange(-(n - 1.0), n, 2.0),
            ((g[:, None] >> np.arange(bits - 1, -1, -1)[None, :]) & 1).astype(int))


# EXPERIMENTAL (2026-11-26, E12): 256QAM = 16-PAM per axis, 1024QAM = 32-PAM; for the
# audio cable. Mean energy per axis of L-PAM = (L^2 - 1) / 3.
_PAM16 = _gray_pam(4)
_PAM32 = _gray_pam(5)
_PAM64 = _gray_pam(6)          # 4096QAM (Wi-Fi 7); 2048QAM would be cross-shaped

MODULATIONS = {
    # name: (bits per carrier, per-axis PAM table or None for BPSK, scale to unit energy)
    "bpsk": (1, None, 1.0),
    "qpsk": (2, _PAM2, 1 / np.sqrt(2)),
    "16qam": (4, _PAM4, 1 / np.sqrt(10)),
    # E3 (DESIGN 6.1): experimental modem air-64qam (very clean
    # channels only). Mean energy 2 x 21 per point.
    "64qam": (6, _PAM8, 1 / np.sqrt(42)),
    "256qam": (8, _PAM16, 1 / np.sqrt(170)),
    "1024qam": (10, _PAM32, 1 / np.sqrt(682)),
    "4096qam": (12, _PAM64, 1 / np.sqrt(2730)),
}

# Default PAPR targets, chosen by measuring BER at equal PEAK power (M5):
# QPSK gains ~3.5 dB at 6 dB; 16QAM is best around 7-8 dB, below that the
# clipping noise on the carriers costs more than the extra power brings.
# 64QAM (experiment): 9 dB first guess, less clipping noise for the denser grid.
DEFAULT_PAPR_DB = {"bpsk": 6.0, "qpsk": 6.0, "16qam": 8.0, "64qam": 9.0,
                   # 256 / 1024QAM need ~30 / ~36 dB on every carrier: clipping the
                   # peaks harder would itself be the noise floor (E12 measures it).
                   # E12: 256QAM lost nothing at 11 dB; 1024QAM needed 6 dB more at 13 dB
                   # than unclipped, so it is not clipped (natural PAPR ~10.5 dB).
                   # 4096QAM: clean raw BER 1e-2 from the DAC limit alone (0 without it).
                   "256qam": 11.0, "1024qam": None, "4096qam": None}
# Per profile where it differs. ultra (120 carriers): at 9 / 11 dB the clipping
# alone left a clean raw BER of 1e-4 (64QAM) / 1.5e-5 (256QAM); at 10 / 12 dB none.
PROFILE_PAPR_DB = {"ultra": {"64qam": 10.0, "256qam": 12.0}}


# Uneven modems (E23, experimental): name -> (profile, modulation, the modulation of the
# carriers below LOW_HZ, LOW_HZ). The bits fill the data positions in order (symbol by
# symbol, carriers ascending), each taking as many bits as its carrier's class carries
# (PROTOCOL 6.3). Measured on the live channel: the laptop speaker's band below ~2.7 kHz
# is ~12 dB weaker than the middle; with it at 64QAM, 1024QAM would have decoded in all 10
# morning runs instead of 6, for 4.9 % of the speed. The name is temporary (the author).
UNEVEN = {"air-1024qam-lo64": ("air", "1024qam", "64qam", 2700.0)}


def default_papr_db(profile: str, modulation: str) -> float | None:
    return PROFILE_PAPR_DB.get(profile, {}).get(modulation, DEFAULT_PAPR_DB[modulation])

# Soft-bit weights per carrier (E7, DESIGN 6.1, since 2026-11-26): "pilot" =
# |H|^2 / sigma_k^2, sigma_k^2 = the pilots' scatter around the channel
# estimate; "off" = |H|^2 alone (the noise taken equal on every carrier, as
# before). A room's noise is not white (fan, clipping, late echo per carrier),
# so a strong carrier can still be a noisy one; with equal sigma it handed the
# LDPC over-confident bits. sigma_k^2 is averaged over +-NOISE_SMOOTH_CARRIERS
# carriers (a block sees each carrier's pilot only a few times) and floored at
# NOISE_FLOOR x the median, so one quiet carrier cannot outvote the rest.
# Measured: 49 live recordings 768 -> 431 failed codewords (one more picture
# complete, none worse); a noisy band (+15 dB on 2100-2600 Hz) narrow-qpsk
# 0/6 -> 6/6 at 6-8 dB; white noise, FM and HF fading unchanged. A decision-
# directed estimate (data points around the nearest constellation point) was
# tried too and lost badly on HF fading (wrong decisions look like low noise).
NOISE_WEIGHTING = "pilot"
NOISE_SMOOTH_CARRIERS = 8
# Symbols in a dropout (their pilots below 0.4 x the block's median level, the same test
# that keeps them out of the channel average): "off" = their soft bits keep their
# weight (a muted symbol still hands the LDPC wrong bits with some confidence);
# "erase" = weight 0 (the LDPC sees an erasure); "scale" = erase, and a symbol partly
# hit (level 0.4-1) weighted by level^2; "noise" = erase, and every symbol divided by its
# own pilot scatter (relative to the median symbol, never above 1). Receiver only.
# E19 (DESIGN): "noise" won (air dropouts, HF fading; live recordings unchanged).
DROPOUT_WEIGHTING = "noise"
# Short holes (DESIGN E31): 5 ms windows; below / above these x the block's median level
HOLE_WINDOW = 240
HOLE_LOW = 0.35
HOLE_HIGH = 4.0
# DemodResult.snr_db: the pilots' estimate reads high by this much per profile (each pilot
# is averaged into the channel estimate it is compared with; AWGN, 2026-11-27).
SNR_BIAS_DB = {"narrow": 1.0, "ultra": 1.0, "room": 1.6, "air": 2.1}
NOISE_FLOOR = 0.1
# The profiles the native core has as tables (core/phonon-core/src/ofdm.rs); a profile
# registered at run time (tests, experiments) is decoded in Python.
_NATIVE_PROFILES = ("narrow", "room", "air", "ultra")


def _receiver_settings():
    """The module-level receiver settings (tests and experiments change them)."""
    return (NOISE_WEIGHTING, NOISE_SMOOTH_CARRIERS, DROPOUT_WEIGHTING, dict(SNR_BIAS_DB),
            NOISE_FLOOR)


# ... as the native core has them built in (core/phonon-core/src/ofdm_rx.rs)
_NATIVE_SETTINGS = ("pilot", 8, "noise", {"narrow": 1.0, "ultra": 1.0, "room": 1.6, "air": 2.1}, 0.1)


def _smooth_carriers(total: np.ndarray, count: np.ndarray, half: int) -> np.ndarray:
    """Per-carrier mean of `total / count` over a window of +-half carriers,
    floored at NOISE_FLOOR x its median."""
    kernel = np.ones(2 * half + 1)
    num = np.convolve(total, kernel, mode="same")
    den = np.convolve(count, kernel, mode="same")
    mean = num / np.maximum(den, 1e-12)
    med = np.median(mean[den > 0]) if (den > 0).any() else 1.0
    return np.maximum(np.where(den > 0, mean, med), NOISE_FLOOR * max(med, 1e-30))


def _weighted_time_average(x: np.ndarray, w: np.ndarray, freq: int = 0,
                           time: int = SMOOTH) -> tuple[np.ndarray, np.ndarray]:
    """Moving average over +-time symbols (axis 0) and +-freq carriers (axis 1)
    with weights w (same shape as x). Returns (average, total weight); where
    the weight is 0 the average is 0."""
    def conv(a):
        a = convolve1d(a, np.ones(2 * time + 1), axis=0, mode="constant")
        if freq:
            a = convolve1d(a, np.ones(2 * freq + 1), axis=1, mode="constant")
        return a
    wx = x * w
    num = conv(wx.real) + 1j * conv(wx.imag)
    den = conv(w.astype(float))
    return np.where(den > 0, num / np.maximum(den, 1e-12), 0), den


def _map_cfg(cfg, bits: np.ndarray) -> np.ndarray:
    """Bits -> points for one modulation (bpc, pam, scale) of MODULATIONS."""
    bpc, pam, scale = cfg
    if pam is None:                                # BPSK
        return 1.0 - 2.0 * bits
    levels, gray = pam
    half = bpc // 2
    weights = 1 << np.arange(half)[::-1]
    lut = np.empty(len(levels))
    lut[gray @ weights] = levels                   # Gray code value -> level
    b = bits.reshape(-1, bpc)
    return (lut[b[:, :half] @ weights] + 1j * lut[b[:, half:] @ weights]) * scale


def _soft_demap_cfg(cfg, z: np.ndarray, w: np.ndarray) -> np.ndarray:
    """Max-log LLRs (positive = 0) per axis, times the weight w of each point.
    In the native core when it is there (phonon.native: identical results)."""
    _, pam, scale = cfg
    if pam is None:
        levels, gray, axes = _PAM2[0], _PAM2[1], [z.real]
    else:
        levels, gray = pam
        axes = [z.real / scale, z.imag / scale]
    if native.available():
        return native.soft_demap(axes, np.broadcast_to(w, z.shape), levels, gray)
    cols = []
    for x in axes:
        d2 = (x[:, None] - levels[None, :]) ** 2                # (n, levels)
        for j in range(gray.shape[1]):
            one = gray[:, j] == 1
            cols.append((d2[:, one].min(axis=1) - d2[:, ~one].min(axis=1)) * w)
    return np.stack(cols, axis=1).ravel()                      # same order as _demap_cfg


def _demap_cfg(cfg, z: np.ndarray) -> np.ndarray:
    """Hard decision: nearest level on each axis -> its Gray bits."""
    _, pam, scale = cfg
    if pam is None:
        return (z.real < 0).astype(np.uint8)
    levels, gray = pam
    zs = z / scale
    if native.available():
        return native.hard_demap([zs.real, zs.imag], levels, gray)
    i_idx = np.argmin(np.abs(zs.real[:, None] - levels[None, :]), axis=1)
    q_idx = np.argmin(np.abs(zs.imag[:, None] - levels[None, :]), axis=1)
    return np.concatenate([gray[i_idx], gray[q_idx]], axis=1).astype(np.uint8).ravel()


class OfdmModem(Modem):

    def __init__(self, profile: OfdmProfile, modulation: str, papr_db: float | None = None,
                 edge_modulation: str | None = None, core_hz: tuple | None = None):
        """papr_db: target peak-to-average ratio for clipping + filtering
        (None = off, RMS fixed at OUTPUT_RMS, natural PAPR ~10.5 dB).
        edge_modulation + core_hz (E10, experimental): carriers outside
        core_hz = (lo, hi) use edge_modulation instead of modulation."""
        self.profile = profile
        self.modulation = modulation
        self.name = f"{profile.name}-{modulation}"
        self.papr_db = papr_db
        self.bpc, self.pam, self.scale = MODULATIONS[modulation]
        self.sample_rate = SAMPLE_RATE

        self.carriers = profile.carriers
        n, ps = len(self.carriers), profile.pilot_spacing
        j = np.arange(n)
        # pilot pattern for symbol s is row s % ps
        self.pilot_rows = np.array([(j + s) % ps == 0 for s in range(ps)])
        self.n_data = n - n // ps
        # Modulation classes per carrier: 0 = `modulation`, 1 = edge_modulation.
        self.classes = [MODULATIONS[modulation]]
        self.carrier_class = np.zeros(n, int)
        if edge_modulation is not None:
            f = self.carriers * profile.spacing_hz
            self.classes.append(MODULATIONS[edge_modulation])
            self.carrier_class[(f < core_hz[0]) | (f > core_hz[1])] = 1
        self.uniform = len(self.classes) == 1
        self._class_bpc = np.array([c[0] for c in self.classes])
        # Data bits per symbol for each row of the pilot pattern (equal when uniform).
        cbpc = self._class_bpc[self.carrier_class]
        self.row_bits = np.array([int(cbpc[~self.pilot_rows[r]].sum()) for r in range(ps)])
        self.bits_per_symbol = (self.n_data * self.bpc if self.uniform
                                else float(self.row_bits.mean()))
        lo, hi = self.carriers[0] * profile.spacing_hz, self.carriers[-1] * profile.spacing_hz
        if profile.name == "ultra":           # baseband here; on air 17 kHz up (phonon.ultra)
            from .ultra import SHIFT_HZ
            lo, hi = lo + SHIFT_HZ, hi + SHIFT_HZ
        self.description = (f"OFDM {modulation.upper()} ({profile.name}), {n} carriers x "
                            f"{profile.spacing_hz:g} Hz, {lo:.0f}-{hi:.0f} Hz, "
                            f"prefix {profile.cp / SAMPLE_RATE * 1000:.0f} ms")
        self._pilot_cache = np.zeros((0, n))
        self._scramble_cache = np.zeros(0, np.uint8)
        self._edge = (edge_modulation, core_hz)

    def _native_spec(self):
        """What the native receiver needs to build the same modem, or None when this one is
        not a standard profile (an experiment changed a field): then Python decodes."""
        if type(self) is not OfdmModem:      # a subclass overrides steps (analog: capture hooks)
            return None
        if _receiver_settings() != _NATIVE_SETTINGS:  # an experiment switched a receiver setting
            return None
        p = self.profile
        if p.name not in _NATIVE_PROFILES or p.name not in PROFILES:
            return None
        if p != dataclasses.replace(PROFILES[p.name], band_hz=p.band_hz):
            return None
        edge, core = self._edge
        if edge is not None and (core is None or core[1] != float("inf")):
            return None
        return (p.name, float(p.band_hz[0]), float(p.band_hz[1]), self.modulation, edge,
                float(core[0]) if edge is not None else 0.0)

    # --- sizes ---

    @property
    def bit_rate(self) -> float:
        return self.bits_per_symbol * SAMPLE_RATE / self.profile.symbol

    def n_symbols(self, n_bytes: int) -> int:
        if self.uniform:
            return -(-n_bytes * 8 // self.bits_per_symbol)
        ps, per = len(self.row_bits), int(self.row_bits.sum())
        full, rem = divmod(n_bytes * 8, per)
        return full * ps + (int(np.searchsorted(np.cumsum(self.row_bits), rem)) + 1 if rem else 0)

    def _bits_in(self, n_sym: int) -> int:
        """Data bits carried by n_sym symbols."""
        if self.uniform:
            return n_sym * self.bits_per_symbol
        full, r = divmod(n_sym, len(self.row_bits))
        return full * int(self.row_bits.sum()) + int(self.row_bits[:r].sum())

    def _data_classes(self, mask: np.ndarray) -> np.ndarray:
        """Modulation class of every data position, in fill order."""
        return np.broadcast_to(self.carrier_class, mask.shape)[~mask]

    def samples_for_bytes(self, n_bytes: int) -> int:
        return self.n_symbols(n_bytes) * self.profile.symbol

    # --- known sequences (part of the specification) ---

    def _pilot_mask(self, n_sym: int) -> np.ndarray:
        return self.pilot_rows[np.arange(n_sym) % self.profile.pilot_spacing]

    def _pilot_values(self, n_sym: int) -> np.ndarray:
        """(n_sym, n_carriers) grid of +-1. Spec: value at symbol s, carrier index j
        = 1 - 2 * (fmix32((s << 12) | j) & 1). Only the pilot positions are used."""
        if n_sym > len(self._pilot_cache):
            s, j = np.meshgrid(np.arange(n_sym), np.arange(len(self.carriers)), indexing="ij")
            keys = (s.astype(np.uint64) << np.uint64(12)) | j.astype(np.uint64)
            self._pilot_cache = 1.0 - 2.0 * (fmix32_np(keys) & np.uint64(1)).astype(float)
        return self._pilot_cache[:n_sym]

    def _scrambler(self, n_bytes: int) -> np.ndarray:
        """Spec: scrambler byte i = fmix32(i + 0xA5A5) & 0xFF, restarted every block."""
        if n_bytes > len(self._scramble_cache):
            i = np.arange(n_bytes, dtype=np.uint64) + np.uint64(0xA5A5)
            self._scramble_cache = (fmix32_np(i) & np.uint64(0xFF)).astype(np.uint8)
        return self._scramble_cache[:n_bytes]

    # --- bits <-> constellation points ---

    def _map(self, bits: np.ndarray) -> np.ndarray:
        return _map_cfg(self.classes[0], bits)

    def _soft_demap(self, z: np.ndarray, h2: np.ndarray) -> np.ndarray:
        """Soft bits (LLRs, positive = 0) for equalized points z with channel power h2.

        Max-log per axis: (squared distance to the nearest level whose bit is 1)
        minus (... whose bit is 0). After equalization the noise on z is
        sigma^2 / |H|^2, so multiplying by |H|^2 weights every carrier by how
        much it can be trusted (a faded carrier says little); since E7 the weight
        also divides by each carrier's own noise (_llr_weight).
        """
        return _soft_demap_cfg(self.classes[0], z, h2)

    # Uneven modulation (E10): carrier classes with different modulations. The
    # bits fill the data positions in order (symbol by symbol, carriers
    # ascending), each position taking as many bits as its class carries.
    def _class_bits(self, cls_pos: np.ndarray):
        """For each class: (its modulation, its data positions, their bit indices)."""
        bpc = self._class_bpc[cls_pos]
        starts = np.cumsum(bpc) - bpc
        for c, cfg in enumerate(self.classes):
            sel = np.flatnonzero(cls_pos == c)
            if len(sel):
                yield cfg, sel, starts[sel][:, None] + np.arange(cfg[0])[None, :]

    def _map_mixed(self, bits, cls_pos):
        out = np.empty(len(cls_pos), complex)
        for cfg, sel, idx in self._class_bits(cls_pos):
            out[sel] = _map_cfg(cfg, bits[idx].ravel())
        return out

    def _demap_mixed(self, z, cls_pos):
        out = np.empty(int(self._class_bpc[cls_pos].sum()), np.uint8)
        for cfg, sel, idx in self._class_bits(cls_pos):
            out[idx.ravel()] = _demap_cfg(cfg, z[sel])
        return out

    def _soft_demap_mixed(self, z, w, cls_pos):
        out = np.empty(int(self._class_bpc[cls_pos].sum()))
        for cfg, sel, idx in self._class_bits(cls_pos):
            out[idx.ravel()] = _soft_demap_cfg(cfg, z[sel], w[sel])
        return out

    def _dd_snr_db(self, z: np.ndarray, carrier: np.ndarray) -> float:
        """SNR from the data points' scatter around their nearest constellation point
        (Es/N0, dB), per carrier, median over the carriers (as the pilots' estimate: a
        few bad carriers, which the soft-bit weights discount, must not drag it down).
        It sees everything the decoder sees (channel estimate errors, clipping, the
        receiver's own floor: ~30-34 dB for 1024QAM, which the pilots' estimate misses),
        but reads high once decisions go wrong (low SNR), where the pilots' estimate is
        right: the display shows the lower of the two."""
        if len(z) == 0:
            return float("inf")
        zs = z / self.scale
        levels = self.pam[0] if self.pam else np.array([-1.0, 1.0])
        if native.available():
            near = lambda v: levels[native.nearest_level(v, levels)]
        else:
            near = lambda v: levels[np.argmin(np.abs(v[:, None] - levels[None, :]), axis=1)]
        ref = near(zs.real) + (1j * near(zs.imag) if self.pam else 0)
        energy = np.mean(levels ** 2) * (2 if self.pam else 1)
        n = np.bincount(carrier)
        err = np.bincount(carrier, np.abs(zs - ref) ** 2)[n > 0] / n[n > 0]
        return float(10 * np.log10(energy / max(np.median(err), 1e-30)))

    def _llr_weight(self, z, hd, pilot_noise, data_pos) -> np.ndarray:
        """Weight of each data point's soft bits (see NOISE_WEIGHTING): the
        inverse of the noise variance on the equalized point z."""
        h2 = np.abs(hd) ** 2
        if NOISE_WEIGHTING == "off":
            return h2
        carrier = np.nonzero(data_pos)[1]               # carrier index of each data point (row-major, as hd)
        if NOISE_WEIGHTING == "pilot":
            w = h2 / pilot_noise[carrier]
        else:
            raise ValueError(f"NOISE_WEIGHTING {NOISE_WEIGHTING!r}")
        # Same overall scale as the |H|^2 weights (min-sum ignores the scale,
        # but the second pass and the quality threshold compare LLR sizes).
        return w * (np.median(h2) / max(np.median(w), 1e-30))

    def _demap(self, z: np.ndarray) -> np.ndarray:
        """Hard decision: nearest level on each axis -> its Gray bits."""
        return _demap_cfg(self.classes[0], z)

    # --- transmitter ---

    def modulate_block(self, data: bytes) -> np.ndarray:
        p = self.profile
        n_sym = self.n_symbols(len(data))
        n_bits = self._bits_in(n_sym)
        # Zero-pad to whole symbols BEFORE scrambling: unscrambled zero padding
        # would put the same point on every carrier of the last symbol, adding up
        # to a huge peak that gets clipped (found in M6: broke the last symbol).
        padded = np.frombuffer(data, np.uint8).copy()
        padded.resize(-(-n_bits // 8))
        scrambled = padded ^ self._scrambler(len(padded))
        bits = np.unpackbits(scrambled)[:n_bits]

        mask = self._pilot_mask(n_sym)
        grid = np.zeros((n_sym, len(self.carriers)), dtype=complex)
        grid[~mask] = (self._map(bits) if self.uniform      # fills symbol by symbol, carriers ascending
                       else self._map_mixed(bits, self._data_classes(mask)))
        grid[mask] = self._pilot_values(n_sym)[mask]

        spectrum = np.zeros((n_sym, p.fft_size // 2 + 1), dtype=complex)
        spectrum[:, self.carriers] = grid
        body = irfft(spectrum, n=p.fft_size, axis=1)
        rms = OUTPUT_RMS if self.papr_db is None else 10 ** (-self.papr_db / 20)
        body *= rms * p.fft_size / np.sqrt(2 * len(self.carriers))  # -> RMS = rms
        if self.papr_db is not None:
            body = self._reduce_papr(body)
        symbols = np.concatenate([body[:, -p.cp:], body], axis=1)  # prepend cyclic prefix
        return np.clip(symbols.ravel(), -CLIP, CLIP)

    def _reduce_papr(self, body: np.ndarray) -> np.ndarray:
        """Iterative clipping and filtering on the symbol bodies (n_sym, N).

        Clip the peaks at full scale, then remove everything the clipping put
        OUTSIDE our carriers (FFT, zero other bins, inverse FFT). Filtering makes
        the peaks grow back a little, so repeat a few times. What remains is a
        little clipping noise ON our carriers (raises the error floor, mostly
        for 16QAM), in exchange for several dB more average power at the same
        peak level. The cyclic prefix is copied from the result afterwards.
        """
        n = self.profile.fft_size
        mask = np.zeros(n // 2 + 1, dtype=bool)
        mask[self.carriers] = True
        for _ in range(PAPR_ITERATIONS):
            body = np.clip(body, -CLIP, CLIP)
            spec = rfft(body, axis=1)
            spec[:, ~mask] = 0
            body = irfft(spec, n=n, axis=1)
        return body

    # --- receiver ---

    def demodulate_block(self, samples, start, n_bytes, freq_offset_hz=0.0,
                         clock_ratio=None, channel_prior=None) -> DemodResult:
        """channel_prior: (channel, looks) per carrier, the average of the other
        blocks of the segment (DemodResult.channel / channel_looks, summed by the
        pipeline). A short block sees each carrier's pilot only 1-2 times (room-
        16qam: 7 symbols, pilot every 4th); the prior adds the looks of the whole
        segment, weighted by their number, so the estimate is less noisy.

        In the native core (Rust, the same steps) when it is there and this is a standard
        profile; demodulate_block_python is the reference."""
        spec = self._native_spec() if native.available() else None
        if spec is not None:
            return DemodResult(*native.ofdm_demodulate(
                spec, samples, start, n_bytes, freq_offset_hz, clock_ratio, channel_prior,
                len(self.carriers), self.n_symbols(n_bytes) * self.profile.symbol))
        return self.demodulate_block_python(samples, start, n_bytes, freq_offset_hz,
                                            clock_ratio, channel_prior)

    def demodulate_block_python(self, samples, start, n_bytes, freq_offset_hz=0.0,
                                clock_ratio=None, channel_prior=None) -> DemodResult:
        """The reference receiver (numpy): what demodulate_block does without the core."""
        p = self.profile
        n_sym = self.n_symbols(n_bytes)
        seg = samples[start : start + n_sym * p.symbol]
        if len(seg) < n_sym * p.symbol:
            raise ValueError("Audio ends too early for this block")

        if freq_offset_hz:
            t = np.arange(len(seg)) / SAMPLE_RATE
            seg = np.real(hilbert(seg) * np.exp(-2j * np.pi * freq_offset_hz * t))

        # FFT windows start `backoff` samples before the end of each prefix.
        b = p.backoff
        idx = (np.arange(n_sym) * p.symbol + p.cp - b)[:, None] + np.arange(p.fft_size)[None, :]
        k = self.carriers
        y = rfft(seg[idx], axis=1)[:, k]                            # (n_sym, n_carriers)
        # Starting b samples early rotates carrier k by -2*pi*k*b/N: undo this
        # KNOWN part, so the slope measured below is only the unknown timing error.
        y *= np.exp(2j * np.pi * k * b / p.fft_size)[None, :]

        mask = self._pilot_mask(n_sym)
        obs = np.where(mask, y / self._pilot_values(n_sym), 0)      # channel at pilots
        hp = obs[mask].reshape(n_sym, -1)                           # pilots of each symbol
        kp = np.broadcast_to(k, mask.shape)[mask].reshape(n_sym, -1)

        # Symbols inside a dropout must not be averaged into their neighbours.
        level = np.sqrt(np.mean(np.abs(hp) ** 2, axis=1))
        rel_level = level / max(np.median(level), 1e-12)
        good = rel_level > 0.4
        # Short holes and clicks (DESIGN E31, HOLE_*): a 5 ms stretch of the symbol's FFT
        # window far below (a 20 ms dropout) or above (a click) the block's median level.
        # Its pilots keep ~0.8 of their level (above the 0.4 test) but are smeared over
        # their neighbours: in the estimates they spoilt the whole block's channel. Such a
        # symbol is kept out of the estimates; its soft bits stay, weighted by its own
        # pilots' scatter around the channel of the others.
        rms = [[np.sqrt(np.mean(seg[o + a : o + min(a + HOLE_WINDOW, p.fft_size)] ** 2))
                for a in range(0, p.fft_size, HOLE_WINDOW)]
               for o in np.arange(n_sym) * p.symbol + p.cp - b]
        m = max(np.median(np.concatenate([np.asarray(r) for r in rms])), 1e-12)
        hole = np.array([bool(good[s]) and (min(rms[s]) < HOLE_LOW * m or max(rms[s]) > HOLE_HIGH * m)
                         for s in range(n_sym)], bool)
        good = good & ~hole

        # 1) Timing: phase slope between neighbouring pilots (ps carriers apart).
        #    The clock drift makes the timing a straight line in time. Its rate
        #    comes from the caller (clock_ratio: recording samples per sent
        #    sample), who measures it over the whole recording - from the
        #    preambles of all segments, or from the timing of the blocks before.
        #    The drift is removed, the rest is smoothed over +-SMOOTH symbols, and
        #    the drift is put back. Without the drift term the moving average
        #    flattens the drift inside blocks shorter than its window: room-16qam
        #    has 7 symbols of 80 ms per block, and at 30 ppm its top carriers were
        #    off by ~0.8 rad (BER 3e-3 on an ideal channel). It is not estimated
        #    from the block itself: in recorded rooms that estimate scattered from
        #    -77 to -5 ppm around the true -12 ppm and cost more than it saved.
        #    Unknown (None): no drift term, as before.
        ps = p.pilot_spacing
        # Only pilots exactly ps carriers apart (a notch leaves a wider gap).
        near = (kp[0, 1:] - kp[0, :-1]) == ps if kp.shape[1] > 1 else np.zeros(0, bool)
        pairs = (hp[:, 1:] * np.conj(hp[:, :-1]))[:, near].sum(axis=1)
        gw = good.astype(float)
        s_idx = np.arange(n_sym) - (n_sym - 1) / 2                 # symbol index re centre
        # A delay d turns carrier k by -2*pi*k*d/N, the pilot pair (ps carriers)
        # by -2*pi*ps*d/N; the delay grows by (ratio - 1) * symbol per symbol.
        rate = (-2 * np.pi * ps * (clock_ratio - 1) * p.symbol / p.fft_size
                if clock_ratio is not None else 0.0)              # pair phase change per symbol
        centred = pairs * np.exp(-1j * rate * s_idx)
        base = (centred * gw).sum() if good.any() else centred.sum()
        if p.timing_per_symbol:
            smooth, _ = _weighted_time_average(centred[:, None], gw[:, None], time=p.time_smooth)
            local = np.where(np.abs(smooth[:, 0]) > 0, smooth[:, 0], centred)
        else:
            local = np.full(n_sym, base)                           # one slope (+ drift) per block
        slope = (np.angle(local) + rate * s_idx) / ps              # per symbol, per carrier
        block_slope = np.angle(base) / ps                          # at the block centre = mean
        timing_offset = -block_slope * p.fft_size / (2 * np.pi)   # delay d -> -2*pi*k*d/N
        derot = np.exp(-1j * slope[:, None] * k[None, :])
        # Residual frequency offset = a common phase that turns at a constant
        # rate. Measured like the clock drift: the phase turn between the same
        # pilot carriers ps symbols apart (the channel's own phase cancels),
        # then removed here and put back with the channel estimate. Without it,
        # the per-carrier block average below fades out when the phase turns a
        # whole cycle within the block: room-bpsk (3.4 s blocks) failed with an
        # uncorrected 0.3 Hz (BER 0.49), which the preamble can leave in a
        # reverberant room. Unambiguous up to 1 / (2 * ps * symbol) = 1 Hz for
        # room, 2-5 Hz for the other profiles.
        flat = obs * derot
        cturn = sum((flat[s + ps][mask[s]] * np.conj(flat[s][mask[s]])).sum()
                    for s in range(n_sym - ps) if good[s] and good[s + ps])
        cpe_rate = np.angle(cturn) / ps if abs(cturn) > 0 else 0.0  # rad per symbol
        spin = np.exp(-1j * cpe_rate * s_idx)[:, None]
        obs_flat = flat * spin

        # 2) Common phase per symbol: compare its pilots with each carrier's average.
        w = (mask & good[:, None]).astype(float)
        looks = w.sum(axis=0)
        ref = (obs_flat * w).sum(axis=0) / np.maximum(looks, 1e-12)
        # A block shorter than the pilot period (pilot_spacing symbols) leaves
        # some carriers without a single pilot look, e.g. room-16qam with
        # interleaving depth 1 = 2 symbols per block: half the carriers. Their
        # block average was 0, i.e. garbage. Interpolate them from neighbouring
        # carriers that did see a pilot (real and imaginary part separately).
        if 0 < np.count_nonzero(looks) < len(looks):
            seen = np.flatnonzero(looks > 0)
            j = np.arange(len(looks))
            ref = np.interp(j, seen, ref[seen].real) + 1j * np.interp(j, seen, ref[seen].imag)
        block_channel = np.where(looks > 0, ref, 0)
        prior_h = prior_looks = None
        if channel_prior is not None:
            # The prior has its own common phase: turn it onto this block's.
            prior_h, prior_looks = channel_prior
            turn = (np.conj(prior_h) * block_channel * looks).sum()
            prior_h = prior_h * np.exp(1j * np.angle(turn))
            ref = ((ref * looks + prior_h * prior_looks)
                   / np.maximum(looks + prior_looks, 1e-12))
        cpe = np.angle((obs_flat * np.conj(ref)[None, :] * mask).sum(axis=1))
        aligned = obs_flat * np.exp(-1j * cpe)[:, None]

        # 3) Per-carrier channel: average that carrier's pilot looks over +-SMOOTH
        #    symbols. Where none is available (long dropout), use the block average.
        h, weight = _weighted_time_average(aligned, w, p.freq_smooth, p.time_smooth)
        if prior_h is not None:
            h = (h * weight + prior_h * prior_looks) / np.maximum(weight + prior_looks, 1e-12)
            weight = weight + prior_looks
        h = np.where(weight > 0, h, ref[None, :])
        # Per-carrier noise from the pilots: how far each pilot look lies from
        # the channel estimate (same phase frame), averaged over the block and
        # over neighbouring carriers (see NOISE_WEIGHTING).
        pilot_noise = None
        if NOISE_WEIGHTING == "pilot":
            resid = np.abs(aligned - h) ** 2 * w
            pilot_noise = _smooth_carriers(resid.sum(axis=0), looks, NOISE_SMOOTH_CARRIERS)
        # The block's SNR for a display (rx_status.RxStatus): per carrier, its channel
        # power over its pilots' scatter around the estimate, median over the carriers,
        # less SNR_BIAS_DB. Below, the data's own scatter caps it (_dd_snr_db).
        snr_db = None
        seen_k = looks > 0
        if seen_k.any():
            noise_k = (np.abs(aligned - h) ** 2 * w).sum(axis=0)[seen_k] / looks[seen_k]
            sig_k = (np.abs(h[:, seen_k]) ** 2).mean(axis=0)
            snr_db = float(10 * np.log10(max(np.median(sig_k / np.maximum(noise_k, 1e-30)),
                                             1e-30))) - SNR_BIAS_DB.get(p.name, 1.5)
        sym_noise = None
        if DROPOUT_WEIGHTING == "noise":
            # The same residual per SYMBOL (relative to the block's median): a symbol
            # half inside a dropout keeps 0.5-0.7 of its pilot level, above the 0.4
            # test, but its FFT window is half empty: its pilots scatter widely.
            r = (np.abs(aligned - h) ** 2 * w).sum(axis=1) / np.maximum(w.sum(axis=1), 1e-12)
            for s in np.flatnonzero(hole):                         # its pilots vs the others' channel
                js = mask[s] & (looks > 0)
                r[s] = (np.abs(aligned[s, js] - h[s, js]) ** 2).sum() / max(js.sum(), 1)
            sym_noise = r / max(np.median(r[good]) if good.any() else np.median(r), 1e-30)
        h = h * np.exp(1j * cpe)[:, None] * np.conj(derot * spin)  # put phases back

        data_pos = ~mask
        hd = h[data_pos]
        z = y[data_pos] / np.where(np.abs(hd) > 1e-12, hd, 1e-12)
        weights = self._llr_weight(z, hd, pilot_noise, data_pos)
        if DROPOUT_WEIGHTING != "off":
            sym = np.nonzero(data_pos)[0]                          # symbol of each data point
            weights = weights * (good | hole)[sym]
            if DROPOUT_WEIGHTING == "scale":                       # partly hit symbols: less trust
                weights = weights * np.minimum(rel_level, 1.0)[sym] ** 2
            if sym_noise is not None:                              # "noise": 1 / that symbol's noise
                weights = weights / np.maximum(sym_noise, 1.0)[sym]
        if self.uniform:
            bits = self._demap(z)[: n_bytes * 8]
            llr = self._soft_demap(z, weights)[: n_bytes * 8]
            bpc_pos = self.bpc
            if snr_db is not None:
                used = weights > 0
                snr_db = min(snr_db, self._dd_snr_db(z[used], np.nonzero(data_pos)[1][used]))
        else:
            cls_pos = self._data_classes(mask)
            bits = self._demap_mixed(z, cls_pos)[: n_bytes * 8]
            llr = self._soft_demap_mixed(z, weights, cls_pos)[: n_bytes * 8]
            bpc_pos = self._class_bpc[cls_pos]
        scr = self._scrambler(n_bytes)
        data = (np.packbits(bits) ^ scr).tobytes()
        llr = np.where(np.unpackbits(scr) == 1, -llr, llr)  # descramble: flipped bit = flipped sign

        # Quality: carrier strength (notches) x symbol strength (dropouts).
        mag = np.abs(h)
        rel = mag / max(np.median(mag), 1e-12) * np.minimum(rel_level, 1.0)[:, None]
        per_bit = np.repeat(rel[data_pos], bpc_pos)[: n_bytes * 8]
        quality = per_bit.reshape(n_bytes, 8).min(axis=1)
        # cpe_rate (rad per symbol) is a frequency error still left: in Hz.
        residual_hz = cpe_rate / (2 * np.pi * p.symbol / SAMPLE_RATE)
        return DemodResult(data, quality, float(timing_offset), llr,
                           float(residual_hz), block_channel, looks, snr_db)

    # --- theory (coherent detection, perfect channel knowledge, AWGN) ---

    def ebn0(self, snr_db):
        """SNR in 3 kHz -> Eb/N0 of the data bits.
        Power is shared equally by all carriers (pilots included) and the cyclic
        prefix carries no new information:
            Eb/N0 = SNR * 3000 * T_symbol / (n_carriers * bits_per_carrier)."""
        snr = 10 ** (np.asarray(snr_db, dtype=float) / 10)
        t_sym = self.profile.symbol / SAMPLE_RATE
        return snr * 3000.0 * t_sym / (len(self.carriers) * self.bpc)

    def theory_ber(self, snr_db):
        from scipy.special import erfc
        e = self.ebn0(snr_db)
        if self.bpc <= 2:                      # BPSK and Gray QPSK: Q(sqrt(2 Eb/N0))
            return 0.5 * erfc(np.sqrt(e))
        return 3 / 8 * erfc(np.sqrt(0.4 * e))  # Gray 16QAM (nearest-neighbour approx.)
