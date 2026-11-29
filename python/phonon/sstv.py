"""Classic SSTV (ROADMAP 25): transmitter and receiver for the analog slow-scan TV modes
radio amateurs use (Martin, Scottie, Wraase SC2, Pasokon, Robot, B/W, PD, MMSSTV MP / MR /
ML), so Phonon talks to MMSSTV, QSSTV, slowrx, Robot36 & co.

Not the Phonon protocol: no header, packets or FEC. A picture is one FM tone whose
frequency is the brightness: 1500 Hz black ... 2300 Hz white, 1200 Hz sync pulses, a VIS
code in front that names the mode.

The modes
---------
A mode is a line format plus a timing table (MODES). The numbers follow JL Barber's
"Proposal for SSTV mode specifications" (Dayton 2000) as pySSTV implements them; the MMSSTV
modes (MP / MR / ML) are derived from QSSTV's table (sstvparam.cpp, GPL): its image times
give the scan lengths exactly (MP: 4 scans of 140 / 223 / 270 / 340 ms per line pair; MR /
ML: Y + two half-length colour scans with 0.1 ms gaps). tests/test_sstv.py checks every
mode's total time against QSSTV's image time and the VIS codes against both programs.

VIS: 300 ms 1900 Hz, 10 ms 1200 Hz, 300 ms 1900 Hz, a 30 ms 1200 Hz start bit, 8 bits of
30 ms LSB first (1100 Hz = 1, 1300 Hz = 0: 7 bits of the code + even parity), a 30 ms
1200 Hz stop bit. MMSSTV's extended VIS: 16 bits, the first byte 0x23 (which has odd
parity: no standard code), the second byte the mode (QSSTV writes it 0x2523 = MP73).

The receiver (receive), why it can beat the classic decoders
-------------------------------------------------------------
MMSSTV-era decoders measure the frequency sample by sample in real time and correct the
slant from a few sync pulses. Here the whole recording is there, so:

- the frequency of a pixel is the phase advance of the complex baseband summed over a
  window around the pixel (angle of sum z[n] z*[n-1], parabolic weights): every sample
  counts, weighted by its own power, so a fade or a noise burst counts less. The
  window's width follows the SNR measured on the sync pulses: one pixel (Kay's
  estimator, sharpest) on a clean signal, up to 6 on a noisy one (DESIGN E30: +6-7 dB
  at 15 dB); a fixed-filter decoder must pick one compromise for every signal;
- AFC: the tuning error of an SSB receiver (tens of Hz on HF) is measured on the VIS
  leader (or the sync pulses) and taken out of every pixel;
- slant: ALL sync pulses of the picture are found, the line period comes from their
  spacing (up to +-3 % clock error, a 30 000 ppm sound card is still straight) and a
  robust straight-line fit (Theil-Sen, then least squares on the inliers) places every
  line; a missing or false pulse does not bend the picture;
- no VIS heard (tuned in late): the mode is found from the sync pulse train alone (its
  line period and pulse width).

Numbers are display / interoperability, not normative for Phonon.
"""
from __future__ import annotations

from dataclasses import dataclass, field

import numpy as np

SR = 48000
AMPLITUDE = 0.5            # peak; a constant envelope (FM), as pipeline.AMPLITUDE
F_SYNC, F_BLACK, F_WHITE, F_LEADER = 1200.0, 1500.0, 2300.0, 1900.0
F_BIT1, F_BIT0 = 1100.0, 1300.0
VIS_LEADER_MS, VIS_BREAK_MS, VIS_BIT_MS = 300.0, 10.0, 30.0
EXT_VIS = 0x23             # MMSSTV: first byte of a 16-bit VIS


# --- modes -------------------------------------------------------------------------
# A line is a list of segments:
#   ("tone", hz, ms)          a fixed tone; hz may be (even line, odd line) (Robot 36)
#   ("scan", channel, ms)     `width` pixels over ms
# channels: R G B (colour), Y (one row), Y0 / Y1 (first / second row of a line pair),
#   RY / BY (colour difference: the pair's mean for pair modes), C (Robot 36: R-Y on
#   even lines, B-Y on odd ones), K (grey)
# rows_per_line: 2 = one line carries two picture rows (PD, MP; Martin 3/4, Scottie 3/4:
#   the same row twice, `doubled`).

@dataclass(frozen=True)
class Mode:
    key: str                  # "pd-120"
    name: str                 # "PD 120"
    family: str               # "PD"
    vis: int                  # 7-bit code, or 16-bit extended (0x..23)
    width: int
    height: int               # picture rows
    line: tuple               # segments of one line (see above)
    sync_ms: float            # the line's sync pulse
    rows_per_line: int = 1
    doubled: bool = False     # the second row of a pair repeats the first (M3/M4, S3/S4)
    header: tuple = ()        # segments once before the first line (Scottie: a sync)
    colour: str = "rgb"       # "rgb" | "ycc" | "grey"
    qsstv_s: float | None = None   # QSSTV's image time (tests)

    @property
    def lines(self) -> int:
        return self.height // self.rows_per_line

    @property
    def line_ms(self) -> float:
        return sum(s[2] for s in self.line)

    @property
    def sync_offset_ms(self) -> float:
        """Where the line's sync pulse starts, from the start of the line."""
        t = 0.0
        for kind, what, ms in self.line:
            if kind == "tone" and what == F_SYNC:
                return t
            t += ms
        raise ValueError(f"{self.key}: no sync in the line")

    @property
    def seconds(self) -> float:
        """Picture time without the VIS."""
        return (sum(s[2] for s in self.header) + self.lines * self.line_ms) / 1000


def _sync(ms):
    return ("tone", F_SYNC, ms)


def _black(ms):
    return ("tone", F_BLACK, ms)


def _martin(key, name, vis, scan, height=256, doubled=False, qsstv=None):
    line = (_sync(4.862), _black(0.572), ("scan", "G", scan), _black(0.572),
            ("scan", "B", scan), _black(0.572), ("scan", "R", scan), _black(0.572))
    return Mode(key, name, "Martin", vis, 320, height, line, 4.862,
                rows_per_line=2 if doubled else 1, doubled=doubled, qsstv_s=qsstv)


def _scottie(key, name, vis, scan, height=256, doubled=False, qsstv=None):
    line = (_black(1.5), ("scan", "G", scan), _black(1.5), ("scan", "B", scan),
            _sync(9.0), _black(1.5), ("scan", "R", scan))
    return Mode(key, name, "Scottie", vis, 320, height, line, 9.0,
                rows_per_line=2 if doubled else 1, doubled=doubled,
                header=(_sync(9.0),), qsstv_s=qsstv)


def _sc2(key, name, vis, scan, qsstv):
    line = (_sync(5.5225), _black(0.5), ("scan", "R", scan), ("scan", "G", scan),
            ("scan", "B", scan))
    return Mode(key, name, "Wraase SC2", vis, 320, 256, line, 5.5225, qsstv_s=qsstv)


def _pasokon(key, name, vis, unit_hz, qsstv):
    u = 1000.0 / unit_hz
    line = (_sync(25 * u), _black(5 * u), ("scan", "R", 640 * u), _black(5 * u),
            ("scan", "G", 640 * u), _black(5 * u), ("scan", "B", 640 * u), _black(5 * u))
    return Mode(key, name, "Pasokon", vis, 640, 496, line, 25 * u, qsstv_s=qsstv)


