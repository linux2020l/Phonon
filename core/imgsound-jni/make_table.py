"""Write core/imgsound-jni/src/table.json: the texts and numbers the app shows about the
modems (labels, descriptions, hints, size limits, TX / RX versions), taken from the Python
reference by running it. The JNI layer embeds the file; tests/test_core.py fails when it
is out of date. Run from python/ after changing a modem, a hint or a version:

    & $py ../core/imgsound-jni/make_table.py
"""
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "python"))   # the imgsound package
from imgsound import analog, filedata, modem as modem_lib, pipeline, versions
from imgsound.modem import MODEMS, get_modem

OUT = Path(__file__).with_name("src") / "table.json"
RANK_BYTES = 4000          # android_bridge.RANK_BYTES: modems ranked by airtime for 4 kB


def info_text(modem: str) -> str:
    """android_bridge.modem_info"""
    if analog.is_analog(modem):
        return (f"{get_modem(modem).description}\nNo FEC, no packets: the quality slider sets "
                "the % of the picture's detail sent (airtime grows with it)")
    p = pipeline.ProtocolParams(modem=modem)
    return (f"{get_modem(modem).description}\nFEC by default: {pipeline.default_fec(modem)}, "
            f"{'fast' if p.fast_header else 'robust'} header, depth {p.interleave_depth}, "
            f"repair {p.repair_fraction:.0%}"
            + (f"\n{pipeline.modem_hint(modem)}" if pipeline.modem_hint(modem) else ""))


def table() -> dict:
    ranked = sorted((pipeline.ProtocolParams(modem=m).airtime_s(RANK_BYTES), m) for m in MODEMS)
    choices = [[m, f"{m}  ({get_modem(m).bit_rate / 1000:.1f} kbit/s, ~{t:.0f} s/4 kB)"] for t, m in ranked]
    choices += [[m, f"{m}  (ANALOG, experimental; quality = % of detail)"] for m in analog.ANALOG_MODEMS]
    modems = {}
    for m in list(MODEMS) + list(analog.ANALOG_MODEMS):
        warn, hard = filedata.limits(m) if not analog.is_analog(m) else (0, 0)
        modems[m] = {"info": info_text(m), "description": get_modem(m).description,
                     "band": modem_lib.supports_band(m), "analog": analog.is_analog(m),
                     "warn": warn, "hard": hard}
    return {"app_version": versions.APP_VERSION, "tx_version": versions.TX_VERSION,
            "rx_version": versions.RX_VERSION,
            "choices": choices, "modems": modems}


if __name__ == "__main__":
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps(table(), indent=1, sort_keys=True) + "\n", encoding="utf-8")
    print(f"wrote {OUT}")
