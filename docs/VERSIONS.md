# Versions and checkpoints

**What**: which version of the format, the transmitter and the receiver is current, what
each version changed, and the git tags of setups that worked live. **Read** when a change
alters the sent audio or what the receiver decodes, or to find a baseline or an older
receiver. **Not here**: the format itself ([PROTOCOL.md](PROTOCOL.md)), why
([DECISIONS.md](DECISIONS.md)), how to run the checks ([COMMANDS.md](COMMANDS.md) 3).

Commit ids below are those of the history rewritten on 2026-12-04 (the public repository).

## Now

| what | value | where |
|---|---|---|
| program | **v0.3.1** (2026-12-05: bug reports from the app, beta notice; v0.3.0 2026-12-05: the first public beta; v0.2 2026-11-28: both apps on the Rust core, Android without Python) | the file `VERSION` in the repository root (read by both Gradle builds and `versions.py`) |
| protocol (on-air format) | header **v8** | `header.VERSION`, sent in every header |
| transmitter | **TX-12** | `TX_VERSION` |
| receiver | **RX-23** | `RX_VERSION` |
| baselines | `out/regress/live_tx8.json` (171 live transmissions, 106 complete), `sim_tx8.json` (240 simulations, 176 complete) | `stream_regress` |

Both apps show it as **Phonon v0.3.1 · TX-12 · RX-23 · Rust core**. Full name of a setup:
**Phonon TX-12 / RX-23 · ADP-1 · air-4096qam** (program, transmitter / receiver, PHY
profile with its spec revision, modulation; DECISIONS A6).

## Rules

- **Protocol** (`header.VERSION`): the on-air format. A receiver reads only its own version
  (an older recording needs an older receiver, below). Not frozen (DECISIONS A8): a format
  change may keep the version when compatibility does not matter (C9).
- **Transmitter** (`TX_VERSION`): what is sent with that format: pilot, postamble, PAPR
  targets, lead-in tone, defaults. A change that alters the sent audio bumps it; checked
  with `tx_check hash` (identical unless meant).
- **Receiver** (`RX_VERSION`): how the audio is decoded: channel estimate, clock, soft bits,
  passes. A change that alters what the receiver gets from the same audio bumps it and adds
  its `stream_regress compare` result (live + simulations, on the core: DECISIONS H1) to the
  table below. New baselines are named in "Now".
- A setup that worked live gets a **checkpoint** tag (`checkpoint-*`, pushed). To compare
  with it: `git worktree add ../cp TAG`, then that commit's own tools there: the receiver
  with `stream_regress run` (tags before it: `live_regress.py run`), the transmitter with
  `encode.py`.
- Versions bump in `VERSION` (program) or `versions.py` (TX / RX), the modem table (`make_modem_table.py` ->
  `core/phonon-api/src/table.json`) and this file, in the same commit.

## Tags

| tag | commit | what |
|---|---|---|
| `checkpoint-1024qam-live` | d117f97 (2026-11-26 04:03) | first air-1024qam over the air, 03:53-03:57: laptop -> S23+, the 4K photo (492 kB) in 73.7 s = 53.4 kbit/s net, complete. Header v6, no Doppler pilot (TX-1, RX-1). |
| `checkpoint-before-air-pilot` | a2e8af3 (2026-11-26 19:50) | the last state before the air Doppler pilot, header v7 and the receiver changes of 11-26 / 11-27 (TX-1, RX-2). |
| `checkpoint-4096qam-live` | ac63096 (2026-11-27 19:26-19:33) | first air-4096qam over the air: laptop LEFT speaker -> S23+ touching it, a 4K photo (WebP 202 kB) in 26.9 s = 60 kbit/s net, 3 of 3 byte-identical (TX-4, RX-9: the first pass loses ~all 1600 codewords, the echo canceller recovers them; decoded on the PC). The same run: air-16qam ... 1024qam-lo64 FullHD 3/3 each, DeepJSCC 720p PSNR 31.1 dB in 4.2 s; at 50 cm everything fails on the room's echo (header). |
| `android-chaquopy-last` | a87b864 (2026-11-28) | the last commit whose Android app runs the Python package (Chaquopy); rebuilding it needs the `imgsound310` venv (Python 3.10, numpy 1.23.3, scipy 1.8.1). Not a live checkpoint. |
| `checkpoint-android-core-live` | 192876d (2026-11-28) | the Android app on the Rust core: laptop <-> phone live tests passed (picture, text, file, sealed, analog) (TX-5, RX-10). |
| `ui-v1` | 6544378 (2026-12-03) | the UI before UI v2 (with the transmit queue); a UI state, not a live checkpoint (TX-7, RX-14). |