def _pd(key, name, vis, width, height, pixel_ms, qsstv):
    s = width * pixel_ms
    line = (_sync(20.0), _black(2.08), ("scan", "Y0", s), ("scan", "RY", s),
            ("scan", "BY", s), ("scan", "Y1", s))
    return Mode(key, name, "PD", vis, width, height, line, 20.0, rows_per_line=2,
                colour="ycc", qsstv_s=qsstv)


def _mp(key, name, vis, scan, qsstv):
    line = (_sync(9.0), _black(1.0), ("scan", "Y0", scan), ("scan", "RY", scan),
            ("scan", "BY", scan), ("scan", "Y1", scan))
    return Mode(key, name, "MMSSTV MP", vis, 320, 256, line, 9.0, rows_per_line=2,
                colour="ycc", qsstv_s=qsstv)


def _mr(key, name, family, vis, width, height, y_scan, qsstv):
    line = (_sync(9.0), _black(1.0), ("scan", "Y", y_scan), _black(0.1),
            ("scan", "RY", y_scan / 2), _black(0.1), ("scan", "BY", y_scan / 2), _black(0.1))
    return Mode(key, name, family, vis, width, height, line, 9.0, colour="ycc", qsstv_s=qsstv)


def _bw(key, name, vis, width, height, scan, qsstv=None):
    return Mode(key, name, "Robot B/W", vis, width, height, (_sync(7.0), ("scan", "K", scan)),
                7.0, colour="grey", qsstv_s=qsstv)


_MODES = [
    _martin("martin-m1", "Martin M1", 0x2C, 146.432, qsstv=114.297),
    _martin("martin-m2", "Martin M2", 0x28, 73.216, qsstv=58.064),
    _martin("martin-m3", "Martin M3", 0x24, 146.432, doubled=True),
    _martin("martin-m4", "Martin M4", 0x20, 73.216, doubled=True),
    _scottie("scottie-s1", "Scottie S1", 0x3C, 138.24, qsstv=109.6325),
    _scottie("scottie-s2", "Scottie S2", 0x38, 88.064, qsstv=71.0945),
    _scottie("scottie-s3", "Scottie S3", 0x34, 138.24, doubled=True),
    _scottie("scottie-s4", "Scottie S4", 0x30, 88.064, doubled=True),
    _scottie("scottie-dx", "Scottie DX", 0x4C, 345.6, qsstv=268.8938),
    # Wraase SC2: the scan from QSSTV's image time (SC2-180: Barber's 235.0 ms)
    _sc2("sc2-60", "Wraase SC2-60", 0x3B, 78.128, 61.5435),
    _sc2("sc2-120", "Wraase SC2-120", 0x3F, 156.512, 121.7425),
    _sc2("sc2-180", "Wraase SC2-180", 0x37, 235.0, 182.0385),
    _pasokon("pasokon-p3", "Pasokon P3", 0x71, 4800, 203.0642),
    _pasokon("pasokon-p5", "Pasokon P5", 0x72, 3200, 304.596),
    _pasokon("pasokon-p7", "Pasokon P7", 0x73, 2400, 406.128),
    Mode("robot-36", "Robot 36", "Robot", 0x08, 320, 240,
         (_sync(9.0), _black(3.0), ("scan", "Y", 88.0), ("tone", (F_BLACK, F_WHITE), 4.5),
          ("tone", F_LEADER, 1.5), ("scan", "C", 44.0)), 9.0, colour="ycc", qsstv_s=36.002),
    Mode("robot-72", "Robot 72", "Robot", 0x0C, 320, 240,
         (_sync(9.0), _black(3.0), ("scan", "Y", 138.0), _black(4.5), ("tone", F_LEADER, 1.5),
          ("scan", "RY", 69.0), ("tone", F_WHITE, 4.5), ("tone", F_LEADER, 1.5),
          ("scan", "BY", 69.0)), 9.0, colour="ycc", qsstv_s=72.005),
    _bw("bw-8", "Robot B/W 8", 0x02, 160, 120, 59.9, 8.028),
    _bw("bw-12", "Robot B/W 12", 0x06, 160, 120, 93.0, 12.001),
    _bw("bw-24", "Robot B/W 24", 0x0A, 320, 240, 93.0),
    _pd("pd-50", "PD 50", 0x5D, 320, 256, 0.286, 49.6877),
    _pd("pd-90", "PD 90", 0x63, 320, 256, 0.532, 89.995),
    _pd("pd-120", "PD 120", 0x5F, 640, 496, 0.19, 126.1115),
    _pd("pd-160", "PD 160", 0x62, 512, 400, 0.382, 160.8942),
    _pd("pd-180", "PD 180", 0x60, 640, 496, 0.286, 187.0645),
    _pd("pd-240", "PD 240", 0x61, 640, 496, 0.382, 248.017),
    _pd("pd-290", "PD 290", 0x5E, 800, 616, 0.286, 288.702),
    _mp("mp-73", "MMSSTV MP73", 0x2523, 140.0, 72.9642),
    _mp("mp-115", "MMSSTV MP115", 0x2923, 223.0, 115.464),
    _mp("mp-140", "MMSSTV MP140", 0x2A23, 270.0, 139.528),
    _mp("mp-175", "MMSSTV MP175", 0x2C23, 340.0, 175.373),
    _mr("mr-73", "MMSSTV MR73", "MMSSTV MR", 0x4523, 320, 256, 138.0, 73.298),
    _mr("mr-90", "MMSSTV MR90", "MMSSTV MR", 0x4623, 320, 256, 171.0, 90.195),
    _mr("mr-115", "MMSSTV MR115", "MMSSTV MR", 0x4923, 320, 256, 220.0, 115.285),
    _mr("mr-140", "MMSSTV MR140", "MMSSTV MR", 0x4A23, 320, 256, 269.0, 140.374),
    # QSSTV gives MR175 the code of MR140 (0x4a23, unreachable there); 0x4c23 follows
    # the MP pattern (MP175 = 0x2c23). To check against MMSSTV itself.
    _mr("mr-175", "MMSSTV MR175", "MMSSTV MR", 0x4C23, 320, 256, 337.0, 175.192),
    _mr("ml-180", "MMSSTV ML180", "MMSSTV ML", 0x8523, 640, 496, 176.5, 180.2085),
    _mr("ml-240", "MMSSTV ML240", "MMSSTV ML", 0x8623, 640, 496, 236.5, 239.7328),
    _mr("ml-280", "MMSSTV ML280", "MMSSTV ML", 0x8923, 640, 496, 277.5, 280.406),
    _mr("ml-320", "MMSSTV ML320", "MMSSTV ML", 0x8A23, 640, 496, 317.5, 320.091),
]
MODES: dict[str, Mode] = {m.key: m for m in _MODES}
BY_VIS: dict[int, Mode] = {m.vis: m for m in _MODES}
assert len(BY_VIS) == len(_MODES), "two modes share a VIS code"


def get_mode(key: str) -> Mode:
    k = key.lower().replace("_", "-").replace(" ", "-")
    if k not in MODES:
        raise ValueError(f"unknown SSTV mode {key!r}; known: {', '.join(MODES)}")
    return MODES[k]


# --- picture <-> channels ----------------------------------------------------------

