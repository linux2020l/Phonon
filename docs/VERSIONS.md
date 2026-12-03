# Versions and checkpoints

Three things have versions, kept apart on purpose (and the program itself: `APP_VERSION`
in `phonon/versions.py`, its features, UI and platform, shown with them on both apps as
**Phonon v0.2 · TX-7 · RX-14 · Rust core**; the Android versionName comes from it):

- **Protocol** (the on-air format): `header.VERSION`, sent in every header. A receiver
  reads only its own version (an older recording needs an older receiver: `live_regress.py
  --rev`). PROTOCOL.md is its specification.
- **Transmitter** (`phonon/versions.py` `TX_VERSION`): what is sent with that format:
  pilot, postamble, PAPR targets, lead-in tone, defaults.
- **Receiver** (`RX_VERSION`): how the audio is decoded: channel estimate, clock, soft
  bits, second pass.

Rules: a change that alters the sent audio bumps TX; a change that alters what the
receiver gets from the same audio bumps RX and adds its compare result here. Since the
core became the reference (DECISIONS H1, 2026-11-30) that is `stream_regress compare` on
the core: every live recording plus 240 simulations (RULES.md 2); `live_regress.py` stays
for the Python reference. A setup that worked live gets a **checkpoint** tag (`checkpoint-*`, pushed),
so it can be checked out, rebuilt and compared with the current code (receiver:
`live_regress.py run OUT.json --rev TAG`; transmitter: `git worktree add ../cp TAG`, then
`encode.py` there). Full name of a setup: **Phonon TX-7 / RX-14 · ADP-1 · air-4096qam** (program,
transmitter / receiver, PHY profile with its spec revision, modulation; README "Names").

## Checkpoints

| tag | commit | what worked |
|---|---|---|
| `checkpoint-1024qam-live` | 7a85bf5 (2026-11-26 04:03) | first air-1024qam over the air, 03:53-03:57: laptop -> S23+, the 4K photo (492 kB) in 73.7 s = 53.4 kbit/s net, complete. Header v6, no Doppler pilot. |
| `checkpoint-before-air-pilot` | a558e2b (2026-11-26 19:50) | the last state before the air Doppler pilot, header v7 and the receiver changes of 11-26 / 11-27 (TX-1, RX-2). |
| `checkpoint-4096qam-live` | 3ee0411 (2026-11-27 19:26-19:33) | first air-4096qam over the air: laptop LEFT speaker -> S23+ touching it, a 4K photo (WebP 202 kB) in 26.9 s = 60 kbit/s net, 3 of 3 byte-identical (TX-4, RX-9: the first pass loses ~all 1600 codewords, the echo canceller recovers them; decoded on the PC). The same run: air-16qam ... 1024qam-lo64 FullHD 3/3 each, DeepJSCC 720p PSNR 31.1 dB in 4.2 s; at 50 cm everything fails on the room's echo (header). |

## Transmitter

| version | from | header | change |
|---|---|---|---|
| TX-1 | 7a85bf5 | v6 | 256QAM / 1024QAM; the state of the first live 1024QAM |
| TX-2 | c2c0e84 | v6 | air Doppler pilot 7 kHz in a carrier notch (E16; ultra pilot 637a192) |
| TX-3 | db1df5d | v7 | header v7 (postamble, round), postambles, 7 kHz notch in every profile; lead-in tone option (4070612) |
| TX-4 | a8ddd79 | v7 | new experimental modem air-1024qam-lo64 (id 29); the other modems' audio unchanged |
| TX-5 | 012f757 | v8 | the air modems' header / meta frame / postamble in the air kind (8 symbols air BPSK, 29 copies, 0.8 s; E28, DECISIONS C7) |
| TX-6 | 21bbfbb | v8 | files: wrapped format v2 (a compression-method byte, DECISIONS E6); pictures unchanged |
| TX-7 | (this commit) | v8 | the room modems' header / meta frame / postamble in the air kind, their data read with offset 0 (E32, DECISIONS C9); header version unchanged on purpose: room-bpsk / -qpsk recordings of TX-6 and older are no longer read (6 live transmissions; `--rev`; the 3 room-16qam ones still are). `stream_regress`: live otherwise identical by content (112 -> 106 complete = those 6), sim 176 = 176 complete, only the 29 room-16qam cases changed (new audio): lost codewords +0 dB 174 -> 137, +2 55 -> 45, +4 16 -> 19, +10 9 -> 12; E32 complete room-bpsk 68 / 67 -> 68 / 70, room-qpsk 69 / 73 -> 72 / 76, room-16qam 16 / 23 -> 21 / 33 (20 / 35 dB). New baselines `live_tx7.json`, `sim_tx7.json` |

