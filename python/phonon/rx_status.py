"""Receiver status for a display: a row of lamps (like EasyPAL's Sync column) and an SNR
bar, shared by the desktop GUI and the Android app so both show the same thing.

Lamps, left to right, each says how far reception got:
    input     sound is coming in, not clipped
    pilot     a Doppler pilot is being followed (air 7 kHz / ultra 17.2 kHz modems only)
    preamble  the start of a transmission was found
    header    its settings were read (modem, FEC, ...)
    data      share of codewords decoded in the newest block
    picture   the picture / file: complete, growing, or lost
State of a lamp: "off" (grey: not (yet) there), "ok" (green), "warn" (yellow), "bad" (red).

SNR bar: the newest block's SNR (Es/N0 per carrier, dB: modem.DemodResult.snr_db) and what
the transmission's modulation + FEC needs to decode (need_db): above the mark = margin.

Not normative: display only. Feed it every receiver event (event()), and poll lamps()
with the input level and StreamReceiver.pilot_locked.
"""
from __future__ import annotations

from . import crypto, filedata, image_codec
from .modem import base_modulation, split_band

# Displayed SNR at the first-pass decoding threshold (half the codewords of a block decode)
# with each modulation's default LDPC rate: BPSK / QPSK 1/2, the rest 2/3. From live room
# recordings (DESIGN E29, 2026-11-29) where they exist: 16QAM needs ~2 dB MORE than on AWGN
# (DESIGN E21: 9.2), the dense ones 3-4 dB LESS (AWGN 24.0 / 30.1 / 36.0: the displayed SNR
# is the pilots' view, which a dense modem's data beats). BPSK / QPSK: AWGN, no live edge yet.
# The second pass and the fountain code complete a transmission below this (E29: 64QAM
# completed at 1 dB under its mark with a tenth of its codewords decoded in the first pass).
_NEED_DEFAULT = {"bpsk": -1.5, "qpsk": 1.7, "16qam": 11.0, "64qam": 19.0, "256qam": 21.0,
                 "1024qam": 27.0, "4096qam": 32.5}
_DEFAULT_RATE = {"bpsk": "ldpc12", "qpsk": "ldpc12"}            # others: ldpc23
# Other code rates, relative to rate 2/3 (rough: the LDPC thresholds' spacing).
_RATE_DB = {"ldpc12": -2.5, "ldpc23": 0.0, "ldpc": 3.5, "rs": 1.0}

DATA_OK = 0.9     # share of codewords decoded in a block for a green "data" lamp
DATA_WARN = 0.5   # ... for yellow; below: red
INPUT_SILENT_DB = -55.0
INPUT_CLIP_DB = -1.0
INPUT_HOT_DB = -3.0


def need_db(modem: str, fec: str) -> float | None:
    """SNR (dB, as DemodResult.snr_db) the modem + FEC needs to decode; None = no
    estimate (FSK, analog)."""
    mod = base_modulation(modem)       # an uneven modem: its main one (needs a bit less)
    if mod not in _NEED_DEFAULT:
        return None
    default = _DEFAULT_RATE.get(mod, "ldpc23")
    return _NEED_DEFAULT[mod] + _RATE_DB.get(fec, 0.0) - _RATE_DB[default]


