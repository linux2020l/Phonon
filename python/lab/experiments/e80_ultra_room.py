"""E80: the ultra-room modems against the plain ultra ones in measured rooms.

The core end to end (the apps' transmitter -> run 31's ultrasonic impulse response -> white
noise -> the stream receiver), still or moving +-5 cm at 1 Hz (E66): OFDM with a 1000-byte
file (E78's case), M-FSK with E77's short text. Prints how many of TRIALS decode at each
SNR (3 kHz, average).

    & $py lab/experiments/e80_ultra_room.py [TRIALS] > ../out/e80/run.txt
"""
import sys
from multiprocessing import Pool
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import e77_room_ultra as e77  # noqa: E402
import e78_room_ofdm as e78  # noqa: E402

# modems compared with each other, the SNRs still / moving
ROWS = [(["ultra-bpsk", "ultra-room-bpsk"], [3, 6, 9, 12, 16], [6, 9, 12, 16, 25]),
        (["ultra-qpsk", "ultra-room-qpsk"], [6, 9, 12, 16, 25], [9, 12, 16, 20, 30]),
        (["ultra-16qam", "ultra-room-16qam"], [16, 20, 25, 30], [20, 30]),
        (["ultra-fsk64", "ultra-room-fsk64"], [-12, -9, -6, -3, 0], [-9, -6, -3, 0, 6])]
PLACES = ["touching", "2-3 m", "3 rooms"]


def job(a):
    modem, place, moving, snr, trials = a
    if "fsk" in modem:
        r = e77.case((modem, place, moving, snr, trials))
        return a, r[1]
    return a, e78.case((modem, place, False, snr, trials, None, moving))[1]


def main():
    trials = int(sys.argv[1]) if len(sys.argv) > 1 else 6
    jobs = [(m, p, mv, s, trials) for ms, still, move in ROWS for m in ms for p in PLACES
            for mv in (False, True) for s in (move if mv else still)]
    with Pool() as pool:
        got = dict(pool.imap_unordered(job, jobs))
    print(f"decoded of {trials}")
    for ms, still, move in ROWS:
        for p in PLACES:
            for mv in (False, True):
                snrs = move if mv else still
                print(f"{p:9s}{'moving' if mv else 'still':7s} SNR {snrs}")
                for m in ms:
                    print(f"    {m:18s}" + " ".join(f"{got[(m, p, mv, s, trials)]:2d}" for s in snrs))


if __name__ == "__main__":
    main()