def _fit(image, mode: Mode) -> np.ndarray:
    """The picture as RGB uint8 at the mode's size (scaled to fill, centre-cropped)."""
    from PIL import Image, ImageOps
    if not isinstance(image, Image.Image):
        image = Image.open(image)
    image = ImageOps.exif_transpose(image).convert("RGB")
    image = ImageOps.fit(image, (mode.width, mode.height), Image.LANCZOS)
    return np.asarray(image, dtype=np.uint8)


def _ycc(rgb: np.ndarray) -> np.ndarray:
    """RGB -> YCbCr, full range (JPEG, what the SSTV programs use), rounded to 8 bits as
    a picture would be. Written out (not PIL's fixed-point tables) so that the Rust
    core computes the same numbers (core sstv.rs)."""
    r, g, b = (rgb[..., i].astype(np.float64) for i in range(3))
    y = 0.299 * r + 0.587 * g + 0.114 * b
    cb = 128.0 - 0.168736 * r - 0.331264 * g + 0.5 * b
    cr = 128.0 + 0.5 * r - 0.418688 * g - 0.081312 * b
    return np.clip(np.rint(np.stack([y, cb, cr], axis=-1)), 0, 255)


def _rgb_from_ycc(ycc: np.ndarray) -> np.ndarray:
    """YCbCr (any float) -> RGB uint8: rounded to 8 bits first, as a decoder stores it."""
    q = np.clip(np.rint(ycc), 0, 255)
    y, cb, cr = q[..., 0], q[..., 1] - 128.0, q[..., 2] - 128.0
    rgb = np.stack([y + 1.402 * cr, y - 0.344136 * cb - 0.714136 * cr, y + 1.772 * cb],
                   axis=-1)
    return np.clip(np.rint(rgb), 0, 255).astype(np.uint8)


def _line_values(mode: Mode, rgb: np.ndarray, ycc: np.ndarray | None, k: int, ch: str):
    """Pixel values 0..255 of channel ch on line k."""
    r = k * mode.rows_per_line
    if mode.doubled:
        rows = rgb[r:r + 2].astype(np.float64).mean(axis=0)
        return rows[:, "RGB".index(ch)]
    if ch in "RGB":
        return rgb[r, :, "RGB".index(ch)].astype(np.float64)
    if ch == "K":
        return ycc[r, :, 0]
    if ch in ("Y", "Y0"):
        return ycc[r, :, 0]
    if ch == "Y1":
        return ycc[r + 1, :, 0]
    if ch == "C":
        ch = "RY" if k % 2 == 0 else "BY"
    idx = 2 if ch == "RY" else 1
    if mode.rows_per_line == 2:
        return ycc[r:r + 2, :, idx].mean(axis=0)
    return ycc[r, :, idx]


# --- transmitter -------------------------------------------------------------------

def vis_segments(code: int) -> list[tuple[float, float]]:
    """(hz, ms) of the VIS: leader, break, leader, start bit, bits, stop bit."""
    seg = [(F_LEADER, VIS_LEADER_MS), (F_SYNC, VIS_BREAK_MS), (F_LEADER, VIS_LEADER_MS),
           (F_SYNC, VIS_BIT_MS)]
    if code > 0x7F:                       # MMSSTV extended: 16 raw bits, 0x23 first
        bits = [(code >> i) & 1 for i in range(16)]
    else:
        bits = [(code >> i) & 1 for i in range(7)]
        bits.append(sum(bits) % 2)        # even parity
    seg += [(F_BIT1 if b else F_BIT0, VIS_BIT_MS) for b in bits]
    seg.append((F_SYNC, VIS_BIT_MS))
    return seg


def transmit(image, mode: str | Mode, sr: int = SR, vis: bool = True) -> np.ndarray:
    """A picture (path or PIL image) -> SSTV audio (float32, mono, sr). The picture is
    scaled and centre-cropped to the mode's size. Phase-continuous; segment and pixel
    edges at their exact times (rounded per edge, so the timing never drifts)."""
    m = get_mode(mode) if isinstance(mode, str) else mode
    rgb = _fit(image, m)
    ycc = _ycc(rgb) if m.colour != "rgb" else None
    times, freqs = [0.0], []              # edges (ms) and the frequency between them

    def tone(hz, ms):
        freqs.append(hz)
        times.append(times[-1] + ms)

    if vis:
        for hz, ms in vis_segments(m.vis):
            tone(hz, ms)
    for _, hz, ms in m.header:
        tone(hz, ms)
    for k in range(m.lines):
        for kind, what, ms in m.line:
            if kind == "tone":
                tone(what[k % 2] if isinstance(what, tuple) else what, ms)
            else:
                vals = _line_values(m, rgb, ycc, k, what)
                px = ms / m.width
                for v in vals:
                    tone(F_BLACK + (F_WHITE - F_BLACK) * v / 255.0, px)
    edges = np.rint(np.asarray(times) * sr / 1000).astype(np.int64)
    f = np.repeat(np.asarray(freqs), np.diff(edges))
    phase = 2 * np.pi * np.cumsum(f) / sr
    return (AMPLITUDE * np.sin(phase)).astype(np.float32)


# --- receiver ----------------------------------------------------------------------

RX_SR = 12000              # the complex baseband's rate (the band is 200-3600 Hz)
_DECIM = SR // RX_SR
_HALF_BAND = 1700.0        # baseband filter: 1900 +- 1700 Hz


@dataclass
class Picture:
    mode: Mode
    image: np.ndarray          # RGB uint8, height x width x 3 (rows not received: grey)
    start_s: float             # the picture's first line (after the VIS)
    vis: bool                  # the mode came from a VIS (else: from the sync pulses)
    offset_hz: float           # tuning error taken out (AFC)
    clock_ppm: float           # line period vs nominal
    syncs: int                 # sync pulses used for the timing
    rows: int                  # picture rows inside the recording
    snr_db: float = float("nan")   # measured on the sync pulses, in 3 kHz
    notes: list = field(default_factory=list)


