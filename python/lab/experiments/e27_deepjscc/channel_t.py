"""E27: the audio channel in PyTorch, differentiable, for training DeepJSCC (DESIGN E27).

The same OFDM as our modems (the core's grid: phonon_core.ofdm_layout), in the time domain at 48 kHz, on the GPU:
  transmit   complex values -> the data positions of the profile's OFDM grid (pilots in
             their places), inverse FFT per symbol, the same output level and PAPR
             reduction (clip + filter, PAPR_ITERATIONS) as OfdmModem, cyclic prefix,
             full-scale clip;
  channel    "air": a room impulse response (measured ones from probe.py, out/hwtest/ir/,
             or synthetic reverberation), white noise at an SNR in 3 kHz (our convention,
             channel.add_noise); "fm": NBFM radio as channel.MODELS["fm"]: 750 us
             pre-emphasis, soft limiter, 300-2800 Hz band-pass (causal Butterworth),
             noise, de-emphasis, band-pass;
             "fm_rf" / "fm_rf_wide" (E35, ROADMAP 2 step 2): the RF radio link of
             channel.radio_link: the same TX audio chain, FM modulation, complex RF
             noise at a CNR (the "snr" argument is then the CNR in the IF bandwidth),
             the IF filter, the discriminator (its clicks below the ~10 dB threshold
             included), de-emphasis, band-pass, and a random sound-card clock error
             (+-ppm_max): use receive(track=True);
  receive    FFT windows `backoff` samples before each prefix ends (as demodulate_block),
             channel per carrier from the PILOTS only (their block average; no genie),
             noise per carrier from the pilots' scatter; equalized values + reliability
             (|H|^2 / noise) per value for the decoder.
Gradients flow through transmit and channel into the encoder; the receiver's estimates
are not differentiated (a real receiver measures them). The network's encoder therefore
sees what clipping, the band, the echo beyond the prefix and the noise do to its values.
"""
from __future__ import annotations

import numpy as np
import torch

import phonon_core
from phonon import ROOT
from phonon import channel as npchannel

FS = 48000


def _fmix32(x: np.ndarray) -> np.ndarray:
    """The protocol's 32-bit hash (PROTOCOL: fmix32, MurmurHash3's finalizer), vectorized."""
    h = x.astype(np.uint64) & np.uint64(0xFFFFFFFF)
    h ^= h >> np.uint64(16)
    h = (h * np.uint64(0x85EBCA6B)) & np.uint64(0xFFFFFFFF)
    h ^= h >> np.uint64(13)
    h = (h * np.uint64(0xC2B2AE35)) & np.uint64(0xFFFFFFFF)
    h ^= h >> np.uint64(16)
    return h


class _Grid:
    """The core's OFDM grid of one modem (phonon_core.ofdm_layout): carrier j of symbol s
    is a pilot when (j + s) % pilot_spacing == 0, its value 1 - 2 * (fmix32((s << 12) | j)
    & 1) (PROTOCOL 6.3)."""

    def __init__(self, modem: str):
        self.lay = phonon_core.ofdm_layout(modem)
        self.carriers = np.asarray(self.lay["carriers"])

    def pilot_mask(self, n_sym: int) -> np.ndarray:
        s, j = np.meshgrid(np.arange(n_sym), np.arange(len(self.carriers)), indexing="ij")
        return (j + s) % self.lay["pilot_spacing"] == 0

    def pilot_values(self, n_sym: int) -> np.ndarray:
        s, j = np.meshgrid(np.arange(n_sym), np.arange(len(self.carriers)), indexing="ij")
        keys = (s.astype(np.uint64) << np.uint64(12)) | j.astype(np.uint64)
        return 1.0 - 2.0 * (_fmix32(keys) & np.uint64(1)).astype(float)


IR_DIR = ROOT / "out" / "hwtest" / "ir"


def _freq_response(b_or_sos, n_fft, sos=False, a=None):
    """Complex response of a digital filter on the rfft grid of n_fft points."""
    import scipy.signal as sps
    w = np.fft.rfftfreq(n_fft, 1 / FS)
    if sos:
        _, h = sps.sosfreqz(b_or_sos, worN=w, fs=FS)
    else:
        _, h = sps.freqz(b_or_sos, a, worN=w, fs=FS)
    return h


