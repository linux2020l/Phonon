"""Implementation versions of the transmitter and the receiver (docs/VERSIONS.md).

Not the on-air format: that is header.VERSION (the protocol version every receiver
checks). These say which BEHAVIOUR produced or decoded a signal:
  TX_VERSION  what the transmitter sends with a given header version (pilot, postamble,
              PAPR targets, lead-in tone, ... : transmitter policy and format together)
  RX_VERSION  how the receiver decodes (channel estimate, clock, soft bits, passes, ...)
A change that alters the sent audio bumps TX_VERSION; a change that alters what the
receiver decodes from the same audio bumps RX_VERSION (checked with the core's
stream_regress, RULES.md 2).
Names are given by the author (docs/VERSIONS.md); until then only the numbers.

APP_VERSION is the program's own version (the apps: their features, UI, platform), shown
with TX / RX on both apps ("Phonon v0.2 · TX-7 · RX-15 · Rust core"). Its one home is the
file VERSION in the repository root: the Gradle builds read it (versionName, the PC
installer's version) and so does this module (the modem table, make_modem_table.py).
"""
from pathlib import Path

APP_VERSION = (Path(__file__).resolve().parents[2] / "VERSION").read_text(encoding="utf-8").strip()
TX_VERSION = "TX-7"
RX_VERSION = "RX-15"


def label(engine: str = "") -> str:
    """'Phonon v0.2 · TX-7 · RX-14' (+ ' · ' + engine): the apps' title line."""
    return f"Phonon v{APP_VERSION} · {TX_VERSION} · {RX_VERSION}" + (f" · {engine}" if engine else "")
