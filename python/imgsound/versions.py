"""Implementation versions of the transmitter and the receiver (docs/VERSIONS.md).

Not the on-air format: that is header.VERSION (the protocol version every receiver
checks). These say which BEHAVIOUR produced or decoded a signal:
  TX_VERSION  what the transmitter sends with a given header version (pilot, postamble,
              PAPR targets, lead-in tone, ... : transmitter policy and format together)
  RX_VERSION  how the receiver decodes (channel estimate, clock, soft bits, passes, ...)
A change that alters the sent audio bumps TX_VERSION; a change that alters what the
receiver decodes from the same audio bumps RX_VERSION (checked with live_regress.py).
Names are given by the author (docs/VERSIONS.md); until then only the numbers.
"""
TX_VERSION = "TX-5"
RX_VERSION = "RX-10"
