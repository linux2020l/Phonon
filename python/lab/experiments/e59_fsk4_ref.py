"""E59's reference: today's fsk4 under the same conditions as e59_chirp.py (one ldpc12
codeword = a 127-byte payload, genie timing and frequency offset, the same channels and
search). The core's own fsk4 data block (scrambled) and its LDPC decoder.
Run from python/:  & $py lab/experiments/e59_fsk4_ref.py"""
import sys
import zlib
from multiprocessing import Pool

import numpy as np

sys.path.insert(0, ".")
sys.path.insert(0, "lab/experiments")
from phonon import channel  # noqa: E402
import e59_chirp as e  # noqa: E402

FS = 48000


def trial(ch: str, snr: float, seed: int) -> bool:
    import phonon_core as core
    rng = np.random.default_rng(seed)
    payload = rng.bytes(e.PAYLOAD)
    cw = core.ldpc_encode(payload, e.FEC)
    lead = np.zeros(FS // 4)
    x = np.concatenate([lead, np.asarray(core.fsk_modulate(cw, False)), lead])
    model = e.channels()[ch]
    y = channel.simulate(x, model, FS, snr, rng)
    d = e.genie_delay(x, channel.frequency_shift(y, -model.freq_offset_hz, FS) if model.freq_offset_hz else y, FS)
    y = np.concatenate([y[d:], np.zeros(FS)])
    r = core.fsk_demodulate_block(y.tolist(), len(lead), len(cw), False, model.freq_offset_hz)
    if r is None:
        return False
    llr = np.clip(np.asarray(r[3][:2040]), -50, 50)
    return core.ldpc_decode(llr.tolist(), e.FEC)[0] == payload


def threshold(args):
    ch, n = args
    seed0 = zlib.crc32(f"fsk4 {ch}".encode()) % 100000 * 1000

    def passes(snr):
        bad = 0
        for k in range(n):
            bad += not trial(ch, snr, seed0 + int(snr * 10) * 50 + k)
            if bad > n // 10:
                return False
        return True

    guess = 0.0 if ch.startswith("hf") else -4.0
    snr = guess
    if passes(snr):
        while snr > guess - 15 and passes(snr - 1):
            snr -= 1
        return ch, snr
    while snr < guess + 25:
        snr += 1
        if passes(snr):
            return ch, snr
    return ch, None


if __name__ == "__main__":
    import phonon_core as core
    assert trial("ideal", 40, 1), "fsk4 round trip"
    rate = 1016 / (len(core.fsk_modulate(bytes(255), False)) / FS)
    with Pool(7) as pool:
        res = dict(pool.map(threshold, [(ch, 20) for ch in e.channels()]))
    print(f"fsk4, 127 bytes in one ldpc12 codeword: {rate:.0f} bit/s of payload")
    for ch, v in res.items():
        print(f"  {ch:13s} {v}")