## Receiver

| version | from | change | live replay (`live_regress.py`) |
|---|---|---|---|
| RX-1 | 7a85bf5 | the state of the first live 1024QAM | (v6 recordings only) |
| RX-2 | fcc1e73 | header timing retries in reverberant rooms (E14) | |
| RX-3 | c2c0e84 | Doppler dewarper on the air pilot (E16) | |
| RX-4 | db1df5d | header v7; timing only from blocks with >= half decoded; limits | |
| RX-5 | a0ef1fe | per-symbol soft-bit weights in dropouts (E19) | |
| RX-6 | 146e04d | clock from preamble + postamble (one-segment transmissions) | baseline 71d10bd: 10/34 complete, 6148 lost, 6736 first-pass |
| RX-7 | f6eb1d5 | first pass borrows the earlier blocks' channel (short blocks) | 10/34, 6102 lost, 6402 first-pass; 8 better, 0 worse |
| RX-8 | be2432c | speed: clock search decodes only the 2 best candidates; faster LDPC (bit-exact) | identical to RX-7; corpus CPU 3446 -> 1332 s, 0.69 x real time on the PC for 1024QAM |
| RX-9 | a8ec2ce | late-echo canceller in the second pass (E26: echo beyond the prefix rebuilt from the decisions and subtracted, twice) | 12/34 complete, 5725 lost (RX-8: 10/34, 6102); 7 better, 0 worse; replay 149 -> 227 s |
| RX-10 | 012f757 | header v8: the air header (soft-combined copies), frequency offset 0 for the air modems' header and data (the preamble's is echo-biased, E28); reads v8 only (v7 recordings: `live_regress --rev 3047b0e`) | simulated 50 cm room: headers 2/2 (were 0/2); live: to do |
| RX-11 | 21bbfbb | the content codec registry (PROTOCOL 8.1): packets of an unknown codec dropped, "newer format: update"; reads wrapped files v1 and v2 | live replay on the core: no change on the 71 transmissions both runs have (`out/regress/rx11_core.json` vs `after_pc_core.json`) |
| RX-12 | 21bbfbb..0b7579c | the core's stability rework (DECISIONS H): bounded memory and threads (second pass, post-processing, neural decoder); clock: a locked pilot is trusted, an estimate over 10 ppm not applied, a failed block retried once without it (5f24423); layered normalized min-sum LDPC, factor 0.8, 8 lanes in f32 (B1b / B2a: ±1 codeword); dropouts as soft holes + pilot hold (E31); receiver caps (C6b), neural at most 480p (F4); analog and SSTV memory (H4: pictures bit-identical) | measured step by step on `stream_regress` (the rework changed the tool, so there is no single run against RX-11): dropouts sim 160 -> 176 / 240 complete and live 111 -> 112, none worse; the last steps identical. Baselines now: `out/regress/live_s5.json` (177 transmissions, 112 complete), `sim_s5.json` (240, 176 complete) |
| RX-13 | 9479a7b | frequency offset from the cyclic prefixes on a segment's first OFDM block, kept when it decodes strictly more (DECISIONS C8, DESIGN E32: the preamble's is reverberation-biased) | `stream_regress`: live 177/177 and sim 240/240 identical to RX-12 (`live_tie_never.json`, `sim_tie_never.json` = baselines); E32 rooms room-bpsk 55/55 -> 68/67, room-qpsk 56/60 -> 69/73 (20/35 dB) |
| RX-14 | (this commit) | the end of the input is searched: `flush` searches the front end's delayed tail and reads a header with the audio there is (DECISIONS C10, DESIGN E33: a single-segment narrow-16qam whose start a VOX ate, ending at the end of a file, was not found at all) | `stream_regress`: live 171/171 and sim 240/240 identical to TX-7 (`live_rx14.json`, `sim_rx14.json` = baselines); E33 VOX narrow-16qam without lead-in: 300 ms attack 0 -> 2 of 2, complete up to 0.9 s |

The transmitter stayed TX-6 through the rework: every change of plan E kept the audio
sample for sample (DECISIONS H3, `tx_check hash`).
