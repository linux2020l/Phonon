# Related projects: study notes (2026-12)

Notes from reading similar open projects (list: [ROADMAP 8](../ROADMAP.md)). Each: what it
does better, what Phonon does better, what to take, what to measure. Nothing here is
decided: a take becomes a ROADMAP item only with the author's yes.

## 1. secup/ProjectUltra (read 2026-12-06)

C++20, MIT, pre-alpha (v0.6.4.5, 2026-12), ~140 MB repository, developed with AI agents
like Phonon (its own CLAUDE.md, INVARIANTS.md, a replay corpus). An **HF SSB data modem**
between two PC stations: a connection with ARQ, not a broadcast. TCP TNC (ports 8300 /
8301, the interface HF data clients already speak) + an SDL2 GUI with waterfall and
constellation. Linux, macOS, Windows, Raspberry Pi 5. No phone app, no pictures as such
(files), no rooms.

### Numbers (their simulator, SNR = **peak** power over noise in 3 kHz)

| channel | peak SNR | goodput |
|---|---:|---:|
| AWGN | 30 / 20 / 10 / 0 / -10 dB | 6.9 / 5.1 / 1.8 / 0.10 / ~0.02 kbit/s |
| ITU Good (Watterson) | 28 / 20 / 12 / -8 dB | 3.7 / 2.1 / 1.2 / ~0.01 kbit/s |
| ITU Moderate | 25 / 18 dB | 2.2-2.4 / 1.7 kbit/s |

Wideband OFDM: 59 carriers in 2.8 kHz, 41.667 symbols/s, QPSK R1/4 (0.98 kbit/s raw) up
to 64QAM R3/4 (9.6 kbit/s raw); data frames are one long **turbo** codeword, control frames
LDPC. Below that, MC-DPSK and constant-envelope **16-FSK** down to about **-12 dB**; a
500 Hz narrowband OFDM mode (0.17-0.77 kbit/s raw). Goodput includes ARQ and turnarounds.

Against Phonon: our `narrow-*` are 0.5-5.5 kbit/s raw in a similar band, one-way with a
fountain code (no ARQ, no turnarounds). Their table is the first outside reference for
the radio modems; to compare honestly, run ours through the same channel (AWGN + ITU Good
/ Moderate, peak SNR) in `sweep.py`. Their FSK floor of -12 dB is far below what `fsk4`
was built for: worth a look at what that costs in rate (10-20 bit/s).

### What they do that Phonon does not (yet)

1. **PTT drivers** (`src/ptt/`): one interface (`open`, `setKey(On/Off)`, `testCycle`,
   `lastError`) with four kinds: **None** (VOX or the radio keys itself), **Serial**
   (RTS or DTR of a USB-serial port, with an "inverted" option), **CAT** through `rigctld`
   over TCP (127.0.0.1:4532, Hamlib's daemon: hundreds of radios without own code),
   **Hamlib built in**. A "test cycle" button keys the radio briefly from the settings.
   Without a serial port configured they assume VOX.
   -> For Phonon's PTT design (ROADMAP 5): the same split is a good start on the PC
   (VOX, then RTS / DTR, then rigctld). Android needs its own answer (VOX; a USB-serial
   adapter over OTG; an audio tone that keys a simple interface).
2. **PTT / receiver settling measured** (`PTT_SETTLING_ENVELOPE`): a radio that has just
   stopped transmitting is deaf for 100 ms - 2 s; a frame sent into that window loses its
   sync front and is gone. They fixed it with guard delays per radio profile, and a **VOX
   station announces its delay in the handshake**.
   -> For Phonon's one-way sending: the radio's keying delay (and a VOX attack) eats the
   start of the audio. Our repeated preamble and join-in-the-middle make this softer than
   for them, but the PTT design needs a **lead time before the preamble and a tail after
   the postamble**, measured on the real radios. For two-way modems later: the same
   deaf window after each turn.
3. **Radio bench checklist** (`RADIO_BENCH_CHECKLIST`, `tools/radio_passband.py`): two
   radios on dummy loads, data mode, speech processing / EQ / compression off, widest
   filters, ALC not moving, and a **passband measurement**: 60 s of the receiver's own
   noise gives its RX shape; 60 s of band-limited white noise sent through the other radio,
   divided by that, gives the TX shape; the result is a filter for the simulator.
   -> Directly useful for our cable test (ROADMAP 5): measure each Cobra's audio passband
   the same way, feed it into the radio model (E33), check which `narrow-*` carriers
   survive. Our channel test could later show the measured passband.
4. **Per-carrier erasures** for notches and in-band interference, and an **impulse
   blanker** for static crashes before decoding.
   -> To check against what our receiver already does (per-carrier noise weights, E7 /
   DECISIONS D3); the blanker is an idea for SSB / AM noise.
5. **Peak control per mode** (clip to the crest factor each mode can afford: +4-6 dB
   average power at the same PEP). Phonon already has this (DECISIONS B7) and quotes peak
   SNR as an option: nothing new, but it confirms the choice.

### What Phonon does that they do not

- One-way broadcast with a fountain code: any number of receivers, joining in the middle,
  a second transmission completes the first; no connection, no callsign exchange needed.
- Phone + PC with one UI; rooms, near-ultrasound and dense air modems beside the radio
  ones; pictures with a preview of what arrives, voice (Opus), SSTV built in.
- No settings on the receiver.

### Community and process

- README opens with "Looking for alpha testers" (licensed operators, a pair of stations
  that can schedule tests), contact on Discord; the GUI's **Report...** saves a bundle
  (received audio + event log) to send back; recordings replay offline (`ultra_replay`).
  Phonon has the same pieces (Settings -> Report a problem, live_regress). Their README
  shows a performance table with the method next to it, and says "no claim against other
  modems without paired on-air tests": a good example for our README once we measure.
- A possible contact later: both projects look for radio testers; a discussion there
  about PTT timing and the passband method would help both. Only with the author's yes.
- MIT licence: compatible with Phonon's GPL-3.0; code could be reused with attribution.