class RxStatus:
    LAMPS = ("input", "pilot", "preamble", "header", "data", "picture")

    def __init__(self):
        self.reset()

    def reset(self) -> None:
        """Forget the transmission (a new one starts)."""
        self.preamble = "off"
        self.header = "off"
        self.data = "off"
        self.picture = "off"
        self.snr_db: float | None = None
        self.need_db: float | None = None
        self.modem = ""
        self.block_text = ""
        self._finished = False
        self.layout = None            # the picture's / file's layout, from the first header
        self.objects: dict[int, list] = {}   # obj -> [set of ESIs, K, solved]
        self.file: tuple | str | None = None   # (name, size) from the file's start, or "sealed"
        self.image_id: int | None = None      # the transmission's picture / file (its header)

    def event(self, kind: str, **d) -> None:
        """Every event of stream.StreamReceiver / pipeline.receive, as it comes."""
        if kind == "preamble":
            h = d.get("header")
            if self._finished and getattr(h, "postamble", False):
                return                    # the END of the transmission just shown (its postamble)
            # the next transmission: start the row again. Also when ANOTHER picture starts
            # before the last one ended (no done: cut off, or its end not heard): its lamps
            # must not stay (the author, 2026-11-29)
            new_id = getattr(h, "image_id", None)
            if self._finished or (new_id is not None and self.image_id is not None and new_id != self.image_id):
                self.reset()
            if new_id is not None:
                self.image_id = new_id
            self.preamble = "ok"
            if self.layout is None and getattr(h, "layout", None) is not None:
                self.layout = h.layout
            if d.get("header") is not None:
                self.header = "ok"
            elif self.header != "ok":
                self.header = "bad"       # heard the start, could not read its header
        elif kind == "block":
            ok, n = d["ok"], max(d["n"], 1)
            share = ok / n
            self.data = "ok" if share >= DATA_OK else "warn" if share >= DATA_WARN else "bad"
            self.snr_db = d.get("snr_db")
            self.modem = d.get("modem", "")
            self.need_db = need_db(self.modem, d.get("fec", ""))
            self.block_text = f"block {d['block']}: {ok}/{n} codewords"
            if self.picture == "off":
                self.picture = "warn"     # something is arriving
        elif kind in ("packet", "partial", "analog_progress"):
            if self.picture in ("off", "bad"):
                self.picture = "warn"
            if kind == "packet":
                o = self.objects.setdefault(d["obj"], [set(), 0, False])
                o[0].add(d["esi"])
                o[1] = d["k"]
            elif (kind == "partial" and d["obj"] == 0 and self.file is None and self.layout is not None
                  and self.layout.mode == image_codec.LAYOUT_FILE):
                seen = filedata.peek(d["data"])
                self.file = (seen[0], seen[1]) if seen else "sealed" if crypto.is_sealed(d["data"]) else None
        elif kind == "object":
            self.objects.setdefault(d["obj"], [set(), 0, False])[2] = True
        elif kind == "layout":
            self.layout = d["layout"]
        elif kind == "done":
            r = d.get("result")
            self.picture = "ok" if r is not None and r.ok else "bad"
            self._finished = True

    def input_state(self, peak_db: float | None) -> str:
        if peak_db is None or peak_db < INPUT_SILENT_DB:
            return "off"
        if peak_db >= INPUT_CLIP_DB:
            return "bad"
        return "warn" if peak_db >= INPUT_HOT_DB else "ok"

    def lamps(self, peak_db: float | None, pilot_locked: bool) -> dict:
        """{lamp: state} for the display, plus "snr_db", "need_db", "modem", "text"."""
        return {"input": self.input_state(peak_db),
                "pilot": "ok" if pilot_locked else "off",
                "preamble": self.preamble, "header": self.header,
                "data": self.data, "picture": self.picture,
                "snr_db": self.snr_db, "need_db": self.need_db, "modem": self.modem,
                "text": self.text(), "progress": self.progress()}

    def progress(self) -> str:
        """What is arriving and how far: the picture's size as a preset name ("720p ·
        960×720") or the file's name and size, then the packets against the K of the parts
        seen so far ("packets 68 of 134 needed", "parts 2 of 5"), or "complete". Empty
        before the first header."""
        lay = self.layout
        if lay is None:
            return ""
        if lay.mode == image_codec.LAYOUT_FILE:
            f = self.file
            out = ("encrypted file" if f == "sealed" else f"{f[0]} · {filedata.describe_size(f[1])}"
                   if f else "file")
        else:
            w, h = lay.width, lay.height
            name = image_codec.size_name(w, h)
            out = f"{name} · {w}×{h}" if name else f"{w}×{h} · {w * h / 1e6:.1f} Mpx"
        if not self.objects:
            return out
        n_obj = lay.n_objects
        done = sum(o[2] for o in self.objects.values())
        if done >= n_obj:
            return out + " — complete"
        got = sum(o[1] if o[2] else min(len(o[0]), o[1]) for o in self.objects.values())
        need = sum(o[1] for o in self.objects.values())
        out += f" — packets {got} of {need} needed"
        return out + (f", parts {done} of {n_obj}" if n_obj > 1 else "")

    def text(self) -> str:
        """One line under the bar: SNR, need, margin and the newest block."""
        if self.snr_db is None:
            return self.block_text
        s = f"SNR {self.snr_db:.1f} dB"
        if self.need_db is not None:
            s += f" (needs ~{self.need_db:.0f} for {split_band(self.modem)[0]}: margin " \
                 f"{self.snr_db - self.need_db:+.1f})"
        return s + (f"; {self.block_text}" if self.block_text else "")
