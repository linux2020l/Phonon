"""E27: save the room impulse responses E25 measured on the 2026-11-27 morning recordings
(laptop left speaker -> S23+, full band 300-20000 Hz) for the training channel.

The probe responses in out/hwtest/ir/ are useless above 16 kHz except run11 (the older
probe swept only to 16 kHz: -35..-60 dB there), so the air channel uses run11, these five
and synthetic rooms.

    python experiments/e27_deepjscc/save_irs.py    # ~1 min (imgsound venv) -> out/e27/irs/
"""
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE.parents[1]))
OUT = HERE.parents[2] / "out" / "e27" / "irs"
GOOD = [0, 2, 3, 5, 6]          # the runs E25 could align (response decays below -35 dB)


def one(i):
    import e23_bit_loading as e23
    import e25_receiver_headroom as e25
    from imgsound import pipeline
    run = e23.RUNS[i]
    x = pipeline.transmit(np.random.default_rng(42).bytes(30000),
                          params=pipeline.ProtocolParams(modem=e23.MODEM, interleave_depth=run[3]))
    _, h, _, _ = e25._align(x, e23.run_audio(run))
    k = int(np.argmax(np.abs(h)))
    out = np.zeros(14400)                      # probe.py's layout: main path at sample 240
    seg = h[max(k - 240, 0): k - 240 + 14400]
    out[240 - min(k, 240): 240 - min(k, 240) + len(seg)] = seg
    out /= np.max(np.abs(out))
    np.save(OUT / f"e25_{i}.npy", out)
    e = out ** 2
    return run[2], 10 * np.log10(e[240 + 864:].sum() / e.sum())


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    with ProcessPoolExecutor(len(GOOD)) as ex:
        for label, late in ex.map(one, GOOD):
            print(f"{label:20} energy beyond 18 ms {late:.1f} dB")