class _Baseband:
    """The recording as a complex baseband around 1900 Hz at RX_SR, plus running sums
    for the power-weighted frequency over any interval."""

    def __init__(self, x: np.ndarray, sr: int):
        from scipy.signal import firwin, oaconvolve, resample_poly
        x = np.asarray(x, dtype=np.float64)
        if sr != SR:
            x = resample_poly(x, SR, sr)
        n = np.arange(-127, 128)
        h = firwin(255, _HALF_BAND, fs=SR) * np.exp(2j * np.pi * F_LEADER * n / SR)
        z = oaconvolve(x, h, mode="same")[::_DECIM]
        z *= np.exp(-2j * np.pi * F_LEADER * np.arange(len(z)) / RX_SR)
        self.z = z.astype(np.complex128)
        d = np.empty(len(z), np.complex128)
        d[0] = 0
        d[1:] = z[1:] * np.conj(z[:-1])
        self.S = np.concatenate([[0], np.cumsum(d)])          # sum of z[n] z*[n-1]
        self.A = np.concatenate([[0], np.cumsum(np.abs(d))])  # its magnitude, for coherence
        self.P = np.concatenate([[0], np.cumsum(np.abs(z) ** 2)])   # power
        self.n = len(z)
        self.seconds = len(z) / RX_SR
        self._tones: dict[int, np.ndarray] = {}

    def _idx(self, t):
        return np.clip(np.rint(np.asarray(t, dtype=np.float64) * RX_SR).astype(np.int64), 0, self.n)

    def tone(self, hz: float, a, b):
        """Share of the power in [a, b) that one steady tone of hz explains: the
        matched (coherent) sum |sum z e^-jwn|^2 / (N sum |z|^2), 0..1. The optimal
        detector of a known tone in noise: its processing gain is the window length
        times the band, so a 30 ms VIS bit or a 9 ms sync pulse stands far above noise
        where a frequency measured over the same window scatters by 100 Hz."""
        if np.ndim(a) == 0 and np.ndim(b) == 0:          # one window: sum it directly
            ia, ib = int(self._idx(a)), int(self._idx(b))
            if ib <= ia:
                return 0.0
            n = np.arange(ia, ib)
            s = np.sum(self.z[ia:ib] * np.exp(-2j * np.pi * (hz - F_LEADER) * n / RX_SR))
            return float(abs(s) ** 2 / ((ib - ia) * max(self.P[ib] - self.P[ia], 1e-30)))
        # many windows: a running sum per tone, cached; the tone rounded to 5 Hz (0.15
        # cycles over 30 ms at most: no loss), so nearby offsets share one sum
        key = int(round(hz / 5.0)) * 5
        W = self._tones.get(key)
        if W is None:
            w = self.z * np.exp(-2j * np.pi * (key - F_LEADER) * np.arange(self.n) / RX_SR)
            W = self._tones[key] = np.concatenate([[0], np.cumsum(w)])
            if len(self._tones) > 8:                       # bounded memory
                self._tones.pop(next(iter(self._tones)))
        ia, ib = self._idx(a), self._idx(b)
        n = np.maximum(ib - ia, 1)
        e = np.abs(W[ib] - W[ia]) ** 2
        return e / (n * np.maximum(self.P[ib] - self.P[ia], 1e-30))

    def _at(self, C, t):
        """Running sum C at time(s) t (seconds), linearly interpolated."""
        p = np.clip(np.asarray(t, dtype=np.float64) * RX_SR, 0, self.n)
        i = np.minimum(p.astype(np.int64), self.n - 1)
        frac = p - i
        return C[i] + (C[i + 1] - C[i]) * frac

    def freq(self, a, b):
        """Power-weighted frequency (Hz) over [a, b) seconds, vectorised."""
        s = self._at(self.S, b) - self._at(self.S, a)
        return F_LEADER + np.angle(s) * RX_SR / (2 * np.pi)

    def coherence(self, a, b):
        """|sum d| / sum |d| over [a, b): ~1 for one steady tone, small for noise."""
        s = self._at(self.S, b) - self._at(self.S, a)
        m = self._at(self.A, b) - self._at(self.A, a)
        return np.abs(s) / np.maximum(m, 1e-30)


def _find_vis(bb: _Baseband, start_s: float = 0.0) -> list[tuple[float, float]]:
    """(time of the first leader's start, tuning offset Hz) of every VIS-like leader
    from start_s: two steady 300 ms tones of the same frequency near 1900 Hz with a
    10 ms tone 700 Hz lower between them and a 30 ms one after them (the start bit)."""
    t = np.arange(start_s, bb.seconds - 0.7, 0.002)
    if len(t) == 0:
        return []
    # Stage 1 (cheap, every 2 ms): two long steady tones of the same frequency (their
    # frequency over 260 ms is precise even in noise; the coherence says "one tone").
    f1 = bb.freq(t + 0.02, t + 0.28)
    f2 = bb.freq(t + 0.33, t + 0.59)
    c1 = bb.coherence(t + 0.02, t + 0.28)
    c2 = bb.coherence(t + 0.33, t + 0.59)
    off = (f1 + f2) / 2 - F_LEADER
    cand = (np.abs(f1 - f2) < 30) & (np.abs(off) < 250) & (c1 > 0.2) & (c2 > 0.2)
    score = np.zeros(len(t))
    # Stage 2 (candidates only): the break and the start bit by matched tone energy at
    # 1200 Hz + the offset, the leaders' own energy at their measured frequency.
    for i in np.flatnonzero(cand):
        o = off[i]
        e = (bb.tone(F_SYNC + o, t[i] + 0.301, t[i] + 0.309)
             + bb.tone(F_SYNC + o, t[i] + 0.612, t[i] + 0.638)
             + bb.tone(F_LEADER + o, t[i] + 0.02, t[i] + 0.28)
             + bb.tone(F_LEADER + o, t[i] + 0.33, t[i] + 0.59))
        score[i] = e if e > 1.2 else 0.0
    out = []
    i = 0
    while i < len(t):
        if score[i] <= 0:
            i += 1
            continue
        j = i
        while j < len(t) and t[j] - t[i] < 0.06:     # the best spot near this one
            j += 1
        k = i + int(np.argmax(score[i:j]))
        # Refine the leader's end (the break's edge) to 0.25 ms: the coherent 1200 Hz
        # start of the break, searched around the coarse position.
        dts = np.arange(-0.004, 0.004, 1 / RX_SR)
        e = (bb.tone(F_SYNC + off[k], t[k] + dts + 0.3, t[k] + dts + 0.31)
             - bb.tone(F_LEADER + off[k], t[k] + dts + 0.3, t[k] + dts + 0.31)
             + bb.tone(F_LEADER + off[k], t[k] + dts + 0.29, t[k] + dts + 0.3)
             + bb.tone(F_LEADER + off[k], t[k] + dts + 0.31, t[k] + dts + 0.32))
        tk = t[k] + dts[int(np.argmax(e))]
        out.append((float(tk), float(off[k])))
        i = j
        while i < len(t) and t[i] < tk + 0.6:
            i += 1
    return out


VIS_SHIFTS = (0.0, -0.005, 0.005, -0.010, 0.010)


def _read_vis_at(bb: _Baseband, t0: float, off: float, by_tone: bool, shift: float):
    """One reading of the VIS bits: (mode or None, picture start, note). by_tone: the
    standard detector, 1100 vs 1300 Hz energy over 26 of each bit's 30 ms; else each
    bit's mean frequency over its late 18 ms (a tone settled) against 1200 Hz."""
    bit0 = t0 + 0.64 + shift

    def bits(first, n):
        if by_tone:          # non-coherent FSK: the energy of 1100 Hz vs 1300 Hz over each bit
            a = bit0 + (first + np.arange(n)) * 0.03 + 0.002
            e1 = bb.tone(F_BIT1 + off, a, a + 0.026)
            e0 = bb.tone(F_BIT0 + off, a, a + 0.026)
            return [int(x > y) for x, y in zip(e1, e0)]
        a = bit0 + (first + np.arange(n)) * 0.03 + 0.010
        return [int(v < F_SYNC + off) for v in bb.freq(a, a + 0.018)]

    b = bits(0, 8)
    byte = sum(v << i for i, v in enumerate(b))
    if byte == EXT_VIS:
        b2 = bits(8, 8)
        code = EXT_VIS | (sum(v << i for i, v in enumerate(b2)) << 8)
        n_bits = 16
    else:
        if sum(b) % 2:
            return None, 0.0, f"VIS parity error (byte {byte:#04x})"
        code, n_bits = byte & 0x7F, 8
    start = bit0 + n_bits * 0.03 + 0.03
    m = BY_VIS.get(code)
    return m, start, "" if m else f"unknown VIS code {code:#x}"