def synthetic_ir(rng: np.random.Generator, n: int = 14400) -> np.ndarray:
    """A room: direct path at sample 240 (like probe.py's), a few early reflections
    (1-15 ms), an exponentially decaying diffuse tail (RT60 0.1-0.6 s, starting 2-10 ms
    after the direct sound, -8 to -25 dB of it), main path gain 1."""
    h = np.zeros(n)
    d0 = 240
    h[d0] = 1.0
    for _ in range(rng.integers(1, 5)):
        h[d0 + int(rng.uniform(0.001, 0.015) * FS)] += rng.uniform(-0.5, 0.5)
    rt60 = rng.uniform(0.1, 0.6)
    start = d0 + int(rng.uniform(0.002, 0.010) * FS)
    t = np.arange(n - start) / FS
    tail = rng.normal(0, 1, n - start) * 10 ** (-3 * t / rt60)
    level = 10 ** (rng.uniform(-25, -8) / 10)          # tail energy vs the direct path
    h[start:] += tail * np.sqrt(level / np.sum(tail ** 2))
    h = colour(h, rng)
    return h / np.max(np.abs(h))


# probe.py responses usable for the FULL air band (the older probe swept only to 16 kHz:
# runs 1-9 are -35..-60 dB above it, a dead band that is the probe's, not the room's)
FULL_BAND_IRS = ("run11_ir.wav",)
E25_IR_DIR = ROOT / "out" / "e27" / "irs"      # the morning room, measured (by save_irs.py, removed with I4)


def load_irs():
    out = [npchannel.load_impulse_response(IR_DIR / f) for f in FULL_BAND_IRS
           if (IR_DIR / f).exists()]
    out += [np.load(f) for f in sorted(E25_IR_DIR.glob("*.npy"))]
    return [h for h in out if len(h) == 14400]


def colour(h: np.ndarray, rng: np.random.Generator, depth_db: float = 8.0) -> np.ndarray:
    """A speaker's / microphone's response on top of a room: a random smooth curve
    (+-depth_db, ~8 knots on a log-frequency axis), zero phase (spreads the main path
    by only ~1 ms). The measured laptop -> phone path varies ~25 dB over the band."""
    n = len(h)
    f = np.fft.rfftfreq(n, 1 / FS)
    knots = np.geomspace(100, 24000, 9)
    gains = rng.uniform(-depth_db, depth_db, len(knots))
    g = 10 ** (np.interp(np.log(np.maximum(f, 100)), np.log(knots), gains) / 20)
    return np.fft.irfft(np.fft.rfft(h) * g, n=n)


