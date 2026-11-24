"""Bridge between the Kotlin app and the imgsound package (run by Chaquopy).

Kotlin calls these functions; they take and return plain values (str, bytes,
numbers, lists, dicts) so the Kotlin side needs no knowledge of numpy.
"""

import platform
import time

import numpy as np


def self_test() -> str:
    """Toolchain check: versions + a short transmit -> receive loopback."""
    import scipy

    from imgsound import pipeline
    t0 = time.time()
    payload = bytes(range(256)) * 4
    params = pipeline.ProtocolParams(modem="room-16qam")
    tx = pipeline.transmit(payload, params=params)
    r = pipeline.receive(tx)
    return (f"Python {platform.python_version()}, numpy {np.__version__}, "
            f"scipy {scipy.__version__}\n"
            f"loopback {params.modem}: {'OK' if r.ok and r.payload == payload else 'FAILED'}, "
            f"{len(tx) / 48000:.1f} s of audio in {time.time() - t0:.1f} s")