Waiting: a checkpoint for TX-10 / RX-20 after the live room tests with the next APK.

## Transmitter

| version | from | header | change |
|---|---|---|---|
| TX-1 | d117f97 | v6 | 256QAM / 1024QAM; the state of the first live 1024QAM |
| TX-2 | a9fce8b | v6 | air Doppler pilot 7 kHz in a carrier notch (E16; ultra pilot b153a34) |
| TX-3 | 9106263 | v7 | header v7 (postamble, round), postambles, 7 kHz notch in every profile; lead-in tone option (c466342) |
| TX-4 | bd0f8a3 | v7 | new experimental modem air-1024qam-lo64 (id 29); the other modems' audio unchanged |
| TX-5 | b125689 | v8 | the air modems' header / meta frame / postamble in the air kind (8 symbols air BPSK, 29 copies, 0.8 s; E28, DECISIONS C7) |
| TX-6 | 3097c8a | v8 | files: wrapped format v2 (a compression-method byte, DECISIONS E6); pictures unchanged. Kept through the stability rework: every change of plan E kept the audio sample for sample (DECISIONS H3, `tx_check hash`) |
| TX-7 | 075f885 | v8 | the room modems' header / meta frame / postamble in the air kind, their data read with offset 0 (E32, DECISIONS C9); header version unchanged on purpose: room-bpsk / -qpsk recordings of TX-6 and older are no longer read (6 live transmissions; `--rev`; the 3 room-16qam ones still are). `stream_regress`: live otherwise identical by content (112 -> 106 complete = those 6), sim 176 = 176 complete, only the 29 room-16qam cases changed (new audio): lost codewords +0 dB 174 -> 137, +2 55 -> 45, +4 16 -> 19, +10 9 -> 12; E32 complete room-bpsk 68 / 67 -> 68 / 70, room-qpsk 69 / 73 -> 72 / 76, room-16qam 16 / 23 -> 21 / 33 (20 / 35 dB). Baselines then `live_tx7.json`, `sim_tx7.json` |
| TX-8 | 7c45ef3 | v8 | BPSK data modems turn their carriers by exp(i pi j^2 / n) (DECISIONS B14, PROTOCOL 6.3; headers unturned): the clipping noise splits over both axes instead of lying on the data axis (MER on it from the clipping alone narrow 18.0 -> 20.8 dB, ultra 17.8 -> 20.8, air 19.1 -> 22.1; same RMS and peak). Old recordings are still read (per-carrier channel estimate): live 169 / 171 identical, 106 = 106 complete, only `live_20261128_175006` (ultra-bpsk, TX-7) loses a little (lost 40 -> 48 in its failed transmission, 0 -> 5 in its complete one); sim 240 / 240 identical (no BPSK in the simulations). AWGN A/B raw BER, 6 x 1 block: narrow-bpsk 4 dB 0.00716 -> 0.00624, 8 dB 0.00013 -> 0.00007; ultra-bpsk 4 dB 0.01691 -> 0.01562, 8 dB 0.00067 -> 0.00041; air-bpsk (30 blocks) 10 dB 0.0607 -> 0.0583, 12 dB 0.0200 -> 0.0188, 8 dB 0.148 -> 0.154 (beyond any FEC). Baselines then `live_tx8.json`, `sim_tx8.json` |
| TX-9 | ba4467e | v8 | every profile with every modulation (DECISIONS B15, PROTOCOL 6.5, 16.1): new modem ids 32-41, narrow-64qam ... narrow-4096qam, room-64qam ... room-4096qam, ultra-1024qam, ultra-4096qam; the existing modems' audio unchanged (tx_check hashes); ideal channel, default FEC (ldpc23), 4 kB: every picture decoded from narrow 16 / 20 / 26 / 32 dB (64 ... 4096QAM; narrow-16qam 10), room 20 / 26 / 32 / 38 (16qam 14), ultra-1024qam 28, -4096qam 32 dB (3 kHz SNR); per carrier the same thresholds as the air modems within 1-3 dB |
| TX-10 | 08ac906 | v8 | lower PAPR targets and a cleaner clip (DECISIONS B7, DESIGN E37 item 8, PROTOCOL 6.3 Level): 8 clip-and-filter rounds at 0.95 of full scale (were 4 at full scale), so the final hard clip cuts <= 0.03 % of the samples instead of 2-4 % (the broadband "stripes" on a narrow waterfall); targets BPSK / QPSK 6 -> 4 dB, 16QAM 8 -> 7 (narrow stays 8), 64QAM 9 -> 8 (room stays 9), 256QAM 11 -> 9 (room stays 11), ultra 64QAM 10 -> 8, 256QAM 12 -> 10; 1024 / 4096QAM unchanged (none). The fast and air headers (and meta frames) are narrow-bpsk / air-bpsk blocks with the BPSK target, so they change too: `tx_check hash` differs in 361 of 362 cases, every digital modem including fsk4 (only fsk4's raw `more` round, which sends no such header, is unchanged); the robust FSK header itself is unchanged. The receiver's code is unchanged, but its echo canceller (`echo.rs`) re-modulates decoded blocks with the transmitter's modem, so old recordings (sent with the old targets) decode a little differently: live 169 / 171 identical, `live_20261128_175006` lost 5 -> 4 symbols, `phone/live_20261201_004727` 7 -> 8 (both incomplete or complete as before), 106 = 106 complete; new transmissions match again. Clean-channel tests: an OFDM modem's clipping noise may now flip a rare raw bit without any noise (narrow-qpsk 1 of 40 800, ultra-qpsk 2 of 48 960; LDPC fixes them), so those tests bound the raw BER (< 1e-4) instead of 0, and the loopback test checks exactness without PAPR reduction. narrow modems, ideal / FM model (`sweep.py`, 4 kB, 30 ppm, peak SNR, 1 dB steps, 2 trials; every picture from, dB): bpsk 2 / 6 -> 1 / 5, qpsk 5 / 9 -> 5 / 9, 64qam 20 / never -> 20 / never, 256qam 27 / never -> 26 / never; 16qam measured at 7 dB: 14 / 19 -> 14 / 19 but 11 % codewords lost at 19 dB through FM (was 0), so narrow keeps 8 until a live A/B (HARDWARE_TESTS 4). Simulations (measured 2026-12-10, at RX-21): `stream_regress sim` 176 -> 167 complete, but its noise is set against the average power, which hides the targets' gain; at the same peak (TX-10 0.5-1.4 dB louder) 5 modems x edge SNRs (90 cases) complete 52 (TX-10) vs 48 (old targets), out/papr_sim, ROADMAP 4 |
| TX-11 | b7affd0 | v8 | the 5G NR LDPC codes (DECISIONS D1, DESIGN E39, PROTOCOL 7.2): fec ids 4-6 (`ldpc`, `ldpc23`, `ldpc12`: 3GPP 38.212 BG1 Z=88 / BG2 Z=144 / BG2 Z=104, shortened and punctured to the same 2040-bit codeword); the regular codes keep ids 1-3 as `ldpc-reg`, `ldpc23-reg`, `ldpc12-reg` (sent only on request by the tools, for A/B tests). 0.3-0.4 dB at 1/2 and 2/3, 0.1-0.2 at 7/8 with the same min-sum decoder; decode time per codeword x1.8-2.7. Every digital transmission changes (its header names the new id) |
| TX-12 | (this commit) | v8 | narrow modems interleave 8 codewords per block by default (were 4; DECISIONS D3, PROTOCOL 6.5, profile field `default_depth`): a ~1 s fade on HF / FM no longer destroys a whole block. `sweep.py` (3432 bytes, 30 ppm, peak SNR, 10 trials; every picture from, dB, depth 4 -> 8): hf_moderate qpsk 16 (and 9/10 again at 20) -> 12, 16qam 26 (8/10 at 30) -> 22, bpsk 10 (9/10) -> 10 (10/10); fm_fading same thresholds, the losses at high SNR gone; fm_mobile (0.5/s x 300 ms dropouts) qpsk 60-100 % -> 100 % from 14 dB, bpsk -> 100 % from 10 dB, 16qam 10 % -> 60 % at 26-30 dB; ssb unchanged. Airtime +9-11 % (qpsk 33.4 -> 36.3 s). Only narrow transmissions change; the receiver already reads any depth |

## Receiver

Results of RX-1 .. RX-10 are `live_regress.py` runs of the Python receiver; from RX-11 on
`stream_regress` of the core.

| version | from | change | regression result |
|---|---|---|---|
| RX-1 | d117f97 | the state of the first live 1024QAM | (v6 recordings only) |
| RX-2 | b51f676 | header timing retries in reverberant rooms (E14) | |
| RX-3 | a9fce8b | Doppler dewarper on the air pilot (E16) | |
| RX-4 | 9106263 | header v7; timing only from blocks with >= half decoded; limits | |
| RX-5 | 261a466 | per-symbol soft-bit weights in dropouts (E19) | |
| RX-6 | 4d87774 | clock from preamble + postamble (one-segment transmissions) | baseline 6416152: 10/34 complete, 6148 lost, 6736 first-pass |
| RX-7 | 2e14b84 | first pass borrows the earlier blocks' channel (short blocks) | 10/34, 6102 lost, 6402 first-pass; 8 better, 0 worse |
| RX-8 | f4f4608 | speed: clock search decodes only the 2 best candidates; faster LDPC (bit-exact) | identical to RX-7; corpus CPU 3446 -> 1332 s, 0.69 x real time on the PC for 1024QAM |
| RX-9 | b7d0d95 | late-echo canceller in the second pass (E26: echo beyond the prefix rebuilt from the decisions and subtracted, twice) | 12/34 complete, 5725 lost (RX-8: 10/34, 6102); 7 better, 0 worse; replay 149 -> 227 s |
| RX-10 | b125689 | header v8: the air header (soft-combined copies), frequency offset 0 for the air modems' header and data (the preamble's is echo-biased, E28); reads v8 only (v7 recordings: the receiver of ca9a60b) | simulated 50 cm room: headers 2/2 (were 0/2) |
| RX-11 | 3097c8a | the content codec registry (PROTOCOL 8.1): packets of an unknown codec dropped, "newer format: update"; reads wrapped files v1 and v2 | live replay on the core: no change on the 71 transmissions both runs have (`out/regress/rx11_core.json` vs `after_pc_core.json`) |
| RX-12 | 3097c8a..305d5f5 | the core's stability rework (DECISIONS H): bounded memory and threads (second pass, post-processing, neural decoder); clock: a locked pilot is trusted, an estimate over 10 ppm not applied, a failed block retried once without it (9a0de65); layered normalized min-sum LDPC, factor 0.8, 8 lanes in f32 (D1: ±1 codeword); dropouts as soft holes + pilot hold (E31); receiver caps (E3), neural at most 480p (F4); analog and SSTV memory (H4: pictures bit-identical) | measured step by step on `stream_regress` (the rework changed the tool, so there is no single run against RX-11): dropouts sim 160 -> 176 / 240 complete and live 111 -> 112, none worse; the last steps identical. Baselines then `live_s5.json` (177 transmissions, 112 complete), `sim_s5.json` (240, 176 complete) |
| RX-13 | 418ea5b | frequency offset from the cyclic prefixes on a segment's first OFDM block, kept when it decodes strictly more (DECISIONS C8, DESIGN E32: the preamble's is reverberation-biased) | live 177/177 and sim 240/240 identical to RX-12; E32 rooms room-bpsk 55/55 -> 68/67, room-qpsk 56/60 -> 69/73 (20/35 dB) |
| RX-14 | 5eb0706 | the end of the input is searched: `flush` searches the front end's delayed tail and reads a header with the audio there is (DECISIONS C10, DESIGN E33: a single-segment narrow-16qam whose start a VOX ate, ending at the end of a file, was not found at all) | live 171/171 and sim 240/240 identical to TX-7 (`live_rx14.json`, `sim_rx14.json` = the current baselines); E33 VOX narrow-16qam without lead-in: 300 ms attack 0 -> 2 of 2, complete up to 0.9 s |
| RX-15 | 9878e8f | a file fed in pieces (the apps' "open recording", decode.py) takes a finished neural decoder's thread in: such a file hung the receiver since 12-02 (live listening was not hit) | live 171/171 and sim 240/240 identical to RX-14 (`live_rx15.json`, `sim_rx15.json` = the current baselines; the regress settles every thread, so it never met the hang); a neural picture from a file: hung -> decoded (stream test, `test_cli`, abtest `all`) |
| RX-16 | e8331c0 | classic SSTV: the final picture (`finish()`) times each line by its own sync pulse when the clock wandered (walked with a prediction, +-2 ms; smoothed by a robust local line over +-8 lines); a steady clock (every line within a pixel of one straight fit) keeps the RX-15 timing. Simulator: `clock_wander` (channel.rs) | live 171/171 and sim 240/240 identical (no SSTV in either corpus); SSTV through +-1500 ppm / 20 s wander: Martin M2 final 10.1 -> 23.4 dB, Robot 36 8.7 -> 23.8 dB PSNR (`final_picture_survives_a_wandering_clock`); steady clocks 0 / 300 ppm, 4-15 dB SNR: unchanged |
| RX-17 | 5946abb | classic SSTV: the tuning from the strongest tone (`tone_peak`: energy over +-250 Hz, a 5 Hz grid + a parabola) for the VIS leader (after a looser cheap gate; the best alignment searched over 0.35 s) and for a picture found by its sync pulses, instead of the power-weighted frequency a receiver's SSB filter pulls (HARDWARE_TESTS run 22) | live and sim identical (no SSTV in either corpus); simulated SSB link (300-2300 Hz, offsets -200..+150): VIS read from +10 down to -3 dB, before not at +10 dB; tuning error 15-200 -> <1 Hz; run 22's weak Scottie S2: VIS read, 256 rows (before 188, no VIS); idle CPU on real noise 2.8 % both |
| RX-18 | d8d6c0b | classic SSTV: the pixel band narrows with the picture's SNR (`pixel_band`: the mode's own from 30 dB, +-500 Hz from 10 dB down, geometric between) and is centred on the tuning; the noise a receiver's SSB filter lets through no longer pulls the pixels toward black (HARDWARE_TESTS run 22) | live and sim identical (no SSTV in either corpus); simulated SSB link: Martin M2 at 0 dB mean brightness -60 -> -1 of 255, PSNR 8.6 -> 16.0 dB, Scottie S2 at +4 dB 13.0 -> 19.5 dB; no noise identical, SSB 40 dB 0 to -0.3 dB, 18-25 dB +0.2 to +1.3 dB; run 22's weak Scottie S2 mean 22 -> 70, the clean Robot 36 control unchanged |
| RX-19 | d2e6c5c | classic SSTV, a picture without a VIS: the live receiver looks 5 s after listening begins (was 20 s) and scores the last 5, 10, 20 s of its window, shortest first (`NOVIS_TAILS_S`), so the noise before a picture no longer holds the score down; the rows start where the pulses' rhythm begins (`rhythm_start`), not at the window's start (after noise they began in it and the picture ended that much early: a second Start); a recording decoded whole is unchanged | simulated, 10-20 dB white noise, no VIS: start 15-17 s -> 2-7 s after the picture began (Robot 36, Martin M2, Scottie S2; `explore_novis`); pure noise 5 x 120 s 0 starts before and after; +3 dB and below found neither before nor after (`diag_novis`: the freq()-based pulse search, ROADMAP 1 item 4c2) |
| RX-20 | d15f267 | the custom band (`@LO-HI`) removed (DECISIONS B8 superseded by B15; PROTOCOL 6.4 deleted): header bytes 16 / 17 are reserved, a header with anything but 0 there is refused as garbage; `header_kind`, the postamble kind and the robust preview have no band branch; the apps' Band row and the CLI's `--band` gone. The transmitter's audio unchanged (`tx_check hash`: 362 of 362 cases identical, the 13 band cases gone), so no TX bump | live 171 / 171 identical, 106 = 106 complete; sim 240 / 240 identical, 176 = 176 complete (no transmission in either corpus used a band) |
| RX-21 | af615b6 | packet Reed-Solomon removed (DECISIONS D1, DESIGN E38): fec_id 0 retired, header byte 3 (fec_param) reserved, a header with either is refused as garbage; the receiver is LDPC only (no per-byte erasures, `use_erasures` gone from the API); the apps' "Reed-Solomon (old)" choice, encode.py `--fec rs` / `--rs-parity` and sweep.py's RS configs gone (now `FEC/DEPTH[+REPAIR]`). The transmitter's audio unchanged (`tx_check hash`: 332 of 332 cases identical, the 30 RS cases gone), so no TX bump. Vectors: `rs_codeword` gone, `interleaved_block` of 4 LDPC 7/8 codewords | live 171 / 171 identical to TX-10 (`verify_08ac906_dirty.json`), 106 = 106 complete; sim 240 / 240 identical to the same commit without the change (`sim_head_4e4345b.json` -> `sim_rx21.json`, the first simulations at TX-10), 167 = 167 complete (no transmission in either corpus used RS) |
| RX-22 | b7affd0 | decodes the 5G NR codes (fec ids 4-6) and still the regular ones (1-3) until the freeze; an older receiver refuses ids 4-6. Classic SSTV: a VIS leader needs both halves to be a 1900 Hz tone (`LEADER_MIN_TONE` 0.10): a narrow-bpsk text message's 4-FSK header had started a false Martin M2 (sum score 1.24 with leader tone 0.02 / 0.00); real leaders under -200 ... +200 Hz offset and -4 ... +10 dB (3 kHz) are detected exactly as before (75 noisy cases, 0 differences) | live 171 / 171 identical to RX-21 (`verify_08ac906_dirty.json`), 106 = 106 complete; sim (new audio, TX-11) 167 -> 175 / 240 complete (`sim_rx21.json` -> `sim_rx22.json`): 10 became complete (air-qpsk 4, air-1024qam 3, air-16qam 2, air-256qam 1), 2 did not (air-1024qam snr+4 bursts, room-16qam snr+0 clean); lost codewords in the differing cases 32 645 -> 27 104 |
| RX-23 | (this commit) | chase combining (DECISIONS D5): the soft bits of codewords still lost are kept per picture (int8, weighted by the block's SNR, 16 MB in all) and added when the same transmission comes again (from the next transmission on, never the same audio twice); `PHONON_NO_CHASE=1` turns it off for measurements | live: 163 / 171 identical to TX-12's run, 6 phone recordings with repeats better (more packets; 214336 #3: 0 -> 7), 0 worse, 106 = 106 complete (the other 2 differences are TX-10's known ones); simulated repeats narrow-qpsk: 2 transmissions' threshold ssb 8 -> 4 dB, hf_moderate 12 -> 10, fm_fading 10 -> 8 |