class OfdmChannel:
    """One profile, one channel kind, on one device."""

    def __init__(self, profile: str = "air", kind: str = "air", papr_db: float = 14.0,
                 device: str = "cuda", synthetic_share: float = 0.5, seed: int = 0,
                 ppm_max: float = 50.0):
        m = _Grid(f"{profile}-qpsk")
        lay = m.lay
        self.profile, self.kind, self.device = profile, kind, device
        self.N, self.cp, self.b = lay["fft_size"], lay["cp"], lay["backoff"]
        self.clip, self.papr_iterations = lay["clip"], lay["papr_iterations"]
        self.sym = self.N + self.cp
        self.k = torch.as_tensor(m.carriers, device=device)
        self.n_car = len(m.carriers)
        self.m = m
        self.rms = 10 ** (-papr_db / 20) if papr_db is not None else lay["output_rms"]
        self.papr = papr_db is not None
        self.band_mask = torch.zeros(self.N // 2 + 1, dtype=torch.bool, device=device)
        self.band_mask[self.k] = True
        self.rng = np.random.default_rng(seed)
        self.synthetic_share = synthetic_share
        self.ppm_max = ppm_max
        self.measured = load_irs() if kind == "air" else []
        self._grids = {}

    # --- the OFDM grid ---------------------------------------------------------------

    def grid(self, n_sym: int):
        """(pilot mask, pilot values) of n_sym symbols, cached, on the device."""
        if n_sym not in self._grids:
            mask = self.m.pilot_mask(n_sym)
            pv = self.m.pilot_values(n_sym)
            self._grids[n_sym] = (torch.as_tensor(mask, device=self.device),
                                  torch.as_tensor(pv, dtype=torch.complex64, device=self.device))
        return self._grids[n_sym]

    def n_symbols(self, n_values: int) -> int:
        n = 1
        while (~self.m.pilot_mask(n)).sum() < n_values:
            n += 1
        return n

    def airtime_s(self, n_values: int) -> float:
        return self.n_symbols(n_values) * self.sym / FS

    # --- transmitter -----------------------------------------------------------------

    def transmit(self, z: torch.Tensor) -> torch.Tensor:
        """z (B, n) complex, mean power 1 -> audio (B, n_sym * symbol) at full scale 1."""
        B, n = z.shape
        n_sym = self.n_symbols(n)
        mask, pv = self.grid(n_sym)
        data = torch.zeros(B, int((~mask).sum()), dtype=torch.complex64, device=self.device)
        data[:, :n] = z
        g = torch.zeros(B, n_sym, self.n_car, dtype=torch.complex64, device=self.device)
        g[:, ~mask] = data                       # fills symbol by symbol, carriers ascending
        g[:, mask] = pv[mask]
        spec = torch.zeros(B, n_sym, self.N // 2 + 1, dtype=torch.complex64, device=self.device)
        spec[..., self.k] = g
        body = torch.fft.irfft(spec, n=self.N, dim=-1)
        body = body * (self.rms * self.N / np.sqrt(2 * self.n_car))
        if self.papr:                            # OfdmModem._reduce_papr
            for _ in range(self.papr_iterations):
                body = torch.clamp(body, -self.clip, self.clip)
                s = torch.fft.rfft(body, dim=-1)
                s = s * self.band_mask
                body = torch.fft.irfft(s, n=self.N, dim=-1)
        sym = torch.cat([body[..., -self.cp:], body], dim=-1)
        return torch.clamp(sym.reshape(B, -1), -self.clip, self.clip)

    # --- channel -----------------------------------------------------------------------

    def _ir_batch(self, B: int) -> torch.Tensor:
        hs = []
        for _ in range(B):
            if not self.measured or self.rng.random() < self.synthetic_share:
                hs.append(synthetic_ir(self.rng))
            else:
                hs.append(self.measured[self.rng.integers(len(self.measured))])
        h = np.stack(hs)[:, 240 - 48:]          # main path at sample 48 (1 ms of pre-echo kept)
        return torch.as_tensor(h, dtype=torch.float32, device=self.device)

    def _filter(self, x: torch.Tensor, response: np.ndarray, n_fft: int) -> torch.Tensor:
        X = torch.fft.rfft(x, n=n_fft, dim=-1)
        return torch.fft.irfft(X * torch.as_tensor(response, dtype=torch.complex64,
                                                   device=self.device), n=n_fft, dim=-1)

    def channel(self, x: torch.Tensor, snr_db: torch.Tensor) -> torch.Tensor:
        """Audio (B, T) -> received audio (B, T + 48: the main path is 48 samples late)."""
        import scipy.signal as sps
        B, T = x.shape
        if self.kind == "air":
            h = self._ir_batch(B)
            n_fft = 1 << int(np.ceil(np.log2(T + h.shape[1])))
            y = torch.fft.irfft(torch.fft.rfft(x, n=n_fft) * torch.fft.rfft(h, n=n_fft), n=n_fft)
            y = y[:, : T + 48]
            power = (y ** 2).mean(dim=1, keepdim=True)      # SNR vs the received power (simulate)
        elif self.kind == "fm":
            fm = npchannel.MODELS["fm"]
            n_fft = 1 << int(np.ceil(np.log2(T + 4096)))
            b, a = npchannel._emphasis_ba(fm.emphasis_tau_s, FS, inverse=False)
            sos = sps.butter(fm.filter_order, fm.band_hz, btype="bandpass", fs=FS, output="sos")
            y = self._filter(x, _freq_response(b, n_fft, a=a), n_fft)
            y = fm.limiter_level * torch.tanh(y / fm.limiter_level)
            y = self._filter(y, _freq_response(sos, n_fft, sos=True), n_fft)
            power = (y ** 2).mean(dim=1, keepdim=True)
            y = y[:, : T + 4096]
        elif self.kind in ("fm_rf", "fm_rf_wide"):
            return self._radio_link(x, snr_db)
        else:
            raise ValueError(self.kind)
        # white noise, SNR in 3 kHz (channel.add_noise)
        n0 = power / (10 ** (snr_db[:, None] / 10) * npchannel.NOISE_REF_BW_HZ)
        y = y + torch.randn_like(y) * torch.sqrt(n0 * FS / 2)
        if self.kind == "fm":
            n_fft = 1 << int(np.ceil(np.log2(y.shape[1] + 4096)))
            a_, b_ = npchannel._emphasis_ba(fm.emphasis_tau_s, FS, inverse=False)
            y = self._filter(y, _freq_response(a_, n_fft, a=b_), n_fft)     # de-emphasis = inverse
            y = self._filter(y, _freq_response(sos, n_fft, sos=True), n_fft)
            # The radio's filters delay the signal (TX + RX band-pass, causal): put the peak
            # of their combined response at sample 48, as the air path's main path, so the
            # same FFT windows apply; the pilots take what is left as a phase slope.
            d = self._fm_delay()
            y = torch.nn.functional.pad(y, (0, max(0, d + T - y.shape[1])))[:, d - 48: d + T]
        return y

    def _radio_link(self, x: torch.Tensor, cnr_db: torch.Tensor) -> torch.Tensor:
        """channel.radio_link + its radios, in torch (differentiable but the noise).
        Audio (B, T) -> (B, T + 48), the main path at sample 48 as the other kinds."""
        import scipy.signal as sps
        rf = npchannel.MODELS[self.kind]
        dev, if_bw = rf.rf
        B, T = x.shape
        pad = 4096
        n_fft = 1 << int(np.ceil(np.log2(T + 2 * pad)))
        b, a = npchannel._emphasis_ba(rf.emphasis_tau_s, FS, inverse=False)
        sos = sps.butter(rf.filter_order, rf.band_hz, btype="bandpass", fs=FS, output="sos")
        y = self._filter(x, _freq_response(b, n_fft, a=a), n_fft)[:, : T + pad]
        y = rf.limiter_level * torch.tanh(y / rf.limiter_level)
        y = self._filter(y, _freq_response(sos, n_fft, sos=True), n_fft)[:, : T + pad]
        # FM: the phase is the running sum of the audio (+-limiter level = +-deviation)
        phase = 2 * np.pi * (dev / rf.limiter_level) * torch.cumsum(y, dim=1) / FS
        z = torch.polar(torch.ones_like(phase), phase)
        n0 = 1.0 / (10 ** (cnr_db[:, None] / 10) * if_bw)          # carrier power 1
        sigma = torch.sqrt(n0 * FS / 2)
        z = z + sigma * torch.complex(torch.randn_like(y), torch.randn_like(y))
        # IF filter: a low-pass with real coefficients on I and Q (full FFT grid)
        if_sos = sps.butter(npchannel._IF_FILTER_ORDER, if_bw / 2, fs=FS, output="sos")
        _, h_if = sps.sosfreqz(if_sos, worN=np.fft.fftfreq(n_fft, 1 / FS), fs=FS)
        z = torch.fft.ifft(torch.fft.fft(z, n=n_fft) * torch.as_tensor(h_if, dtype=torch.complex64,
                                                                       device=self.device))[:, : T + pad]
        # discriminator: the phase step between samples (a click when the noise turns the
        # phasor round the origin)
        d = torch.angle(z[:, 1:] * z[:, :-1].conj()) * FS / (2 * np.pi) * (rf.limiter_level / dev)
        d = torch.nn.functional.pad(d, (1, 0))
        n_fft2 = 1 << int(np.ceil(np.log2(d.shape[1] + pad)))
        a_, b_ = npchannel._emphasis_ba(rf.emphasis_tau_s, FS, inverse=False)
        d = self._filter(d, _freq_response(a_, n_fft2, a=b_), n_fft2)          # de-emphasis
        d = self._filter(d, _freq_response(sos, n_fft2, sos=True), n_fft2)[:, : T + pad]
        # a random clock error: the receiver samples at (1 + ppm) times the rate
        ppm = (torch.rand(B, 1, device=self.device) * 2 - 1) * self.ppm_max
        t = torch.arange(T + pad, device=self.device, dtype=torch.float32)[None, :] * (1 + ppm * 1e-6)
        i0 = t.floor().long().clamp(max=T + pad - 2)
        f = t - i0
        d = torch.gather(d, 1, i0) * (1 - f) + torch.gather(d, 1, i0 + 1) * f
        dl = self._rf_delay()
        return d[:, dl - 48: dl - 48 + T + 48]

    def _rf_delay(self) -> int:
        """Where a pulse comes out of the RF link's linear filters (TX band-pass, IF, RX
        band-pass): their combined impulse response's peak (the FM path between them is
        linear for a small signal)."""
        import scipy.signal as sps
        if not hasattr(self, "_rf_d"):
            rf = npchannel.MODELS[self.kind]
            sos = sps.butter(rf.filter_order, rf.band_hz, btype="bandpass", fs=FS, output="sos")
            if_sos = sps.butter(npchannel._IF_FILTER_ORDER, rf.rf[1] / 2, fs=FS, output="sos")
            imp = np.zeros(8192)
            imp[0] = 1.0
            r = sps.sosfilt(sos, sps.sosfilt(if_sos, sps.sosfilt(sos, imp)))
            self._rf_d = max(int(np.argmax(np.abs(r))), 48)
        return self._rf_d

    def _fm_delay(self) -> int:
        import scipy.signal as sps
        if not hasattr(self, "_fm_d"):
            fm = npchannel.MODELS["fm"]
            sos = sps.butter(fm.filter_order, fm.band_hz, btype="bandpass", fs=FS, output="sos")
            imp = np.zeros(8192)
            imp[0] = 1.0
            r = sps.sosfilt(sos, sps.sosfilt(sos, imp))
            self._fm_d = max(int(np.argmax(np.abs(r))), 48)
        return self._fm_d

    # --- receiver ----------------------------------------------------------------------

    def _track(self, Y: torch.Tensor, mask: torch.Tensor, pv: torch.Tensor) -> torch.Tensor:
        """Undo a clock error's drift (E35). The block average of the pilots below assumes
        one channel for the whole block: true for air's ~1 s, not for narrow's ~10 s, where
        30 ppm moves the FFT window by ~14 samples, a phase slope across the carriers of up
        to ~2.6 rad at the top one. Per symbol, the pilots against the channel of the first
        symbols give the slope (the phase step between pilots 4 carriers apart, summed) and
        a common phase; both are fitted by a straight line over the block (a clock error
        drifts linearly) and removed. Not differentiated: a receiver's measurement."""
        with torch.no_grad():
            n_sym = Y.shape[1]
            obs = torch.where(mask, Y / pv, torch.zeros_like(Y))
            w = min(n_sym, 16)
            H0 = obs[:, :w].sum(dim=1) / mask[:w].sum(dim=0).clamp(min=1)
            r = obs * H0.conj()[:, None, :]                    # 0 where no pilot
            sp = self.m.lay["pilot_spacing"]
            step = (r[..., sp:] * r[..., :-sp].conj()).sum(dim=-1)          # (B, n_sym)
            slope = torch.angle(step) / sp                     # rad per carrier
            s_ax = torch.arange(n_sym, device=Y.device, dtype=torch.float32)
            wt = step.abs()

            def line(v):                                       # weighted straight line over s
                sw, sx, sy = wt.sum(1), (wt * s_ax).sum(1), (wt * v).sum(1)
                sxx, sxy = (wt * s_ax ** 2).sum(1), (wt * s_ax * v).sum(1)
                b = (sw * sxy - sx * sy) / (sw * sxx - sx ** 2).clamp(min=1e-9)
                return ((sy - b * sx) / sw.clamp(min=1e-9))[:, None] + b[:, None] * s_ax[None, :]
            sl = line(slope)
            j = (self.k - self.k[0]).to(torch.float32)          # carrier positions (narrow: no gaps)
            rot = torch.exp(-1j * sl[..., None] * j[None, None, :]).to(torch.complex64)
            common = torch.angle((r * rot).sum(dim=-1))
            c = line(torch.atan2(torch.sin(common), torch.cos(common)))
            return Y * rot * torch.exp(-1j * c[..., None]).to(torch.complex64)

    def receive(self, y: torch.Tensor, n: int, delay: int = 48, track: bool = False):
        """Received audio -> (equalized values (B, n) complex, reliability (B, n) = |H|^2 /
        noise per value, linear). The block starts `delay` samples into y. track: follow
        a sound-card clock error through the block first (E35, see _track)."""
        B = y.shape[0]
        n_sym = self.n_symbols(n)
        mask, pv = self.grid(n_sym)
        idx = (delay + torch.arange(n_sym, device=self.device)[:, None] * self.sym
               + self.cp - self.b + torch.arange(self.N, device=self.device)[None, :])
        Y = torch.fft.rfft(y[:, idx], dim=-1)[..., self.k]
        Y = Y * torch.exp(2j * np.pi * self.k * self.b / self.N).to(torch.complex64)
        if track:
            Y = self._track(Y, mask, pv)
        with torch.no_grad():
            obs = torch.where(mask, Y / pv, torch.zeros_like(Y))
            cnt = mask.sum(dim=0).float()                       # pilot looks per carrier
            H = obs.sum(dim=1) / cnt.clamp(min=1)
            if (cnt == 0).any():                                # short blocks: from neighbours
                Hn = torch.nn.functional.avg_pool1d(torch.view_as_real(H).permute(0, 2, 1),
                                                    9, 1, 4, count_include_pad=False).permute(0, 2, 1)
                H = torch.where(cnt > 0, H, torch.view_as_complex(Hn.contiguous()))
            # Noise from the pilots' scatter. A carrier with one look only: around the
            # channel smoothed over 5 carriers (over-estimates where the channel ripples
            # within 5 carriers: cautious).
            Hs = torch.view_as_complex(torch.nn.functional.avg_pool1d(
                torch.view_as_real(H).permute(0, 2, 1), 5, 1, 2,
                count_include_pad=False).permute(0, 2, 1).contiguous())
            # Carriers with >= 2 looks (every carrier once a transmission has >= 8 symbols,
            # train.MIN_SYMBOLS): the scatter around their own average, unbiased.
            own = torch.where(mask, (obs - H[:, None, :]).abs() ** 2, torch.zeros_like(Y.real))
            res = torch.where(mask, (obs - Hs[:, None, :]).abs() ** 2, torch.zeros_like(Y.real))
            noise = torch.where(cnt >= 2, own.sum(dim=1) / (cnt - 1).clamp(min=1),
                                res.sum(dim=1) / cnt.clamp(min=1))
            seen = (cnt > 0).float()[None, None, :].expand(B, 1, -1)
            num = torch.nn.functional.avg_pool1d((noise * (cnt > 0))[:, None, :], 17, 1, 8)
            den = torch.nn.functional.avg_pool1d(seen, 17, 1, 8)
            noise = (num / den.clamp(min=1e-6))[:, 0]
            floor = 1e-6 * (H.abs() ** 2).mean(dim=1, keepdim=True)
            noise = torch.maximum(noise, 0.1 * noise.median(dim=1, keepdim=True).values) + floor
            rel = (H.abs() ** 2 / noise)
        zeq = Y / H[:, None, :]
        return zeq[:, ~mask][:, :n], rel[:, None, :].expand(-1, n_sym, -1)[:, ~mask][:, :n]
