"""Late-echo canceller for OFDM (receiver only; DESIGN E26, RX-9).

Why: E25 found that on the live air-1024qam channel the receiver's error IS the room's
echo beyond the cyclic prefix (energy after the 18 ms usable prefix: -27 dB): the echo
alone, without any noise, leaves the receiver the same SNR as the recording, in every
band. Such an echo carries the previous symbol into the FFT window of the next one, on
every carrier at once, so no per-carrier channel estimate can remove it. But it is linear
and deterministic: the sent signal through the room's long impulse response.

How (all on the recording's own timeline, nothing in the transmitter changes):
  1. x_hat = the transmitter's audio rebuilt from the receiver's own decisions: every
     block's demodulated bytes through modulate_block (scrambler, pilots, prefix and
     PAPR clipping exactly as sent), placed where the block was found (start + its
     measured timing, the clock ratio).
  2. h = the room's impulse response from x_hat to the recording (H1 estimate: Welch
     cross-spectrum over the segment, ECHO_TAPS long), only from blocks that mostly
     decoded (their decisions are right).
  3. The part of h beyond the window's tolerance (later than the usable prefix minus
     ECHO_MARGIN) through x_hat is subtracted from a COPY of the recording.
What is left is the early channel only, which the existing receiver handles (it
estimates the channel again from the pilots of the cleaned audio).

Decision errors barely matter: the echo is already -27 dB, and a wrong 1024QAM decision
is a near neighbour, so x_hat's error (~-30 dB) leaves ~-57 dB. Removing a little more of
h than needed (the margin) is harmless too: it is removed from pilots and data alike.

Safety: the pipeline uses the cleaned audio only as one more try of the second pass for
the codewords that are still lost, and keeps a codeword only if LDPC converged AND the
packet's CRC-32 matches (pipeline._add_codeword); nothing that decoded is ever replaced.
The original audio is never modified.
"""
from __future__ import annotations

import numpy as np

from .doppler import read_sinc

# Impulse response taps estimated (200 ms; E25: 50-100 ms still -37 dB) and taps before
# the main path (the receiver's timing is the pilots' phase slope, not the first path).
ECHO_TAPS = 9600
ECHO_PRE = 256
# Subtract from this many samples (1 ms) BEFORE the window's tolerance on: the block
# timing scatters by a few samples, and an early tap removed is harmless (see above).
ECHO_MARGIN = 48
# Too little audio for a usable impulse response estimate: skip (Welch segments of at
# least 2 x (ECHO_TAPS + ECHO_PRE), at least 3 of them).
_MIN_SEG = 2 * (ECHO_TAPS + ECHO_PRE)


def _nperseg(n: int) -> int | None:
    seg = 1 << int(np.floor(np.log2(max(n // 3, 1))))
    seg = min(seg, 32768)
    return seg if seg >= _MIN_SEG else None


def rebuild(modem, blocks, n_out: int, offset: int, df: float = 0.0):
    """x_hat on the recording's timeline: blocks = [(start, clock ratio or None,
    DemodResult)], the audio from sample `offset` on, n_out samples."""
    from scipy.signal import hilbert
    x_hat = np.zeros(n_out)
    for start, ratio, d in blocks:
        x = modem.modulate_block(d.data)
        r = ratio or 1.0
        n = len(x)
        c = n / 2
        # The measured timing is the block's centre (the phase slope over all its
        # symbols); the clock drift stretches the block around it.
        t0 = start - offset + d.timing_offset
        lo = max(int(np.floor(t0 + c - c * r)) - 16, 0)
        hi = min(int(np.ceil(t0 + c + c * r)) + 16, n_out)
        if hi <= lo:
            continue
        t = np.arange(lo, hi)
        x_hat[lo:hi] += read_sinc(x, c + (t - t0 - c) / r)
    if df:
        # The recording still has the frequency offset the demodulator removes.
        t = np.arange(n_out) / 48000
        x_hat = np.real(hilbert(x_hat) * np.exp(2j * np.pi * df * t))
    return x_hat


def impulse_response(x_hat, y, band_hz, notch_hz=None):
    """H1 estimate of x_hat -> y as taps -ECHO_PRE .. ECHO_TAPS - 1 (None: too short)."""
    from scipy.signal import csd, welch
    seg = _nperseg(len(y))
    if seg is None:
        return None
    f, pxy = csd(x_hat, y, 48000, nperseg=seg)         # scipy: E[conj(X) Y]
    _, pxx = welch(x_hat, 48000, nperseg=seg)
    use = (f >= band_hz[0]) & (f <= band_hz[1])
    if notch_hz is not None:                            # the Doppler pilot's tone: not ours
        use &= (f < notch_hz[0]) | (f > notch_hz[1])
    H = np.where(use & (pxx > 0), pxy / np.where(pxx > 0, pxx, 1.0), 0)
    h = np.fft.irfft(H, n=seg)
    return np.roll(h, ECHO_PRE)[: ECHO_PRE + ECHO_TAPS]


def cancel(samples, blocks, fit_blocks, modem, block_samples: int, df: float = 0.0):
    """(offset, cleaned copy of samples[offset:offset + len]) or None.

    blocks: [(start, ratio, DemodResult)] of the segment, all of them (their echo is
    subtracted); fit_blocks: the ones whose decisions are trusted (impulse response)."""
    from scipy.signal import fftconvolve
    if not fit_blocks or not hasattr(modem, "profile"):
        return None
    p = modem.profile
    a = max(0, int(min(s for s, _, _ in blocks)) - ECHO_TAPS)
    b = min(len(samples), int(max(s for s, _, _ in blocks)) + block_samples + ECHO_TAPS)
    if b - a < 3 * _MIN_SEG:
        return None
    y = np.asarray(samples[a:b], dtype=float)
    x_fit = rebuild(modem, fit_blocks, len(y), a, df)
    band = (float(modem.carriers[0] * p.spacing_hz) - 50, float(modem.carriers[-1] * p.spacing_hz) + 50)
    h = impulse_response(x_fit, y, band, getattr(p, "notch_hz", None))
    if h is None:
        return None
    late = h.copy()
    late[: ECHO_PRE + p.cp - p.backoff - ECHO_MARGIN] = 0
    x_all = x_fit if len(blocks) == len(fit_blocks) else rebuild(modem, blocks, len(y), a, df)
    echo = fftconvolve(x_all, late)[ECHO_PRE: ECHO_PRE + len(y)]
    return a, y - echo