def _read_vis(bb: _Baseband, t0: float, off: float) -> tuple[Mode | None, float, str]:
    """(mode or None, time the picture starts, a note) for a leader found at t0.

    The standard reading first. Should it give no valid code: a second one for encoders
    whose "0" is not at 1300 Hz or that glide slowly between tones (seen live with a
    phone app, 2026-11-29: its "0" at 1380-1480 Hz, ~10 ms per step, so a "1"'s tail
    flipped the next bit): each bit's settled frequency against 1200 Hz, read at a few
    shifts of the leader's time; the valid code most shifts agree on (then the smallest
    shift) is kept."""
    m, start, note = _read_vis_at(bb, t0, off, True, 0.0)
    if m is not None:
        return m, start, note
    votes: dict[int, list] = {}
    for shift in VIS_SHIFTS:
        m2, s2, _ = _read_vis_at(bb, t0, off, False, shift)
        if m2 is not None:
            votes.setdefault(m2.vis, []).append((abs(shift), m2, s2))
    if not votes:
        return None, 0.0, note
    best = max(votes.values(), key=lambda v: (len(v), -min(x[0] for x in v)))
    _, m2, s2 = min(best, key=lambda x: x[0])
    return m2, s2, ""


def _sync_track(bb: _Baseband, off: float, a: float, b: float):
    """Times and a 0..1 'sync-ness' per baseband sample over [a, b): 1 at 1200 Hz,
    0 at 1500 Hz and above (black and brighter), from 0.5 ms frequency windows."""
    i0, i1 = max(int(a * RX_SR), 0), min(int(b * RX_SR), bb.n)
    t = np.arange(i0, i1) / RX_SR
    f = bb.freq(t - 0.00025, t + 0.00025)
    u = np.clip((F_BLACK + off - f) / (F_BLACK - F_SYNC), 0.0, 1.0)
    return t, u


def _pulses(t, u, sync_s: float, min_gap_s: float, bb: "_Baseband | None" = None,
            off: float = 0.0):
    """Leading edges (s) and strengths of sync pulses. With bb: the matched energy of
    1200 Hz + off over one sync length (the optimal detector, used once the tuning is
    known); without: the moving mean of the coarse 'sync-ness' u."""
    from scipy.signal import find_peaks
    L = max(int(round(sync_s * RX_SR)), 1)
    if len(u) <= L:
        return np.zeros(0), np.zeros(0)
    if bb is not None:
        m = bb.tone(F_SYNC + off, t[:-L], t[:-L] + L / RX_SR)
        height = 0.3
    else:
        c = np.concatenate([[0], np.cumsum(u)])
        m = (c[L:] - c[:-L]) / L                  # mean of u over [i, i + L)
        height = 0.5
    pk, _ = find_peaks(m, height=height, distance=max(int(min_gap_s * RX_SR), 1))
    # parabolic refinement of each peak
    pos = pk.astype(np.float64)
    inner = (pk > 0) & (pk < len(m) - 1)
    y0, y1, y2 = m[pk[inner] - 1], m[pk[inner]], m[pk[inner] + 1]
    den = y0 - 2 * y1 + y2
    pos[inner] += np.where(np.abs(den) > 1e-12, 0.5 * (y0 - y2) / np.where(den == 0, 1, den), 0)
    return t[0] + pos / RX_SR, m[pk]


def _fit_lines(p: np.ndarray, t_first: float, T: float, n_lines: int):
    """(a, b, used) for sync times p: line k's sync at a + b k. The period from the
    pulse spacing (+-3 %), then a robust straight-line fit."""
    if len(p) < 3:
        return t_first, T, 0
    d = np.diff(p)
    n = np.rint(d / T)
    good = (n >= 1) & (np.abs(d / np.maximum(n, 1) - T) < 0.03 * T)
    T_est = float(np.median(d[good] / n[good])) if good.sum() >= 2 else T
    k = np.rint((p - t_first) / T_est).astype(np.int64)
    keep = (k >= 0) & (k < n_lines)
    p, k = p[keep], k[keep]
    if len(p) < 3:
        return t_first, T_est, len(p)
    # one pulse per line: the one closest to the rough grid
    resid = p - (t_first + k * T_est)
    order = np.lexsort((np.abs(resid), k))
    first = np.ones(len(order), bool)
    first[1:] = k[order][1:] != k[order][:-1]
    p, k = p[order][first], k[order][first]
    # Theil-Sen slope on a subsample of pairs (all pairs for a few hundred lines)
    idx = np.arange(len(p))
    if len(p) > 400:
        idx = np.linspace(0, len(p) - 1, 400).astype(int)
    pi, ki = p[idx], k[idx]
    I, J = np.triu_indices(len(pi), 1)
    dk = ki[J] - ki[I]
    sl = (pi[J] - pi[I])[dk > 0] / dk[dk > 0]
    b = float(np.median(sl)) if len(sl) else T_est
    a = float(np.median(p - b * k))
    inl = np.abs(p - (a + b * k)) < max(0.0015, 0.002 * T)
    if inl.sum() >= 3:
        b, a = np.polyfit(k[inl], p[inl], 1)
    return float(a), float(b), int(inl.sum())


def _sync_rho(bb: _Baseband, t: np.ndarray, m: Mode, off: float) -> np.ndarray:
    """For sync pulses starting at t (s): tone() = the share rho = S / (S + N) of the
    power one 1200 Hz tone explains, in the baseband's 2 x _HALF_BAND; over the pulse's
    middle 80 % (its rounded edges are not the tone)."""
    L = m.sync_ms / 1000
    return np.asarray(bb.tone(F_SYNC + off, t + 0.1 * L, t + 0.9 * L), dtype=np.float64)


def _snr_from_rho(rho) -> float:
    """SNR (dB in 3 kHz) from the lines' rho; the median ignores a few faded or hit
    pulses."""
    if len(rho) == 0:
        return float("nan")
    r = min(max(float(np.median(rho)), 1e-4), 1 - 1e-6)
    return float(10 * np.log10(r / (1 - r) * 2 * _HALF_BAND / 3000))


def _sync_snr(bb: _Baseband, a: float, b: float, m: Mode, off: float) -> float:
    """SNR (dB in 3 kHz) from the sync pulses at their fitted places. Works without a
    VIS and reads the whole picture, not one moment."""
    t = a + b * np.arange(m.lines)
    t = t[t + m.sync_ms / 1000 <= bb.seconds]
    return _snr_from_rho(_sync_rho(bb, t, m, off))


def _mode_products(bb: _Baseband, m: Mode) -> np.ndarray:
    """d[n] = z[n] z*[n-1] for the pixels, after a low-pass as narrow as the mode
    allows: the FM picture signal needs about +-(400 Hz deviation + half the pixel
    rate) (Carson); a slow mode (Scottie DX: 1.08 ms pixels) passes half the noise of
    the receiver's general +-1700 Hz."""
    from scipy.signal import firwin, oaconvolve
    pixel_s = min(ms for kind, _, ms in m.line if kind == "scan") / m.width / 1000
    band = min(_HALF_BAND, 1.25 * (400.0 + 0.5 / pixel_s))
    z = bb.z
    if band < _HALF_BAND * 0.9:
        z = oaconvolve(z, firwin(63, band, fs=RX_SR), mode="same")
    d = np.zeros(len(z), np.complex128)
    d[1:] = z[1:] * np.conj(z[:-1])
    return d


