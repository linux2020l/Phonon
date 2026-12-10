"""DESIGN E37: the loss budget table from core/phonon-core/examples/loss_budget.rs's CSVs.

Reads out/e37/part_b.csv (the code + demapper on ideal points), out/e37/part_a.csv (the
OFDM block: real / ppm0 / genie / nopapr) and out/sweeps/b15/fec.csv (the whole system,
B15), and splits each modem's gap between E36's per-carrier threshold and the BICM bound:

  gap = code + phy + system + criterion + cp
  code      part B threshold - bound (finite LDPC, min-sum, max-log, byte layout)
  phy       part A ppm0 threshold - part B (pilots, channel estimate, PAPR, clipping);
            "est" = ppm0 - genie of it (the channel estimate's noise)
  system    B15 codeword-failure 5 % (3 kHz) - part A ppm0 (3 kHz): sync, header, clock
            estimate, Doppler pilot and dewarper, second pass ...
  criterion B15 "every picture decoded" (2 dB steps, 2 trials) - its 5 % point
  cp        the cyclic prefix's energy, which B15's per-carrier conversion counted as signal

Run: python lab/experiments/e37_budget.py  (seconds) -> out/e37/budget.md and the table.
"""
import collections
import csv
import math

import phonon

OUT = phonon.ROOT / "out" / "e37"
FER = 0.05


def crossing(pts, target=FER):
    pts = sorted(pts)
    for (s0, f0), (s1, f1) in zip(pts, pts[1:]):
        if f0 >= target > f1:
            l0, l1, lt = math.log(max(f0, 1e-4)), math.log(max(f1, 1e-4)), math.log(target)
            return s0 + (s1 - s0) * (l0 - lt) / (l0 - l1)
    return None


def main():
    b = collections.defaultdict(list)
    for r in csv.DictReader(open(OUT / "part_b.csv")):
        b[r["modulation"]].append((float(r["snr_db"]), float(r["fer"])))
    code = {m: crossing(p) for m, p in b.items()}

    a = collections.defaultdict(list)          # (modem, config) -> (cell, 3k, fer)
    for r in csv.DictReader(open(OUT / "part_a.csv")):
        if r["snr_cell_db"]:
            a[r["modem"], r["config"]].append((float(r["snr_cell_db"]), float(r["snr_3k_db"]), float(r["fer"])))

    def thr(modem, cfg):
        p = a.get((modem, cfg))
        if not p:
            return None, None
        c = crossing([(x[0], x[2]) for x in p])
        return (c, None) if c is None else (c, c - (p[0][0] - p[0][1]))

    s = collections.defaultdict(list)
    for r in csv.DictReader(open(phonon.ROOT / "out/sweeps/b15/fec.csv")):
        s[r["modem"]].append((float(r["snr_db"]), float(r["cw_fail_rate"]), float(r["image_ok_rate"])))

    # the BICM bound and the offsets, as loss_budget.rs prints them
    bound = {"bpsk": -2.80, "qpsk": 0.21, "16qam": 7.93, "64qam": 12.70, "256qam": 17.25,
             "1024qam": 21.69, "4096qam": 26.07}
    cp = {"narrow": 10 * math.log10(2304 / 1920), "air": 10 * math.log10(4800 / 3840)}

    head = "| modem | bound | code | phy (est) | clock 30 ppm | system | criterion | cp | total | B15 per carrier |"
    lines = [head, "|" + "---|" * 10]
    for modem in sorted({m for m, _ in a}, key=lambda m: (m.split("-")[0], list(bound).index(m.split("-")[1]))):
        prof, mod = modem.split("-")
        t0, t0_3k = thr(modem, "ppm0")
        tg, _ = thr(modem, "genie")
        tr, _ = thr(modem, "real")
        c = code[mod] - bound[mod]
        phy = None if t0 is None else t0 - code[mod]
        est = None if (t0 is None or tg is None) else t0 - tg
        clock = "fails" if tr is None else f"{tr - t0:+.1f}"
        sw = s.get(modem)
        system = crit = total = per_car = None
        if sw and t0_3k is not None:
            cw5 = crossing([(x[0], x[1]) for x in sw])
            ok = next((x[0] for x in sorted(sw) if x[2] == 1.0), None)
            if cw5 is not None and ok is not None:
                system, crit = cw5 - t0_3k, ok - cw5
                per_car = ok + (t0 - t0_3k) + cp[prof]
                total = per_car - bound[mod]
        f = lambda v: "-" if v is None else f"{v:.1f}"
        lines.append(f"| {modem} | {bound[mod]:.1f} | {c:.1f} | {f(phy)} ({f(est)}) | {clock} | {f(system)} | "
                     f"{f(crit)} | {cp[prof]:.1f} | {f(total)} | {f(per_car)} |")
    text = "\n".join(lines)
    (OUT / "budget.md").write_text(text + "\n", encoding="utf-8")
    print(text)


if __name__ == "__main__":
    main()
