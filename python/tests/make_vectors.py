"""Compute the test vectors of PROTOCOL.md 17 by RUNNING the reference code and write
tests/vectors.json (never type a vector in by hand). Run from python/ after a
deliberate format change, review the diff, commit it with the change:

    python tests/make_vectors.py

Each vector: the inputs (fixed, small) and the SHA-256 of the output, plus the first
bytes / samples so a port can see where it differs. Float signals are compared as
round(x * 2^24) (int32): far coarser than float noise (~1e-16), far finer than any real
difference. tests/test_vectors.py checks the library against the file."""
import hashlib
import json
import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from phonon import (analog, doppler, fec, filedata, fountain, header, ldpc,  # noqa: E402
                      modem_fsk, modem_ofdm, packets, sync, ultra)
from phonon.image_codec import Layout  # noqa: E402

OUT = Path(__file__).with_name("vectors.json")
MSG = bytes(range(256)) * 4                      # a fixed byte pattern


def _bytes(b: bytes) -> dict:
    return {"sha256": hashlib.sha256(b).hexdigest(), "len": len(b), "head": b[:16].hex()}


def _signal(x: np.ndarray) -> dict:
    q = np.round(np.asarray(x, float) * (1 << 24)).astype("<i4")
    return {"sha256": hashlib.sha256(q.tobytes()).hexdigest(), "len": len(q),
            "head": [round(float(v), 9) for v in x[:4]]}


def vectors() -> dict:
    v = {}
    v["packet"] = _bytes(packets.build_packet(1, 0xBEEF, 2, 5000, 300, MSG[:113]))
    h = header.Header("air-16qam", "ldpc23", 0, 24, 7, 14, 0xBEEF, Layout(2, 320, 240, 2, 3),
                      30, postamble=True, round=2)
    v["header"] = _bytes(header.encode(h))
    v["rs_codeword"] = _bytes(fec.encode(MSG[:223], 32))
    for name, k in ldpc.CODES.items():
        v[f"ldpc_{name}"] = _bytes(ldpc.encode(MSG[: k // 8], k))
    cws = [fec.encode(MSG[i:i + 223], 32) for i in range(0, 4 * 223, 223)]
    v["interleaved_block"] = _bytes(fec.interleave(cws))
    v["fountain_repair_symbol"] = _bytes(fountain.encode_symbol(
        fountain.split_source(MSG, 113), 0xBEEF, 40))
    for profile, mods in (("narrow", ("bpsk", "qpsk", "16qam")), ("room", ("qpsk",)),
                          ("air", ("16qam", "1024qam")), ("ultra", ("qpsk",))):
        for mod in mods:
            m = modem_ofdm.OfdmModem(modem_ofdm.PROFILES[profile], mod, None)
            v[f"ofdm_{profile}_{mod}"] = _signal(m.modulate_block(MSG[:510]))
    from phonon.modem import get_modem
    v["ofdm_air_1024qam_lo64"] = _signal(get_modem("air-1024qam-lo64").modulate_block(MSG[:510]))
    v["fsk4_block"] = _signal(modem_fsk.modulate(MSG[:64]))
    v["header_fsk4"] = _signal(header.modulate(h, fast=False))
    # the air header (v8): its 1173-byte block (29 copies + zeros), and that block as
    # air BPSK without PAPR reduction (as the other OFDM vectors)
    _, n_air, copies = header._air()
    air_block = (header.encode(h) * copies).ljust(n_air, b"\0")
    v["header_air_block"] = _bytes(air_block)
    v["header_air"] = _signal(modem_ofdm.OfdmModem(modem_ofdm.PROFILES["air"], "bpsk", None)
                              .modulate_block(air_block))
    v["preamble_robust"] = _signal(sync.make_preamble(48000, False))
    v["preamble_fast"] = _signal(sync.make_preamble(48000, True))
    v["wrapped_file"] = _bytes(filedata.wrap(b"hello, world\n" * 20, "hello.txt", text=True))
    meta = analog.Meta(False, 56, 32, tuple(range(40, 58)))
    v["analog_meta_frame"] = _bytes(analog._meta_coded(meta))
    is_train, known = analog._training(64, 1173)
    v["analog_training"] = _signal(np.concatenate([known[is_train].real.ravel(),
                                                   known[is_train].imag.ravel()]))
    v["analog_blocks"] = {"n_sym": [56, 72, 120, 168, 250],
                          "blocks": [analog._blocks(n) for n in (56, 72, 120, 168, 250)]}
    t = np.arange(4800) / 48000
    base = 0.3 * np.sin(2 * np.pi * 1000 * t) + 0.2 * np.sin(2 * np.pi * 2500 * t)
    v["ultra_shift_up"] = _signal(ultra.shift_up(base))
    v["pilot_air"] = _signal(doppler.pilot(4800, doppler.AIR_PILOT_HZ))
    # PROTOCOL 5 "Which": the header kind every modem sends (normative; TX-7 moved room
    # to the air kind), plus custom bands on both sides of the fast header's band
    from phonon import modem as _modem, pipeline
    kind = {False: "robust", True: "fast", header.AIR: "air"}
    names = list(_modem.MODEMS) + ["narrow-16qam@1000-2000", "narrow-16qam@400-2600",
                                    "air-qpsk@300-20000", "room-qpsk@800-6000", "room-16qam@300-3000"]
    v["header_kind"] = {n: kind[pipeline.uses_fast_header(n)] for n in names}
    return v


if __name__ == "__main__":
    OUT.write_text(json.dumps(vectors(), indent=1, sort_keys=True) + "\n", encoding="utf-8")
    print(f"wrote {OUT}")