def _pixel_width(snr_db: float, pixel_s: float) -> float:
    """The pixel window's width in pixels for a measured SNR (E30). Noise in a pixel's
    frequency falls as 1 / (SNR x window), the blur a wider window adds grows as its
    square, so the best width grows as (1 / SNR)^(1/3): x2 per 10 dB less. Short pixels
    (PD, Robot's colour) are noisier and gain more. Fitted on the test card (pd-120,
    robot-36, martin-m1 at 5-30 dB): 1 = Kay's single-pixel window above ~30 dB."""
    if not np.isfinite(snr_db):
        return 1.0
    w = 2.0 * 10 ** ((20.0 - snr_db) / 30) * (0.457e-3 / pixel_s) ** 0.8
    return float(np.clip(w, 1.0, 6.0))


EDGE_GUARD_S = 0.25e-3      # E30: the baseband filter smears a scan's ends this far


def _pixel_freq(d: np.ndarray, start_s: np.ndarray, pixel_s: float,
                width: float = 1.0, seg=None) -> np.ndarray:
    """Frequency of every pixel (start times start_s, all pixel_s long): the products d
    summed over a window of `width` pixels centred on the pixel, weighted by a parabola.
    width 1 is Kay's weighted phase-difference estimator (as good as a least-squares fit
    of the phase line for one tone in white noise; its taper also keeps the neighbours'
    transitions out); wider windows trade sharpness for noise (_pixel_width). The window
    is placed with fractional precision: at 12 kHz a PD 120 pixel is only 2.3 samples,
    and rounding its start to a sample threw a third of it away.

    seg = (start, end) s of each row's scan segment (arrays over start_s's rows): the
    window stays EDGE_GUARD_S inside it. The receiver's +-1700 Hz filter smears the
    jump to the next tone over ~0.3 ms (2 pixels of Robot 36's colour), so an edge
    pixel read up to the edge mixed in the neighbour (the next 1200 Hz sync: a green
    right edge). Edge pixels take their nearest clean samples instead (E30)."""
    # d[i] = z[i] z*[i-1]: centre -0.25 sample (measured: the decimator's delay)
    ic = (start_s + pixel_s / 2) * RX_SR - 0.25
    h = max(width * pixel_s * RX_SR / 2, 1.0)
    K = int(np.ceil(h))
    if seg is not None:
        lo = ((np.asarray(seg[0]) + EDGE_GUARD_S) * RX_SR - 0.25)[:, None]
        hi = ((np.asarray(seg[1]) - EDGE_GUARD_S) * RX_SR - 0.25)[:, None]
        ok = hi - lo >= 1.0                     # (a segment too short for a guard: none)
        ic = np.where(ok, np.clip(ic, lo + 0.5, hi - 0.5), ic)
    n = np.floor(ic)[..., None].astype(np.int64) + np.arange(-K, K + 2)
    w = np.clip(1 - ((n - ic[..., None]) / h) ** 2, 0, None)
    if seg is not None:
        inside = (n >= lo[..., None]) & (n <= hi[..., None])
        w = np.where(inside | ~ok[..., None], w, 0.0)
    s = (d[np.clip(n, 0, len(d) - 1)] * w).sum(axis=-1)
    return F_LEADER + np.angle(s) * RX_SR / (2 * np.pi)


def _decode_picture(bb: _Baseband, m: Mode, t_img: float, off: float, vis: bool,
                    t_sync0: float | None = None) -> Picture:
    T = m.line_ms / 1000
    s_off = m.sync_offset_ms / 1000
    head = sum(s[2] for s in m.header) / 1000
    first_sync = (t_img + head + s_off) if t_sync0 is None else t_sync0
    span_end = first_sync + m.lines * T * 1.04
    t, u = _sync_track(bb, off, first_sync - 0.5 * T, span_end)
    p, _ = _pulses(t, u, m.sync_ms / 1000, 0.5 * T, bb, off)
    a, b, used = _fit_lines(p, first_sync, T, m.lines)
    r = b / T                                   # time scale (clock error)
    snr_db = _sync_snr(bb, a, b, m, off)
    k = np.arange(m.lines)
    line_start = a + b * k - s_off * r          # each line's start (s)
    inside = line_start + T * r <= bb.seconds + 0.01
    planes = _render_lines(bb, m, line_start, r, snr_db, off)
    got_rows = int(inside.sum()) * m.rows_per_line
    img = _assemble(m, planes, got_rows)
    return Picture(m, img, float(line_start[0] - head), vis, off, (r - 1) * 1e6, used,
                   min(got_rows, m.height), snr_db)


def _render_lines(bb: _Baseband, m: Mode, line_start: np.ndarray, r: float,
                  snr_db: float, off: float) -> dict[str, np.ndarray]:
    """Every scan channel of the lines starting at line_start (s in bb): channel ->
    (lines x width) values 0..255."""
    planes: dict[str, np.ndarray] = {}
    d_mode = _mode_products(bb, m)
    w = m.width
    acc = 0.0
    for kind, what, ms in m.line:
        if kind == "scan":
            px = np.arange(w + 1) * (ms / w) / 1000 * r
            edges = line_start[:, None] + (acc / 1000) * r + px[None, :]
            pix = ms / w / 1000 * r
            f = _pixel_freq(d_mode, edges[:, :-1], pix, _pixel_width(snr_db, pix),
                            (edges[:, 0], edges[:, -1])) - off
            v = (f - F_BLACK) / (F_WHITE - F_BLACK) * 255.0
            planes[what] = np.clip(v, 0, 255)
        acc += ms
    return planes


def _assemble(m: Mode, planes: dict[str, np.ndarray], got_rows: int) -> np.ndarray:
    """The planes (all lines) -> RGB uint8; rows from got_rows on grey."""
    rows, w = m.height, m.width
    rpl = m.rows_per_line
    if m.colour == "rgb":
        rgb = np.stack([planes["R"], planes["G"], planes["B"]], axis=-1)
        rgb = np.repeat(rgb, rpl, axis=0)
        img = np.clip(np.rint(rgb), 0, 255).astype(np.uint8)
    elif m.colour == "grey":
        g = np.clip(np.rint(planes["K"]), 0, 255).astype(np.uint8)
        img = np.repeat(g[:, :, None], 3, axis=2)
    else:
        Y = np.empty((rows, w))
        if rpl == 2:
            Y[0::2], Y[1::2] = planes["Y0"], planes["Y1"]
            cr, cb = np.repeat(planes["RY"], 2, axis=0), np.repeat(planes["BY"], 2, axis=0)
        elif "C" in planes:                     # Robot 36: R-Y on even lines, B-Y on odd
            Y[:] = planes["Y"]
            c = planes["C"]
            cr = np.repeat(c[0::2], 2, axis=0)[:rows]
            cb = np.repeat(c[1::2], 2, axis=0)[:rows]
        else:
            Y[:] = planes["Y"]
            cr, cb = planes["RY"], planes["BY"]
        img = _rgb_from_ycc(np.stack([Y, cb, cr], axis=-1))
    img = np.array(img, dtype=np.uint8)         # writable
    img[got_rows:] = 128
    return img


def _modes_by_line() -> list[Mode]:
    """One mode per distinct (line period, sync): the common one where two share it."""
    seen, out = set(), []
    for m in _MODES:                            # table order: M1 before M3, S1 before S3
        key = (round(m.line_ms, 1), m.sync_ms)
        if key not in seen:
            seen.add(key)
            out.append(m)
    return out


def _detect_without_vis(bb: _Baseband, min_score: float = 0.3):
    """(mode, tuning offset, first sync pulse s) of a picture whose VIS was not heard:
    the mode whose line period and sync length explain the most sync pulses."""
    best = None
    t_all, u_all = _sync_track(bb, 0.0, 0.0, bb.seconds)
    for m in _modes_by_line():
        T = m.line_ms / 1000
        p, h = _pulses(t_all, u_all, m.sync_ms / 1000, 0.5 * T)
        if len(p) < 8:
            continue
        d = np.diff(p)
        n = np.rint(d / T)
        fit = (n >= 1) & (np.abs(d / np.maximum(n, 1) - T) < 0.01 * T)
        if fit.sum() < 6:
            continue
        # the pulse width must match too (a 20 ms PD sync also fills a 5 ms window)
        L = int(m.sync_ms / 1000 * RX_SR)
        widths = []
        for q in p[1:][fit][:40]:
            # samples that look like sync around the pulse (not a walk from the edge:
            # u is ~0.5 exactly at the leading edge, so a walk could stop at once)
            i = int((q - t_all[0]) * RX_SR)
            widths.append(int((u_all[max(i - L // 2, 0):i + 2 * L] > 0.5).sum()))
        wmed = float(np.median(widths)) if widths else 0
        if not (0.7 * L <= wmed <= 1.35 * L):
            continue
        span = p[-1] - p[0]
        score = fit.sum() / max(span / T, 1)
        if best is None or score > best[0]:
            best = (score, m, float(p[1:][fit][0] - n[fit][0] * T))
    if best is None or best[0] < min_score:
        return None
    _, m, p0 = best
    # tuning from the sync pulses themselves: their median frequency vs 1200 Hz
    q = p0 + np.arange(0, 40) * m.line_ms / 1000
    q = q[q + m.sync_ms / 1000 < bb.seconds]
    off = float(np.median(bb.freq(q + 0.0015, q + m.sync_ms / 1000 - 0.0015)) - F_SYNC)
    if abs(off) > 250 or not np.isfinite(off):
        off = 0.0
    return m, off, p0


def _find_without_vis(bb: _Baseband) -> Picture | None:
    """A picture whose VIS was not heard, decoded from its first sync pulse on."""
    found = _detect_without_vis(bb)
    if found is None:
        return None
    m, off, p0 = found
    t_img = p0 - m.sync_offset_ms / 1000 - sum(s[2] for s in m.header) / 1000
    pic = _decode_picture(bb, m, t_img, off, vis=False, t_sync0=p0)
    pic.notes.append("mode found from the sync pulses (no VIS heard): rows start where "
                     "the recording does")
    return pic


def receive(samples: np.ndarray, sr: int = SR) -> list[Picture]:
    """Every SSTV picture in a recording: each VIS, its mode, the picture after it; if no
    VIS is heard, a picture found from its sync pulses alone."""
    bb = _Baseband(samples, sr)
    out: list[Picture] = []
    t = 0.0
    while True:
        found = _find_vis(bb, t)
        if not found:
            break
        progressed = False
        for t0, off in found:
            if t0 < t - 0.01:     # (the edge refinement may land a little before t:
                continue          #  a recording that starts with the VIS gives t0 < 0)
            m, start, note = _read_vis(bb, t0, off)
            if m is None:
                continue
            out.append(_decode_picture(bb, m, start, off, vis=True))
            t = start + m.seconds * 0.98
            progressed = True
            break
        if not progressed:
            break
    if not out:
        p = _find_without_vis(bb)
        if p is not None:
            out.append(p)
    return out


# --- live receiver (the apps) -------------------------------------------------------

class LiveReceiver:
    """SSTV while the audio arrives (the apps' Receive screen, next to the Phonon
    StreamReceiver). feed() any amount of 48 kHz audio; take_events() gives
    ("start", picture with no rows), ("progress", the rows so far), ("done", the
    final picture), all Picture objects.

    - Idle: every CHECK_S of new audio the last VIS_WINDOW_S are searched for a VIS
      (a VIS is at most 1.15 s, so each one lies whole in some window); every NOVIS_S
      the last NOVIS_WINDOW_S for a picture without one (a stricter score than for a
      file: this runs on everything heard).
    - A picture: every PROGRESS_S the new audio is read: its sync pulses join those so
      far, the line fit is redone, the lines now complete are drawn with the fit of
      that moment (the picture grows while it arrives).
    - Its end: its time is over, or a new VIS after its last sync pulse (the sender moved
      on to the next picture), or the audio ends (flush, Stop). A silence alone never ends
      it (the author, 2026-11-29): live, sync pulses drop out for seconds (noise, a phone
      speaker, echo) and the picture used to close early. Rows after a sender that gave up
      are kept only up to its last pulse when it ended before its time (Stop / a new VIS).
      All lines are then drawn again with the final fit, in pieces of
      CHUNK_S (a phone never holds a 290 s picture's baseband at once). The result is
      the batch receiver's up to rounding (tests/test_sstv.py).

    The audio is kept as float32 from the picture's start; idle, the last
    NOVIS_WINDOW_S only. Region starts are kept on the decimator's 4-sample grid, so
    every region sees the same baseband samples as one long baseband would."""

    CHECK_S = 1.0
    VIS_WINDOW_S = 2.5
    NOVIS_S = 5.0
    NOVIS_WINDOW_S = 20.0
    NOVIS_SCORE = 0.6
    PROGRESS_S = 2.0
    CHUNK_S = 20.0

    def __init__(self, detect_without_vis: bool = True):
        self.detect_without_vis = detect_without_vis
        self.buf = np.zeros(0, np.float32)
        self.base = 0                   # absolute sample index of buf[0] (a multiple of 4)
        self.n = 0                      # samples received
        self.pic: dict | None = None
        self.events: list = []
        self.next_vis = int(self.VIS_WINDOW_S * SR)
        self.next_novis = int(self.NOVIS_WINDOW_S * SR)
        self.ignore_before = 0.0        # s: pictures before this are done

    # -- audio in, events out
    def feed(self, x) -> None:
        self.buf = np.concatenate([self.buf, np.asarray(x, dtype=np.float32)])
        self.n += len(x)
        while self._step():
            pass

    def flush(self) -> None:
        """The audio ended: a picture under way ends with what arrived."""
        if self.pic is not None:
            self._progress()
            self._finish(stopped=self._now() < self.pic["end"])

    def take_events(self) -> list:
        ev, self.events = self.events, []
        return ev

    @property
    def receiving(self) -> bool:
        return self.pic is not None

    # -- steps
    def _now(self) -> float:
        return self.n / SR

    def _step(self) -> bool:
        if self.pic is None:
            if self.n >= self.next_vis:
                self.next_vis = self.n + int(self.CHECK_S * SR)
                self._look_for_vis()
                return True
            if self.detect_without_vis and self.n >= self.next_novis:
                self.next_novis = self.n + int(self.NOVIS_S * SR)
                self._look_without_vis()
                return True
            self._trim(self.n - int(self.NOVIS_WINDOW_S * SR))
            return False
        p = self.pic
        if self.n >= p["next"]:
            p["next"] = self.n + int(self.PROGRESS_S * SR)
            self._progress()
            if self._now() >= p["end"] + 0.2:
                self._finish(stopped=False)
            else:
                # a new picture's VIS: the sender moved on (gave up, or started again).
                # Real when no pulse of this picture falls in the VIS's own 0.6 s (its two
                # leaders and bits: inside a picture a pulse comes every line). The new
                # picture's pulses, already taken in, are dropped first.
                new = self._vis_candidate()
                if new is not None:
                    vis_t = new[4]
                    # (the VIS's own 10 ms break at 1200 Hz, 0.30 s in, is no line pulse)
                    inside = [q for q in p["pulses"] if vis_t + 0.02 <= q <= vis_t + 0.58
                              and not vis_t + 0.28 <= q <= vis_t + 0.33]
                    before = [q for q in p["pulses"] if q < vis_t]
                    if not inside:
                        p["pulses"] = before
                        self._finish(stopped=True)
                        self._begin(*new[:4])
            return True
        return False

    def _region(self, a_s: float, b_s: float):
        """(baseband of the kept audio over [a_s, b_s), its start s), the start on the
        4-sample grid."""
        a = max(int(a_s * SR), self.base)
        a += (-a) % _DECIM
        b = max(min(int(b_s * SR), self.n), a)
        return _Baseband(self.buf[a - self.base:b - self.base], SR), a / SR

    def _trim(self, keep_from: int) -> None:
        keep_from = min(keep_from, self.n)
        keep_from -= keep_from % _DECIM
        if keep_from > self.base:
            self.buf = self.buf[keep_from - self.base:]
            self.base = keep_from

    def _look_for_vis(self) -> None:
        new = self._vis_candidate()
        if new is not None:
            self._begin(*new[:4])

    def _vis_candidate(self):
        """A whole VIS in the last VIS_WINDOW_S: (mode, offset, True, first line s, VIS s),
        or None."""
        bb, t0 = self._region(self._now() - self.VIS_WINDOW_S, self._now())
        for tv, off in _find_vis(bb, 0.0):
            if t0 + tv < self.ignore_before:
                continue
            m, start, _ = _read_vis(bb, tv, off)
            if m is None or start > bb.seconds:    # (its bits not all heard yet)
                continue
            head = sum(s_[2] for s_ in m.header) / 1000
            return m, off, True, t0 + start + head + m.sync_offset_ms / 1000, t0 + tv
        return None

    def _look_without_vis(self) -> None:
        bb, t0 = self._region(self._now() - self.NOVIS_WINDOW_S, self._now())
        found = _detect_without_vis(bb, self.NOVIS_SCORE)
        if found is None:
            return
        m, off, p0 = found
        if t0 + p0 < self.ignore_before:
            return
        # rows start at the earliest line still kept
        back = int(max(p0 - 0.05, 0.0) // (m.line_ms / 1000))
        self._begin(m, off, False, t0 + p0 - back * m.line_ms / 1000)

    def _begin(self, m: Mode, off: float, vis: bool, first_sync: float) -> None:
        T = m.line_ms / 1000
        head = sum(s_[2] for s_ in m.header) / 1000
        start = first_sync - m.sync_offset_ms / 1000 - head
        self.pic = dict(m=m, off=off, vis=vis, first=first_sync, pulses=[], rho={},
                        done_lines=0, planes={}, region_to=first_sync - 0.5 * T,
                        a=first_sync, b=T, used=0, end=start + m.seconds, start=start,
                        next=self.n)
        self._trim(int((first_sync - 0.5 * T - 0.1) * SR))
        self.events.append(("start", self._picture(rows=0)))

    def _progress(self) -> None:
        p, m = self.pic, self.pic["m"]
        T = m.line_ms / 1000
        L = m.sync_ms / 1000
        a_s = max(p["region_to"] - 1.5 * T, p["first"] - 0.5 * T)
        bb, t0 = self._region(a_s - 0.02, self._now())
        end = t0 + bb.seconds
        t, u = _sync_track(bb, p["off"], a_s - t0, bb.seconds)
        new, _ = _pulses(t, u, L, 0.5 * T, bb, p["off"])
        last = p["pulses"][-1] if p["pulses"] else -1e9
        for q in new + t0:
            if q > last + 0.5 * T and q + L <= end - 0.002:
                p["pulses"].append(float(q))
                last = q
        p["region_to"] = self._now()
        a, b, used = _fit_lines(np.asarray(p["pulses"]), p["first"], T, m.lines)
        p.update(a=a, b=b, used=used)
        r = b / T
        k = np.arange(m.lines)
        sync_t = a + b * k
        line_start = sync_t - m.sync_offset_ms / 1000 * r
        ready = (line_start + T * r <= end - 0.002) & (line_start >= t0 + 0.005)
        todo = k[ready & (k >= p["done_lines"])]
        if len(todo) == 0:
            return
        for kk, v in zip(todo, _sync_rho(bb, sync_t[todo] - t0, m, p["off"])):
            p["rho"][int(kk)] = float(v)
        snr = _snr_from_rho(list(p["rho"].values()))
        for ch, v in _render_lines(bb, m, line_start[todo] - t0, r, snr, p["off"]).items():
            p["planes"].setdefault(ch, np.full((m.lines, m.width), 128.0))[todo] = v
        p["done_lines"] = int(todo[-1]) + 1
        self.events.append(("progress", self._picture(rows=p["done_lines"] * m.rows_per_line)))

    def _finish(self, stopped: bool) -> None:
        """Every line again with the final fit, in pieces; the picture done. stopped:
        it ended before its time (the sender stopped, or the audio did)."""
        p, m = self.pic, self.pic["m"]
        T = m.line_ms / 1000
        r = p["b"] / T
        k = np.arange(m.lines)
        line_start = p["a"] + p["b"] * k - m.sync_offset_ms / 1000 * r
        n_in = int((line_start + T * r <= self._now() + 0.01).sum())
        if stopped and p["pulses"]:     # not the silence after a sender that stopped
            n_in = min(n_in, int(np.rint((p["pulses"][-1] - p["a"]) / p["b"])) + 1)
        snr = _snr_from_rho(list(p["rho"].values()))
        per = max(1, int(self.CHUNK_S // T))
        planes: dict[str, np.ndarray] = {
            ch: np.full((m.lines, m.width), 128.0) for kind, ch, _ in m.line if kind == "scan"}
        for k0 in range(0, n_in, per):
            k1 = min(k0 + per, n_in)
            bb, t0 = self._region(line_start[k0] - 0.05, line_start[k1 - 1] + T * r + 0.05)
            for ch, v in _render_lines(bb, m, line_start[k0:k1] - t0, r, snr, p["off"]).items():
                planes[ch][k0:k1] = v
        p["planes"] = planes
        self.events.append(("done", self._picture(rows=min(n_in * m.rows_per_line, m.height))))
        self.ignore_before = p["end"]
        self.pic = None
        self.next_vis = self.n + int(self.CHECK_S * SR)
        self._trim(self.n - int(self.NOVIS_WINDOW_S * SR))

    def _picture(self, rows: int) -> Picture:
        p, m = self.pic, self.pic["m"]
        img = (_assemble(m, p["planes"], rows) if p["planes"]
               else np.full((m.height, m.width, 3), 128, np.uint8))
        pic = Picture(m, img, p["start"], p["vis"], p["off"],
                      (p["b"] / (m.line_ms / 1000) - 1) * 1e6, p["used"], rows,
                      _snr_from_rho(list(p["rho"].values())))
        if not p["vis"]:
            pic.notes.append("mode found from the sync pulses (no VIS heard)")
        return pic


def save_picture(pic: Picture, path) -> None:
    from PIL import Image
    Image.fromarray(pic.image, "RGB").save(path)
