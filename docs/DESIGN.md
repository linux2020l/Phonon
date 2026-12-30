# Phonon: research log

**What**: every measurement and experiment behind the protocol, in the order they were
made: milestones M1-M11, building blocks T1-T10, observations of the first hardware runs
O1-O9, experiments E1-E39. **Read** when a decision's evidence or an old number is needed:
the index, then the one entry. **Not here**: what is decided now
([DECISIONS.md](DECISIONS.md)), the format ([PROTOCOL.md](PROTOCOL.md)), what is open
([ROADMAP.md](ROADMAP.md)), commands ([COMMANDS.md](COMMANDS.md)).

How to read:
- Every number is as measured that day, with that day's code; a later entry may supersede
  an earlier one (the index says which). Code named `python/phonon/...`, `pipeline.X`,
  `modem_ofdm.X`, `experiments/eN_*.py`, `desktop.py`, `android_bridge` or a Python test is
  the retired Python implementation: git tag `python-reference-last` (DECISIONS H1, I4).
  Today's code is the Rust core ([ARCHITECTURE.md](ARCHITECTURE.md)). Commands, GUI and
  app descriptions are of that day too; today's commands are in COMMANDS.md.
- Ids are stable and cited from the code and the docs ("DESIGN E27", "DESIGN M5"). A new
  experiment gets the next E number at the end. (Until 2026-12-04 this file was the design
  document: sections 3.x became T1-T9, 4 became T10, 6 the milestones, 6.1 O1-O9 and E1-E35.)
- SNR as in CLAUDE.md 6: in 3 kHz, against the average power unless "peak" is written.
- Reference systems compared with (`compare.py`): codec2 / FreeDV data modes DATAC0 /
  DATAC1 / DATAC3 (LGPL, used by FreeDATA: the main open-source baseline), SSTV Robot 36 and
  Martin M1; known but not measured: EasyPal / HamDRM, VARA FM, ARDOP.

## Index

| id | date (2026) | topic | outcome |
|---|---|---|---|
| M1 | <= 11-24 | Minimal end-to-end (4-FSK, WAV loopback) | done: `fsk4` (PROTOCOL 6.2) |
| M2 | <= 11-24 | Channel simulator, BER vs SNR | done (`python/phonon/channel.py`) |
| M3 | <= 11-24 | Packets, Reed-Solomon, interleaving, erasures | done; LDPC later (T2) |
| M4 | <= 11-24 | Fountain code | adopted: DECISIONS D2 |
| M5 | <= 11-24 | OFDM, clock drift, PAPR, peak SNR | adopted: DECISIONS B2, B7 |
| M6 | <= 11-24 | Segments + header, profiles narrow / acoustic / wide | adopted (header now v8); acoustic, wide retired (T10) |
| M7 | <= 11-24 | Picture modes whole / tiles / hybrid | adopted: DECISIONS E1 |
| M8 | 11-24 | Hardware stage: probe, room profile, Costas preamble, codec2 / SSTV, header v3 / v4, fast header | adopted: DECISIONS B3, C1, C2, D1, D4 |
| M9 | 11-24 | Streaming receiver | adopted; now the core's `stream.rs` (DECISIONS H2) |
| M10 | 11-25 | Test apps (PySide GUI, Android on Chaquopy) | replaced: DECISIONS A9, H1 |
| M10b | 11-25 | The air profile | adopted: DECISIONS B3 |
| M11 | - | Native core | done: DECISIONS H1 (2026-11-30) |
| T1 | 11-24 .. 25 | Fountain code, receiver memory, send more, beacon | DECISIONS D2, D4, D6 |
| T2 | <= 11-24 | LDPC with soft decisions vs RS | DECISIONS D1 |
| T3 | <= 11-24 | OFDM narrow profile, clock drift, PAPR | DECISIONS B2, B4, B7 |
| T4 | 11-25 | Picture modes, sending order, partial picture | DECISIONS E1 |
| T5 | 11-25 | Files and text messages | DECISIONS E2, E7 |
| T6 | 11-26 | Voice messages | DECISIONS E2 |
| T7 | 11-26 | Encryption | DECISIONS E3 |
| T8 | 11-26 | Signatures | DECISIONS E4 |
| T9 | 11-26 | Near ultrasound (ultra-*) and its Doppler pilot | experimental: DECISIONS B10, B9 |
| T10 | 11-24 .. 26 | Channel types, profiles, modem set, scattered pilots, custom band, segments | DECISIONS B3, B4, B5, B8, C2 |
| O1 | 11-24 | First codewords of a transmission lost | explained: clock unknown on the first blocks (E3); clock search, postamble clock (E20), first-pass prior (E22) |
| O2 | 11-24 | Repair margin for large pictures | air / ultra 20 % (E1, DECISIONS D4); live need 5-8 % (E13) |
| O3 | 11-24 | Streaming receiver improvements | done in the core (DECISIONS H2) |
| O4 | 11-24 | Long-guard profile for rooms ("hall") | rejected: offset tracking (simulated) |
| O5 | 11-25 | Channel tracking within a block; decision-directed tracking | rejected for now; still an idea (ROADMAP 4) |
| O6 | 11-25 | Bands above 15 kHz | led to air (O7, M10b) |
| O7 | 11-25 | Fast acoustic profile study | adopted: air (M10b) |
| O8 | 11-25 | Reverse direction, phone -> PC | done live (T5, T6) |
| O9 | 11-25 | codec2 comparison, corrected simulator | equal to codec2 on radio channels at equal airtime; DATAC3 more robust |
| E1 | 11-25 | 20 % repair for the air modes | adopted: DECISIONS D4 |
| E2 | 11-25 | A hint per modem in the UI | done (the apps' modem table) |
| E3 | 11-25 | air-64qam; live error budget; first-block offset fix | experimental modem (DECISIONS B11) |
| E4 | 11-25 | DCT pseudo-analog picture | replaced by E15 (DECISIONS F1) |
| E5 | 11-25 | Greyscale and reduced-colour picture modes | greyscale adopted (DECISIONS E5) |
| E6 | 11-25 | HF skywave (Watterson fading) | narrow-bpsk is the HF mode; smoothing per profile |
| E7 | 11-26 | Soft-bit weights by per-carrier noise | adopted: DECISIONS B6 |
| E8 | 11-26 | A faster constant-envelope FSK for FM | rejected (ROADMAP 7) |
| E8a | 11-26 | Header v6: total_blocks | adopted, kept in v7 / v8 (DECISIONS C5) |
| E9 | 11-26 | Does the header fail before the data? | soft-decoded header rejected (ROADMAP 7) |
| E10 | 11-26 | Uneven modulation across the air band | rejected (ROADMAP 7) |
| E11 | 11-26 | Analog picture under a receiver's AGC | 0-1.7 dB in its SNR range; no change |
| E12 | 11-26 | 256QAM, 1024QAM, 4096QAM | experimental modems (DECISIONS B11) |
| E13 | 11-26 | Overheads of 1024QAM | nothing changed; clean-* rejected (DECISIONS B11) |
| E14 | 11-26 | Robust header in a reverberant room | adopted: DECISIONS C3 |
| E15 | 11-26 | Analog line scan | adopted: DECISIONS F1, F2 |
| E16 | 11-26 | Doppler pilot for the air modes | adopted: DECISIONS B9 |
| E17 | 11-27 | Interleaving depth vs short dropouts | rejected alone (DECISIONS D3) |
| E18 | 11-27 | Active Constellation Extension; lower clip targets | ACE rejected; lower targets open (DECISIONS B7, ROADMAP 4) |
| E19 | 11-27 | Soft bits of a dropout | adopted: DECISIONS B6 |
| E20 | 11-27 | Live dense QAM, pilot level, postamble clock | postamble clock adopted; pilot stays at 0.12 |
| E21 | 11-27 | Receiver status display | done (`rx_status.rs`) |
| E22 | 11-27 | First-pass channel prior | adopted: RX-7 (VERSIONS) |
| E23 | 11-27 | Bit loading on the measured live channel | air-1024qam-lo64 (DECISIONS B13); more in ROADMAP 4 |
| E24 | 11-27 | Receiver speed | adopted: RX-8 |
| E25 | 11-27 | Receiver headroom (neural receiver: go / no-go) | led to E26 |
| E26 | 11-27 | Late-echo canceller | adopted: RX-9 |
| E27 | 11-27 .. 29 | DeepJSCC, a learned analog picture modem | experimental modems (DECISIONS F3, F4, F5) |
| E28 | 11-27 | The header in a room's echo at 50 cm | air header, header v8 (DECISIONS C7) |
| E29 | 11-29 | "Needs ~N dB" marks on live sound | marks from live data (`rx_status.rs`) |
| E30 | 11-29 | Classic SSTV receiver | in the apps (`sstv.rs`) |
| E31 | 12-02 | Short dropouts in the air modems | adopted (receiver) |
| E32 | 12-03 | Simulated rooms | RX-13 (DECISIONS C8), TX-7 (DECISIONS C9) |
| E33 | 12-03 | A modelled FM radio link | RX-14 (DECISIONS C10); fm-comp stays off |
| E34 | 12-05 | Which number shows a packet's FEC margin | corrected bytes (rx::margin_class), not iterations |
| E35 | 12-05 | The neural modems on narrow through an FM radio; then V2 fine-tuned (V2rf) | they work: -0.4 dB vs air from 8 dB CNR, ~20.5 dB at 4 dB; clock tracking needed; digital / SSTV need 4-10x the time; V2rf: +3-5 dB at 0-2 dB, green / magenta edges sharp, own id |
| E36 | 12-10 | Other modulations: hierarchical, constant envelope, shaping, chirps | hierarchical: no gain for a small preview; constant envelope: at most 3-5 dB (crest), cheaper PAPR work first; shaping 0.4-1.9 dB, but the dense modems sit 4-8 dB above the BICM bound (find that first); CSS: 27 bit/s from ~-20 dB, an HF text mode of its own |
| E37 | 12-10 | Loss budget of the OFDM modems against the BICM bound | code 1.3-2.5 dB (the code itself: exact LLRs, bit interleaver no gain); narrow PHY 0.4-1.0; air channel estimate 1.3-1.6; air "system" +2.4-5.2 dB = mostly the SNR reference of a short transmission (louder preamble / headers), pilot 0.3; lower PAPR targets win 0.4-1.8 dB on peak-limited channels (BPSK-256QAM), taken in TX-10 with a cleaner clip (0.03 % of samples clipped instead of 2-4 %); room pays ~3 dB for 30 ppm (no pilot); sparse modems lose 2-3 dB, no surprise; 2-3 dB of E36's gap was accounting |
| E38 | 12-10 | Reed-Solomon vs LDPC on burst channels | LDPC never worse at equal rate: 2-6 dB ahead on ideal, fm_fading, hf_disturbed, equal on fm_mobile; remove RS (DECISIONS D1) |
| E39 | 12-10 | Stronger LDPC codes at our length: standard codes and decoders | 5G NR (TS 38.212, rate-matched to 2040 bits) beats ours by 0.30-0.39 dB with our min-sum (0.40-0.49 at rate 1/2 with factor 0.75), 0.55-0.69 dB with exact BP at rates 1/2 and 2/3, only 0.1-0.3 at 7/8; Wi-Fi 1944 0.2-0.45; CCSDS AR4JA no better than ours with min-sum; BP on OUR code only 0.02-0.07 dB; 10 % erasures at 7/8: no code reaches FER 1e-2. Long codes (5G NR 8160, DVB-S2 short 16200) only 0.1-0.8 dB more: postponed |
| E40 | 12-11 | Digital modems under a mistuned SSB receiver | fsk4, narrow-bpsk, narrow-16qam: no shift from -200 to +150 Hz through 300-2300 Hz; qpsk / 64qam: only -200 Hz costs 0.5 / 0.5-1 dB; no change |
| E41 | 12-11 | COFDMTV (aicodix) against our radio modes | no COFDMTV mode below 12 dB (ours to 0-8); in 10-16 s COFDMTV 2-4 dB ahead of narrow-16qam on fm / ssb (our dense-QAM gap); lost on fading / dropouts (one frame, no cross-frame code); 2700-3200 Hz modes do not fit a radio |
| E42 | 12-12 | EasyPal (HamDRM) against our radio modes | four modes (E / B, 4 / 16 / 64QAM): ours 6-12 dB lower at equal airtime (narrow-qpsk vs B / 16QAM), 10 at the robust end (narrow-bpsk vs E / 4QAM), 6-12 at the fast end with 1.8x the speed (narrow-16qam vs B / LO / 64QAM); EasyPal has a ~14 dB peak floor in every mode (E / 4QAM no better than B / 4QAM); holds fading; PAPR 11.5-11.8 vs ours 5.2-7.6: on ssb at equal average power ours ~4 dB ahead; the cable drops ~10 ms of audio (both suffered); an inserted gap >= 5 ms loses our whole picture |
| E43 | 12-13 | Classic SSTV: our receiver against MMSSTV, Black Cat, RX-SSTV (loopback night) | ours best SSIM up to 12 dB in every mode (ssb S1 6 dB 0.45 vs 0.24 / 0.13), passed at 20-30 dB (more grain: smoothing; PD / Robot colour 12 % pale vs MMSSTV's signal = 224/255); finish()'s straight-fit redraw made 45 of 159 pictures worse than live: RX-25 keeps the live lines unless the timing really bends (1 of 159 worse); TX-13 / RX-26: PD / Robot in BT.601 studio range as MMSSTV (saturation 0.84 -> 0.97); RX-SSTV saves stale pictures with the screen off |
| E44 | 12-13 | A jump of the audio in time: one block lost, or the rest of the transmission | >= 5 ms inserted / lost in mid-transmission loses the block and every one after it (pilot timing range +-5 ms, FFT window +-4 ms, timing follows only good blocks, narrow depth 8 is one segment); none in the live corpus (3031 blocks); a re-search within +-20 ms fixes it with every check identical, but postponed on a branch (the author: unlikely, the receiver complex enough) |
| E45 | 12-13 | The receiver's rescue layers, each switched off in turn (architecture review) | whole pictures on live recordings: echo +6, second pass +4, late join +3, retry +1, cut-off keeps 3 transmissions apart; prior and ghost matter in the simulations; search, offset, post silent on the corpus, kept (cheap); the clock estimate with a locked pilot LOSES data on some phone recordings (one air-4096qam: 170 -> 627 symbols without it; fixed by RX-28: a failing block retried without it every time); the complexity is in stream.rs's threads and the second (batch) segment placement, not in the layers |
| E46 | 12-14 | Clicks at the OFDM symbol joints; the 1 ms WOLA cross-fade (TX-14) | out-of-band power -31 -> -66 dB on narrow (peak -8 -> -45), all profiles 23-35 dB lower; receiver thresholds identical on every simulated channel; 1024 / 4096QAM still click from their hard clip |
| E47 | 12-14 | Echo in a room: narrow vs air live, the canceller's flaw on narrow, adaptive frequency smoothing | narrow 1-3 dB below air at the same QAM (not 8-10); the late-echo canceller injects as much as it removes on narrow (ringing of a band-masked response; RISIC fixes it in simulation, not adopted yet); smoothing across carriers costs up to 5.6 dB with echo inside the guard: RX-27 picks 0-2 per block by measured bias + noise, AWGN thresholds identical |
| E48 | 12-14 | Hybrid digital-analog picture (HDA): prior art | SoftCast, Layered SoftCast / Hybridcast, SparseCast, SK-Cast, Mittal-Phamdo: a digital base + an analog residual is the known form; its weak point for us is the strong bandwidth compression; a small simulator test first (open) |
| E49 | 12-14 | Codec 3 (AV1 strips): which rows are exact after a hole; what strips and 4:4:4 cost | "agree minus 8" wrong 38 of 3551 holes (up to 56 rows: dav1d stops before filtering the superblock row), "floor64(agree) minus 8" never wrong, gives up 5.8 rows per hole ("agree minus 64" 9.7); at equal bytes 4 strips -0.06 dB, 8 strips -0.24..-0.5, 16 -0.7, 2x2 blocks -0.13; 4:2:0 -0.2..-0.6 on photos, -16 on the test card; decode 5-6 ms per 640x480 12 kB photo; simulator, equal bytes: mean PSNR shown 24.16 / 24.08 / 24.04 dB for 1 / 4 / 8 strips (equal within noise), rows shown 58 / 61 / 64 % (narrow fades near threshold 42 -> 73 %); AV1 4 strips vs WebP (libwebp) at equal PSNR: 0.67 of the bytes (median, 5 photos) |
| E50 | 12-14 | AV1 encoder speed: rav1e's assembly and threads | Full HD on the PC, bit-identical streams: asm 2.5x (4 strips 1226 -> 479 ms, whole 3104 -> 1241), threading + asm makes the AVIF 3058 -> 271 ms; rav1e's threads inside strips cut tiles: +9-10 % bytes, rejected |
| E51 | 12-14 | Picture codecs under lost symbols at equal bytes (ROADMAP E37) | no repair, 156 B symbols, 640x480: whole AV1 35.3 / AV1 + 5 % thumbnail 34.9 / JPEG 2000 30.3 / JPEG+RST 28.4 / JPEG XL 30.2 dB; cut to 10 %: 9.9 / 23.4 / 23.0 / 10.3; loss 5 %: 11.2 / 19.8 / 19.9 / 17.5; bursts: 15.0 / 23.1 / 22.5 / 19.2; the same share works at 320x240 and 160x120 |
| E52 | 12-16 | Black-and-white documents: JBIG2 generic regions against AV1, WebP, G4; rows left after losses | clean 3.3-4.9x smaller than AV1 grey q30, photos cropped to the sheet 1.3-2.0x (with a 3 x 3 median 1.9-2.9x), with their background up to 1.7x BIGGER; exact rows 0 wrong of 320 holes; text, 5 % of packets lost: 13 % of the rows in 1 strip, 49 % in 8, 62 % in 15 |
| E53 | 12-16 | "Looks like a document": a rule for offering codec 4 | flat paper + print cells >= 1.05, little colour: 2 of 899 ordinary photos offered wrongly (720p), full-page documents yes, pages with much around them no |
| E54 | 12-16 | Short messages: 4-FSK's steady tone, a shallow block, the fast postamble | the tone was zero padding without a scrambler (11.1 of 22.9 s); "Привіт" fsk4 22.9 -> 12.4 s, narrow-bpsk 18.5 -> 7.2, narrow-qpsk 12.5 -> 5.7; with the start cut off fsk4 needs 9 dB on ssb instead of 0 |
| E55 | 12-17 | The audio before the first header heard; a header-less preamble's frequency | live ultra-bpsk through rooms: the audio before a late first header was never read (post-processing declined at > 10 % missing) and a weak preamble's -20.8 Hz (headers +0.4) turned a +3.5 dB segment into noise; look back + "both offsets, the better wins": first receptions 40 -> 63, 44 -> 52, 56 -> 60 of 71; live 8 different, none worse; sim identical |
| E56 | 12-17 | fsk4 with LDPC 1/2 instead of 7/8 | with 7/8 no better than narrow-bpsk on fading / HF; with 1/2 0 dB fm and fm_fading, -3 ssb, 1-4 HF (narrow-bpsk 4-12), 2.7x its airtime; works on hf_poor now, not on hf_disturbed; short texts unchanged (12.4 s) |
| E57 | 12-17 | Header vs data again after TX-19; weak preambles; header codes | fsk4's data now 2 dB below its header, and the preamble (score 0.3) the limit; the search finds accurate preambles to score 0.15 (~4 dB lower), 87 / h false on the live corpus, 95 % with an unclear blip; RX-34 takes a weak one only with a clear blip and a decoded header: headers 3-6 dB lower, live / sim identical. Postamble (fast kind) 8-15 dB worse than the segment headers. CA-polar beats hard RS(40,24) by 2-6 dB at 2.24 s, equals it at 1.60 s |
| E58 | 12-17 | How far is each modem's data from theory? | fsk4 1.1 dB from its BICM limit (the code alone); OFDM 4-7 dB. measure.theory_ber counted the cyclic prefix as useful (optimistic by the CP share, 0.8-1.9 dB); with that fixed narrow / ultra's block receiver loses only 0.1-0.4 dB, room / air 3-8 dB at their threshold in the per-symbol timing estimate and no frequency smoothing; PAPR clipping ~0.5 dB; narrow keeps ~1.5-2 dB unexplained in the soft bits. theory_ber fixed, the test at 0.5 dB, rules in RULES 6. Follow-up: on the stream's short blocks per-symbol timing changes nothing; the loss was the fixed freq_smooth 0, now chosen per block (RX-35): room / air 0.13-0.32 dB, sim 176 -> 181 complete |
| E59 | 12-17 | A LoRa-like chirp text mode? (stage 1, genie sync) | chirps equal M-FSK on AWGN (theory) but fail on every HF model (0.5 ms chips against 0.5-4 ms paths); a reference LoRa (hard Hamming 4/8) is 2-4 dB behind soft LDPC. M-FSK + LDPC 1/2 works everywhere: SF4..10 = 250..10 bit/s from -6..-21 dB (AWGN), -2..-18 (hf_moderate), works on hf_disturbed; at fsk4's rate (16-FSK, 250 bit/s) +2 dB AWGN, +4 HF good / moderate, +9 HF poor, -1 FM. Sync / header at the threshold: stage 2 |
| E60 | 12-17 | M-FSK family, stage 2a: real sync at the data's threshold | Costas arrays in the mode's own symbols (4 per block, 7 symbols each, 5-10 % of the airtime) + 8 candidates confirmed by the codeword: 0 dB loss against genie sync on all 7 channels, SF4..10, with 30 ppm, +-200 Hz offset, 1 Hz/min drift (2 arrays lose 2-4 dB on HF: fades). Header inside the codeword (H2). Detector threshold 3.5: white noise 0 / h, live corpus 3-111 false starts / h (one LDPC decode each). GFSK only for SF4 (large-M jumps smear) |
| E61 | 12-18 | ggwave against our modems: short and long texts, same channels | per bit ours is ahead: at ~83 bit/s fsk16 -6.3 dB vs ggwave Normal +1.4 (average SNR), -6.3 vs +9.8 (peak); ggwave's 6-tone modes lose ~2 dB to their start marker and the rest in the modem; its 1-tone MT modes (fixed length, no marker) are even with our FSK curve at 45 bit/s, 3 dB behind at 15-23. Short texts are ggwave's: 10 B in 1.1-1.8 s (MT 1.8 s at -9 dB) against our 6.4-12.4 s minimum. ggwave gives wrong texts silently (10 B: up to 8 %), ours 0 of 14 416. Live ultrasound: ultra-bpsk ~10 dB more robust than ggwave's ultrasound |
| E62 | 12-18 | Short texts: one codeword instead of two; short 5G NR codewords | one codeword halves a 10 B text's airtime (fsk16 9.2 -> 4.9 s, fsk64 24 -> 12.4, fsk4 12.4 -> 8.3) at 0 dB cost for fsk4 / 64 / 256 on ideal, acoustic and fm, +0.7..0.8 for fsk16, +0.8..1.1 for the BPSK modems; 10 B is 2 % of the data airtime (33 B wrapped file + 14 B packet in a 255 B codeword x 2); 5G NR short codes vs ldpc12 (BPSK AWGN): K 128 rate 1/2 +1.0 dB, rate 1/3 +0.35; estimate K 128 in fsk16 0.74 s at ~-5 dB, fsk64 2.3 s at ~-10 |
| E63 | 12-18 | A short M-FSK block with the real receiver (E60's sync, 5G NR K 128 / 400) | K 128 at rate 1/3 beats today's 2040-bit block by 1-3 dB on ideal, fm and HF in a quarter of its time (fsk16 0.99 s at -7 dB ideal, fsk64 2.94 s at -12, fsk256 9.7 s at -17); rate 1/2 loses 1-3 dB on fading channels; K 400 rate 1/2 = today's threshold in half the time; 0 wrong decodes; 0 false codewords from noise or the live corpus (6150 blocks a code and SF), only the all-zero word from silence (a CRC with a non-zero start rejects it); capacity: K 192 at rate 1/3 = K 128's thresholds at 0.5 dB, chosen (one code, 21 bytes) |
| E64 | 12-18 | What the M-FSK search costs the receiver | live corpus: 19.9 % of the receiver's time (0.012 s per audio s, ~1.2 % of one desktop core), +25 % over the receiver before M-FSK; on white noise 0.3 % of a core, no decode; most of the corpus cost is likely false-candidate decodes on other signals (not split yet). Not expensive: no switch |
| E65 | 12-18 | Costas patterns for the short block; the frame's half-block repeat | own patterns for the short block cut the false candidates one kind makes in the other's detector near the threshold from 135 / 240 to 1-3 / 240; the frame P Q P Q repeats every half block (14 coinciding cells on one block, 28 on two back to back): 234 / 240 self side lobes over the threshold; 4 distinct arrays in both blocks (as FT4): worst 5 cells, 1 / 240 near the threshold. Accepted: long A B E F (TX-22), short 4 own |
| E66 | 12-18 | The M-FSK modems in the ultra band against ultra-bpsk, phone still and moving | a 10 B text, no pilot: ultra-fsk16 -7.0 dB still, -7.1 moving (1.98 s), ultra-fsk64 -12.1 / -8.0 (4.57 s), ultra-fsk256 -17.1 still, fails moving (13.4 s); ultra-bpsk +1.2 / +12.8 (9.36 s): ultra-fsk16 ~8 dB better still, ~20 dB moving, 4.7x shorter. The pilot gives M-FSK nothing (its apparent 1.3 dB was the simulator counting the pilot-only lead and tail as signal): removed. Accepted: TX-24 / RX-40 |
| E67 | 12-18 | Wide-spaced 64-FSK (31.25 Hz tones, 128 ms symbols) against fsk64 / fsk256; a per-symbol Doppler tracker | numpy prototype calibrated on the core (fsk256 -17.1, fsk64 -12.0 still): wfsk64 -18.0 still, -14.8 moving (fsk256 fails), ssb -18.1, fm -17.1, hf_moderate -16.0, hf_poor -16.3: never behind fsk256, per bit equal or +0.8 dB, 24 % longer. The tracker (tried only when the plain decode fails) gives fsk64 +2.7 dB moving (-7.5 -> -10.2), not fsk256. Proposed: tracker first (RX only), then wfsk64 for ultra-fsk256 |
| E68 | 12-19 | The room as a channel: what limits M-FSK live | run 30's IRs and live run 31 (three rooms, touching, one room 2-3 m; tones, swept sines, per-symbol genie): the room's echo, not noise. Three rooms away ultra-fsk16 has own tone / noise 7.0 dB but / previous tone 2.8 dB, 61.5 % symbol errors, half of them an echo of the last 3 symbols (chance 20 %): fails; fsk64 36 % (passes), fsk256 3 %; at 2-3 m 0 % for all. The devices ring for nothing (touching: -50 dB at 8 ms) and fall steeply above 11 kHz; the room adds ~52 dB with +-6..10 dB holes and ~70-80 ms decay; 0.5-2 kHz echoes even in one room. Next: a simulator room channel calibrated on run 31, then the receiver |
| E69 | 12-19 | The M-FSK noise threshold on real hardware: recorded touching, noise added | live run 32 (all M-FSK, audible and ultra, text and file) + white noise, 12 seeds a point, against the sent signal + the same noise: live is the same or up to 1.4 dB better for every M-FSK (the hardware's unequal tone levels help noncoherent detection: the sent signal shaped by that response alone reproduces it); the clocks (+11 / +12 ppm) and devices cost nothing, the simulator's noise thresholds hold, E68's losses are the room's. narrow-bpsk loses 1.2-2.0 dB live; real noise (rooms, speech, a fan, a carrier) at the same in-band power costs M-FSK 5-19 dB (narrow-bpsk often gains): one noise level for every tone, a per-tone level next; switch-mode supplies fill the ultra band with hash (+20..+28 dB nearby), the audible band stays quiet |
| E70 | 12-19 | The live receiver at its threshold: M-FSK touching, noise played with the signal | live run 34, SNR ladders in 2 dB steps, the app decoding: fsk16 -6 / fsk64 -10 / fsk256 -15 received, -8 / -12 / -17 not: E69's sent thresholds within ~1 dB, with the laptop's fan or without; the app = the offline receiver. The microphone's own noise as the noise (the signal alone, quiet) is not possible on this laptop: a 16-bit DAC after the digital volume drops a quiet signal. Noise from the right speaker (way C): white = the same thresholds; rooms / speech / fan 3-6 dB milder than offline (the small speaker cuts their low part); one carrier costs fsk64 ~8 dB, fsk256 >= ~12 live; a false SSTV VIS on it |
| E71 | 12-19 | A noise level per tone in the M-FSK soft bits | the sync was never the problem (genie = Live); a level per tone (the colour pooled over +-125 Hz, a narrow line over ~0.5 s) and the likelihood with it: E69 `mix` one carrier fsk64 / fsk256 / ultra +1..+3 dB -> <= -26, fsk16 -0.6 -> -12.2; rooms, speech, fan 2-10 dB better (fsk256 speech -7.6 -> -15.4); white noise ~0.03 dB (RX-44) |
| E72 | 12-19 | An early M-FSK hint from a block's first Costas arrays | the first array alone is no hint (ordinary live sounds score up to 11.4 on its 7 cells, M-FSK data up to 12); the first two at 8.5: none on 4 h white noise (max 3.2), 4.9 h of live audio without M-FSK (max 7.8) or 4.7 h inside simulated M-FSK transmissions (max 8.3), every block start at 6 dB over its threshold hinted; ~1/4 block after the start (fsk256 long ~10 s instead of ~36 s); CPU +0.7-0.9 ms per second of audio. The early end from the same two arrays where the next block would start (< 1.6: none; a block >= 2.0 even 3 dB under its threshold): a cut-off fsk64 done 4.2 s after the cut, not 23.6; live M-FSK runs 31-34 408 / 408 the same. The end sound (B, two tones, the author's choice of 4): no detector takes it for a start. Accepted: TX-25 / RX-45 |
| E73 | 12-20 | The M-FSK hint by tiers: the first array alone for strong signals | the first array at >= 13.0 (its cap 13.86): no false hint on 4 h of white noise or 5.7 h of live audio without M-FSK (max 11.4), 0-0.7 an hour inside M-FSK (harmless for the zoom); every block from 12 dB over its threshold, fsk64 / fsk256 mostly from 6 dB; beside the two arrays (8.5) as a tier of its own: the author's live fsk64 hinted 0.8-2.2 s after the start instead of 4.9 s; the rest of the delay is the ~2 s normalisation block (next: a causal reference) |
| E74 | 12-20 | Room modems that use the echo: M-FSK hopping over 4 tone groups + a RAKE; a ceiling on a symbol's SNR | on measured rooms (run 30 / 31 IRs) fsk64 fails at every SNR at 2-3 m and through three rooms; hopping (frame symbol p in contiguous group p mod 4, SF - 2 bits) + summing the echo over 4 symbols with the profile from the block's own Costas cells: room-fsk64 (50 bit/s net) from -8 / -6 / -4 / -4 dB, room-fsk256 (18 bit/s) -12 / -12 / -10 / -10 (touching / 1 m / 2-3 m / three rooms), the core end to end; white noise -12 / -17 (10 / 10); RAKE ~2 dB, contiguous vs interleaved groups 2-10 dB; SF 4 fails (8 ms symbols). Found on the way: fsk64 / fsk256 FAILED on strong signals (20-30 dB) with echo or a steep response (confident wrong LLRs): a 20 dB ceiling on a symbol's SNR in the soft bits fixes it (fsk256 then -12 / -10 / -8 / -6 in the same places), live M-FSK runs 31-34 408 / 408 the same, E60 / E63 thresholds unchanged. At equal rate room-fsk64 ~ fsk256 (2.1x faster, 2-4 dB less robust), room-fsk256 +1..+3 dB over fsk256 in rooms. Accepted: TX-26 / RX-46 (experimental, B20) |
| E75 | 12-20 | Plain M-FSK through a room's echo by a sequence estimator (BCJR + PSP), then turbo equalization; what the eye sees on the waterfall | the far room's fsk64 (live runs 36 / 38 / 39): symbol by symbol 1 of 9 blocks, BCJR 9 / 9, BCJR + PSP 9 / 9 (12-22 % symbol errors); measured rooms (simulation): fsk64 decodes at 1 m (-2 dB) and 2-3 m (0 dB) where it failed, fsk256 through three rooms (-6 dB); fsk16 no gain at any memory. Through three rooms (live run 40) fsk64 36-40 % errors, 66 % of them the previous tone; ideal removal of the 1-3 previous tones leaves 22 %; per-tone normalisation, window shift / shape lose; room-fsk64 8 %. The core: after the plain ways fail, 2 candidates with score >= 8 (RX-47, B21); white thresholds and the live M-FSK corpus unchanged + 9 new decodes; turbo (Python, temperatures 0.3 / 0.1 / 0.04): run 40 3 / 3, simulated 1 m -2 -> -4 dB, no wrong decode in 900; with the core's math (max-log, min-sum) the first pass already reaches 1 m -4 dB and turbo moves no simulated threshold (live 1 -> 3 of 3): postponed; 70-83 % of the bit LLRs beyond the core's clip to +-50 |
| E76 | 12-22 | A false M-FSK hint from a complete file's own repair block | a short file (3 blocks) is complete after 2; the third, still sounding, was hinted as another mode's start: fsk16 0 / 8, fsk64 8 / 8, fsk256 4 / 8 files; the hints now wait for the probe of the next block (there 9.7-13.9, none 1.9-2.0): 0 / 24; decoding unchanged |
| E77 | 12-22 | Echo-resistant M-FSK (hopping + RAKE) in the ultra band, simulated | room-fsk64 at 17-20 kHz: -6 dB through three rooms (ultra-fsk64 0), -3 moving (nothing else decodes), no gain up to 2-3 m; room-fsk256 no gain; accepted as ultra-room-fsk64 (B24) |
| E78 | 12-22 | The OFDM modems in measured rooms | the late echo costs bpsk / qpsk nothing up to 2-3 m, 10 dB or everything through three rooms; a receiver fault found and fixed (room-bpsk / -qpsk timed symbol by symbol fail in a long dense echo: RX-48, B22; three rooms never -> +25 dB); ultra with 32 + 80 ms: three rooms bpsk +16 -> +9, qpsk never -> +16 at the same airtime, bpsk moving -3 dB: accepted (B24) |
| E79 | 12-22 | Faults looked for in air, ultra and narrow OFDM | found: the window follows the strongest arrival, not the first (air-64qam 11 -> 22 dB in such a room): a second window for a failed block (RX-49, B23); not faults: channel averaging (+-4 symbols is right), ultra's threshold in rooms (notches, as the LDPC theory says), narrow |
| E80 | 12-22 | The ultra-room modems, end to end in measured rooms | three rooms: bpsk +16 -> +9 dB, qpsk never -> +12, fsk64 0 -> -6 (moving: never -> -3), at ultra's speed for the OFDM ones; at 2-3 m 16qam +25 -> +20; bpsk moving at 2-3 m ~3 dB worse. Accepted: TX-27 / RX-50 (experimental, B24) |
| E81 | 12-22 | A segment's first block (narrow, ultra) | live narrow-1024qam lost the first block of every segment (0-2 of 8 codewords): its own channel estimate over +-4 symbols is too noisy; +-16 as a second try: 7-8 of 8, HF unchanged (RX-51, B25) |
| E82 | 12-22 | How a loss of sensitivity is noticed | the live regression held mostly retired codes and its `compare` did not see a 3 dB error of the SNR; now 127 more recordings, a verdict on lost codewords and SNR, a table of codewords at every modem's threshold (`margin quick`: 0.25-0.5 dB in one modem), thresholds in dB for every modem, still / echo / moving (`margin db`) |
| E83 | 12-23 | The soft bits' weights | six faults of the weights, none on air: loud input, two modulations in one codeword, a repeat at another volume, a whistle in narrow, a slightly wrong clock, a short room-64qam block; three independent noise sets: 91 cases of 104 better, none worse; live 411 -> 412 complete, lost codewords -18 % (RX-55, B26) |
| E84 | 12-23 | A foreign tone near 7 kHz | taken for the air pilot, it stretched narrow, room and fsk4: 0 of 4 transmissions at 20 dB under the signal; the delay stands still for a modem without a pilot, the stretched second is made again: 4 of 4 (RX-57, B28) |
| E85 | 12-23 | room-256 / 1024 / 4096qam with blocks of 8 codewords | 4 codewords are 3-4 symbols, no longer than the pilots' period: nothing received in an echo of 13.3 ms, with 8 all of it; thresholds 1.1 / 1.5 / 3.7 dB lower in noise, 0.8 / 2.2 / 8.3 with a short echo; the price is dropouts, 35 -> 28 of 75 (TX-28, D3) |
| E86 | 12-23 | Which number shows an M-FSK block's margin | every M-FSK packet was coloured "easily"; the LDPC's iterations (<= 2 / <= 4 / more) tell the margin class right in 73 % for all blocks and paths with one pair of limits, wrong symbols 67 %: a room's echo makes about twice as many of them at the same margin |
| E87 | 12-23 | The channel estimated cell by cell | a Wiener filter whose likeness is read from the block's own pilots: air-64qam in a moving hand received (4 -> 100 of 128 codewords), air-16qam in a simulated hand 6.5 dB better, still modems 0-2.3 dB; live 412 -> 419 complete, codewords lost in the first pass -59 % (RX-58, B29) |
| E88 | 12-26/27 | A small movement in a room | among echoes the Doppler pilot's phase turns by itself and spoils what it should mend: a lost block read again without it, then decoded in rounds with its data as pilots. Measured rooms at 1 m, +-0.7 cm: wide-room-qpsk 58 -> 0 % lost, air-qpsk 43 -> 0; 16QAM in a hand stays lost; live little to gain so far (RX-61, B36, B37) |
| E89 | 12-27 | Modems for a phone that moves | echo x Doppler spread is the least share of the signal that learning the channel costs, so movement, echo, speed: two of three. 80 + 30 ms, every 2nd cell a pilot, each codeword in its own part of the band: 5.1 / 4.4 / 3.0 / 2.0 kbit/s at 0 / 10 / 15 / 20 cm/s where today's QPSK gives nothing from 10 on; the same up to 7 kHz loses 0 % at 15 cm/s, 3 % at 20; ultrasound without its tone passes 6 cm/s (simulated; B38) |
| E90 | 12-27 | The link's frames in movement | room-qpsk-x7 with symbols of 160 ms for 320: 24 of 24 at 20 cm/s (18), 17 at 50 (0), 1 dB more sensitive (J12). A hopping short block (the noncoherent RAKE of room-fsk64's room block) at 16 tones, 2.5 s, or 32, 3.5 s: whole at every speed to 1 m/s, by ultrasound too, where ultra-qpsk-x7 is lost from 6 cm/s (simulated) |
| E91 | 12-27 | The slow OFDM and M-FSK data in movement | room-qpsk-x3 / -x11 with symbols of 160 ms hold 20 cm/s whole, at 0.1-0.4 dB (B39); by ultrasound OFDM can be brought to 10 cm/s, ultra-fsk64 as it is holds 50, ultra-fsk16 is lost from 2 (simulated) |
| E92 | 12-27 | Can the receiver tell a movement, and what the link gains by it | the channel's speed of change in radians a second: no still block of 157 over 1.4, 67 of 68 from 10 cm/s on; the frames tell it too, less surely; with steps for movement 20 kB in 77 s for 164 (J15). An echo is not told |
| E93 | 12-27 | The link when nothing comes of a burst, and its first step | a phone swung all the time: 21 kB in 572-601 s, before in hours or never; both sounding at once 1.3-1.6 times a session before, 0-0.03 now; air-qpsk from 9.9 dB on (J16) |
| E94 | 12-28 | Where the PC app's 11.4 GB were | the window's Direct3D drawing, ~90 kB a frame, only in the program without a console; by OpenGL flat; the core flat at ~200 MB
| E95 | 12-28 | Where the minutes of Stop go | the second pass over lost dense transmissions, block by block on one core; 4 at a time: 20.2 -> 11.6 s, results the same |
| E96 | 12-28 | ultra against ultra-room, by density | dense: only the long symbol passes a room's echo; 16QAM and below: the short one bears movement better |
| E97 | 12-28 | 4096QAM with the long symbol | passes most rooms with an echo at rest, where the short one passes none; blocks of 16 codewords for ultra |
| E98 | 12-28 | Longer dense blocks, lo64's long symbol, 16QAM in movement, air's second window | the first two win at rest, 16QAM for a hand by ~20 %; 1024QAM passes a dense echo of 40 ms |
| E99 | 12-29 | eXtreme: the microphone at the speaker | 164 and 175 kbit/s in the blocks for 108, 1 MB in 56 s for 82; bears 5 and 3 dB more noise than run 67 had; nothing in a room (simulated on that run's channel) |
| E100 | 12-29 | eXtreme: how short a start can be | a mark of 20 ms and a header of one symbol are read at +22 dB of noise, the data dies at +3..5; 16 kB in 1.2 s; blocks of 3 symbols fail |
| E101 | 12-29 | eXtreme: a picture in less than a second | the header's known sound as a first look at the channel: blocks of 4 symbols whole 12 of 12 (run 69's channel), 13.5 kB in 0.95 s; 3 symbols not each time |
| E102 | 12-29 | Run 70: why long files did not end | one packet of 33 184 missing, "send more" never came to its part; a change of volume cost 5 blocks; the clock stands |
| E103 | 12-29 | The short start on other modems; live video | 0.12 s is enough for air-qpsk and denser (5.9 dB, in a room 16.5); live pieces pass where files do |
| E104 | 12-29 | The short start of air in echoes | one peak is never found with no direct sound; the echoes' energy together finds it; the first block is no worse |
| E105 | 12-29 | A few words by air-qpsk: how short a block may be | 8 codewords as good as 24 with no echo, up to 3 dB worse in echoes; 4 and 2 lost all in a measured room |
| E106 | 12-29 | For a new live camera: encoders, pieces, blocks | the phone's own AV1 encoder takes 3 ms a frame and holds 10 kbit/s; pieces with a key frame beat a picture renewed in strips; blocks under 2 s lose in measured rooms |
| E107 | 12-29 | The new live camera: one pass of the encoder, short blocks helped by those before, delays | rav1e in one pass holds 10-70 kbit/s at 5-10 ms a frame; 0.8 s blocks lose nearly as little as 2 s ones |
| E108 | 12-30 | Run 73 of the live camera: lost starts, the mark and the pilot, delays, the phone's time | a start on a loud echo is missed in 1 of 4; the mark threw the pilot by 0.29 samples, now 0.0017; 2.5 s of reserve holds every stream |
| E109 | 12-30 | False short blocks of M-FSK that made the detector deaf | 77 words of the code without their CRC in 2.5 h of live recordings; the CRC inside the detector: 0 |
| E110 | 12-30 | Short receipts through the real detectors | half the time without a loss; QPSK in 0.72 s loses 0.5-1 dB, in 0.90 s nothing |
| E111 | 12-30 | The silence between two turns of a link | 1.1-1.3 s through the air, 0.4-0.5 s of it not needed; the silence before a modem with a pilot not under 0.2 s |
| E112 | 12-30 | Ultrasonic frames without the wait for the tone's follower | told 0.1-0.2 s after the end, not 1.25; none lost: M-FSK needs no follower, QPSK is read by a copy at the tone's end |
| E113 | 12-30 | Run 76: what was lost, the start or the data | the mark alone for 2 messages of 4; 14 -> 25 of 26 headers with a rule of two thresholds |
| E114 | 12-30 / 31 | Runs 78-80: a room's noise in the hopping blocks, a header beside its mark, what the link forgot | ~1 dB in a real room's noise, 0 in white; 4 headers more of 163; receipts to a partner that hears badly 15 -> 7-9 s |

## 1. Milestones M1-M11 (the first prototype, up to 2026-11-25)

### M1 Minimal end-to-end (4-FSK, WAV loopback)

`encode.py image.jpg -> out.wav` and `decode.py out.wav -> image.webp`.
Simplest modulation (e.g. 4-FSK), no FEC. WAV loopback must decode perfectly.
**Done.** Implementation: continuous-phase 4-FSK, 250 baud (500 bit/s), Gray-mapped
tones 1000/1250/1500/1750 Hz, non-coherent detection. Linear-chirp preamble
800->2000 Hz (0.2 s) for timing. A 14-byte header (magic, version, codec, length,
CRC-32 of the payload, CRC-16 of the header), see `python/phonon/framing.py`.
A 320x240 test card at WebP q50 is ~3.9 KB, so ~63 s of airtime. That is slower than
Robot36, as expected for a 500 bit/s FSK; speed comes from OFDM (M5).

### M2 Channel simulator, BER vs SNR

channel simulator, plus measurement of BER/success rate versus SNR.
**Done.** `phonon/channel.py` models `ideal`, `cable`, `fm` (300-2800 Hz, 750 us
emphasis, soft limiter after pre-emphasis), `ssb` (300-2700 Hz, 20 Hz offset) and
`acoustic` (500-7000 Hz, echoes at 1.5/6/15 ms). SNR is defined in a 3 kHz bandwidth.
The ideal-channel BER matches the textbook non-coherent 4-FSK curve (this is a unit
test). Results for 4-FSK 500 bit/s, a 4000-byte frame with no FEC, 3 trials/point:

| Channel  | SNR for 100 % intact images | vs ideal |
|----------|-----------------------------|----------|
| ideal    | 4 dB                        | -        |
| cable    | 4 dB                        | 0 dB     |
| ssb      | 3 dB (offset corrected)     | ~0 dB    |
| fm       | 4 dB                        | ~1 dB worse BER |
| acoustic | 11 dB                       | ~7 dB worse     |

Findings: (1) a single-chirp preamble broke under frequency offset; replaced by an
up/down chirp pair (later by the Costas preamble, M8; DECISIONS C1). (2) The receiver needed an input band-pass for the
preamble search. (3) Echoes longer than the 4 ms symbol (6 and 15 ms) cause
inter-symbol interference: the acoustic channel costs ~7 dB. OFDM needs a cyclic
prefix longer than the echo spread, or MFSK needs longer symbols / guard time.
(4) Without FEC, "intact image" needs BER below ~3e-6, so success goes from 0 % to
100 % within ~2 dB: this is the cliff effect that FEC (M3) must move left.

The chirp pair (from the old "open questions", superseded by M8's Costas preamble): a
single chirp couples frequency and time (a 20 Hz offset moved the timing by 3.3 ms, close
to a whole 4 ms symbol). With an up + down pair, 800-2000 Hz, 0.2 s each, the average of
the two correlation peaks gives timing independent of the offset and their difference
the offset itself (verified for -80...+100 Hz, error < 1 Hz); the search uses a
zero-phase input band-pass.

### M3 Packets, Reed-Solomon, interleaving, erasures

packetization with CRC + inner FEC + interleaving.
**Done.** Self-describing packets + RS(255,223) + block interleaving (D=4).
The ideal-channel codeword failure rate matches binomial theory (unit test).
SNR (3 kHz) for 100 % intact 4000-byte images, 3 trials/point:

| Channel  | no FEC | RS(255,223), D=1 | RS(255,223), D=4 | FEC gain |
|----------|--------|------------------|------------------|----------|
| ideal    | 3 dB   | 0 dB             | 0 dB             | 3 dB     |
| fm       | 5 dB   | 0 dB             | 0 dB             | 5 dB     |
| acoustic | 10 dB  | 3 dB             | 3 dB             | 7 dB     |

Cost: +31 % airtime for the 320x240 test card (63 s -> 83 s): RS parity 12.5 %,
packet headers 6 %, padding repeats, longer preamble.
FEC gains the most where errors are not plain AWGN (FM limiter/emphasis, acoustic
echoes). Interleaving makes no difference on these channels, as expected for
random (non-bursty) errors.

Bursty `fm_fading` channel (FM + 150 ms dropouts, 0.2/s on average; ~16 dropouts
in one 83 s image), 5 trials/point, packet loss at SNR >= 5 dB:

| Config            | packets lost | images intact |
|-------------------|--------------|---------------|
| no FEC            | 50-70 %      | 0 %           |
| RS(255,223), D=1  | 13-28 %      | 0 %           |
| RS(255,223), D=4  | 0-13 %       | 0-100 % (typically 40-80 %) |

Findings: (1) Interleaving cuts packet loss by ~3-4x on bursty channels, but FEC +
interleaving alone cannot guarantee a complete image: some packets are always lost,
and without a return channel nobody can ask for them again. This is exactly the job
of fountain codes (M4): send ~10-15 % extra packets, the receiver keeps any K of
them. (2) A dropout over the single preamble lost the whole image (~11 % of
transmissions). Fixed partly: each chirp is now searched independently and one
surviving chirp is enough. The real fix is periodic sync marks inside the stream
(M6), which also lets a receiver join mid-transmission. (3) Dropouts are silence,
so the demodulator can detect them (low energy in every tone). Marking those bytes as
RS *erasures* instead of errors doubles what RS can repair (32 erasures vs 16
errors per codeword). Cheap; worth doing before or with M4.
**Done (with M4):** the demodulator reports per-byte quality (weakest symbol level /
median level); bytes below 0.4 are passed to RS as erasures (receiver-only change).
On `fm_fading` at SNR >= 3 dB: packet loss 0-11 % -> **0 %**, images 25-100 % ->
**100 %** (52/52). No change on `ideal` and `acoustic` (no false-erasure penalty).

### M4 Fountain code

fountain codes (LT first, then RaptorQ).
**Done**, with a random linear fountain code instead of LT (T1) and RS
erasure decoding (M3 finding 3). Results, 4000-byte images, 4 trials/point:

- `fm_fading` (0.2/s x 150 ms dropouts): erasures alone already give 100 % from 3 dB;
  repair symbols add nothing there.
- `fm_mobile` (0.5/s x 300 ms dropouts = 15 % of the time muted) with RS(255,223):
  50-80 % packet loss at any SNR, nothing gets through, repair symbols or not. Each
  interleaved codeword collects ~38 erased bytes on average, RS(255,223) repairs 32.
- `fm_mobile` with **RS(255,191)** (64 parity bytes): packet loss drops to 0-26 %,
  the range where the fountain code works. Images intact, average over SNR 3-12 dB
  (40 images per config):

  | Config                      | images intact | airtime (320x240) |
  |-----------------------------|---------------|-------------------|
  | RS(255,191), D=4 +erasures  | 82 %          | ~98 s             |
  | ... +20 % repair            | 92 %          | ~114 s            |
  | ... +50 % repair            | 98 %          | ~147 s            |

Lessons: (1) inner FEC strength and fountain overhead must be balanced to the channel:
the fountain can only cover a moderate packet loss, the RS code must keep it there.
This is a natural "profile" parameter for M6 (e.g. ROBUST = RS(255,191) +50 %). (2) The
main value of the fountain code on a one-way link is structural, beyond what these
single-transmission sweeps show: a receiver that joins late, a looping broadcast,
several receivers losing different packets. Those need periodic sync (M6) to measure.

### M5 OFDM, clock drift, PAPR, peak SNR

OFDM modem with pilots and adaptive modulation; MFSK fallback.
**Done** (details in T3): OFDM BPSK/QPSK/16QAM in 400-2600 Hz, common modem
interface, clock-drift tracking for both modems, PAPR reduction, `--ppm` and
`--snr-ref` in the simulator. 4000-byte image, RS(255,223) D=4 + erasures + 20 %
repair, clock error 30 ppm, 3 trials/point. SNR from which every image arrives:

| Channel / SNR reference | 4-FSK (99 s) | BPSK (37 s) | QPSK (19 s) | 16QAM (10 s) |
|-------------------------|--------------|-------------|-------------|--------------|
| ideal, average          | +1 dB        | +5 dB       | +9 dB       | +15 dB       |
| fm, average             | +1 dB        | +7 dB       | +9 dB       | > 21 dB      |
| ssb, average            | -1 dB        | +7 dB       | +9 dB       | +17 dB       |
| acoustic, average       | +3 dB        | +15 dB      | +17 dB      | > 21 dB      |
| fm_fading, average      | +3 dB        | +11 dB      | +21 dB      | > 21 dB      |
| ideal, **peak**         | +1 dB        | +9 dB       | +13 dB      | +21 dB       |
| fm, **peak**            | +3 dB        | +15 dB      | +19 dB      | > 27 dB      |
| ssb, **peak**           | +1 dB        | +13 dB      | +15 dB      | +23 dB       |

(The "average" runs had no PAPR reduction; the "peak" runs had it.)

Conclusions: (1) Clear speed/robustness trade-off: each speed step (x2.7, x5, x11)
costs 4-6 dB. On a good FM link (>= ~20 dB peak SNR; full quieting gives 30-40 dB)
QPSK sends the image 5x faster than 4-FSK. (2) On a peak-limited radio there is a gap
between ~3 dB (4-FSK) and ~15 dB (BPSK) where only the slow mode works: candidates to
fill it are soft-decision LDPC and FM pre-emphasis compensation (the radio's
pre-emphasis lifts the OFDM top carriers ~8 dB into the limiter; fm costs OFDM ~6 dB
vs ideal at the peak reference). (3) OFDM with an 8 ms cyclic prefix fails on the
acoustic channel (echoes up to 15 ms): the ACOUSTIC profile needs a longer prefix.
(2) and (3) feed directly into the M6 profiles.

### M6 Segments + header, profiles narrow / acoustic / wide

preamble + header with automatic mode detection; bandwidth profiles.
**Done.** Segments with preamble + RS-protected 4-FSK header every ~10 s; the receiver
is settings-free, joins late, and survives lost preambles/headers (layout inferred
from one good header). Profiles `narrow` / `acoustic` / `wide` with scattered pilots.
Peak-referenced SNR, 30 ppm clock error, 4000-byte image, RS(255,223) D=4 + erasures
+ 20 % repair, SNR from which every image arrives:

| Channel  | Mode            | Airtime | SNR (peak) |
|----------|-----------------|---------|------------|
| acoustic | fsk4            | 104 s   | +8 dB      |
| acoustic | narrow-qpsk     | 20 s    | +23 dB     |
| acoustic | acoustic-bpsk   | 21 s    | +20 dB     |
| acoustic | acoustic-qpsk   | 11 s    | +26 dB     |
| acoustic | acoustic-16qam  | 6.5 s   | +32 dB     |
| cable    | narrow-16qam    | 10 s    | +22 dB     |
| cable    | wide-bpsk       | 6.5 s   | +22 dB (4 dB grid; works partly at 18) |
| cable    | wide-qpsk       | 4.1 s   | +22 dB     |
| cable    | wide-16qam      | 2.8 s   | +34 dB     |

(SNR is in 3 kHz; `wide` spreads its power over 15 kHz, so its full-band SNR is
~7 dB lower than the number shown. A real cable gives 40+ dB.)

Findings while building M6: (1) a 15 ms echo makes the channel ripple every ~67 Hz;
a fixed pilot comb cannot follow it -> scattered pilots. (2) Unscrambled zero padding
in the last OFDM symbol added up to a huge peak that was clipped -> scramble the
padding too. (3) The sliding normalized correlation exploded in silence (energy ~0),
producing false "preambles" with scores of 80-190 -> energy floor. (4) FM pre-emphasis
compensation (`--fm-comp`, TX only): removes the limiter's error floor at high SNR
(narrow-qpsk BER at 27 dB peak: 1e-3 -> 2e-5) but costs ~3 dB at the threshold, because
after the radio's de-emphasis the top carriers arrive weaker against flat noise. Off by
default; a half tilt (3 dB/octave) may be a better compromise (not tried).
Limitation: the receiver assumes one transmission (one layout) per recording.

### M7 Picture modes whole / tiles / hybrid

progressive coding / UEP: image modes `whole`, `tiles`, `hybrid` (T4),
selectable by the user, compared with `sweep.py`.
**Done.** A transmission carries objects (packet v4 has `obj` + `obj_len`, each object
its own fountain code, packets of all objects spread evenly over the transmission).
The segment header (v2) carries the picture layout and the FEC type. `encode.py
--mode whole|tiles|hybrid [--grid CxR]`; `decode.py` writes the best picture it can
build (preview scaled up + every tile that arrived). `experiments/degrade.py` measures the result
and writes a contact sheet of what the receiver shows.

**Finding:** extra repair symbols alone did NOT make the preview survive on FM: below
the threshold the channel loses nearly every packet (all-or-nothing). Real unequal
protection needs a more robust modulation, so in hybrid mode the preview is sent in its
own segments with the next more robust modem (`pipeline.MORE_ROBUST`, e.g. QPSK ->
BPSK), interleaving depth 1, +100 % (min. 3) repair. The receiver handles each set of
segments with equal settings ("part") with its own layout grid.

fm, narrow-qpsk, peak SNR, 30 ppm, 320x240 test card, 4 trials:

| Mode   | Airtime | 14 dB          | 16 dB          | 18 dB       |
|--------|---------|----------------|----------------|-------------|
| whole  | 20.4 s  | nothing        | nothing        | full image  |
| tiles  | 27.4 s  | nothing        | nothing        | full image  |
| hybrid | 30.3 s  | preview (PSNR 20 dB) | preview  | full image  |

Hybrid buys ~4 dB of "still shows something" for +48 % airtime. Tiles do not help on
this channel (the same all-or-nothing loss hits every tile), only on bursty channels
and late joining. **Decided: `whole` is the default mode** (shortest airtime);
`hybrid` is an option (`encode.py --mode hybrid`) for marginal links where a blurry
picture is worth +48 % airtime.

### M8 Hardware stage: probe, room profile, Costas preamble, codec2 / SSTV, header v3 / v4, fast header

real audio paths, in the order acoustic ->
cable -> radios. Procedure and log: [HARDWARE_TESTS.md](HARDWARE_TESTS.md).
**H0 done:** `probe.py` (a 12.8 s probe: preamble pair, noise gap, exponential sweep,
1 kHz level steps) measures the frequency response, peak-referenced SNR per profile,
echo energy outside each profile's prefix window (cp - backoff), clock ppm, AGC /
limiter and distortion. Checked against analytic channels (tests/test_probe.py:
SNR within 1 dB, ppm within 3). Recordings in any format and rate are accepted
(PyAV + polyphase resampling); a simulated phone recorder (44.1 kHz, AAC 128 kbit/s)
still decodes acoustic-16qam.
`hwtest.py`: the probe plus one transmission per modem in one file (2-4 min), so a
test is one playback, one recording, one command; the recording is cut into
sections from the probe's preamble and measured clock ratio.
**Header v3 (echo-robust).** The real recordings showed that the 4-FSK header (4 ms
symbols, fixed tones) is the weak link: without a header nothing is received, and a
room's notches kill one header tone in every symbol that uses it (98 % errors on one
tone). Header variants compared on the measured responses, random reverberant rooms
(direct sound + exponential tail, 10-80 ms, DRR -5..10 dB), FM, SSB and AWGN
(peak SNR, 30 ppm, header decoded out of 30-60):

| Header                             | Length | Harsh random rooms | run1 / run2 | AWGN / SSB / FM works from |
|------------------------------------|--------|--------------------|-------------|----------------------------|
| v2: 4-FSK 250 Bd                   | 0.54 s | (fails in run1)    | 0 % / 7-87 %| -2 / 0 / +2 dB             |
| 4-FSK 62.5 Bd                      | 2.18 s | ~90 %              | 87-100 %    | -8 / -8 / -4 dB            |
| **4-FSK 62.5 Bd + hopping (v3)**   | 2.18 s | **95-97 %**        | **100 %**   | **-8 / -8 / -4 dB**        |
| 4-FSK 83.3 Bd + hopping            | 1.63 s | 83-88 %            | 88-100 %    | -6 / -6 / -2 dB            |
| 4-FSK 125 Bd + hopping             | 1.09 s | 62-70 %            | 0 % / 100 % | -4 / -4 / 0 dB             |
| 16-FSK 62.5 Bd, rotated tones      | 1.09 s | 55-65 %            | 100 %       | worse than 4-FSK           |
| 16-FSK 41.7 Bd, guard window, rot. | 1.63 s | 65 %               | 100 %       |                            |

Findings: (1) frequency-selective fading (notches), not only echo length, breaks
FSK; hopping (symbol k shifted by hop[k mod 4] = 0/62.5/125/187.5 Hz) spreads a
notch over 1/16 of the symbols, which RS corrects. (2) A receive-side guard window
(integrate only the end of each symbol) costs more energy than it saves. (3) 4-FSK
with 250 Hz spacing beats 16-FSK in reverberant rooms. **Decided: v3 = 4-FSK, 62.5 Bd,
hopping**, `modem_fsk.HEADER_PARAMS` (header version byte 3). Cost +1.6 s per segment
(segment interval unchanged, ~10 s; can be raised later if the overhead matters).
sweep (peak, 30 ppm, LDPC): fm / ssb narrow-qpsk unchanged (ssb 16 dB: 67 -> 100 %);
on run2 with acoustic-bpsk the BER at 10-20 dB falls from 50/30/23 % to 33/20/10 %
(headers now decode); at 25-30 dB both are data-limited (BER ~2 %): the OFDM data
needs a guard interval for ~40 ms echoes next (a "room" profile).
Note: the average-power SNR covers the whole transmission, so the longer constant-
envelope header raises it ~0.7 dB for the same noise on the OFDM data.
**Room profile.** Real rooms reflect for ~40 ms (walls, ceiling), beyond acoustic's
17 ms guard: acoustic SIR 13-16 dB on the measured paths caps QPSK/16QAM. New OFDM
profile `room`: 800-6000 Hz, FFT 3840 (80 ms symbols, 12.5 Hz spacing, 416
carriers), prefix 45 ms, backoff 3 ms -> echoes up to 42 ms tolerated; the prefix
share stays ~1/3, so the rate drops only 4 % (room-qpsk 4992 vs 5200 bit/s). Modem
ids 10-12 (room-bpsk/qpsk/16qam). The probe now reports room SIR 19-22 dB on the
same paths. Two receiver fixes came with it (no format change):
- Clock drift inside a block: the timing was a +-12-symbol moving average, which
  flattens the drift in blocks shorter than the window (room-16qam: 7 symbols of
  80 ms; BER 3e-3 at 30 ppm on an ideal channel). Now the drift rate is measured
  over the block (pilot-pair phase turn over a long lag, a multiple of the pilot
  period so the channel phase cancels), removed, the rest smoothed as before, and
  put back: BER 0 at 30 ppm; room-16qam 5e-4 at 60 ppm (was 5e-2).
- Blocks shorter than the pilot period (e.g. room-16qam or wide-16qam with
  interleaving depth 1 = 2 symbols) left half the carriers without any pilot look,
  equalized with a zero estimate (BER ~0.3). Now interpolated from neighbours.
sweep, peak SNR, 30 ppm, LDPC D=4 +20 %, image ok % at 30 / 35 / 40 dB:

| Channel       | acoustic-qpsk | room-qpsk     | acoustic-16qam | room-16qam |
|---------------|---------------|---------------|----------------|------------|
| acoustic sim  | 100/100/100   | 100/100/100   | 100/100/100    | 33/33/100  |
| run1 (meas.)  | 0/0/0         | 0/67/100      | 0/0/0          | 0/0/0      |
| run2          | 0/0/0         | 0/33/67       | 0/0/0          | 0/0/0      |
| run3          | 0/0/100       | 0/33/100      | 0/0/0          | 0/0/0      |
| run4          | 0/0/0         | 33/33/100     | 0/0/0          | 0/0/0      |

BER at 40 dB on the measured rooms: qpsk 2.2-2.6e-2 -> 0.5-1.1e-2; 16qam
0.7-1.0e-1 -> 4-6e-2. Airtime (4000 B): room-qpsk 13.7 s vs 12.9 s. room-16qam is
still short of working in these rooms: with 7 symbols per block every carrier sees
only ~2 pilot looks, so the channel estimate is noisy (on the simple acoustic model
it needs ~5-10 dB more than acoustic-16qam). The real recording of run 4 measured
~42 dB, so room-qpsk should work there; room-16qam is to be seen. Narrow-qpsk on
fm/ssb: image success unchanged at every point.
**Preamble v2: Costas beeps + blip (no siren).** The up/down chirp (800 <-> 2000 Hz,
0.4 s, repeated every segment) sounds like a siren - not acceptable from a loudspeaker
in a country under air-raid alerts. Listening samples of 3 candidates (Costas beeps,
short chirps, noise burst); the author chose Costas. New preamble (`sync.py`, 0.39 s):
a 7x7 Costas array (FT8's 3 1 4 0 6 5 2), 50 ms tones, continuous phase, then 10 ms
gap and a 30 ms "blip" chirp 800 -> 2000 Hz. Findings on the way:
- Tones on a regular 200 Hz grid give timing side lobes every 5 ms at 0.90 of the
  peak (5 ms errors in noise). Tones moved by up to 60 Hz (searched): 775 1010 1245
  1425 1595 1745 1960 Hz, side lobes 0.54.
- Coarse score per slot, not over the whole pattern: otherwise a hypothesis 6 slots
  early (silence + 1 real tone) scored as high as the truth.
- Offset and timing searched jointly (a separate offset estimate was 1-3 Hz off at
  -6 dB, which flattens the coherent peak).
- In recorded rooms the Costas tones alone give poor timing (7 frequencies only: a
  forest of correlation peaks within +-12 ms; 6 ms late on run 1) and a biased offset
  (3-4 Hz). Hence the blip for timing (0-0.7 ms from the direct sound on all four
  rooms) and the offset from the phase turn within each tone (0.05-0.45 Hz).
Detection: score 0.3 = ~-4.5 dB (fsk4 data needs -2 dB); timing within 10 samples
down to -6 dB, within 2 samples for -300..+300 Hz offsets; noise, a steady tone, a
slow sweep and all data modems score <= 0.2.
**Receiver fixes found with it** (OFDM, no format change): (1) a residual offset of
0.3 Hz turned the common phase a full cycle in long blocks and wiped out the
per-carrier average (room-bpsk BER 0.49): the common-phase rate is now measured and
removed (tolerates ~1 Hz on room, 1.5+ Hz on the others). (2) The in-block clock-drift
estimate scattered -77..-5 ppm in rooms (true -12) and hurt more than it helped; the
pipeline now measures the clock ratio from all preambles of a part (or from the
blocks decoded so far) and passes it to the demodulator.
sweep, peak SNR, 30 ppm, image ok % at 25/30/35/40 dB, chirp -> Costas+blip:
room-qpsk run2 0/0/33/67 -> 0/100/100/100, run3 0/0/33/100 -> 0/0/100/100, run4
0/33/33/100 -> 0/100/100/100, run1 unchanged 0/0/67/100; room-16qam on the acoustic
model 0/33/33/100 -> 0/100/100/100, on the measured rooms still 0 up to 40 dB;
narrow-qpsk ssb 12/14 dB 0/0 -> 67/100, fm unchanged. Open: the per-tone offset
estimate keeps a 0.4 Hz bias on run 4; with the offset forced to 0 room-16qam decodes
there (replay at 40 dB).
**Comparison with existing systems (`compare.py`, 2026-11-24).** Same picture (test
card, 320x240, WebP 4.4 kB, PSNR 29.3 dB), same simulated channels, peak SNR in 3 kHz,
30 ppm, 2 trials per point. Lowest SNR at which the picture arrived complete in both
trials, and the airtime:

| System | Airtime | fm | ssb | acoustic | measured room (run 5 IR) |
|---|---|---|---|---|---|
| ours fsk4 | 114 s | 4 dB | **0 dB** | - | - |
| ours narrow-bpsk | 44 s | 12 | 12 | - | - |
| ours narrow-qpsk | **24 s** | 16 | 12 | - | - |
| ours acoustic-qpsk / -bpsk | **13** / 25 s | - | - | 20 | none up to 30 |
| ours room-qpsk | 14 s | - | - | 25 | 30 |
| codec2 DATAC1 (FreeDATA) | 35 s | 12 | 8 | 12 | 20 |
| codec2 DATAC3 | 104 s | 8 | 4 | 8 | 8 |
| codec2 DATAC0 | 144 s | 8 | 4 | 8 | 20 |
| SSTV Robot36, ideal receiver | 39 s | PSNR 16 dB at 12, 21 at 20 | 19 at 12 | 18 at 16 | 13 at 16 |
| SSTV Martin M1, ideal receiver | 117 s | 18 at 12, 25 at 20 | 22 at 12 | 20 at 16 | 13 at 16 |

codec2 sends the same WebP bytes in one burst (frame index + CRC-16 per frame, no code
across frames, clipping + TX band-pass on); "complete" = every frame arrived. SSTV: the
`sstv` package's decoder needs >= 20-25 dB, so the table gives an IDEAL receiver bound
instead (genie timing, only the tone-frequency noise counts; no real receiver beats it).
Findings: (1) we beat SSTV everywhere, even its ideal bound: at the same ~40 s,
narrow-bpsk gives the clean picture from 12 dB, Robot36 a noisy one (PSNR 16). SSTV's
remaining advantage is graceful degradation below our thresholds. (2) **codec2 is
more robust than our OFDM**: DATAC1 is 4 dB better than narrow-bpsk on ssb and as good
on fm while 20 % faster; DATAC3 works 4-8 dB below anything of ours except fsk4; in
the measured room DATAC3 decodes from 8 dB where our best needs 30. Our modems win only
on speed at high SNR (narrow-qpsk 24 s, acoustic-qpsk 13 s) and fsk4 at the lowest SNR
on ssb. Likely reasons, to be checked: longer LDPC codewords, less per-segment overhead
(our header-fsk4 is 2.2 s per segment), better channel estimation in echoes. (3) The
measured-room column looked harsher than the real recording (acoustic-qpsk decoded in
run 5); checked: it is not, see below.

**Why codec2 was better, and the first fix (2026-11-25).** (The picture is 3884 bytes,
not 4.4 kB as first written above.)
1. *Code rate.* Our only LDPC code was rate 7/8; it corrects ~1.5 % raw bit errors.
   At the SNRs where DATAC1 already worked our raw BER was 3-9 % (fm narrow-bpsk 8 dB:
   6 %; ssb 8 dB: 2.7 %; acoustic-bpsk 12 dB: 8.8 %), and the measured room has an
   error floor of ~1.7 % even at 40 dB (carriers in -30..-56 dB notches, echoes beyond
   the prefix). codec2 uses rate 1/2. Added `ldpc23` (2040,1360) and `ldpc12`
   (2040,1016): same construction and codeword size, new FEC ids. AWGN: every codeword
   decodes from Eb/N0 4.0 / 2.5 / 2.0 dB (7/8, 2/3, 1/2). Lowest SNR with the picture
   complete (compare.py, 2 trials; codec2 numbers from the table above):

   | Mode | Airtime | fm | ssb | acoustic | room (run 5 IR) |
   |---|---|---|---|---|---|
   | narrow-bpsk (7/8, before) | 44 s | 12 | 12 | - | - |
   | narrow-qpsk/ldpc12 | 44 s | 12 | **8** | 12 | **20** |
   | narrow-qpsk/ldpc23 | 32 s | 12 | 12 | - | - |
   | narrow-16qam/ldpc12 | 22 s | 16 | 16 | - | - |
   | narrow-bpsk/ldpc12 | 82 s | **8** | **4** | - | - |
   | acoustic-bpsk/ldpc12 | 46 s | - | - | **12** | 20 (1 of 2) |
   | acoustic-qpsk/ldpc12 | 24 s | - | - | 16 | 25 |
   | acoustic-16qam/ldpc12 | 12 s | - | - | 25 | 30 |
   | room-qpsk/ldpc12 | 25 s | - | - | 16 | 25 |
   | codec2 DATAC1 / DATAC3 | 35 / 104 s | 12 / 8 | 8 / 4 | 12 / 8 | 20 / 8 |

   So the thresholds now match DATAC1 (and DATAC3 on ssb, at 82 s instead of 104 s),
   except in the reverberant room. The measured-room simulation agrees with reality
   to ~3 dB: at the real run-5 conditions (11 ppm) acoustic-qpsk (7/8) needs 36 dB in
   simulation, the real recording decoded at 33 dB.
2. *Overhead.* For narrow-qpsk/ldpc12 the 43.8 s are 32.7 s of data blocks and 10.4 s
   of preamble + header (2.6 s per 10 s segment, 24 %); the data carry K = 35 packets
   plus 20 % fountain repair rounded up to whole blocks (44 sent, +26 %); packet
   headers take 11 % of each 127-byte packet. codec2 has ~0.2 s of preamble per burst.
   Simulated with the segment length (`SYNC_INTERVAL_S`) and repair fraction changed
   for TX and RX alike, 3 trials on a 2 dB grid, ssb and fm: the thresholds do NOT
   change (4-14 dB, all variants), the airtime does:

   | narrow-qpsk/ldpc12 | 10 s, 20 % | 20 s, 20 % | 30 s, 20 % | 10 s, 10 % | 30 s, 10 % |
   |---|---|---|---|---|---|
   | airtime | 43.8 s | 38.5 s | 38.5 s | 40.8 s | **33.0 s** |
   | narrow-qpsk/ldpc23 | 32.2 s | 29.6 s | 27.0 s | 29.2 s | **24.0 s** |

   With 30 s segments and 10 % repair, narrow-qpsk/ldpc12 (33 s; ssb 8 dB, fm 10 dB)
   is faster than DATAC1 (35 s; 8 / 12 dB) at an equal or lower threshold. Not changed
   yet: the segment length is a protocol constant (the receiver computes the segment
   grid from it), so changing it needs a header version bump or a receiver that takes
   the segment length from the headers. Decision pending.
3. *Sync is not the limit.* Preamble found and header decoded (3 trials, every
   segment) from 0 dB on ssb and fm, 2 dB acoustic, 4 dB in the measured room; the
   header decodes whenever the preamble is found. fsk4 data works from 0 dB on ssb, so
   neither may become shorter without costing fsk4.
4. *Simulator bug: the peak SNR was referred to the RECEIVER.* `channel.simulate`
   took the peak after the echoes / measured room. A frequency-selective path undoes
   the TX peak reduction: in the run-5 room OFDM went from 5.5 to 13-14 dB peak-to-
   average, fsk4 from 2.9 to 8.5 dB (echo model: OFDM ~9.5, fsk4 8.2). So every
   system was charged for peaks the path creates, OFDM ~3 dB more than FSK, although a
   real transmitter (FM deviation, PEP, a speaker at full scale) limits the peak at
   ITS output and the receiver's noise does not care. Fixed: TX-output peak x the
   path's power gain (mean |H|^2 over 300-6000 Hz, `channel.propagation_gain`). FM,
   SSB, ideal and cable are unchanged (no echoes). The acoustic and room columns in
   the tables above are therefore stale, also for codec2 and SSTV. Re-measured
   (lowest SNR with the picture complete, 2 trials):

   | Mode | Airtime | acoustic | room (run 5 IR) |
   |---|---|---|---|
   | acoustic-bpsk / -qpsk (7/8) | 25 / 13 s | 16 / 20 | 20 / 30 |
   | room-qpsk (7/8) | 14 s | 20 | 25 |
   | fsk4 | 114 s | **4** | 12 |
   | acoustic-bpsk/ldpc12 | 46 s | 12 | 12 |
   | acoustic-qpsk/ldpc12 | 24 s | 16 | 16 |
   | room-qpsk/ldpc12 / room-bpsk/ldpc12 | 25 / 48 s | 16 / 12 | 16 / 12 |
   | narrow-qpsk/ldpc12 | 44 s | 12 | 12 |
   | narrow-bpsk/ldpc12 | 82 s | **8** | **8** |
   | SSTV Robot36 / Martin M1, ideal receiver | 39 / 117 s | PSNR 17 / 20 at 12 dB | 13 / 13 at 12 dB |

   codec2 must be re-run for these two columns (`compare.py --systems codec2 --channels
   acoustic --ir ../out/hwtest/ir/run5_ir.wav`, needs libcodec2, see docs/COMMANDS.md).
   The room-sim vs real check in 1. used the old reference; the real run-5 recording
   remains consistent with the simulation (acoustic-qpsk decoded there at a probe SNR
   of 33 dB, a receiver-side figure).

**Proposal:** (a) for OFDM use rate 1/2 or 2/3 by default instead of
7/8: at the same airtime QPSK + rate 1/2 beats BPSK + 7/8 by 4 dB (ssb) and the room
error floor disappears; (b) 30 s segments (needs a header version bump or a receiver
that reads the segment length from the headers); (c) 10 % fountain repair.
Together: narrow-qpsk/ldpc12 33 s from 8 dB (ssb) vs DATAC1 35 s from 8 dB.
**Decided (2026-11-24, after hardware runs 6-7), header v4:** (a) default code by
modem (`pipeline.default_fec`): fsk4 7/8, BPSK/QPSK 1/2, 16QAM 2/3 (run 7: 16QAM at 7/8
only at the code's limit); (b) `SYNC_INTERVAL_S` = 30 s, header VERSION 4, no receiver
for older versions (the protocol is not in use yet; old recordings need the code from
before this change); (c) repair 10 %. The test card (3884 bytes) then takes
narrow-qpsk 33.0 s, narrow-bpsk 65.3 s, acoustic-qpsk 19.4 s, room-16qam 9.3 s.
(b) does nothing for transmissions shorter than one segment: every fast acoustic mode
is a single segment, and its 2.6 s of preamble + header are the next target (d).
**(d) Fast header (decided and done, 2026-11-24, header v4).** The robust header is
built to decode wherever fsk4 does (0 dB); 16QAM needs 16+ dB on a radio and 25+ dB
in a room, so for it those 2.18 s per segment buy nothing (~25 % of a fast picture's
airtime). 16QAM and wide modes (`pipeline.uses_fast_header`) now send the same 34-byte
header in narrow-bpsk (400-2600 Hz: passes a radio and a speaker; 5 symbols, 0.24 s).
The receiver tells the kind from the blip direction (up = robust, down = fast); if
the blip is unclear or the indicated header fails, it tries the other kind; a header
that decodes in the kind its modem does not use is discarded. Measured, 30 ppm, peak
SNR (`out/compare/experiments/fast_header.log`): blip direction right in every case
from 0 dB on ssb / fm / acoustic / three recorded rooms; fast header complete from
8 dB (ssb), 12 dB (fm, acoustic), 16-20 dB in the recorded rooms (run 5-7 impulse
responses), i.e. 5-10 dB below where 16QAM data works. A per-profile fast header
(room-bpsk for room modes) would do better in rooms but needs more receiver tries;
not needed for now. Test card airtime: room-16qam/ldpc23 10.2 -> 7.4 s, acoustic-16qam
/ldpc23 9.9 -> 7.2 s, room-16qam/ldpc 8.5 -> 6.5 s, room-16qam/ldpc12 12.8 -> 10.0 s.
**16QAM: second receiver pass (2026-11-24, receiver only, no format change).**
Why room-16qam fails in rooms, checked one by one:
- *Preamble offset bias* (0.28 / 0.49 Hz on the run-3 / run-4 impulse responses, a
  path with no offset; run 5: <= 0.15 Hz): costs room-16qam (7/8) at 40 dB (0/2 ->
  2/2 with the offset forced to 0, raw BER 2.0 -> 1.6 %); nothing on the real run-5
  recording (offset forced to 0: same 7/24 codewords). With rate 1/2 both 16QAM
  modes decode at 40 dB on all five measured rooms regardless.
- *Noisy channel estimate*: a room-16qam block has 7 symbols, each carrier sees its
  pilot 1-2 times. With the channel averaged over 12 blocks as a prior, AWGN 22 dB:
  raw BER 1.8e-3 -> 1.7e-4 (`tests/test_ofdm.py`).
Hence `pipeline._second_pass`: if a codeword of a segment failed, its block is
demodulated again (1) with the segment's residual offset measured from the pilots
(`DemodResult.freq_residual_hz`), (2) if still failing, also with the channel
averaged over the segment's blocks (`channel_prior`). Only codewords that failed so
far are added, so it can never lose one. Simulated, 30 ppm, 2 trials, picture
complete before -> after (with try 2 only; try 1 came after this run):

| Measured room | room-16qam/ldpc12 at 20 dB | room-16qam (7/8) at 40 dB | acoustic-16qam/ldpc12 at 20 dB |
|---|---|---|---|
| run 1 / 2 / 3 | 0->0, 0->2, 0->0 | 0->0, 1->2, 0->1 | 0->0, 0->0, 0->1 |
| run 4 / 5     | 0->0, 0->2 | 0->1, 1->2 | 0->0, 0->1 |
| acoustic model | 0->2 | (30 dB) 2->2 | 2->2 |

So about 2 dB for 16QAM in simulation; room-qpsk/ldpc12 already passes at 20 dB.
**Not on the real run-5 recording:** same codewords for every mode (acoustic-qpsk
22 -> 24/24). There the channel prior RAISED the raw BER in every variant tried
(all blocks, all but the block itself, a quarter weight, +-2 neighbours; e.g.
room-qpsk block 1: 0.7 % -> 4-12 %): the real channel changes within ~0.5 s
(coherence of the block estimates 0.87-0.98, i.e. -11..-14 dB of change, against a
static simulator). Also seen: the first two room-16qam blocks of the segment are bad
on every symbol (13 % vs 1.6-3 % later; not the header's echo tail, which would hit
only the first symbol), and every block's first and last symbol is worse (fewer
pilot looks at the edge of the time average). Open: per-symbol tracking that follows
a moving channel (e.g. decision-directed from decoded codewords), and why the start
of a segment is worse. Run 6 (room-16qam/ldpc12 and acoustic-16qam/ldpc12 are in the
test file) will tell how much of this matters at rate 1/2.

### M9 Streaming receiver

(`phonon.stream.StreamReceiver`, done). Decodes while
the audio arrives instead of after a whole recording; this is what a real transceiver
needs. A state machine over a rolling buffer: idle (preamble search every 0.25 s) ->
header -> decode each block as soon as its audio is complete (the same
`pipeline._SegmentDecoder` as the batch receiver) -> look for the next segment's
preamble +-0.3 s around its predicted place (a missing one = decode at the predicted
place anyway) -> done. If something is still missing at the end, one batch pass
(`pipeline.receive`) over the kept audio (up to 60 s while idle) recovers it. The
protocol is unchanged: feeding a recording in pieces gives the same picture as the
batch receiver (`tests/test_stream.py`). **Expected to need improvement**, see
O3.

### M10 Test apps (PySide GUI, Android on Chaquopy)

Desktop GUI (`desktop.py`, PySide6): Transmit
with a live packet map, Receive from a file or live (microphone / USB input).
Android app (`apps/`, Kotlin + Compose): Transmit and Receive (live) screens; the
protocol is the Python package run by Chaquopy (Python 3.10, numpy 1.23, scipy 1.8),
WebP through Android's Bitmap API (Pillow on Android has none); microphone source
`UNPROCESSED` where available. First app-to-app test: hardware run 10 (PC -> phone,
wide-16qam / LDPC 2/3, ~98 kB in 37 s, ~21 kbit/s of picture data).

### M10b The air profile

(2026-11-25, from the profile study O7): fast acoustic
laptop <-> phone. 300-20000 Hz, 1576 carriers x 12.5 Hz (80 ms), 20 ms prefix (18 ms of
echo tolerated), modem ids appended (`air-bpsk/qpsk/16qam`), fast header, own
fallback chain (16qam -> qpsk -> bpsk). Its blocks must hold >= 8 OFDM symbols, so
the default interleaving depth is now chosen by modem (`pipeline.default_depth`:
air-16qam/2/3 24, air-qpsk/1/2 12, air-bpsk/1/2 6, everything else 4 as before).
Raw 47.3 kbit/s for air-16qam (wide-16qam 40.1); 100 kB with the default codes in
35 s (wide-16qam 41 s). Small pictures gain less: a block is 1.1 s. Simulated through
the run-11 "bad" placement (where wide-16qam decodes nothing), -20 ppm, 30 dB: hybrid
test card with rate 1/2, no codeword lost, live (streaming) receiver.

### M11 Native core

protocol spec frozen -> port the core to C/C++ or Rust (all high-speed
parts) -> the Android app and the PC use the native core instead of Python.

## 2. Building blocks T1-T10 (the design document's measurements, 2026-11-24 .. 26)

### T1 Fountain code, receiver memory, send more, beacon

- **Decided (M4):** neither, for now: a **systematic random linear fountain code over
  GF(2)** with Gaussian-elimination decoding (`python/phonon/fountain.py`). Reason: our
  images have only tens to hundreds of symbols, where LT codes need 30-50 % extra symbols,
  while a random linear code needs only K + a few (failure < 2^-m with m extra symbols).
  Decoding is O(K^3) bit operations, instant for K up to ~1000 (~200 KB images).
  Systematic: symbols 0..K-1 are the source itself, so a loss-free reception needs no
  decoding, and a failed decode still yields the source symbols that did arrive (needed
  by the `tiles` image mode). RaptorQ remains the option for large K (a Rust
  implementation exists, matching the planned Rust core).
- The coefficients of repair symbol `esi` come from a hash of (image_id, esi) specified
  exactly in `fountain.coefficients()`, with a test vector, so ports are bit-identical.
  **Pitfall found:** the first version used xorshift32, which is linear over GF(2); the
  coefficient vectors of nearby `esi` were then linearly dependent and decoding never
  succeeded. The MurmurHash3 finalizer (`fmix32`, uses multiplication) fixed it. A
  regression test checks the rank.
- The transmitter sends K + ceil(K x repair_fraction) symbols (default 10 %; 20 % before
  header v4), rounded up to
  whole interleaver blocks. The receiver stops as soon as it can solve the system; it
  does not need to know how many symbols were sent.
- Benefit: a receiver that tunes in late, or that loses a burst, simply keeps listening
  until it has enough packets. The transmitter can keep sending until the operator stops.
- **Implemented (2026-11-25): receiver memory, "send more", beacon.** No format change:
  every packet already carries image_id, object, object size and esi.
  - `pipeline.RxMemory`: packets of pictures not completed are kept by image_id (computed
    from the picture's bytes, so the same picture sent again has the same id; at most 8
    pictures). The next transmission of that picture adds to them (`receive(memory=...)`,
    `StreamReceiver(memory=...)`; the GUI and the app keep one memory while they run,
    across Stop / Listen and opened recordings). `ReceiveResult.earlier_packets` and a
    "memory" event tell how many packets came from before.
  - "Send more" (`transmit_objects(more=r)`, GUI / app button): round r sends
    ceil(K x `MORE_FRACTION` = 0.3) repair symbols per object with esi values no earlier
    round used (after the full transmission's last esi, then one slot of n + depth per
    round). A receiver that heard half the picture needs two rounds (~8.5 s each for the
    test card at room-qpsk instead of 20.7 s for all of it again).
  - Beacon (GUI checkbox / app switch): the transmission repeated with 1 s of silence until
    Stop. A receiver that joins late keeps the packets from the first header it hears
    (headers every 30 s) to the end of that repeat; the next repeat brings the rest. The
    tail of a repeat before the first header heard is NOT used: the pause between repeats
    breaks the segment grid that finds blocks without a header.
  - Found on the way: the streaming receiver read a new transmission that started while it
    still expected blocks of a cut-off one (half a picture, then "send more") as those
    blocks. Now `stream.CUT_BLOCKS` = 2 blocks in a row without a packet make it look for
    a preamble with a decodable header after them; if there is one, the old transmission
    ends there. A fade alone has no new header, so it never ends a transmission.

### T2 LDPC with soft decisions vs RS

- **Decided (M3):** Reed-Solomon RS(255,223) over bytes (`reedsolo` library), with
  configurable parity (0 = off). Block interleaving of D = 4 codewords (configurable).
  RS was chosen first because it is simple, byte-oriented (one 4-FSK symbol error damages
  only one byte), works with hard decisions, and is easy to port. **Planned:** LDPC with
  soft decisions (LLRs) together with OFDM in M5 (expected gain 2-3 dB), and possibly RS
  erasure decoding (unreliable FSK symbols marked as erasures) as a cheap step before.
- The packet count is padded to a multiple of D by repeating the first packets. In M4
  fountain repair packets replace this padding.
- **Implemented (after M7): LDPC(2040,1784) with soft decisions** (`ldpc.py`, `encode.py
  --fec ldpc`), same sizes as RS(255,223) so nothing else changes. H: column weight 3,
  row weight 23-24, built deterministically (lowest-degree check, 4-cycle avoidance,
  fmix32 tie-break; locked by a checksum test), no 4-cycles. Normalized min-sum (0.75),
  up to 50 iterations. Both modems output soft bits (LLRs): OFDM max-log per axis weighted
  by |H|^2 (faded carriers count less, dropouts ~0); FSK max-log on tone energies. Min-sum
  is scale-invariant, so no noise estimate is needed. The segment header carries the FEC
  type. Gain on BPSK AWGN: decodes at Eb/N0 ~4 dB (raw BER 1.8 %) where RS(255,223) needs
  ~6 dB (raw BER < ~0.5 %). On narrow-qpsk (ideal channel, average SNR): images from 6 dB
  with LDPC vs 8 dB with RS. On the **fm channel** (peak SNR, 30 ppm, 3 trials, 2 dB grid),
  SNR from which every image arrives:

  | Modem (airtime) | RS(255,223) + erasures | LDPC(2040,1784) | Gain       |
  |-----------------|------------------------|-----------------|------------|
  | fsk4 (104 s)    | +3 dB                  | +3 dB (89 % vs 99 % loss at +1) | ~0.5-1 dB |
  | bpsk (39 s)     | +15 dB                 | +13 dB (33 % at +11) | ~2 dB  |
  | qpsk (20 s)     | +19 dB                 | +15 dB          | ~4 dB      |

  The FM gap between 4-FSK (3 dB) and the first OFDM mode shrinks from 12 to 10 dB. To
  close it further: a lower-rate LDPC (rate 1/2) for a ROBUST OFDM mode, or a faster
  constant-envelope MFSK (8/16 tones). **Decided: LDPC is the default FEC**
  (`ProtocolParams.fec = "ldpc"`, `encode.py --fec rs` for Reed-Solomon). Same airtime
  as RS(255,223) (223-byte packets in 255-byte codewords); the header's FEC parameter
  is 0 for LDPC.

### T3 OFDM narrow profile, clock drift, PAPR

**Implemented (M5):** `python/phonon/modem_ofdm.py`, NARROW profile:

| Parameter | Value |
|-----------|-------|
| FFT size / carrier spacing | 1920 at 48 kHz / 25 Hz (40 ms useful symbol) |
| Cyclic prefix | 384 samples = 8 ms (symbol period 48 ms) |
| Carriers | 16..104 = 400..2600 Hz, 89 carriers |
| Pilots | every 4th carrier + last (23), pseudo-random BPSK signs |
| Data carriers | 66: BPSK / QPSK / 16QAM, Gray mapped |
| Raw bit rate | 1375 / 2750 / 5500 bit/s (4-FSK: 500) |
| Scrambler | XOR with fmix32-based byte sequence, restarted per block |
| PAPR reduction | iterative clip + out-of-band filtering, target 6 dB (BPSK/QPSK), 8 dB (16QAM) |

Receiver: frequency offset from the preamble corrected first; FFT window starts
mid-prefix (+-4 ms timing tolerance); channel estimate from pilots with timing slope
and common phase removed, averaged over +-4 symbols (dropout symbols excluded), linear
interpolation across carriers. Implementation loss vs theory ~1.0 dB (was ~2.5 dB
with single-symbol estimates). Per-byte quality = carrier gain x symbol level -> RS
erasures. Per-block timing estimate (phase slope) -> pipeline tracks clock drift.

**Clock drift (found in M5):** two sound cards differ by 20-100 ppm. Before M5 the
receiver lost images at 25 ppm (50 ppm = 240 samples over 100 s > one FSK symbol).
Now: OFDM measures the timing per block from the pilot phase slope; 4-FSK re-searches
timing every 64 bytes with a loop filter (gain 0.5). The pipeline applies the drift to
the next block (max 48 samples per block, only from blocks that decoded). Tested at
-80 and +50 ppm for both modems.

**PAPR (found in M5):** OFDM's natural PAPR is ~10.5 dB vs 3 dB for FSK, so at the same
PEAK level (FM deviation, DAC full scale) it has 7.4 dB less average power. SNR in the
sweeps can therefore be referenced to the average power (`--snr-ref average`, the
default, modem-intrinsic) or to the peak (`--snr-ref peak`, what a peak-limited radio
sees). At equal peak SNR 4-FSK is error-free at 6 dB where QPSK still has BER ~10 %:
FSK buys robustness with 5.5x less speed. Clip + filter PAPR reduction gains ~3.5 dB
for QPSK at the peak reference; 16QAM is best around 8 dB target.

### T4 Picture modes, sending order, partial picture

**Decided: the image layer has selectable modes** (signalled in the packet/header):

| Mode | How | Packet loss shows as | Cost |
|------|-----|----------------------|------|
| `whole` (default) | one WebP file, fountain-coded | nothing until ~K packets, then the full image | smallest |
| `tiles` | image cut into independently compressed tiles (like drone video slices / SSDV); a lost tile is concealed (grey or interpolated) | holes in place of lost tiles | +15 % (2x2) ... +60 % (packet-sized tiles) |
| `hybrid` | small preview (e.g. 80x60) with very strong protection first, then details, fountain-coded, optionally in a few large tiles | blurry preview + whatever detail arrived | ~15-25 % |

Measured on the 320x240 test card (WebP q50): whole 3786 B; 2x2 tiles +15 %;
80x80 tiles +32 %; 64x48 tiles (~1 per packet) +60 %; 40x40 tiles +132 %. For reference,
JPEG q50 (the basis of SSDV) is 8129 B, 2.1x the WebP size. Drone links tolerate per-slice
loss because the next frame conceals it within a second; for a still image a hole is
permanent, so `tiles` is for very bad channels and for comparison, not the default.

**Sending order (changed 2026-11-25):** objects go **one after another**
(`ProtocolParams.sequential`, default): the preview, then the tiles from the centre
outwards (`Layout.send_order`: 3x3 = centre, the cross, the corners), each tile's source
symbols followed by its own repair symbols. Before, all objects' packets were spread over
the whole transmission. Trade-off:

| What happens | spread (old) | one after another (now) |
|---|---|---|
| short fade, less than the repair | every tile survives | the tile on air may be lost |
| cut-off / late join / lost end | no tile complete | the tiles already sent |

With receiver memory and "send more" (T1) a lost tile is cheap to complete later, while a
cut-off used to leave nothing at all. Test: a 3x3 transmission heard for its first 60 %
gives the centre and more tiles; spread, none.

**Partly received picture (implemented 2026-11-25).** The fountain code is systematic:
the first K packets are the WebP file itself, in order. A transmission cut off after
source packet n still holds the file's first n pieces, and WebP codes the picture top to
bottom (16-pixel macroblock rows). `ReceiveResult.partial` holds, for every object not
complete, its bytes up to the first missing piece; `image_codec.compose(..., partial)`
shows their exact top rows (below: the preview in hybrid, else the decoder's own
prediction, dimmed toward grey).
- Pillow refuses a truncated file, but decodes one padded with zeros to the full length
  (the length is in every packet); the rows below the cut come out as a smooth prediction
  from the rows above, not noise.
- Which rows are exact: decode again with a different filler (zeros with a random
  non-zero byte every 4th byte, or every 16th if libwebp refuses that), take the first
  row that differs, minus one macroblock row. 0xFF fillers and dense random ones are
  refused near the end of the file (the bit reader runs out of data); changing only the
  first missing byte claims wrong rows (the token partition beyond the cut stays zero in
  both decodes).
- Measured (test card + 4 of the author's pictures, 95 cut points each): never a wrong
  row shown; nothing below ~40 % of the file (the first partition, the macroblock modes
  of the whole picture, is ~25-35 % of a WebP); exact rows ~ 29 % of the height at
  half the file, 48 % at 70 %, 71 % at 90 %.
- Android (live, 2026-11-25, S23+): BitmapFactory refuses the padded file. The bridge
  replaces `decode_partial` with Android's ImageDecoder (Android 9+), which is made for
  partly downloaded pictures: given only the received bytes it returns the rows it could
  decode, the rest empty (on the S23+ opaque black, elsewhere transparent); the exact rows
  end where that empty run at the bottom begins. Live test, laptop -> phone, air-qpsk,
  transmission cut at 65 %: 12204 of 15860 bytes -> 183 of 360 rows shown, grey below.
  (On the way: the bridge drew nothing while no object was complete; fixed.)
- **Progressive display (2026-11-25):** the same is shown WHILE a picture arrives. Every
  10 % of K (`pipeline.PARTIAL_STEP`) the receiver emits a "partial" event with the
  file's start as far as its source packets arrived without a gap (`_ObjectState.
  quick_prefix`: no solving, so cheap even for K ~ 1000); GUI and app draw the exact top
  rows. With sequential sending the picture grows from the top. Live (laptop -> S23+,
  air-qpsk, 164 packets): a strip at 60 packets, half at 108, complete at the end. A cut
  transmission therefore shows its top at once, not only when the receiver gives up.
- The packet map (GUI / app) also shows the packets kept from earlier transmissions (the
  "memory" event lists them); the app remembers the microphone source between runs.

### T5 Files and text messages

The layers below the image codec only move objects (byte strings) with fountain
codes, so any file is sent the same way as a picture; nothing changes on air but
two new ids: packet codec `CODEC_FILE` = 2 and header layout mode `LAYOUT_FILE` = 3
(width = number of objects). Format and rules in `phonon/filedata.py`:

- The file is wrapped: version, flags (zlib, text message), size, CRC-32 of the
  content, name (UTF-8, <= 200 B), then the content, zlib-compressed only when that
  makes it smaller (photos, ZIP, PDF stay as they are). A test rebuilds the prefix
  with `struct` independently.
- Large files are cut into objects of at most 2048 fountain symbols (decoding costs
  O(K^3): K = 2048 with 10 % loss takes ~0.2 s on a PC; one 10 MB object would take
  hours, and the esi is 16 bits). Up to 255 objects.
- Size limits on the bytes on air (the author's choice, 2026-11-25; DROPPED 2026-12-02,
  DECISIONS E7): modems from wide-qpsk / air-qpsk up warned above 1 MB and refused above
  10 MB; slower ones warned above 100 kB and refused above 1 MB. Now only the protocol's
  limits (100 MB content, 255 objects) refuse; the apps warn of a long airtime.
- A text message is a file named `message.txt` with the text flag: the receiver
  shows it, not only saves it.
- Receiver safety: the name is cleaned (last path component, no control / reserved
  characters, no leading dots, no Windows device names, <= 120 characters); files
  are saved, never overwritten (`name (1).ext`) and never opened or run; zlib
  output is capped at the announced size (no "zip bomb").
- Everything else is shared with pictures: LDPC, every digital modem (not the
  analog ones), "Send more", beacon, receiver memory. No partial view.
- Live receiver fix found with it: a short transmission cut off and followed at
  once by "send more" put the new preamble inside the old segment's last (empty)
  blocks; the streaming receiver now searches again from where the trailing blocks
  without a packet began (`StreamReceiver._finish_segment`).
- Live (2026-11-25, laptop <-> S23+ app, same room): a Cyrillic text message on
  air-16qam (4.4 s) and `DESIGN.md` (87 kB, 34 kB on air, 16.5 s, 240/240 codewords)
  laptop -> phone, the file bit-exact (same hash); a typed message phone -> laptop
  microphone on room-16qam (2.1 s). The app saves received files to its
  `files/received` folder (`adb pull /sdcard/Android/data/org.phonon.app/
  files/received`), the desktop GUI to `out/received/`.

### T6 Voice messages

- A voice message is a file (T5) with `FLAG_VOICE` (flags bit 2): an Ogg/Opus
  recording, named `voice_<time>.opus`. The receiver offers "Play" and saves it like
  any file; any audio player opens it. Nothing new on air.
- Opus at 6 kbit/s (its lowest rate), 16 kHz mono input (`phonon/voice.py`; PC:
  PyAV, Android: MediaRecorder with Ogg + Opus, Android 10+). Speech comes out at
  ~4.5-6.5 kbit/s (Opus is VBR): 10 s = 6-8 kB, ~2 s on air-16qam, ~60 s on
  narrow-qpsk. Codec2 (1.2-3.2 kbit/s, the radio amateurs' codec) would be 2-5x
  smaller; it needs a native build on Android and is a later step (the receiver
  tells codecs apart by the file itself).
- Found live: Android's Ogg muxer puts every 20 ms Opus packet in its own Ogg page
  (28 bytes of page header for ~10 bytes of speech): 32 s = 61 kB, of which 16 kB
  Opus. `voice.compact_ogg` repacks the packets into full pages (OpusHead and
  OpusTags on their own pages, as the spec wants; CRC checked against all 1626 pages
  Android wrote): 61 -> 18 kB, the same audio.
- Live (2026-11-26): PC -> phone (air-16qam, 9.8 s of speech, 7.5 kB): received,
  bit-exact, Play button; phone -> PC (recorded on the phone while the laptop spoke,
  room-16qam 18.8 s for 21.6 s of audio = 12.3 kB): 80/80 codewords, the decoded
  speech's envelope matches the original (correlation 0.86).
- Commands: `encode.py SPEECH.wav OUT.wav --voice`; GUI "What to send: Voice message"
  (Record / Open audio file / Play); app: Record / Play, received: "Play voice message".

### T7 Encryption

**Not allowed on amateur bands** (CLAUDE.md 7): off by default, chosen per transmission,
with a warning. For acoustic links, cables and bands whose rules allow it. The author's
choice: real end-to-end encryption with a passphrase only (no public keys: that is the
level of military radios, not needed here). Format and code: `phonon/crypto.py`.

- **Where:** the whole wrapped file (T5) is sealed BEFORE it is cut into objects. So
  packets, fountain code, FEC, RxMemory and "Send more" are unchanged: they move
  opaque bytes. A picture is sent sealed as a file with `FLAG_IMAGE` (one WebP, no
  tiles or preview), so on air a sealed picture, text, voice or file look the same
  (codec FILE, layout FILE). Hidden: name, type, size, content. Visible: that it is
  sealed (first byte 0x81), the number of blocks, the modem settings.
- **How (libsodium via PyNaCl 1.5.0, also on Android through Chaquopy; nothing of our
  own):** key = Argon2id(passphrase NFC-normalized, random 16-byte salt), 3 passes, 64
  MiB (memory-hard: guessing on graphics cards is expensive; ~70 ms on the PC); cipher
  XChaCha20-Poly1305 with a random 24-byte nonce, the 44-byte head (cost, salt, nonce) as
  associated data. A wrong passphrase or any changed bit is detected; nothing half-
  decrypted is shown. The receiver refuses a cost above 16 passes / 256 MiB (a forged
  head must not make it allocate GBs).
- **Cost:** 60 bytes per transmission. Airtime is whole blocks, so usually nothing
  (a 4K photo 73.7 s either way); at most one more block when the file just filled its
  last one (narrow-bpsk, 2 kB: 33.4 -> 42.3 s). No size padding (the author: the header
  tells an eavesdropper nothing useful).
- **Receiver:** the objects are received as usual; when complete and sealed, the
  passphrase is asked; a wrong one can be retried without receiving again.
- **Test vector:** `tests/test_crypto.py`, computed by running the code and checked by an
  independent re-implementation (argon2-cffi + `cryptography`'s ChaCha20-Poly1305 + a
  hand-written HChaCha20): identical bytes.
- Commands: `encode.py IMAGE OUT.wav --encrypt` (asks twice; `--passphrase` without
  asking), also with `--file / --text / --voice`; `decode.py IN.wav OUT --passphrase`.
- GUI: Protocol "Encryption" (checkbox + passphrase, red note; the picture mode is then
  "whole"); Receive: an "Encrypted" passphrase row with Open, wrong ones can be retried.
  App: the same (Transmit: switch + passphrase, Build disabled without one; Receive:
  passphrase + Open, kept for the next transmission). App self-test: PyNaCl version and
  the time of two key derivations.

### T8 Signatures

**Legal on amateur bands** (the content stays readable): a signature proves that the
owner of a key sent exactly these bytes. The callsign travels in the clear, as the rules
want; anyone can SAY a callsign, the signature makes it hard to fake (an announcement,
coordinates, an order in an emergency net). Code and format: `phonon/signing.py`.

- Ed25519 (libsodium via PyNaCl). One key pair per station (`keys.py new CALLSIGN`),
  kept outside the project (`%USERPROFILE%\.phonon\signing_key`); the public key is
  shared as 'CALLSIGN KEY' (base64) or checked by its fingerprint (16 hex digits,
  BLAKE2b-64, short enough to read out).
- The wrapped file is put in a signed blob (0x82, callsign, public key, content, 64-byte
  signature over all of it): 98 bytes + the callsign. Like sealing, before the objects
  are cut, so the rest of the protocol is unchanged; a signed picture goes as one WebP
  file. Signed and encrypted: seal(sign(...)), the signer is then hidden too.
- Receiver: trusted (the key is in `trusted_keys.txt` for that callsign), unknown (valid,
  compare the fingerprint), mismatch (another key than the trusted one for this
  callsign: someone else may be using it), invalid (changed bytes / forged).
- Test vector `tests/test_signing.py` (Ed25519 is deterministic), checked by an
  independent implementation (`cryptography`'s Ed25519): identical bytes.
- Commands: `keys.py new / show / trust / list`; `encode.py ... --sign`; `decode.py`
  prints who signed it and the status.

### T9 Near ultrasound (ultra-*) and its Doppler pilot

Speaker -> mic without an audible sound (most adults hear nothing above ~17 kHz).
Not for a radio (it passes ~3 kHz), not through Telegram / Bluetooth / lossy codecs
(they cut above ~16 kHz): direct acoustics, or a recording kept as WAV / FLAC.

**Design: a transverter.** The whole transmission (preamble, header, data) is built as
an audible narrow-band one in the baseband 400-3400 Hz and shifted up by 17 kHz to
17.4-20.4 kHz (`phonon/ultra.py`); the receiver shifts the recording down and runs the
unchanged receiver on it. Sync, both headers, OFDM, LDPC, fountain code, RxMemory: all
the proven code. The header's modem id (`ultra-*`) confirms the band: a header read in
the other band is garbage (`pipeline._read_header(..., ultra)`).

- Up: x * 2cos(2 pi 17000 n / fs), then a linear-phase Kaiser FIR high-pass (261 taps,
  70 dB) removes the mirror at 13.6-16.6 kHz. 17000 / 48000 = 17 / 48: the mixer is an
  exact 48-sample table. Down: the same high-pass (speech and music do not fold into the
  band: < -60 dB, test), the mixer, a 33-tap low-pass; FFT convolution with the last
  taps of input kept (overlap-save), so a stream in pieces gives the same samples as the
  whole recording. Constant delay 146 samples (3 ms), no in-band distortion.
- Receiver: `pipeline.receive` tries the audio as it is, then the shifted-down copy
  (`receive_band(..., ultra=True)`); `stream.StreamReceiver` runs two band receivers side
  by side (shared memory and results). No setting on the RX side, as before.
- Profile `ultra` (baseband 400-3400 Hz): 25 Hz carriers like narrow, 16 ms prefix,
  channel averaged over +-4 symbols. Why: a moving phone shifts 19 kHz by 5.5 Hz per
  0.1 m/s (acoustic Doppler = a clock error of v / 343 m/s, 0.1 m/s = 290 ppm); after the
  shift down that is a common offset 17 kHz x e on top of the scaling, which the
  preamble's frequency estimate absorbs; wider carriers tolerate more of it than air's
  12.5 Hz. No custom band (fixed), no FM compensation, the hybrid preview stays ultra.
- Modems: ultra-bpsk / qpsk (robust header), ultra-16qam / 64qam / 256qam (fast header),
  20 % repair (acoustic, as air). 1024QAM and up left out: ~36 dB on every carrier, and a
  phone speaker at 19 kHz is 10-20 dB weaker than at 2 kHz.

| Modem | Raw | 30 kB picture | Net |
|---|---|---|---|
| ultra-bpsk | 1.6 kbit/s | 450 s | 0.53 kbit/s |
| ultra-qpsk | 3.2 | 228 s | 1.05 |
| ultra-16qam | 6.4 | 77 s | 3.1 |
| ultra-64qam | 9.6 | 54 s | 4.5 |
| ultra-256qam | 12.9 | 41 s | 5.9 |
| (air-16qam, audible) | 47.3 | 12 s | 19.6 |

Simulated (channel `ultrasonic`: 16.5-21 kHz, weak echoes; 6 kB, 30 ppm unless noted):
all five decode without noise and at 25 dB; at 15 dB with 100 ppm ultra-bpsk / qpsk /
16qam decode, 64 / 256QAM do not. Energy below 17 kHz: -46 to -49 dB of the total.
**Live (2026-11-26, phone <-> laptop):** nearly inaudible; ultra-bpsk very robust, speech
next to it costs nothing (speech has almost no energy at 17-20 kHz); packets were lost only
while the phone MOVED; ultra-256qam passed badly (it needs ~24 dB in the simulation).

**Doppler pilot (same day).** At 19 kHz a hand moving the phone at 0.1 m/s shifts the
signal by 5.5 Hz (a fifth of the carrier spacing), and the shift keeps changing; the
preamble's one frequency estimate per segment cannot follow. A steady tone at 17.2 kHz
(`ultra.PILOT_HZ`, ~-11 dB of the signal power, 20 ms fades) runs through the whole
transmission. The receiver (`ultra.Downconverter`) follows its phase: phi(t) =
-2 pi 17200 D(t), D = the path's extra delay. Two-stage filter first (the band's lowest
carriers are only 200 Hz above the pilot; a plain average before decimating let them alias
in and D wandered by 5 samples on a still phone), a phase-consistency gate (no pilot: D
holds still, a plain shift down), D smoothed over +-40 ms (a hand moves at a few Hz, the
pilot's noise jitters D at up to 100 Hz: at 6 dB that jitter alone cost ultra-bpsk its
picture, as the shift down turns D into a rotation 2 pi 17 kHz D). Then it undoes the warp
in the baseband: the rotation 2 pi SHIFT D, and reading the baseband at t = s + D(s) for
every transmitter time s (cubic interpolation, ~7x oversampled). Sync, headers and OFDM then
see a still phone; the output has no constant delay. Simulator: `channel.moving_source`
(`simulate.py --move AMP_CM,HZ`, windowed-sinc time warp). Success out of 3 (4 kB,
"ultrasonic" channel, 30 ppm, the phone moving +-5 cm at 1 Hz = 0.31 m/s):

| modem | still, from (dB) | moving, before | moving, with the pilot, from (dB) |
|---|---|---|---|
| ultra-bpsk | 4 | never | 8 |
| ultra-qpsk | 4 (now 6) | never | 8 |
| ultra-16qam | 13 | never | 13 |
| ultra-64qam | 16-20 | never | 20 |
| ultra-256qam | 24 | never | 24 |

In clean conditions (25 dB) every ultra modem keeps all codewords up to +-10 cm at 1 Hz
(0.63 m/s); before, ultra-16qam lost them from 0.13 m/s. Cost: ~1-2 dB at the lowest edge
of ultra-qpsk (the pilot's power and its residual jitter). The air modes (no pilot) still
break from 0.03 m/s (air-16qam) in the same simulation: a pilot for them is the next step
if a moving phone matters there.

### T10 Channel types, profiles, modem set, scattered pilots, custom band, segments

Channel types (the design's starting point, 2026-11-24):

| Channel                | Usable band     | Impairments                                                                                     |
|------------------------|-----------------|-------------------------------------------------------------------------------------------------|
| FM radio               | ~300-2800 Hz    | CTCSS 67-250 Hz filtered out below 300 Hz; 6 dB/oct pre/de-emphasis; deviation limiter         |
| SSB HF                 | ~300-2700 Hz    | Frequency offset of +-tens of Hz; fading; noise                                                 |
| Phone speaker -> mic   | ~500-7000 Hz    | Strong echo/reverb; poor bass; Android audio processing may cut above ~8 kHz                    |
| USB-C cable            | ~100 Hz-16+ kHz | Near-ideal; AC-coupled (no DC)                                                                  |

- **Implemented (M6):** OFDM profiles (`modem_ofdm.PROFILES`), all with 25 Hz carrier
  spacing and scattered pilots:

  | Profile    | Carriers band | Carriers | Cyclic prefix | Raw rate BPSK / QPSK / 16QAM |
  |------------|---------------|----------|---------------|------------------------------|
  | `narrow`   | 400-2575 Hz   | 88       | 8 ms          | 1375 / 2750 / 5500 bit/s     |
  | `acoustic` | 800-5975 Hz   | 208      | 20 ms         | 2600 / 5200 / 10400 bit/s    |
  | `wide`     | 300-14975 Hz  | 588      | 4 ms          | 10023 / 20045 / 40091 bit/s  |
  | `room`     | 800-5987 Hz   | 416      | 45 ms (FFT 80 ms, 12.5 Hz) | 2496 / 4992 / 9984 bit/s |

  **Modem set since 2026-11-26** (pruned from 20): `fsk4`; `narrow-bpsk/qpsk/16qam` (radio,
  HF); `room-bpsk/qpsk/16qam` (speaker -> mic at a distance); `air-bpsk/qpsk/16qam` and the
  experimental `air-64qam` (close acoustics, audio cable); the analog `narrow-analog` /
  `air-analog` (kept, to be developed). Removed, header ids retired (never reused):
  `acoustic-*` (air tolerates 18 ms of echo against its ~5 and was faster and steadier live;
  its 800-6000 Hz band is now `air-*@800-6000` if ever needed), `wide-*` and `wide-64qam`
  (air-16qam +14-19 % faster live, and wide's 4 ms prefix fails on a 1 ms reflection).
  `room` stays: at ~2 m in a room only room-bpsk decoded (hardware run 9), air-16qam
  did not even get the header there (run 12).

  **Scattered pilots** (DVB-T style): carrier j of symbol s is a pilot if
  (j + s) mod 4 == 0. Within a symbol pilots are 100 Hz apart (timing slope, common
  phase); over 4 symbols every carrier has been a pilot, so the channel is estimated per
  carrier from time averaging (+-12 symbols) plus +-2 carriers where the profile allows
  it (narrow, wide; not acoustic, whose 15 ms echoes ripple the response every ~67 Hz).
  A fixed comb with interpolation could not follow that ripple.
- **Custom band (header v5, 2026-11-26).** Any OFDM data modem can be moved to a band of
  the user's choice: `narrow-qpsk@1000-2000` is narrow-qpsk (25 Hz carriers, 8 ms
  prefix, the same receiver settings) on the carriers inside 1000-2000 Hz (40 instead of
  88, so 1.25 instead of 2.75 kbit/s raw). The profile thus stands for the *channel
  family* (carrier spacing + prefix = how much echo / fading it rides out: `narrow` for
  radio, `air` for acoustics), the band is a separate setting. Rules
  (`modem.band_problem`): edges in 100 Hz steps (one byte each in the header, 0 = the
  profile's own band), at least 500 Hz wide, at most 20 kHz, and the band must contain
  **1000-2000 Hz**, because the preamble (tones 775-1960 Hz, chirp 800-2000 Hz) and the
  robust header (1000-1937.5 Hz) stay where they are. Losing the preamble's 775 Hz tone
  is tolerated: it is one of seven (a room notch does the same); simulated through a
  1000-2000 Hz SSB filter, narrow-qpsk and narrow-16qam decode (`tests/test_band.py`).
  A band narrower than the fast header's 400-2600 Hz always gets the robust header.
  fsk4 (fixed tones 1000-1750 Hz, inside every valid band) and the analog modems take
  no band. In the hybrid mode the preview's more robust modem keeps the band (or is
  fsk4). Header v5 = v4 + `band_lo`, `band_hi`: 20 bytes, 36 on air, the robust header
  2.30 s instead of 2.18 s (+0.4 % airtime at 30 s segments); the fast one stays 0.24 s.
  A band that is no valid band for that modem makes the header garbage (rejected).
  Set with `encode.py --band 1000-2000`, or the "Band" row of the GUI and the app
  (modem's own / 1000-2000 / 300-2700 / custom; the custom edges' ranges keep it valid).
- **Segments and header (M6):** the transmission is a sequence of segments of
  ~SYNC_INTERVAL_S = 30 s (10 s before header v4): `preamble | gap | header | gap | n blocks`. The header (11
  bytes: version, modem id, RS parity, depth, n_blocks, first_block, image_id, CRC-16;
  RS-protected with 16 parity bytes, sent in 4-FSK) makes the receiver settings-free.
  Since v4 there are two header kinds: the robust one (4-FSK, 2.18 s; 2.30 s since v5) and a fast one
  (the same 34 bytes, 36 since v5, in narrow-bpsk, 0.24 s) for 16QAM and wide modes; the preamble's
  blip goes up for the robust and down for the fast header.
  Because segments are contiguous and their length follows from the header, ONE good
  header fixes the layout of the whole transmission: segments whose preamble is lost and
  the part before the first preamble heard (late joining) are located by interpolating
  between the preambles found (which also absorbs clock drift). Format: `header.py`. On a one-way link the transmitter cannot know the channel's SNR per subcarrier.

## 3. Observations of the first hardware runs O1-O9 (2026-11-24 .. 25)

### O1 First codewords of a transmission lost

**First codewords of a transmission are lost** (runs 5-8 and 10). Also seen in M8: the
first two blocks of a segment are worse on every symbol. Cause not known yet.

### O2 Repair margin for large pictures

**Repair margin for large pictures.** In run 10, 584 packets were sent for K = 580 and
the picture completed exactly at K. 10 % repair is not enough when a few codewords are
lost; consider a minimum number of repair packets, or more repair for large K.

### O3 Streaming receiver improvements

**Streaming receiver improvements:** robustness to lost preambles/headers in the live
pass (now covered by the final batch pass), CPU load on the phone, the latency until a
picture is shown, behaviour on long continuous listening. To be measured on the phone
before changing anything.

### O4 Long-guard profile for rooms ("hall")

**Long-guard OFDM profile for rooms** (run 9): ~90 ms guard (e.g. 160 ms FFT, 6.25 Hz
spacing) would raise the SIR limit at ~2 m from ~14 to ~29 dB. Risks: a moving channel
(250 ms symbols) and frequency offset (6.25 Hz spacing). **Simulated (2026-11-24,
profile "hall": 160 ms FFT, 90 ms guard, with `ir/run9_ir.wav`): failed, 25-50 % errors.**
A pilot every 4 symbols of 250 ms tracks a frequency offset unambiguously only within
+-0.5 Hz, and the preamble's estimate in a room is 0.2-0.7 Hz off. It would need pilots
denser in time and better frequency tracking. Acoustics at a distance put on hold by
the author; the 2026-11-25 study (below) stays at 80 ms symbols.

### O5 Channel tracking within a block; decision-directed tracking

**Channel tracking within a block** (M8): per-symbol / decision-directed tracking for a
channel that changes within ~0.5 s. Seen live: waving a hand near the laptop or the phone
damages 16QAM packets. Simulated (2026-11-25, `channel.add_moving_echo`, `simulate.py
--hand`): one echo 0.5 ms late at -10 dB, the reflector moving +-5-10 cm at 1-2 Hz
(0.3-1.3 m/s), SNR 30 dB, 30 ppm, 17-24 s per mode, one trial. Codewords lost with
the current receiver (SMOOTH = 12): wide-16qam 0 / 1.8 / 2.5 %, room-16qam up to
1.4 %, acoustic-16qam 0 %, every QPSK mode 0 %. A SHORTER channel average is worse, not
better (SMOOTH 4 / 2: acoustic-16qam up to 47 / 92 %, wide-16qam 26 % at SMOOTH 2): the
noisier pilot estimate costs 16QAM more than the faster tracking gains. So the way
forward is decision-directed tracking (decoded data as extra pilots), not a shorter
window. How strong a real hand's echo is must come from recordings (live audio is now
saved); a -10 dB echo is probably mild.

**Decision-directed channel tracking: tried 2026-11-25, rejected.** Codewords of a block
that decoded were encoded again, used as pilots, and the channel was averaged over only
+-1 symbol / +-1 carrier; the failed codewords were demodulated again (patch in
`out/compare/experiments/2026-11-25_decision_directed.patch`). Real recordings: run 11
(wide-16qam, hand) 48 -> 42 and 151 -> 137 codewords lost, all air recordings of runs
12-13 unchanged; up to 1.8x the decode time with two iterations. Simulated hand: no
rescue where 16QAM fails. Why: a hand at 15 kHz turns the echo's phase a full cycle
every ~17 ms, i.e. several times WITHIN one 40-80 ms symbol (Doppler +-55 Hz > the
12.5-25 Hz carrier spacing): inter-carrier interference that no per-symbol tracking
removes, and with most of a block lost there is nothing decoded to track from. What
does help against a hand: QPSK (unaffected in every test), the lower band (Doppler
grows with frequency), and fountain repair for the blocks a movement destroys.

### O6 Bands above 15 kHz

**Bands above 15 kHz** (acoustic, laptop <-> phone): the probe now sweeps to 22 kHz
(`probe.CANDIDATE_BANDS`: 15-18k, 18-20k, 20-21.3k, wide20 = 300-20000 Hz are reported;
old 16 kHz probes are still recognised). A `wide20` profile would give ~+34 % carriers
over `wide`. To be decided from measurements in both directions; note that the Doppler
of a moving hand grows with frequency, so the top of the band is the most fragile.

### O7 Fast acoustic profile study

**Fast acoustic profile study** (2026-11-25; log and script in
`out/compare/experiments/2026-11-25_*`). Candidates registered in-process only, 300-20000
Hz, vs `wide` (300-15000 Hz, 2 ms of echo tolerated). Channel: the run-11 impulse
response (measured to 21 kHz) as is ("bad": a strong reflection 1 ms late), and with
everything after 0.5 ms 8 dB weaker ("good", like the decoded run-11 recordings);
SNR 30 dB, 30 ppm, 2 x ~20 s. Interleaving depth raised until a block has >= 8 OFDM
symbols (with ~1600 carriers depth 4 fills only 2, and half the carriers never see a
pilot: 99 % lost). Effective kbit/s (codewords lost):

| Mode | good | bad | 
|---|---|---|
| wide-16qam/ldpc23 (now) | 19.1 (0 %) | 0 (100 %) |
| wide-16qam/ldpc12 | 14.0 (0 %) | 8.0 (43 %) |
| w20 (25 Hz, 2 ms) 16qam/ldpc23 | **24.7** (5 %) | 0 (100 %) |
| w20g20 (25 Hz, 18 ms) 16qam/ldpc12 | 14.1 (0 %) | 13.9 (2 %) |
| w20l20 (12.5 Hz, 18 ms) 16qam/ldpc23 | 22.7 (0 %) | 0 (100 %) |
| w20l20 (12.5 Hz, 18 ms) 16qam/ldpc12 | 16.3 (0 %) | **16.3** (0 %) |
| w20l30 (12.5 Hz, 28 ms) 16qam/ldpc12 | 14.9 (0 %) | 14.9 (0 %) |
| w20l45 (12.5 Hz, 42 ms) 16qam/ldpc12 | 13.0 (0 %) | 13.0 (0 %) |
| QPSK/ldpc12, any profile | 6-9 (0 %) | 6-9 (0 %) |

A waved hand (moving echo, 10 cm at 1 Hz, in the good room) has a sharp threshold:
at -14 dB nothing is lost in any mode, at -10 dB every 16QAM mode loses 88-100 %,
QPSK nothing. At -12 dB (16QAM/ldpc12): wide 1.3 %, w20 48 %, w20g20 63 %,
w20l20 57 %, w20l30 50 %: the band above 15 kHz costs most (Doppler grows with
frequency), long symbols little extra. Found on the way: with long blocks reaching
20 kHz, 30 ppm decoded nothing until the receiver searched the clock error
(`pipeline.CLOCK_SEARCH_PPM`, commit e152268).
Reading: 12.5 Hz carriers with an 18 ms guard give +19 % in a good room (ldpc23) and
2x the rate of `wide` in the bad one (ldpc12); a hand hurts every 16QAM mode, which is
a receiver problem (channel tracking within a block), not one a profile solves.
**Re-run with the band-limited simulator (2026-11-25, `out/compare/experiments/
2026-11-25_profile_study_rerun.txt`):** the ranking holds; changes are in the bad room
only, where the old linear clock interpolation had added loss above 6 kHz: w20l20 (= air)
16qam/ldpc23 11.3 (50 %) instead of 0, w20l30 16qam/ldpc23 **20.2 (4 %)**, w20l45 18.3
(1 %), wide-16qam/ldpc12 10.5 (25 %). The good room and the hand are unchanged
(good+hand: every 16QAM mode still 92-100 %). So `air` stays; a 28 ms guard (w20l30,
-7 % rate) would make rate 2/3 work in the bad placement too: a candidate if live tests
in other rooms show echoes of 18-28 ms.

### O8 Reverse direction, phone -> PC

**Reverse direction**: phone transmits -> PC listens (GUI Receive -> Listen); not
tested yet.

### O9 codec2 comparison, corrected simulator

**codec2 comparison** for the acoustic and room channels, re-run with the corrected
simulator (TX-side peak SNR); `compare.py --systems codec2`, run by the author.
**Done 2026-11-25** (`out/compare/codec2.csv`, ours re-run the same day with the current
receiver: `out/compare/ours_2026-11-25.csv`). Test card (WebP 29.3 dB), peak SNR in
3 kHz, 30 ppm, 2 trials; lowest SNR with the full picture in both trials:

| Channel | ours | codec2 |
|---|---|---|
| FM | fsk4 106 s: 4 dB; narrow-bpsk 65 s: 8; narrow-qpsk 33 s: 12 | DATAC3 104 s: 8 (4 in 1 of 2); DATAC1 35 s: 12 |
| SSB | fsk4: 0 dB; narrow-bpsk: 8 (4 in 1 of 2); narrow-qpsk: 8 | DATAC3: 4; DATAC1: 8 |
| acoustic (sim.) | acoustic-bpsk 38 s / room-bpsk 40 s: 12; acoustic-qpsk 19 s / room-qpsk 21 s: 16; room-16qam 7.4 s: 25 | DATAC1 35 s: 8; DATAC3: 4 |
| run-5 room (measured) | room-bpsk 40 s: 12; room-qpsk 21 s: 16; room-16qam 7.4 s: 25 | DATAC1: 20 (8-30 in 1 of 2); DATAC3 104 s: 4 |

Reading: on radio channels ours equals codec2 at the same airtime (narrow-qpsk = DATAC1,
fsk4 = DATAC3, fsk4 better on SSB). On the simulated acoustic channel DATAC1 needs ~4 dB
less than our BPSK modes at the same airtime; in the measured room it breaks up
(reverberation) where ours is clean from 12 dB, and ours has the fast modes codec2 lacks
(room-qpsk 21 s, room-16qam 7.4 s). DATAC3 is the most robust everywhere (4 dB) but 2.5x
slower than room-bpsk. Open: why DATAC1 is 4 dB better on the simulated acoustic path
(its narrower band concentrates the peak-limited power; our acoustic / room profiles
spread it over 5.2 kHz): to test narrow-* modes on the acoustic channels.

## 4. Experiments E1-E33 (from 2026-11-25; queue agreed that day)

### E1 20 % repair for the air modes

(small, protocol default): more fountain repair by default for the air modes
(20 % instead of 10 %): an air block is 1.1 s, one notification sound or hand movement
costs 24 codewords (run 12). `pipeline.default_repair`, shown in GUI / app.

### E2 A hint per modem in the UI

(small, UI text): a short hint per modem in GUI / app (air-16qam: fastest close
range, a moving hand costs blocks; air-qpsk: half the speed, unaffected by a hand in
every test; room: 1-3 m).

### E3 air-64qam; live error budget; first-block offset fix

(experiment, not in the protocol until proven): `air-64qam` "turbo" (6 bits per
carrier, rate 7/8, ~45-50 kbit/s of picture expected); registered in-process only,
measured on the run-11/12 rooms, then live. Needs ~6 dB more than 16QAM: close,
still, no hand.
**Simulated (2026-11-25, `experiments/e3_air64qam.py`, 30 ppm, 2 x 20 s, default 20 %
repair), effective kbit/s:** air-16qam 2/3: 20.7 everywhere (bad room 20.4); air-16qam
7/8: 28.4 (good room 27.6, bad 0); **air-64qam 2/3: 31.2 from 25 dB up and in the good
room** (bad 0); **air-64qam 7/8: 40.9 from 30 dB up** (good room 0: echo-limited). On the
way: `channel.clock_offset` used linear interpolation, which distorted 15-20 kHz
(air-64qam 7/8 lost 254/256 at 15 ppm, 0 with exact resampling); it resamples band-
limited now (commit 4ba7f4e). Earlier results above 6 kHz with a clock error were
pessimistic: in the profile study, w20 / air-like modes with rate 7/8 in the good room.
Live test file: `out/hwtest/e3_air64qam_left.wav` (test card 1024 px, air-16qam 2/3,
air-64qam 2/3, air-64qam 7/8; record with the app's Save audio, analyse with
`e3_air64qam.py --check REC`).
**Live (2026-11-25 19:51, laptop left speaker -> S23+, app source "unprocessed"):**
air-16qam 2/3 complete (0/120 lost); air-64qam 2/3 lost 114/128; air-64qam 7/8
nothing. The SNR on the carriers, measured from the 16QAM constellation (decision-
directed EVM): 8.7 dB overall, 3 dB at 14-17 kHz; the author's own air-16qam
recordings at 18:29-18:30 ("voice recognition"): 13.0 and 15.3 dB. 64QAM needs
~19-24 dB. **Not added to the protocol.** Lesson: the live limit is distortion
(reverberation, channel-estimate error), not noise: the probe measured 40 dB of SNR
against noise on the same path, the constellation sees 13-15 dB. More speed on air
needs a better receiver (channel estimation), not more level. Open: whether
"unprocessed" or the placement caused the 14-17 kHz hole (an A/B run decides).
**A/B and error budget (2026-11-25 ~20:00, same placement, test card, air-16qam,
all decoded):** source "unprocessed" 15.5 / 14.8 dB carrier SNR, "voice recognition"
14.1 / 13.0 dB: unprocessed is ~1.5 dB better (kept; the 3 dB hole was a one-off).
Where the ceiling comes from (the transmitted points are known, so the error of the
receiver's equalized points can be split up; scripts in the session scratchpad):
- transmitter alone (PAPR clipping to 8 dB): 24-25 dB; noise in the room: 40-68 dB
  (probe, same placement); echo energy outside air's guard: SIR 28.7 dB (probe); THD
  1.1 %; playback level 100 / 50 / 25 % gives the same 14.5 / 14.4 / 14.0 dB, so
  speaker or microphone non-linearity is not it;
- a perfect per-block, per-carrier channel estimate gains only +1 dB: the estimate
  is not the problem;
- the first two blocks of a segment are demodulated before the clock drift is known
  (it is measured from decoded blocks; one preamble per segment): their edges fall to
  11.6 dB vs 16.6 at the centre. With the drift known from the start (-12 ppm,
  probe) all blocks are ~17 dB and the total rises 14.5 -> 15.9 dB. A fix in the
  second pass (use the fitted drift for failed first blocks) changed no decoding
  result (live or simulated: the clock search already rescues failing first blocks)
  and was not kept;
- ~17 dB remain against ~22 dB expected (TX clipping + echoes); worst at 0-3 kHz
  and 14-20 kHz; not explained yet.
Both candidates measured, neither kept:
- Clipping target of air-16qam: transmitter floor 24.2 / 28.8 / 34.7 / 42.7 / 52.1 dB
  at PAPR 8 / 9 / 10 / 11 / 12 dB (RMS only 1.3 dB lower at 10); live (2 rounds
  each, same placement) all give 14-15 dB carrier SNR: the clipping is not the live
  limit. DEFAULT_PAPR_DB unchanged.
- Clock drift from the first block: in the simulator (air-16qam 7/8, 30 ppm, good room
  and ideal 22 dB, 3 x 46 s) the lost codewords are spread over the whole segment;
  blocks 0-1 hold 11-14 % of them (7 % if even): at most ~5 % fewer losses for 14
  extra demodulations per segment. Not done.
- The probe's impulse response of this placement (`out/live/phone/probe_live_20261125_
  200312_ir.wav`) in the simulator at 30 dB: air-16qam 7/8 decodes nothing (3 of 3),
  as live: a channel to try receiver changes on, offline.
- Longer guard (simulator, that measured live IR, 30 ppm; `out/compare/experiments/
  2026-11-25_guard_study_live_ir.txt`): 28 ms and 42 ms guards are no better than
  air's 18 ms; 2/3 works with every guard, 7/8 fails with every guard. The guard is not
  the live limit either. (The 25-30 dB columns of that run are suspect: the level of
  the measured model.)
**In the protocol anyway (2026-11-25, test version, author's decision):** `air-64qam`
and `wide-64qam` got fixed modem ids (header.MODEM_IDS, never reused), LDPC 2/3 by
default, a hint "EXPERIMENTAL" in the GUI / app, and a "Send more"/robust fallback to
the same profile's 16QAM. Loopback passes at 35 dB. **Live again (21:41, louder
playback, unprocessed):** air-64qam 2/3 complete (96/96 codewords, photo 10.8 kB,
4.3 s); wide-64qam 2/3 lost 147/152 (wide's 7 ms guard against the room's echoes).
So air-64qam works on a good run and fails on a bad one; wide-64qam is for cables /
radios only.
**The author's 4K test (21:51, 2304x4096, 3808 codewords, 4 segments) decoded with
none lost**, but the live map showed holes that closed ~20 s later. Cause: the
preamble's frequency estimate was biased by the room (+0.27 Hz each segment; the
pilots of every block measured -0.27, i.e. no real offset); on 12.5 Hz carriers that
failed 15-23 % of the codewords of every block in the first pass, and the second
pass (segment's end, corrected offset) rescued them all. **Fix:** the first OFDM
block of a segment is demodulated again with its pilots' residual offset, kept if
it decodes at least as many codewords (`_SegmentDecoder._fix_offset`). First-pass
failures on that recording 652 -> 1; all 35 live recordings decode as before
(none worse); simulator air-64qam at 25 dB with a 0.6 Hz bias: nothing -> complete.
The same recording's error budget (picture re-encoded from what was decoded, so
every transmitted point is known; 119 blocks): per-carrier SNR median 23 dB
(10 / 90 % percentiles 14 / 26 dB), 4-14 kHz 20-26 dB (near the transmitter's
24 dB clipping floor at PAPR 8); the worst 10 % of carriers (response dips, mostly
at 0.3-4 and 14-20 kHz) carry 77 % of the error power: the "15 dB ceiling" is a
power mean dragged down by them, and LDPC sees those carriers as unreliable bits.
Neither a perfect channel estimate nor per-symbol timing improves the edges.

### E4 DCT pseudo-analog picture

(experiment, separate code under `python/experiments/`): pseudo-analog image body
(SoftCast-like: DCT coefficients scaled and sent as OFDM carrier amplitudes, no
quantisation, no FEC) behind our preamble + digital fast header; graceful degradation
instead of the digital cliff. Two variants: `narrow` band for FM radios (400-2600 Hz)
and `air` band for fast acoustics. Metric: picture quality (PSNR / SSIM) vs SNR on the
same pictures, against our digital chain (WebP + OFDM) and SSTV (`compare.py`), through
the simulator (fm: emphasis + limiter; measured rooms). Risks to measure: limiter /
PAPR, channel-estimate error turning into picture noise. If analog wins at low SNR:
HDA next (DC / low coefficients in a digital layer).
**First prototype (2026-11-25, `experiments/e4_analog.py`, code at commit 7c6130b):** 320x240, full-plane DCT
per Y / Cb / Cr (4:2:0), log-spaced chunks (90 for Y, 72 per chroma plane), 6-bit
variance codes, greedy chunk selection for the body length, g ~ lambda^(-1/4), a fixed
random permutation over the body, our OFDM with scattered pilots (the data modem's own
channel estimate), one QPSK training symbol in 16 for the noise per carrier, LLSE
at the receiver. Metadata (77 B grey, 187 B colour) sent digitally before the body by
the normal pipeline (fsk4 for narrow: 11.4 s, mostly the header and one codeword;
air-bpsk for air: 1.7 s), decoded through the same channel. Test card, peak SNR,
30 ppm, 2 trials; PSNR dB (digital WebP q50 = 29.3 colour / 38.4 grey, or nothing):

| FM (narrow) | airtime | 4 dB | 8 dB | 12 dB | 20 dB | 30 dB |
|---|---|---|---|---|---|---|
| analog grey 8 s | 20.1 s | 21.2 | 23.6 | 25.6 | 27.2 | 28.0 |
| analog colour 8 s | 20.1 s | 17.0 | 19.2 | 21.3 | 23.4 | 24.0 |
| analog colour 16 s, no clip | 28.1 s | 15.7 | 20.2 | 21.4 | 24.4 | 25.2 |
| digital fsk4 | 106 s | 29.3 | 29.3 | 29.3 | 29.3 | 29.3 |
| digital narrow-bpsk | 65 s | - | 29.3 | 29.3 | 29.3 | 29.3 |
| digital narrow-qpsk | 33 s | - | - | 29.3 | 29.3 | 29.3 |
| digital narrow-qpsk grey | 24 s | - | - | 38.4 | 38.4 | 38.4 |
| SSTV Robot36, ideal receiver (compare.csv) | 38.7 s | 9.5 | 12.4 | 15.8 | 21.2 | 23.6 |

Air (fast acoustics, colour): analog 3 s body (5.6 s in all) 19.1 / 22.4 / 25.5 / 28.1
dB at 15 / 20 / 25 / 40 dB ideal (bad room: 14.6 / 17.3 / 22.8 / 26.7), nothing below
15 dB (the air-bpsk metadata is lost); digital air-qpsk (5.7 s) gives 29.3 from 15 dB
(bad room from 20 dB). **Reading:** (1) analog beats SSTV everywhere at half its
airtime (grey 8 s: 23.6 vs 12.4 dB at 8 dB SNR) and keeps a picture 4-8 dB below the
fast digital modes; (2) it never reaches the digital picture: its ceiling (~28 grey,
~24-25 colour on FM; 28 on air) comes from the dropped chunks (blur), PAPR clipping
and the FM limiter; (3) on air it loses to air-qpsk at every SNR: no use there; (4) its
floor is the metadata modem, not the body (fsk4 metadata fails at 0 dB). Worth pursuing
only for radios at 4-10 dB SNR, where it would replace the slow fsk4 (106 s) with a
~20 s noisy picture; next steps there: metadata in the segment header (cuts ~9 s),
HDA (DC and low chunks digital, the rest analog), real photos instead of the test card.
**In the protocol (2026-11-25, experimental, `phonon/analog.py`):** two modems with
fixed ids, `narrow-analog` (radio, robust header) and `air-analog` (acoustic, fast
header). The receiver needs no settings: the normal and the streaming receiver see
the header's modem and branch. Signal: preamble + header (image_id, layout) + two
meta frames (16 B each, RS-coded and modulated like the header: plane means, a
3-parameter variance model per plane (log2 variance falls linearly with log
frequency), 32 4-bit corrections for the strongest chunks, body length) + the OFDM
body (blocks of ~48 symbols; one training symbol in 16; PAPR target 12 dB because
analog values do not survive clipping like FEC-coded bits). The transmitter's
quality setting = % of the DCT coefficients sent (airtime grows with it); the GUI and
the app show the picture the receiver would see without noise. Receiver: per-carrier
noise from the training symbols; LLSE per chunk with the chunk's variance estimated
blind from the received values when it has >= 16 coefficients (the model alone
let noise through in the many weak chunks); a clock-drift search on the training
symbols (-120..120 ppm; an analog block has no CRC to tell a wrong drift). No packets:
no "Send more", no memory, no partial picture. Loopback (test card, 50 %):
narrow-analog 30 s, PSNR 25.3 clean, 23.9 / 21.2 / 17.7 / 15.2 dB at 30 / 20 / 10 /
5 dB; air-analog 4.6 s, 28.2 clean, ~25 at 40 dB with 30 ppm, 18.5 at 20 dB, 13 at
10 dB. **Live (laptop -> S23+, unprocessed):** air-analog complete twice, carrier
SNR 14.2 / 13.5 dB, PSNR 21.0 dB to the original (22.5 to the transmitter's preview;
lowest 1/8 of the carriers 6 dB, the rest 16-23 dB); louder playback changed nothing
(the same ~14 dB ceiling as the digital modes). narrow-analog complete, 9.1 dB,
steady over its 23 s body (no drift; a few noise bursts): a radio profile, not for
rooms. So in this room the digital air-16qam picture is better at the same airtime;
the analog modes are kept for the low-SNR radio case they were meant for.

### E5 Greyscale and reduced-colour picture modes

(image modes, author's idea): a greyscale mode and a reduced-colour mode. First
numbers (synthetic test card, Pillow WebP): grey = 59-68 % of the colour bytes;
chroma at 1/4 resolution = 94-96 % (WebP already sends chroma at 4:2:0 and coarse:
"fewer colour bits" barely helps photos); a 16-colour palette, lossless WebP = 50-70 %
and exact pixels (maps, diagrams, screenshots, text). To be measured on the author's
real photos (`out/photos/`, not in git) before any protocol change. Grey also removes
a third of what the analog body (E4) must carry.
**Measured on 4 of the author's pictures** (sunset photo, city at night, flat-colour
illustration, desktop screenshot with wallpaper; 320-1024 px; WebP q50;
`experiments/e5_image_modes.py`): grey = 81-89 % of the colour bytes for photos and
the screenshot, 70-75 % for the illustration, luma PSNR unchanged; chroma at 1/4
resolution = 87-99 %; 16 / 64-colour palettes = 166-515 % (gradients do not fit a
palette). So colour costs only 11-30 % in WebP: a grey option is worth ~15 % of speed on
photos (transmitter side only, the WebP itself says it is grey); "fewer colour bits"
and palettes are not worth it for photos.
**Implemented (2026-11-25):** a "Greyscale" option on the transmit side only (GUI
checkbox, app switch, `encode.py --grey`, `image_codec.encode_layers(grey=True)`):
the WebP is encoded from luma; receivers need no change. One of the author's photos:
5818 -> 5078 bytes (-13 %).

### E6 HF skywave (Watterson fading)

HF skywave (100-1000+ km over SSB), simulated (2026-11-25). The channel model:
Watterson two-path fading (`channel.watterson`, `fading_gain`; ITU-R F.1487 /
CCIR 520): two equal paths delay_s apart, each with its own Rayleigh gain whose
Doppler spectrum is Gaussian with 2 sigma = the spread; on the analytic signal;
mean power kept; SNR = mean SNR (signal power taken before the fades). Presets
`hf_good` 0.5 ms / 0.1 Hz, `hf_moderate` 1 ms / 0.5 Hz, `hf_poor` 2 ms / 1 Hz,
`hf_disturbed` 4 ms / 2 Hz (codec2 ch --mpg / --mpp / --mpd), all 300-2700 Hz.
Tests check mean power, Rayleigh statistics and the spread.
**First finding, without noise:** narrow-qpsk BER 14 % on hf_poor, nothing
decoded. Cause: the OFDM receiver averaged each carrier's channel over +-12
symbols (1.2 s for narrow) and measured the timing slope per symbol; with two
paths 2 ms apart that slope jumps whenever the stronger path changes. Now
profile settings (`OfdmProfile.time_smooth`, `timing_per_symbol`); narrow uses
+-4 symbols and one slope per block (+ the clock drift term): BER 2.8 %, all
decoded; plain SSB at 4 dB unchanged (6 % raw BER both). Other profiles as
before (static paths: the long average is less noisy).
**Study** (`experiments/hf_study.py`, 4 kB payloads, defaults per modem, 30 ppm,
8 trials; SNR from which >= 90 % of the transmissions decode):

| channel | fsk4 (106 s) | narrow-bpsk (65 s) | narrow-qpsk (33 s) | narrow-16qam (13 s) |
|---|---|---|---|---|
| ssb, no fading | 0 dB | 0 | 3 | 9 |
| hf_good | 12 | 12 | 15 | 24 |
| hf_moderate | 9 | 6 | 9 | 18 |
| hf_poor | never | 6 | 12 | never |
| hf_disturbed | never | 12 | never (5/8 from 21 dB) | never |

Reading: (1) fsk4, the default and meant as the most robust mode, fails from
hf_poor on even without noise: 4 ms symbols and no guard against a 2 ms echo.
On HF the robust mode is narrow-bpsk (8 ms prefix). (2) hf_good is harder than
hf_moderate: at 0.1 Hz the channel holds one state for ~10 s, so a transmission
either passes whole or sits in a fade 10-15 dB below the mean; there is no time
diversity inside it. Remedies: Send more / beacon (a later attempt, another
fade), interleaving over longer spans. (3) narrow-qpsk has an error floor at
2 Hz spread. Not done yet: SNR against the peak (SSB is PEP-limited: OFDM's
~8 dB PAPR vs fsk4's ~3 dB costs it ~5 dB there), codec2 DATAC on the same
channels (the author runs compare.py --systems codec2 with !), a real HF link.

### E7 Soft-bit weights by per-carrier noise

soft-bit weights per carrier (2026-11-26, from an outside review). The OFDM
soft bits were weighted by |H|^2 alone: the noise was taken equal on every
carrier. A room's is not (fan, speaker clipping, echo beyond the prefix), so a
strong carrier could still be a noisy one and hand the LDPC confident garbage.
Now (`modem_ofdm.NOISE_WEIGHTING = "pilot"`) the weight is |H|^2 / sigma_k^2,
sigma_k^2 = the pilots' scatter around the channel estimate, averaged over +-8
carriers, floored at 0.1 x the median. `experiments/e7_noise_weights.py`
(paired: the same transmissions decoded both ways, 6 per point, 30 ppm):

| scenario | old (\|H\|^2) | per-carrier noise |
|---|---|---|
| white noise, FM (narrow-qpsk) | threshold 2 dB / all from 6 dB | the same |
| HF poor fading (narrow-qpsk) | 4/6 at 9 dB, 6/6 from 15 | the same |
| +15 dB noise on 2100-2600 Hz, narrow-qpsk 6-8 dB | 0/6 | **6/6** |
| +15 dB noise on 6-12 kHz, air-16qam 29 dB | 0/6 | **6/6** |
| measured room run11, air-16qam 31 / 34 / 37 dB | 33 / 4 / 2 codewords failed | **0 / 0 / 0** |
| measured room run9 (2 m), room-qpsk 15 dB | 4/6 | 5/6 |

**Live recordings** (49 files of runs 11-13 and the phone, replayed with the
header-v4 code of 88379fd plus this change): failed codewords **768 -> 431**, one
more picture complete (65 failures -> 0), none worse. A decision-directed estimate
(data points around the nearest constellation point) was tried as well: it lost
badly on HF fading (0/6 where the others had 6/6: wrong decisions look like low
noise) and in the 2 m room, and was dropped.

### E8 A faster constant-envelope FSK for FM

a faster constant-envelope mode for FM (2026-11-26, from the same review:
"4-FSK at 1200-2400 baud"). 4-FSK at 1200 baud does not fit an FM radio: orthogonal
tones need a spacing of one baud, 4 tones = 3.6 kHz. Tried what fits 300-2800 Hz,
registered in-process only (`experiments/e8_fast_fsk.py`, 4 kB, 8 trials, 30 ppm,
SNR against the TX PEAK, from which >= 90 % decode):

| config | 4 kB | fm | fm_fading | ssb |
|---|---|---|---|---|
| fsk4 (250 Bd, 1000-1750 Hz), LDPC 7/8 | 107 s | **3 dB** | 9 dB | **0 dB** |
| 4-FSK 500 Bd (750-2250 Hz), 7/8 / 1/2 | 55 / 90 s | 9 / 6 dB | never / 6 dB | 6 / 0 dB |
| 4-FSK 600 Bd (700-2500 Hz), 7/8 / 1/2 | 47 / 77 s | 15 / 6 dB | never / 9 dB | 9 / 3 dB |
| narrow-bpsk, LDPC 1/2 | **66 s** | 6 dB | 9 dB | 6 dB |
| narrow-qpsk, LDPC 1/2 | 33 s | 9 dB | 15 dB | 9 dB |

Not adopted: at the same code a faster FSK loses 6-12 dB; with rate 1/2 it is
16-28 % faster than fsk4 and 3 dB worse on FM, and narrow-bpsk is faster still at
the same thresholds. Against the peak, OFDM (narrow-bpsk) is 3 dB behind fsk4 on
FM, not the 5-7 dB feared. For the default modem: fsk4 for the weakest FM / SSB
signal without multipath, narrow-bpsk 1.6x faster and the one that works on HF.

### E8a Header v6: total_blocks

Header v6 (2026-11-26, same review): `total_blocks` (the whole transmission, all
parts) and 2 reserved bytes (sent 0, ignored) -> 24 bytes, 40 on air, robust header
2.56 s (+0.26 s per 30 s segment), fast header unchanged (0.24 s). The receiver
shows "blocks 12-23 of 96, ~41 s left" per segment (`pipeline.segment_label`).

### E9 Does the header fail before the data?

does the header fail before the data? (2026-11-26, review: "polar codes for the
header"). `experiments/e9_header_margin.py`, 10 s segments, 6 x 4 kB per point;
SNR from which >= 90 % of preambles are found / headers read / transmissions decode:

| scenario | preamble | header | data | margin |
|---|---|---|---|---|
| AWGN fsk4 | -2 | -2 | 0 | +2 |
| FM fsk4 / narrow-bpsk (peak) | 1 / 2 | 1 / 2 | 3 / 6 | +2 / +4 |
| SSB narrow-qpsk / narrow-16qam (fast header) | -6 / -6 | -6 / 4 | 4 / 10 | +10 / +6 |
| HF moderate / poor, narrow-bpsk | 0 / 3 | 3 / 3 | 6 / 6 | +3 / +3 |
| room run11, air-16qam (fast header) | 5 | 14 | 32 | +18 |
| room run9 (2 m), room-bpsk | 0 | never (75 % at any SNR) | never | ? |
| room run9 (2 m), room-bpsk, after E14 | 0 | 0 | never (3 of 4 from 18 dB) | - |

Not adopted: the header never fails first, and where it fails the preamble fails at
the same SNR, so a soft-decoded header code would gain nothing. Found: in the 2 m
room (run9 response) the robust header reads only 18 of 24 segments at ANY SNR
(echo, not noise: a stronger code does not help; a longer symbol or guard would).
Open item -> solved in E14 (receiver only).

### E10 Uneven modulation across the air band

uneven modulation (2026-11-26, review: Wi-Fi 8 "UEQM"): denser QAM in the
clean middle of the air band, sparser at the edges. `OfdmModem(edge_modulation,
core_hz)` (carrier classes; experimental, no modem id), `experiments/
e10_uneven_qam.py`, 6 x 20 kB, net kbit/s @ SNR from which all 6 decode:

| modem | net | AWGN | room run11 | room run5 (nothing above 16 kHz) |
|---|---|---|---|---|
| air-16qam 2/3 | 17.8 | 21 | 33 | never |
| 16QAM 4-14 kHz, QPSK outside | 14.2 | 21 | 30 | **36** |
| 64QAM 4-14 kHz, 16QAM outside | 21.1 | 24 | 36 | never |
| 64QAM 2-16 kHz, 16QAM outside | 23.3 | 24 | 42 | never |
| air-64qam 2/3 | 25.5 | 27 | 42 | never |

Not adopted: the mixed modes are points on the same speed-for-SNR line as the
uniform ones (+19 % speed for +3 dB), no gain beyond it. The run5 column is the
real lesson: a speaker that does not reproduce 16-20 kHz kills every air mode
with dense edges; the cure is the custom band (`air-16qam@300-15000`), not a
sparser edge.

### E11 Analog picture under a receiver's AGC

analog picture under a receiver's AGC (2026-11-26, review: "AGC distorts the
DCT amplitudes"). `channel.ChannelModel.agc = (attack s, release s)` (peak
envelope per ms, one-pole attack / release, gain to a constant level, on signal +
noise as in a radio); `experiments/e11_analog_agc.py` (code at commit 7c6130b), narrow-analog PSNR vs the
sender's preview on SSB (3 trials):

| AGC | 5 dB | 10 | 15 | 20 | 30 |
|---|---|---|---|---|---|
| none | 15.5 | 18.5 | 21.1 | 23.4 | 29.1 |
| fast (2 ms / 0.1 s) | 13.8 | 18.0 | 20.1 | 20.8 | **21.1** |
| slow (10 ms / 1 s) | 15.5 | 18.4 | 20.8 | 22.2 | **23.2** |

The review was half right: the AGC puts a ceiling of ~21-23 dB PSNR on the analog
picture (a fast AGC changes the gain inside a 48 ms symbol, which no per-symbol
estimate undoes), but in the low-SNR range the analog mode is for (5-15 dB) it costs
0-1.7 dB. On HF moderate fading the same picture (-1 to -2 dB). The digital
narrow-qpsk is unaffected (bit-exact wherever it decoded). Possible later: a
per-symbol gain from the training symbols / pilots of the analog body.

### E12 256QAM, 1024QAM, 4096QAM

256QAM and 1024QAM (2026-11-26, the author's idea "by cable even 1024QAM";
review: 256QAM keeps I and Q independent, unlike cross-shaped 128QAM). 16- / 32-PAM
per axis, Gray (`modem_ofdm._gray_pam`, the rule of the 8-PAM), on the air profile:
94.6 / 118.2 kbit/s raw; experimental modem ids `air-256qam`, `air-1024qam`.
Simulated cable (ideal + 30 ppm, `experiments/e12_dense_qam.py --quick`): 256QAM 2/3
from <= 33 dB (3 kHz), LDPC 7/8 from 39 dB, no loss at a PAPR target of 11 dB;
1024QAM 2/3 from 39 dB unclipped, 45 dB at PAPR 13 (so 1024QAM is not clipped:
`DEFAULT_PAPR_DB = None`). Net for 200 kB: 256QAM 41.8 / 57.8 kbit/s (2/3, 7/8),
1024QAM 51.7 / 70.0. Clean 1024QAM still has a raw BER ~6e-5 from the rare peaks
the DAC limit cuts (LDPC removes it).
**Live, OVER THE AIR (laptop -> S23+, 03:53-03:57):** air-1024qam 2/3, 90 kB photo in
14.8 s = 48.9 kbit/s net, 2 of 3 complete (51-62 of 720 codewords failed, the
repair covered them); the author's 4K photo (2304x4096, 492 kB) in 73.7 s =
**53.4 kbit/s net**, complete, 99 / 3792 codewords failed, the laptop's fan running.
That is 2.2x air-16qam's ~24 kbit/s. **My earlier "ceiling" was wrong:** the E3 error
budget (median carrier SNR 23 dB) was measured on air-64qam clipped to PAPR 9 dB, and
the 4-14 kHz carriers sat at the transmitter's own clipping floor (~24 dB), which I
read as the room's. Unclipped 1024QAM has no such floor; E7's per-carrier weights do
the rest on the bad carriers. Next: the same for 256QAM (clipped to 11 dB) live, and
whether the denser modes should drop clipping altogether.
**4096QAM** (64-PAM per axis, as in Wi-Fi 7; 2048QAM would be cross-shaped like
128QAM): 141.8 kbit/s raw, 60.9 net (2/3), all decoded from ~48 dB, but a raw BER
of 1e-2 on a CLEAN signal. Cause, found by raising the DAC limit in-process: only the
hard limit at full scale (`modem_ofdm.CLIP`; RMS 0.3 = 10.5 dB of headroom), 0
errors without it (1024QAM: 6e-5 -> 0). So the next lever for the dense modes is
headroom (a lower average level, no cut peaks), to be weighed live against the
SNR it costs. Experimental id `air-4096qam`.
**Live over the air (04:10-04:23, the same placement as the 1024QAM runs):** 4096QAM
6 attempts (also with custom bands 1000-2000 and 1000-19200 Hz): every preamble and
header read, not one codeword; 1024QAM in the same session complete (3-27 % of the
codewords failed). The carrier SNR from the pilots (relative only: it includes the
channel-estimate error) was the same ~20 dB median in all runs. So over the air at
this distance 1024QAM (53 kbit/s net) is the ceiling; 4096QAM needs ~6 dB more
(and has its own 1e-2 floor): cable, or more level and headroom.
**Headroom checked (simulation, ideal channel + 30 ppm, a FIXED absolute noise as in
a room; S0 = SNR of the RMS 0.3 signal):** RMS 0.25 already removes the clean floor
(0.01 % of the samples clipped, BER 0 for both modes), but with noise RMS 0.3 is best
or equal: 1024QAM needs S0 44 dB at 0.3 / 0.25, 48 at 0.2, 52 at 0.1; 4096QAM 52 at
0.3-0.2, 56 at 0.16-0.13. The clipping floor only matters on a near-noiseless cable.
The live limit is the channel: pilot SNR of the 4K recording 14-16 dB below 3 kHz and
above 16 kHz, 33 dB at 8-10 kHz; Shannon over the carriers ~7.0 bit, 1024QAM / 2/3
uses 6.67 (4096QAM would need 8). Levers left are the overheads (repair 20 %, cyclic
prefix 20 %, pilots 25 %), the picture codec and the acoustic SNR itself.
**Receiver speed:** the phone fell behind after dense transmissions (the author:
"the app thinks for a long time"). Profile of the 4K reception on the PC: 66 of 70 s
in the LDPC decoder, because a batch (one block, 24-48 codewords) kept iterating
until its LAST codeword converged or gave up after 50 iterations. Now only the
codewords not yet decoded are iterated (same results, each codeword's iterations
are independent) and a codeword already satisfying every check skips the loop:
70 -> 37 s for 80 s of audio (0.46 x real time on the PC, ~1 x on the phone).
The rest is the decoder's own work; the real fix is the native core (M11).

### E13 Overheads of 1024QAM

overheads of 1024QAM (2026-11-26, the night's recordings + simulation; scripts in
the session scratchpad, numbers here). Where the 73.7 s of the 4K photo go: cyclic
prefix 20 % of the time, pilots 25 % of the carriers, LDPC 2/3, repair 20 %; 19.7 kHz
of band, 6.0 bit/s/Hz raw, 2.7 net. Measured 1024QAM uses ~95 % of the live channel's
Shannon limit per data carrier (see E12), so only the overheads were left:
**repair**: packets lost in the complete live runs 2.5 / 3.9 / 5.5 %, i.e. 4.6-7.9 %
of repair would have been enough; 10 % would save ~8 %, but the 20 % for air comes
from run 12 (a notification sound or a hand costs a whole block), so it stays; the
author decided against a separate preset for 8 %. **Cyclic prefix**: impulse
response from the carriers' channel estimate (80 ms window): signal/ISI 20 / 27 / 28
/ 29 dB for a usable prefix of 5 / 10 / 15 / 20 ms (pessimistic: the estimate's own
noise counts as ISI). Shannon x time efficiency: 10 ms +4 % at best, with the
capacity (6.68 bit) then equal to what 1024QAM / 2/3 uses (6.67): no margin, kept.
**Pilots 1/8** (simulated through that measured room, +30 ppm): 16 % less time but
~3-6 dB more SNR needed (1/4: complete from 52 dB; 1/8: from 55 dB, still 3.4 %
codewords lost at 58), longer blocks (16 / 24 symbols) no help. The 18 ms echo makes
the channel change every ~4 carriers (50 Hz), so carriers cannot share pilots.
Rejected: no clean-* profile. Also: a weak moving reflector (0.5 ms, gain 0.1, +-10
cm, 1 Hz) breaks 1024QAM completely even with today's pilots: still means still.

### E14 Robust header in a reverberant room

robust header in a reverberant room (2026-11-26). Diagnosis (run9 response,
no noise and 20 dB, 36 segments): the preamble's correlation peak lands 9-10 ms
AFTER the direct path (the room's energy arrives late), and the 16 ms header symbols
read at that timing with 5-13 of 40 bytes wrong (RS corrects 8). Read 4-10 ms
earlier, the same headers have 0-1 wrong bytes, and 31-34 of 37 shifts from -15 to
+3 ms decode: the found timing sits at the edge of a wide good window. Fix, on the
receiver only (format unchanged): if the robust header fails, retry at -4, -8, -6,
-2, -10, +2 ms (`pipeline.HEADER_RETRY_SHIFTS_MS`); CRC-16 + RS reject a wrong try.
Result (E9 rerun): room9 room-bpsk headers 24/24 from 0 dB (was 18/24 at any SNR),
hf_moderate from 0 dB (was 3), every other scenario unchanged. Passing the shift on
to the OFDM data changed nothing (its own pilots find the timing). Left over in that
room: the DATA (room-bpsk loses ~10 % of the codewords even at 30 dB: 3 of 4 runs
complete at 18-30 dB) and the fast header (air modes: no shift reads it, the 0.24 s
OFDM header and the air data both never decode at 2 m there).

### E15 Analog line scan

analog line scan (2026-11-26). Live, both DCT analog modems (E4) turned into
"porridge": they spread every coefficient of the whole picture over the whole
band (a permutation), so a lost part of the band (headset mic above 15 kHz, a
room's notches, a speaker's roll-off) is noise over the WHOLE picture. Candidates
(`experiments/e15_line_scan.py`, code at commit 7c6130b): an FM line scan like SSTV
(12 FM channels at 1-15 kHz + a pilot tone that maps the time warp, row groups dealt
to the channels in turn) and the same line scan over the air profile's OFDM carriers
(12 bands of carriers; luma rows as sum / difference, a 32-pixel DCT along each row,
SoftCast power allocation + LLSE, all LOCAL to the row group). 320x240 colour, test
card + a photo, 2 seeds, 30 ppm, PSNR vs the original, dB:

| channel | DCT q100 (6.5 s) | **OFDM line scan (6.5 s)** | FM scan 1.5 ms (14.5 s) | FM scan 2.75 ms (25 s) |
|---|---|---|---|---|
| ideal 10 / 15 / 20 dB | 16.8 / 21.3 / 24.4 | 12.0 / 20.0 / 24.3 | 8.9 / 12.0 / 16.3 | 13.1 / 19.2 / 23.7 |
| ideal 30 / 40 dB | 29.9 / 32.9 | 29.6 / 31.1 | 24.7 / 30.2 | 30.6 / 33.4 |
| headset band 100-15000 Hz, 30 / 20 dB | 19.4 / 16.9 | **23.4 / 21.5** | 24.6 / 16.3 | 30.6 / 23.8 |
| "acoustic" (500-7000 Hz, echoes) 30 dB | 11.1 | **20.1** | 20.0 | 22.2 |
| room run5 / run11, 30 dB | 11.0 / 21.1 | **20.1 / 22.1** | 12.7 / 16.7 | 16.0 / 20.5 |
| waved hand 30 dB | 24.3 | 24.1 | 23.0 | 28.9 |
| fast AGC (2 ms / 0.1 s) 20 dB | 23.0 | 19.4 | 16.3 | 23.7 |
| room run9 (2 m) | - | - | - | - |

Result: the OFDM line scan replaced the DCT analog (ids 18-19 retired, new
`air-scan-analog`): same airtime, the same in plain noise from 15 dB up, 4-9 dB
better where the DCT analog broke. The FM scan needs 2-4x the airtime for the same
quality in noise (FM's bandwidth-for-noise trade with ~1 pixel per Hz and second)
and smears in rooms (1.5-2.75 ms pixels under 20-40 ms of reflections); FM has no
equalizer, OFDM's 20 ms prefix + pilots handle the echoes. narrow-analog (radio) was
not replaced: classic SSTV already covers the radio case. Weak spots: below ~12 dB
(no global compaction: 12 vs 16.8 at 10 dB), a fast AGC (no per-symbol gain
correction yet, as E11), PAPR 14 dB (12 left a clipping floor of ~23 dB PSNR).
Room run9 (2 m): the fast header never decodes there (E14), for every system.
Live display (same day): the picture is cut into FRONTS = 4 strips, 3 channels per
strip taking its row groups in turn, so while receiving it grows in 4 places at
once (`analog.Receiver` decodes the body block by block, the streaming receiver
emits "analog_progress" with the picture so far, not received = grey). A lost
band still costs every 3rd row group of one strip, filled from the neighbours.

### E16 Doppler pilot for the air modes

Doppler pilot for the air modes (2026-11-26; after the ultra pilot, T9).
A phone moving in a hand is a time warp (v / 343 m/s); air-16qam lost everything from
0.03 m/s in the simulation (`channel.moving_source`), air-qpsk from 0.13 m/s.
`phonon/doppler.py` (shared with ultra): a 7 kHz pilot (~-11 dB of the signal) in a
150 Hz notch of the air carriers (`OfdmProfile.notch_hz`: 1576 -> 1564 carriers, 0.8 %;
the timing estimate skips the pilot pair across the notch), PilotTracker (two-stage
filter, stage 2 passes +-25 Hz and stops from 70 Hz, consistency gate, track smoothed
+-40 ms), Dewarper (reads the audio at t = s + D(s), windowed sinc): the audible
receiver (batch and stream) always runs through it; without a pilot it passes the audio
unchanged. Every air-profile transmission carries the pilot (also air-scan-analog;
a custom band without 7 kHz: none). Results, 2 runs each, 30 ppm:

| modem | moving +-5 cm at 1 Hz (0.31 m/s), 40 dB, before / after | still 30 / 40 dB, rooms run5 / run11 at 35 dB |
|---|---|---|
| air-16qam | 0/2 / 2/2 | unchanged (2/2, 2/2, 0/2, 2/2) |
| air-64qam | 0/2 / 2/2 | unchanged (2/2, 2/2, 0/2, 0/2) |
| air-256qam | 0/2 / 2/2 | unchanged (0/2, 2/2, 0/2, 0/2) |
| air-1024qam | 0/2 / 2/2 | unchanged (0/2, 2/2, 0/2, 0/2) |

At 25 dB air-16qam and air-qpsk keep every codeword up to +-10 cm at 1 Hz (0.63 m/s).
The air carriers changed (the notch): air recordings made before this commit only
decode with the code before it.
The receiver's gate (when is there a pilot?) took three tries: phase-step consistency
alone opened on plain noise (a narrow filter makes noise a slowly turning phasor); a
power ratio against the neighbouring band failed for ultra (its carriers lie 200 Hz
from the pilot); now a steady envelope (a tone; noise "breathes") + consistent steps for
100 ms, the steps of those 100 ms added afterwards (the preamble 0.3 s after the pilot's
start must already be dewarped: a 200 ms wait without that left a 3 Hz offset in it).
At 6 kHz a room-* carrier (band up to 6000 Hz) looked like a pilot for one symbol:
the pilot went to 7 kHz, outside every fixed band but air's. Checked: no modem without
a pilot switches the dewarper on (all 19), noise passes bit-exact.
**Live check (2026-11-27, laptop -> phone app, the author asleep, tests run by adb):**
the author saw 1024QAM fail after this commit ("only 16QAM barely"). A/B in one
playback: 1024QAM / 256QAM with and without the pilot -> the same constellation SNR
per 2 kHz band (within 1-2 dB, noise of the measurement); then the code from before
the pilot (a2e8af3) and today's code sending the same 1024QAM, in turn -> the same
again (old 13 / 3 / 11 / 24 / 28 / 24 / 30 / 29 / 27 / 24 dB from 0 to 20 kHz, new 12 /
7 / 13 / 21 / 28 / 27 / 29 / 29 / 28 / 26), and neither decodes. The good 4K run of
the night before (same level, RMS 0.010 vs 0.011): 17 / 23 / 29 / 30 / 32 / 30 / 30
/ 28 / 25 / 26 dB. So it is not the pilot and not the code. **Correction (morning):**
the phone lay where it had lain; these test files were played on BOTH laptop speakers
(the GUI plays the left one only): two copies of the signal comb the spectrum into
narrow notches at single carriers, which is enough to break 1024QAM. The author's own
failing runs (23:41, GUI) had a different playback response instead: 0.3-2 kHz +15
dB and 3-14 kHz 10-16 dB lower than the good run, silence before them clean (laptop
sound effects, another output device or mic source: open). Live tests: one speaker
only. Uneven modulation (E10) is what would degrade gracefully. The pilot stays; its
loudness (the author: "harsh") is a separate question. Also seen: the app's
receiver runs ~2x slower than real time on 1024QAM and saves the audio as it
processes it (the file grows for a minute after the sound ends; nothing is lost).

### E17 Interleaving depth vs short dropouts

interleaving depth vs short dropouts, air modes (2026-11-27, review 2026-11-26 D3 (history),
`experiments/e17_air_depth.py`, 8 trials x 20 kB, AWGN 22 dB (16QAM) / 12 dB (QPSK),
30 ppm, Poisson dropouts of fixed length; 18 min on 16 cores). The idea: a deeper
block spreads each codeword over more time, so a 0.3 s dropout erases a smaller share
of it. **It made things worse**: air-16qam 0.3 s x 0.2/s lost 21 / 36 / 33 / 51 % of
the codewords at depth 24 / 48 / 72 / 96 (1.1-4.2 s blocks), 0.3 s x 0.5/s 51 / 60 /
59 / 67 %; air-qpsk the same trend. Why (found in E19): the receiver did not pass the
dropout on to the LDPC. A muted symbol keeps its soft bits at their usual weight, so a
dropout is ERRORS, not erasures, and a longer block only means that more codewords
share one dropout. Depth policy unchanged; see E19.

### E18 Active Constellation Extension; lower clip targets

Active Constellation Extension (2026-11-27, from DVB-T2, `experiments/e18_ace.py`,
64 blocks x 4 codewords of LDPC 1/2 per point, AWGN, equal PEAK power, the SNR of a
full-scale sine in 3 kHz). ACE keeps the clipping noise that moves a BPSK / QPSK point
away from its decision boundaries and drops the rest. Peak SNR at codeword error rate
0.5, interpolated (curves are ~1 dB from 1.0 to 0.0), and the out-of-band power:

| variant | narrow-qpsk | narrow-bpsk | air-qpsk | out of band (narrow / air) |
|---|---|---|---|---|
| no PAPR reduction | > 5 | > 2 | > 17 | -27 / -39 dB |
| clip + filter 6 dB (today) | 4.5 | 1.4 | 16.3 | -27 / -39 |
| clip + filter 5 dB | 3.7 | 0.6 | 15.5 | -27 / -39 |
| clip + filter 4 dB | 3.5 | 0.5 | 15.3 | -27 / -39 |
| ACE 6 / 5 / 4 dB | 3.5 / 2.9 / 2.5 | 0.5 / -0.2 / -0.5 | 15.5 / 15.3 / 14.5 | -23..-19 / -31..-25 |
| ACE 4 dB + clip + filter | 3.4 | 0.4 | 14.8 | -27 / -39 |

Plain ACE's extra gain is out-of-band power (its final hard clip of the regrown
peaks, 4-14 dB more than today). With the same final filter (last row), ACE gains
0.1 / 0.1 / 0.5 dB over clipping harder: not worth 6 more FFT passes. **The cheap
lever is the clip target itself**: 4 dB instead of 6 gains ~1 dB at equal peak for
BPSK / QPSK, same out-of-band power, transmitter only (no format change). Not yet
checked for 16QAM and denser (more in-band clipping noise), nor through the FM / HF
channels: to do before changing `modem_ofdm` PAPR defaults.
**Checked (2026-11-27, scratch scripts, numbers here)**. AWGN, equal peak, LDPC 2/3,
32 blocks x 4 codewords, threshold (FER 0.5) by clip target:
narrow-16qam 9 / 8 (today) / 7 / 6 / 5 dB: 14.4 / 13.5 / 12.8 / 12.6 / 12.6;
air-16qam 8 (today) > 24, 7 / 6 / 5: 23.7 / 23.5 / 23.4; air-64qam 10 > 31, 9 (today)
30.5, 8 / 7 / 6: 29.8 / 29.7 / 30.8; air-256qam 12 / 11 (today) / 10 / 9 / 8: 37.7 /
36.7 / 35.9 / 35.3 / 35.4 (8: an error floor appears). So ~2 dB below today's targets
gains ~1 dB (1.4 for 256QAM) on a linear peak-limited path. Full chain, peak SNR,
30 ppm, 12 pictures per point: through **fm** BPSK / QPSK show no difference (6 / 5 /
4 dB: the same 1 dB cliff, the radio's deviation limiter clips anyway) and narrow-
16QAM LOSES ~1 dB (19 dB: 11 / 8 / 0 of 12 at 8 / 7 / 6 dB: more mean power drives
the limiter harder); through **hf_moderate** QPSK 4 dB: equal or slightly better.
Proposal (author to decide; transmitter policy, no format change): BPSK / QPSK 4 dB;
air 16QAM 6, 64QAM 7, 256QAM 9 (acoustic / cable paths, not through an FM radio);
narrow 16QAM stays 8 (FM). The acoustic speaker is peak-limited and slightly
nonlinear: a live A/B before adopting.

### E19 Soft bits of a dropout

soft bits of a dropout (2026-11-27, after E17, `experiments/e19_dropout_llr.py`,
`modem_ofdm.DROPOUT_WEIGHTING`, receiver only). One air-16qam block of 72 codewords,
22 dB, a 0.3 s mute in it, exact start: 72/72 codewords lost today. Weight 0 for the
symbols that fail the existing level test (pilots < 0.4 x median): 0/72 when the mute
covers whole symbols, but 27-34/72 when it cuts a symbol: that symbol keeps 0.5-0.7
of its pilot level and passes the test, yet half of its FFT window is empty. Fixed by
weighting every symbol by 1 / its own pilot scatter (relative to the median symbol,
never above 1): 0/72 in every position. E17's grid (codewords lost):

| air-16qam, 22 dB | depth 24 | 48 | 72 |
|---|---|---|---|
| 0.3 s x 0.2/s, before / after | 21 / 20 % | 36 / 15 % | 33 / 9 % |
| 0.3 s x 0.5/s | 51 / 40 % | 60 / 41 % | 59 / 58 % |
| 1 s x 0.1/s | 11 / 11 % | 22 / 16 % | 25 / 25 % |
| none | 0 / 0 | 0 / 0 | 0 / 0 |

air-qpsk at 12 dB is not informative: at that SNR it loses 2-16 % without any dropout
(E17's SNR choice was too close to its threshold). HF (hf_study, 8 trials, 3 dB steps,
narrow-bpsk / qpsk / 16qam), before -> after: hf_poor 16QAM never -> 24 dB (8/8 vs 3/8
at 24), hf_disturbed BPSK 12 -> 9 dB, QPSK 1/8 -> 5/8 at 15-21 dB; the rest equal
(ssb 16QAM 7/8 -> 5/8 at 9 dB: one 3 dB step, trial noise). 63 live recordings (run11-
13, the night's 1024QAM, phone A/B runs): no picture changed state, failed codewords
1647 -> 1623. Tests pass. Default since this commit (DECISIONS B6). Depth stays (D3).

### E20 Live dense QAM, pilot level, postamble clock

live dense QAM, morning 2026-11-27 (laptop LEFT speaker as the GUI -> phone app,
unprocessed mic, run by adb; recordings out/live/morning/). 256QAM with / without the
pilot: 240/240 both. 1024QAM, codewords lost of 240 (288 at depth 96):

| run | depth 48 | 48 no pilot | 24 | 24 no pilot | 96 | 96 no pilot | 48 +3 dB | 48, pilot -6 dB |
|---|---|---|---|---|---|---|---|---|
| 08:48 (2-4 kHz at 6-10 dB) | 179, 154 | 239 | | | | | | |
| 09:09 (2-4 kHz at 18-21 dB) | 14 | 12 | 4 | 240 | **0** | 26 | 1 | 20 |
| 09:09 replayed, postamble clock | 14 | **0** | 4 | 99 | 0 | 26 | 1 | 20 |

The same 1024QAM on both speakers: nothing (the second speaker combs the spectrum, 9-11
dB dips at 14-18 kHz). Constellation SNR is flat across the blocks of a transmission
(~29 dB at 4-16 kHz): the losses at the end that the author saw in the app are 1024QAM
sitting on its threshold, not a defect of the last blocks (the fountain repair packets
simply come last). Between the two runs only the 2-4 kHz band changed (the author had
handled the phone): 1024QAM is that sensitive to the placement. **The pilot helps
1024QAM**: the phone's clock is ~12 ppm off the laptop's; the dewarper removes it before
the demodulator, +1 dB of constellation SNR, which on the threshold decides (1 vs 61-86
packets at 08:48). Without it, short blocks (depth 24: 1.1 s) did not decode at all: no
block decoded -> no clock measured -> none decodes. Fixed in the receiver:
`pipeline._postamble_clock`, the distance from the preamble to the postamble (9-16 ppm
measured, true 12) as one more candidate of the clock search and as the second pass's
clock when the search found none (as the only clock it made depth 96 worse: a 3 s block
needs ~1 ppm, which the search + the blocks' own fit give). A pilot 6 dB quieter still
did its job there (20 vs 14 lost, one run at ~29 dB).
**Pilot level, simulated (2026-11-27; the author asked for a quieter pilot): rejected.**
Full chain, 30 ppm. Moving phone (+-5 / +-10 cm at 1 Hz): air-16qam 25-30 dB, 64QAM
40, 1024QAM 50: 0.12 and 0.06 both decode every run (none without a pilot). But at
the threshold of air-qpsk: moving, 13 dB: 0.12 3/4 pictures, 0.06 0/4 (= no pilot);
still, 13 dB: 0.12 4/4 clean, 0.09 4/4 with losses, 0.06 3/4, no pilot 4/4 clean. A
weak pilot makes the tracker follow noise and the dewarper adds it to the audio. The
level stays 0.12; a lower level only for the dense modes (high SNR) would be possible
(per-modem level, the receiver does not care), not proposed now.

### E21 Receiver status display

receiver status display (2026-11-27, the author: "like EasyPAL's sync column").
`phonon/rx_status.py` (shared by the GUI, `phonon_gui/sync_status.py`, and the
app, `android_bridge.Receiver.status_json` + `SyncRow` in ReceiveScreen.kt): lamps
input / pilot / preamble / header / data / picture (grey / green / yellow / red) and an
SNR bar with a mark at what the modulation needs. New: `DemodResult.snr_db` (per
carrier Es/N0 of a block: the lower of the pilots' estimate less a per-profile bias
of 1.0-2.1 dB and the data's scatter around the nearest points; both as medians over
the carriers, so a few bad carriers, which the soft-bit weights discount, do not drag
it down), a "block" event per demodulated block, `StreamReceiver.pilot_locked`.
Calibrated on AWGN: displayed SNR at the codeword threshold (FER 0.5) BPSK 1/2 -1.5,
QPSK 1/2 1.7, 16QAM 2/3 9.2, 64QAM 2/3 17.9, 256QAM 2/3 24.0, 1024QAM 2/3 30.1 dB (the
receiver's own floor makes 1024QAM need more than theory). On the morning's live
recordings: the 1024QAM run that decoded shows a margin of +0.6 dB, the one that did
not -1.5 dB. Display only, nothing normative.

### E22 First-pass channel prior

first-pass channel prior (2026-11-27, receiver only: RX-7, docs/VERSIONS.md). New tool `live_regress.py`:
every saved live recording cut into its transmissions and decoded (34 transmissions
with header v7; older recordings have no readable header). Diagnosis of the morning's
depth-24 air-1024qam (8 symbols per block, pilot on): EVERY block failed in the first
pass at a displayed 30 dB, and the second pass, with the same positions and clock but
the segment's averaged channel as a prior, decoded 236 / 240. Not the clock: too few
pilot looks per carrier in a short block. Without the pilot the same blocks also drift
~0.3 samples per block (the phone's ~12 ppm) and the first pass never decodes one to
learn it from; the second pass then saves only 141 / 240 (the pilot's dewarper takes
out a non-linear clock that no straight line does, E16). Change: a block that does not
decode completely in the first pass is tried again with the channel of the segment's
EARLIER blocks (their pilots, decoded or not: `pipeline._channel_prior`, shared with
the second pass), kept only if it decodes more (`FIRST_PASS_PRIOR`). Live replay vs
6416152: 8 transmissions changed, all for the better, none worse: depth 24 + pilot
first-pass failures 240 -> 35 (lost 4 -> 3), depth 96 without pilot lost 26 -> 13,
the failed both-speaker 1024QAM runs 179 / 229 / 154 -> 172 / 209 / 151; in total
6148 -> 6102 codewords lost, first-pass failures 6736 -> 6402. Simulated room-16qam
at 14 dB: first-pass failures 36 -> 5 (test). The block's displayed SNR stays its own
estimate (rx_status' calibration; against the prior the pilots scatter 1-3 dB more).
Cost: one more demodulation + LDPC for a block that failed, which the second pass
would otherwise do later.

### E23 Bit loading on the measured live channel

bit loading on the MEASURED live channel (2026-11-27; the author asked about
adaptive QAM as in 5G). 5G adapts with feedback (the receiver reports CQI, the
scheduler picks MCS and resource blocks); a broadcast picture has none, so what
counts is how much a FIXED per-band choice would give on real channels.
`experiments/e23_bit_loading.py`: the morning's 10 live air-1024qam transmissions,
every equalized data point against the point SENT (regenerated from the seed) ->
effective SNR per carrier with everything in it (noise, echo, clock, estimate error).
Median 25-27 dB; per 2 kHz band from 0 to 20 kHz: 13-16, 13-20, 24-27, 28-31, 30-31,
28-29, 29-31, 27-31, 21-24, 22-25 dB: the laptop speaker's low end is 12 dB worse
than the middle, every run. A code decodes when the carriers' BICM information
reaches (R + GAP) x the bits; GAP = 0.10 from the live outcome itself (1024QAM 2/3
complete at 0.785 information per bit, > 10 % lost at 0.729-0.744). Net bits per OFDM
symbol at rate 2/3 (1564 carriers):

| runs | uniform | 8 bands | per carrier | one QAM, rates 1/2..7/8 finer |
|---|---|---|---|---|
| 6 runs where 1024QAM decoded | 10427 | +0 % | +0 % | +0 % |
| 4 runs where it failed (08:4x, depth 96 no pilot) | 8341 (256QAM) | +19-22 % | +19-25 % | +12 % (1024QAM 3/5) |

The 8-band choice in the failed runs: the lowest band (0.3-2.7 kHz) at 64QAM (or
256QAM), all others 1024QAM. So per-band QAM gains nothing while the top modulation
fits (1024QAM is the ceiling: the best band at ~31 dB cannot carry 4096QAM), and
turns the CLIFF of a whole step (1024 -> 256QAM, -20 %) into ~-5 % when it does not.
A finer code-rate ladder gives two thirds of that without knowing the channel. A
fixed "1024QAM with the lowest band at 64QAM" would have cost 5 % in the 6 good runs
and saved the 4 failed ones; it needs no header field (a new modem id: the E10 carrier
classes already exist in the modem). Proposal, not adopted: an experimental modem
with a softer low band and a live A/B against air-1024qam (abtest.py plan).

### E24 Receiver speed

receiver speed (2026-11-27, RX-8; the phone fell behind on 1024QAM). Profile of
the streaming receiver on a live air-1024qam transmission (10.4 s, pilot on): 28.1 s
on the PC, 20 s of it in the clock search (15 clock candidates, each through LDPC, on
audio the pilot's dewarper had already put on the sender's clock). Now every
candidate is only demodulated, ranked by its block SNR (the pilots fit best at the
right clock), and the CLOCK_SEARCH_DECODE = 2 best plus the postamble's guess go
through LDPC: 11.2 s. LDPC: the parity-check construction on numpy arrays (2.1 ->
0.17 s per code at the first reception; H identical bit for bit) and the decoder's
working arrays holding only the codewords still iterating (~1.4x, outputs identical
bit for bit): 7.2 s = 0.69 x real time. Live replay of all 34 transmissions: identical
results (6102 lost, 6402 first-pass failures), CPU for the corpus 3446 -> 1332 s.

### E25 Receiver headroom (neural receiver: go / no-go)

receiver headroom (2026-11-27; the author asked about neural receivers, DeepRx:
one network instead of channel estimate + equalizer + demapper). Go / no-go before
training anything, `experiments/e25_receiver_headroom.py`, on E23's ten live
air-1024qam transmissions (payload known: every sent point known).
Grid part (the receiver's equalized points vs the sent ones):
| | median SNR per carrier | runs that would decode (1024QAM 2/3, E23 GAP) |
|---|---|---|
| today's receiver (RX-8) | 24.8-27.2 dB | 6 / 10 |
| genie channel (re-estimated from the SENT points, leave-one-out) | +0.3-0.7 dB | 7 / 10 |
| + linear canceller over the 4 neighbouring points | +0.0 dB | 7 / 10 |
| clean transmitter output through the receiver (TX floor) | 35.7-37.1 dB | 10 / 10 |
The residual is Gaussian (kurtosis 1.9-2.0, Gaussian = 2), there is no speaker
compression (outer points: gain 1.000, error equal to the inner ones), and the
error does NOT depend on the playback level (+3 dB: 27.2, -6 dB: 26.5 dB): the signal
makes it itself. A better channel estimate or a non-linear model (the part DeepRx
learns) has ~0.5 dB to win here.
Time part (`--echo`): the recording against the clean transmitter output; phone clock
followed (delay tracked against the predicted recording, iterated), one 333 ms
impulse response. Usable for the five pilot runs of 09:09 (their response decays
below -48 dB; the no-pilot and 08:4x runs are not followed well enough and smear).
Energy after the 18 ms usable prefix: -27 dB (prefix-50 ms -28, 50-100 ms -37).
Per 2 kHz band, median dB:
| band kHz | 0-2 | 2-4 | 4-6 | 6-8 | 8-10 | 10-12 | 12-14 | 14-16 | 16-18 | 18-20 |
|---|---|---|---|---|---|---|---|---|---|---|
| receiver on the recording | 14.6 | 19.6 | 27.0 | 30.7 | 30.2 | 28.0 | 30.4 | 29.9 | 23.3 | 23.5 |
| the echo ALONE (clean * h, no noise) | 15.1 | 20.0 | 27.4 | 30.9 | 30.5 | 28.3 | 31.2 | 30.8 | 24.8 | 25.6 |
| echo cut at the prefix | 30.2 | 35.3 | 36.8 | 36.7 | 36.0 | 34.9 | 34.2 | 33.3 | 32.0 | 31.1 |
| without the echo (linear residual + cut) | (7.5) | 18.6 | 31.7 | 31.9 | 31.3 | 30.3 | 29.4 | 28.2 | 25.1 | 24.3 |
**The receiver's error is the echo beyond the cyclic prefix**: the echo alone leaves
it the same SNR as the recording, in every band, the low band included (long
low-frequency reverb). It is linear and deterministic (the previous symbol through
the long impulse response), so it can be cancelled: up to +2-5 dB at 4-12 kHz, little
above 14 kHz (noise there). At E23's GAP that is 1024QAM 3/4 or 4096QAM 3/5 instead
of 1024QAM 2/3 in 4 of 5 runs (+8-12 %, with a finer rate ladder), or the same speed
with margin. (0-2 kHz: the linear residual is unreliable, 7.5 dB below what the
receiver gets: reverb longer than 333 ms or narrow-band noise.) A longer prefix does
not pay: 45 ms (energy after 50 ms -36 dB) costs 20 % of the airtime for those 2-5 dB.
Consequence: not a neural receiver first, but an echo (ISI) canceller in the
receiver: long impulse response from the decoded blocks, the previous symbol's tail
subtracted, the failed codewords decoded again (RX-9 candidate). A neural receiver
stays worth measuring on channels where E25's grid part finds non-Gaussian or
non-linear error (FM radio, a moving phone).

### E26 Late-echo canceller

late-echo canceller (2026-11-27, RX-9; E25's finding; `phonon/echo.py`). In the
second pass, for the codewords still lost: the transmitted audio is rebuilt from the
receiver's own decisions (every OFDM block's demodulated bytes through
`modulate_block`: scrambler, pilots, prefix and PAPR clipping as sent; placed at the
block's measured timing and clock), the room's impulse response estimated from it
(H1, Welch cross-spectrum, 200 ms), its part later than the usable prefix minus 1 ms
convolved with the rebuilt audio and subtracted from a COPY of the recording; the
existing receiver then estimates the (now short) channel again from the pilots.
Twice (ECHO_ITERATIONS = 2): the first pass's decisions are poor exactly where the
echo hurts (256QAM, -17 dB at 40 ms: 7 % bit errors, rebuilt audio only 18 dB
clean; one round removed 8 dB of the echo), so every block is demodulated again on
the cleaned audio and the echo removed again from the original. Safety: a try of
the second pass, so only codewords still lost are added, each with LDPC converged
and a good packet CRC-32; the recording itself is never changed (tests/test_echo.py).
Simulated (air-256qam, 12 kB, echo + 38 dB SNR), codewords lost without -> with:
-17 dB at 40 ms 22/96 -> 0; -14 dB at 30 ms 52/96 -> 0; -14 dB at 40 ms nothing
received -> 0/96; -20 dB at 40 ms 0 -> 0. Live corpus (`live_regress.py`, 34
transmissions): 10 -> 12 complete, 6102 -> 5725 codewords lost, 7 better, 0 worse.
Morning air-1024qam: 14 -> 0, 1 -> 0, 18 -> 0, and the two 08:4x runs that FAILED
(172/240 and 151/240 lost) now complete. Not helped: the no-pilot runs (the phone's
non-linear clock, E16) and the both-speakers run. Cost: only when codewords are
still lost after the second pass; replay of the corpus 149 -> 227 s.

### E27 DeepJSCC, a learned analog picture modem

DeepJSCC, a learned analog picture modem (2026-11-27, started; ROADMAP 16;
`experiments/e27_deepjscc/`, ML venv with PyTorch + CUDA, RTX 5060). One network
maps the picture straight to OFDM carrier values and back, no packets or FEC: the
picture degrades gradually with the SNR instead of the digital cliff.
Channel in PyTorch (`channel_t.py`): our OFDM grid (pilots, PAPR clip + filter at
14 dB as air-scan-analog, prefix), rooms = run11 (the only full-band probe response:
runs 1-9 are dead above 16 kHz, the old probe's sweep) + the 5 morning responses E25
measured (`save_irs.py`) + synthetic rooms (RT60 0.1-0.6 s, tail -25..-8 dB, a random
+-8 dB speaker curve); FM = channel.MODELS["fm"]. The receiver measures channel and
noise from the pilots only; a transmission needs >= 8 symbols (as air's blocks), so
training packs 8 crops into one. Model (`model.py`, 8.2 M parameters): 4 stride-2
stages, C = 16 latent channels = 1/96 of the picture's values; the encoder does not
know the SNR, the decoder gets each value's reliability (|H|^2 / noise, like E7).
First model `air_c16`: DIV2K (800 photos, half resolution, random 256 crops), SNR
10-45 dB, 30000 steps x 0.21 s (107 min). Test card 640 x 480 = 0.9 s of air (data
only). Validation PSNR (one random room per value, scatters +-2 dB at 10 dB):
| SNR (3 kHz) | 10 | 28 | 45 |
|---|---|---|---|
| 24 DIV2K validation crops | 21.6 | 23.5 | 25.8 |
| test card | 15.7 (15-19) | 21.7 | 21.8 |
At 28-45 dB all colours, the circle, the grid and the big text are right, the small
text nearly readable; at 10 dB colours and layout, no detail. The colour axis green-
magenta was learned last (~step 5000: test card 13.8 -> 17.8 dB). Next: the fair
comparison at equal airtime over SNR (air-scan-analog, digital WebP, SSTV), then FM.
**Live, 2026-11-27** (`live.py`: framed like air-scan-analog, keep = 0 in the meta
frame; abtest plan `fast`): laptop LEFT speaker -> S23+ touching it, a 720p photo in
4.2 s of air: PSNR 31.1 dB 3 of 3 = the model's own ceiling (clean loopback 31.1), the
line scan 33.7-34.1 dB in 65 s. At 50 cm: no header (E28).
**Equal airtime** (2026-11-28, `equal_airtime.py`, out/e27/eq_640.log, eq_1280.log):
the test card + 4 DIV2K validation photos, 4:3; jscc's whole transmission (silence,
preamble, header, meta frame, body) sets the budget T; the digital air modems (default
FEC, 10 % repair, whole picture) get the best WebP quality fitting K*T, the line scan the
best quality fitting K*T; channels ideal / touching / 50 cm room (measured IRs, E28),
30 ppm, SNR average in 3 kHz BEFORE the room (the same for all systems; the absolute
room figures are pessimistic: live, air-16qam works touching). Mean PSNR, a failed
digital reception counted with what the receiver shows (partial WebP or grey):

| 640x480, T = 3.65 s (body 0.9 s) | 10 dB | 20 | 30 | 40 |
|---|---|---|---|---|
| jscc, ideal | 15.4 | 21.0 | 22.5 | 22.8 |
| line scan x1 / x2 / x4, ideal | 10.6 / 11.2 / 13.9 | 14.3 / 19.4 / 23.3 | 16.6 / 22.2 / 27.8 | 17.0 / 22.6 / 28.8 |
| digital x1 | does not fit (overhead > T) | | | |
| air-16qam x2 / x4, ideal | fail | 26.0 / 28.9 | 26.0 / 28.9 | 26.0 / 28.9 |
| jscc, 50 cm room | 13.7 | 17.9 | 20.4 | 21.7 |
| air-16qam x4, 50 cm room | fail | fail | fail | 22.7 (3/5) |
| air-qpsk x4, 50 cm room | fail | 25.6 from 25 dB | 25.6 | 25.6 |

1280x960 (T = 6.25 s): the same picture; jscc 16.7 / 22.9 / 24.1 / 24.3 dB ideal,
15.0 / 19.9 / 22.4 / 23.3 at 50 cm; digital fits x1 only for the test card (air-64qam,
33.2 dB from 30 dB); at x2 air-16qam 31.3 dB from 20 dB (ideal).
Conclusions: (1) at equal airtime jscc is alone (digital does not fit) and beats the
line scan by 5-7 dB; (2) with 2-4x the airtime digital wins by 4-8 dB ABOVE its cliff,
the line scan reaches jscc at 2x and passes it at 4x; (3) jscc's weakness is its
CEILING (22.8 dB at 640x480, 24.3 at 1280x960, the model's capacity, loopback 31 dB on
a 720p photo), not the channel: it degrades smoothly and works in the rooms where the
dense digital modems fail. A larger model (ROADMAP 19: SwinJSCC / NTSCC family) is
worth training to lift the ceiling; the old model loses only on it.
**Bigger model `air_h16`** (2026-11-29; `train.py --name air_h16 --arch hybrid --width
128 --steps 100000`: conv + attention blocks, 23.8 M parameters, the same C = 16 and
airtime, SNR 10-45 dB, 440 min on the RTX 5060). Validation, mean of the last 5 checks:
DIV2K 21.0 / 24.6 / 25.9 -> 21.8 / 26.2 / 27.4 dB at 10 / 28 / 45 dB, the test card
16.6 / 21.6 / 21.7 -> 19.9 / 22.7 / 24.1. Equal airtime (`equal_airtime.py --model
air_h16`, out/e27/eq_h16_640.log, the same pictures, seeds and budgets as above):

| 640x480, jscc old -> new | 5 dB | 10 | 15 | 20 | 30 | 40 |
|---|---|---|---|---|---|---|
| ideal | 11.5 -> 8.4 | 15.4 -> 15.2 | 19.0 -> 19.8 | 21.0 -> 21.7 | 22.5 -> 23.5 | 22.8 -> 23.9 |
| touching | fail | 11.6 -> 11.5 | 16.5 -> 17.8 | 18.0 -> 19.4 | 20.4 -> 21.5 | 21.9 -> 22.8 |
| 50 cm room | 12.1 -> 11.2 | 13.7 -> 14.4 | 16.0 -> 16.5 | 17.9 -> 19.1 | 20.4 -> 21.4 | 21.7 -> 22.6 |

+0.7 to +1.4 dB from 15 dB up (the ceiling 22.8 -> 23.9); equal at 10 dB; WORSE below
the training range (ideal 5 dB: 8.4 dB, under the grey picture's ~10: the bigger model
extrapolates worse). The conclusions above stand: the gap to digital x4 above its cliff
shrinks from 6 to 5 dB. Next model: train down to 0 dB (`--snr 0 45`) so that low SNR
degrades instead of breaking; a 1.x item (ROADMAP: neural codec), not 1.0.
**Observation (the author, 2026-11-29; not acted on yet):** in both models' test card
the GREEN bar at the top is less saturated / less clean than the other colours.
Candidate causes, to check before the next training: the green-magenta axis is the one
learned last (see above), so the models may be short of it; DIV2K (natural photos) has
few pure saturated greens; the MSE loss in RGB weights all channels equally while the
eye is most sensitive to green. Checks: per-channel error on the card's colour bars;
the share of saturated green pixels in DIV2K; a loss in a luma/chroma space or with
synthetic colour patches added to the training crops. The author's precision: it is
the green bar's EDGES that blur most, maybe because the card's background is greenish
too (low contrast to its neighbour, so little error for MSE to correct). Check: the
edge width per bar, and the bars on a neutral background.

### E28 The header in a room's echo at 50 cm

the header in a room's echo at 50 cm (2026-11-27). Live (abtest `fast`, phone
50 cm from the laptop's left speaker, parallel to it): 2 of 23 transmissions; every
failure is the header, the data band's S/N is 27-44 dB. Impulse response from the
recording (E25's `_align`, `out/hwtest/ir/pos_50cm_ir.wav`; touching:
`pos_touch_ir.wav`), energy after the main path:

| | beyond 8 ms | 18 ms | 50 ms | 100 ms |
|---|---|---|---|---|
| touching | -26 dB | -28 | -36 | -41 |
| 50 cm | **-12 dB** | -13 | -18 | -22 |

Simulated with it (`channel.measured_model`): the fast header (narrow-bpsk, 8 ms
prefix, 400-2600 Hz) has 18-22 of 40 bytes wrong at 25-40 dB and any timing; IR cut
at 8 ms: it decodes, at 18 ms: not. Second defect: the preamble's frequency estimate
is -2.0 Hz (true 0): the echo builds up within each 50 ms Costas tone, the phase turn
`_tone_turn` measures is then not the offset. An air BPSK block of 8 symbols: 66 % of
its bits wrong with -2 Hz, 1 % with 0. Fix (header v8, DECISIONS C7): the air header
(8 symbols of air BPSK, 29 copies soft-combined, 0.8 s) and frequency offset 0 for the
air modems (their pilot's dewarping removed clock and Doppler already). Same
simulation: headers 2/2 for air-qpsk / 16QAM / 64QAM; air-qpsk complete at 25 and 40
dB, air-16qam at 40 dB; 64QAM not (the echo leaves ~13 dB).

### E29 "Needs ~N dB" marks on live sound

the receiver's "needs ~N dB" marks on live sound (2026-11-29, ROADMAP 24.3,
`experiments/e29_snr_marks.py` -> out/e29/). The author saw transmissions decode with
the SNR bar below its mark. Every live recording in header v7+ (155 files, the Rust
core's receiver), cut into transmissions; every data block's displayed SNR against
the share of its codewords decoded in the FIRST pass (what the live receiver shows):

| modulation (default rate) | blocks good/bad | old mark (AWGN, E21) | live: half decode | lowest clean block | lowest median of a completed transmission |
|---|---|---|---|---|---|
| QPSK 1/2 | 304/3 | 1.7 | (no edge seen) | 5.5 | 10.4 |
| 16QAM 2/3 | 163/150 | 9.2 | **~11** (narrow 10.5: 30 %; ultra 13: 85 %) | 10.4 | 15.1 |
| 64QAM 2/3 | 1/120 | 17.9 | **~19** (17.9: 10 %) | - | **17.9** |
| 256QAM 2/3 | 119/304 | 24.0 | **~21** (16-20.5: 10-30 %; 21.7: 91 %) | 18.7 | 21.7 |
| 1024QAM 2/3 | 106/213 | 30.1 | **24-28.5** (no data between) | 26.1 | 31.1 |
| 4096QAM 2/3 | 129/173 | 36.0 | **~32.5** (31.3: 2 %; 32-33: 45-97 %) | 32.3 | 32.1 |

(BPSK: one ultra transmission, nothing heard. "good" = at least half the block's
codewords; the noise blocks after a transmission ends, displayed at -15 dB, are on the
bad side and change nothing.) Findings:
1. The marks are wrong in BOTH directions: 16QAM needs ~2 dB more than on AWGN (the
   room's channel estimate, as E21 expected), the dense modulations 3-4 dB LESS. The
   displayed SNR is the pilots' view (median over carriers of the pilots' scatter,
   capped by the data's scatter); it is not the same number for every modem on one
   channel (one recording, the same speaker and position: 16QAM shows 15.3 dB, the
   dense modems 17.5-18.7), so a mark is per modulation, measured live, not derived.
2. The second pass and the fountain code complete far below the first-pass mark:
   air-64qam completed three times at 17.9 dB with 8-13 % of its codewords decoded
   in the first pass. This is the "max with Try harder" level of ROADMAP 24.
3. Too few points near the edges (1024QAM has none between 24 and 28.5 dB; BPSK /
   QPSK no edge at all): the marks are set to the live half-decode points above
   (rx_status.py and the core's rx_status.rs, same table), BPSK / QPSK stay on AWGN.
   A proper curve needs a ladder recording: each modem at stepped levels (abtest),
   when no GPU training runs (fan noise). That also gives the probe its thresholds.

### E30 Classic SSTV receiver

classic SSTV receiver (2026-11-29, ROADMAP 25, `phonon/sstv.py`,
`tests/test_sstv.py`). 40 modes (Martin, Scottie incl. DX, Wraase SC2, Pasokon, Robot
36 / 72, B/W 8 / 12 / 24, PD 50-290, MMSSTV MP / MR / ML with the 16-bit VIS); every
mode's time = QSSTV's image time (20 ms or 100 ppm), the VIS codes and sizes = pySSTV
(its Martin M2 is 160 wide, MMSSTV / QSSTV / slowrx 320: ours). The receiver works on
the whole recording as a complex baseband (1900 Hz, 12 kHz, +-1700 Hz):
1. **VIS**: two 300 ms leaders found by frequency + coherence every 2 ms, then matched
   tone energy (break, start bit, leaders); bits by 1100 vs 1300 Hz tone energy over
   26 ms. Found down to 5 dB (3 kHz). A recording that starts with the VIS: the
   edge refinement can land 0.2 ms before 0 s; fixed (the candidate was dropped).
2. **Timing**: every sync pulse by matched 1200 Hz energy; the line period from their
   spacing (+-3 %), Theil-Sen + least squares: 2000 ppm read as 2000 +- 1, a 60 Hz
   tuning error taken out to ~1.5 Hz (AFC on the leader).
3. **SNR from the sync pulses**: the share of power one 1200 Hz tone explains, median
   over the lines (with or without a VIS): 10-40 dB read to +0.2..+0.5 dB.
4. **Pixel estimator** (the main finding). A pixel's frequency = the angle of the
   products z[n] z*[n-1] summed over a parabolic window centred on the pixel. Width 1
   pixel = Kay's estimator: best when clean (its taper keeps the neighbours'
   transitions out), but noisy. Luma PSNR (dB) on the test card, AWGN, by width:

   | martin-m1 | clean | 30 | 25 | 20 | 15 | 10 | 5 |
   |---|---|---|---|---|---|---|---|
   | 1 (Kay) | 49.9 | 37.1 | 32.3 | 27.4 | 22.7 | 18.0 | 13.8 |
   | 2 | 34.6 | 34.2 | 33.4 | 31.5 | 28.1 | 23.1 | 17.0 |
   | 4 | 29.1 | 29.0 | 29.0 | 28.8 | 28.0 | 25.2 | 19.4 |
   | **adaptive** | **50.1** | **37.9** | **34.5** | **31.9** | **28.9** | **25.3** | **20.2** |

   Noise in a pixel falls as 1 / (SNR x window), the blur grows as window^2, so the best
   width grows as SNR^(-1/3) (x2 per 10 dB, seen on Martin); short pixels gain more:
   `_pixel_width` = 2 x 10^((20 - SNR) / 30) x (0.457 ms / pixel)^0.8, 1..6, per scan
   segment (Robot's 0.14 ms colour pixels get wider windows than its luma), from the
   measured SNR. Two more fixes in the same step: the window placed with fractional
   precision (a PD 120 pixel is 2.3 samples at 12 kHz: rounding its start lost a
   third), and centred 0.25 sample early (the decimator's delay; measured, +4 dB clean
   on Robot 36). Adaptive vs Kay at 15 dB: pd-120 17.5 -> 24.5, robot-36 18.0 ->
   25.5, martin-m1 22.7 -> 28.9 dB; never worse in any cell. A fixed-filter receiver
   (MMSSTV) picks one point of this trade-off for every signal; this one reads the
   signal's SNR and takes the best point. Fitted on one picture (the test card): a
   picture with finer detail would want narrower windows; Try harder can offer
   sharper / smoother on the saved audio. Next candidates: a 2-D window (the noise is
   independent between lines too, so averaging across lines blurs less than a wider
   window along one); interoperability with real MMSSTV / QSSTV audio and ISS
   recordings.
5. **Without VIS**: the mode whose line period and pulse width explain the most sync
   pulses; the width is now counted around the pulse (a walk from the leading edge,
   where the sync-ness is ~0.5, stopped at once and rejected Robot 36).
`encode.py IMAGE OUT.wav --sstv MODE [--no-vis]` sends one; `decode.py` tries SSTV
when no Phonon transmission is found (`--sstv`: SSTV only). Receive time in Python
~3 s for a 36 s picture.
6. **Live** (2026-11-29, `LiveReceiver` = core `sstv::Live`, in the app's Receive next
   to Phonon; laptop left speaker -> S23+ lying next to it, mic "voice recognition"):
   Robot 36, Martin M1 complete, straight, clock +10..+14 ppm, tuning -1 Hz, SNR 12-13
   dB; PD 120 without VIS (joined 30 s late) found by its sync pulses, 398 rows. The
   same recording on the PC: luma PSNR 23.9 (Robot 36) / 25.6 dB (Martin M1), what AWGN
   at that SNR gives. The SNR does NOT rise with the volume (50 % -> 75 %: input peak
   -41 -> -29 dBFS, SNR 12 -> 12 dB, luma 23.9 -> 24.1): the "noise" is the room's echo
   (it grows with the signal).
   **Edge smear -> edge guard.** The first and last columns were off (Robot 36 from the
   phone: mean error 55 / 84 / 91 in the last 3 columns vs ~30 inside: a green stripe =
   the colour scan's end read into the next 1200 Hz sync, Cr = Cb = 0). Mostly OURS,
   not the room: even a clean loopback had 59 in Robot 36's last column (16 inside):
   the +-1700 Hz baseband filter smears the jump to the next tone over ~0.3 ms, 2
   pixels of Robot 36's colour. Not timing (-0.5 ms fixes the right edge, spoils the
   left). Fix: the pixel window stays EDGE_GUARD_S = 0.25 ms inside its scan segment
   (an edge pixel takes its nearest clean samples). Last 3 columns, error: Robot 36
   12 dB AWGN 19 / 37 / 73 -> ~21 / 25 / 31, PD 120 18 / 33 / 61 -> ~19 / 23 / 31,
   phone Robot 36 55 / 84 / 91 -> 26 / 30 / 31, phone Martin M1 1 / 13 / 60 -> 1 / 4 /
   10; clean pictures as good or better (Robot 36 36.7 -> 37.5 dB); guard 0.1-0.3 ms
   tried (the phone wants more than AWGN: its microphone path smears too).
   A decision-directed equaliser (the picture re-synthesised from the first pass,
   one LS FIR of 63 taps at 12 kHz with a free phase per 5 ms block: a copy rebuilt
   from decoded frequencies drifts in phase, a plain block LS made it 6 dB WORSE)
   fixed the left edge of the phone's Robot 36 (40 -> 27 / 15 / 10) and +0.6 dB:
   for SSTV's Try harder. A no-VIS picture's rows start at
   the top (unknown first line): when the sender ends normally, the rows could be
   placed so the last one is the picture's last.
7. **Live, part 2** (2026-11-29 evening, phone -> laptop, the new PC app). Two faults the
   author saw ("SSTV works every other time"; a Robot 36 closed at row 181 of 240):
   - *A silence ended the picture.* No sync pulse for 3 s (or 4 lines) was taken as the
     sender's end; live, pulses drop out for seconds (phone speaker, noise, echo). Now
     (the author: "switch auto-stop off for SSTV") a picture ends only at its time, at a
     new VIS (real when none of its line pulses falls inside the VIS's 0.6 s, the VIS's
     own 1200 Hz break excepted: the sender gave up or started again; the new picture's
     pulses taken in so far are dropped from the old one) or at the audio's end / Stop
     (then capped at its last pulse). Tests: 5 s of silence inside -> still 240 rows; a
     picture cut at 15 s followed at once by a new one -> 2 pictures, the second whole.
   - *A third-party phone encoder's VIS was not read.* Its "0" sits at 1380-1480 Hz
     (not 1300) and it glides ~10 ms between tones, so the 1100-vs-1300 Hz energy test
     read bit 4 (after a "1") as a "1": parity error, no picture (`out/live/pc/
     encoder_robot36.wav`, strong: rms 0.1, all power in 1-2.5 kHz). Now, when the
     standard reading gives no valid code: each bit's settled mean frequency (its last
     18 of 30 ms) against 1200 Hz, at shifts 0, +-5, +-10 ms of the leader's time; the
     valid code most shifts agree on (then the smallest shift). That recording: Robot 36,
     240 rows, batch and live. Standard encoders keep the old path unchanged.
   Our own phone Robot 36 to the laptop in the same session: 240 / 240 (SNR ~2 dB by
   the sync estimate, the phone lying further away; moire from the room's echo).
   The author's own runs (Robot 36, live): MMSSTV's picture is clearly WORSE than our
   core's, but its detection is good, maybe better than ours: what to learn from it (the
   SSTV corpus, ROADMAP 1.x).

### E31 Short dropouts in the air modems

short dropouts in the air modems (2026-12-02, the stability repair; the author:
"reception quality matters as much as stability"). Simulated "bursts" (20 ms muted
once a second on average, `stream_regress sim`) wrecked the air modems even at +10
dB: air-1024qam lost 1608 of 2467 symbols, air-256qam 754 of 1985, air-64qam at +2 dB
did not complete; long fades, ultra and narrow barely suffered. Not the clock (the
same with 0 ppm) and no pilot-tracker cycle slips. Two causes, found with one block
demodulated in isolation (a 20 ms hole in symbol 5 of 10, 30 dB):
1. **The demodulator.** The hole sits inside a ~100 ms symbol: its pilots keep ~0.8
   of their level, above the 0.4 dropout test (E19), but the gap smears every carrier
   over its neighbours, and those pilots spoil the whole block's timing, phase and
   channel estimate: bit errors 6 % -> 8.5 % on EVERY symbol (1024QAM 5 -> 10 %).
   Fix (`ofdm_rx.rs` / `modem_ofdm.py`, HOLE_*): the symbol's FFT window in 5 ms
   stretches; one below 0.35 x the block's median level (a hole) or above 4 x (a
   click) keeps the symbol out of the estimates. Its soft bits stay, weighted by its
   own pilots' scatter around the channel of the others ("soft"; erasing the whole
   100 ms symbol for 20 ms lost data near the threshold: air-16qam +0 dB worse, a
   room-16qam +10 dB transmission no longer completed). Isolated block: the other
   symbols back to their clean error rate. Full regression (240 simulated cases, 177
   live transmissions): simulated 160 -> 165 complete, 36 better, none lost
   (room-16qam bursts lose 4-8 symbols more, still complete); live: no change at all
   (no short holes in them: the detector never fired).
2. **The pilot tracker** (the dewarper, E16). In the hole it keeps adding phase steps
   of noise: the time axis wobbles (pilot at 15 dB, 30 ppm: up to 0.66 samples, ~0.26
   on average around each hole; ~10 degrees on the top carriers of 1024QAM); with 1.
   alone the neighbours of a hole stay ~2 dB worse. Fix (`doppler.rs` / `doppler.py`,
   HOLE_*): while the pilot is followed, a drop below 0.7 x its level (out again above
   0.85: hysteresis) is coasted on the mean step, then bridged by the phase turn
   measured across the hole, taken nearest to the predicted one: the wobble 0.09
   samples at most. A "hole" longer than 50 ms is a new level or a fade: that level is
   taken (bridged if the pilot is above 0.3 x the old level). Detector history: a
   fixed 0.7 without hysteresis also fired on live acoustic fades, 0.3 missed holes
   at low SNR (air-qpsk +4 dB lost a completion), 0.5-0.6 flickered in and out of
   holes; giving up after 50 ms by re-confirming the pilot made a recording whose
   pilot level dropped for good loop through "holes" every 150 ms.
Both together, full regression: simulated 160 -> 176 of 240 complete (17 more, 33
better, none lost; the only worse are room-16qam bursts: 4-8 symbols more, still
complete); live 111 -> 112 of 177 transmissions complete, none worse. Examples:
air-1024qam +10 dB bursts 1608 -> 240 lost and complete, air-256qam +4 dB 1174 -> 81,
air-64qam +2 dB 496 -> 32, air-qpsk +4 dB 40 -> 0. Tests: `ofdm_rx`
a_short_hole_spares_the_other_symbols, `doppler` the_track_holds_through_short_holes
(both fail without their fix).

### E32 Simulated rooms

simulated rooms (2026-12-03, after the stability repair; `experiments/e32_rooms.py`,
pyroomacoustics 0.10.1 (MIT, in the imgsound venv only, never imported by the library)).
100 seeded shoebox rooms (floor 3-8 m, height 2.4-3.2 m, RT60 0.2-1.0 s Sabine with
uniform walls, speaker -> mic 0.3-3 m log-uniform, image source method), a 2000-byte
payload in room-bpsk / -qpsk / -16qam, air-16qam / -64qam, narrow-qpsk, AWGN 20 and 35
dB (average, 3 kHz), 30 ppm; received by the core's StreamReceiver, the late-echo
canceller off (new switch PHONON_NO_ECHO, `segment.rs` echo_cancel_on) and on. 1200
receptions, ~3 min on 16 cores. Complete of 100 (canceller off -> on):
    room-bpsk 55 / 55 (20 and 35 dB), room-qpsk 56 / 60, room-16qam 16 / 21 -> 23,
    air-16qam 0 / 26, air-64qam 0 / 10, narrow-qpsk 40 -> 42 / 42.
**The model is harsher than our real rooms**: direct-to-reverberant ratio 0-10 dB and
-6 .. -15 dB of energy later than 20 ms, against 9-24 dB and -15 .. -29 dB in the 13
measured responses (`out/hwtest/ir`); only run9 (~2 m, where only room-bpsk decoded
live) looks like a typical simulated room. Omnidirectional source, no furniture, no
speaker response: a stress test, not a forecast. Findings:
1. **The preamble's frequency estimate is biased by reverberation** (sync._tone_turn:
   the phase turn within each ~50 ms Costas tone, which never reaches a steady state
   in a room with RT60 0.5-1 s). No offset was simulated, yet |df| was 0.64 Hz median,
   1.9 Hz at 90 %, 5.5 Hz at most. room-bpsk completes had |df| 0.26 Hz median, its
   "no valid packet" failures (header read, every codeword lost) 1.21 Hz: beyond what
   the room profile's own residual-offset tracking takes (+-1 Hz). Room 3 (RT60 0.58 s,
   0.37 m, -10.5 dB after 45 ms): 1.1 Hz, block SNR -0.8 dB, nothing decoded; with the
   offset forced to 0 block SNR 7.7 dB and complete. The same failure with the room's
   response cut at 40 ms (inside the 45 ms prefix), so it is not the echo beyond the
   prefix. The air modems are spared since E28 (their pilot; offset 0).
2. **room-16qam is lost at its header**: 73 of 100 "nothing found" at 35 dB, even in
   mild rooms (room 2: RT60 0.22 s, -15.5 dB after 45 ms, where room-bpsk / -qpsk
   complete). It uses the fast header (narrow-bpsk, 8 ms prefix; `uses_fast_header`:
   16QAM "needs 16+ dB anyway"), which a room's echo breaks, as it broke air's (E28).
   Not the offset: forcing it to 0 did not help.
3. The robust header (header-fsk4) fails in ~24 rooms, all very reverberant (-5 .. -8
   dB after 45 ms, RT60 0.5-1 s, 1.3-3 m): worse than any measured room.
4. The echo canceller rarely helps here (+2 room-16qam, +2 narrow-qpsk): most failures
   decode nothing, so it has no decisions to rebuild the echo from.
5. air at 20 dB: 0 of 100 is the noise (the band is ~6x wider than 3 kHz), at 35 dB
   the echo beyond its 20 ms prefix: complete up to ~-9 dB of late energy (16QAM),
   ~-14 dB (64QAM). Expected: air is the close-range profile.
Fix of 1 (RX-13, DECISIONS C8): the offset from the cyclic prefixes, tried on a
segment's first block (prototype on the 100 rooms, the true offset 0 or 3 Hz: error
0.016 Hz median, 0.11 Hz max for room-bpsk; narrow-qpsk 0.21 / 1.95 Hz, its 8 ms
prefix shorter than the rooms' echo). Kept only when that block decodes more
codewords. Complete at 20 / 35 dB: room-bpsk 55 / 55 -> 68 / 67, room-qpsk 56 / 60 -> 69
/ 73, narrow-qpsk 42 / 42 unchanged; live and simulated regression identical. The run
computes each room once (`out/e32/irs/`): recomputing it per reception on 16 processes
ran the PC (32 GB) out of memory. Results `out/e32/rx12.json` (before), `tie_never.json`.
Fix of 2 and 3 (TX-7, DECISIONS C9): the room modems send the air header (hdr_*.json,
air_*.json, lo_robust.json): read in all 100 rooms (fast 27, robust 76); complete at
5 / 10 / 20 / 35 dB room-bpsk 15 / 56 / 68 / 67 -> 31 / 59 / 68 / 70, room-qpsk 0 / 37 /
69 / 73 -> 0 / 45 / 72 / 76, room-16qam 16 / 23 -> 21 / 33 (20 / 35 dB). room-16qam is
now limited by its data (60-70 rooms "no valid packet": 16QAM needs the late energy
below ~-13 dB).

### E33 A modelled FM radio link

a modelled FM radio link (2026-12-03, before the two-radio stage;
`experiments/e33_radio.py`, ~2 min on 16 cores). The "fm" model was audio only
(emphasis, limiter, band-pass, white audio noise). New RF models in `channel.py`
(`radio_link`): the same TX audio chain, then complex-baseband FM (unit carrier),
complex RF noise at a CNR in the IF bandwidth, a 6th-order IF filter, the
discriminator angle(z[n] conj z[n-1]), squelch, de-emphasis, 300-2800 Hz. `fm_rf`:
2.5 kHz deviation, 11 kHz IF (a 12.5 kHz channel); `fm_rf_wide`: 5 kHz, 16 kHz (25 kHz).
Optional VOX at the transmitting radio (`vox_mask`: attack, hang; 1 ms blocks, keys on
a peak above -34 dBFS) and a squelch tail (0.15 s of discriminator noise after each
carrier drop). `simulate.py --channel fm_rf --cnr DB [--vox ATTACK_MS,HANG_MS]
[--tail-ms MS]`. Checked against theory (`test_channel.py`): above threshold the
output noise in 300-3000 Hz is (1/3)(f2^3 - f1^3) N0 / deviation^2 within 0.3 dB (only
the quadrature half of the noise moves the phase); clicks: none at 20 dB CNR, 0.5/s at
12, 9/s at 10, 85/s at 8, 430/s at 6 dB (2.5 kHz, 11 kHz IF): the classic ~10 dB FM
threshold. Not modelled: a squelch closing at low CNR (assumed open, "monitor"), RF
fading, carrier offset (it becomes DC and is filtered out), the radio's own audio
response. Payload 1000 B, 30 ppm, the core's StreamReceiver, 5 seeds per point.
**Part A, CNR threshold** (all 5 complete from this CNR up; audio SNR there, 3 kHz):

| modem | fm_rf | + fm-comp | fm_rf_wide | + fm-comp |
|---|---|---|---|---|
| fsk4 | 3 dB (0.7) | 4 dB | 1 dB (0.8) | 3 dB |
| narrow-bpsk | 3 dB (-1.0) | 5 dB | 2 dB (0.7) | 3 dB |
| narrow-qpsk | 4 dB (1.6) | 6 dB | 3 dB (2.9) | 4 dB |
| narrow-16qam | 8 dB (11.6) | 10 dB | 7 dB (13.5) | 7 dB |

1. The robust modems work BELOW the FM threshold (3-4 dB CNR, hundreds of clicks per
   second): the LDPC with interleaving takes the clicks as short bursts. Only
   narrow-16qam needs the CNR near the threshold (8 dB).
2. The wide link gains 1-2 dB (more FM improvement from the larger deviation).
3. `--fm-comp` costs 1-2 dB at the threshold on the RF link too, as M6 found with the
   audio model (after the de-emphasis the top carriers arrive weaker than flat noise).
   Its gain (no limiter error floor at high SNR) depends on how hard the radio's input
   is driven, which only a real radio shows. Off by default stays.
**Part B, VOX** (fm_rf, CNR 30 dB, hang 0.5 s, 2 seeds; attack 50-300 ms, lead-in
0-0.5 s): every case complete except narrow-16qam without a lead-in at a 300 ms
attack. Checked further: fsk4 / narrow-bpsk / narrow-qpsk come through even with a
1.2 s attack and no lead-in: the start is lost, the robust postamble at the end is
found and the buffered data decoded (late join). narrow-16qam was lost from ~0.4-0.6 s
of lost start, with or without the radio model (the start zeroed in an ideal channel:
no event at all), while the batch receiver and the Python reference decoded it: the
stream receiver's `flush` never searched the front end's delayed tail, where the
postamble of a file ending right after the transmission sat, and a fast blip waited
for the longest fast header (air, 0.8 s) before reading its 0.24 s header. Fixed in
RX-14 (DECISIONS C10): every case of part B complete (`out/e33/vox_rx14*`),
narrow-16qam without a lead-in up to a 0.9 s attack (1.2 s: the header read, too
little data left at 10 % repair). Live listening was never affected (audio goes on
after a transmission), only files ending right after one. The transmissions have no pause longer than 22 ms (GAP_S), so
a VOX hang of any usual length never unkeys inside one.
Results `out/e33/results.json`, `results_summary.txt`, `results_cnr.png`.
### E34 Which number shows a packet's FEC margin

(2026-12-05, for the packet map's colours; a temporary dump in `rx::fec_decode_block`, not
kept.) Every LDPC codeword the receiver decoded in all live recordings (`stream_regress
run`, 83 350 codewords; repeats of the receiver's passes included), and for each its TRUE
margin: the most extra noise, in 0.25 dB steps up to 15 dB, under which it still decodes to
the same message. Extra noise by the consistent-Gaussian model of the signed LLRs (mean m,
variance v): L -> g L + N(0, v g (1 - g)) lowers m^2 / v by the factor g; one noise draw
per step. Candidates: the decoder's iterations, the corrected message bytes (hard decision
vs the result), and m^2 / v itself.

| ldpc12 (k = 1016, 3860 codewords) | error of the margin it predicts (sd) | AUC for "margin < 1 dB" |
|---|---|---|
| margin itself (spread) | 2.54 dB | |
| iterations | 1.60 dB | 0.81 |
| corrected bytes | 1.14 dB | 0.91 |
| m^2 / v (calibrated per code) | 0.48 dB | 0.98 |

Margin by corrected bytes (ldpc12, median): 0 -> 6.5 dB, 1-2 -> 5.3, 3-5 -> 2.8, 6-10 ->
2.0, 11-20 -> 1.5, 21-30 -> 1.0, > 30 -> 0.75 dB. By iterations only three states: 0 ->
7.0, 1-2 -> 1.25, >= 3 -> 0 dB.

1. Corrected bytes tell the margin better than iterations, and in finer steps. Chosen
   (the author): `rx::margin_class`, <= 2 % of the packet's bytes easily (margin ~4 dB and
   more), <= 16 % with some margin (~1.5-3 dB), more at the edge (~1 dB or less).
2. m^2 / v looks best, but the margin was measured with the same Gaussian model, so it is
   favoured by construction, and it is not calibrated across modulations (the fitted
   thresholds per code disagree with the code rates). Not used.
3. The dense-QAM codes (ldpc23 / ldpc on 1024-4096QAM) were nearly all at the edge in
   these recordings (ldpc23: 99.8 % under 1 dB, 177 665 codewords failed): they tell
   nothing about the thresholds. RS is not measured (its thresholds are by its limit).

### E35 The neural modems on narrow through a modelled FM radio, no training

(2026-12-05, ROADMAP 2 step 1; `python/lab/experiments/e35_narrow_ml.py`, results
`out/e35/`: report.txt, grid_fm_rf*.png; ~7 + 1 + 4 min on 16 cores.) The two networks
trained for air (V1 = air_c16, V2 = air_h16, E27), unchanged, with their 9600 values per
640x480 picture put on the narrow grid (88 carriers 400-2575 Hz, 66 values per 48 ms
symbol: body 7.0 s, 8.5x air), PAPR clip 14 dB, 30 ppm, through `fm_rf` / `fm_rf_wide`
(E33: the radio chain with RF noise at a CNR, clicks below ~10 dB). Start of the block
by correlation with the sent audio (genie; the narrow preamble works from 3 dB CNR,
E33). E27's five pictures, 3 seeds. A new option in `channel_t.receive(track=True)`:
the phase slope across the carriers (timing) and a common phase per symbol from the
pilots against the first 16 symbols' channel, fitted by a straight line over the block
and removed (training unchanged: off by default).

Mean PSNR (dB), tracked receiver:

| fm_rf, CNR (dB) | 0 | 2 | 4 | 6 | 8 | 10 | 15 | 30 |
|---|---|---|---|---|---|---|---|---|
| audio SNR (3 kHz) | -6.9 | -4.3 | -0.5 | 4.9 | 10.6 | 13.8 | 19.0 | 34.1 |
| V1 | 12.5 | 15.5 | 20.3 | 21.5 | 22.1 | 22.3 | 22.5 | 22.5 |
| V2 | 9.0 | 13.1 | 21.1 | 22.4 | 23.0 | 23.2 | 23.4 | 23.5 |
| V1 / V2 without tracking | 15.3 / 12.3 | 16.7 / 16.6 | 18.8 / 19.6 | 20.0 / 20.8 | 20.6 / 21.3 | 20.7 / 21.4 | 20.8 / 21.5 | 20.8 / 21.5 |

The ceilings at 40 dB white noise: V1 22.8 on air, 22.7 on narrow; V2 23.9 / 23.7. On
`fm_rf_wide` the same picture 1-2 dB of CNR earlier (V2: 20.7 at 2 dB, 22.1 at 4 dB).

At the same airtime: the neural transmission with narrow framing (PROTOCOL 12 with the
robust header and the meta frame in its kind: ~5.8 s) is T = 12.8 s. The digital narrow
modems with the best whole 640x480 WebP that fits k x T (default FEC and repair; a
failed transmission shows nothing):

| at k x T | bytes | pictures that fit (of 5) | WebP PSNR | complete from CNR (fm_rf / wide) |
|---|---|---|---|---|
| narrow-bpsk 1x / 2x / 4x | 339 / 1130 / 2825 | 0 | | |
| narrow-qpsk 1x / 2x | 791 / 2373 | 0 | | |
| narrow-qpsk 4x (51 s) | 5650 | 1 (the card) | 27.6 | 6 dB / 4 dB |
| narrow-16qam 1x / 2x | 3900 / 8424 | 1 / 3 | 25.8 / 25.7 | 8 dB |
| narrow-16qam 4x (51 s) | 18096 | 5 | 27.0 | 8 dB |

Classic SSTV through the same links (PSNR at the mode's own size; a missed picture
counted as none): Robot 36 (38 s, 320x240) 21.0 dB from 10 dB CNR, 26.6 at 30 dB; PD 120
(128 s, 640x496) 20.3 dB from 15 dB, 23.4 at 30 dB; on the wide link 2-5 dB of CNR
earlier.

Test card colour-bar edges (10-90 % width, px; the sent card 0-1): every edge 1-7 px
except those of GREEN and MAGENTA: green|magenta 8-15, green's bottom edge 17-24,
magenta's bottom 18-23 (or no clean edge at all), on air as on narrow, both networks.
The author's observation (E27) measured: the green-magenta axis, learned last, is the
weak one; the gradient under the bars is greenish / purplish there.

1. The networks need NO retraining to work on narrow through an FM radio: from 8 dB CNR
   they lose 0.2-0.4 dB against their air ceiling, at 4 dB (audio SNR -0.5 dB, many
   clicks) they still give ~20.5 dB. Below 4 dB they break, V2 harder (as E27: the
   bigger model extrapolates worse below its training range of 10-45 dB).
2. A receiver that follows the clock is required (1.5-2 dB everywhere; the core's neural
   receiver has to do what `_track` does before narrow neural modems ship).
3. At the same 12.8 s no digital narrow modem carries a 640x480 photo; narrow-16qam needs
   4x the time (51 s) and 8 dB CNR for 27 dB. SSTV needs 3x (Robot 36, a quarter of the
   pixels) to 10x (PD 120) the time and 10-15 dB CNR for the same ~20-23 dB.
4. Fine-tuning (step 2) can only gain below ~4 dB CNR and on the green / magenta edges;
   the ceiling (~23-24 dB) stays the model's (E27). Not measured: a real radio, real
   squelch at a low CNR, fading, the narrow preamble's detection jointly with the block.

**Step 2: V2 fine-tuned for the radios (V2rf = rf_h16)** (2026-12-05; ROADMAP 2 step 2).
`channel_t` kind `fm_rf` / `fm_rf_wide` (the RF link of `channel.radio_link` in torch:
TX chain, FM, complex RF noise at a CNR, IF filter, discriminator with its clicks,
de-emphasis, band-pass, a random clock error +-50 ppm; the receiver with `track=True`);
`train.py --init` (start from trained weights), `--patches` (share of crops with 2-6
rectangles of the test card's eight bar colours), kind `fm_rf_mix` (either link per
batch). From air_h16: narrow, CNR 0-30 dB, patches 0.3, 8000 steps, lr 5e-5, 46 min on
the RTX 5060. The same E35 run (5 pictures, 3 seeds, 30 ppm, tracked receiver), mean
PSNR dB:

| fm_rf, CNR (dB) | 0 | 2 | 4 | 6 | 8 | 15 | 30 |
|---|---|---|---|---|---|---|---|
| V2 | 9.0 | 13.1 | 21.1 | 22.4 | 23.0 | 23.4 | 23.5 |
| V2rf | 13.6 | 16.3 | 21.3 | 22.5 | 23.2 | 23.6 | 23.7 |
| V2 / V2rf, test card | 7.5 / 12.5 | 8.5 / 15.0 | 21.5 / 22.2 | 22.8 / 23.4 | 23.4 / 24.3 | 23.8 / 24.7 | 23.9 / 24.9 |
| fm_rf_wide V2 / V2rf | 13.5 / 16.3 | 20.7 / 20.9 | 22.1 / 22.2 | 22.9 / 23.1 | 23.4 / 23.5 | 23.5 / 23.7 | 23.5 / 23.7 |

Ceilings at 40 dB white noise: V2rf 23.7 on air (V2 23.9), but 22.1 on narrow without a
radio (V2 23.7): it learned the radio chain. Colour-bar edges (px, air / fm_rf 15 dB):
green|magenta 1 / 0 (V2 8 / 7), magenta's bottom 1 / 1 (V2 23 / no clean edge), green's
bottom 14 / 12 (V2 21 / 21); every other edge 0-2. (One odd value: white|yellow 19 px on
narrow without a radio, the case it was not trained for.) Pictures:
`out/e35/cmp_<link>_<pic>[_bars].png` (rows V1 / V2 / V2rf; air ceiling, CNR 0-15 dB).

5. Fine-tuning gave what step 1 said it could: +3-5 dB at 0-2 dB CNR (a recognisable
   picture instead of colour mush, still not a usable one on `fm_rf` below 4 dB), +1 dB
   on the test card everywhere, the green / magenta edges sharp except green's bottom
   against the gradient. Nothing lost from 4 dB up; three seeds at 0 dB agree (the
   training log's 9.6 dB card at the last step was one noise draw).
6. V2rf is a radio modem, not a better V2: worse on a clean narrow channel. It gets its
   own modem id (step 3), V2 stays the air network.

### E36 Other modulations: hierarchical, constant envelope, shaping, chirps

(2026-12-10, after the author's question "which other modulations could be useful";
`python/lab/experiments/e36_modulations.py`, results `out/e36/`: report.md, peak.csv /
peak.png; ~2 min for parts 1, 2, 4, ~25 min for part 3 on one core, the sweep ~10 min.)
Numbers before any new modem. Rates are achievable rates of bit-metric decoding (BICM,
Gray labels: our receiver's structure), from Monte Carlo with fixed seeds; a real LDPC
sits a fixed gap above them on both sides of each comparison. Self-check first: BPSK by
Monte Carlo against an independent integral within 0.002 bit at -5 / 0 / +5 dB, QPSK = 2 x
BPSK at half the energy, every QAM below Shannon.

1. **Hierarchical modulation** (a robust base and a dense enhancement in every cell)
   against time sharing (today: the robust preview, then the tiles). SNR per carrier; the
   enhancement 4- to 1024-QAM inside the base's quadrant, the power split swept; bits per
   cell for the strong receiver at the same base rate:

   | weak / strong | base 0.5: time sharing / hierarchical | base 1.0 |
   |---|---|---|
   | 3 / 15 dB | 3.09 / 3.22 (+4 %) | 1.49 / 2.69 (+80 %) |
   | 5 / 20 dB | 4.63 / 4.55 (-2 %) | 3.01 / 4.55 (+51 %) |
   | 8 / 25 dB | 6.37 / 5.86 (-8 %) | 4.91 / 5.86 (+19 %) |
   | 10 / 30 dB | 7.95 / 7.43 (-7 %) | 6.46 / 7.43 (+15 %) |

   It wins only where the base takes most of what the weak receiver can carry; a
   preview is a small share of a picture (base ~0.5 bit / cell or less), and there time
   sharing is as good or better. Not adopted (cost: a two-layer demodulator and layered
   fountain coding, for no gain in Phonon's case).
2. **Constant envelope (GMSK / CPM / MFSK) for FM radios.** `sweep.py --snr-ref peak`
   (4000 bytes, 2 trials, 30 ppm, 2 dB steps): every picture decoded from (peak-referenced
   3 kHz SNR) ideal / FM model: fsk4 -2 / +2, narrow-bpsk +2 / +6, -qpsk +6 / +10, -16qam
   +14 / +20, -64qam +20 / not reached by +24 dB. The FM model costs fsk4 4 dB as well, so
   most of it is not the envelope (emphasis noise shaping); only 16QAM pays 2 dB more and
   64QAM hits a floor (the limiter's distortion: not tried with --fm-comp). What a
   constant envelope can win is the crest of the transmitted audio (peak 99.99 % over the
   mean) minus a sine's 3 dB: bpsk 6.2 -> 3.2 dB, qpsk 5.8 -> 2.8, 16qam 7.7 -> 4.6, 64qam
   8.0 -> 5.0 dB, at most; above ~1 bit/s/Hz real CPM gives part of it back. Cheaper
   first: a lower PAPR target for narrow (DECISIONS B7 "lower targets open") and the
   64QAM floor with --fm-comp; a CPM modem only if live radio tests then still need it.
3. **Probabilistic shaping** (Maxwell-Boltzmann QAM, the best shaping per point), SNR per
   cell for the same net rate, uniform -> shaped: at LDPC 2/3: 16QAM 7.95 -> 7.52 (0.4 dB),
   64QAM 0.85, 256QAM 1.25, 1024QAM 1.64, 4096QAM 1.94 dB; at 7/8: 0.3 / 0.6 / 0.9 / 1.1 /
   1.2 dB (shaped within 0.3-0.5 dB of Shannon). Standard PAS (Boecherer) needs a code rate
   >= 1 - 2 / m: 2/3 fits up to 64QAM only. **A larger gap was found on the way**: the
   measured thresholds (B15, per carrier) sit 4-8 dB above the uniform BICM bound at 2/3
   (narrow 16QAM 12.1 vs 7.95, 64QAM 18.1 vs 12.7, 256QAM 22.1 vs 17.3, 1024QAM 28.1 vs
   21.7, 4096QAM 34.1 vs 26.1; air 64QAM-4096QAM 8-11 dB). Part of it is the 2 dB sweep
   steps, the finite LDPC (2040 bits, ~1-1.5 dB), the prefix and pilots in the per-carrier
   conversion; the rest (channel estimation, clipping noise, timing) is unexplained and
   worth more than shaping.
4. **Chirp spread spectrum (LoRa-like)** = M-ary orthogonal signalling with energy
   detection, as MFSK; an ideal rate-1/2 code, 3 kHz SNR: fsk4 (ours) -3.1 dB bound
   (measured -2), CSS SF7 in 1000 Hz: 27 bit/s from -19.6 dB, SF8: 16 bit/s from -22.2,
   in 500 Hz: SF7 14 bit/s from -22.6; a 100-character text in 29 / 51 / 59 s. A new
   niche (15+ dB below fsk4, the class of FT8 / JS8 on HF), but its preamble and header
   must work there too (ours detect from ~-4.5 dB): a modem of its own, for SSB / HF
   (an FM link does not deliver such SNRs: below ~10 dB CNR it clicks, E33).

Conclusion: none of the four is a quick win. Order of value for Phonon: (a) find the 4-8
dB between the dense modems' thresholds and the BICM bound (an implementation-loss
budget, no format change); (b) narrow's PAPR target and the 64QAM floor through FM; (c)
CSS text mode for HF, a separate design; (d) shaping after (a); hierarchical: no.

### E37 Where the OFDM modems lose against the BICM bound (a loss budget)

(2026-12-10, after E36 found the dense modems' thresholds 4-8 dB, air up to 11, above the
BICM bound; the author also asked whether the sparse modems hide the same. Tool:
`core/phonon-core/examples/loss_budget.rs` (diagnostics only, the library unchanged);
table: `python/lab/experiments/e37_budget.py`; results `out/e37/`: part_b.csv, part_a.csv,
budget.md, sweep_ppm0/30.csv. Part B ~30 s, part A ~6 min for 14 modems on all cores.)
AWGN, FER threshold 5 % of codewords (about what the 10 % repair covers), SNR per data
cell Es/N0 over the FFT body; 3 kHz SNR = Es/N0 - 10 log10(3000 n / (48000 nc)) (narrow
+1.35 dB, air -8.14). Self-checks: the BICM bound by Monte Carlo with exact LLRs gives
BPSK at rate 1/2 -2.78 dB (theory -2.82) and 16QAM at 2/3 7.93 (E36 7.95); uncoded BPSK BER
at 4 dB 0.0125 (theory 0.0125); the parts add up to E36's per-carrier thresholds exactly
(last column).

Steps, one source at a time: **code** = ideal points + noise -> the core's max-log demapper
-> the core's LDPC through `rx::fec_decode_block` (its byte layout across the block's
codewords), minus the bound; **phy** = the whole OFDM block (modulate_block, core channel,
demodulate_block, the same FEC) without clock error, minus the code's threshold; of it
**est** = the channel estimate's noise (the per-carrier channel from a noiseless run given
as `channel_prior`); **clock 30 ppm** = the same block with 30 ppm (the exact ratio given;
air in the real receiver: see below); **system** = B15's whole-system 5 % point (sync,
header, clock and frequency estimates, the Doppler pilot and dewarper, second pass) minus
the block's; **criterion** = B15's "every picture decoded" (2 dB steps, 2 trials) minus its
5 % point; **cp** = the cyclic prefix's energy, which B15's conversion counted as signal.
dB:

| modem | bound | code | phy (est) | clock 30 ppm | system | criterion | cp | total | B15 per carrier |
|---|---|---|---|---|---|---|---|---|---|
| air-bpsk | -2.8 | 1.3 | 1.3 (-1.0) | +0.3 | - | - | 1.0 | - | - |
| air-qpsk | 0.2 | 1.4 | 1.7 (-2.1) | +0.0 | - | - | 1.0 | - | - |
| air-16qam | 7.9 | 1.5 | 1.3 (0.7) | +0.2 | - | - | 1.0 | - | - |
| air-64qam | 12.7 | 1.7 | 1.7 (1.4) | +0.4 | 2.4 | 1.3 | 1.0 | 8.1 | 20.8 |
| air-256qam | 17.2 | 2.0 | 1.5 (1.3) | +1.2 | 4.5 | 0.6 | 1.0 | 9.6 | 26.8 |
| air-1024qam | 21.7 | 2.3 | 1.9 (1.6) | +5.1 | 4.4 | 1.6 | 1.0 | 11.1 | 32.8 |
| air-4096qam | 26.1 | 2.5 | 2.2 (1.6) | fails | 5.2 | -0.1 | 1.0 | 10.8 | 36.8 |
| narrow-bpsk | -2.8 | 1.3 | 0.7 (0.5) | +0.0 | - | - | 0.8 | - | - |
| narrow-qpsk | 0.2 | 1.4 | 0.7 (0.2) | -0.0 | - | - | 0.8 | - | - |
| narrow-16qam | 7.9 | 1.5 | 0.5 (0.1) | +0.0 | 0.0 | 1.3 | 0.8 | 4.2 | 12.1 |
| narrow-64qam | 12.7 | 1.7 | 0.4 (0.1) | +0.0 | 1.1 | 1.4 | 0.8 | 5.4 | 18.1 |
| narrow-256qam | 17.2 | 2.0 | 0.5 (0.5) | +0.0 | 1.9 | -0.3 | 0.8 | 4.9 | 22.1 |
| narrow-1024qam | 21.7 | 2.3 | 0.8 (0.5) | +0.0 | 1.2 | 1.4 | 0.8 | 6.5 | 28.1 |
| narrow-4096qam | 26.1 | 2.5 | 1.0 (0.2) | +0.2 | 1.9 | 1.9 | 0.8 | 8.1 | 34.1 |

(air-bpsk / -qpsk "est" is negative: at their SNR the block's timing slope is noisy and a
noiseless run's channel no longer matches it; not a real gain. The PAPR reduction ("nopapr"
in part_a.csv) changes no threshold by more than 0.4 dB: its floor, noiseless MER 17 dB for
BPSK / QPSK, 24 dB 16QAM, 28 dB 64QAM, sits far above what each needs.)

Findings:
1. **The sparse modems lose too**: narrow BPSK / QPSK 2.0-2.1 dB from the bound to the
   block's threshold (code 1.3-1.4, phy 0.7), air 2.6-3.1. Not a dense-only problem, but
   small there: no surprise hidden in them.
2. **The code costs 1.3 dB (BPSK) to 2.5 dB (4096QAM)**, and it is the code itself:
   `loss_budget b2` (out/e37/part_b_variants.csv) gives the same thresholds with exact
   LLRs (log-sum-exp, the true noise) instead of max-log, and with an ideal bit
   interleaver over the block instead of today's byte layout, within +-0.2 dB (the
   measurement's noise, 240 codewords a point), e.g. 4096QAM 2.50 / 2.49 / 2.72 / 2.69.
   So neither a demapper change nor a bit interleaver is worth doing. What is left: the
   regular column-weight-3 LDPC of 2040 bits with normalized min-sum (~1.3 dB on BPSK) and
   its mismatch with the unequal bit reliabilities of dense Gray QAM (the growth to 2.5
   dB). Remedies are format changes: an irregular code (degree profile for the modulation),
   a longer code, or multilevel coding; a good code of this length sits ~0.8-1 dB from the
   bound, so ~0.5 dB (BPSK) to ~1.5 dB (4096QAM) is within reach.
3. **The narrow PHY is good** (0.4-1.0 dB); air's channel estimate costs 1.3-1.6 dB
   (freq_smooth 0, ~6 pilot looks per carrier against narrow's ~11): a receiver-only fix.
4. **The system adds 1-2 dB on narrow dense and 2.4-5.2 dB on air dense**, at 0 ppm, and
   it is mostly the SNR's reference, not the receiver. Air's whole system is the same at 0
   and 30 ppm (sweep_ppm0/30): the dewarper takes the clock out completely, so part A's
   "clock" column does not apply to air. A 4 s air-1024qam picture (`out/e37/sys/`, the
   constellation example on simulate.py's ideal channel): the data block's true MER
   (against the points of a 60 dB reception) is Es/N0 - 5.7 dB at 34, 36, 38 and 40 dB,
   the same on every 4 kHz band (no jitter: a delay error would grow with frequency; at 60
   dB a floor of 41 -> 35 dB from 0-4 to 16-20 kHz, harmless), against part A's 1.8 dB. The
   difference is power: the data block is 3.4 dB below the transmission's mean (the
   preamble, the BPSK headers at PAPR 6 dB and the postamble are louder: rms 0.5 against
   the unclipped 1024QAM's 0.3), and the Doppler pilot takes 0.3 dB of the block. The same
   block demodulated directly (`loss_budget file`) fails at 36 dB at any start +-48
   samples: not the stream receiver. In a long transmission the data set the mean, so most
   of this is the short sweep's measuring; what is real is in 7.
5. **room has no Doppler pilot and pays for the clock**: room-1024qam whole system 32 ->
   ~35 dB from 0 to 30 ppm (sampling-frequency ICI grows with the carrier index: about
   (pi e k)^2 / 3, -32 dB at room's top carrier, -21 dB at air's; narrow -45 dB).
6. **criterion and cp (2-3 dB together) are accounting**, not losses: E36's 4-8 dB were
   partly the measuring.

7. **The PAPR targets on a peak-limited channel** (`loss_budget papr`, out/e37/
   papr_dense.csv, papr_sparse.csv; every radio and sound card is limited by its peak, so
   the noise fixed against full scale: SNR referenced to a sine of the clip level, no
   clock error). Threshold by PAPR target, dB (today's in brackets):

   | modem | today | best | gain |
   |---|---|---|---|
   | narrow-bpsk | (6) 1.6 | 4: 0.6, 3: 0.5 | 1.0-1.1 |
   | narrow-qpsk | (6) 4.6 | 4: 3.6, 3: 3.5 | 1.0-1.1 |
   | air-bpsk | (6) 11.9 | 4: 10.6, 3: 10.1 | 1.3-1.8 |
   | air-qpsk | (6) 14.8 | 4: 13.6, 3: 13.5 | 1.2-1.3 |
   | narrow-16qam | (8) 13.9 | 7: 13.5 | 0.4 |
   | narrow-64qam | (9) 19.6 | 8: 19.1 | 0.5 |
   | air-64qam | (9) 30.3 | 7-8: 29.5 | 0.8 |
   | narrow-256qam | (11) 26.5 | 9: 25.1 | 1.4 |
   | air-256qam | (11) 37.0 | 9: 35.4 | 1.6 |
   | 1024QAM, 4096QAM | (none) | none or 10 | <= 0.2 |

   The dense modems' quieter data (rms 0.3, 10.5 dB to the clip) is their right level, not
   a waste; the targets of BPSK to 256QAM are 0.4-1.8 dB too cautious. A transmitter
   policy (the receiver needs nothing), but the sent audio changes (TX_VERSION), and a
   lower target clips harder: its out-of-band emission and the FM radio model (pre-emphasis,
   limiter: E36 part 2) must be checked before any change.

8. **The chosen targets and a cleaner clip (TX-10, 2026-12-10).** A narrow waterfall
   showed broadband vertical "stripes" in transmissions: every out-of-band burst sat on a
   sample cut by the final hard clip. The 4 clip-and-filter rounds clipped at full scale,
   and the filter grew the peaks back over it, so the final clip cut 2-4 % of the samples
   at the lower targets (`loss_budget papr ... --t=`, which prints the clipped share).
   8 rounds clipping at 0.95 of full scale leave <= 0.03 %. The targets (each the best
   within 0.2 dB of item 7's optimum): BPSK / QPSK 4, 16QAM 7, 64QAM 8, 256QAM 9; room
   keeps 9 / 11 for 64 / 256QAM, ultra 256QAM 10, 1024 / 4096QAM none. Through the FM
   model (`sweep.py`, narrow modems, 4 kB, 30 ppm, peak SNR, 1 dB steps, 2 trials,
   out/e37/fm_old.csv vs fm_new.csv; every picture from, ideal / fm, dB): bpsk 2 / 6 ->
   1 / 5, qpsk 5 / 9 -> 5 / 9, 16qam (at 7) 14 / 19 -> 14 / 19, 64qam 20 / never -> 20 /
   never, 256qam 27 / never -> 26 / never (the FM floor, E36). Only narrow-16qam at 7 looks
   worse through FM: codewords lost at 18 / 19 dB 38 / 0 % -> 77 / 11 %, the same direction
   as E18 (the louder mean drives the limiter harder), so narrow 16QAM keeps 8 until a live
   A/B through a radio (HARDWARE_TESTS 4). The gains are small on these coarse steps
   (<= 1 dB); the clean spectrum is the main win. DECISIONS B7.

Order of value (designs to follow, nothing agreed): (a) lower PAPR targets (done: item 8,
TX-10); (a2)
measure with long transmissions or a data-only reference, so the sweeps stop counting the
louder preamble and headers against the data; (b) air's channel estimate (1.3-1.6 dB, receiver
only); (c) room's clock: resample by the estimated ratio before the FFT (receiver only,
~3 dB at room-1024qam with 30 ppm); (d) the code: a stronger code (format, before the freeze;
better LLRs and a bit interleaver measured: no gain); then shaping (E36).

### E38 Reed-Solomon vs LDPC on burst channels

The author's question (2026-12-10): is RS ever better than LDPC, or can it go before the
freeze? `lab/sweep.py`, equal code rates (RS(255,127) vs LDPC 1/2 for narrow-qpsk,
RS(255,169) vs 2/3 for narrow-16qam, RS(255,223) vs 7/8 for fsk4; the same airtime),
RS with erasures, depth 4, +10 % repair, 4 kB, 30 ppm, peak-referenced 3 kHz SNR -4 ... 30
dB in 2 dB steps, 2 trials (out/e38/e38_rs.csv, .png, .log; 32 min).

Every picture from, dB (RS / LDPC; "never" = not by 30 dB):

| channel | narrow-qpsk | narrow-16qam | fsk4 |
|---|---|---|---|
| ideal | 10 / 4 | 18 / 14 | 0 / -2 |
| fm_fading | 16 / 10 | never / 22 | 4 / 4 |
| fm_mobile (15 % muted) | 28 / 28 | never / never | never / never |
| hf_disturbed | never / 28 | never / never | never / never |

Where neither reaches every picture, pictures decoded summed over the 18 SNR points (RS /
LDPC): fm_mobile qpsk 6.0 / 8.5, 16qam 0 / 1.5, fsk4 0.5 / 0 (one trial at one point);
hf_disturbed qpsk 0 / 6.5; mean codewords failed lower with LDPC on every channel but
fm_mobile fsk4 (0.77 / 0.83). LDPC is 2-6 dB ahead on noise and fading and never behind
on dropouts: erasure-aware RS gains nothing the soft LDPC (with its dropout weighting, E19)
does not. Remove RS before the freeze (DECISIONS D1): a format change, design first.

### E39 Stronger LDPC codes at our length: standard codes and decoders

E37 found the code itself 1.3-2.5 dB from the BICM bound. Step 1 (measurement only, no core
change): candidates of about our length, the same decoders and channels for all.
Tool: `core/fec-lab` (its own Cargo workspace; the standard tables come from crates, not
typed by hand: ldpc-toolbox, MIT OR Apache-2.0, for 5G NR and CCSDS AR4JA; syndrome, MIT,
for IEEE 802.11n, cross-checked by its author against the standard and two other sources).
`fec-lab check`: n - rank(H) = K (+ fillers) for all 12 codes, and the Wi-Fi H accepts 20
random codewords of syndrome's own encoder.

Candidates: ours (N 2040, K 1016 / 1360 / 1784); Wi-Fi 802.11n N 1944 (rates 1/2, 2/3,
5/6: no 7/8); 5G NR with its own rate matching to exactly our K and 2040 sent bits (BG2
Z 104 and Z 144, BG1 Z 88; fillers known, first 2Z punctured, redundancy version 0);
CCSDS AR4JA K 1024 (rates 1/2, 2/3, 4/5; N 2048 / 1536 / 1280). Decoders, all stopping when
the checks hold: core50 = phonon-core's SIMD decoder (random messages through our encoder);
nms50 = the same layered normalized min-sum (0.8) for any H; bp50 / bp200 = layered exact
sum-product (ldpc-toolbox HLPhif64). The others send the all-zero codeword (linear codes,
symmetric channels and decoders); a bit the receiver knows nothing about gets an LLR of
+-1e-6 of random sign, not 0 (0 read as "bit 0" guesses it right for free: the first run
had that bias, it moved the results <= 0.03 dB). Check of the shortcut: core50 and nms50
agree on our code within 0.03 dB on every channel. Channels on BPSK: AWGN; Rayleigh per
bit with the gain known (an ideal interleaver over fading); AWGN with 10 % of the bits
erased. Result: Es/N0 at FER 1e-2 (0.25 dB grid, log-FER interpolation, 100 errors or
40 000 frames a point); gap to the BPSK capacity of that channel at the code's rate.
(out/fec_lab/full.txt, factors.txt; `fec-lab full` 25 min, `factors` 7.5 min, 16 threads.)

Gain over ours with core50, dB (Es/N0 at FER 1e-2; + = better):

| rate | channel | 5G NR nms50 | 5G NR bp50 | 5G NR bp200 | Wi-Fi nms50 | ours bp50 / bp200 |
|---|---|---|---|---|---|---|
| 1/2 | AWGN | +0.30 | +0.60 | +0.63 | +0.30 | +0.05 / +0.08 |
| 1/2 | Rayleigh | +0.34 | +0.69 | +0.76 | +0.44 | +0.07 / +0.10 |
| 1/2 | erased 10 % | +0.27 | +0.57 | +0.61 | +0.32 | +0.03 / +0.07 |
| 2/3 | AWGN | +0.33 | +0.43 | +0.46 | +0.18 | +0.02 / +0.05 |
| 2/3 | Rayleigh | +0.39 | +0.55 | +0.60 | +0.22 | +0.06 / +0.12 |
| 2/3 | erased 10 % | +0.31 | +0.42 | +0.45 | +0.17 | +0.00 / +0.05 |
| 7/8 | AWGN | +0.22 | +0.26 | +0.29 | (5/6) | +0.02 / +0.05 |
| 7/8 | Rayleigh | +0.11 | +0.22 | +0.30 | (5/6) | +0.01 / +0.09 |
| 7/8 | erased 10 % | no code reaches FER 1e-2 (0.875 of 0.9 left: no redundancy) | | | | |

Gap to capacity, AWGN, dB (nms50 / bp50): ours 1.61 / 1.57 (1/2), 1.32 / 1.31 (2/3),
1.16 / 1.14 (7/8); 5G NR 1.32 / 1.02, 1.00 / 0.90, 0.94 / 0.89; Wi-Fi 1.29 / 1.17,
1.15 / 1.08, 1.11 / 1.09 (5/6); AR4JA 1.51 / 1.22, 1.36 / 1.17, 1.26 / 1.18 (4/5).

Min-sum factor (`fec-lab factors`, 0.6-0.85, AWGN + Rayleigh): 0.8 stays the best for ours
(+-0.01); 5G NR rate 1/2 gains 0.10 dB (AWGN, 0.75) and 0.15 dB (Rayleigh, 0.70) with a
smaller factor, so 5G NR with min-sum is +0.40 / +0.49 dB at 1/2; elsewhere <= 0.04 dB.

Decode time, one core, at the threshold, us per codeword: core50 160-500 (SIMD, 8 lanes);
nms50 (plain, one codeword) ours 190-670, 5G NR 390-1200; bp50 ours 1000-2900, 5G NR
2500-5200 (bp200 +20-40 %). Exact BP costs ~10-20x our decoder.

Reading: our regular code is already decoded near its best (BP adds 0.02-0.07 dB): the
loss is the code, not the decoder. An irregular standard code gains: 5G NR is the best of
the candidates at every rate; at rates 1/2 and 2/3 with exact BP it passes the agreed bar
(>= 0.5 dB at the same length), with our min-sum it gives 0.3-0.5 dB. Irregular codes lose
more to min-sum than regular ones, so BP matters for them: the cheap way is min-sum live
and BP only for the codewords min-sum fails (a few % near the threshold), at the latest
after Stop on a weak phone. AR4JA (designed for deep space at K 1024) is no better than
ours with min-sum. The author (2026-12-10): 0.5-0.7 dB is worth taking (small gains
stack). Not measured yet: short vs long content, the phone's decode time. Next: a design
for adopting 5G NR (DECISIONS D1).

**Part 2: long codes** (`fec-lab long`, 28 min; out/fec_lab/long.txt). Is a longer codeword
worth carrying several packets in one? 5G NR at 4 of our codewords (K 4 x ours, 8160 sent
bits, BG1 Z 192 / 256 / 352) and DVB-S2 short FECFRAME (N 16200, LDPC only, no BCH; rates
4/9, 2/3, 8/9). nms50 and bp50, AWGN and Rayleigh; 100 frames for the timing. Gain in the
gap to capacity over 5G NR at 2040 with the same decoder, dB (the rates differ slightly,
so the gap is the fair number):

| rate | channel | 5G 8160 nms50 / bp50 | DVB-S2 16200 nms50 / bp50 |
|---|---|---|---|
| 1/2 (DVB 4/9) | AWGN | +0.21 / +0.37 | -0.49 / +0.13 |
| 1/2 (DVB 4/9) | Rayleigh | +0.34 / +0.58 | -0.05 / +0.41 |
| 2/3 | AWGN | +0.14 / +0.23 | +0.20 / +0.16 |
| 2/3 | Rayleigh | +0.25 / +0.41 | +0.52 / +0.48 |
| 7/8 (DVB 8/9) | AWGN | +0.33 / +0.33 | +0.25 / +0.22 |
| 7/8 (DVB 8/9) | Rayleigh | +0.64 / +0.72 | +0.77 / +0.71 |

Time per codeword, one core: 5G 8160 nms50 2.7-9.0 ms, bp50 18-44 ms; DVB-S2 nms50 4.2-14 ms,
bp50 24-73 ms (per bit 1-2x the 2040-bit codes with min-sum, the memory 4-8x per codeword).
DVB-S2 short with min-sum is poor at low rate (many degree-2 bits; designed for BP and
much longer frames). Reading: length buys 0.1-0.8 dB, the most at high rate on fading; no
case reaches the agreed > 1 dB that several packets per codeword would need (a big format
change, coarse fountain steps for small pictures: a 4 kB picture is 2 DVB-S2 codewords).
Postponed, no date (ROADMAP 4); 5G NR at our length stays the plan.

### E40 Digital modems under a mistuned SSB receiver

Question (the author 2026-12-09, after the WebSDR session of HARDWARE_TESTS run 22): does
the SNR threshold of fsk4 and narrow-\* move when an SSB receiver is tuned off? The preamble
search covers +-300 Hz; only +20 Hz (the `ssb` preset, 300-2700 Hz) had been simulated.
Channel: `sweep.py --ssb-offsets` = a 300-2300 Hz Butterworth band-pass of order 8 (SSB
crystal / DSP filters are steep) at TX and RX, the tuning offset between them. The 0 Hz
channel goes through the same filter, so the shift shows the offset alone (the filter
already cuts narrow's 2300-2600 Hz at 0 Hz). The transmitter's default codes, 10 % repair,
`--ppm 30`, SNR in 3 kHz against the average power, 4000-byte payload. Threshold = the
lowest SNR from which every point is 100 % pictures received. Commands (out/sweeps/ssb_offset/,
19 min in all): `& $py lab/sweep.py --ssb-offsets -200 -50 0 20 150 --configs
fsk4:ldpc/4+10 --snr-min -4 --snr-max 6 --trials 3 --ppm 30 --out
../out/sweeps/ssb_offset/fsk4` and the same for bpsk:ldpc12, qpsk:ldpc12, 16qam:ldpc23,
narrow-64qam:ldpc23; qpsk and 64qam again at 0.5 dB steps, 5 trials, with -100 Hz added.

| modem (code) | 0 Hz | -200 | -100 | -50 | +20 | +150 |
|---|---|---|---|---|---|---|
| fsk4 (7/8) | -2.0 | -2.0 | | -2.0 | -2.0 | -2.0 |
| narrow-bpsk (1/2) | -1.0 | -1.0 | | -1.0 | -1.0 | -1.0 |
| narrow-qpsk (1/2), fine | 2.0 | 2.5 | 2.0 | 2.0 | 2.5 | 2.0 |
| narrow-16qam (2/3) | 10 | 10 | | 10 | 10 | 10 |
| narrow-64qam (2/3), fine | 16.5 | 17.0 | 16.5 | 16.0 | 16.5 | 16.0 |

Reading: every offset of the list is received; no shift reaches 1 dB. Only -200 Hz costs
the dense modes 0.5 dB (qpsk) to 0.5-1 dB (64qam: 0/5 pictures at 16 dB against 4/5 at 0
Hz); qpsk's 2.5 at +20 Hz is one failed trial of 5 (noise). The 3-trial pass first showed
64qam at -200 Hz as +2 dB: 3 trials at 1 dB steps are too coarse for a 1 dB question.
Asymmetry not explained (hypothesis, not measured: at -200 Hz narrow's lowest carriers sit
on the filter's lower skirt, where an order-8 filter's group delay is largest; +150 Hz
only erases top carriers, which LDPC covers). Not measured: the threshold through 300-2300
against 300-2700 at 0 Hz. Run 22's failure was the SSTV receiver, not the digital modems.
No change needed.

### E41 COFDMTV (aicodix) against our radio modes

The closest rival (ROADMAP 4): COFDMTV, the picture mode of aicodix's Android apps shredpix /
assempix (0BSD): OFDM with 6.25 Hz carriers, differential QPSK / 8PSK, a systematic polar
code ~2/3, one 5380-byte frame (padded), modes 6-13 at 1600-3200 Hz, 8-24 s. Their modem is
plain C++ headers; `python/lab/cofdmtv/cofdmtv_tx.cpp` / `_rx.cpp` replace the apps' JNI
file by a main() on raw 8 kHz int16 (the app's default rate; its TX runs 4 PAPR passes
there, 1 at 48 kHz: PAPR 11.7 dB). `python/lab/bench_cofdmtv.py build` fetches the apps into
the ignored `lab/cofdmtv/` and compiles with the NDK's clang-cl (MSVC's cl rejects their
GCC vector casts) and MSVC's STL / linker; `check`: all 8 modes decode 5380 random bytes
through no channel, airtime as the README (8.3-23.4 s). The receiver gets the audio one
OFDM symbol at a time, as the app's callback does; the carrier is the app's 1500 Hz,
raised to bandwidth / 2 + 50 (mode 10: 1650) as the app does.

Run: `& $py lab/compare.py --channels fm fm_fading ssb hf_moderate acoustic --snrs -2 0 2
... 30 --trials 3 --systems ours cofdmtv --radio fsk4 narrow-bpsk narrow-qpsk narrow-16qam
narrow-64qam --acoustic air-bpsk air-qpsk room-qpsk room-16qam --out
../out/compare/cofdmtv/compare` (~30 min). The same 3432-byte WebP for all, the PEAK SNR
reference in 3 kHz, `--ppm 30`. Threshold = SNR from which 3/3 pictures arrive ("-": not
3/3 up to 30 dB):

| mode | airtime s | fm | fm_fading | ssb | hf_moderate | acoustic |
|---|---|---|---|---|---|---|
| fsk4 | 91.8 | 2 | 26 (first 4) | 0 | 10 | |
| narrow-bpsk | 60.8 | 6 | 8 | 4 | 10 | |
| narrow-qpsk | 33.4 | 8 | 10 | 8 | 16 | |
| narrow-16qam | 12.4 | 20 | 24 | 16 | 24 | |
| narrow-64qam | 9.0 | - | - | 22 | 30 | |
| COFDMTV 13 (QPSK 1600 Hz) | 23.4 | 14 | 26 | 12 | 28 | 16 |
| COFDMTV 9 (QPSK 2250) | 16.9 | 16 | 22 | 14 | 20 | 16 |
| COFDMTV 8 / 12 (QPSK 2500 / 2400) | 15.3 / 15.8 | 16 / 16 | - / 22 | 14 / 14 | 28 / 26 | 20 / - |
| COFDMTV 7 / 11 (8PSK 2500 / 2400) | 10.4 / 10.8 | 20 / 20 | 26 / - | 18 / 18 | - / - | 20 / 24 |
| COFDMTV 6 (8PSK 2700) | 9.7 | 22 | - | 20 | - | - |
| COFDMTV 10 (8PSK 3200) | 8.3 | - | - | - | - | - |
| room-qpsk / room-16qam | 18.8 / 9.2 | | | | | 14 / 22 |

Reading: (1) robustness: no COFDMTV mode works below 12 dB; narrow-qpsk is 4-6 dB below
its most robust mode (13) at 1.4x the time, narrow-bpsk / fsk4 reach 0-6 dB. (2) The fast
class (10-16 s): COFDMTV is ahead. Modes 8 / 12 (15.5 s, but only ~9.9 s for our 3432 bytes:
the frame is always 5380) take fm / ssb at 16 / 14 dB, narrow-16qam (12.4 s) at 20 / 16:
~2-4 dB at equal bytes. That is our known gap (dense QAM 4-8 dB from the BICM bound, E37);
COFDMTV is now the reference for narrow-16qam. (3) Fading and dropouts: one frame without a
code across frames: lost on fm_fading, 26-28 dB on hf_moderate; ours hold (fountain).
(4) Modes 6, 7, 10 (2700-3200 Hz) do not fit a 300-2800 Hz radio; narrow (400-2600) does.
Caveat: the peak reference charges COFDMTV's 11.7 dB PAPR (fair for a peak-limited radio;
with the average reference it would look several dB better). 8 kHz vs 48 kHz TX: the
thresholds barely moved (a first run at 48 kHz).

### E42 EasyPal (HamDRM) against our radio modes

The most used digital picture mode on HF (ROADMAP 4): EasyPal (closed, Windows; HamDRM:
DRM's OFDM with its robustness modes A / B / E, 4 / 16 / 64QAM, an MLC code with two
protection levels HI / LO, RS2 over the segments, a BSR repeat request), through
`python/lab/loopback_bench.py` (2026-12-11 / 12): EasyPal transmits once into VB-Cable
"CABLE Input", `record` keeps it as tx.wav; `play` sends it through channel.simulate (the
channels and PEAK SNR reference of E41, `--ppm 30`) into "CABLE In 16ch" in real time,
EasyPal listening to "CABLE Output"; its saved files are counted. Payload: 3432 bytes
(our test_card WebP as a .bin, `out/loopback/test_card.bin`, and two random files of the
same size, card_b / card_c), RS2 on, LeadIn 24, width 2.4 kHz. Threshold = the lowest SNR
with every file received. Airtime = the signal's length in its recording.

Lessons on the bench (they shape every number below):
1. **EasyPal silently drops a file it received less than ~3.5 min before**: sent at 30
   dB 2.0 min after a reception, no write at all (not even its partial file); 3.3 min
   after, received. So the same file must not come back sooner than ~4 min: three files
   in turn, a point (transmission + 4 s padding + gap) of ~80 s.
2. **No accumulation across transmissions**: at 20 dB on fm the same file 4 times gave
   1/4 (dropped as above), three files in turn 3/4, two of them on their first send.
3. **Its folders keep only the last copy of each file name**: `Autosave` (complete) and
   `Corrupt` (the file being assembled, rewritten every second; a "BSR" request file when
   it stays incomplete). Counting by modification time missed every earlier reception
   of the same file; `play --watch` now logs every write (events.csv) and copies each
   received file (rx/); `check --events` counts received / partial / nothing.
4. **CPU load breaks it**: a simulation on 8 of 16 threads at below-normal priority
   during the grid went with failures at 22-24 dB on fm (files assembled but
   incomplete) that pass unloaded; whether EasyPal or our real-time player lost audio is
   not known (ROADMAP: reception under CPU load). fm was rerun unloaded. (E43 saw the same
   with SSTV: every receiver broke alike while the CPU was loaded.)
5. **Check each recording's start**: card_c of B / 4QAM was recorded 0.4 s late (signal
   from the first sample, 0.44 s shorter than the other two): it arrived partial at every
   SNR up to 20 dB, so that mode counts two files.

Results, 3 trials per point (one per file), 2 dB steps; "p" = partial (assembled but not
finished); out/loopback/easypal_*/, events.csv, out/auto_2026-12-12/check_*.txt.

**B / 2.4 kHz / HI / 16QAM**, 30.0 s (EasyPal shows 33 s):

| channel | 16 | 18 | 20 | 22 | 24 | threshold |
|---|---|---|---|---|---|---|
| fm | | 0/3 (2 p) | 3/3 | 3/3 | 3/3 | 20 |
| fm_fading | 0/3 | 0/3 (2 p) | 2/3 | 3/3 | 3/3 | 22 |
| ssb | 0/3 (2 p) | 3/3 | 3/3 | 3/3 | 2/3 (1 p) | 18 |
| hf_moderate | 0/3 (2 p) | 0/3 (2 p) | 1/3 | 3/3 | 2/3 (1 p) | 22 |

**E / 2.4 kHz / HI / 4QAM** (the most robust), 53.6 s (EasyPal shows 61 s), 0-20 dB (nothing
below 10 on any channel):

| channel | 10 | 12 | 14 | 16 | 18 | 20 | threshold |
|---|---|---|---|---|---|---|---|
| fm | | | 0/3 (3 p) | 3/3 | 3/3 | 3/3 | 16 |
| fm_fading | | 0/3 (2 p) | 0/3 (2 p) | 1/3 (2 p) | 3/3 | 2/3 (1 p) | 18 |
| ssb | 0/3 (1 p) | 0/3 (2 p) | 3/3 | 3/3 | 3/3 | 2/3 (1 p) | 14 |
| hf_moderate | 0/3 (1 p) | 0/3 (2 p) | 0/3 (2 p) | 1/3 (2 p) | 1/3 (1 p) | 1/3 (2 p) | > 20 |

**B / 2.4 kHz / HI / 4QAM**, 38.4 s (EasyPal shows 45 s), two files (lesson 5), 0-20 dB
(nothing below 10):

| channel | 10 | 12 | 14 | 16 | 18 | 20 | threshold |
|---|---|---|---|---|---|---|---|
| fm | | | 0/2 (2 p) | 2/2 | 2/2 | 2/2 | 16 |
| fm_fading | | | 0/2 (1 p) | 1/2 (1 p) | 2/2 | 1/2 (1 p) | 18 |
| ssb | | 1/2 (1 p) | 2/2 | 2/2 | 2/2 | 2/2 | 14 |
| hf_moderate | 0/2 (1 p) | 0/2 (1 p) | 0/2 (1 p) | 0/2 (1 p) | 1/2 (1 p) | 2/2 | 20 |

**B / 2.4 kHz / LO / 64QAM** (the fastest), 22.4 s (EasyPal shows 26 s), 14-34 dB:

| channel | 22 | 24 | 26 | 28 | 30 | 32 | 34 | threshold |
|---|---|---|---|---|---|---|---|---|
| fm | | | | 0/3 (1 p) | 0/3 (3 p) | 3/3 | 3/3 | 32 |
| fm_fading | | | | 0/3 (1 p) | 0/3 (2 p) | 2/3 (1 p) | 3/3 | 34 |
| ssb | | 3/3 | 3/3 | 3/3 | 3/3 | 3/3 | 3/3 | <= 24 (lowest point) |
| hf_moderate | 0/3 (1 p) | 0/3 (1 p) | 1/3 (2 p) | 2/3 (1 p) | 3/3 | 2/3 (1 p) | 3/3 | 30 |

(A single miss above a full point, e.g. 2/3 at 20 dB after 3/3 at 18, is taken as chance:
3 trials per point.)

Against ours and COFDMTV (E41; the same 3432 bytes, channels, reference; threshold dB,
bit/s = 3432 x 8 / airtime). Ours are TX-11, measured before TX-12 (narrow interleaving
4 -> 8 blocks, DECISIONS D3, prompted by this comparison): in the simulator TX-12 took
hf_moderate 4 dB lower for narrow-qpsk and narrow-16qam at +9-11 % airtime.

| system | airtime s | bit/s | fm | fm_fading | ssb | hf_moderate |
|---|---|---|---|---|---|---|
| fsk4 | 91.8 | 299 | 2 | 26 (first 4) | 0 | 10 |
| narrow-bpsk | 60.8 | 452 | 6 | 8 | 4 | 10 |
| EasyPal E / HI / 4QAM | 53.6 | 512 | 16 | 18 | 14 | > 20 |
| EasyPal B / HI / 4QAM | 38.4 | 715 | 16 | 18 | 14 | 20 |
| narrow-qpsk | 33.4 | 822 | 8 | 10 | 8 | 16 |
| EasyPal B / HI / 16QAM | 30.0 | 915 | 20 | 22 | 18 | 22 |
| COFDMTV 13 (QPSK 1600 Hz) | 23.4 | 1173 | 14 | 26 | 12 | 28 |
| EasyPal B / LO / 64QAM | 22.4 | 1226 | 32 | 34 | <= 24 | 30 |
| narrow-16qam | 12.4 | 2214 | 20 | 24 | 16 | 24 |

Reading:
1. **Equal airtime**: narrow-qpsk (33.4 s) against B / HI / 16QAM (30.0 s) needs 6-12 dB
   less: 12 on fm and fm_fading, 10 on ssb, 6 on hf_moderate (DRM's home channel), and
   against the slower B / HI / 4QAM (38.4 s) still 6-8 dB less, 4 on hf_moderate.
2. **Robust end**: narrow-bpsk (60.8 s) against E / HI / 4QAM (53.6 s): 10 dB less on fm,
   fm_fading and ssb, more than 10 on hf_moderate.
3. **Fast end**: narrow-16qam carries the file 1.8x faster than B / LO / 64QAM and needs
   6-12 dB less (12 fm, 10 fm_fading, 6 hf_moderate; ssb not resolved: EasyPal was already
   3/3 at the lowest point, 24 dB). At about B / HI / 16QAM's threshold, narrow-16qam is
   2.4x faster: equal on fm, 2 dB better on ssb, 2 dB worse on fm_fading / hf_moderate.
4. **EasyPal has a floor at ~14 dB peak**: no mode received anything complete below 14 dB
   on any channel; the most robust E / 4QAM is no better than B / 4QAM (both 16 / 18 / 14),
   and both are only 2-4 dB below B / 16QAM, though their code rate and constellation should
   give far more. A floor that does not move with the code points outside it: acquisition
   (time / frequency lock) or its peak (no PAPR control, charged by the peak reference as
   COFDMTV's was). Which one is not measured; QSSTV's open HamDRM receiver would tell
   whether it is EasyPal's receiver (ROADMAP 4, postponed). E / 4QAM never got 3/3 on
   hf_moderate up to 20 dB (1/3 at 16-20): not explained.
5. **Fading**: unlike COFDMTV, EasyPal holds it (fm_fading and hf_moderate within 2-4 dB of
   fm / ssb at 16QAM): its segments and RS2 repair across the transmission, as our
   fountain does.
6. **Partial receptions** (Corrupt + BSR) start ~2 dB below each threshold: with a repeat
   (its BSR) it would come down; ours repeats too (Chase / IR-HARQ, DECISIONS D5).

Caveats: one recording per file (EasyPal's own TX, 48 kHz, no PAPR control: its peak counts
against it as COFDMTV's did); the real-time bench and EasyPal's receiver share the computer
(lesson 4); 3 trials per point (two for B / 4QAM).

**The cable drops audio.** Ours through the same bench (narrow-qpsk, TX-11, 4 channels x 6-18
dB x 3, `out/loopback/ours_qpsk`): 12 of the 84 points that decode offline with the same
noise (the bench's seed replayed without the cable) failed through the cable, and every one
of them has ~10 ms of digital silence inside the transmission; a gap before the signal does
no harm. About one gap per recording; not reproduced outside the bench (0 in 5 min recorded
to a temporary folder), cause not found. EasyPal's runs did not record the cable, so its
gaps cannot be told apart: its misses above a full point (2/3 at 20 dB on E / 4QAM, the 18-20
and 32 dB partials) look like them. So the bench is equal for both, but its absolute
thresholds are pessimistic; the table above takes ours offline (E41's sweeps), EasyPal's
through the cable. Next bench run: record the cable in every point and mark a point with a
gap inside the transmission "invalid, repeat" (ROADMAP 4). The same-noise replay also shows
the spread of 3 trials: narrow-qpsk offline with the bench's noise 10 / 10 / 8 / 12 dB
against E41's 8 / 10 / 8 / 16: +-2-4 dB per point at 3/3.

**Our weakness found by it**: a gap that DELAYS the rest of the signal (inserted silence)
of 5 ms or more in mid-transmission loses the whole narrow-qpsk picture even at 40 dB (5 ms:
about half the points; 10-30 ms: almost all; 1 ms, or any length at the start or the end:
received; silence inserted into the bench's recordings offline, 2026-12-12). A dropout that
replaces signal with silence of the same length costs nothing up to 100 ms (repair and the
fountain cover it). The stream receiver apparently does not find the block timing again
after a jump in time: ROADMAP 4, "timing-slip robustness".

**PAPR and the reference** (measured on the played WAVs with the simulator's peak
definition, 99.99 %): EasyPal 11.5-11.8 dB in all four modes; ours narrow-bpsk 5.5,
narrow-qpsk 5.2, narrow-16qam 7.6 (TX-10's clipping). After the fm channel's limiter:
EasyPal 8.7-8.9 dB with ~13 % of samples clipped, ours 5.9 / 5.8 / 6.9 with 48 / 48 / 31 %
clipped (each program at its own natural level; ours is louder after pre-emphasis). On
fm / fm_fading only the peak reference has a meaning (the radio's limit is the deviation),
and our lead there holds although our signal is clipped harder: a lower drive into an FM
radio may gain more (ROADMAP 4). On ssb and hf_moderate (a linear amplifier) the average
reference is fair; lead peak -> average: narrow-bpsk vs E / 4QAM ssb +10 -> +3.9, hf_moderate
> +10 -> > +3.9; narrow-qpsk vs B / 16QAM ssb +10 -> +3.7, hf_moderate +6 -> -0.3;
narrow-16qam vs B / LO / 64QAM ssb >= +8 -> >= +3.9, hf_moderate +6 -> +1.9 (and 1.8x
faster). So on SSB at the same average power ours is ~4 dB ahead in every pair; most of the
peak lead is TX-10's low PAPR, which is what a peak-limited radio rewards. With TX-12's
depth 8, hf_moderate's -0.3 should move ~4 dB our way (not measured on the cable).

### E43 Classic SSTV: our receiver against MMSSTV, Black Cat, RX-SSTV (loopback night)

The author's question after the WebSDR session (ROADMAP 4 "SSTV from a WebSDR"): how does
our SSTV receiver stand against the programs people use? `python/lab/loopback_bench.py`
(E41's cable bench): MMSSTV transmitted the 640x480 test card once in each of Scottie S1,
Martin M1, PD 120 and Robot 36 (`record`); `play` sent each recording through channel.py
(`--ppm 30`, the PEAK SNR reference in 3 kHz) into the virtual cable, where MMSSTV, RX-SSTV
and Black Cat SSTV listened (their saved pictures copied by `--watch`) and our receiver
heard the same audio from `rx_wav/` afterwards (tools/decode.py, a new receiver per point).
Night 2026-12-12/13: fm and ssb, 0-30 dB (9 levels) and -9 / -6 / -3 dB, 2 trials, 4 modes
= 192 points (~6 h), weakest first. Score (`loopback_bench.py sstv`): SSIM and PSNR against
the picture MMSSTV really sent (Robot 36: its own crop, `ref_r36_as_sent.png`), at the best
shift within +-16 px, the bottom 16 rows out (RX-SSTV stamps text there); a slant is NOT
aligned, so a slanted picture pays for it.

Incidents, kept out of the tables: unlocking the laptop at 23:17:50 broke one point for
every receiver (Windows reopened the audio: our recording stopped at 59.7 of 136 s, MMSSTV
"lost some sound", pictures noise from row ~220; re-measured, 8 points at ssb 6 dB, seed
4); Black Cat lost its input until restarted (5 points). RX-SSTV saves a STALE picture
(identical to an earlier one) while the screen is off or locked: 131 of its 177 files, all
but 0-9 dB; it is left out (the author: an outsider anyway).

SSIM (aligned), 2 trials, "-" = no picture; ours = the final picture before RX-25:

| ssb | -3 | 0 | 3 | 6 | 9 | 12 | 20 | 30 |
|---|---|---|---|---|---|---|---|---|
| S1 ours live / final | .13/.12 | .22/.14 | .33/.29 | .45/.42 | .51/.47 | .59/.59 | .64/.59 | .69/.61 |
| S1 Black Cat / MMSSTV | .07/.04 | .12/.05 | .19/.08 | .24/.13 | .30/.20 | .47/.30 | .61/.52 | .64/.67 |
| PD 120 ours live / final | .05/.02 | .08/.08 | .11/.11 | .17/.17 | .22/.20 | .28/.28 | .29/.29 | .44/.40 |
| PD 120 Black Cat / MMSSTV | .03/.01 | .05/.02 | .07/.04 | .12/.06 | .16/.08 | .22/.12 | .47/.32 | .65/.65 |
| R36 ours live / final | .05/.03 | .08/.07 | .14/.14 | .20/.19 | .27/.27 | .28/.26 | .36/.36 | .46/.41 |
| R36 Black Cat / MMSSTV | .03/.01 | .06/.02 | .11/.03 | .15/.04 | .24/.07 | .27/.10 | .40/.27 | .59/.38 |

fm is the same picture 3-6 dB later (M1 follows S1). Our receiver gives no picture at fm -3
and at -6 / -9 dB; Black Cat and MMSSTV save something there (SSIM .00-.02: noise). Every
point: `out/loopback/sstv_s1/sstv.csv`, `live_vs_final.csv`, `summary_clean.txt`.

Reading:

1. **Up to 12 dB ours is the best receiver in every mode**, often by 2x in SSIM (ssb S1 6 dB
   .45 vs Black Cat .24, MMSSTV .13). The author by eye at 0 dB had put Black Cat first;
   the numbers put ours ahead of it on structure.
2. **At 20-30 dB Black Cat and MMSSTV pass us** (PD 120 .44 vs .65). Not the sync: rows
   off their own straight slant by > 3 px (top 60 % of the picture, >= 12 dB) are fewest in
   ours (.16-.21 of rows vs .21-.35 Black Cat, .21-.50 MMSSTV); by eye ours is the only one
   without a slant and the sharpest. Two causes:
   (a) **grain**: in a flat area at 30 dB the luma's high-pass std is 4.7 (ours) vs 1.6
   (Black Cat) / 2.1 (MMSSTV): they smooth more (Black Cat visibly softer). A clean
   transmission gives 0.5 in ours, a simulated ssb 30 dB 4.7 with or without 30 ppm: it is
   the deliberate pixel band of `pixel_band()` / `pixel_width()` (widest from 30 dB up),
   and SSIM punishes grain on a gradient; a sweep of that curve on these recordings, judged
   by SSIM and by eye, is a ROADMAP item;
   (b) **colour**: in the YCbCr modes our (and Black Cat's) colour is pale against MMSSTV's
   signal: saturation vs the original PD 120 .82 (MMSSTV .92), Robot 36 .87 (.98); the RGB
   modes .94-.97 for all. On a clean transmission ours is exactly 0.878 = 224/255: MMSSTV
   scales the colour-difference signals differently from our full-range (JPEG) YCbCr. The
   author saw it too ("MMSSTV's colours the brightest, as the original").
3. **finish() made the picture worse**: it drew every line again, each by its own sync pulse
   (`line_times`, RX-16, for the WebSDR's wandering clock). Its "only when the clock
   wandered" test was `worst deviation >= 1 pixel`, which one false pulse in noise passes;
   the per-line walk then follows the false pulses and shifts whole bands (PD 120 ssb 30 dB
   trial 2: live rows ~95-185 off by ~60 px then back, final: most of the frame off). Rows
   off the slant, final vs live: about 2x at every SNR; final SSIM worse than live by > 0.01
   on 45 of 159 pictures (worst -0.19), better on a few.
   RX-25: finish() keeps the lines drawn live and draws only the rest, unless the per-line
   times hit at least `WANDER_GAIN` = 2 times as many pulses (within 0.5 ms) as the
   straight fit. Night: steady clock in noise 1.0-1.6; a timing that really bends 2.3-7.9
   (at 15-30 dB the straight fit hit only 14-42 of ~250 pulses: the cable path's timing is
   not straight; the redraw gained up to +0.18 SSIM there); the unit test's wandering clock
   (+-1500 ppm, 20 s) ~14. Result on all 159 pictures (`lab/sstv_live_vs_final.py --tag
   v2`): worse than live by > 0.01 on 45 -> 1 (worst -0.19 -> -0.03), equal on 144, mean
   final - live -0.016 -> +0.003 SSIM.
4. Live sync slips remain (Robot 36: 14 of 20 pictures at >= 12 dB with > 5 % rows off;
   the same order as the others): ROADMAP 4, "timing-slip robustness".
5. **Colour scale, TX-13 / RX-26**: the YCbCr modes (PD, Robot) now send and read BT.601's
   studio range (Y 16-235, Cb / Cr 16-240), as MMSSTV does; the grey modes stay full range
   (not measured). MMSSTV's clean PD 120 / Robot 36, read by us: saturation 0.82 / 0.87 ->
   1.00 / 1.00 of the original, colour bars Y = 0.993 x + 0.1, Cb / Cr = 0.99 x + 0.7. Our
   new PD 120 through the cable into MMSSTV: Y 0.994 x - 0.1, Cb / Cr 0.99 x + 0.6-0.9 (white
   253, black 0), Black Cat by eye the same. (A first play broke the bottom 60 rows in
   MMSSTV and Black Cat alike while 200 decodes loaded the CPU; again with no load: clean.)
   The night again with RX-26 (`sstv_rx24.csv` -> `sstv.csv`, finish() and colour both):
   PD 120 / Robot 36 saturation at >= 20 dB 0.84 / 0.87 -> 0.97 / 1.01; SSIM at 30 dB ssb
   PD 120 .40 -> .46, Robot 36 .41 -> .46, fm Robot 36 .31 -> .38; S1 / M1 (RGB, finish()
   only) ssb 30 dB .61 -> .71, .63 -> .68; weak PD 120 -0.01 (the stretch scales the noise
   too).

### E44 A jump of the audio in time: one block lost, or the rest of the transmission

Found on the cable bench (E42): a stretch of silence INSERTED into the audio (the rest
arrives later), as a sound card, a virtual cable or a player does when it cannot keep up,
lost the whole narrow-qpsk picture even at 40 dB, while a dropout (silence in place of the
signal) of 100 ms cost nothing. Measured 2026-12-13 (`out/timing_slip/`; narrow-qpsk test
card, current TX: depth 8, one segment of 5 blocks, 4 needed; 40 dB, the jump at 15 s):

| the audio | result |
|---|---|
| 2 or 5 ms inserted | received |
| 10 ms inserted | the block of the jump and all after it lost |
| 10 ms of samples lost (the rest earlier) | the same |
| 100 ms of silence in place of the signal | received |
| 10 ms inserted at 3 s (before the first data block) | received |

Why (reading the code): (1) the demodulator measures the timing from the phase slope
between pilots 4 carriers apart, unambiguous only within +-240 samples (+-5 ms at FFT 1920),
and the FFT window (backoff 192 into the 384-sample prefix) tolerates +-4 ms: hence the
~5 ms edge; (2) `segment.rs` moves the next block's start only by a block that decoded (half
its codewords), at most `MAX_TIMING_STEP` = 48 samples per block, so after a larger jump no
block decodes again; (3) the stream receiver re-syncs at the next segment's preamble (searched
within +-0.3 s), but at depth 8 a narrow-qpsk picture is one segment: there is no later
preamble. The whole block of the jump is lost (not a few packets) because its codewords are
interleaved over all its symbols: every codeword gets the shifted part's garbage.

Evidence from live recordings: `stream_regress trace` over the whole live corpus (76
recordings, 471 segments, 3031 blocks), looking for a segment whose blocks decode and then
all fail to its end with the SNR estimate falling >= 6 dB: one case, and there the signal
ends (the recording's level falls to -54 dB at 46.5 s). No jump in time was ever seen live
(mostly phone acoustic recordings; none through radios yet).

The fix, built on the local branch `timing-slip` (5b7ddc0, +105 lines in `segment.rs`): a
block that fails right after a good one (at most 2 failed since) with its SNR estimate 10 dB
below the good one's is demodulated again at 10 starts within +-20 ms (4 ms apart, below the
window's width; the window stays below one symbol, 48 ms); the best by SNR is decoded and
taken only if half its codewords pass their CRC, so noise never moves the timing; the
clock's points before the jump are dropped. The stream receiver waits for the 20 ms after
the block only in that case: a first version that always waited moved when the second pass
started and lost one codeword more in one simulation (room-16qam +4 dB bursts, 15 -> 16,
still complete). Checks (search on vs `PHONON_NO_SLIP=1`): a new test (10 / 15 ms inserted,
10 ms lost, 20 dB: received; fails with the search off); cargo 142, kotlin 145 / 0, pytest
127; live regress 171 / 171 identical; sim 120 / 120 identical, the same time (180 / 184 s);
`sweep.py` narrow bpsk / qpsk / 16qam (depth 8) on hf_moderate, fm_fading, fm_mobile, ssb,
10 trials, 30 ppm, peak SNR: identical at every point, the search ran once in 1040
transmissions (16qam) and changed nothing.

Decision (the author 2026-12-13): not merged. It costs nothing measurable and would save a
picture from a jump, but jumps are very unlikely with the receive / transmit buffers, none
was ever recorded, and the receiver already has many rescue layers whose interplay is hard
to foresee (the second-pass change above). ROADMAP 4: postponed; revisit if radio or phone
recordings show a jump. Next: the architecture review (ROADMAP 2) before new receiver
features.

### E45 The receiver's rescue layers, each switched off in turn

(2026-12-13, ROADMAP 2 architecture review; local branch `rx-review`: counters and a
switch per layer, `PHONON_OFF=name` (core/phonon-core/src/layers.rs), not merged; results
`out/rx_review/`.) The question: which of the receiver's extra tries earn their keep on
LIVE recordings. With every layer on, the branch is identical to main (live 171 / 171).
Each layer then switched off alone; `stream_regress` live (171 transmissions, 106
complete) and sim (240, 175 complete, 60 s x 2 seeds). Counters with everything on: how
often a layer ran / gained / codewords gained (post and late: packets).

| layer (what it does) | live ran / won / gain | sim ran / won / gain |
|---|---|---|
| clock: the clock estimate (preamble line, block timing slope) applied | 2590 blocks | 10098 |
| retry: a failed block again without the clock estimate | 98 / 12 / 489 | 1465 / 19 / 140 |
| search: clock errors +-15..105 ppm tried (pilot not locked) | 19 / 0 / 0 | 82 / 5 / 5 |
| offset: the first block at the pilots' / prefixes' frequency offset | 258 / 1 / 1 | 500 / 1 / 1 |
| prior: a block again with the earlier blocks' channel | 1674 / 125 / 504 | 4595 / 2171 / 31111 |
| chase: combined with an earlier transmission | 123 / 9 / 33 | 0 |
| second: the segment's lost blocks again (residual offset + prior) | 111 / 37 / 493 | 258 / 166 / 4957 |
| echo: the late echo subtracted, blocks again | 101 / 40 / 3430 | 251 / 101 / 368 |
| ghost: a segment decoded where its preamble was lost | 8 blocks / 0 | 132 / 131 / 3040 |
| cut: a new header ends a cut-off transmission | 7 / 7 | 0 |
| post: the post-processing (batch receiver per window) | 0 | 10 / 8 / 40 |
| late: the post-processing of a late join (postamble only) | 8 / 4 / 230 | 0 |

Each layer off (complete; lost codewords against everything on; receiver CPU):

| off | live complete | live lost | sim complete | sim notes | CPU live / sim |
|---|---|---|---|---|---|
| (none) | 106 / 171 | 15564 | 175 / 240 | first-pass fails 56146 | 1182 / 1819 s |
| echo | **100** | (one failed transmission gives no result at all) | 175 | | 969 / 995 s |
| second | **102** / 172 | +105 | **174** | +615 lost | 1142 / 1745 |
| late | **103** | = | - | | 1104 / - |
| retry | **105** | +1234 | 175 | +170 lost | 1179 / 1782 |
| cut | 106 / **168** (3 merged with a neighbour) | +342 | - | | 1151 / - |
| prior | 106 | +21 | 175 | first-pass fails 56146 -> 84905, +763 lost | 1141 / 1742 |
| chase | 106 | -133 | - | | 1172 / - |
| ghost | 106, identical | | 175 / **247** (7 split in pieces) | | 1175 / 1848 |
| offset | 106 | -10 | 175 | | 1170 / 1822 |
| search | 106, identical | | 175, 1 differs | | 1165 / 1800 |
| post | - | | 175, 8 differ, none in result | | - / 1725 |
| clock | 106 | **-520** | 175 | **-347** | 1184 / 1795 |

Results. (1) Whole pictures on live recordings come from echo, second, late, retry and
cut; prior and ghost carry the simulated fades and lost preambles; search, offset and
post are silent on this corpus but cost little and cover cases it has few of (rooms, an
unlocked pilot, a nearly complete picture): all kept (the author: no removal of cheap
layers). (2) echo is the costliest layer: 18 % of the receiver's CPU live, 45 % in the
simulations. (3) The clock estimate HURTS in part: without it live loses 520 codewords
fewer, most on one air-4096qam phone recording (`phone/live_20261129_174451`: 170 -> 627
symbols, 854 -> 397 lost, still incomplete) and four more phone recordings, in the
simulations narrow-qpsk at threshold (-67..-71 each); it helps room-16qam (+2..+16 lost
without it). Likely cause: with the pilot locked the dewarper already took the clock
out, and an estimate within LOCKED_MAX_PPM (10 ppm) from block timing is still applied;
1-2 ppm already break 4096QAM blocks; retry undoes it only once until a block decodes.
Resolved 2026-12-14 by RX-28 (below). (4) The complexity of `stream.rs` is
not in the layers (each 10-30 lines in segment.rs, independent) but in its threads and
states (second pass, closing, post-processing, analog) and in the segment placement
existing twice (live in stream.rs, batch in receiver.rs for the post-processing and the
late join). Splitting into files (post / tests) postponed by the author.

**The clock bug (2026-12-14, RX-28, DECISIONS B18).** Trace of `phone/live_20261129_174451`
(air-4096qam): pilot locked; a slope from the first 3 good blocks = -4.87 ppm (noise),
inside LOCKED_MAX_PPM, applied; every later block 0 / 64; the single retry adopted "no
estimate" only at half the codewords (it got 24 / 64) and was not tried again. Four
variants, each on both corpora against RX-27 (`live_rx27` / `sim_rx27`; lost codewords,
cases better / worse):

| variant | live lost | live + / - | sim lost | sim + / - | sim complete |
|---|---|---|---|---|---|
| RX-27 | 15578 | | 44428 | | 175 |
| A: limit 0 ppm with a locked pilot | 15054 | 8 / 1 | 43801 | 24 / 18 | 175 |
| B: limit 3 ppm | 15119 | 5 / 1 | 43873 | 5 / 4 | 176 |
| C: slope only above 3 standard errors | 15071 | 7 / 2 | 43875 | 21 / 17 | 175 |
| D: retry every failing block, adopt also at +max(4, n/8) | 15121 | 1 / 0 | 43834 | 2 / 0 | 176 |
| C + D | 15071 | 7 / 2 | | | |

D chosen: the only one with no case worse; A-C move a threshold, D removes being stuck.
Receiver time within noise (live 3604 / 3598 s summed, B / D). RX-28 = D, measured again
in main: the same numbers.

### E46 Clicks at the OFDM symbol joints, and the WOLA cross-fade (TX-14)

(2026-12-14, ROADMAP item of 2026-12-13; DECISIONS B16; `out/wola/`.) The author heard
clicks outside the band after TX-10. Measured on the modulator alone
(`phonon_core.ofdm_modulate_block`, random data, 12 blocks back to back as TxStream lays
them, ultra in baseband): band-pass in band and out of band (narrow 4-23 kHz, ultra 5-23,
room 8-23, air 21.5-23.5), power in 1 ms frames, dB re the in-band power:

| modem | out of band, mean: butted / 0.5 ms / 1 ms | 1 ms peak: butted / 0.5 ms / 1 ms | floor (median frame) |
|---|---|---|---|
| narrow-bpsk | -32.0 / -51.9 / -66.1 | -9.7 / -30.0 / -45.3 | -79 |
| narrow-16qam | -31.3 / -51.8 / -66.2 | -7.9 / -30.4 / -44.5 | -79 |
| narrow-1024qam | -31.7 / -44.3 / -45.2 | -9.1 / -16.3 / -16.2 | -79 |
| ultra-16qam | -33.3 / -56.4 / -68.8 | -10.1 / -34.6 / -48.8 | -74 |
| room-64qam | -40.7 / -61.8 / -63.7 | -13.2 / -41.7 / -53.3 | -65 |
| air-256qam | -45.9 / -64.6 / -79.8 | -21.7 / -40.2 / -56.7 | -109 |

Butted, the out-of-band power is ~45 dB over the floor and all of it at the joints. 1 ms
takes it to within ~13 dB of the floor. narrow-1024qam keeps a -16 dB peak: 1024 / 4096QAM
have no PAPR reduction, so the final hard clip at full scale clicks (not a joint; ROADMAP).
The receiver (`sweep.py`, 3432 bytes, no repair, 30 ppm, peak SNR, 6 trials, the same noise
for both): w = 0 vs 48 give identical "every picture from" SNRs on every pair measured
(narrow-16qam ideal 18 / 18; narrow-bpsk ideal 6 / 6, hf_moderate 20 / 20, fm_fading 13 / 13;
room-64qam ideal 30 / 30, acoustic 34 / 34; ultra-16qam ideal 22 / 22, acoustic 48 / 48),
mean codeword loss over each scale within +-0.3 %. The FM model gains nothing either: its
limiter does not see the clicks as a real transmitter's pre-emphasis would; a live FM test
is the only check of that.

The live regression (171 recordings, all TX-13 or older) against the receiver before
(verify of 2fc47ce): 19 differ, 17 worse, 2 better, decoded symbols in them 7557 -> 7350
(-2.7 %), complete 106 -> 105 (`phone/live_20261129_143110.wav#2`, 240 -> 214 of 214+).
Cause: the echo canceller re-modulates decoded blocks with the current transmitter, which
now cross-fades, while the recordings were butted. Probe with the receiver's re-modulation
butted (an environment switch, removed): 171 / 171 identical to before. So demodulation
itself is untouched; only the echo model depends on the transmitter's exact waveform
(`out/wola/regress_wola_vs_head.txt`, `regress_echo_butted.json`).

### E47 Echo in a room: narrow vs air live, the canceller's flaw, adaptive frequency smoothing (RX-27)

2026-12-14, from HARDWARE_TESTS run 26 (laptop speaker -> S23+, `out/hwtest/run26/`) and
simulations; the probes were small programs outside the repository on the receiver's block
dumps (`ofdm_rx::set_block_dump`). ROADMAP "narrow live below air in a room" has the
whole list; here what led to the change.

**The gap.** Same QAM, decision-directed MER of the data points: narrow 1-3 dB below air
(4096: 32-35 vs 34-36 dB), not the 8-10 dB first read from the shown SNR across different
QAMs. Not the Doppler pilot (narrow's audio is untouched; air without dewarping the same),
not drift inside a block, not the clock.

**The room.** The response from air's channel estimate (12.5 Hz carriers, 80 ms span):
arrivals at 1-3 ms (-18..-20 dB), 4-5 ms (-26), ~10 ms (-25..-30). A simulation with them
(narrow-4096qam, 45 dB, 5 ppm) loses 70 / 88 codewords, first-look MER 42.4 -> 32.3 dB:
the live result.

**The late-echo canceller (E26) does nothing on narrow.** With a perfect reference (the
transmitter's own block bytes and places) and no late echo at all it injects -28.3 dB; with
the echo it takes -21.5 only to -28.5 dB. Its H1 response is cut to a hard 350-2625 Hz mask,
so the main tap rings (sinc tail -21 dB past the 3 ms cut) and the cut subtracts the ringing
as echo. Air is spared (wide band, cut at 17 ms). A RISIC-style correction (every symbol
made cyclic with the full response, so the ringing cancels; Kim & Stueber 1998): carrier
error -25.4 -> -45.5 dB with the true response, -30.5 with the H1 estimate. Not in the
receiver yet (ROADMAP).

**Frequency smoothing.** Even with clean windows the receiver stayed at ~31 dB: narrow and
ultra average the channel estimate over +-2 carriers, and an echo turns the phase from
carrier to carrier (2.5 ms: 0.39 rad on 25 Hz carriers). Early arrivals alone (inside the
guard) cost 5.6 dB. First-look MER, narrow-4096qam:

| channel | smoothing 2 (RX-26) | 0 | adaptive (RX-27) |
|---|---|---|---|
| no echo, 45 dB | 42.4 | 41.0 | 42.4 |
| arrivals 1.5 / 2.5 ms only | 36.8 | 41.0 | 40.7 |
| run 26-like | 32.3 (70 / 88 lost) | 35.0 (42) | 35.0 (42) |
| 1.5 ms -18, 5 / 10 ms -20 dB | 29.3 (nothing) | 34.2 | 34.2 |

RX-27 picks the smoothing per block (`ofdm_rx::choose_freq_smooth`): 0, 1 or 2 carriers,
whichever gives the smallest expected error = bias + noise, both measured on the block's
pilots (bias: each carrier's block mean against the mean of its +-f neighbours, less the
noise that difference holds; noise: the pilots' scatter over the looks in the estimate's
box). A flat channel keeps 2. AWGN, 30 ppm, 6 seeds, 1 dB steps: narrow-bpsk / -qpsk /
-16qam / -256qam and ultra-qpsk, every point identical to RX-26 (complete pictures and lost
codewords). Live run 26: 400-600 Hz +0.5..+2.3 dB MER, the middle unchanged (smoothing 0
cost it 0.5-1 dB), narrow-1024qam 1 -> 0 lost; narrow-4096qam still fails (another limit,
lead: speaker distortion at the lows, a volume test pending).

**The volume test (HARDWARE_TESTS run 27): not distortion, the room.** narrow-1024 / -4096qam
at 0 / -6 / -12 dB: MER the same within 1 dB in the middle and at 400 Hz. The phone ~10 cm
from the speaker: narrow-1024qam ~29.5 -> 37-40 dB in the middle, 24-26 -> 30 at 400 Hz.
The remaining gap is linear (echo), the lows included: (b)-(d) of the ROADMAP item have a
live target of ~7 dB.

### E48 Hybrid digital-analog picture (HDA): how it is already done

2026-12-14, a study of prior art before any work (the author's rule for the analog ideas,
ROADMAP "Analog ideas" 4: HDA is the main analog direction). Sources: the papers' own
text where it could be read (SoftCast MobiCom 2011, Layered SoftCast ICIP 2014,
SparseCast 2018), abstracts otherwise (SK-Cast, Mittal-Phamdo).

| system | digital part | analog part | sharing | result |
|---|---|---|---|---|
| SoftCast (MIT) | metadata only: chunk means, variances, bitmap; BPSK + conv. 1/2 + RS, 0.014 bit/pixel | DCT coefficients, g ~ lambda^(-1/4), Hadamard across packets, pairs -> I/Q of OFDM carriers, LLSE | 802.11's own preamble, pilots, phase tracking untouched | +5.5 dB PSNR average over receivers at 5-25 dB; ~10x the packet loss tolerated |
| Layered SoftCast / Hybridcast (Song et al.) | base: picture downscaled by 2^s, H.264, BPSK + 1/2 | residual (original - upscaled base), DCT, SoftCast scaling | bandwidth split: the base's bits displace residual coefficients (4 per bit); base rate chosen by the sender from the expected distortion at a design SNR | clearly above SoftCast at 4-20 dB; the base assumed always received |
| SparseCast (Tung, Gunduz) | metadata (~17 kbit) | sparse DCT coefficients by compressed sensing, AMP receiver | separate | +3.5 dB over SoftCast; Lena at 5 dB: 31.05 vs SoftCast 27.98 vs JPEG + BPSK 1/2 25.0; on USRP hardware the PSNR / SNR slope ~1/2 instead of 1 (phase noise, free oscillators) |
| SK-Cast (Liang et al.) | HEVC base, strongly protected | residual through Shannon-Kotelnikov mappings | allocation optimised between branches | above other HDA schemes (abstract only, no numbers read) |
| Mittal-Phamdo (theory) | quantised source | quantisation error | | optimal distortion at the design SNR, milder threshold than digital |

FPV links (OpenHD, wifibroadcast, HDZero) are not hybrid: digital with FEC, their
softness comes from one-way broadcast without acknowledgement and showing what arrived.

**For Phonon.** (1) The agreed HDA (an LDPC-protected WebP base + a SoftCast residual) is
the known Layered SoftCast form; ours is the audio channel and the modem. (2) The weak
point: SoftCast works near one channel value per pixel; we have far fewer (narrow, 10 s,
640x480: ~0.05), where SoftCast alone only drops coefficients. HDA fits because the base
compresses the structure; the analog part gets only what is left. (3) The known risks are
ours already (E4, air-analog): the PAPR clip sets a ceiling, a residual phase / offset goes
straight into the picture, the metadata must arrive whole. (4) FM with a limiter is bad
for analog (E4): air / room first, narrow later. (5) E4's DCT prototype (lambda^(-1/4),
LLSE) is the analog part to start from.

**Test plan (open).** Step 1, ideal: base = WebP of a downscaled picture at low quality,
counted as received above its modem's threshold (as Layered SoftCast); residual = DCT with
SoftCast scaling, AWGN on the coefficients; sweep base size / quality x SNR 0-40 dB; at
EQUAL AIRTIME against the digital ladder (the best WebP that fits on each modem) and the
current air-analog. Step 2 only if step 1 wins: the residual through the real air OFDM and
channel (PAPR clip, 30 ppm, residual offset, room), plus jscc (E27). Success: >= 2-3 dB
over the best digital rung across >= 10 dB of SNR above the base's threshold, no worse below.

### E49 Codec 3 (AV1 strips): which rows are exact after a hole; what strips and 4:4:4 cost

2026-12-14, for DECISIONS E9 (codec 3, PROTOCOL 10.1). Five photos 640x480 (the same set
for every measurement), ravif quality 60, speed 6, one tile per strip, PC.

**Exact rows after a hole** (`core/phonon-core/examples/av1_margin.rs`). A strip with a
random hole (start anywhere past its first 8 bytes, 1..120 bytes long) decoded twice by the
patched dav1d (E8: rows before an error kept), the hole filled with 00 and with FF; compared
with the whole strip decoded. 3551 holes (5 pictures x 4 / 8 strips x 60 holes per strip,
those where the two decodes differ at all):

| rule for the exact rows | wrong (a row claimed that is not exact) | exact rows given up per hole |
|---|---|---|
| agree - 8 | 38 (by up to 56 rows) | (not counted: rejected) |
| agree - 64 | 0 | 9.7 |
| floor64(agree) - 8 (**adopted**) | 0 | 5.8 |

Why "agree - 8" fails: dav1d stops at the error before it filters (deblocking, CDEF, loop
restoration) the superblock row it was decoding, so the whole 64-row superblock row can
agree between the two fillers (the damage is past it) and still differ from the final
picture; the filters then also reach 8 rows into the row above. A first filler of 0x5A in
every 4th byte (to make the two decodes part sooner) changed nothing: the gap is the
filtering, not the fillers.

dav1d single-threaded does NOT notice most damage (it decodes garbage rows on without an
error); the keep-partial patch matters for the 10-45 % of holes it does notice (E8). The
two-filler comparison is what finds the damage in both cases.

**Byte cost** (PSNR of each form against the whole picture as one still, at equal bytes):

| form | PSNR change |
|---|---|
| 4 strips (120 rows) | -0.06 dB |
| 8 strips of 60 rows / of 64 rows (superblock aligned) | -0.5 / -0.24 dB |
| 16 strips | -0.7 dB |
| 2 x 2 blocks | -0.13 dB |
| 4:2:0 instead of 4:4:4 | -0.2..-0.6 dB on photos, -16 dB on the test card (colour edges) |

Strips are taken as 8 x ceil(h / 8N) rows (PROTOCOL 10.1); 8 strips of a 480-row picture
are then 64 rows, the aligned case.

**Decode time** (PC, one thread): 5-6 ms for a 640x480 photo of 12 kB, 21 ms for 30 kB.

**Against WebP** (`core/phonon-core/examples/av1_curve.rs`: AV1 at qualities 10..95, whole
and 4 strips; WebP by python's Pillow = libwebp, default method, qualities 5..100, as the
apps send it). For every AV1 point with PSNR 28..42 dB, the WebP bytes at the same PSNR
(interpolated on WebP's curve in log bytes); ratio AV1 / WebP:

| picture | whole | 4 strips |
|---|---|---|
| 0 | 0.67 (0.58..0.69) | 0.69 |
| 1 | 0.62 (0.41..0.64) | 0.63 |
| 2 | 0.56 (0.35..0.61) | 0.58 |
| 3 | 0.84 (0.70..0.87) | 0.87 |
| 4 (one point in range) | 0.23 | 0.24 |
| all, median | **0.65** | **0.67** |

So the same picture at the same PSNR takes about 2/3 of WebP's bytes, i.e. ~1.5x faster on
any modem (the modems themselves unchanged). Part of it is the colour: WebP is 4:2:0, ours
4:4:4, and PSNR is measured on RGB.

**Strip count in the simulator** (`core/phonon-core/examples/av1_strips.rs`, ~15 min on
16 threads; output kept in `out/av1/strips.txt`, not in git). The 5 photos as 1 / 4 / 8
strips at EQUAL bytes (4 and 8 strips: quality searched to at most the bytes of 1 strip at
quality 60), each through the same channel (paired seeds): narrow-16qam and air-16qam, SNR
at the modem's need -1 / 0 / +1 dB, clean / bursts / fades, 30 ppm, 3 seeds; the batch
receiver; PSNR of the picture shown (rows not exact mid-grey) against the original. 270
channels per strip count.

Without loss (PSNR at equal bytes): 4 strips -0.05..-0.34 dB, 8 strips -0.28..-0.46 dB on
the four photos of 13-30 kB; the small one (7.6 kB) -1.8 / -2.9 dB (in part the quality
search, 3 % under the bytes; in part the per-strip cost weighs more in few bytes).

| | 1 strip | 4 strips | 8 strips |
|---|---|---|---|
| mean PSNR shown, all 270 | 24.16 dB | 24.08 dB | 24.04 dB |
| complete | 152 | 152 | 151 |
| rows shown | 58 % | 61 % | 64 % |
| narrow fades -1 / 0 / +1: rows shown | 42 / 58 / 63 % | 62 / 76 / 72 % | 73 / 82 / 83 % |
| narrow fades -1 / 0 / +1: PSNR | 19.9 / 22.0 / 25.5 | 22.6 / 23.2 / 25.7 | 24.2 / 22.4 / 27.6 |
| air clean 0 / bursts +1: PSNR | 25.8 / 23.9 | 28.2 / 25.3 | 26.0 / 24.0 |

Reading: the mean PSNR is the same within noise (15 transmissions per cell; a complete
picture or nothing dominates it); strips show more of an incomplete picture (rows +3 / +6 %
overall, up to +31 % under narrow fades near the threshold, where a whole picture shows
nothing after its first hole) and cost 0.1-0.5 dB when it arrives whole (much more on very
small pictures). Default for the apps: the author's choice in stage 1 item 3 (strips stay a
setting: whole / 4 / 8).

### E50 AV1 encoder speed: rav1e's assembly and threads

2026-12-14, for DECISIONS E10. `core/phonon-core/examples/av1_speed.rs`: ravif quality 60,
speed 6, median of 3 runs, PC (Ryzen 7 250, 16 threads); strips on all cores as the apps
call it (one rav1e thread per strip). The stream hash shows whether the bits changed.

| Full HD 1920x1080 | no asm | asm | asm + threading | bytes |
|---|---|---|---|---|
| 1 strip (whole) | 3104 ms | 1241 ms | 1232 ms | 29658, same bits |
| 4 strips | 1226 ms | 479 ms | 465 ms | 30810, same bits |
| 8 strips | 667 ms | 263 ms | 266 ms | 32160, same bits |
| AVIF (encode_avif) | 3058 ms | 1230 ms | 271 ms | 32594, same bits |

640x480 test card, the same order: whole 635 / 332 / 332 ms, 4 strips 448 / 136 / 141 ms,
8 strips 169 / 60 / 61 ms, AVIF 639 / 237 / 104 ms; the bits unchanged throughout.

So `asm` is 2.5x on everything; `threading` helps only what lets rav1e use threads
(encode_avif, 4.5x, still the same bits: no tiles made there). Letting the strips use rav1e's
threads too (`with_num_threads(None)`, tried and reverted): whole Full HD 284 ms, 4 strips
185 ms, but 32356 / 33897 bytes, +9 / +10 % and a different stream (tiles); 4 strips
already get 465 ms for nothing, so this is rejected.

The phone (S23+, aarch64 asm) is not measured yet: the libraries build with cargo-ndk for
both ABIs; the time comes with the next APK.

### E51 Picture codecs under lost symbols at equal bytes (ROADMAP E37)

2026-12-14, codec stage 2 ("a robust codec"). `python/lab/codec_loss.py` (with the core
example `av1_lab` for AV1, so AV1 is shown by the core's own Assembler; imagecodecs in the
lab venv only). The question: what does each codec show when the fountain code does NOT
complete (cut short, or symbols lost and no repair heard)? Every codec gets the bytes of AV1
in 4 strips at quality 60 (the apps' default), is cut into symbols of 156 B (narrow-16qam /
air-16qam), and loses the same symbols; PSNR of the picture shown (unknown = mid-grey, as
the apps show it) against the original, mean over 5 photos and 10 seeds.

Codecs and what their receiver keeps:
- av1-4 / av1-1: codec 3 today, each strip up to its first hole (E49).
- av1-pre: a quarter-size AV1 thumbnail (PRE_SHARE of the bytes) first, then the picture
  in 4 strips with the rest; exact rows of the picture, the thumbnail scaled up elsewhere
  once complete.
- jpeg-rst: baseline JPEG 4:2:0, a restart marker every 4 MCUs (SSDV's idea): intervals
  whose bytes all arrived decode, damaged ones are grey (optimistic: assumes the interval's
  index is known; the header must arrive).
- j2k: JPEG 2000 (OpenJPEG), 5 quality layers, LRCP; the packets before the first hole
  (lengths from PLT) decoded as a prefix: the whole picture, coarser. OpenJPEG refuses a
  prefix cut inside a packet, so the cut is at a packet boundary (a receiver knows where
  its hole is).
- jxl: JPEG XL (libjxl), whole or nothing (the decoder used cannot show a prefix).

640x480, preview 5 % (dB):

| scenario | av1-4 | av1-1 | av1-pre | jpeg-rst | j2k | jxl |
|---|---|---|---|---|---|---|
| whole | 35.29 | 35.50 | 34.90 | 28.40 | 30.25 | 30.20 |
| cut to 10 % | 9.90 | 9.74 | 23.39 | 10.29 | 23.02 | 9.71 |
| cut to 30 % | 10.92 | 10.65 | 23.93 | 11.28 | 25.70 | 9.71 |
| cut to 50 % | 11.88 | 11.19 | 24.83 | 12.43 | 27.23 | 9.71 |
| cut to 70 % | 12.85 | 12.48 | 25.95 | 14.30 | 28.10 | 9.71 |
| cut to 90 % | 14.57 | 13.82 | 28.23 | 17.70 | 29.22 | 9.71 |
| loss 1 % | 21.96 | 19.73 | 29.78 | 24.41 | 26.47 | 15.82 |
| loss 5 % | 11.23 | 10.12 | 19.81 | 17.54 | 19.90 | 9.71 |
| loss 10 % | 10.33 | 9.93 | 16.67 | 13.86 | 16.83 | 9.71 |
| loss 20 % | 9.84 | 9.74 | 12.64 | 11.34 | 13.39 | 9.71 |
| bursts 10 % (mean 4 symbols) | 14.97 | 13.78 | 23.08 | 19.20 | 22.51 | 11.92 |

The preview's share (av1-pre, 640x480): 10 % costs 1.1 dB whole and is worse when cut to
10 % (16.5 dB: the thumbnail is not complete yet); 15 % costs 1.4 dB and shows nothing at
10 %; 5 % is the best of the three everywhere but at cut 30-90 %, where 10 / 15 % gain
~1 dB.

Smaller pictures (the same photos scaled down, preview 5 %): 320x240 (3.8-8.9 kB, an 80x60
thumbnail of 190-440 B): whole 33.68 -> 33.31, cut to 10 % 9.86 -> 22.21, loss 5 % 15.02 ->
23.35; 160x120 (1.9-2.7 kB, 40x30 thumbnail of 110-140 B): whole 32.14 -> 31.65, cut to
10 % 9.92 -> 20.21, loss 5 % 21.88 -> 26.57. The same share works down to 160x120.

Reading: without completion today's AV1 shows nearly nothing (a strip stops at its first
hole; ~10 dB is a grey frame). JPEG 2000 is the most graceful (any prefix is the whole
picture) but 5 dB worse when the picture arrives whole and another C library in the core.
AV1 with a 5 % thumbnail first is as good as JPEG 2000 under losses (within 1 dB; 1-3 dB
behind only when cut to 30-90 %) and 4.6 dB better whole, for 0.4 dB against plain AV1:
structure (a small picture first) instead of another codec. JPEG with restart markers is
behind both everywhere; JPEG XL is no better than JPEG 2000 whole and shows no prefix here.

**The thumbnail as its own object with repair** (av1-pre-r: the thumbnail padded to Kt
symbols, then ceil(Kt * repair) repair symbols, then the picture; the thumbnail counts as
received when any Kt of its symbols arrived; still equal bytes in all), 640x480:

| thumbnail, repair | whole | cut 10 % | cut 50 % | loss 5 % | loss 10 % | loss 20 % | bursts |
|---|---|---|---|---|---|---|---|
| 5 %, none (av1-pre, in the stream) | 34.90 | 23.39 | 24.83 | 19.81 | 16.67 | 12.64 | 23.08 |
| 2.5 %, 100 % | 34.52 | 22.19 | 23.78 | 23.59 | 22.75 | 22.06 | 24.77 |
| 5 %, 50 % | 34.27 | 23.35 | 24.60 | 24.82 | 24.00 | 21.02 | 24.84 |
| 5 %, 100 % | 34.12 | 23.35 | 24.59 | 24.86 | 23.90 | 22.85 | 25.62 |

Its own repair keeps the thumbnail through random losses (loss 20 %: 12.6 -> 22-23 dB) for
0.4-0.8 dB more when whole; the smaller thumbnail with 100 % repair (5 % of the bytes in
all) costs 0.77 dB against plain AV1 whole and is within ~1 dB of the best everywhere.

### E52 Black-and-white documents as JBIG2 (DECISIONS E12)

2026-12-16. Question: how much shorter is a document (text, scheme, map) as 1 bit per pixel,
and what does a receiver still see when packets are lost? Tools: `python/lab/bilevel_pictures.py`
(pictures and thresholds), `core/bilevel-lab` (`size`, `loss`, `rule`); results in
`out/bilevel/`. Coder: `jbig2.rs` (generic region, template 0). AV1 = libaom through Pillow,
grey 4:0:0, one picture without strips, speed 8: NOT our rav1e, so the ratios are a guide.

Synthetic pictures, bytes:

| picture | G4 | WebP lossless | AV1 q30 | JBIG2, 1 strip | 8 strips |
|---|---|---|---|---|---|
| text A4, 1240x1754 | 48646 | 39282 | 130948 | 23066 | 26767 |
| scheme 1024x768 | 4798 | 2516 | 8976 | 1533 | 2304 |
| map 1024x768 | 18680 | 22390 | 26310 | 6663 | 7852 |

(Typical prediction, TPGDON, changed the size by -5 to +1 %: not used. The tables from here on
were measured with it, so a scheme's sizes are a little low.)

Seven photographs from Wikimedia Commons (titles and licences: `out/bilevel/photos/sources.txt`),
at most 1600 pixels a side, the local threshold (Bradley: 15 % darker than the mean around),
8 strips; "median" = 3 x 3 before the threshold:

| photo | whole frame: AV1 q30 | JBIG2 | cropped to the sheet: AV1 q30 | JBIG2 | JBIG2, median |
|---|---|---|---|---|---|
| handwriting | 30345 | 14892 | (fills the frame) | 14892 | 10588 |
| poster | 61186 | 32035 | (fills the frame) | 32035 | 22427 |
| drawn map, 1944 | 47163 | 32091 | (fills the frame) | 32091 | 18000 |
| printed notice | 39542 | 35234 | 31745 | 24168 | 14755 |
| receipt on a table | 21514 | 37271 | 17028 | 11458 | 8738 |
| note on a door | 86847 | 139745 | 5860 | 4461 | 2230 |
| map with grey areas | 12311 | 18595 | | | |

- The background decides: the grain of a table or a door costs more than the text. Crop first.
- The median saves 24-50 % more, but breaks lines one pixel wide (a dotted line, a grid): a switch.
- Areas of grey do not survive 1 bit (the last row): such a picture stays AV1.
- One threshold for the whole picture (Otsu) turns the dark side of an unevenly lit page black.
- AV1 at JBIG2's bytes (q10) smears small text that JBIG2 keeps (`out/bilevel/legible.png`).

**Which rows are exact after a hole**: the decoder counts the bytes it has looked at; a row that
ended before the hole is exact. 320 cuts of 16 pictures: 0 wrong. The two-filler rule of E49 was
also never wrong here and shows 0-2 rows more: one decode is enough.

**Rows shown with lost packets** (120-byte symbols, no repair, 400 runs):

| picture | strips | 1 % lost | 2 % | 5 % | 10 % | 20 % |
|---|---|---|---|---|---|---|
| text A4, 1.9-2.4 hundred packets | 1 | 44 % | 26 % | 13 % | 8 % | 5 % |
| | 4 | 76 % | 60 % | 33 % | 18 % | 9 % |
| | 8 | 85 % | 73 % | 49 % | 28 % | 13 % |
| | 15 | 90 % | 82 % | 62 % | 42 % | 23 % |
| map | 1 | 71 % | 55 % | 30 % | 16 % | 6 % |
| | 8 | 95 % | 90 % | 77 % | 59 % | 35 % |

8 strips cost 3-19 % against one on the photographs, 15 strips up to 8 % more: 8 is the default. Time on the
PC: encode + decode of an A4 page under 20 ms.

Not measured: real channels; our rav1e at the same legibility; the phone's speed.

### E53 "Looks like a document": when the apps offer codec 4 (DECISIONS E12)

2026-12-16. `bilevel_picture::looks_like_document`: square cells (24 pixels at 1280); a cell's
paper = its 80th percentile of brightness. `flat` = the share of pixels within 6 % of their
cell's paper; `print` = the share of cells with 2-45 % of ink (darker than 75 % of the paper) on
paper that fills 45 % of the cell. Offered when flat + print >= 1.05, the median colour
(max - min of R, G, B) <= 40, and black and white is at least 1.5x smaller than the AV1 picture.

The threshold was chosen on 400 DIV2K photos (the photos nearest to documents reached 0.94) and
checked on all 900, AV1 quality 50 with the preview:

| size limit | ordinary photos offered | documents offered, with the ratio |
|---|---|---|
| 1280x720 | 3 of 900: stairs, a bridge's cables, and one real document (a papyrus plate) | handwriting 3.7, hand-drawn poster 3.7, map 2.7, synthetic map / scheme / text 2.1 / 2.6 / 2.5 |
| 640x480 | 2: the stairs, the papyrus | 3.1, 3.1, 2.5; 2.1 / 2.9 / 2.2 |
| 320x240 | 0 | 2.4, 2.7, 2.2; 1.7 / 2.5 / none (text too small to read) |

Not offered: the notice, the receipt, the note on a door and the photographed map, all with a
table or a street around the page. Cropped to the page they were not measured here. A missed
offer costs one tap by hand, a wrong one is only a line on the preview.

### E54 Short messages: the steady tone and the airtime (DECISIONS C4, D3, PROTOCOL 6.2)

2026-12-16. The author: fsk4 sends a long carrier between the header and a picture's data, and
short texts take too long. Simulated; 35 bytes ("Привіт" as a text message), one source packet.

**The tone** was the zeros that fill a packet: fsk4 had no scrambler, 00 = 1000 Hz. 2.8 s in the
preview of a 320x240 AV1 picture, 11.1 of the 22.9 s of the message. With the OFDM scrambler the
longest steady tone in the first 40 s is 0.1 s (a segment's preamble).

**The airtime**, s: default depth -> a block as deep as its packets (2) -> and the fast postamble:
fsk4 22.9 -> 14.7 -> 12.4, narrow-bpsk 18.5 -> 9.6 -> 7.2, narrow-qpsk 12.5 -> 8.1 -> 5.7.

**The price.** Messages received, % of 24, 30 ppm, peak SNR, heard from the start:

| modem, channel | version | 0 dB | 3 | 6 | 9 | 12 |
|---|---|---|---|---|---|---|
| fsk4, ssb | all | 100 | 100 | 100 | 100 | 100 |
| fsk4, fm_fading | 4 copies / 2 / 2 + fast postamble | 4 / 12 / 0 | 100 / 92 / 75 | 100 | 100 | 100 |
| fsk4, hf_moderate | the same | 0 | 12 / 21 / 8 | 75 / 58 / 38 | 100 / 88 / 96 | 100 |
| narrow-bpsk, fm_fading | 8 / 2 / 2 + fast | 0 | 0 | 100 / 96 / 96 | 100 | 100 |
| narrow-bpsk, hf_moderate | the same | 0 | 0 / 8 / 4 | 58 / 58 / 54 | 100 / 96 / 92 | 100 |
| narrow-qpsk, fm_fading | the same | 0 | 0 | 0 | 100 / 79 / 88 | 100 |
| narrow-qpsk, hf_moderate | the same | 0 | 0 / 4 / 4 | 4 / 25 / 25 | 62 / 50 / 46 | 100 / 92 / 92 |

With the first 1.2 s cut off (only the postamble is left), robust -> fast postamble, 2 copies:

| modem | channel | 0 dB | 3 | 6 | 9 | 12 | 15 |
|---|---|---|---|---|---|---|---|
| fsk4 | ssb | 100 -> 0 | 100 -> 0 | 100 -> 4 | 100 -> 96 | 100 | 100 |
| fsk4 | fm_fading | 12 -> 0 | 92 -> 0 | 96 -> 0 | 100 -> 4 | 100 -> 88 | 100 -> 96 |
| fsk4 | hf_moderate | 0 | 17 -> 0 | 58 -> 0 | 92 -> 42 | 100 -> 71 | 100 -> 83 |
| narrow-bpsk | ssb | 0 | 96 -> 0 | 100 -> 0 | 100 | 100 | 100 |
| narrow-bpsk | fm_fading | 0 | 0 | 92 -> 0 | 96 -> 21 | 96 | 96 |
| narrow-qpsk | ssb | 0 | 0 | 96 -> 0 | 100 | 100 | 100 |
| narrow-qpsk | fm_fading | 0 | 0 | 0 | 79 -> 17 | 100 -> 83 | 100 |

So the fast postamble costs a message heard from its start little (24 trials: +-10 % is chance),
but it no longer saves one whose start was lost near the threshold, most of all on fsk4.
Not tested live.

### E55 The audio before the first header heard, and a header-less preamble's frequency (RX-33, DECISIONS C11)

2026-12-17. The author, after a live ultrasonic test (laptop -> phone through several rooms,
ultra-bpsk, the disturbances made on purpose by the author: moving, covering; ten
recordings, out/hwtest/run28, in the corpus as `out/live/phone/ultra_rooms_*`): the receiver
often catches the data while it missed the preamble and the header, but once a later
preamble and header are heard it does not take that data from its buffer.

**Cause 1: nothing read the audio before the first header heard.** A transmission joined
at a segment header with first_block > 0 was decoded from there on; the audio before it
(the band keeps ~60 s) was read only by the post-processing at the end, and that runs only
when <= 10 % of the symbols are missing (POST_MAX_MISSING): a missed segment is 20-70 %, so
it was declined exactly when it was needed. Three recordings: 27, 15 and 31 of 71 packets
missing at "done", post-processing declined each time, the picture completed only by the
repeat (the memory of unfinished pictures).
**Change**: the look back. When the first header heard has first_block > 0, the audio from
as many segments back as the header says (at most what the band kept) to the end of that
header is decoded at once by the batch receiver (it places a segment whose preamble or
header was lost by its neighbours) on the `phonon-post` thread, into a fresh state; its
packets join the transmission's (RxState::merge_from) when it ends, at the latest when the
transmission ends. ~1 s of CPU on the PC per 70 s of ultra-bpsk, once per transmission.

**Cause 2: a header-less preamble's own frequency estimate.** Read with the look back,
the segment of 00:23:58 at 121.6 s decoded as noise (block SNR -16 dB, its neighbours -4
and +3): its preamble (score 0.45, header not decoded) gave -20.8 Hz, the headers +0.4 Hz.
With the headers' offset five of its six blocks decoded at +3.5 dB. The live receiver had
the same rule (a segment after a header-less preamble used that preamble's estimate).
**Change**: such a segment starts with the offset of the nearest preamble of the part whose
header decoded (live: the last one); the preamble's own estimate is tried on the first
block too when it is >= 1 Hz away and the first try did not decode the block whole; the
offset decoding more codewords is kept (the header's on a tie). Taking the header's offset
alone would lose when the offset really moved (Doppler of a moving phone: ~28 Hz at
0.5 m/s at 19 kHz; a radio drifting; an SSB operator retuning) or when the header failed
for another reason (a burst on the header only): the author chose both, the better wins.

**Results** (packets of 71 at "done" of the first reception, the later ones = the repeat):

| recording | before | look back | + frequency |
|---|---|---|---|
| 00:16:54 (second "done") | 44 | 52 | 52 |
| 00:20:21 | 56 | 60 | 60 |
| 00:23:58 | 40 | 40 | 63 |
| 00:23:58 repeat | complete by the post-processing (88) | | complete live (87) |

The segments still lost are weak indeed (block SNR -4 ... -18 dB; ultra-bpsk decoded from
about -3 dB in these recordings). `stream_regress` live, corpus + the ten new recordings:
185 transmissions, 177 the same, 8 different, none worse, complete 112 = 112 (the first
receptions above stay incomplete: 8, 11 and 19 missing; the 10 % rule still declines the
post-processing at 8 of 71); the three old `181206` transmissions +1 symbol each. sim 240 /
240 identical, 176 = 176 complete: the simulations lose whole preambles (fades), never a
header alone, so neither change is reached there. stream.rs test
`the_segments_before_the_first_header_heard_are_decoded` (air-16qam, the first preamble
zeroed): complete with the look back, 528 of 984 symbols without it.

### E56 fsk4 with LDPC 1/2 instead of 7/8 (TX-19, DECISIONS D1)

2026-12-17. The author asked what fsk4 is for, if (as E54 found for its fast postamble) it
is not more robust than the rest. E42's comparison (fsk4 91.8 s: fm_fading 26 dB) was from
before TX-12 / TX-18. `sweep.py`, a 4000-byte payload, peak SNR, 30 ppm, defaults otherwise;
the SNR from which 9-10 of 10 transmissions decode (step 1 dB; the HF rows 5 trials, step
2 dB; out/sweeps/fsk4_*_2026-12-17.*):

| channel | fsk4 7/8 (108 s) | fsk4 1/2 (179 s) | narrow-bpsk 1/2 (67 s) |
|---|---|---|---|
| fm | 2 | 0 | 5 |
| fm_fading | ~4-6 | 0 | 6 |
| ssb | -1 | -3 | 4 |
| hf_good (0.5 ms) | | 4 | 12 |
| hf_moderate (1 ms) | 10 | 1 | ~9-10 |
| hf_poor (2 ms) | | 4 | 10 |
| hf_disturbed (4 ms) | | never (raw BER 25 %) | 12 |

Reading: with 7/8 fsk4 was no better than narrow-bpsk on fading and HF and 1.6x slower; the
code, not the modulation, held it back. With 1/2 it needs 5-9 dB less than narrow-bpsk at
2.7x the airtime, of which the airtime alone explains ~4.3 dB: 1-5 dB more per unit of
energy, the most on HF. It now works on hf_poor too (E6: never, with 7/8): the strong code
takes the ~4 % raw errors of its 4 ms symbols under a 2 ms echo; on hf_disturbed it still
fails (narrow-bpsk's 8 ms prefix wins). E42's fm_fading 26 dB is gone (6 dB with 7/8): most
likely the unscrambled steady tone TX-18 removed (E54).
**fm_fading's floor**: fsk4 1/2 at 14-24 dB, 20 trials each: raw BER stays 1.5-2 %, and 1 of
20 fails at 16 and at 18 dB (all pass at 14, 20, 22, 24): deep fades beyond the 10 % repair,
not a fault of the modem (fsk4 7/8 shows the same); a repeat or more repair covers it.
**Change**: fsk4's default FEC 7/8 -> 1/2 (transmitter policy; the header carries the FEC).
Short messages are unchanged: a 35-byte text is 12.4 s either way (the block is only as deep
as its packets, D3); a 4 kB picture 108 -> 179 s. `tx_check hash`: 320 / 332 identical, the
12 fsk4 cases changed. The apps' modem text no longer says "NOT for HF": works on FM, SSB and
HF from ~0-4 dB, not on disturbed HF.

### E57 Header vs data after TX-19; weak preambles (RX-34, DECISIONS C12); header codes

2026-12-17. After TX-19 (fsk4 LDPC 1/2) is the header still not the bottleneck (E9)? And
how much shorter could a soft-decoded header be (ROADMAP 6)? Scripts and results in
`out/e9/` (not in git): `e9_rerun.py` (E9 with the core: preambles found / headers read /
transmissions decoded, ~80 s transmissions, 6 per point, 30 ppm), `pre_threshold.py`,
`corpus_low_score.py` + `corpus_gates.py`, `header_codes.py`.

**1. E9 again (RX-33)**, SNR (dB) from which >= 90 % succeed:

| scenario | preamble | header | data | postamble header |
|---|---|---|---|---|
| awgn fsk4 | -2 | -2 | **-4** | 6 |
| fm fsk4 (peak) | 1 | 1 | 1 | never |
| fm_fading fsk4 (peak) | 1 | 1 | **-1** | 13 |
| fm narrow-bpsk (peak) | 2 | 2 | 6 | 12 |
| ssb narrow-qpsk | -6 | -6 | 2 | 6 |
| ssb narrow-16qam (fast header) | -6 | 2 | 10 | 4 |
| hf_moderate / hf_poor narrow-bpsk | 0 / 0 | 0 / 0 | 6 / 6 | 9 / never |
| room9 room-bpsk / room11 air-16qam (air header) | 0 / 5 | 0 / 5 | 18 / 32 | 0 / 5 |

fsk4's data now decodes below its header, and in every point a found preamble's header was
read: the preamble (receiver: score >= 0.3) was the limit, not the header. The postamble's
header is always the fast kind (PROTOCOL 3.5): 8-15 dB worse than the segment headers on
the robust-header modems, never read on fm fsk4 and hf_poor (RX-33's late join and a future
"guessing" lean on it).

**2. Weak preambles.** `sync::find_all_preambles` at a lower coarse threshold, fsk4, 4
transmissions x 3 preambles per point: found from awgn -8 (0.15) instead of -4 (0.3), fm
-4/-5 instead of 0, fm_fading -4 instead of 0. Found that weak they are accurate: start
+-60 samples (1.3 ms; a robust header symbol is 16 ms), offset +-2 Hz, blip clear in 27 of
29. No false finding in 1 h of white noise nor in the fsk4 data down to 0.15 (0.12: 1-2 per
transmission at high SNR, 0.1: tens). **But the live corpus** (166 recordings, 7.45 h):
646 findings from 0.15 to 0.3 apart from any real preamble (87 / h; one 814 s recording 387:
speech / music), 95 % with an unclear blip and offsets spread over +-300 Hz; 34 with a clear
blip (4.6 / h).
**Change (RX-34)**: the search goes down to 0.15; a preamble below 0.3 counts only with a
clear blip AND a header that decodes (RS + CRC; or one naming a newer version), in both
receivers; else it is as if not found (no event, no header-less segment start, no RX-33
offset). A strong one (>= 0.3) behaves as before. Cost: one header read per weak finding
(~5 / h on the corpus). E9 with RX-34:

| scenario | header RX-33 -> RX-34 | data RX-33 -> RX-34 |
|---|---|---|
| awgn fsk4 | -2 -> -6 | -4 -> -4 |
| fm fsk4 (peak) | 1 -> -3 | 1 -> **-1** |
| fm_fading fsk4 (peak) | 1 -> -3 | -1 -> -1 |
| fm narrow-bpsk (peak) | 2 -> -4 | 6 -> 6 |
| fm_fading narrow-bpsk (peak) | 6 -> 0 | 6 -> 6 |
| ssb narrow-qpsk | -6 -> -10 | 2 -> 2 |
| hf_moderate / hf_poor narrow-bpsk | 0 / 0 -> -3 / 0 | 6 / 6 -> 6 / 6 |

The header is again stronger than the data everywhere (fsk4 +2 dB). `stream_regress`: live
185 / 185 and sim 240 / 240 the same.

**3. Header codes** (`header_codes.py`): the robust header's 4-FSK exactly as PROTOCOL 5.2,
known timing and offset, 300 headers per point, SNR where the frame error rate is <= 10 %:

| code (K = 152 bits incl. CRC-16 for the soft codes) | air | ideal | fm | fm_fading | ssb | hf_moderate |
|---|---|---|---|---|---|---|
| RS(40,24) hard (today) | 2.56 s | -8.4 | -7.6 | -4.1 | -6.7 | 0.8 |
| RS(40,24), ideal erasures | 2.56 s | -8.8 | -7.9 | -4.9 | -7.0 | -0.6 |
| RS(35,19) hard / erasures (repacked 19 bytes) | 2.24 s | -8.7 / -9.0 | -7.8 / -8.2 | -4.6 / -5.1 | -6.9 / -7.3 | 0.7 / -1.5 |
| LTE tail-biting conv. K=7, 280 bits | 2.24 s | -9.4 | -8.6 | -4.8 | -7.7 | -2.3 |
| CA-polar L=8, 280 bits (N 256 + repetition) | 2.24 s | -10.9 | -10.6 | -7.2 | -9.6 | -5.3 |
| CA-polar, 240 bits (shortened) | 1.92 s | -10.5 | -9.9 | -6.4 | -8.9 | -4.3 |
| CA-polar, 200 bits (shortened) | 1.60 s | -9.6 | -8.9 | -4.9 | -8.0 | -2.0 |

The polar code wins everywhere (the convolutional code was punctured naively, so its
shorter lengths are not shown); at 200 bits it is 37 % shorter than today's header and
still as strong (fm_fading's 1 % point worse: a 150 ms dropout is a larger share of a
shorter header). Bhattacharyya construction, not 5G's table (a real change would use
5G's sequence and rate matching). Postponed to the format change (ROADMAP 6).

### E58 How far is each modem's data from theory? (theory fixed; room / air: RX-35)

2026-12-17, after RX-34. Scripts and results in `out/e9/` (not in git): `data_gap.py` (+
`data_gap_30ppm_radio.txt`, `_other.txt`), `raw_ber_check.py`, `ofdm_block_loss.py`,
`ofdm_knobs.py`. The knob `PHONON_LAB_OFDM` (ofdm_rx.rs, laboratory only, uncommitted at the
time of writing) overrides the receiver's timing_per_symbol / time_smooth / freq_smooth.

**1. Whole chain** (ideal channel, 30 ppm, default FEC): the SNR where <= 10 % of the LDPC
codewords fail against the BICM capacity of the modulation at the code rate, at the
modem's own energy per coded bit (CP and pilots charged):

| modems | gap (dB) |
|---|---|
| fsk4 | 1.1 (the 2040-bit code itself) |
| narrow-bpsk / qpsk / 16qam / 64qam | 4.2 / 4.7 / 4.4 / 5.1 |
| ultra-bpsk / qpsk / 16qam | 5.0 / 5.0 / 5.2 |
| room-bpsk / qpsk / 16qam | 6.1 / 6.1 / 6.3 |
| air-bpsk / qpsk / 16qam / 64qam | 5.9 / 5.9 / 5.6 / 6.8 |

**2. Where it goes.** Raw (hard) BER against `measure.theory_ber`: fsk4 equal (+-0.05 dB);
narrow OFDM 1.7-2.4 dB worse, the same at 0 and 30 ppm. The SNR reference (the whole
transmission's mean power, louder FSK headers) explains 0.3 dB (air 0.8, with the Doppler
pilot). One block (`ofdm_block_loss.py`, `ofdm_knobs.py`), PAPR off, raw-BER loss in dB:

| modem, SNR | profile | no per-symbol timing | + t +-24, f +-2 | whole-block averaging |
|---|---|---|---|---|
| narrow-bpsk -2 | 1.12 | 1.12 | 0.93 | 0.91 |
| ultra-bpsk -2 | 1.83 | 1.83 | 1.56 | 1.51 |
| room-bpsk 0 / 3 | 4.87 / 2.56 | 2.81 / 2.31 | 1.95 / 1.94 | 1.88 / 1.90 |
| room-qpsk 3 | 3.16 | 2.79 | 2.05 | 1.95 |
| air-bpsk 5 / 8 | 9.40 / 3.12 | 2.55 / 1.69 | 1.14 / 1.04 | 1.00 / 0.98 |
| air-qpsk 8 / 11 | 2.93 / 2.22 | 2.43 / 2.01 | 1.21 / 1.15 | 1.02 / 0.94 |

The floor left with whole-block averaging, 0.8 / 1.0 / 1.5 / 1.9 dB for narrow / air /
ultra / room, is exactly the cyclic prefix's share (17 / 20 / 29 / 36 %): **theory_ber's
Eb/N0 uses the whole symbol (FFT + CP) although the CP's energy is thrown away**, so the
theory was optimistic by the CP share, and `test_ofdm_ber_within_1_5_db_of_theory`'s 1.5 dB
tolerance hid it. Corrected: narrow and ultra's block receiver loses 0.1-0.4 dB (near
ideal); room and air lose ~3 dB (room) and up to ~8 dB (air) at their threshold, mostly in
`timing_per_symbol` (its slope noise times the carrier index: air has ~1600 carriers) and
in freq_smooth = 0; with both changed ~0.1-0.2 dB. Those settings were chosen for motion
and room echoes, so the cure is adaptive (as choose_freq_smooth already is), checked on the
motion models, room IRs and the live corpus. PAPR clipping costs ~0.5 dB on average-power
channels (a deliberate trade for peak-limited radios).
**Unexplained**: narrow-bpsk's 4.2 dB = ~1.1 code (as fsk4) + ~1.0 raw (receiver 0.3, PAPR
0.5, ...) + 0.3 SNR reference + **~1.5-2 dB** left, apparently in the soft bits (the LLR
weights: per-carrier noise, per-symbol noise); the LDPC decoder is normalized min-sum, so
the LLRs' overall scale does not matter, their relative weights do.
**Proposed rules for new modems** (to agree): (1) the block's raw BER on the ideal channel
within 0.5 dB of the (correct) theory at the modem's threshold SNR, not only high; (2) every
receiver estimate (timing, frequency, channel, noise) checked at the threshold SNR and on
the motion / echo models; (3) a "distance to the limit" table per modem (theory -> raw BER
-> codeword) kept current.

**After the fix** (theory_ber on the FFT part, PAPR off, one block, seeds 1-3, raw-BER loss
in dB against theory): narrow-bpsk 0 / -2 dB: 0.08-0.17 / 0.29-0.39; narrow-qpsk 4:
0.25-0.39; narrow-16qam 12: 0.28-0.49; ultra-bpsk -2: 0.39-0.49; ultra-qpsk 2: 0.22-0.49;
room-bpsk 3 / 0: 0.62-0.82 / 2.27-3.08; air-bpsk 8 / 5: 1.27-3.69 / 5.59-9.95; air-qpsk 11:
0.95-1.05. `test_ofdm_ber_within_0_5_db_of_theory` checks narrow at its threshold, room /
air as known gaps (`xfail(strict=True)`); ultra sits at the 0.5 dB edge and is not in it.

**Follow-up: the stream's blocks (RX-35).** The blocks above were 4080 bytes (room ~105,
air ~28 symbols); the stream sends depth x 255 bytes: narrow 2040 (248 symbols), ultra /
room 1020 (room 27), air 6-24 codewords (11 symbols at min_block_symbols 8). On air's 11
symbols the per-symbol timing (+-12 symbols) is the block's own slope: `stream_regress`
with `tps=0` live 185 / 185 the same by decoding (6 analog pictures differ in a hash),
sim 240 / 240 the same. So E58's "3-8 dB in the per-symbol timing" was the long test block;
the real loss was the fixed `freq_smooth` 0 (from before B17's choice). Raw-BER loss vs
theory on the stream's blocks, ideal channel, PAPR off, 40 seeds (`out/e9/
short_block_loss.py`, `stream_block_loss.txt`):

| modem, SNR | freq_smooth 0 | chosen (<= 2) | + one slope per block |
|---|---|---|---|
| room-bpsk 0 / 3 | 2.30 / 0.74 | 0.88 / 0.19 | 0.15 / 0.05 |
| room-qpsk 3 | 1.33 | 0.26 | 0.22 |
| air-bpsk 5 / 8 | 2.62 / 1.35 | 0.32 / 0.13 | the same |
| air-qpsk 8 / 11 | 1.76 / 1.28 | 0.31 / 0.24 | the same |
| air-16qam 16 / 19 | 1.24 / 1.15 | 0.26 / 0.24 | the same |

Echoes and motion, one long block (`room_air_adapt.py`, SNR at raw BER 10 % / 3 %): the
choice gains 0.2-1.6 dB on static echoes and a waving reflector, 0 on the measured rooms
run1 / run6 / 50 cm (it picks 0 there), never worse. A phone in a hand cannot be judged on
one block (no frequency tracking there: BER ~45 % with every setting): the stream's runs
decide, live 99 air transmissions from the phone 112 = 112 complete, 7 better, 2 a little
worse (12 -> 31 and 79 -> 81 lost codewords, both complete), one recording's two copies
split differently (the picture received both ways); sim 176 -> 181 complete, 70 fewer
codewords lost, none worse. Room's per-symbol timing (27 symbols) gains 0.14 dB at its
threshold, 0.7 dB below it; kept, as it was chosen for motion and no live room-bpsk / -qpsk
with motion exists: the simulation campaign (ROADMAP) judges it with motion through the
stream. `test_ofdm_ber_within_0_5_db_of_theory` now uses the stream's block sizes at the
threshold (raw BER ~3-10 %), room / air included, no known gaps; ultra (~0.45 dB) is not in
it. The lab knob PHONON_LAB_OFDM is removed.

### E59 A LoRa-like chirp text mode? (stage 1: the modulation and the code, genie sync)

2026-12-17, ROADMAP 4 ("a chirp (LoRa-like) text mode for SSB / HF"), the author: a reference
LoRa first, then changes measured against it. `python/lab/experiments/e59_chirp.py` (results
in `out/e59/`, not in git), `e59_fsk4_ref.py`; the core's ldpc12 through a new binding
`phonon_core.ldpc_decode` (experiments only).

**Setup.** One packet = 127 bytes (one ldpc12 codeword's message). Band B = 2000 Hz at
500-2500 Hz, M = 2^SF symbols of T = M / B. Three variants with the same alphabet: **lora**
= a reference LoRa PHY (whitening, Hamming 4/8 = rate 1/2, the diagonal interleaver, Gray
symbols, hard argmax and a hard Hamming decoder, as a LoRa chip; implicit header, no LDRO);
**css** = the same chirps with soft LLRs into ldpc12; **mfsk** = M tones on the FFT bins with
the same LDPC. Every receiver gets the channel's delay (cross-correlation with what was
sent) and frequency offset (genie sync): the modulation and the code alone. 20 packets a
point, the SNR (3 kHz, average = peak for these constant-envelope signals) from which >= 90 %
arrive, 1 dB steps. fsk4 measured the same way (the core's data block and decoder, one
codeword, 249 bit/s).

**Theory check** (CLAUDE.md 6): symbol error rate on AWGN against noncoherent orthogonal
M-ary signalling: tones on theory (SF6 -8 dB 0.0067 / 0.0089, SF8 -13 0.0033 / 0.0043);
chirps ~0.2 dB behind (0.0123 / 0.0089: the low-pass cuts some of the wrap's transient; a
LoRa receiver has the same). Two measurement errors were found by it on the way: decimating
straight to the chip rate cut the band edges by up to 6 dB (now 2x the chip rate), and a
running-sum phase put the chirps a quarter bin off (now closed form).

**Thresholds** (dB; "never" = not up to +25 dB above the AWGN value):

| SF | bit/s | airtime | channel | lora | css | mfsk |
|---|---|---|---|---|---|---|
| 6 | 94 | 11 s | ideal / fm / ssb | -8 / -5 / -7 | -11 / -10 / -11 | -11 / -8 / -11 |
| 6 | | | hf good / moderate / poor / disturbed | never x4 | -2 / never / never / never | -5 / -8 / -7 / -7 |
| 7 | 55 | 19 s | ideal / fm / ssb | -10.5 / -8.5 / -9.5 | -13.5 / -12.5 / -13.5 | -13.5 / -10.5 / -13.5 |
| 7 | | | hf g / m / p / d | never x4 | -1.5 / never x3 | -10.5 / -9.5 / -10.5 / -9.5 |
| 8 | 31 | 33 s | ideal / fm / ssb | -13 / -12 / -13 | -16 / -15 / -16 | -16 / -13 / -16 |
| 8 | | | hf g / m / p / d | never x4 | -10 / never x3 | -13 / -13 / -13 / -12 |
| 9 | 18 | 58 s | ideal / fm / ssb | -15.5 / -14.5 / -15.5 | -18.5 / -17.5 / -18.5 | -18.5 / -15.5 / -18.5 |
| 9 | | | hf g / m / p / d | never x4 | -11.5 / never x3 | -15.5 / -15.5 / -14.5 / -14.5 |
| 10 | 10 | 104 s | ideal / fm / ssb | -19 / -17 / -18 | -21 / -20 / -21 | -21 / -17 / -22 |
| 10 | | | hf g / m / p / d | never x4 | -15 / never x3 | -18 / -18 / -18 / -17 |

At fsk4's rate (M-FSK SF4 = 16-FSK, 250 bit/s; SF5 156 bit/s):

| channel | fsk4 (249 bit/s) | 16-FSK (250) | 32-FSK (156) |
|---|---|---|---|
| ideal / fm / ssb | -4 / -4 / -4 | -6 / -3 / -6 | -8.5 / -5.5 / -8.5 |
| hf good / moderate / poor / disturbed | 4 / 2 / 8 / never | 0 / -2 / -1 / 2 | -2.5 / -4.5 / -4.5 / -4.5 |

**Reading.**
1. **Chirps lose on HF, whatever the code.** At audio rates a chip is 0.5 ms, as long as HF's
   path differences (0.5-4 ms): the second path lands 1-8 bins away as a second symbol of
   equal strength. A LoRa radio's chips are 8 us at 125 kHz, far shorter than its paths:
   the design does not carry over to a 2 kHz audio band. A RAKE-like receiver (adding the
   paths' bins) could at best reach M-FSK, which needs none. On AWGN / SSB chirps and tones
   are equal (theory); through the FM model chirps are 1-3 dB better (the emphasis tilts the
   band: a tone at the top sits in the tilt, a chirp averages it), the one place they win.
2. **The reference LoRa's hard decisions cost 2-4 dB** against soft LDPC on the same chirps
   (each SF step ~2.5 dB as expected). LoRa's choices fit a tiny MCU, not a phone.
3. **M-FSK + LDPC is the candidate**: a family from 250 to 10 bit/s, -6 to -21 dB on AWGN,
   working on every HF model including hf_disturbed (fsk4: never); the wide band's tones
   fade independently, the interleaved LDPC sees diversity. At fsk4's own rate 16-FSK is
   2 dB better on AWGN, 4-9 dB on HF, 1 dB worse through FM.
4. **Not measured here** (stage 2): sync, a preamble and a header working at -10 ... -21 dB
   (today's robust header ~-6 dB: it would be the limit), the clock (30 ppm drifts a tone
   symbol by 0.6 % over 100 s: harmless for tones, ~3 chips for SF10 chirps), real noise
   estimates under fading (here per packet), the tones' spectral splatter (no shaping), the
   ultrasonic variant, and the sound. Caveat: fsk4 was measured with its own real
   demodulator, the M-FSK with ideal timing and noise level: a part of the 2 dB on AWGN may
   be that.

### E60 M-FSK family, stage 2a: real sync at the data's threshold

2026-12-17, after E59 (genie sync). Design agreed with the author the same day: the
preamble made of the mode's own symbols, the header inside the codeword (H2: the segment's
first codeword carries the header fields; the preamble's pattern and symbol length name the
mode, ldpc12 and depth 1 are fixed, so the block length is known without a header), Costas
arrays also inside the block, GFSK checked. `python/lab/experiments/e60_mfsk_sync.py`
(modes theory / run / noise / corpus / scores / spectrum; results in `out/e60/`, not in git).

**Frame** (one block = one ldpc12 codeword, N = ceil(2040 / SF) symbols): `A | data | B |
data | A | data | B | data`, A = FT8's Costas array (3,1,4,0,6,5,2) of 7 symbols, B its
time reverse, each in the mode's tones spread over the band (tone (c + 0.5) M / 7).
Overhead 28 symbols a block: SF4 5 %, SF8 10 %. The arrays' energy grows with SF like the
data's: at the data threshold a symbol has Es/N0 ~ 8-11 dB for every SF.

**Receiver.** Coarse: |STFT|^2 at T/4 hops and half-bin steps, every cell divided by a
noise reference (below), score = mean of the 28 Costas cells (noise alone: 1), offsets
+-300 Hz, the 8 best frames at least a symbol apart. Fine: every array refined alone (time
T/32, frequency 1/32 bin), time and frequency as energy-weighted lines over the frame,
slopes clamped to 200 ppm and 3 Hz/min. The candidates are demodulated best first until
one decodes (the codeword's check confirms; a wrong one costs one LDPC decode). LLRs as
E59, with the signal and noise levels either per block or local (noise: median of the
symbol's M bins over ~2 s; signal: strongest bin over ~0.25 s): equal within 1 dB.

**Impairments**: clock 30 ppm on all channels; SSB / HF a uniform +-200 Hz offset and a
1 Hz/min drift of random sign. 20 blocks a point, 1 dB steps; genie = E59's receiver on the
same signal.

**Theory check**: rectangular tones' SER on AWGN on theory (SF4 -4 dB 0.035 / 0.038, SF6
-9 0.029 / 0.033, SF8 -14 0.017 / 0.022). Sync at the ideal threshold on ssb: found 20 / 20
for every SF, timing error median 0.01-0.04 symbol, offset 0.01-0.04 bin.

**Thresholds** (dB; genie -> real sync, 4 arrays):

| SF (bit/s) | ideal / ssb / fm | hf good / moderate / poor / disturbed |
|---|---|---|
| 4 (250) | -6 / -6 / -3 -> same | 0 / -1 / -1 / 1 -> 0 / -2 / -1 / 0 |
| 6 (94) | -11 / -11 / -8 -> same | -5 / -8 / -8 / -7 -> -5 / -8 / -8 / -8 |
| 8 (31) | -16 / -15 / -13 -> -16 / -16 / -12 | -12 / -13 / -11 / -13 -> -12 / -13 / -13 / -13 |
| 10 (10) | -21 / -21 / -18 -> same | -17 / -18 / -17 / -17 -> -18 / -18 / -18 / -16 |

**Reading.**
1. **Real sync costs nothing** (within the 1 dB grid) with 4 arrays a block. With 2
   arrays (A at the start, B in the middle) HF lost 2-4 dB (SF4 hf_poor -1 -> 3, hf_disturbed
   0 -> 5; SF6 hf_moderate -8 -> -6): both arrays of a 4 s block can sit in fades.
2. **The data mimics the sync** on fading channels: a few strong data symbols in the
   Costas places outscore a faded preamble (SF6 hf_moderate: 3-4 blocks in 10 with one
   candidate). 8 candidates fixed it; the true frame was always among them.
3. **Detector threshold 3.5** (score: mean cell over noise). Noise alone (1 h white noise
   per SF): maximum 1.9-2.1, 0 crossings / h from 2.5. The true frame at the data
   threshold (`scores`, 40 blocks a point): minimum 3.6 (SF4 ideal), 3.8-5.6 elsewhere;
   threshold 5 would lose 60 % of SF4's blocks. Live corpus (166 recordings, 7.45 h of
   speech, music, our own transmissions) at 3.5: SF4 111, SF6 69, SF8 22, SF10 3 false starts
   per hour (one LDPC decode each, no false data; today's preamble has 87 weak findings / h
   on the same corpus, RX-34).
4. **The noise reference matters on real audio.** Dividing each frame by its own median
   was perfect on white noise and useless live: every block of the corpus fired (scores up
   to 2e5: digital silence and steady tones make the median ~0). The reference is now the
   largest of the frame's median, each bin's median over ~2 s (a steady tone lifts its own
   bin; an M-FSK tone sits in a bin one symbol in M) and a floor 30 dB under the recording's
   typical frame; each cell is capped at 20 (13 dB). The thresholds above did not move.
5. **GFSK (FT8's BT = 2) does not carry over to large M**: smoothing a jump of ~M / 3 bins
   sweeps through the other tones. SER on AWGN at the same SNR: SF8 0.02 -> 0.20, SF10 0.01
   -> 0.28 (BT = 1 worse). Rectangular tones already have -39 dB outside +-100 Hz at SF8;
   only SF4 (8 ms symbols: -25 dB at +-100 Hz, -34 at +-400) gains (BT = 2: -29 / -49 dB) at
   ~0.3 dB.
6. **Not measured here**: the live corpus of M-FSK itself (no recording yet), the
   ultrasonic variant, the receiver's CPU cost in Rust, a mode's sound, FM's 1 dB against
   fsk4 (emphasis tilt per tone?). Next (stage 2b): the family as experimental modems
   (ids 200-254) in the core, fsk4 kept (the author 2026-12-17), compared live through the
   FM radios before any decision on fsk4.

### E61 ggwave against our modems: short and long texts on the same channels

2026-12-18/19 (the author's plan of 2026-12-18, run overnight without the author; ROADMAP
G6). ggwave 0.4.3 (MIT, a test tool only, `pip install ggwave`) against fsk4 / fsk16 /
fsk64 / fsk256, narrow-bpsk, room-bpsk and ultra-bpsk, each sending the same text of 10 B
and 140 B (random letters and digits: our text is compressed before sending, a repeated
text would favour us). `python/lab/bench_ggwave.py` (results in `out/ggwave/`, not in git):
every system through the same simulated channel with 30 ppm, the SNR in 3 kHz where 90 % of
the texts arrive exactly (coarse 3 dB pass x 4 trials, fine 1 dB pass x 20, two seeds for
ggwave: 212-504 trials a system), average and peak reference. ggwave scaled to our fsk4's
peak; its receiver listens to all protocols (its default). Channel `ultrasonic_wide` =
`ultrasonic` with a 14.5 kHz lower edge (the model's 16.5 kHz would cut ggwave's 15 kHz).

**ggwave in numbers** (its source): 1024-sample frames (46.875 Hz bins), every byte two
nibbles, each nibble one of 16 tones. Audible / ultrasound: 6 tones at once (3 bytes a step)
at 1875-6100 Hz / 15-19.2 kHz, Normal / Fast / Fastest = 9 / 6 / 3 frames a step; DT: 2
tones at 1125-2580 Hz; MT: 1 tone. Reed-Solomon over GF(256), ECC = max(4, 2 len / 5)
bytes, hard decisions, no CRC, no interleaving. Start and end markers: 16 tones at once in
one frame, each >= 3x its neighbour bin, 16 frames long. Limits found: MT sends only a
FIXED length known to both sides (at most 64 B) and then has no markers; DT Normal does not
work in 0.4.3 (2 of 30 noise-free 10 B texts; 140 B is longer than its own receive window);
the maximum text is 140 B. Peak-to-average: audible 12.7-13.8 dB, DT 7.7-8.8 dB.

**Results, ideal channel** (SNR at 90 %, dB; net bit/s = text bytes x 8 / airtime):

| system | 10 B: airtime, SNR avg / peak | 140 B (MT 64 B): bit/s, SNR avg / peak |
|---|---|---|
| ggwave Normal | 1.83 s, +0.8 / +9.8 | 82.7, +1.4 / +9.8 |
| ggwave Fastest | 1.07 s, -0.6 / +9.8 | 225, +1.3 / +9.8 |
| ggwave DT Fastest | 1.77 s, +4.6 / +10.3 | 83.5, +6.3 / +10.4 |
| ggwave MT Normal / Fast / Fastest | 5.4 / 3.6 / 1.8 s, -10.8 / -10.0 / -9.1 | 15.2 / 22.7 / 45.5, -11.0 / -9.3 / -9.0 (peak +1) |
| fsk4 | 12.4 s, -5.1 | 67.9, -5.1 |
| fsk16 | 9.2 s, -7.0 | 82.9, -6.3 |
| fsk64 | 24.2 s, -11.2 | 31.2, -11.1 |
| fsk256 | 73.0 s, -16.2 | 10.2, -16.2 |
| narrow-bpsk | 7.2 s, -1.0 / +0.8 | 128, -1.2 / +0.8 |
| room-bpsk | 6.4 s, +1.8 / +4.3 | 174, +1.9 / +4.6 |

Our FSK has the same figure for both references (constant envelope). Acoustic (500-7000 Hz,
echoes): ours lose 0-2 dB (fsk16 -4.4, fsk64 -10.1, fsk256 -15.1), ggwave 1-2 dB (Normal
+2.9, MT Fastest -6.8). FM (DT and MT only; the audible modes do not fit 300-2800 Hz): fsk16
-5.8, fsk64 -10.2, MT Fastest -8.3, DT Fastest +5.9 avg / +13.8 peak, and DT fails now and
then at high SNR (1 in 4 at 27 dB). Ultrasound (`ultrasonic_wide`): ultra-bpsk +0.8 / +4.8
(120 bit/s at 140 B, 9.4 s for 10 B), ggwave Normal / Fastest +2.6..3.8 / +11.6..12.1.

**Reading.**
1. **Per bit, ours is ahead** at equal net rate (our curve interpolated in log rate between
   fsk16, fsk64, fsk256): ggwave Normal at 83 bit/s needs 7.7 dB more than fsk16 (average),
   16 dB more (peak: its 6 tones at once). Its marker costs ~2 dB (threshold 3.0 -> 1.5:
   Normal 140 B +1.4 -> -0.5; 0 false texts in 120 s of noise even at 1.2, RS rejects
   them); the rest is the modem: 1/6 of the power per tone, hard decisions, a short RS.
2. **ggwave MT is a good slow modem**: one tone at full power, no marker. At 45 bit/s it is
   even with our curve (MT Fastest -9.0 vs ours -9.3 interpolated), at 23 and 15 bit/s
   3.3 / 3.4 dB behind (ours -12.6 / -14.4). Its price: the length must be agreed beforehand.
3. **Short texts are ggwave's** (the quantum, not the modem, as expected): 10 B in 1.1-1.8 s,
   MT Fastest 1.8 s at -9.1 dB. Our shortest is 6.4 s (room-bpsk, +1.8 dB) and at a
   comparable SNR fsk16 9.2 s (-7.0) / fsk64 24 s (-11.2): a 2040-bit codeword x 2 blocks
   for 80 bits of text. Rough estimate, not measured: a short codeword (10 B + CRC at rate
   1/2 = ~200 bits) in fsk64 with its Costas arrays would be ~2 s at about -8..-9 dB
   (short-code loss ~2-3 dB), i.e. MT Fastest's place, and need no agreed length. ROADMAP a.
4. **ggwave delivers wrong texts silently**: 10 B texts came out with wrong bytes in 0.2-8 %
   of the trials near its threshold (MT acoustic 33 / 444), 140 B never (more RS parity);
   ours 0 of 14 416. A CRC is not optional.
5. **The sound**: ggwave's steps last 64-192 ms (Fastest-Normal): heard as tunes, like our
   fsk64 (32 ms) and fsk256 (128 ms); fsk16's 8 ms symbols fuse into a buzz (the author's ear,
   2026-12-18).
6. **Live, ultrasound only (night)**: the laptop's left speaker -> its own microphone, the
   same peak for every signal, 5 levels 10 dB apart, 3 rounds (`out/ggwave/live/`): at
   0 / -10 dB all decode (one gg Normal 140 B lost at -10), at -20 dB ultra-bpsk 6 / 6,
   ggwave 1 / 12 (with its marker at 1.5: 4 / 12), at -30 dB nothing. ultra-bpsk ~10 dB more
   robust live, as the simulation's peak figures say (~7 dB); it pays with airtime (9.4 s
   vs 1-2 s for 10 B). The in-band SNR estimate of that script was unreliable at low levels
   and is not quoted.
7. **Not measured**: HF channels, the receivers' CPU, a short-codeword mode (only estimated),
   ggwave through a real radio.


### E62 Short texts: one codeword instead of two; short 5G NR codewords

2026-12-18 (after E61, the author's plan of the same day). Where a 10 B text's airtime goes,
what the transmitter's second codeword buys, and what a short codeword would lose.

**Where the time goes** (10 B random text, `app.build` defaults): the text becomes a 33 B
wrapped file (11.1: 12 B fields + the 11 B name `message.txt` + 10 B), in a 14 B packet
(8) (+5 B header C in M-FSK), ~50 B in a 255 B codeword sent twice (transmitter policy 9:
at least 2 packets; room / ultra 4 codewords in one block): 2 % of the data airtime is the
text. fsk4 12.4 s = 3.3 lead + preamble + robust header, 2 x 4.08 blocks, 1.0 postamble +
tail; narrow-bpsk 7.2 = 3.3 + 2 x 1.49 + 1.0; fsk16 / 64 / 256 9.2 / 24.2 / 73.0 = 0.3 +
2 blocks + 0.3. In fsk4, narrow and ultra ~4.3 s are fixed (preamble, the 2.56 s robust
header, postamble).

**One codeword** (`bench_ggwave.py`, `<modem>@1cw` = `build(depth=1, repair_pct=0)`, same
noise as the default; 10 B, average SNR, 212 trials per system, SNR at 90 %):

| modem | default | one codeword | cost: ideal / acoustic / fm |
|---|---|---|---|
| fsk4 | 12.4 s | 8.3 s | 0 / 0 / 0 dB |
| fsk16 | 9.2 s | 4.9 s | +0.8 / 0 / +0.7 |
| fsk64 | 24.2 s | 12.4 s | 0 / 0 / 0 |
| fsk256 | 73.0 s | 36.8 s | +0.1 / 0 / 0 |
| narrow-bpsk | 7.2 s | 5.7 s | +0.8 / - / +0.8 |
| room-bpsk | 6.4 s | 3.9 s | +1.1 / -0.6 / - |
| ultra-bpsk (ultrasonic_wide) | 9.4 s | 5.5 s | +1.0 |

0 wrong texts everywhere. The acoustic model's curves are cliffs (fsk16: 0 % at -5 dB, 100 %
at -4), so its 1 dB grid reads "less than ~0.5 dB". The cost lives in one 1 dB step: fsk16
ideal at -7 dB 18 / 20 with two codewords, 10 / 20 with one; both 20 / 20 at -6. Why fsk16
and the BPSK modems gain from the second chance and fsk4 / 64 / 256 do not is not known (the
OFDM modems' first blocks are weaker, an open item of its own; room / ultra also lose
interleaving depth 4 -> 1). Not modelled: a dropout in the middle of a transmission, the
case the second codeword covers best.

**Short codewords** (`fec-lab short`: 5G NR BG2 rate-matched as PROTOCOL 7.2, Z chosen
with 38.212's Kb for short K; BPSK, AWGN, FER 1 %, Eb/N0 per message bit, decoder nms50 =
the core's algorithm):

| K (bits) | rate | Eb/N0 | vs ldpc12 (K 1016) |
|---|---|---|---|
| 1016 | 1/2 | 1.49 dB | - |
| 400 | 1/2 | 1.80 | +0.3 |
| 256 | 1/2 | 2.03 | +0.5 |
| 200 | 1/2 | 2.19 | +0.7 |
| 128 | 1/2 | 2.48 | +1.0 |
| 96 | 1/2 | 2.71 | +1.2 |
| 64 | 1/2 | 3.02 | +1.5 |
| 128 | 1/3 | 1.84 | +0.35 |
| 96 | 1/3 | 2.06 | +0.6 |

bp50 is 0.1-0.15 dB better on each. The short-code loss is smaller than E61's guess (2-3 dB).
A short codeword must also carry the packet: with today's wrapping (~52 B) it is not short;
a compact text record (type + text + CRC, ~15 B) fits K 128.

Estimate, not measured (the BPSK losses above applied to the measured one-codeword
thresholds; 28 Costas symbols kept; M-FSK's noncoherent soft bits may differ): K 128 at
rate 1/2 fsk16 0.74 s at ~-5 dB, fsk64 2.3 s at ~-10, fsk256 7.7 s at ~-15; at rate 1/3
1.0 s at ~-7.5, 2.9 s at ~-12.5, 9.7 s at ~-17.5. Against ggwave (E61): Normal 1.1-1.8 s
at +0.8 dB, MT Fastest 1.8 s at -9.1. Open: whether the Costas detector still finds a
block at rate 1/3's lower symbol SNR (~1.4 dB under today's fsk64 threshold). Next: a
simulation of the short M-FSK block (ROADMAP "Short texts").

### E63 A short M-FSK block with the real receiver

2026-12-18 (the author: "will be introduced"; ROADMAP "Short texts" (b)). E62's BPSK numbers
plus E60's real receiver: is a short codeword's block found and decoded at least as well as
today's? `python/lab/experiments/e63_short_block.py`: the 5G NR codes exported by
`fec-lab export K N OUT` (BG2, rate-matched as PROTOCOL 7.2), a Python layered min-sum
(factor 0.8, 50 iterations: the core's algorithm), checked against fec-lab on BPSK (FER at
fec-lab's 1 % point: 0.75-1.45 % for all four codes). Block as PROTOCOL 19.2 (4 Costas
arrays A B A B, each followed by a quarter of the data), E60's receiver (Costas search, 8
candidates, refinement, local levels), clock 30 ppm, HF with +-200 Hz offset and 1 Hz/min
drift. 30 blocks a point, 1 dB grid; SNR (3 kHz, average) from which >= 90 % decode:

| code | fsk16: block / ideal / fm / hf_moderate | fsk64 | fsk256 |
|---|---|---|---|
| K 128, rate 1/3 | 0.99 s / -7 / -5 / -2 | 2.94 s / -12 / -10 / -9 | 9.73 s / -17 / -14 / -14 |
| K 128, rate 1/2 | 0.74 s / -6 / -2 / -1 | 2.27 s / -11 / -6 / -5 | 7.68 s / -16 / -11 / -12 |
| K 400, rate 1/2 | 1.82 s / -6 / -2 / 0 | 5.18 s / -11 / -7 / -8 | 16.4 s / -16 / -12 / -12 |
| K 1016 = ldpc12 (today) | 4.30 s / -6 / -3 / -1 | 11.8 s / -11 / -7 / -8 | 36.2 s / -16 / -12 / -13 |

0 wrong decodes in all 36 combinations. Readings:
1. **K 128 at rate 1/3 beats today's block everywhere** (1-3 dB) in a quarter of its time:
   the Costas sync holds on the short block.
2. **Rate 1/2 is too weak for a short block on fading channels**: on fm / HF it loses 1-3 dB
   to ldpc12 (fsk64 HF -5 vs -8): a short block lasts less, so a fade covers more of it.
3. **K 400 at rate 1/2** keeps ldpc12's threshold in half its time: a candidate middle step
   (rate 1/3 not tried yet).
4. The fm figures are E60's channel (levels before its limiter as E60), not bench_ggwave's:
   compare within this table only.

**False codewords** (`e63_short_block.py false 3000`): blocks that hold none of ours, decoded
with the block's layout: white noise, random windows of the live corpus (speech, music,
fsk4 / OFDM transmissions) and, per 60 blocks' time of corpus, the place where the Costas
search fires hardest. For every code (K 128 at 1/2 and 1/3, K 400, ldpc12) and SF 4 / 6:
**0 non-zero valid codewords** in 3000 + 3000 + 150 blocks (95 % bound ~5e-4 a decode; with a
CRC-16 inside K ~1e-8 a decode, at E60's worst 111 false starts an hour well under one false
text in 10 000 hours). The ALL-ZERO codeword does come back, from digital silence (every power
0, the soft bits 0): K 128 rate 1/3 SF4 257 of 3000 corpus windows (short windows are more
often all silence), ldpc12 SF4 15 of 3000 (today's blocks too). It is harmless only if the
block's check rejects an all-zero message: today's CRC-32 (start value 0xFFFFFFFF) does; a
compact record must keep a CRC with a non-zero start value (or a scrambler). Open before a
design: the compact text record that fits K 128; the receiver's CPU for one more pattern
(E64: the search is cheap).

**Capacity** (the author asked for K 192 / 256 before choosing, 2026-12-18; `run --codes`):
rate 1/3, same receiver. 30 blocks, 1 dB grid: K 192 = K 128 in every cell; K 256 too except
fsk64 fm / HF -9 / -8 (K 128 -10 / -9). Then K 128 against K 192 finer (`--n 100 --step 0.5`,
470 s, 100 blocks a point):

| code | fsk16: block / ideal / fm / hf_moderate | fsk64 | fsk256 |
|---|---|---|---|
| K 128, rate 1/3 | 0.99 s / -7.5 / -5.0 / -2.0 | 2.94 s / -12 / -10 / -9 | 9.73 s / -17 / -14.5 / -14.5 |
| K 192, rate 1/3 | 1.38 s / -7.5 / -5.5 / -2.5 | 3.97 s / -12 / -10 / -9 | 12.8 s / -17 / -14.5 / -14.5 |

K 192 holds K 128's thresholds (its 0.5 dB better cells are within the noise of 100 blocks)
for 21 instead of 13 bytes of text (K minus 1 record byte and the CRC-16), and less airtime
a bit of text. Two wrong decodes (a valid codeword not the sent one), both below the
threshold (K 192 fsk16 ideal -8.5 dB at 26 % decoded, K 128 fsk64 fm -11 dB at 44 %): the
CRC inside K is needed, as planned. **Decided: one short code, K 192 at rate 1/3**; the
record's length field becomes 5 bits (ROADMAP "Short texts" (b)).

### E64 What the M-FSK search costs the receiver

2026-12-18 (the author: a switch only if the search is expensive). A profile stage
"feed M-FSK" (stream_mfsk's listener: its Costas search and its candidate decodes) beside
the bands' (`PHONON_PROFILE=1 stream_regress run`, times summed over threads, this PC):

| audio | whole receiver | M-FSK | M-FSK share |
|---|---|---|---|
| the live corpus (186 recordings, 7.5 h; no M-FSK in it) | 0.061 s per audio s | 0.012 | 19.9 % |
| 10 min of white noise | 0.013 s per audio s | 0.0032 | 23.8 % |

On noise the search alone costs 0.3 % of one core and fired no decode. On the live corpus
it costs 4x that: the rest must be candidate decodes on other signals (OFDM, fsk4, speech:
E60 counted 3-111 false starts an hour; a failed decode runs all 50 iterations, ~1.1 ms
for 2040 bits), not split out yet. Against the receiver before M-FSK, +25 % of its time;
in absolute terms ~1.2 % of one desktop core on real audio (a phone ~2-3x slower: a few %).
Not expensive: no switch needed (the author's rule). Cheap wins if it ever matters: count
and cap the false-candidate decodes (stop rules, the B1 study), then the search itself.
The profile stage changes nothing: `stream_regress compare` vs live_rx35 186 the same.

### E65 Costas patterns for the short block; the frame's half-block repeat

2026-12-18 (the author's plan: own patterns for the short block, measured against A / B
first; then, on a finding, other orders). `python/lab/experiments/e65_costas_cd.py`, results
in `out/e65/`. Prior art: FT4 has four different 4 x 4 Costas arrays in its four sync
blocks (WSJT-X `lib/ft4/genft4.f90`); JS8Call sends another set of 7 x 7 arrays in its
Fast / Turbo / Slow submodes than in Normal (`JS8.hpp`, `JS8Submode.cpp`), so a receiver
tells the submodes apart by the pattern.

Why: the detector's score is the mean of the 28 Costas cells, each capped at 20 x the noise,
x ln 2; threshold 3.5. One cell at the cap adds ~0.5, so ~7 coinciding cells reach the
threshold alone.

**Counting on the detector's grid** (`search`, `orders`; every symbol shift, every whole
tone within +-300 Hz, tones as PROTOCOL 19.2, SF 4 / 6 / 8; the check: an array against
itself never more than 1 cell at a non-zero shift, the Costas property). All 200 Costas
arrays of order 7, every pair for the short block (39 006):
- with A / B in both blocks a template lines up a whole array of the other kind: 7 cells;
  the best own pair, C = (5, 0, 4, 2, 1, 3, 6) and D = C reversed: 4 (a free D: no better);
- **the frame P Q P Q repeats every half block**: a template half a block off matches
  arrays 3-4 of one block and 1-2 of the next, 28 cells over two blocks back to back, 14 over
  one block, whatever the patterns (exact where the quarters of data are equal: the short
  block at every SF, the long one at SF 4 / 6; at SF 8, 255 / 4, 14 at two shifts);
- orders, worst cells (self = a template over two blocks of its own kind back to back, the
  true alignments left out; cross = the other kind's cells): A B A B / C D C D self 28,
  cross 4; A B A B / C D D C 28 / 5; A B B A / C D D C 16 / 6 (a quarter shift lines up two
  arrays); **4 distinct arrays in each block** (coordinate descent over all 200 arrays) 5 / 5;
  all 8 arrays free: 5 / 5 too.

**Simulation** (`sim 20 --snr`; two blocks of one kind back to back with random data, clock
30 ppm, ideal and hf_moderate with offset and drift, E60's spectrogram and normalisation,
both templates; 240 trials a configuration: 3 SF x 2 channels x 2 kinds x 20). "cross" = the
other kind's template anywhere, "side" = the own template at least a symbol off both true
frames; the maximum, and in brackets the trials over the threshold 3.5. "near" = 3 dB over
the short block's ideal threshold (-4.5 / -9 / -14 dB):

| configuration (long / short) | near: cross | near: side | 0 dB: side | +10 dB: cross / side |
|---|---|---|---|---|
| A B A B / A B A B (today's patterns) | 4.91 (135) | 12.45 (234) | 13.86 (240) | 10.61 / 13.86 |
| A B A B / C D C D | 3.51 (1) | 12.06 (238) | 13.86 (240) | 6.97 / 13.86 |
| A B A B / C D D C | 3.85 (2) | 10.99 (227) | 13.86 (240) | 7.44 / 13.86 |
| A B B A / C D D C | 4.50 (2) | 7.53 (212) | 8.87 (240) | 7.09 / 9.16 |
| A B A B / 4 distinct | 3.59 (3) | 10.70 (120: the long blocks) | 13.86 (220) | 7.39 / 13.86 |
| **4 distinct / 4 distinct** | 3.88 (2) | **4.11 (1)** | 6.31 (215) | 6.97 / 7.07 |

(13.86 = 20 ln 2: every cell at the cap. The true frames: 9.7-10.1 at +10 dB in every
configuration; near the threshold their minimum over 240 trials is 1.7-2.6, the blocks the
search would miss anyway.)

Readings:
1. **Own patterns for the short block are needed**: with A / B a block of one kind gives the
   other kind's detector candidates over the threshold in 135 of 240 trials near the
   threshold; with any own pair 1-3.
2. **The half-block repeat is today's largest source of false candidates** (234 / 240 near
   the threshold, every trial at 0 dB): each costs a 50-iteration decode (~1 ms for 2040 bits).
   The receiver copes (the true frame is stronger and a decoded block silences its span), so
   it is CPU and candidate slots, not lost blocks. **4 distinct arrays in each block remove
   it** (worst 5 cells; near the threshold 1 / 240; at 0 dB and above every configuration
   is over the threshold: a strong M-FSK signal's leakage fills capped cells, but 4 distinct
   arrays halve the side lobes).
3. At strong signals the cross-kind candidates stay over the threshold for every choice
   (6.97-7.44): wasted decodes only, the CRC rejects them; the true frame (~10) ranks first.
4. **Accepted** (the author, 2026-12-18; the long block TX-22 / RX-38): long = A, B, E, F with E = (6, 4, 0, 1, 3, 2, 5),
   F = (1, 4, 5, 0, 2, 6, 3) (A B unchanged in places 1-2); short = (0, 6, 4, 5, 2, 1, 3),
   (6, 3, 1, 2, 4, 0, 5), (4, 6, 3, 2, 0, 5, 1), (1, 5, 0, 2, 3, 6, 4). For the long block it
   is an on-air change of PROTOCOL 19.2 (an experimental modem; the live corpus's M-FSK
   recordings would no longer decode, new ones needed).
5. Not measured: the live corpus (speech, music, OFDM) against the new patterns (E60's false
   starts an hour), the receiver's CPU with two templates (E64: the search is cheap).

### E66 The M-FSK modems in the ultra band against ultra-bpsk, phone still and moving

2026-12-18 (the author: ultrasonic FSK next, prior art first; ROADMAP "ultra-fsk4" and the
ultrasonic variant under "Short texts"). `python/lab/experiments/e66_ultra_fsk.py`, results in
`out/e66/` (not in git).

**Prior art.** Google Nearby (Getreuer et al., IEEE TMM 2018): 18.5-20 kHz, DSSS (a 127-chip
code a symbol, 4-bit orthogonal symbols), 94.5 bit/s raw, reliable between phones at 2 m,
often at 10 m. Chirp.io: 18-19 kHz, details closed. quiet: GMSK at 19-19.5 kHz (very slow),
OFDM at 18.5 kHz (3.6 kbit/s). Tabak, Lin, Singer (arXiv 2103.11261): coherent QPSK at 19 kHz
with a DFE, 4 kbit/s between laptops, motion left open. ggwave's ultrasound (E61): 6 tones,
~10 dB behind ultra-bpsk live. In this band the slow, non-coherent or spread signals are the
ones that survive; a moving phone breaks the coherent ones (T9: ultra-bpsk needs its pilot).

**Set-up.** ultra-fsk16 / 64 / 256 = fsk16 / 64 / 256 moved into the ultra band as the ultra
OFDM modems are (PROTOCOL 13: up 17 kHz, the 17.2 kHz pilot): tones 17.5-19.5 kHz. A first
version of this experiment shifted the audible signal in numpy and removed the Doppler with
a numpy copy of the pilot tracker; the numbers below are the core's own (TX-24 / RX-40: the
apps' transmitter, the stream receiver with both bands), without the pilot (reading 2). Channel `ultrasonic` (16.5-21 kHz,
echoes 1.5 / 6 / 15 ms), 30 ppm, "moving" = channel.moving_source +-5 cm at 1 Hz (0.31 m/s,
+-17 Hz at 19 kHz). A 10 B text (one short block on every M-FSK mode; ultra-bpsk sends 2
codewords, "@1cw" 1). 20 trials a point, SNR in 3 kHz (average). Threshold = 90 %,
interpolated:

| system | on air | still | moving |
|---|---|---|---|
| ultra-fsk16 | 1.98 s | -7.0 dB | -7.1 dB |
| ultra-fsk64 | 4.57 s | -12.1 dB | -8.0 dB |
| ultra-fsk256 | 13.4 s | -17.1 dB | fails: 6 / 20 at best (-7 dB), 1 / 20 at 0 and +10 dB (with the pilot), 20 / 20 at +20 |
| ultra-bpsk | 9.36 s | +1.2 dB | +12.8 dB |
| ultra-bpsk@1cw | 5.55 s | +1.5 dB | +13.0 dB |

Readings:
1. **ultra-fsk16 is ~8 dB more robust than ultra-bpsk on a still phone and ~20 dB on a moving
   one, in a fifth of the airtime** for a short text. Motion costs it nothing (125 Hz
   spacing against +-17 Hz).
2. **The pilot does nothing for M-FSK; removed** (the author, 2026-12-18: "a bug of the TX").
   The first TX-24 sent ultra OFDM's 17.2 kHz pilot. With it: fsk16 -8.4 / -8.4, fsk64
   -12.4 / -8.1, fsk256 -17.1 / fails; with the pilot subtracted from the same signal: -7.1 /
   -7.1, -12.1 / -8.0, -17.0 / fails. fsk16's 1.3 dB is a **measurement artifact**:
   channel.active_power takes the signal's mean power from its first to its last sample over
   1 % of the peak, and the pilot alone (0.12) keeps the 0.3 s lead and tail "active", so the
   mean drops by the data's share of the span (fsk16 1.38 / 1.98 s: -1.6 dB; fsk64 -0.6;
   fsk256 -0.2) and the noise added with it: the same +1.3 / +0.3 / +0.1 as measured. The
   same bias favours every pilot modem in short transmissions (ultra-bpsk's 10 B text: 0.6 s
   of 9.36, ~0.3 dB; air-* likewise): the simulator's SNR for them is a little optimistic
   (ROADMAP). Without the pilot the signal's peak is ~0.7 dB lower for the same tones.
3. **ultra-fsk64 loses 4 dB to motion, ultra-fsk256 fails**: their tones are 31 / 7.8 Hz apart.
   The numpy prototype (its pilot at -11 dB of the data, a 25 Hz low-pass on the pilot's
   phase, no gate) gave -10 / -11 dB moving. The core's pilot is 0.12 of the FSK's peak 1.0
   (-18 dB of its power; -11 dB of the OFDM's), so a stronger pilot was tried (`pilot`: an
   extra copy, 2x and 3x): **no gain** (fsk64 -8.1 / -8.2 / -8.0 dB, fsk256 still failing).
   The non-monotonic fsk256 curve (worse at 0..+10 dB than at -7, fine at +20) fits a tracker
   that holds D still when it doubts the pilot (low SNR: no correction, as without a pilot)
   and follows it with too much residual jitter for 7.8 Hz tones once it locks; tuned for
   OFDM (T9: smoothing +-40 ms). Not split further: an M-FSK own Doppler tracking (from its
   Costas arrays), or tones spaced wider than the symbol needs (E67: 64 tones with 128 ms
   symbols, as JT65B/C and Q65-B..E do for Doppler spread), is the next step (ROADMAP).
4. ultra-bpsk on a moving phone: +12.8 dB here; T9 (2026-11-26) had "from 8 dB" (a 4 kB
   picture, 3 trials, older receiver). Not the same test; worth a check of its own (ROADMAP).
5. Still: the ultra versions are where the audible ones are (fsk16's short block -7.5 dB on
   the ideal channel in E63, another bench: not compared on the same one); the up and down
   shift costs no visible margin.
6. Not measured: live phones (speaker and microphone roll-off above ~19 kHz; Android audio
   processing), long blocks (files) on the ultra band, the CPU of the second listener on
   real audio (E64's measure was 3.4 ms per second of audio for one).

**Accepted** (the author, 2026-12-18): ultra-fsk16 / -fsk64 / -fsk256 as experimental modems
(TX-24 / RX-40, PROTOCOL 19.6, DECISIONS B19), without the pilot; ultra-fsk256 described as
"hold the phone still".

### E67 Wide-spaced 64-FSK: 64 tones 31.25 Hz apart, 128 ms symbols

2026-12-18 (the author: "later, but not far off", then "do it autonomously"; ROADMAP, the
ultrasonic variant; E66 reading 3). `python/lab/experiments/e67_wide_fsk.py`, results in
`out/e67/` (not in git).

**Question.** ultra-fsk256 fails on a moving phone and ultra-fsk64 loses 4 dB (E66): their
tones are 7.8 / 31 Hz apart, the Doppler of +-5 cm at 1 Hz is +-17 Hz at 19 kHz and moves by
up to 14 Hz within one 128 ms symbol. JT65B/C and Q65-B..E space their tones 2-4x wider
than the symbol needs for the same reason (EME / HF Doppler spread). Does wfsk64 = 64 tones
31.25 Hz apart with 128 ms symbols (spacing 4 / T, the same 2000 Hz band, 6 bits a symbol,
47 bit/s raw) keep fsk256's threshold when still and survive motion?

**Set-up.** A numpy prototype, not the core: fsk64, fsk256 and wfsk64 built and received by
the same simplified chain (the short block: one short192 codeword, 24 B, 576 bits; Gray
labels; 4 Costas arrays of 7 symbols before the data's quarters; a seeded random
interleaver). Receiver: 4 kHz baseband, sync on the 28 Costas cells, refined to ns / 32 and
1 / (8 T); per symbol a 4x zero-padded spectrum; LLRs as mfsk.rs soft_bits; the core's LDPC.
Variants on the same audio: **none** = the sync's one offset for the block; **dp** = a
per-symbol offset within +-40 Hz chosen by dynamic programming (the known tone on the
Costas symbols, the strongest tone on the data, a penalty on changes in (Hz / symbol)^2);
**any** = none, then dp if none failed (the decoder tells which passed: two decodes in the
worst case); **sum3** = a tone's power summed over its bins at -1 / T, 0, +1 / T (wfsk64:
the room its 4-bin spacing leaves for a smeared symbol). Channels as E66 (`ultrasonic`,
30 ppm, moving = +-5 cm at 1 Hz) and the audible ones at 1500 Hz (`ssb` with its 20 Hz
offset, `fm`, `hf_moderate`, `hf_poor`, 30 ppm). 40 trials a point, 1 dB grid, threshold =
90 % interpolated (+-0.5 dB). On air (the prototype's frame, no lead or tail): fsk64 3.97 s,
fsk256 12.8 s, wfsk64 15.87 s (124 symbols of 6 bits against fsk256's 100 of 8: +24 %).

**Calibration.** The prototype's fsk256 and fsk64 without a tracker give the core's E66
numbers: ultrasonic still -17.1 / -12.0 dB (core -17.1 / -12.1), fsk64 moving -7.5 (core
-8.0), fsk256 moving fails (core fails). So its differences stand for the core's.

| system (receiver) | on air | ultra still | ultra moving | ssb | fm | hf_moderate | hf_poor |
|---|---|---|---|---|---|---|---|
| fsk64 (none, as the core) | 3.97 s | -12.0 | -7.5 | -12.1 | -11.0 | -8.5 | -10.1 |
| fsk64 (any) | 3.97 s | -12.0 | **-10.2** | -12.1 | -11.0 | -8.7 | -10.1 |
| fsk256 (none, as the core) | 12.8 s | -17.1 | fails (2 / 40 at -6) | -17.0 | -16.3 | -14.3 | -15.2 |
| **wfsk64 (any)** | 15.87 s | **-18.0** | **-14.8** | **-18.1** | **-17.1** | **-16.0** | **-16.3** |
| wfsk64 (none) | | -18.0 | fails (-6.3) | -18.1 | -17.1 | -16.0 | -16.3 |
| wfsk64 (dp) | | -16.2 | -14.8 | -16.4 | -15.2 | -14.7 | -14.2 |
| wfsk64 (sum3, any) | | -16.4 | -14.1 | -16.8 | -15.4 | -14.7 | -15.1 |

dB at 90 %, 3 kHz, average reference (constant envelope: peak = average + 3 dB for all).

**Readings.**
1. **wfsk64 works on a moving phone: -14.8 dB**, where fsk256 fails and the core's fsk64
   needs -8.0. When still it is 0.9 dB more robust than fsk256 in 24 % more time: per bit
   the same (-18.0 + 0.9 = -17.1). On the audible channels likewise or better: ssb / fm
   +1.1 / +0.8 dB (per bit equal), hf_moderate +1.7 (per bit +0.8: its fading spread leaks
   less into tones 4 bins away), hf_poor +1.1 (per bit equal). It never loses to fsk256.
2. **The tracker is needed only when something moves**, and costs 1.2-2 dB when nothing
   does (its per-symbol offset follows the noise): hence "any". wfsk64 without the tracker
   fails moving like fsk256 (the sync's one offset is right for a moment only). Its
   penalty matters little (dp-lo / dp / dp-hi: -15.1 / -14.8 / -14.2 moving, -16.0 / -16.2 /
   -16.8 still). Moving costs wfsk64 3.2 dB against still (the 14 Hz change inside a 128
   ms symbol smears it: a per-symbol offset cannot remove that).
3. **sum3 does not pay**: summing a tone's neighbour bins collects the smeared energy and
   2 more bins of noise: worse everywhere (moving -14.1 against -14.8, still -16.4 against
   -18.0).
4. **The tracker alone rescues fsk64 on a moving phone: -7.5 -> -10.2 dB (+2.7)**, 4x
   faster than wfsk64 (48 against 12 bit/s net); per bit fsk64 + tracker is even 1.4 dB
   ahead of wfsk64 moving (-10.2 against -14.8 + 6.0 = -8.8). It cannot help fsk256 (tones 7.8 Hz
   apart, the offset moves up to 14 Hz a symbol: the tracker slips by whole tones; with
   dp fsk256 still loses 2 dB, moving fails). So both items of ROADMAP win, for
   different modes: the wide spacing for the slowest one, the tracker for fsk64 (and
   likely fsk16).
5. Net rate: wfsk64 12.1 bit/s (192 bits in 15.87 s) against fsk256's 15.0; the slowest
   mode gets 20 % slower for working when moving and on HF.

**Not measured**: the core's sync with a wide-spaced mode (its refinement, its false-
candidate rate with 4-bin spacing; the prototype searches one block at a known count); the
long block (2040 bits, 340 symbols, 44 s); live phones; the tracker on fsk16 and on the
long blocks; the CPU of a per-symbol tracker (the DP over 124 symbols x 41 offsets is
small); "any" doubles the decodes on a failing block and with them the chance of a false
LDPC codeword (the short block's own CRC guards it).

**Proposed** (waits for the author): (a) the receiver's per-symbol tracker with "any" for
the existing M-FSK modems (receiver only, RX version, no on-air change): fsk64 / ultra-
fsk64 +2.7 dB moving; (b) wfsk64 as a new modem, replacing ultra-fsk256 (which fails
moving) and maybe fsk256 on HF (+1.7 / +1.1 dB): an on-air change (new modem id, PROTOCOL
19, vector, DECISIONS), after (a), since it needs the same tracker.

### E68 The room as a channel: what limits M-FSK live (echo, not noise)

2026-12-18 / 19 (the author: "we seem to be going in circles: maybe we are fixing the
symptoms of a fundamental problem?", then a channel measurement, live run 31).
`python/lab/experiments/e68_room_channel.py`; recordings and signals in `out/hwtest/run31/`
(not in git).

**Question.** Live M-FSK kept failing where the simulator says it passes by ~10 dB: an fsk16
file at ~19 dB per symbol lost blocks (`live_20261218_210247`, speech in the room), an
ultra-fsk64 file three rooms away lost 8 of 28 blocks. RX-41..43 fixed real receiver
faults, but the losses stayed. The simulator's channels are noise + Doppler (+ HF fading):
none has a room's echo. Is the echo the limit, and how big is it?

**1. run 30's IRs (one room, 5 cm .. 1 m), no noise** (part `ir`): random symbols through each
IR, share of symbols whose own tone beats every other by 6 dB ("clear"):

| distance | fsk16 (8 ms) | fsk64 (32 ms) | fsk256 (128 ms) |
|---|---|---|---|
| 5 cm | 85 % | 99 % | 100 % |
| 30 cm | 50 % | 83 % | 94 % |
| 50 cm | 29 % | 56 % | 88 % |
| 1 m | 9 % | 40 % | 77 % |

The live recordings of 2026-12-18 (part `live`, on the core's decoded blocks): clear fsk16
40-59 %, fsk64 69-80 %, fsk256 86-99 %, i.e. run 30 at 30-50 cm. In `210247` blocks 1 and 2
were lost with 16 % / 10 % of their symbols in a noise burst (speech): the file needed 5.

**2. Live run 31** (HARDWARE_TESTS run 31): the 4 ultra modems and 3 path probes (tones and
exponential sweeps, Farina's deconvolution averaged over 4-20 sweeps) three rooms away, the
probes touching the speaker, all of it again in one room at 2-3 m.

Per symbol with the sent tones known (part `genie`):

| place | modem | symbol errors | of them an echo of the last 3 symbols (chance) | own / previous tone | own / noise | live result |
|---|---|---|---|---|---|---|
| three rooms | ultra-fsk16 | 61.5 % | 48 % (20 %) | 2.8 dB | 7.0 dB | failed |
| three rooms | ultra-fsk64 | 35.8 % | 42 % (5 %) | 5.0 dB | 15.8 dB | 5 / 5 blocks |
| three rooms | ultra-fsk256 | 3.0 % | 0 % | 15.0 dB | 23.9 dB | text |
| 2-3 m | ultra-fsk16 | 0.0 % | | 15.7 dB | 25.4 dB | 16 / 16 |
| 2-3 m | ultra-fsk64 | 0.0 % | | 17.5 dB | 36.1 dB | 5 / 5 |
| 2-3 m | ultra-fsk256 | 0.0 % | | 28.7 dB | 45.0 dB | text |

ultra-bpsk: failed three rooms away (preamble seen), complete at 2-3 m.

The IR's energy after 8 / 32 ms of the strongest arrival, share of the band's total (onset
smoothed over 1 ms, so it is indicative: the direct sound is sometimes split around the peak):

| band | touching | one room, 2-3 m | three rooms |
|---|---|---|---|
| 0.5-2 kHz (audible modems) | 0 / 0 % | 44-53 / 15 % | 55-62 / 29-40 % |
| 7-11 kHz | 0 / 0 % | 8-9 / 3 % | 79-90 / 49-50 % |
| 17-19 kHz (ultra) | 0 / 0 % | 6 / 1 % | 42 / 9 % |

Tone levels (same tone row, touching vs three rooms): the laptop speaker + phone microphone
fall steeply above ~11 kHz (re 1 kHz: 0.5 kHz -14 dB, 6-9 kHz +3..+10, 13-18 kHz -13, 20 kHz
-24, 21-23 kHz -28..-35). Three rooms add ~52 dB on average, flat from 0.5 to 22 kHz, with
+-6..10 dB that changes from recording to recording (7 kHz: 48 and 57 dB in two of them).
Touching, every tone decays to -47..-53 dB within 8 ms: the devices ring for nothing.

**Readings.**
1. **The room's echo is the limit, not noise.** Three rooms away ultra-fsk16 has 7 dB of
   own tone over noise (about its noise threshold) but only 2.8 dB over the previous
   symbol's tone; half its errors are an echo of the last 3 symbols (chance: 20 %). fsk64
   passes with 36 % symbol errors, fsk256 is clean: the longer the symbol against the
   room's ~70-80 ms decay, the better. At 2-3 m the same modems have 0 symbol errors.
2. **The devices are clean**: no echo of their own, linear (run 30: THD 0.3 %); the high-
   frequency fall is the speaker / microphone, the ripple between nearby frequencies is the
   room. The simulator's room channel = a fixed device response + a measured room IR with
   its own random holes per run.
3. **The low band echoes even in one room**: at 2-3 m half the energy of 0.5-2 kHz comes
   later than 8 ms (fsk16's symbol), against 6 % at 17-19 kHz, whose direct sound the
   speaker beams. That fits the audible fsk16 failures near the laptop.
4. **18-19 kHz is the ultra band's best**: the least late energy three rooms away; above 20
   kHz the level falls fast.

**3. Can the receiver rescue it?** (part `rescue`; every block of the three-room recordings
placed with the sent file, decoded by the core's LDPC; "sub" and "bound" know the sent tones):

| three rooms | plain (the core's metric) | sub: previous 16 symbols' echo subtracted | bound: those bins = noise | rake: tone summed over the next 2 .. 16 symbols |
|---|---|---|---|---|
| ultra-fsk16, symbol errors / blocks | 55-68 % / 0 of 16 | 43-58 % / 0 | 29-42 % / 0 | 58-77 % / 0 |
| ultra-fsk64 | 20-24 % / 5 of 5 | 14-20 % / 5 | 9-14 % / 5 | 25-29 % / 2-3 |

The echo per symbol back: fsk16 (8 ms) -2..-3 dB at 1-2 symbols, -4..-5 at 3-4; fsk64 (32
ms) -6.5 dB at 1, -13 at 2, -16 at 3-4.

5. **No receiver rescues ultra-fsk16 three rooms away**: even with the sent tones known
   and the echo removed ideally, 29-42 % of the symbols stay wrong (the noise at ~7 dB and
   the tones' fades), past what the rate-1/2 code takes. Only longer symbols (more energy
   each, the echo inside the symbol) pass there: fsk64 and fsk256 did.
6. **Collecting the echo's energy (a RAKE, as the air modes' OFDM gets for free inside its
   prefix) makes M-FSK worse**: the echo of symbol n lies under the next symbols' own
   direct sound, here barely stronger than it, so summing a tone over the next symbols
   adds as much of the neighbours as of the echo (fsk64: 5 of 5 -> 2-3 of 5). OFDM gathers
   the echo because the prefix keeps it inside its own symbol: for FSK the equivalent is
   a guard time or a symbol longer than the echo.
7. **Echo subtraction with decisions helps where the margin is small**: fsk64 21 -> 15 %
   of symbols wrong with perfect decisions (the bound: 11 %); a candidate for the receiver
   (decision feedback, or IFK as DominoEX / Thor: the next tone offset from the previous
   so its echo lands on a known bin).

**4. What a guard interval keeps** (part `guard`, from the sweeps' IRs): the IR's energy
outside the best window of CP ms, as the SIR it leaves (pessimistic for OFDM: a path past
the prefix leaks only part of its power, run 30 note 2). Today's prefixes: narrow 8 ms,
ultra 16, air 20, room 45.

| place, band | CP 8 ms | 16 | 20 | 45 | 90 | 150 |
|---|---|---|---|---|---|---|
| one room 2-3 m, 0.5-2.5 kHz | -1.1 dB | 0.9 | 1.1 | 10.5 | 18.9 | 30.0 |
| one room 2-3 m, 0.8-6 kHz (room's band) | -1.9 | 1.8 | 2.1 | 9.6 | 18.8 | 29.5 |
| one room 2-3 m, 17.2-19.3 kHz (ultra) | 10.7 | 13.8 | 14.4 | 24.7 | 40 | 40 |
| three rooms, 0.5-2.5 kHz | -5.7 | -3.3 | -2.4 | 2.5 | 10.2 | 18.3 |
| three rooms, 0.8-6 kHz | -4.4 | -2.1 | -1.0 | 3.9 | 9.8 | 18.4 |
| three rooms, 17.2-19.3 kHz | -3.4 | -0.3 | 1.0 | 7.9 | 14.2 | 15.3 |

Touching: nothing outside even 8 ms (SIR >= 32 dB).

8. **ultra-bpsk three rooms away met an SIR of ~0 dB** (16 ms prefix): its failure was the
   echo outside the prefix with a low SNR. At 2-3 m the ultra band keeps 14 dB.
9. **room's 45 ms leaves ~10 dB one room away and ~4 dB three rooms away** in its band: that
   is why it helps little (the author: "room in its present form is of almost no use");
   narrow's 8 ms is at -1..-2 dB already at 2-3 m. **A prefix of 90-150 ms** keeps 10-18 dB
   three rooms away (19-30 dB in one room): enough for BPSK / QPSK with a strong code, the
   reflections then adding to the signal instead of fighting it. Its cost: long symbols
   (prefix <= 25 % -> ~0.4-0.6 s, carriers ~2 Hz apart), fine in the audible band for a still
   phone, not in ultrasound (a hand's Doppler +-17 Hz at 19 kHz, E66); the speaker's peak
   limit costs OFDM ~5 dB against FSK; the room changing within a block needs pilots in time.
   Prior art: underwater acoustics (ZP-OFDM, long guards; JANUS FH-BFSK).
10. A cross-spectrum estimate from the modem signal itself (OFDM is wideband) did not work at
   19 kHz: half a sample of misalignment turns the phase by ~1 rad and the path changes over
   76 s, so pieces do not add up; the swept sines are the measurement.

**Not measured**: other rooms, speakers and phones (one laptop, one S23+); the audible modems
three rooms away (postponed by the author until the simulator predicts them, for a blind
check); a simulator room channel and its calibration against these live results.

**Next** (agreed 2026-12-18): (1) a room channel in the simulator from these IRs, calibrated
to reproduce run 31 (fsk16 fails, fsk64 ~36 % symbol errors, fsk256 ~3 % three rooms away);
(2) the receiver against it: an echo-aware metric, channel state per tone, burst-aware soft
bits; (3) the modem for rooms: guard time, hopping, longer symbols, the band.

### E69 The M-FSK modems' noise threshold on real hardware (recorded touching, noise added)

2026-12-19 (the author's idea: "test them touching at 15 % and add the noise to the
recording: they are meant for radio"). `python/lab/experiments/e69_live_noise.py`; signals
and recordings in `out/hwtest/run32/` (not in git); HARDWARE_TESTS run 32.

**Question.** E68: live M-FSK is limited by the room's echo. Without a room, does real
hardware (laptop speaker, phone microphone, two clocks: +11 / +12 ppm) still reach the
noise thresholds the simulator gives with an ideal path?

**Set-up.** Two signals played touching the speaker at PC volume 15 % (SNR 50-77 dB, nothing
outside 8 ms: E68), recorded by the app (all received): A = fsk16 / fsk64 / fsk256 and
narrow-bpsk, B = the ultra M-FSK modems; each a 17 B text (one short block) and a file of
long blocks (fsk16 1042 B / 22 s, fsk64 364 B / 36 s, fsk256 94 B / 37 s, narrow-bpsk 2242 B /
16 s). Per part, white noise added at an SNR in 3 kHz (average reference, the signal's
in-band power), 1.5 s of noise before and after, the core's streaming receiver as the app;
success = the file done. "sent" = the transmitted cut + noise (no hardware), "live" = the
recorded cut + the same noise; a coarse 3 dB / 4-seed search, then 1 dB / 12 seeds; the 90 %
threshold interpolated (+-0.5 dB).

| modem | text: sent | live | live - sent | file: sent | live | live - sent |
|---|---|---|---|---|---|---|
| fsk16 | -8.2 | -8.4 | -0.2 | -6.1 | -6.1 | 0.0 |
| fsk64 | -11.6 | -13.0 | -1.4 | -10.2 | -11.1 | -0.9 |
| fsk256 | -16.1 | -17.2 | -1.1 | -15.1 | -16.1 | -1.0 |
| narrow-bpsk | -1.2 | +0.8 | **+2.0** | -1.4 | -0.2 | **+1.2** |
| ultra-fsk16 | -8.0 | -9.0 | -1.0 | -5.3 | -6.1 | -0.8 |
| ultra-fsk64 | -11.3 | -12.4 | -1.1 | -10.1 | -11.1 | -1.0 |
| ultra-fsk256 | -16.0 | -17.2 | -1.2 | -15.1 | -16.1 | -1.0 |

**Why live is ~1 dB better for M-FSK** (part `shape`): the recording's tones are unequal (fsk64,
re their mean: the band's edges -4 dB, its middle +2.5); the sent signal shaped by that
response alone gives fsk64 text -12.3 (sent -11.6, live -13.0) and fsk256 text -17.2 (sent
-16.1, live -17.2). Unequal energy at the same average helps noncoherent detection at low
SNR (its information per symbol grows faster than linearly there: "flash signalling").

**Readings.**
1. **Real hardware costs M-FSK nothing**: every M-FSK threshold live is the sent one or up
   to 1.4 dB better (the response's unequal tones), audible and ultra alike; the clocks
   (+11 / +12 ppm) and the devices do not matter. The simulator's noise thresholds hold;
   E68's live losses are the room's.
2. **narrow-bpsk loses 1.2-2.0 dB live**: the coherent OFDM modem feels the hardware
   (response / phase / clock) where the noncoherent FSK does not. Not looked into here.
3. A file needs ~1-2 dB more than a text (fsk16 2.1, fsk64 1.4, fsk256 1.0, ultra-fsk16 2.7):
   every one of its several blocks must pass at the threshold, and the long code is rate
   1/2 against the short block's 1/3 (E63).

**Through the radio models** (part `radio`: set A's texts, the recording scaled to the sent
level, then `channel.simulate` with its own noise; 90 % thresholds, dB):

| modem | fm: sent / live | ssb | hf_moderate | hf_poor |
|---|---|---|---|---|
| fsk16 | -7.0 / -6.6 | -7.0 / -6.6 | -3.6 / -3.2 | -2.2 / -4.2 |
| fsk64 | -12.0 / -11.3 | -11.6 / -11.2 | -9.1 / -9.0 | -8.4 / -8.4 |
| fsk256 | -16.2 / -17.4 | -16.2 / -16.6 | -14.6 / -14.3 | -15.0 / -14.4 |
| narrow-bpsk | -0.2 / -1.2 | -1.2 / **+1.0** | 3.9 / **7.4** | 3.9 / **6.9** |

4. **Through a radio the M-FSK modems stay within +-0.7 dB of the sent signal** (two points
   at -1.2 / -2.0, the scatter of 12 seeds): the radio's band filter takes away the unequal
   tones' small gain, and nothing of the hardware is lost.
5. **narrow-bpsk's hardware loss grows on HF: +2.2 dB ssb, +3.0..3.5 on the fading channels**
   (fm -1.0): the coherent modem with real devices before the radio is where to look.

**Real noise in place of white** (part `mix`; parts `noises` fetch it into `out/noise/`,
not in git): channel 1 of five DEMAND rooms (Zenodo 1227121, CC BY 4.0, 48 kHz: kitchen,
living room, washing machine, office, cafeteria), LibriSpeech dev-clean speech (openslr 12,
CC BY 4.0, 16 kHz), and three made here: a fan (pink noise + a 120-200 Hz blade tone and its
harmonics, wobbling), one carrier in the modem's band and three (random levels within
10 dB), each drifting +-15 Hz over 10-50 s. Each noise, a random cut a seed, is scaled to
the in-band power (400-2600 Hz) that white noise of the SNR would have there, and added to
set A's live texts; the same search and 90 % threshold as above. (Set A was computed
before the noise files were memory-mapped: the same noises, other cuts; the first run of
set B stopped when the PC ran out of memory, a full copy of the noises per worker; set B
ran again afterwards, `mix B`; speech is 16 kHz, so it has no ultra part.)

| noise | fsk16 | fsk64 | fsk256 | narrow-bpsk |
|---|---|---|---|---|
| white | -8.2 | -12.2 | -17.0 | +0.8 |
| fan | -6.6 | +0.4 | -12.1 | -0.4 |
| speech | -4.4 | -4.6 | -7.6 | **-6.6** |
| cafeteria | -3.2 | -7.1 | -10.1 | -3.2 |
| living room | -2.6 | +0.4 | -6.3 | -1.1 |
| kitchen | +5.6 | -3.1 | -11.2 | +4.0 |
| office | +5.7 | -2.1 | -9.1 | +6.6 |
| washing machine | > +12 | +6.9 | -5.6 | > +12 |
| three carriers | -3.4 | -1.2 | -1.6 | -0.6 |
| one carrier | -0.6 | +0.9 | +1.4 | -0.1 |

Set B, the ultra modems (17-20 kHz):

| noise | ultra-fsk16 | ultra-fsk64 | ultra-fsk256 |
|---|---|---|---|
| white | -8.3 | -12.1 | -17.0 |
| living room | -8.1 | -12.0 | -16.6 |
| kitchen | -8.2 | -11.3 | -15.2 |
| office | -7.4 | -11.1 | -14.3 |
| cafeteria | -7.1 | -9.4 | -13.6 |
| washing machine | -4.1 | -7.6 | -10.6 |
| three carriers | -3.0 | -0.2 | +0.4 |
| one carrier | +0.8 | +3.4 | +1.0 |

6. **Real noise costs M-FSK 5-19 dB against white noise of the same in-band power**; one
   carrier in band is the worst (fsk256 -17.0 -> +1.4), then the washing machine.
7. **narrow-bpsk is often better in real noise than in white** (speech -6.6, cafeteria
   -3.2, living room -1.1 against +0.8): the noise is not the problem, the M-FSK receiver
   is. Its soft bits take one noise level for every tone (the median bin, E63); real noise
   is coloured (a room's power mostly at 400-800 Hz) and a carrier fills one bin every
   symbol, so the receiver is overconfident on the noisy tones and wastes the quiet ones.
   OFDM equalises and weighs each subcarrier on its own. A noise level per tone is the
   candidate (ROADMAP 4); white noise must lose nothing by it.
8. **In the ultra band the rooms' noise is nearly white** (0-4 dB, the washing machine
   4-6): little sound lives above 17 kHz, and DEMAND's recordings there are mostly the
   microphones' own flat noise. **A carrier costs the ultra modems as much** (ultra-fsk64
   ~15 dB, ultra-fsk256 ~18): and the ultra band is where switch-mode combs live (below).

**What our rooms hold** (the author: carriers seen on the waterfall at 15-23 kHz, "switch-mode
probably", and weak ones at 6-8 kHz). 129 earlier recordings (2026-11-25 .. 12-19, nearly
all the phone), only their half-seconds >= 10 dB below the recording's median (nothing
sent), narrow lines >= 8 dB over the floor in >= 4 recordings; then run 33 (seven quiet
recordings, the author's room, the laptop, a 5 V charger, the balcony):
- a comb ~527 Hz apart, 15346 .. 19582 Hz and 22230 .. 23818 Hz, +12..+23 dB, drifting
  ~10 Hz between days: **inside the ultra band** (17467, 17994, 18521, 19055, 19582); most
  on 11-29 (10 of 20 recordings), rare later, absent in runs 31-34: some device that is
  not always on (found in run 44, 2026-12-23: the phone's own charger; on battery it is gone);
- a comb at 6.3-9.5 kHz (7400 Hz in 30 recordings); 7975 + 15950 Hz together in run 31's
  one room (the second harmonic: one source); 15000 Hz exactly (~20 recordings, steady);
- 650, 1750, 2150 Hz in 12-14 recordings each and the laptop's fan at 580 / 2045 / 2432 Hz
  (run 32, run 34; it changes with the fan's speed): **inside the audible modems' band**.
- Run 33 (levels, dB per 5.9 Hz bin; balcony = no switch-mode source):

  | where | 0.4-2.6 kHz | 7-15 kHz | 17-20 kHz | 20-23.5 kHz |
  |---|---|---|---|---|
  | room, phone under the desk | -130.7 | -130.2 | -131.9 | -128.9 |
  | by the laptop's power supply | -130.0 | -127.7 | **-113.5** | **-102.0** |
  | on the laptop (the live tests' place) | -130.3 | -129.6 | -132.7 | -126.4 |
  | by a cheap 5 V charger (audible whine) | -128.5 | **-101.8** | **-105.7** | -102.5 |
  | room, away from the sources | -130.3 | -131.0 | -133.1 | -129.4 |
  | balcony | -122.7 | -131.8 | -133.6 | -132.4 |

9. **Switch-mode supplies fill the ultra band** with broad, banded hash (not lines: a
   spread-spectrum supply's dithered clock): +20 dB by the laptop's supply, +28 dB by a
   cheap charger (from 5.5 kHz up); for an ultra modem that is a signal 20-28 dB weaker.
   Where the live tests are made (on the laptop) it is clean (+1 dB). The 20-22 kHz
   bands and the 15 kHz line are gone on the balcony: the room's devices, not the phone. The hump at
   8-10 kHz is the phone's microphone (corrected 2026-12-24, the author's objection: until then it
   stood here with the room's devices): it peaks at 8.5-9 kHz in every place, 8-9.5 kHz over
   4-6 kHz by +7..+10 dB in the rooms and by +6.6 dB on the balcony. Another phone will have it
   elsewhere, or not at all. **The audible band is flat and quiet everywhere** (-129..-131);
   only ordinary sound (the street) raises it. Advice for the ultra modes: the phone away
   from chargers and supplies.

**Not measured**: the run 33 hash and the ~527 Hz comb as noises;
the cause of narrow-bpsk's loss. The live threshold with the noise played with the signal: E70.

### E70 The live receiver at its threshold: M-FSK touching, the noise played with the signal

2026-12-19 (the author: "live reception touching, no echo, very low SNR").
`python/lab/experiments/e70_live_threshold.py`; signals and recordings in
`out/hwtest/run34/` (not in git); HARDWARE_TESTS run 34.

**Question.** E69 added noise to a recording afterwards and decoded offline. Does the app's
streaming receiver on the phone, live, hold the same threshold, with the noise going
through the speaker and the microphone too?

**Way A, the noise in the played file.** Per modem a ladder of SNRs in 2 dB steps around
E69's threshold, two 16-17 B texts a step ("E70 fsk64 -12 a": the app shows which step
arrived); each step 2 s of noise, the text in noise, 2 s of noise, 1 s of silence. White
noise of the step's density (3 kHz, average reference), band-limited to 150-5000 Hz (outside
the modem's band it changes nothing, and saves headroom). Touching the left speaker at
15 %: the hardware's own SNR (48-49 dB, run 32) is far above the file's. Played twice: the
laptop's fan running, then stopped. Decoded offline by the core's streaming receiver
(part `run`), the same as what the app showed (the author saw fsk64's text change up to
"-10 b").

| modem | received live | not received | E69 sent (no hardware) | E69 live (noise added after) |
|---|---|---|---|---|
| fsk16 | -4, -6 | -8, -10 | -8.2 | -8.4 |
| fsk64 | -8, -10 | -12, -14 | -11.6 | -13.0 |
| fsk256 | -13, -15 | -17, -19 | -16.1 | -17.2 |

(the same, step for step, with the fan and without; the file itself decodes fsk64 -12 and
fsk256 -17.)

**Readings.**
1. **The live chain holds the threshold within ~1 dB**: the app's streaming receiver
   gives what the offline receiver gives on the same recording; live sits at E69's "sent"
   thresholds.
2. **E69's ~1 dB "live" gain is gone**, as expected: there the noise was added after the
   speaker, white against the hardware's unequal tones (the gain of unequal energy);
   here it went through the same speaker, so each tone's SNR is equal again. Not a loss of
   the hardware.
3. **The laptop's fan costs nothing here**: its lines (580 / 2045 / 2432 Hz) stand +16..+27
   dB over the quiet floor but only 0..+5 dB over the added noise in a 5.9 Hz bin, less in
   a tone's bin.

**Way B, the microphone's own noise** (the signal alone, quiet enough): **not possible
by attenuating the file on this laptop**. At 15 % Windows applies the volume digitally
before a 16-bit DAC (the only format the Realtek driver offers): steps of ~20-40 LSB in the
file arrived 4-5 dB low or not at all (gain by correlation with each step, part `level`:
the references -25.8 dB, fsk16 -4 / -6 at -30..-31, below that nothing). At 100 % with
+-1 LSB TPDF dither in the file the references (peak 0.0007) arrived, the steps (~0.3 LSB)
15-20 dB low: the output drops audio that quiet. Linear only with the attenuation made
acoustic: 15 % at ~30 cm, every step -51.2 +-0.5 dB. That needs ~40 dB of acoustic loss
against touching for fsk256's -19 dB (30 cm gave ~14 dB); dropped (the author: way A
answers the question; the microphone's noise is white, as the added noise).

**Way C, real noise in the air from a second source** (parts `make_c`, `cal`, `c_show`): the
laptop's left speaker plays the signal, the right one the noise (E69 `mix`'s noises,
band-limited to 150-5000 Hz), the phone between them ~15 cm from each, not touching.
Calibration C0 (a clean text, then white noise alone at a known level, two texts in it):
the right speaker reaches the phone 1.6 dB louder than the left; the files corrected by it.
Per file a clean text first (the signal's level), then 3 dB steps with 2 s of noise alone
before each text (the step's noise level). The signal's power is measured by correlation
with its own text (a quiet text is lost in the room's floor for a power measurement); the
measured SNR is within +-1 dB of the meant one for stationary noise (white, fan), it
scatters for bursty noise (speech, kitchen: the 2 s before a text is not the noise under
it) and for the carrier (its random frequency meets the speakers' +-10 dB response), where
the meant one is quoted. PC volume ~55 % (at 15 % the signal stood only ~0 dB over the
room's sounds, talk in the room added 4-8 dB of noise: a first fsk64 white run, all steps
really at -13..-20 dB, none received; kept as such).

| modem | white | speech | one carrier (measured) | `mix` offline: white / speech / carrier |
|---|---|---|---|---|
| fsk16 | -5 yes, -8 no | to -7 yes, -10 half | -4 yes, ~-6..-7 the edge | -8.2 / -4.4 / -0.6 |
| fsk64 | -9 yes, -12 no | -5 yes, -8 and -11 half | the edge ~-1..-4 | -12.2 / -4.6 / +0.9 |
| fsk256 | -14 yes, -17 no | to -11 yes, -14 half | all to -2.4 yes (no edge reached) | -17.0 / -7.6 / +1.4 |

fsk64 with the other noises: cafeteria to -10 yes, -13 half; kitchen all to -9 yes; fan all
to -6 yes (the ladders, from `mix`, did not reach their edges).

4. **White noise in the air = white noise in the file = the simulator** for all three.
5. **The real noises are 3-6 dB milder live than in `mix`**: most of their power is low
   (a room 400-800 Hz, a fan's blade harmonics), which the laptop's small speaker cuts
   (-14 dB at 0.5 kHz re 1 kHz), so in band they reach the phone flatter, nearer white. A
   limit of the test: a full-range loudspeaker for room noise.
6. **A carrier costs the most live too**: fsk64 ~8 dB against white, fsk256 >= ~12 dB; in
   band and narrow, no speaker softens it. The case for a noise level per tone (ROADMAP 4)
   holds off the simulator.
7. **Speech is bursty**: texts slip through in its pauses below the threshold ("half"
   instead of an edge).
8. During fsk64 + a carrier the app's SSTV detector reported "SSTV PD 160" and drew noise:
   a false VIS on a steady tone (ROADMAP 4).

**Not measured**: the live threshold of the ultra modems; noise from a full-range
loudspeaker.

### E71 A noise level per tone in the M-FSK soft bits (real noise, carriers)

2026-12-19 (ROADMAP 4, after E69 `mix`). Code: `core/phonon-core/src/mfsk.rs`
(`noise_levels`, `soft_bits`); tests `mfsk::tests::noise_kinds` (by hand, ~4 min) and
`carrier_in_band`; E69's `mix` again (`out/hwtest/run32/e69_mix*.json`, the earlier ones
kept as `*_before_e71.json`, not in git).

**Question.** E69: real noise at the same in-band power as white noise costs fsk16 / 64 /
256 5-19 dB, one carrier in band the most. Is it the sync or the soft bits, and does a
noise level per tone take it back without costing white noise anything?

**1. Sync or soft bits** (`noise_kinds`, before the change): short blocks, 10 seeds a point,
2 dB steps; noise of E69's kinds made in the test (white; one carrier drifting +-15 Hz over
a floor 30 dB under the signal; white through a one-pole 500 Hz low pass), scaled to the
in-band power of white noise of the SNR. The real sync (`Live`) and genie timing decode the
same blocks at every point: **the soft bits lose it, not the sync**. 10 / 10 from (dB):
white -6 / -11 / -16, carrier 0 / -1 / 0 (6 / 10 / 16 dB worse), low-passed -4 / -9 / -14
(2 dB worse). A carrier takes the strongest bin of every symbol, so the signal level A^2
was the carrier's: every bit's LLR wrong, not one tone's.

**2. The change** (receiver only): the noise of symbol p, tone s = s2(p) (E60 "local", as
before) times the tone's level, the larger of (a) the colour: the median of y / s2 over the
block and the tones within +-125 Hz, normalised to a median of 1 over the tones; (b) a
narrow line: the tone's median of y / s2 over ~0.5 s (at least 9 symbols) / ln 2, used
where it is 4x (a) (white noise reaches it with probability ~2e-7). The likelihood with a
level per tone, ln I0(2 A |Y_s| / n_s) - A^2 / n_s (the second term was a constant with one
level); A^2 from the tone with the largest y / n, not the largest y.

**3. White noise loses nothing** (genie timing, 100 seeds a point, the same seeds for the
old and the new soft bits; the transition points, old / new blocks of 100):

| first try | long fsk16 -7 | fsk64 -12 | fsk256 -17 | short fsk16 -8 | fsk64 -13 | fsk256 -17.5 |
|---|---|---|---|---|---|---|
| (a) per tone alone, (b), no pooling | 66 / 57 | 38 / 24 | 48 / 32 | 80 / 61 | 49 / 28 | 82 / 51 |
| (a) pooled +-125 Hz, (b) | 66 / 60 | 38 / 35 | 48 / 38 | 80 / 67 | 49 / 38 | 82 / 76 |
| + (b)'s window held inside the block | **66 / 66** | **38 / 36** | **48 / 47** | **80 / 77** | **49 / 47** | **82 / 81** |

Two causes found on the way, each by switching parts off: one tone's median from 72
symbols (short fsk256) is ~17 % off, so (a) pools neighbours; and the running median
padded at the block's ends (as `rolling` does) repeats the first symbol h + 1 times of w,
so a signal tone in the first or last symbols was its own "line" and hid itself (the
larger part of the loss). After both: 835 against 847 decodes over all transition points
(~0.03 dB), every other point equal.

**4. After** (`noise_kinds`): 10 / 10 from white -6 / -11 / -16 (unchanged); carrier
fsk64 and fsk256 10 / 10 down to -21 / -26 dB (the lowest point: a carrier is one lost
tone), fsk16 10 / 10 from -8 dB (genie from -16; below -8 the sync misses half);
low-passed -8 / -13 / -18: **2 dB better than white** (was 2 dB worse), as OFDM gains on
coloured noise.

**5. E69 `mix` again** (the live run 32 texts + the noises, 90 % threshold in dB, before ->
after; set A ~30 min, set B ~20 min):

| noise | fsk16 | fsk64 | fsk256 | narrow-bpsk (unchanged receiver) |
|---|---|---|---|---|
| white | -8.2 -> -8.2 | -12.2 -> -12.2 | -17.0 -> -17.0 | +0.8 -> +0.8 |
| fan | -6.6 -> **-9.1** | +0.4 -> **-13.2** | -12.1 -> **-18.1** | -0.4 |
| speech | -4.4 -> **-8.2** | -4.6 -> **-9.2** | -7.6 -> **-15.4** | -6.6 -> -7.6 |
| cafeteria | -3.2 -> **-9.0** | -7.1 -> **-12.6** | -10.1 -> **-16.0** | -3.2 |
| living room | -2.6 -> **-5.6** | +0.4 -> **-10.6** | -6.3 -> **-14.6** | -1.1 -> +0.4 |
| kitchen | +5.6 -> **+2.4** | -3.1 -> -4.2 | -11.2 -> (flat *) | +4.0 -> (flat *) |
| office | +5.7 -> **+3.8** | -2.1 -> **-4.1** | -9.1 -> -10.6 | +6.6 -> +7.6 |
| washing machine | > +12 -> +11.9 | +6.9 -> +5.9 | -5.6 -> -6.2 | > +12 |
| three carriers | -3.4 -> **-12.1** | -1.2 -> **-19.2** | -1.6 -> **<= -26** | -0.6 |
| one carrier | -0.6 -> **-12.2** | +0.9 -> **<= -26** | +1.4 -> **<= -26** | -0.1 |

| noise (set B) | ultra-fsk16 | ultra-fsk64 | ultra-fsk256 |
|---|---|---|---|
| white | -8.3 -> -8.2 | -12.1 -> -12.2 | -17.0 -> -17.0 |
| rooms (4) | -8.2..-7.1 -> -8.2..-7.1 | -12.0..-9.4 -> -12.0..-9.3 | -16.6..-13.6 -> -17.0..-13.6 |
| washing machine | -4.1 -> -3.6 | -7.6 -> -7.6 | -10.6 -> -10.6 |
| three carriers | -3.0 -> **-12.2** | -0.2 -> (flat *) | +0.4 -> **-23.2** |
| one carrier | +0.8 -> **-14.1** | +3.4 -> **<= -26** | +1.0 -> **<= -26** |

(*) "flat": the decode rate stays at 50-90 % over the whole fine window (fsk256 kitchen
0.33-0.92 over -22..-14 dB, ultra-fsk64 three carriers 0.42-0.92 over -26..-20), so no 90 %
point lies inside it; narrow-bpsk, whose receiver did not change, is flat on kitchen too:
some cuts of the noise fail at any SNR (a loud event), the search's window is too narrow
for such a curve. Not a loss of E71: both are far below their old thresholds where they
pass. Set A's earlier run cut the noise files differently (E69: before memory mapping), so
its rooms carry other cuts: narrow-bpsk, unchanged, moves by up to 1.5 dB (living room,
office, speech): differences under ~1.5 dB on the rooms are not E71's.

**Readings.**
1. **Carriers no longer matter**: one carrier cost fsk64 / fsk256 and the ultra modems 13-19
   dB, now nothing measurable (the floor of the search, -26 dB); fsk16's 125 Hz bins lose a
   whole tone to a carrier, still 4 dB better than white.
2. **Rooms, speech, fan: 2-10 dB back**; fsk256 now within 1-3 dB of white in speech,
   cafeteria, fan, living room; fsk64 better than white in the fan's noise.
3. The ultra band's rooms were nearly white already (E69 8): unchanged, as expected.
4. Left: kitchen / office / washing machine (bursts: dishes, the drum's knocks), where the
   noise changes within a symbol's window; the impulse part is another receiver question
   (ROADMAP 4).
5. White noise loses ~0.03 dB (3); CPU: listening 3.9 ms per second of audio in `measure`
   (3.4 written for E60; the soft bits run only on a candidate's decode).

**Not measured**: E70 way C live again (a carrier from the laptop's right speaker): waits
for the author's go.

### E72 An early M-FSK hint from a block's first Costas arrays

2026-12-19 (ROADMAP 4, the early hint; design agreed with the author the same day: no new
marker on air, the start is the first block's own arrays). Code: `core/phonon-core/src/mfsk.rs`
(`HINT_THRESHOLD`, `Detector::hint_frames`), `stream_mfsk.rs` (`Event::Hint`); measurement
`core/phonon-core/examples/mfsk_hint.rs` (modes noise / signal / corpus / cpu; the corpus
table in `out/e72_corpus.txt`, not in git).

**Question.** The apps' zoom and mode appear only when a whole block has decoded (fsk16 ~2.7
s, fsk64 ~4 s, fsk256 ~13 s short / ~36 s long after the start). The 4 arrays sit at 0, 1/4,
1/2, 3/4 of the block: can the first one, or the first two, say "a block starts here"
early enough, without false hints?

**Method.** Each template scores every frame also with its first 1 / 2 arrays alone (7 / 14
cells, the same capped score as the detector's 28: noise ~1, the cap 13.86) as soon as those
frames are normalised; the best frame of a run above a threshold is a hint, reported 2
symbols after it; for an array's length after a hint, only a better frame makes a new one
(a first version silenced the array's length outright: a false hint in the data just before
the second block's start hid that start, and strong signals were hinted only ~50 %). All
hints above 2.5 were collected and counted at higher thresholds. True = a block of its mode
and kind starts within 2 symbols (signal: the blocks sent; corpus: the blocks decoded).

**1. White noise** (4 h per mode, all 3 modes): maximum 1 array 4.1-4.5, 2 arrays 2.9-3.2.

**2. Signals** (2 blocks back to back, 20 trials a point, offset +-200 Hz, 30 ppm): share of
block starts hinted at score >= 8, by dB over the block's decode threshold:

| | +0 | +3 | +6 |
|---|---|---|---|
| long fsk16 / 64 / 256, 2 arrays | 0 / 8 / 32 % | 38 / 100 / 100 % | 100 % |
| short fsk16 / 64 / 256, 2 arrays | 0 / 2 / 2 % | 0 / 85 / 98 % | 100 % |

1 array: the same within ~10 %. False hints inside these transmissions (the data, the other
kind, the other modes' detectors; 4.74 h): 2 arrays maximum 8.3 (0.2 / h at 8), 1 array
maximum 12.0 (~30-50 / h at 8).

**3. The live corpus** (377 recordings, 12.6 h: E60's 166 + every live test in
`out/hwtest/run*`): 279 recordings with no M-FSK block decoded (4.9 h: speech, music, other
modems): 2 arrays maximum 7.0-7.8 (0 / h at 8), **1 array maximum 10.0-11.4** (up to 18 / h
at 10: speech, the phone's recordings). In the 98 recordings with M-FSK, "false" hints up to
the cap are blocks that did not decode (E70's tests at the threshold).

**4. CPU**: listening (3 modes) 3.7 -> 4.4-4.6 ms per second of audio with the hint.

**Readings.**
1. **The first array alone is no hint** at these thresholds: 2-3 capped hits in its 7 cells
   (a strong data symbol, a speech harmonic) score 8-12, as high as a true start (near its
   cap, at 13.0, it is: E73). A separate start marker
   of one array would have the same statistics; one of two arrays' length would cost air
   time in every transmission (the author: not worth it, the existing arrays work).
2. **The first two arrays at 8.5**: above everything measured that is not a block start
   (7.8 live, 8.3 simulated), every block at 6 dB over its threshold hinted. A hint comes
   ~1/4 block + 7 symbols after the start, plus up to ~2 s of normalisation: fsk16 ~1-3 s
   (little gain), fsk256 short ~4-6 s (was ~13), long ~10-12 s (was ~36).
3. The listener reports a hint only while no transmission is open and outside a finished
   one's tail, once per block (none until the hinted block's end): inside a transmission its
   blocks say more.

**5. The early end** (`mfsk_hint absent`, 40 trials a point, 2 long blocks back to back,
offset +-200 Hz, 30 ppm): the probe's score (the first two arrays, +-2 frames, +-2 half
bins of the offset) where the second block starts and where none follows. A block: minimum
2.00 at 3 dB under fsk16's threshold (2.21 fsk64, 3.14 fsk256), >= 2.85 from 1 dB under,
the cap from ~10 dB over; none: maximum 1.79-2.25, under 1.5 in 78-95 %, under 1.8 in
95-100 %. **ABSENT_SCORE = 1.6**: an early end mid-transmission would split it into two
"done"s (no data lost: an incomplete transmission is no tail, its packets stay in the
memory), a missed one only keeps the old wait. Test: fsk64 cut off after its second block,
0 dB of white noise after: done 4.2 s after the cut (was >= 23.6). Live M-FSK runs 31-34
(56 recordings, 2.2 h, 408 transmissions; `stream_regress`, ABSENT_SCORE 0 against 1.6):
408 the same, 0 different, complete 408 = 408.

**6. The end sound** (the author chose B of 4 candidates, `out/endsound/`, each alone and
after an fsk16 text): 1800 Hz 120 ms, 20 ms quiet, 1200 Hz 160 ms, at the tones' level,
0.1 s after the last block (+0.4 s on air). 20 of them over white noise (clean, 20 dB,
0 dB): no Preamble, Hint or "done" from the stream receiver (every band, M-FSK, the ultra
band) and no start from the SSTV detector with starts without a VIS on
(`no_detector_takes_the_end_sound_for_a_start`).

**7. The apps**: the hint lights the preamble lamp amber, the waterfall's Auto band zooms
to the mode's band, and the status card shows "fsk256 · block in 26 s" (then "decoding the
block…"), gone with the zoom HINT_SLACK_S = 4 s after the block's end if nothing decoded;
from the first block on, "block 3 of 12 · ~4:10 left" (header C, the mode's block length).

**Not measured**: a hint and the early end on a real room's echo (E68: the data's echo
lands on later symbols, the arrays' cells too); live tests of all three.

### E73 The M-FSK hint by tiers: the first array alone for strong signals

2026-12-20 (ROADMAP 4 "the zoom comes late"; the tiers proposed by the author the same
day). Code: `core/phonon-core/src/mfsk.rs` (`HINT1_THRESHOLD`, `HINT_TIERS`, `HintTier`,
`Detector::hint_frames`, `Live::set_hint_tiers`); measurement `mfsk_hint --arrays 1`
(noise / signal / corpus; tables in `out/e73/`, not in git); test
`stream_mfsk::a_strong_block_is_hinted_by_its_first_array`.

**Question.** The author saw the fsk64 zoom "~15 s" after the start. The apps' part (an
empty waterfall after a band change, full only at +12 s) is fixed in `Waterfall.kt`; the
core's hint came 4.9 s after the start (the second array a quarter block in, 2.9 s, plus up
to ~2 s of normalisation). E72 rejected the first array alone at E72's thresholds (up to
10): ordinary sounds score up to 11.4 on it. Its score is capped at 13.86 (all 7 cells at
the cap): does a threshold near the cap separate strong signals from everything else?

**1. False hints of the first array** (an hour, at >= 12 / >= 13; maximum):

| audio | >= 12 | >= 13 | max |
|---|---|---|---|
| white noise, 4 h a mode | 0 | 0 | 4.1-4.5 |
| live corpus without M-FSK (294 recordings, 5.7 h) | 0 | 0 | 11.4 |
| inside simulated M-FSK transmissions (4.75 h): the mode's own data / other modes | 0-4 / 0.8-3.4 | 0 / 0-0.4 | 12.7 / 13.7 |
| live recordings with M-FSK (91, 7.1 h; includes blocks that did not decode) | 0.1-2 | 0-0.7 | 13.86 |

**2. Block starts hinted at >= 13** (20 trials x 2 blocks a point, +-200 Hz, 30 ppm), by dB
over the block's decode threshold: +6 dB: fsk16 long 20 %, short 2 %; fsk64 long 98 %,
short 78 %; fsk256 long 95 %, short 85 %. +12 dB and more: 100 % for all six (median score
13.86, the cap).

**Readings.**
1. **13.0 is a tier of its own**: 1.6 over the strongest ordinary sound (the two arrays'
   8.5 has 0.7 over 7.8, E72), every block from 12 dB over its threshold. False hints inside
   M-FSK transmissions are harmless for the zoom (one band for all three modes) and the
   stream says a hint only while no transmission is open.
2. **The tiers** (both run; the stream says a block's first hint, `stream_mfsk::hint`), SNR
   in 3 kHz: first array >= 13.0 from fsk16 +6 / fsk64 +1 / fsk256 -4 dB; two arrays >= 8.5
   from 0 / -5 / -10 dB; below, the zoom comes with the first decoded block (thresholds
   -6 / -11 / -16 dB). No early sign is possible at the decode threshold: by time t a hint
   has only the symbols heard (7 or 14 of fsk64's ~370, plus the LDPC gain: 14-17 dB less
   energy), and it searches every frame and +-300 Hz.
3. **Timing**: the first array ends 7 symbols in (fsk16 0.06 s, fsk64 0.22 s, fsk256 0.9 s)
   and is reported 2 symbols later, plus up to ~2 s until its normalisation block is
   complete. The test (fsk64 20 dB over its threshold, 100 ms pieces): 0.80 s. The author's
   live fsk64 recordings (run 35, `mfsk_hint zoomlag`): 0.92 / 2.23 / 0.79 s after the
   start (were 4.9 s); the first block decodes 12.2-12.9 s after it. The ~2 s of
   normalisation is the next step (a causal reference, ROADMAP).
4. A false first-array hint of one mode silences the hints of all modes for that block's
   length (`hint_until`); none on ordinary audio at 13.0, so not handled.

**Not measured**: CPU of the second tier (one more 7-cell score per frame, less than E72's
+0.7-0.9 ms a second); a room's echo on the first array.


### E74 Room modems that use the echo: frequency-hopped M-FSK with a noncoherent RAKE

2026-12-20, overnight, the author's mandate ("room modems that work BY the echo, not only
absorb it; decide, log the decisions for an audit"). `python/lab/experiments/e74_room_hop.py`
(results in `out/e74/`, not in git); the core: `mfsk.rs` (Block::Room), DECISIONS B20,
PROTOCOL 19.7.

**Question.** E68 and live run 36 (the phone at the far end of a room) say a room's echo,
not noise, breaks M-FSK: fsk64 26-38 % symbol errors, 61-86 % of them the previous
symbol's tone, only 4-5 dB under the own one. E68 reading 6: summing a tone's energy over
the next symbols (a RAKE) makes plain M-FSK worse, because the echo of symbol n lies under
the next symbols' own tones. Prior art (underwater acoustics, the worst echo channel):
frequency-hopped MFSK (Green & Rice, IEEE JOE 2000), JANUS / STANAG 4748 (FH-BFSK over 13
tone pairs), the WHOI Micro-Modem's FH-FSK: consecutive symbols on disjoint tones, so a
symbol's echo falls where nothing else is sent. Can that echo then be ADDED?

**Method.** "hopM/K": the M-FSK grid (M tones, B / M spacing, T = M / B), symbol n in group
n mod K, log2(M / K) bits; groups interleaved (g + K s, each across the band) or contiguous
(a sub-band of M / K tones, "c"). Receiver: the core's bins; for symbol n, tone s:
sum over d < K of w_d P[n + d, tone], w the echo's power profile measured on 32 pilot
symbols ("norake": w = 1, 0, ...); E68's soft bits; one ldpc12 codeword through the core's
decoder. Channels: measured IRs, laptop speaker -> phone (device included): run 31 touching
/ one room 2-3 m / three rooms (the low probe) and run 30 at 1 m; white noise, SNR in 3 kHz
(average). Run 31's IRs carry the probe's own ~25 dB tilt over 0.5-2.5 kHz (the same in
"touching", whose path is ~flat; uncorrected, a low tone's echo beat a high tone at any
SNR): divided by "touching"'s spectrum (regularised, 0.3-2.8 kHz). 12 blocks a point, 2 dB
steps; threshold = the lowest SNR from which all decode. (The Python receiver lacks the
core's per-tone noise and clock: its absolute dB are ~4 dB pessimistic; the comparison holds.)

**1. Simulation** (`run`, `run2`), threshold dB, touching / 1 m / 2-3 m / three rooms:

| modem | raw bit/s | touching | 1 m | 2-3 m | three rooms |
|---|---|---|---|---|---|
| fsk16 | 500 | -2 | - | - | - |
| fsk64 | 187.5 | -6 | - | - | - |
| fsk256 | 62.5 | -10 | -12 | -6..-10 | - |
| hop16/4c | 250 | -2 | - | +4 | - |
| hop32/4 (interleaved) | 187.5 | -4 | -4 | 0 | - |
| hop32/4c | 187.5 | -4 | -4 | -2 | 0 |
| hop32/8c | 125 | -6 | -4 | -4 | -2 |
| hop64/2c | 156 | -6 | -6 | -4 | 0 |
| hop64/4 (interleaved) | 125 | -6 | -6 | -6 | +6 |
| hop64/4c norake | 125 | -6 | -6 | -4 | -2 |
| **hop64/4c** | 125 | -6 | -6..-8 | -6 | -4 |
| hop64/8c | 94 | -8 | -8 | -6 | -4 |
| hop128/4c | 78 | -8 | -10 | -8 | -8 |
| hop128/8c | 62.5 | -10 | -10 | -8 | -8 |
| **hop256/4c** | 47 | -10 | -12 | -12 | -10 |

Readings: hopping alone removes most of the echo's errors (fsk64 at 2-3 m without noise:
36 % symbol errors, hop64/4c 6 % within its group); the RAKE adds ~2 dB in rooms and costs
nothing on the clean path (the profile measures ~0 there); contiguous groups beat
interleaved ones by 2-10 dB (an echo is a tone cut by the window: its leakage, a sinc, lands
next to its own frequency, i.e. on the next symbol's tones when the groups interleave);
8 ms symbols (SF 4) fail in rooms (the echo outlasts K symbols); K = 8 gains up to 2 dB in
three rooms for 25 % of the rate. Chosen: K = 4 contiguous at SF 6 and 8 (the M-FSK
detectors' sizes): room-fsk64 = hop64/4c, room-fsk256 = hop256/4c.

**2. The room block in the core** (PROTOCOL 19.7): data symbol tones in the group of the
frame position (p mod 4, arrays counted), SF - 2 bits, N = 510 / 340, own Costas arrays
(`e74 costas`: E65's coordinate descent, the long and short sets fixed, 6 starts: at most 4
of 28 cells coincide at any shift; E65's sets: 5), ldpc12 and header C. The receiver: a
third template in the SF 6 / 8 detectors (CPU 4.1 -> 4.6 ms a second of audio, hints on);
frame powers + 3 symbols after; w from the 28 Costas cells (clean: w[1..] < 0.01; a
synthetic room RT60 0.6 s: 0.27, 0.04, 0.01); the RAKE; soft bits on M / 4 tones.
White noise, the real sync (`measure_room`, 10 blocks, offset +-200 Hz, 30 ppm): room-fsk64
10 / 10 from -12 dB (4 / 10 at -13), room-fsk256 from -17 (1 / 10 at -18): 1 dB lower than
the long blocks (a longer block, more energy per bit), ~0.6 dB worse at equal rate.

**3. The core end to end** (`core`: the apps' path, a 100-character text as one block,
transmitter -> IR -> white noise -> the stream receiver fed 0.1 s at a time; 6 trials a
point), threshold dB:

| modem | net bit/s | block | touching | 1 m | 2-3 m | three rooms |
|---|---|---|---|---|---|---|
| fsk64 | 73.4 | 11.8 s | -6 | +8 | - | - |
| fsk256 | 23.9 | 36.2 s | -12 | -10 | -8 | -6 |
| **room-fsk64** | 50.2 | 17.2 s | -8 | -6 | -4 | -4 |
| **room-fsk256** | 18.3 | 47.1 s | -12 | -12 | -10 | -10 |

(RX-46, with the ceiling of 4 below; before it fsk64 failed also on the touching path from
+20 dB and fsk256 through three rooms at every SNR, `out/e74/core.txt`.) In the gain metric
(dB at equal rate): room-fsk64 is the fastest modem that passes a room at all (fsk64 never
does at 2-3 m or through three rooms); against fsk256 it is 2.1x faster (+3.2 dB) and 2-4
dB less robust there: about the same curve (-0.8..+1.2 dB). room-fsk256 is the most robust
in a room: 2-4 dB over fsk256 at 0.77 of its rate (-1.2 dB): +1..+3 dB net in rooms, -1.2
on the clean path. The echo is used, not only survived: the RAKE's ~2 dB is part of it
(section 1).

**4. Found on the way: M-FSK failed on STRONG signals.** The first core run (before the
fix): fsk64 decoded on the touching path from -8 to +18 dB and failed from +20 (3 / 6, then
0); fsk256 at 2-3 m from -10 to +12 and then 1-3 / 6; fsk64 at 1 m only 0..+8 dB. The
blocks were found (hints), not decoded. The echo and a tone's leakage under a steep
response sit 20-35 dB under a strong signal, not in the noise level: a symbol they beat
became a confident wrong decision (LLR at the clamp), which the LDPC cannot undo; at a
weaker signal the noise keeps such decisions soft. Fix (RX-46): the noise level of a tone at
least the symbol's signal / 100 (`MAX_SYMBOL_SNR`, 20 dB) in the likelihood. Ceilings tried
(3 trials each, -6 / 10 / 20 / 30 dB): none 0-3 of 3 at 20-30 dB; 1000: touching fixed, fsk64
at 1 m still 0; 100 and 30: every case 3 / 3, fsk64 at 1 m from 10 dB. Near a threshold a
symbol has ~9 dB (fsk64 at -11 dB in 3 kHz): the ceiling does not act there. Live M-FSK
runs 31-34 (89 recordings, 408 transmissions: touching ladders, noise kinds, ultra):
408 / 408 the same; runs 35-37: 6 / 6 the same; `measure` (white, E60's thresholds): unchanged (long
blocks 10 / 10 at -6 / -11 / -16 dB, 2-3 / 10 one dB lower; short blocks 10 / 10 at -6.5 /
-12 / -17, 7 / 3 / 3 of 10 one dB lower: E60's and E63's numbers).
run 36's far-room fsk64 still decodes nothing (26-38 % symbol errors are beyond the code):
room-fsk64's place.

**Not done / next**: live (run 36's place, then three rooms); a short room block (a text in
~5.5 s on room-fsk64 instead of 17 s); SF 7; K from the profile; the room OFDM modems on
these measurements (ROADMAP 4).

### E75 Plain M-FSK through a room's echo: a sequence estimator (BCJR + PSP)

2026-12-20, the author's question after live runs 38 / 39: every fsk64 symbol is clear on
the waterfall in the far room, why does the receiver fail, and can the echo be used as the
old air modes' "echo absorber" did? `python/lab/experiments/e75_fsk_mlse.py` (live / sim),
`e75_live_tail.py` (run 40's analysis and figures); results `out/e75/`, figures
`out/hwtest/run40/fft_*.png` (not in git); the core: `mfsk.rs` `decode_echo`, DECISIONS
B21, PROTOCOL 19.4.

**1. Question.** Far room (runs 36 / 38 / 39): fsk64 27-38 % symbol errors, ~60 % the
previous symbol's tone. Leaving the previous TRUE tone out (a genie) only reached 20-24 %:
a symbol cannot be judged alone. The echo of n-1 is predictable once n-1 is known, so a
trellis over the previous symbol (M states) explains every row by (x[n-1], x[n]) and makes
the echo evidence FOR x[n-1] (E68's RAKE on plain M-FSK lost because it could not tell whose
tone a bin was).

**2. Model.** Noncoherent: a bin's power y given its expected signal lam and noise N,
ln f = ln I0(2 sqrt(y lam) / N) - lam / N; lam = A at x[n], A w1 at x[n-1], bins that
coincide add; w from the block's Costas cells (19.7's method); Costas positions fixed.
BCJR: forward-backward, symbol posteriors -> Gray bit LLRs -> ldpc12. PSP: the echo two and
three symbols back (w2, w3) from each state's survivor path.

**3. Live, the far room** (9 fsk64 blocks of runs 36 / 38 / 39, the detector's sync):

| receiver | decoded | symbol errors |
|---|---|---|
| symbol by symbol | 1 of 9 | 26-38 % |
| BCJR | 9 of 9 | 14-25 % |
| BCJR + PSP | 9 of 9 | 12-22 % |

**4. Simulation** on E74's measured rooms (12 blocks a point, 30 ppm; Python, ~4 dB more
pessimistic than the core), threshold dB (3 kHz average), "-" = not at any SNR to +30:

| | white | touching | 1 m | 2-3 m | 3 rooms |
|---|---|---|---|---|---|
| fsk64 symbol by symbol | -10 | -6 | - | - | - |
| fsk64 BCJR | -10 | -4 | -2 | +30 | - |
| fsk64 BCJR + PSP | -10 | -6 | -2 | 0 | - |
| fsk64 PSP, w >= 0.1 only | -10 | -6 | -2 | +30 | - |
| fsk256 symbol by symbol | -16 | -10 | -10 | -10 | - |
| fsk256 BCJR / PSP | -16 | -10 | -10 | -10 | -6 |
| fsk16, all (PSP depth 3 / 8 / 16 / 32) | -6 | 0 | - | - | - |

Room modems for comparison (E74, Python): room-fsk64 -8 / -6 / -6..-8 / -6 / -4,
room-fsk256 - / -10 / -12 / -12 / -10. Reading: BCJR + PSP gives plain fsk64 the rooms up
to 2-3 m and fsk256 three rooms; through three rooms fsk64 still needs the room block.
fsk16 gains nothing: its 8 ms symbols' echo outlasts 4 symbols (E74), no memory helps.

**5. The core** (RX-47): `decode_echo` after every plain way fails for a group, the 2 best
candidates with score >= 8 (where echo can matter: ~9 dB over the threshold; live false
candidates <= 6.0, rescued blocks 11.3-13.9), guards A < noise (noise alone "decoded" the
all-zero word) and A w1 < noise (no echo). Max-log passes: SF 6 ~8 ms, SF 8 ~40 ms a try
(the exact log-sum and trying every candidate were too slow: ~130 false candidates in 45 s
of live audio). Checks: `mfsk::tests::measure` (white) unchanged (long 10 / 10 at -6 / -11 /
-16 dB, short -6.5 / -12 / -17); live M-FSK runs 31-34 409 / 409 (408 the same, 1 fsk64
newly decoded), runs 35-39 every earlier decode the same + 8 new (runs 36 / 38 / 39's fsk64
now decode, ~18-19 s after the block's start); listening 5.4 ms CPU a second of audio
(RX-46 4.6 measured another time; not separated from load). The phone (run 40): RX-47 the
same as the PC.

**6. Through three rooms** (live run 40, the far bedroom, 70 % volume): fsk64 fails (core
and phone), room-fsk64 8 % symbol errors and decodes, fsk256 10 %, room-fsk256 1 %,
ultra-fsk64 / -256 decode (in the far small room too, where ultra-fsk16 fails though +14 dB
over the noise in its band). `e75_live_tail.py` on run 40's fsk64 (plain picks):

| measure | symbol errors |
|---|---|
| plain | 36 % (66 % of the errors the previous tone) |
| each tone over its own gain (genie; the gains spread -11..+10 dB) | 49 % |
| the previous 1 / 2 / 3 / 5 / 8 TRUE tones left out (genie) | 27 / 23 / 22 / 25 / 29 % |
| the rise P[n] - P[n-1] | 23 % |
| the window 4 ms earlier / 4-12 ms later; ramp, last 3/4, last 1/2 windows | 40 / 36-41 %; 36-45 % |
| BCJR + PSP with a finer sync (by hand, -2..-3.6 Hz) | 26-27 %, 1 of 3 blocks |

The echo profile from all symbols: -4.6 / -10 / -13 / -19 dB at 1-4 symbols (the Costas
cells measure w1 0.25-0.34). Reading: the tail lasts the whole next symbol, so no window
choice escapes it; one symbol in five is weaker in its window than the background of
earlier tones (dips of the room's response), and even a perfect removal leaves 22 %: fsk64
through three rooms sits at the edge for any receiver. What the eye sees (the author, the
figures: almost every wrong pick is the previous symbol's tone, while the new tone is
plainly there) is the onset of a new line against a fading one, read with the neighbours:
that is what BCJR + PSP does, ~10 points short here.

**7. Turbo equalization** (the same day, `e75_turbo.py`; Douillard et al. 1995): the
BCJR + PSP's extrinsic bit LLRs go to the LDPC, its extrinsic LLRs after 15 iterations come
back (clipped to +-3) as a priori symbol probabilities into the BCJR, up to 10 rounds. The
core returns only the final message, so the LDPC is a numpy sum-product on the core's H
(`ldpc_edges`; ldpc12's 2288 columns: the first 2 Z and the last parity punctured, the
fillers known): with the LLRs scaled it decodes exactly the blocks the core does (12 / 12
live). Found on the way: the model's LLRs are overconfident (wrong bits at |LLR| ~30): the
scale that best explains the true bits is 0.02-0.07 on live runs 36-40 and 0.1-0.3 in E74's
simulated rooms. The core's min-sum is scale-free, an exchange is not: the channel evidence
is multiplied by a temperature, tried in turn 0.3, 0.1, 0.04 (one fixed value lost either the
live or the simulated blocks; the first try, at 0.07 with 25 iterations, made errors grow).

| | BCJR + PSP once | turbo |
|---|---|---|
| live far room (runs 36 / 38 / 39) | 9 / 9 | 9 / 9 |
| live three rooms (run 40) | 1 / 3 | 3 / 3 (26 % -> 13 / 2 / 4 % symbol errors) |
| simulation, threshold dB: white / touching / 1 m / 2-3 m / 3 rooms | -10 / -6 / -2 / 0 / - | -10 / -6 / -4 / 0 (-4 dB: 5 / 12, was 0) / - |

No wrong decode in 900 simulated blocks. Reading: ~2 dB where fsk64 is at its edge in a
room, nothing without echo; run 40's three blocks were also where the temperature 0.04 was
found, so a fresh live recording is the real test. Cost: up to 30 rounds (SF 6: a BCJR ~8 ms
+ the LDPC in the core) only for blocks otherwise lost; off the microphone thread.

**8. Turbo with the core's math** (the same day, before its design for the core;
`e75_turbo.py ... core`): max-log BCJR + PSP (as `decode_echo`) and the core's layered
normalized min-sum (factor 0.75; the numpy copy decides as the core on all 12 live blocks).
The first pass is then already better than E75 7's exact one (1 m -4 dB, was -2), so turbo
has less to add:

| fsk64 | live run 40 (three rooms) | simulation, threshold dB: white / touching / 1 m / 2-3 m / 3 rooms |
|---|---|---|
| once (the core today) | 1 / 3 | -10 / -6 / -4 / 0 / - |
| once, LLRs x 0.3 before the clip to +-50 | 2 / 3 | -10 / **-4** / -4 / 0 / - |
| turbo (0.3 / 0.1 / 0.04, up to 10 rounds each) | 3 / 3 | -10 / -6 / -4 / 0 / - |

Turbo in simulation: no threshold moves; at the edges a few more blocks (touching -8 dB
1 -> 2 of 12, 1 m -6 dB 5 -> 7, 2-3 m -4 dB 0 -> 2, -2 dB 9 -> 10), every rescue at
temperature 0.3 within 6 rounds; no wrong decode in 900. Found on the way: the model's bit
LLRs reach +-430..570 and 70-83 % of them sit beyond `decode_llr`'s clip to +-50, which
erases their reliability; scaling them by 0.3 first rescues run 40's block 2 alone but
loses blocks in simulation (touching -6 dB 12 -> 10): the live overconfidence is larger than
the simulated one (E75 7), and no single factor fits both. Decision (the author, 2026-12-20):
the core unchanged; turbo postponed until a fresh live recording through three rooms (a
quiet flat) shows blocks it rescues, checked offline with `e75_turbo.py live core` first.
Outputs `out/e75/turbo_sim_core_sf6.txt`, `turbo_sim_core_s03_sf6.txt`.

**Not done / next**: turbo in the core (postponed, see 8); the echo
profile from all symbols (decision-directed) instead of the 28 Costas cells; a finer
frequency sync for the estimator; slow echo-resistant OFDM in rooms (postponed, simulations
later: the author); room-ultra modems (postponed); live repeats on audible frequencies in a
quiet flat (run 40's audible part had household noise).

### E76 A false M-FSK hint from a complete file's own repair block

2026-12-22. Code: `core/phonon-core/src/stream_mfsk.rs` (`Repair`, `REPAIR_SCORE`); test
`a_repair_block_is_not_hinted_as_another_start`; measured with `mfsk_hint zoomlag`.

**Seen** (live run 43, PC speaker -> phone): right after an fsk64 file of 3 blocks was
received, the phone said "fsk256 · block in 30 s". Nothing followed.

**Cause.** The file has 2 source packets and 1 repair packet, one a block: it is complete
after block 2, the transmission is done, and the listener looks for starts again while
block 3 still sounds. The tail kept only hints of the SAME kind quiet (another kind is
another transmission: live run 37). Not the microphone or the room (the sent WAV gives it
too), and not the end sound (the same without it). E72 and E73 counted false hints inside
transmissions per hour of audio, not after an early "done".

**How often**: 8 files of 180 random bytes a mode, clean: fsk16 0 of 8, fsk64 8 of 8 (fsk256,
room-fsk64 or room-fsk256, scores 8.5-13.9), fsk256 4 of 8 (room-fsk256, 8.5-9.5). No
threshold separates them: the scores reach the cap.

**Change.** (1) A hint whose start is inside a block already received is dropped. (2) After
a transmission complete before its last block, the early end's probe (E72 5) asks whether
the next block is there; other kinds' hints wait for the answer. There (>= 6): the hints
inside it are dropped and the block after it is asked about. Not there: they are reported.
Probe scores: there 9.7-13.9, none 1.9-2.0 (15 dB in 3 kHz, tests).

**Result**: the same 24 files 0 false hints (were 12), run 43's recording none; an fsk16 text
1 s after a file cut off before its repair block is still hinted. Cost: a transmission of
another M-FSK mode right after a complete one is hinted up to ~1/4 of the old one's block
later (fsk64 ~3 s, fsk256 ~9 s). What is decoded does not change (RX_VERSION stays).

### E77 The echo-resistant M-FSK in the ultra band (simulation)

2026-12-22. Code: `python/lab/experiments/e77_room_ultra.py`; results `out/e77/run.txt`.

**Question**: are room-fsk64 / -fsk256 (E74: hopping + RAKE) worth having at 17-20 kHz too?
**Method**: the audio of room-fsk64 / -fsk256 shifted up by 17 kHz ("u-room"), run 31's
ultrasonic impulse responses, white noise, still or moving +-5 cm at 1 Hz; the unchanged
core's ultra listener decodes it. 3 trials a point, grid 3 dB or coarser; threshold = all 3
decoded from it up, "-" = not even at +30 dB (3 kHz).

| modem | net bit/s | touching | moving | 2-3 m | moving | 3 rooms | moving |
|---|---|---|---|---|---|---|---|
| ultra-fsk16 | 200.7 | -3 | -3 | -3 | -3 | - | - |
| ultra-fsk64 | 73.4 | -9 | -6 | -9 | -3 | 0 | - |
| u-room64 | 50.2 | -9 | -6 | -9 | -6 | **-6** | **-3** |
| ultra-fsk256 | 23.9 | -15 | - | -15 | - | -12 | - |
| u-room256 | 18.3 | -15 | - | -15 | - | -12 | - |

**Reading**: u-room64 gains 6 dB through three rooms over ultra-fsk64 (~4.4 dB at equal
rate), and nothing else decodes there while moving; up to 2-3 m still it gains nothing
(-1.6 dB at equal rate). u-room256 gains nothing anywhere: not worth a modem. The receiver
already decodes the shifted block (only its name says room-fsk64); a modem would need the
transmitter, a new id, the name, PROTOCOL + vector. **Accepted** 2026-12-22 (DECISIONS B24).

### E78 The OFDM modems in rooms: what the echo costs, a timing fault, longer ultra prefixes

2026-12-22. Code: `python/lab/experiments/e78_room_ofdm.py`; results `out/e78/run.txt`,
`prefix.txt`. The core end to end, a 1000-byte file, E74's rooms (run 30 / 31's responses),
3 trials a point unless said (3 kHz, average).

**1. How much echo is late**, energy after the prefix: ultra (16 ms, 12 usable) 2-3 m
-11.9 dB, three rooms -4.0; room (45 ms, 42 usable) 1 m -13.0, 2-3 m -12.2, three rooms -5.8.

**2. What it costs**: the same response with everything after the prefix cut off (the most a
longer prefix or an echo canceller can win). Up to 2-3 m nothing measurable for bpsk / qpsk,
5-10 dB for 16qam. Three rooms: ultra-bpsk +16 -> +6, ultra-qpsk never -> +12, room-qpsk
never -> +25, room-bpsk never either way: the slower modem worse than the faster one, so not
the echo.

**3. The fault** (receiver). Not the frequency offset (a scan of +-2 Hz decodes nothing; the
first suspicion, the preamble's biased estimate, is not even used once the header decodes).
Synthetic noise-like tails cut at 40 ms, inside the prefix, no noise: SNR read by room-bpsk
/ room-qpsk / one delay for the block (bpsk): decay 10 ms 7.3 / 10.5 / 11.6 dB, 20 ms
3.4 / 7.6 / 7.6, 40 ms 1.8 / 7.6 / 9.1; single echoes of -3 dB at 20 or 38 ms cost nothing. It
is the per-symbol timing (DECISIONS B22). Fixed in RX-48 (8 trials a point):

| modem, place | before | RX-48 |
|---|---|---|
| room-bpsk, 1 m | +12 | **+9** |
| room-bpsk, 2-3 m | +9 | +9 |
| room-bpsk, three rooms | never | **+25** |
| room-qpsk, 1 m / 2-3 m | +16 / +12 | +16 / +12 |
| room-qpsk, three rooms | never | **+25** |

Point 2's room rows are from before the fix. Moving +-5 cm at 1 Hz every room OFDM modem
fails at every SNR, before and after (room has no Doppler compensation, ROADMAP 2).

**4. A longer ultra prefix** (a throwaway build; prefix + useful symbol; airtime of the file):

| | airtime bpsk / qpsk | bpsk 3 rooms | qpsk 3 rooms | bpsk 2-3 m moving | qpsk 2-3 m moving |
|---|---|---|---|---|---|
| 16 + 40 ms (today) | 19.5 / 12.0 s | +16 | never | +9 | +12 |
| 32 + 40 ms | 23.9 / 14.2 s | +16 | +16 | +9 | +12 |
| 32 + 80 ms | 19.7 / 12.0 s | +9 | +16 | +12 | +12 |
| 45 + 80 ms | 21.5 / 12.9 s | **+6** | +16 | +12 | +12 |

At 2-3 m still all four are equal for bpsk (+6) and qpsk (+9). ultra-16qam gains 5 dB at
2-3 m (+25 -> +20) with any longer prefix and never decodes through three rooms. 32 + 80 ms
costs no airtime: the price is ~3 dB on a moving phone for bpsk (carriers 12.5 Hz apart
instead of 25). **Accepted** as separate modems 2026-12-22 (DECISIONS B24, E80).

### E79 Faults looked for in the air, ultra and narrow OFDM

2026-12-22 (the author: "maybe you find faults in the ultrasonic OFDM? and in the usual air",
"narrow too"). The core end to end, no noise unless said, synthetic rooms: Gaussian taps
with amplitude decay tau, cut at L ms; 3 rooms a case; then the live recordings.

**1. Found: the window behind the first arrivals.** Echo wholly inside air's 20 ms prefix,
yet air-64qam / -256qam lost every block in some rooms, the SNR read 9-13 dB below a flat
channel's. The same block with the window moved earlier (samples; SNR read / codewords):

| air-64qam, room | 0 | 96 | 192 | 384 | 576 | 768 |
|---|---|---|---|---|---|---|
| flat | 22.5 / 100 % | 22.5 / 100 | 22.5 / 100 | 22.5 / 100 | 22.6 / 100 | 22.6 / 100 |
| tau 8, L 15 ms, room 2 | 13.5 / 21 | 19.9 / 100 | 22.4 / 100 | 22.4 / 100 | 20.9 / 100 | 18.7 / 100 |
| tau 20, L 15 ms, room 1 | 12.0 / 0 | 18.6 / 100 | 21.5 / 100 | 22.4 / 100 | 20.2 / 100 | 16.6 / 3 |
| tau 20, L 15 ms, room 2 | 11.0 / 0 | 13.5 / 28 | 19.2 / 100 | 22.4 / 100 | 22.2 / 100 | 18.7 / 100 |

ultra-16qam has it more rarely (1 room of 3 at tau 20, L 15: 10.2 dB / 0 % -> 16.9 at 384).
narrow does not: its window is in the middle already, any move loses.

**2. Not for every block.** The live recordings with a failure (43): complete 96 / 89 / 84 with
the window 0 / 192 / 384 earlier. Mean change of the SNR read at 384: air-4096qam -0.75 dB,
air-256qam -1.8, narrow-* -10 and worse; best single cases +2.0 (air-1024qam-lo64), +2.3
(ultra-64qam). So a second try after a failure (DECISIONS B23): all 6 air-64qam / -256qam
cases with L 15 that lost blocks decode whole, the flat ones unchanged.

**3. Not faults.** Channel averaging over +-4 symbols (ultra, narrow): +-12 and +-32 move no
threshold in a measured room or in white noise, and lose on HF (narrow-qpsk at +6 dB, CCIR
moderate 6 of 6 -> 4 -> 0; poor 4 -> 0 -> 0). ultra's threshold at 2-3 m (bpsk +5, qpsk +9)
against a flat channel (0, +3): the header and the preamble decode well below it, the
codewords fail at the SNR the code needs: the room's notches, not the receiver. What remains
of ultra in rooms is the late echo (E78): a longer prefix.

### E80 The ultra-room modems in measured rooms

2026-12-22. Code: `python/lab/experiments/e80_ultra_room.py`; results `out/e80/run.txt`. The
core end to end with RX-49's second window, run 31's ultrasonic responses, 3 kHz, average.

**1. The prefix again** (4 trials a point; prefix + useful symbol; the 1000-byte file):

| | airtime bpsk / qpsk | bpsk 3 rooms +6 / +9 / +12 | qpsk 3 rooms +12 / +16 / +25 | bpsk 2-3 m moving +9 | 16qam 2-3 m +20 |
|---|---|---|---|---|---|
| 16 + 40 ms (ultra) | 21.2 / 13.7 s | 0 / 2 / 4 | 0 / 0 / 1 | 4 | 1 |
| 24 + 80 | 20.3 / 13.1 | 1 / 4 / 4 | 1 / 4 / 4 | 1 | 4 |
| **32 + 80** | 21.4 / 13.7 | 3 / 4 / 4 | 4 / 4 / 4 | 1 | 4 |
| 40 + 80 | 22.5 / 14.2 | 3 / 4 / 4 | 4 / 4 / 4 | 1 | 4 |
| 45 + 80 | 23.2 / 14.6 | 4 / 4 / 4 | 4 / 4 / 4 | 1 | 4 |

(The airtimes include 1.7 s of silence around.) Window 192 or 384 samples into the prefix: equal within the trials; 192 kept.

**2. The final modems** (6 trials a point; the lowest SNR of the grid from which all decode):

| | touching | moving | 2-3 m | moving | 3 rooms | moving |
|---|---|---|---|---|---|---|
| ultra-bpsk | <= +3 | +12 | +6 | +9 | +16 | never |
| ultra-room-bpsk | <= +3 | +12 | +6 | +12 | **+9** | never |
| ultra-qpsk | +9 | +16 | +9 | +12 | never | never |
| ultra-room-qpsk | +9 | +12 | +9 | +12 | **+12** | never |
| ultra-16qam | <= +16 | <= +20 | +25 | never | never | never |
| ultra-room-16qam | <= +16 | <= +20 | **+20** | never | never | never |
| ultra-fsk64 | -9 | -6 | -9 | -3 | 0 | never up to +6 |
| ultra-room-fsk64 | -9 | -6 | -9 | -6 | **-6** | **-3** |

One set of responses from one flat, simulated noise: live runs decide.

### E81 A segment's first block: a noisy channel estimate

2026-12-22, from the author's memory of "the first wrong bits" (M8: the first two blocks of a
room-16qam segment 13 % wrong bits, 1.6-3 % later; the reason was left open).

**1. Seen.** 66 live recordings, a block's SNR and lost codewords by its place in the segment:
air and ultra: the first block no worse than the later ones. narrow: 56 % of the first
blocks' codewords lost, 25-35 % of the later ones'. Segment by segment it is narrow-1024qam (runs 26,
27; 25-27 dB read): first block 0, 0, 2, 0, 0 of 8 codewords in the 5 segments, later ones 7-8,
the SNR the same.

**2. Cause.** The same recordings with another channel average (first block of the first four
segments listed, of 8):

| +-4 (today) | +-8 | +-16 | +-40 |
|---|---|---|---|
| 0, 0, 2, 0 | 7, 6, 6, 2 | 7, 8, 8, 8 | 7, 8, 8, 8 |

Later blocks have the earlier ones' channel added (`with_prior`), the first has only its own. In
white noise on a flat channel the first block is as good as the others (the estimate is
averaged over neighbouring carriers too); with an echo of 2.5 ms at half amplitude, 27 dB: 18 of 32
codewords of the first blocks, 31 with the second try.

**3. The second try (RX-51, B25).** All 66 recordings, 216 transmissions: 18 better
(narrow-1024qam complete 8 packets sooner twice; ultra-bpsk lost codewords 4 -> 1), 2 complete at one
symbol more, 2 worse by 1-2 symbols (ultra-64qam, both far from complete), 125 = 125 complete.
The receiver's time on 8 of the failing recordings: 170 -> 171 s. HF (narrow bpsk / qpsk / 16qam, CCIR good / moderate / poor, 10
trials a point): equal. Thresholds of a whole transmission in white noise: ~0.3 dB better at
1024 / 4096QAM (the repair packets had covered the first block).

### E82 How a loss of sensitivity is noticed

2026-12-22, step 1 of the fixes after the December audit: the measure before the receiver is changed.

**1. What the checks missed.** Deliberate faults, one at a time. The live corpus: 141 of its 154
transmissions with an LDPC code used the retired codes, none was M-FSK; the recordings filed in
`out/hwtest/runN` since run 24 were in no regression. `compare` looked at complete / objects /
symbols: an SNR read 3 dB high and a lost-codeword counter stuck at 0 both gave "0 different". A loss of
0.5 dB in one modem could pass every test. 58 of the 80 simulated "fades" never hit the signal.

**2. The recordings.** 290 files (166 before, 3 of them copies), 516 transmissions, 411 complete; those of
the old corpus are the same as before to the codeword. 126 give no transmission (background, SSTV,
formats of November, false starts): a check for false alarms. The one recording of 2.7 h goes in parts of 20
minutes: it alone kept the run at 9 min.

**3. What `compare` fails on**: fewer complete, codewords lost +3 % (and 20), the SNR off by 0.1 dB, a counter that
falls though nothing was received differently. On 49 recordings:

| fault | lost, first pass | after the second | verdict |
|---|---|---|---|
| 0.005 dB of extra noise (= nothing) | +0.5 % | +1.2 % | OK |
| 0.5 dB | +76 % | +164 % | FAIL |
| filler bits' LLR 1000 -> 1 | +10 % | +53 % | FAIL |
| SNR read 3 dB high | 0 | 0 | FAIL (SNR) |
| no second pass | +7 % | x6 | FAIL |
| `codewords_failed` always 0 | 0 | -100 % | FAIL (counter) |

Transmissions whose first pass loses over half are summed apart: a dozen of them hold two thirds of all the lost
codewords.

**4. `margin quick`**: 104 cases (32 OFDM modems in noise, with an echo of 2.5 ms, with a later one of
3.7-17.7 ms by profile; M-FSK blocks) where ~2/3 of the codewords decode; the SNRs found on other noise. All SNRs lower
by 0.02 dB: OFDM -2.7 %, no modem over its limit (25 %, the sum 8 %): OK. By 0.25 dB: -34 %, 0.5 dB: -64 %,
31 of the 32 modems and all three M-FSK over the limit.

**5. `margin db`**, the receiver RX-51, SNR (3 kHz, average) at 10 % codewords lost after the second pass:

| modem | still | echo | moving |
|---|---|---|---|
| narrow-bpsk | -2.66 | -1.62 |  |
| narrow-qpsk | 0.54 | 1.59 |  |
| narrow-16qam | 7.97 | 9.61 |  |
| narrow-64qam | 13.56 | 15.48 |  |
| narrow-256qam | 18.52 | 20.44 |  |
| narrow-1024qam | 22.32 | 24.61 |  |
| narrow-4096qam | 26.87 | 29.03 |  |
| room-bpsk | 1.08 | 2.09 |  |
| room-qpsk | 4.32 | 5.46 |  |
| room-16qam | 12.21 | 14.45 |  |
| room-64qam | 17.12 | 18.95 |  |
| room-256qam | 22.44 | 24.28 |  |
| room-1024qam | 27.82 | 30.32 |  |
| room-4096qam | 34.77 | 41.59 |  |
| air-bpsk | 7.70 | 8.59 | 9.24 |
| air-qpsk | 10.44 | 14.22 | 10.76 |
| air-16qam | 17.89 | 20.51 | 17.95 |
| air-64qam | 23.10 | 25.36 | 23.14 |
| air-256qam | 27.89 | 30.40 | 28.00 |
| air-1024qam-lo64 | 32.05 | 34.36 | 32.35 |
| air-1024qam | 32.35 | 34.59 | 32.64 |
| air-4096qam | 37.30 | 40.32 | 38.60 |
| ultra-bpsk | -1.28 | -0.11 | 12.02 |
| ultra-qpsk | 1.92 | 3.16 | 12.01 |
| ultra-16qam | 9.95 | 11.72 | 12.61 |
| ultra-64qam | 15.26 | 17.42 | 15.27 |
| ultra-256qam | 19.53 | 21.64 | 19.54 |
| ultra-1024qam | 24.08 | 26.72 | 24.10 |
| ultra-4096qam | 28.98 | 31.88 | 29.11 |
| ultra-room-bpsk | -1.27 | -0.13 | 14.12 |
| ultra-room-qpsk | 1.98 | 3.13 | 14.11 |
| ultra-room-16qam | 10.26 | 11.83 | 12.61 |
| fsk256 | -16.60 | -14.99 |  |
| fsk64 | -11.49 | -9.71 |  |
| fsk16 | -6.70 | -4.75 |  |
| fsk4 | -5.37 | -2.32 |  |

The still column repeats the audit's own measurement (air-1024qam 32.27, air-16qam 17.92, narrow-qpsk ~0.5).
The echo (2.5 ms, 0.6 of the direct sound) costs 1-3 dB, air-qpsk 3.8 and room-4096qam 6.8; the motion (+-5 cm
at 1 Hz) under 0.4 dB for most dense modems (air-4096qam 1.3), 10-15 dB for bpsk and qpsk of ultra and ultra-room (the
Doppler pilot's gate opens only at 12-14 dB). The whole table: ~50 min on 16 threads; a step measures only its
modems.

**6. Seen on the way, not fixed here** (each a matter of the receiver):
- room-256 / 1024 / 4096qam with an echo of 13.3 ms: not one codeword of a short transmission decodes, 28 dB above
  the mark too; room-64qam needs 13 dB more than without it.
- room-256qam in plain noise loses codewords again above its threshold: 0.5 % at 23.1 dB, 6.8 % at 24.3, 0.3 % at 25.2.
  air-qpsk with the echo stays at 10-13 % from 12.3 to 14.1 dB.

### E83 The soft bits' weights

2026-12-23, step 5 of the fixes after the December audit (a1-1, a1-2, a1-3, a1-8, a5-13), receiver only. Every change
was built behind a switch and measured alone and together, before it was written.

**1. Margin.** `margin quick`: OFDM 2199 -> 2786 codewords of 3882, M-FSK 222 = 222. Its standard noise set and
three others (104 cases each): 91 better, 13 the same, none worse on those three (7704 -> 9331 of 11614). It plays at
the transmitter's own level (rms ~0.3): most of the gain is the filler bits' and is there for a cable, not for a
microphone (the cases at 1/30 of the level do not change).
`margin db` (rms 0.03, a microphone), the SNR at 10 % codewords lost, RX-51 -> RX-55:

| modem | still | echo | moving |
|---|---|---|---|
| air-1024qam-lo64 | 32.05 -> 31.64 | 34.36 -> 33.93 | 32.35 -> 31.88 |
| air-1024qam | 32.35 -> 32.34 | 34.59 -> 34.57 | 32.64 = |
| room-256qam | 22.44 = | 24.28 -> 24.23 | |
| narrow-4096qam | 26.87 -> 26.86 | 29.03 = | |
| narrow-64 / 256 / 1024qam, room-64qam, room-4096qam | = | = | |

At a cable's level (rms 0.25), with the echo: room-256qam +0.92 dB; room-4096qam, which lost 15-60 % at every SNR,
reaches 2 %.

**2. The whistle's limit is a trade.** A carrier over 4 x the median of its window keeps its own noise: so the rule
began. `margin quick` said no loss, `margin db` -0.03 dB in one case. On four other noise sets (128 codewords a case):

| | RX-54 | limit 4 | limit 10 |
|---|---|---|---|
| narrow-4096qam, late echo | 73 | 53 | 73 |
| narrow-1024qam, late echo | 93 | 81 | 93 |
| narrow-4096qam, short echo | 67 | 73 | 67 |
| narrow-1024qam, short echo | 65 | 80 | 65 |
| the other 15 narrow cases | | = | = |
| recordings: complete, of 515 | 411 | 414 | 412 |

It is not chance (a carrier has 6 - 16 pilot looks; a limit by the chi-square law of its looks does what 4 does): an
echo makes some carriers truly 4 - 10 times noisier. Taken: 10, with which nothing loses and the tone is found as well.
One noise set does not prove "no loss" for a dense modem.

| a tone at 1230 Hz, first pass | RX-54 | RX-55 |
|---|---|---|
| narrow-64qam, 16 dB, tone -15 dB | 77 of 128, 0 of 4 complete | 128, 4 of 4 |
| narrow-1024qam, 26 dB, tone -20 dB | 78 of 224, 0 of 4 | 224, 4 of 4 |
| narrow-4096qam, 31 dB, tone -25 dB | 162 of 256, 0 of 4 | 255, 4 of 4 |

**3. A repeat at another volume** (narrow-qpsk at -1.2 dB, never complete alone; the second copy +-10 dB at the same
SNR): 0 -> complete. **A short room-64qam block** in an echo of 13.3 ms, 14 dB above its mark: 0 -> 4 of 4
codewords. This was also the "isolated short block never decodes" of E37.

**4. Recordings and simulations.** 290 recordings against live_rx54: complete 411 -> 412 of 515, codewords
lost in the first pass 5615 -> 4598 (-18 %), after the second 3158 -> 2625; 501 transmissions the same, 14 different. air-1024qam-lo64 1445 -> 954 lost.
One is worse, by one codeword (air-4096qam, 288 -> 289 of ~320 lost, incomplete either way: the median of point 3). One
is gone from the list: a picture sent three times is now complete after the second, so the third is a repeat.
Simulations: 320 cases, complete 237 -> 239, first pass lost 14861 -> 14418 codewords; none of the modems clearly worse (air-1024qam -313,
room-16qam -35, ultra-64qam -27, narrow-qpsk -11, air-16qam +6).

**5. E82 point 6, room-256 / 1024 / 4096qam in an echo of 13.3 ms**: the cause is the transmitter's default depth
of 4: blocks of 3-4 symbols, no longer than the pilots' period, so the turn of the phase between symbols cannot be
measured. At depth 8 (and 12, 16) 4 of 4 transmissions complete, at 4 none (SNR 38 / 44 / 50 dB). The depth is in
the header: another default, no format change (ROADMAP).

**6. E82 point 6, room-256qam's second loss above its threshold**: gone, in noise and with the echo (codewords lost of 800):

| SNR, still | 22.8 | 23.1 | 23.7 | 24.3 | 24.9 | 25.2 |
|---|---|---|---|---|---|---|
| RX-54 | 24 | 4 | 10 | 54 | 6 | 2 |
| RX-55 | 23 | 4 | 1 | 0 | 0 | 0 |

So its SNR at 2 % lost is 24.72 -> 22.86 dB, with the echo 26.24 -> 24.61.

### E84 A foreign tone near 7 kHz

2026-12-23, audit a1-7. Complete transmissions of 4 (12 s each, 30 ppm; narrow-qpsk and fsk4 at 6 dB, the others at 20),
a steady tone at the given level under the signal. "Part 1" = the delay stands still from the first segment on;
"part 2" = the band also made again from the preamble; "all" = also an unreadable header read from the raw audio.

| | RX-56 | part 1 | parts 1 + 2 | all (RX-57) |
|---|---|---|---|---|
| narrow-qpsk, 7030 Hz, -20 dB | 0 | 0 | 4 | 4 |
| narrow-qpsk, 7010 Hz, -10 dB | 0 | 4 | 4 | 4 |
| narrow-64qam, 7030 Hz, -20 dB | 0 | 0 | 0 | 4 |
| fsk4, 7030 Hz, -10 dB | 0 | 0 | 4 | 4 |
| room-16qam, 7030 / 6950 Hz, -20 dB | 0 / 0 | | | 4 / 4 |
| room-16qam, 7010 Hz, -10 dB | 0 | | | 4 |
| no tone, each modem | 4 | 4 | 4 | 4 |

The columns before the last are from the trial (narrow-qpsk there at a lower SNR). The delay must be let go again: left
standing after the transmission, the next air-16qam from a moving phone was lost (a test holds it).

### E85 room-256 / 1024 / 4096qam with blocks of 8 codewords

2026-12-23, step 7 of the fixes after the December audit; the cause is E83 point 5. The transmitter only (TX-28), the
receiver is RX-57. `margin db`, dB in 3 kHz, depth 4 -> 8:

| | 10 % of codewords lost | 2 % lost |
|---|---|---|
| room-256qam, noise | 22.44 -> 21.39 | 22.86 -> 21.63 |
| room-256qam, echo | 24.23 -> 23.43 | 24.61 -> 23.78 |
| room-1024qam, noise | 27.81 -> 26.29 | 28.37 -> 26.60 |
| room-1024qam, echo | 30.31 -> 28.15 | 30.82 -> 28.54 |
| room-4096qam, noise | 34.77 -> 31.08 | 35.70 -> 31.49 |
| room-4096qam, echo | 41.59 -> 33.32 | 45.99 -> 33.85 |

The late echo (13.3 ms, 0.6 of the level), first pass, three noise sets: 100 % of the codewords lost at depth 4 (256qam at
28 dB, 1024qam at 33, 4096qam at 40), 2 / 0 / 2 % at depth 8. In 58 points of SNR and path depth 8 is nowhere worse.

| airtime, depth 4 -> 8 | 256qam | 1024qam | 4096qam |
|---|---|---|---|
| 100 kB | 94.0 -> 83.4 s | 71.9 -> 72.3 | 71.9 -> 59.9 |
| 10 kB | 12.1 -> 10.9 | 9.8 = | 9.8 -> 8.7 |
| a short text | 3.56 -> 3.94 | 3.44 -> 3.81 | 3.44 -> 3.69 |

(A block is filled up to a whole symbol: at depth 4 4096QAM was no faster than 1024QAM.)

`margin quick` on the SNRs calibrated for depth 4: 1024qam 41 -> 48 codewords, 4096qam 41 -> 47, 256qam 38 = 38, every
other modem the same. Calibrated anew for the three, with the late echo now among their cases, it notices a loss of 0.5 dB
in each (-43 / -62 / -47 % of the codewords).

**The price: dropouts.** 0.3 s of silence, 0.2 a second, 10 kB with 10 % repair: the first pass brings enough packets in
35 of 75 transmissions at depth 4, in 28 at depth 8 (256qam 12 -> 8, 1024qam 12 -> 10, 4096qam 11 -> 10, of 25 each). Few
trials: the direction agrees with D3, the size is not exact.

**room-64qam**, measured too: depth 8 is 9 % shorter and ~0.5 dB better, but 14 -> 8 of 25 with the same dropouts, and
since RX-55 it works in the late echo at depth 4: left at 4.

### E86 Which number shows an M-FSK block's margin

(2026-12-23; found by the author in live run 44: "the blocks' colour does not show how hard the LDPC worked".) Every
M-FSK packet was given margin class 0 since the modems came (26e395d), so the strip was all green and the advice line
said "100 % easily: a faster modem would do" at any noise. E34 answered the question for the OFDM modems only.

Every M-FSK block (fsk16 / 64 / 256 long and short, room-fsk64 / 256) through `mfsk::Live`, 9 noises each, three paths
(white noise; a mild room, RT60 0.3 s with 30 % of the energy late; a strong one, 0.6 s with 60 %). One noise, scaled in
0.5-1 dB steps: a block's margin = its SNR less the lowest SNR it still decodes at. Classes: under 1 dB, 1 - 3.5, 4 and
more; "right" = the mean of the three classes' shares.

| rule | right | two classes wrong |
|---|---|---|
| **LDPC iterations <= 2 / <= 4 / more** | **73 %** | 4 % |
| wrong hard bits <= 4 % / <= 11 % | 69 % | 4 % |
| wrong symbols <= 10 % / <= 21 % | 67 % | 5 % |
| wrong hard bits, limits of its own for each of the 8 blocks | 74 % | 2.5 % |

| margin left (iterations rule) | told easily | some margin | at the edge |
|---|---|---|---|
| under 1 dB | 0 | 8 % | 92 % |
| 1 - 3.5 dB | 30 % | 50 % | 20 % |
| 4 dB and more | 78 % | 15 % | 8 % |

1. Wrong symbols, the number on the symbol map, mislead: at 1 - 1.5 dB of margin a long or room block has 11 - 13 % of
   them in white noise and 20 - 31 % in the strong room. The iterations stay at 3 - 8.
2. OFDM is the other way round (E34: corrected bytes better than iterations, which knew three states only): its rule stays.
3. Real recordings (runs 40 and 44, white noise added): under 1 dB left, 72 receptions: none "easily", 90 % "at the edge".
4. "At the edge" may also be the echo's doing: ultra-fsk64 through three rooms (run 44) needed 4 - 36 iterations though it
   stood 3 - 6 dB more noise; ultra-room-fsk64 in the same place 2 iterations, 5.5 - 8 dB.

Done: `rx::mfsk_margin_class`; a packet found by the look back (`RxState::merge_from`) tells no margin, as the packets
kept from an earlier transmission do not: green in the strip, not counted in the advice. Display only: nothing on air, nothing in
what is decoded.

### E87 The channel estimated cell by cell

2026-12-23, step (1) of the order after live run 44. The receiver only (RX-58; the transmitter stays TX-28). What it does:
DECISIONS B29, PROTOCOL 15 point 3.

**1. Where a moving phone's dB went.** Run 44's recordings, every sent cell known: the SNR if the channel of each symbol
were known (an echo tail to 60 ms allowed), dB, against 5-13 dB a block that RX-57 read moving:

| kHz | still | moving |
|---|---|---|
| 0.3-11 | 19-26 | 19-27 |
| 11-14 | 27 | 22-24 |
| 14-17 | 27-28 | 18-20 |
| 17-20 | 28 | 15-16 |

So most of the loss was the estimate; the rest, above 14 kHz, is motion inside the 80 ms symbol. Plain averages over +-6 .. 0
symbols instead of +-12 did not help, still or moving.

**2. Run 44 again** (the whole receiver):

| | RX-57 | RX-58 |
|---|---|---|
| moving, air-64qam | 4 of 128 codewords, not received | 100, **received** (3 packets to spare) |
| moving, air-16qam | 22 of 96 lost | 0 of 72 |
| moving, air-1024qam-lo64 | nothing | nothing |
| still, air-1024qam-lo64 | 239 of 257 packets, not received | 328, **received** |

Noise added to the same recordings, SNR at which half of the codewords decode (measured with the prototype): moving 16QAM
36 -> 31.3 dB, QPSK 23 -> 21.2; still 64QAM 33.9 -> 32.9, 16QAM 27.7 -> 26.6, QPSK 18.4 -> 18.0.

**3. Thresholds** (`margin db`, dB in 3 kHz at 10 % of codewords lost, RX-51 / RX-55 -> RX-58). "Hand" is new: a room whose
echoes (20 % of the energy, 8 ms) come from all sides, the phone swinging +-1.35 cm once a second, so the paths move
APART (`channel::hand_in_a_room`; "moving" changes one delay for all of them, which the pilot undoes whole):

| | still | echo | moving | hand |
|---|---|---|---|---|
| air-bpsk | 7.70 -> 7.50 | 8.59 -> 8.21 | 9.24 -> 8.65 | 9.00 -> 8.75 |
| air-qpsk | 10.44 -> 10.28 | 14.22 -> 11.90 | 10.76 -> 10.53 | 12.52 -> 12.06 |
| air-16qam | 17.89 -> 17.78 | 20.51 -> 20.43 | 17.95 -> 17.79 | 29.67 -> **23.07** |
| air-64qam | 23.10 -> 23.00 | 25.36 -> 25.24 | 23.14 -> 23.04 | none |
| air-256qam | 27.89 -> 27.81 | 30.40 -> 30.25 | 28.00 -> 27.92 | none |
| air-1024qam | 32.34 -> 32.30 | 34.57 -> 34.30 | 32.64 -> 32.56 | none |
| air-1024qam-lo64 | 31.64 -> 31.60 | 33.93 -> 33.68 | 31.88 -> 31.82 | none |
| air-4096qam | 37.30 -> 37.29 | 40.32 -> 39.56 | 38.60 -> 38.01 | none |
| ultra-bpsk | -1.28 -> -1.31 | -0.11 -> -0.15 | 12.02 -> 12.02 | 0.37 -> 0.23 |
| ultra-qpsk | 1.92 -> 1.89 | 3.16 -> 3.09 | 12.01 -> 12.01 | 4.31 -> 3.96 |
| ultra-16qam | 9.95 -> 9.94 | 11.72 -> 11.65 | 12.61 -> 12.61 | none -> 20.50 |
| ultra-64qam | 15.26 -> 15.23 | 17.42 -> 17.36 | 15.27 -> 15.24 | none |
| ultra-256qam | 19.53 -> 19.52 | 21.64 -> 21.51 | 19.54 -> 19.53 | none |
| ultra-1024qam | 24.08 -> 24.09 | 26.72 -> 26.06 | 24.10 -> 24.10 | none |
| ultra-4096qam | 28.98 -> 28.95 | 31.88 -> 31.23 | 29.11 -> 29.06 | none |
| ultra-room-bpsk | -1.27 -> -1.40 | -0.13 -> -0.23 | 14.12 -> 14.12 | 0.29 -> 0.22 |
| ultra-room-qpsk | 1.98 -> 1.84 | 3.13 -> 3.01 | 14.11 -> 14.11 | 4.34 -> 4.16 |
| ultra-room-16qam | 10.26 -> 10.17 | 11.83 -> 11.77 | 12.61 -> 12.61 | none |

| | still | echo |
|---|---|---|
| narrow-bpsk | -2.66 -> -2.70 | -1.62 -> -1.64 |
| narrow-qpsk | 0.54 -> 0.50 | 1.59 -> 1.57 |
| narrow-16qam | 7.97 -> 7.96 | 9.61 -> 9.54 |
| narrow-64qam | 13.56 -> 13.53 | 15.48 -> 15.46 |
| narrow-256qam | 18.52 -> 18.44 | 20.44 -> 20.43 |
| narrow-1024qam | 22.32 -> 22.27 | 24.61 -> 23.78 |
| narrow-4096qam | 26.86 -> 26.81 | 29.03 -> 28.29 |
| room-bpsk | 1.08 -> 0.98 | 2.09 -> 1.99 |
| room-qpsk | 4.32 -> 4.20 | 5.46 -> 5.34 |
| room-16qam | 12.21 -> 12.10 | 14.45 -> 14.38 |
| room-64qam | 17.12 -> 17.03 | 18.95 -> 18.86 |
| room-256qam | 21.39 -> 21.37 | 23.43 -> 23.37 |
| room-1024qam | 26.29 -> 26.27 | 28.15 -> 27.99 |
| room-4096qam | 31.08 -> 31.07 | 33.32 -> 33.02 |

82 cases compared with the newest measurement of each (`db_rx51`, `db_rx55`, `db_tx28`; the last for room-256 / 1024 / 4096qam, whose blocks
changed with TX-28): none loses (the least: ultra-1024qam still, -0.01 dB, within its scatter). `ultra` moving stands
where it stood: its Doppler tracker, not the channel's estimate, fails there. ultra-16qam in a hand decodes now, from 20.5 dB.
The old "hand" numbers are of RX-57 with this path added.

**4. Recordings and simulations.** The live corpus against live_rx55: complete 412 -> 419, codewords lost in the first
pass 4534 -> 1834 (-60 %), after the second 2625 -> 1674; air-1024qam 570 -> 34, air-4096qam 2634 -> 879. 429
transmissions the same, 85 different. One "lost" of run 29 is a repeat: its first copy is received now. The SNR
shown reads +0.29 dB higher (it is the smaller of the pilots' and the decided symbols', and the latter are cleaner):
`compare` calls that a FAIL, nothing decoded depends on it. Simulations with dropouts: complete 239 -> 240, first pass
12881 -> 12215 lost. HF (Watterson, prototype): narrow-64qam "poor" at 26 dB 8 -> 78 % of the codewords, narrow-16qam
at 17 dB 64 -> 92 %.

**5. The far pilots.** The first version took the pilots up to 6 symbols away for everything, and `margin db` showed
small losses, in the echo only (narrow-256qam 0.11 dB, ultra-bpsk 0.06, narrow-64qam 0.05, narrow-qpsk 0.03-0.08). Each
block decoded once at its true place, codewords lost (2.5 ms echo, still):

| | plain +-16 (B25) | Wiener +-6 | Wiener, own carriers to +-16 |
|---|---|---|---|
| narrow-qpsk, 1.6 dB, of 1120 | 195 | 309 | **172** |
| narrow-64qam, 15.5 dB, of 2688 | 570 | 724 | **447** |
| narrow-256qam, 20.6 dB, of 2912 | 565 | 677 | **399** |
| narrow-16qam, a hand, 14 dB, of 2016 | 260 | 249 | **95** |

So a block of 31 symbols and more threw good pilots away, and the old receiver, which kept the long average for the segment
once it helped, was ahead. The likeness is judged over 21 symbols instead of 13 with it (a slow change shows only
there). All 6 carriers to +-16 symbols: 155 / 418 / 341 / 100, for about twice the work. The whole
receiver on the same noises, codewords lost in the end, RX-57 -> +-6 -> now: narrow-256qam 264 -> 303 -> 227,
narrow-64qam 321 -> 395 -> 285, ultra-bpsk 269 -> 257 now (within the noise).

**6. Whether the plain average is still worth a try**: at every modem's threshold (`margin quick`) it saved 12 of the 426
codewords still lost when it was tried: little, at a tenth to a half of a block's time, only on blocks that failed. Kept.

**7. A wrong clock costs less**: air-1024qam at 36 dB loses nothing up to 118 ppm of error (the plain average: everything
from 20 ppm on): the estimate follows the turning phases. Near the threshold it still costs, so the clock is still sought.

### E88 A small movement in a room

2026-12-26 / 27. The receiver only (RX-61). What it does: DECISIONS B36, B37, PROTOCOL 15 point 3. The question (the author):
wide-room takes air's place, so in a moving hand it must be no worse.

**1. The shape is not to blame.** With the channel known, a symbol of 160 + 45 ms stands a hand nearly as well as air's 80 + 20
(the bound 22.9 dB against 24.7, the phone touching the speaker). What lacks is the estimate: the pilots are too few for a channel that changes so fast.

**2. The pilot that harms.** At 1 m the direct sound is weak, the 7 kHz tone fades by the echoes and its phase turns; the delay read from it
moves the whole band. Without the tracker air-qpsk lost 0 % where it had lost 25 (+-0.3 cm). But close by the pilot is needed: run 44's
air-64qam in a hand, 99 of 128 codewords with it, none without. So: with it first, a lost block again without.

**3. Before and after.** The rooms of runs 30 and 31 (measured responses), white noise 40 dB in 3 kHz, 6 movements a point (once a second,
"hand" = +-1.35 cm), codewords lost by the whole receiver, RX-59 -> RX-61:

| | 1 m, 0.3 cm | 1 m, 0.7 cm | 1 m, hand | 2-3 m, 0.3 cm | 2-3 m, 0.7 cm | 2-3 m, hand |
|---|---|---|---|---|---|---|
| air-qpsk | 25 -> **0 %** | 43 -> **0** | 97 -> 61 | 0 -> 0 | 0 -> 0 | 12 -> **0** |
| wide-room-qpsk | 17 -> **0** | 58 -> **0** | 100 -> 100 | 0 -> 0 | 0 -> 0 | 63 -> 14 |
| wide-room-16qam | 98 -> 94 | 100 -> 100 | 100 -> 100 | 37 -> **0** | 100 -> 100 | 100 -> 100 |

In the simpler room of `channel::hand_in_a_room` at 34 dB (4 modems, 9 cases of 2-13.5 mm, 6 movements each) RX-60 lost codewords in 8 of 54
receptions, RX-61 in none. So a hand at 1 m is not cured, nor anything denser than QPSK beyond the smallest movements.

**4. Live there is little to show yet.** 56 pairs of recording and link (runs 59-63), RX-59 -> RX-61: 14271 -> 14274 codewords, one block
fewer to hear (its picture was whole a block earlier), nowhere a codeword less: next to nothing was lost there by movement. The two walks of run 63 and two receptions of run 64: no difference. Run 44's hand
(the format of 0.6.0, 30-50 cm): 99 -> 104 of 128, not enough to complete it. **A recording of a hand in a room with today's modems is missing.**

**5. What it costs.** Nothing where all decodes. A dense burst with losses (58 s of sound): 6.9 -> 9.1 s of processor on the PC, never more than
0.13 s behind. Every block lost (2 dB, the simulation's own time in it): 16.1 -> 17.8 s and 12.0 -> 13.4, for the rounds are given up after two
blocks in vain. A phone is not measured.

**6. Tried and left.** Weights solved for each cell with its slope inside the symbol: 1-2.8 s a block, no better in simulation. Smaller windows for the likeness:
5 times faster, but air-qpsk in a hand at 1 m 72-80 % lost instead of 61. Codewords each in its own part of the band: something in place of nothing in
movement, half of the speed where all would just pass.

### E89 Modems for a phone that moves

2026-12-27, simulated; the audible part checked against run 65. The question (the author): dense modems for small movements, less dense ones for larger, and the resistance to echo not lost.

**1. Live, run 65.** A phone in the middle of a room, 1.5 m, 25 dB over the noise, moved by hand (10-15 cm/s): QPSK and 16QAM of air and wide-room, all 0 codewords. With the sent signal known: one common Doppler
taken off gives nothing (every echo moves its own way); above ~9 kHz nothing gets through at 1 pilot in 6; up to 5-7 kHz with 1 in 3 QPSK 1/2 should.

**2. The simulation.** The room's response measured from the still recording, each 0.25 ms of it from its own direction (32), the phone moved in three dimensions (a random sum of 0.12-0.7 Hz; the speed is
the rms of the whole vector), the recording's noise and level, 11 ppm. The receiver shows the same SNR within 1 dB as live (wide-qpsk moved -9.9 / -9.5, air-qpsk -7.7 / -7.4, 16QAM -11.5 / -11.6) and the same
0 codewords. Not alike: air-16qam still, at its threshold (286 of 552 live, 34 of 528). No live reception in movement that SUCCEEDED exists: that side is unchecked.

**3. The limit.** Echo x Doppler spread = the least share of the signal spent on learning the channel. Echo ~45 ms, 15 cm/s: 3 kHz ~12 %, 7 kHz ~28 %, 12 kHz ~47 %. So of movement, echo and speed two can be had.

**4. Received, kbit/s** (lost words are made up by more of them), 1-4 movements a point:

| | 0 | 10 cm/s | 15 cm/s | 20 cm/s |
|---|---|---|---|---|
| wide-room-qpsk | ~10.7 | 0 | 0 | 0 |
| room-qpsk (5 cm/s: 2.96) | - | 1.40 | 0.52 | 0 |
| room-bpsk | 1.73 | 1.62 | 1.39 | 0.84 |
| 80 + 30, 0.8-18 kHz, 1 in 3, words over the whole band | 6.26 | 5.21 | 1.30 | 0.52 |
| the same, each word in its part of the band | 6.26 | 4.11 | 2.35 | 1.47 |
| **1 in 2, each word in its part (room-move)** | 5.08 | 4.43 | 3.02 | 2.00 |

The words by frequency cost where the average would just have passed (4.11 for 5.21) and pay beyond it.

**5. room-firm.** 80 + 30, 0.8-7 kHz, six movements a point, lost for good: with 1 pilot in 3 10 % at 15 cm/s and 42 % at 20, with 1 in 2 **0 and 3 %**. (Three movements had shown the first without a loss at 15: too few to choose by.)
12 dB more noise changes nothing for it.

**6. The echo** (rooms of runs 30 and 31, white noise, 4 seeds, still, lost): 10 dB: room-firm 0 % in three rooms of four, room-move 50-100 % (its power is spread over the wide band), room-qpsk 0 % in the same three. 25 dB: in the
fourth room, of the longest echo, room-firm 50 %, room-move 100 %, room-qpsk (45 ms prefix) 0 %; in the others all whole. A prefix of 20 ms lost 29 % at 10 dB already at 1 m.

**7. Ultrasound.** Today's ultra modems pass 3 cm/s in part and 6 cm/s not at all. Following the 17.2 kHz tone harms among echoes, as at 7 kHz (B36): without it ultra-room-qpsk at 3 cm/s 16 -> 36 of 48 codewords. With 1 pilot in 2 as well,
BPSK 40 + 16 ms (ultra-move): 16 of 16 at 3 and at 6 cm/s; at 10 cm/s the header is found, the data once in four. Not checked against a live recording.

**8. Sensitivity**, still (`margin cal`: the SNR in 3 kHz at which the first pass is at its threshold, flat / echo): room-firm 4.5 / 5.75 dB (room-qpsk 5.5 / 6.5, room-bpsk 2.25 / 3.5), room-move 9.0 / 10.0 (wide-room-qpsk 10.5 / 11.0),
ultra-move -1.75 / -0.5 (ultra-bpsk -1.5 / -0.25).

**Left**: live recordings of all three in movement; the link choosing among them; the older ultra modems' lost blocks read again without the tone (offered to the author).

### E90 The link's frames in movement

**Question** (the author): the frames of the two-way link fall apart in movement, all but room-fsk64's; what to do? And: can fsk16 have the RAKE that room-fsk64 has?

**Method**: E89's simulation (the author's room, its response measured; every echo from a direction of its own; the speed is the rms of the 3-D movement), 12 frames a run (the longer ones fewer), 1-2 movements
a point; the measured noise. The other rooms of E89, here r1 .. r3: r3 has the longest echo (5.5 dB of its energy later than 24 ms). The frames at one mean power: at one peak the M-FSK ones are 3 dB (audible) and 4 dB (ultrasonic) louder than here.

**1. room-qpsk-x7** by its symbols (the same bits, ~1.4 s), heard of 24 (0 cm/s and the rooms: of 12):

| symbols | 0 | 20 | 50 | 100 cm/s | r3 still / 20 cm/s | half heard in white noise |
|---|---|---|---|---|---|---|
| 320 + 20 ms x 4 (until TX-31) | 12 | 18 | 0 | 0 | 12 / 12 | -7 dB |
| **160 + 20 x 8** (TX-32) | 12 | 24 | 17 | 5 | 12 / 12 | -8 dB |
| 80 + 20 x 14 | 12 | 24 | 24 | 7 | 2 / 4 | -7.3 dB |

At 15 cm/s the first two are whole.

**2. ultra-qpsk-x7**: 4 of 24 at 6 cm/s, 2 at 10, 0 at 15, with the 17.2 kHz tone followed or not; shorter symbols (80, 40, 20 ms) at best half at 10 cm/s, nothing at 20. ultra-fsk16's short block: 24 of 24 still, 12-19 of
24 from 6 to 50 cm/s.

**3. The hopping short block** (P 19.7: the tones in G groups, a symbol's echo of the next G - 1 symbols lies where nobody sends, and is added) with fewer tones than room-fsk64's 64, G = 4:

| | block | the author's room, 0-100 cm/s | r1, r2 | r3, still / 20 cm/s | half heard in white noise |
|---|---|---|---|---|---|
| 16 tones of 8 ms | 2.5 s | 45 of 45 | 36 of 36 | 2 / 4 of 9 | -8 dB |
| 32 tones of 16 ms | 3.5 s | 30 of 30 | 24 of 24 | 6 / 6 of 6 | -11 dB |
| 64 tones of 32 ms (today's) | 5.5 s | 39 of 40 (10-100 cm/s) | 16 of 16 | 4 / 3 of 4 | -14 dB |

By ultrasound, 0-100 cm/s: 16 tones 63 of 63 and 32 tones 42 of 42 in the author's room; r1 and r2 whole at 20 cm/s, r3 7 of 9 and 6 of 6. With 2 groups (1.8 / 2.8 s) 16 tones lose one in twelve or more, 32 tones none but in r3
(0 of 8 still). E74 gave SF 4 no room block for its data: 8 ms symbols outlast the echo's first 24 ms only. For a frame in the strong code that is enough, but in the longest echo.

**Taken** (the author, DECISIONS J13): x7, then 16 tones, then 64. **Left**: live recordings.

### E91 The slow OFDM and M-FSK data in movement
2026-12-27. **Question** (the author): the other robust OFDM modems must bear movement too. **Method**: E90's; 6 movements a point.

**1. Audible**, blocks heard (symbols of 320 / **160** / 80 ms, the same copies):

| | 20 cm/s | 50 cm/s | room r3, still and 20 cm/s (1 movement) | half heard in white noise |
|---|---|---|---|---|
| room-qpsk-x3 | 49 of 90 / **84 of 84** / 26 of 26 (2 movements) | 2 of 90 / **53 of 84** / 21 of 26 (2) | whole / **whole** / 3 of 26 | -4.6 / **-4.5** / about -4.4 dB |
| room-qpsk-x11 | 19 of 24 / **24 of 24** / not run | 0 / **19 of 24** / not run | not run | -10.6 / **-10.2** / -10 dB |

x6 as x3, its loss in noise 0.1 dB; x23 0.4 dB, not run moved. A walk (1 m/s) was not run.

**2. Ultrasonic**, 60 blocks (x11: 24), the 17.2 kHz tone followed / not followed: x3 with 80 + 10 ms and 1 pilot in 2: 9 / 19 at 10 cm/s, 0 / 2 at 20; with 40 + 10 ms and 1 in 2: 57 / 60 and 5 / 25; x11 with
40 + 10 ms and 1 in 4: 11 / 16 and 0 / 2. The modems of today have 0 or 1 of 16 at 6 cm/s. Following the tone did harm at every point.

**3. M-FSK data by ultrasound**, at 10 / 20 / 50 cm/s: ultra-fsk64 36, 36, 34 of 36; ultra-room-fsk64 24, 24, 24 of 24; ultra-fsk16 0, 0, 0 of 60, though still it has 9-10 of 10, and at 2 cm/s 0 of 10 (one run).

**4. The room block at SF 4** (16 tones hopping, 8.4 s, 103 bit/s) by ultrasound, taken for ultra-fsk16 (B40): 7 of 7 still; 42 of 42, 42 of 42, 41 of 42 at 10, 50, 100 cm/s; r1 and r2 whole still and at 20 cm/s; r3 3 of 7 and 1 of 7. In white noise (24 blocks a point): 2, 17, 22, 24 at -8.75, -8, -7.25, -6.5 dB; ultra-fsk16 0, 0, 1, 24.

The simulation is not checked against a recording by ultrasound.

### E92 Can the receiver tell a movement, and what the link gains by it
2026-12-27. **Question** (the author): can the receiver of the two-way link tell why a signal broke (echo, Doppler, a weak signal, noise), and choose the next modem by it? **Method**: E90's room and hand, ~1 movement a
point and room; the channel estimator (`wiener.rs`) fits per band how fast the early sound and the tail change; its rate over the symbol's length, the median of a block's bands.

**1. The measure.** Blocks told 1.4 rad/s and more:

| | still (5 rooms and noises) | 5 cm/s | 10 cm/s | 20 cm/s |
|---|---|---|---|---|
| room-bpsk, room-qpsk, air-qpsk, air-16qam, room-firm, room-move | 0 of 157 | 54 of 63 | 32 of 33 | 35 of 35 |
| room-qpsk-x7, the link's frame (x 1.5: its band is low) | 2 of 28 | 3 of 7 | 9 of 14 | 6 of 7 |
| room-qpsk-x3 (x 1.5) | 0 of 28 | 3 of 7 | 10 of 14 | 6 of 7 |

Counted a symbol, one limit had 13 % of the still blocks over it. The tail alone missed a hand beside the speaker (`hand_in_a_room`, +-5 cm once a second: the direct sound is 80 % and turns, the tail weighs 2 %), and a block lost whole
could say 0: such bands now say nothing.

**2. The SNR amid a movement** (the same noise): air-qpsk 10 dB still, -4 at 5 cm/s, -11 at 20; room-move-qpsk 7.5, -5, -11, though 108 of 108 and 21-40 % of its words come; the frame x7 10, 11, 9, 8. So there the frames' SNR is believed and not the blocks'.

**3. An echo**: the tail's share says "long" of 27 of 48 blocks in the longest room and of 20 of 131 in the others; amid a movement nothing. Not used.

**4. The link** (`link_sim hand 1000`, 20 kB, median / 90 %, s; a hand's movement breaks the data as measured and no frame):

| | 8 dB | 14 dB | 25 dB |
|---|---|---|---|
| still, without the steps for movement / with | 99 / 99, the same | 30 / 55, the same | 15 / 15, the same |
| two thirds of the time moving, spells of 30 s | 126 / 142, 114 / 126 | 120 / 184, 62 / 103 | 55 / 159, 50 / 78 |
| all the time | 144 / 156, 108 / 127 | 147 / 1146, 82 / 108 | 164 / 175, 77 / 84 |

No link lost in any. Thresholds (`margin db`, 10 % lost, white noise): room-firm-qpsk 4.8 dB, room-move-qpsk 9.2, room-qpsk 5.6.

**Left**: live recordings (the limit first); ultrasound's measure; a sign of the echo.

### E93 The link when nothing comes of a burst, and its first step
2026-12-27, after run 66 (HARDWARE_TESTS). **Method**: `link_sim room`, 21 kB through the air, 200-1000 sessions a point, a wander of 1.5 dB. New in the model, from the run: a swung phone (room-qpsk-x3 97 % and
room-fsk64 100 % of the words, room-bpsk 10 %, the others nothing; of a burst lost whole half are told, and late by 0.9 of its length; a frame tells the movement 2 times of 3), and a frame's SNR of 12.5 dB at the most (the
room's echo is in it). Median / worst tenth, seconds:

| | LINK-4.0 | LINK-4.1 |
|---|---|---|
| swung all the time, 9 dB | 1806 / 4139 | 601 / 2335 |
| ... 12 dB | 16,697 / 32,679 | 572 / 813 |
| ... 25 dB | none delivered | 591 / 684 |
| swung 2 of 3 minutes, 16 dB | 172 / 775 | 177 / 580 |
| ... both sounding at once, a session | 1.3-1.6 | 0-0.03 |
| still, 25 dB | 38 / 46 | 31 / 31 |
| still, 9 dB | 109 / 125 | 109 / 135 |
| in a hand all the time, 25 dB | 71 / 93 | 75 / 94 |

(Swung all the time in LINK-4.0: without the frames' 12.5 dB, 32 sessions.) room-qpsk-x3 alone would take ~450 s. **Logs**: of 23 asks for what a receipt had just answered 21 came with a silence 4.4-117 s longer than if
it had been heard, one 0.5 s shorter, one 1.0 longer: that one had been heard. air-qpsk after a frame of 10 dB and more: 27 of 31 bursts nearly whole; below 8 dB one, lost.
**Left**: a modem for such a movement between room-qpsk-x3 (50 bytes/s) and room-move-qpsk (727); the cure live.

### E94 Where the PC app's 11.4 GB were
2026-12-28, after run 66: "Phonon exp" open for 90 minutes, a link of 13 among them: 11.45 GB private, the Java heap 26 MB. **Not it** (private memory, silent, a sound file or a partner in the program for the air):

| | |
|---|---|
| the core's receiver with a link, the run's two recordings (783 and 860 s) | 193-212 MB, flat; back to 79 when it is dropped |
| 5 pictures encoded, built, played | 9-15 MB, 48 at the peak |
| the waterfall's pictures, 3000 rows | up to 0.24 GB of garbage over the start, collected; 0.13 with each closed (I11) |
| the whole app by `java.exe`: listening; a link with 12 pictures | ~500 MB; ~670 with the partner; flat |

**It**: a copy of the installed program. An empty window with a moving circle, Java's own Direct3D off:

| program | drawing | grows, MB/s | frames/s | processor, % of a core |
|---|---|---|---|---|
| `java.exe` | Direct3D, AMD Radeon 780M | 0 | 165 | |
| `Phonon.exe`, `javaw.exe` | the same | 14.6 | 165 | 51 |
| `javaw.exe` | ..., no wait for the screen | 27.8 | 307 | 81 |
| | Direct3D, NVIDIA RTX 5060 | 0 | 165 | 27 |
| | **OpenGL** | 0.2 | 164 | 28 |
| | the processor (SOFTWARE_FAST) | 0.3 | 64 | 17 |

The whole app in that copy, a link with pictures at twice the pace: Direct3D +15.8 MB/s; OpenGL 950-1007 MB (the partner in it) from the 160th to the 370th second, level at the end. The program built with I11, `app_memory.py`: +0.02 and
-0.07 MB/s; told to use Direct3D, +14.8 and exit code 1. Every picture of the leak fits: 13 minutes at 165 frames a second x 90 kB = 11.6 GB.
**The lesson**: 2d5e84e measured by `java.exe` and called the leak cured. What is measured is the program that is given to people.
**Left**: why the driver or Windows does so (not ours); other adapters.
**The blinking dot** (listening, on air): an endless animation drew the whole window 165 times a second. Ten steps a second (the author, 2026-12-28): the whole app listening to silence, OpenGL, the Storage screen 28.5 -> 6.2 % of a core,
the Link screen 30.6 -> 5.3 %. Skiko has no drawing of a part of the window, so fewer frames is the only way.
**A talk's memory** (`LinkTest.aLongTalkKeepsTheMemoryLevel`): 24 pictures of 2880 x 2160 out and 24 of 1440 x 1080 in, two stations in one process: alive outside Java 401 MB after the 6th, 409 after the 16th, 419 after the 24th (12 small
pictures of each talk are kept on purpose), Java 9 MB. With a planted leak (a draft's transmitter never closed) 503, 705, 852. The first form of the test, a small picture and the whole of the process's memory, did not see that leak;
its second, one look before and one after, failed a healthy program once (6.6 MB a picture for a limit of 6). Now the median of the slopes over 7 looks: 2.1 healthy, 25.4 with the leak. `app_memory.py` the same: the median step.

### E95 Where the minutes of Stop go

2026-12-28. Run 65, the phone, 09:51:49 -> 09:53:51: Stop waited two minutes. The same recording (369 s, four dense transmissions lost whole, one in part) through that day's receiver (RX-61) on the PC, one recording at a time
(`PHONON_PROFILE=1`): 91.7 s in all, **56.8 of them in 11 second passes**, none in the post-processing's windows (declined: too much was missing). README of the run named the thread "phonon-post"; not explained.
Of a pass (15 blocks lost of 15): the channel prior 0.15 s, the audio without the pilot's delay 0.7, the rounds 0.3, the echo canceller twice 0.4-0.6 and the tries after it 0.3-0.6, each block by block on one core, with only the LDPC on all of them.
The lost blocks do not need each other: now half of the cores and at most 4 take them (`segment::each_block`), the canceller's rebuild too; what they found is put together in the old order.

| second passes, 4 of them, the present format | s |
|---|---|
| RX-69 before | 20.2 |
| the tries side by side | 12.7 |
| the canceller's rebuild too | **11.6** |

Not 4 times: a demodulation takes 37 ms beside three others for 26 alone (memory), and the rounds go one by one, since two in vain end them. The results are the same, bit for bit in the counters: runs 65 and 66, 55 of 55. Not measured on a phone. Heap at most 142 MB
in use, as before (a step 80 MB on top for 52).

### E96 ultra against ultra-room, by density

2026-12-28. TX-36, RX-69. `margin db`, 10 % of the codewords lost, dB in 3 kHz, ultra / ultra-room:

| | 16qam | 64qam | 256qam | 1024qam |
|---|---|---|---|---|
| still | 9.8 / 9.9 | 15.1 / 15.5 | 19.4 / 20.8 | 23.9 / 25.2 |
| one near echo | 11.6 / 11.7 | 17.2 / 17.3 | 21.4 / 23.0 | 25.8 / 26.8 |

`hand_rooms`: the rooms of `channel::hand_in_a_room`, the phone swinging once a second by so much, codewords lost in % (4 rooms, in the last two columns 6; 34 dB, 1024qam 40, qpsk 20, bpsk 15), ultra / ultra-room:

| | 0 | 1 mm | 3 mm | 7 mm | 13.5 mm |
|---|---|---|---|---|---|
| bpsk | | | | 0 / 2 | 0 / 0 |
| qpsk | | | | 2 / 15 | 0 / 8 |
| 16qam | 0 / 0 | 0 / 0 | 0 / 0 | 17 / 62 | 33 / 97 |
| 64qam | 0 / 0 | 1 / 0 | 35 / 21 | | |
| 256qam | 96 / 0 | 100 / 21 | 100 / 96 | | |
| 1024qam | 100 / 5 | 100 / 61 | 100 / 100 | | |

ultra-move-bpsk: 0 at 7 mm, 7 at 13.5, 21 at 3 cm, where ultra-bpsk and ultra-room-bpsk lost nothing. The difference at qpsk is one room of six.
Until this day `hand_rooms` had its receiver without the ultrasonic band and showed 100 % for every ultra modem, and a block that was never found counted for nothing.

### E97 4096QAM with the long symbol

2026-12-28. The question (the author): is it worth it for the echo? `margin db`, 10 % of the codewords lost, dB in 3 kHz; `hand_rooms`, 6 rooms, codewords lost:

| | air, 80 + 20 ms | air, 160 + 45 | ultra, 40 + 16 | ultra, 160 + 45, blocks of 4 | the same, of 16 |
|---|---|---|---|---|---|
| still | 37.3 | 37.5 | 28.7 | 29.7 | **28.75** |
| one near echo | 39.7 | 39.6 | 30.7 | 31.9 | **30.3** |
| rooms, 36 dB | 100 % | 100 % | 100 % | 48 % | **17 %** |
| rooms, 42 dB | 100 | **18** | 100 | 40 | **17** |
| rooms, 50 dB | 96 | **16** | 100 | 38 | |
| bit/s in the blocks | 83456 | 81420 | 11643 | 12722 | 12722 |

The 17 % of ultra are one room, lost whole at every SNR; the others lose nothing from 33 dB on. air needs 40-42 dB in a room.
Swinging by 0.5 mm: air 42 % at 45 dB, ultra 72 % at 42; by 1 mm 54 and 100 %. For devices that lie still.

The block (ultra, 5 rooms, 31 / 33 / 36 dB): 6 codewords 55 / 45 / 21 %, 12: 47 / 28 / 14, 16: 21 / 20 / 20; in 4 rooms 4: 100 / 83 / 72, 8: 56 / 25 / 25. The same speed but for 5, whose third symbol is half empty.
The other dense ultra-room modems: E98.

### E98 Longer dense blocks, lo64's long symbol, 16QAM in movement, air's second window

2026-12-28. `hand_rooms`, 6 rooms, codewords lost in %.

**1. Blocks** (codewords a block; the speed in the blocks: 256QAM 8481 bit/s for each, 1024QAM 10602 / 10178 / 10905 / 10178):

| ultra-room-256qam | 4 | 8 | 12 | 16 | ultra-room-1024qam | 5 | 8 | 12 | 16 |
|---|---|---|---|---|---|---|---|---|---|
| still, 22 dB | 81 | 48 | 22 | 19 | still, 26 dB | 65 | 28 | 19 | 16 |
| still, 24 | 21 | 3 | 0 | 0 | still, 28 | 22 | 12 | 6 | 3 |
| still, 27 | 4 | 0 | 0 | 0 | still, 31 | 10 | 0 | 0 | 0 |
| 0.5 mm, 34 | 1 | 6 | 18 | 8 | 0.5 mm, 40 | 33 | 33 | 37 | 48 |
| 1 mm, 34 | 36 | 47 | 61 | 51 | 1 mm, 40 | 67 | 87 | 88 | 75 |

**2. air-1024qam-lo64**, old shape -> air's, at 34 / 38 / 42 dB: still 97 / 63 / 52 -> 32 / 0 / 0; 1 mm 99 / 68 / 63 -> 98 / 51 / 50. air-1024qam beside it, as fast (its block is filled up to the same symbol): 56 / 0 / 0 still.

**3. 16QAM in movement**, 24 / 34 dB; bit/s in the blocks:

| | bit/s | 0.3 cm | 0.7 | 1.35 | 3 |
|---|---|---|---|---|---|
| air-qpsk (ldpc12) | 11239 | 0 / 0 | 1 / 0 | 0 / 0 | 17 / 8 |
| air-qpsk, ldpc23 | 15266 | 0 / 0 | 17 / 8 | 2 / 7 | 18 / 15 |
| room-move-qpsk (ldpc12) | 5818 | 0 / 0 | 0 / 0 | 0 / 0 | 4 / 1 |
| room-move-16qam, ldpc12 | 11636 | 0 / 0 | 0 / 0 | 0 / 0 | 14 / 13 |
| **room-move-16qam (ldpc23)** | 15806 | 0 / 0 | 0 / 0 | 8 / 4 | 47 / 28 |
| air-16qam, ldpc12 | 20435 | 6 / 4 | 17 / 13 | 31 / 26 | 63 / 48 |

**4. The second window.** `stream.rs` `dense_echo`: no noise, Gaussian taps for 15 ms (decay 20) or 40 ms (decay 40), 4 rooms each. Rooms whose block came whole:

| | 15 ms, without | with | 40 ms, without | with |
|---|---|---|---|---|
| air-1024qam-lo64 (air's shape) | 3 | **4** | 0 | **4** |
| air-1024qam | 3 | **4** | 0 | **3** |
| air-256qam | 4 | 4 | 2 | **4** |

720 samples into the prefix; 1080 and 1440 cure the 15 ms but not the 40. In the rooms of `hand_rooms` 480, 720 and 960 change nothing, and for ultra-room (1080) neither 480, 720 nor 1400 is better.

### E99 eXtreme: the microphone at the speaker

2026-12-29. The channel: run 67's `e_speed_close.wav` (the phone's microphone at the laptop's speaker, volume 50 %), its impulse response and its REAL residual (what the known signal does not explain), raised by 0 .. 6 dB. Check of the model: air-4096qam, ldpc, loses 0.6 % of its codewords in it, live it lost 0.3 %. Not live. Files: `out/hwtest/run67/extreme/`.

**1. The channel.** The residual is 33-50 dB under the signal, the room's noise 50-66: it is the speaker and the microphone themselves, and neither jitter, loudness, x^2 nor x^3 explains it. The echo above 1 kHz is -40 .. -47 dB after 10 ms.

**2. The transmitter's own clipping** (PAPR 10.5 dB) holds 1024 / 4096QAM at 40-41 dB. At 13 dB air-4096qam's whole files pass at +4 dB of added noise for +2.

**3. The shape** (ldpc; net = packets in the blocks, codewords lost in % when the residual is raised by 0 / 3 / 4 / 5 dB):

| | net, kbit/s | lost |
|---|---|---|
| air-4096qam, ldpc | 108 | 0.6 / - |
| **4096QAM at 1-14 kHz, 1024QAM outside, 256QAM under 600 Hz; prefix 10 ms, pilots 1 in 16, 8 symbols (extreme-4096qam)** | 164 | 0 / 0 / 0 / 1.6 |
| the same, 128 codewords for 129 | 163 | 0 / 0 / 0.2 / 0.8 |
| **16384QAM at 4-12 kHz too, pilots 1 in 12, 9 symbols (extreme-16384qam)** | 175 | 0 / 0.5 / 14 / 73 |
| the same, pilots 1 in 16 | 178 | 0 / 8 / 57 / 98 |
| 16384QAM from 2.5 kHz on, 1 in 12 | 177 | 0 / 5 / 50 / 96 |
| denser points, ldpc23 | 142-146 | |

Blocks of 4 symbols, symbols of 80 ms, pilots 1 in 24: worse. Symbols of 320 ms: 4 % faster, less margin. Pilots so far apart need the estimator's reach of 8 symbols x 16 carriers: with the usual 6 x 6 19 % of the codewords were lost where with it none is.

**4. The 7 kHz pilot trembles** by under a tenth of a sample: at +5 dB 26 % of the codewords lost with it, 0.8 % without it at 0 ppm, all without it at 11 ppm. A failed block read again with a straight delay, however small the tremble: whole files 2 of 2 for 0 of 2. Smoothed over 200 ms for 40 it would tremble less: not done.

**5. Whole files** through the whole receiver (11 ppm, one header, the end mark, 5 % of repair), 300 kB, 2 seeds each:

| | on air | kbit/s of content | whole at + dB of noise | CPU |
|---|---|---|---|---|
| extreme-4096qam | 19.4 s | 124 | 0, 2, 3, 4, 5: all | 3-8 s |
| extreme-16384qam | 18.4 s | 131 | 0, 2, 3: all; 4, 5: none | 3-8 s |

1 MB: 56 s for air-4096qam's 82 (ldpc both).

**6. In white noise and echoes** (`margin cal`, 2/3 of the codewords, dB in 3 kHz): extreme-4096qam 42.75 flat, 46.0 with an echo, 48.0 with a late one; extreme-16384qam 46.75, 49.25, 49.75.

**7. Not in a room**: `hand_rooms` at 45 dB, extreme-4096qam lost whole in 4 rooms of 4, air-4096qam in 1. **A flat cable** (no recording of one yet; prefix 5 ms, ldpc): 4096QAM 179 kbit/s from 36-38 dB, 16384QAM 210 from 44, 65536QAM 240 from 53.

### E100 eXtreme: how short a start can be

2026-12-29. The channel of E99 (run 67's response and residual, raised by 0 .. 22 dB), 11 ppm. DECISIONS B46.

**1. The mark** (a chirp 1-16 kHz; the score is its normalised correlation): at the speaker 0.65 / 0.59 / 0.57 at the least for 10 / 20 / 43 ms, still 0.62 / 0.57 / 0.55 with 20 dB more noise, its place exact; the highest false score in 150 recordings, 213 minutes: 0.41 / 0.30 / 0.24. Taken: 20 ms, threshold 0.42.

**2. The header in one symbol** (4 copies): 12 of 12 read at +10, +14, +18 and +22 dB.

**3. Whole files** without repair packets, 12 seeds (300 kB: 4):

| | on air | kbit/s of content | whole at 0 / 2 / 3 / 4 dB |
|---|---|---|---|
| extreme-4096qam, 9 kB (5 symbols, the rest of the block spare) | 1.2 s | 62 | 12 / 12 / 10 / 3 |
| 16.8 kB (5 symbols) | 1.2 s | 115 | 12 / 7 / 2 / 0 |
| 27 kB (8 symbols) | 1.7 s | 129 | 12 / 12 / 12 / 8 |
| 300 kB | 15.3 s | 157 | 4 / 4 / 4 / 4 |
| extreme-16384qam, 33 kB (9 symbols) | 1.9 s | 143 | 12 / 8 / 0 / 0 |

Blocks of 3 symbols: 0-1 of 12. extreme-16384qam, 80 kB, codewords at 0 dB: blocks of 155 99.8 %, of 129 95 %, of 112 97 %: it keeps 155.

**4. Points by frequency** (extreme-16384qam, blocks of 155, codewords at 0 / 2 / 3 dB): as it is 99 / 76 / 44 %; 16384QAM from 1 kHz 83 / 23 / 2; from 3 to 11 kHz, denser below 1 kHz 99 / 70 / 27. A prefix of 5 ms for 10: 100 / 93 / 57 (2 seeds, one channel).

**5. Run 68's channel by band** (what is left after the known sound with its slow drift followed, dB): 0.3-0.6 kHz 31, 0.6-1 38, 1-4 41-42, 4-6.9 44, 7.1-10 41.5, 10-12 40, 12-14 37, 14-16 35, 16-18 34, 18-20 33. Without following the drift 7-12 kHz read 36: too low. As a model for the simulator it FAILED: 4 % of the codewords for the 100 % live, the cause not found; nothing here rests on it.

**6. Run 69, 30 % of volume**, the same way, dB: 0.3-0.6 kHz 29.5, 0.6-1 43, 1-2 45, 2-4 47.7, 4-6.9 52.5, 7.1-10 51.6, 10-12 50, 12-14 45, 14-16 44, 16-18 43, 18-20 38.6. The sent sound itself, no channel, shows 43.9-46.9 dB: the transmitter's clipping is the ceiling now, not the speaker. This channel as a model works (930 of 930 as live). Codewords of 930 with the residual raised by 0 / 3 / 5 / 7 dB:

| points | 0 | 3 | 5 | 7 |
|---|---|---|---|---|
| **as it is** | 930 | 928 | 842 | 720 |
| 16384QAM 1-12 kHz, 4096 to 18 | 921 | 829 | 336 | 63 |
| 16384QAM 1-14 kHz | 859 | 524 | 131 | 9 |
| 16384QAM 1-16 kHz | 763 | 301 | 17 | 0 |
| as it is, a prefix of 5 ms | 930 | 930 | 927 | 781 |

The points stay. The prefix of 5 ms is better on both channels and 3 % faster: a change of the format, waits for the author.

### E101 eXtreme: a picture in less than a second

2026-12-29. Channels: run 67's (loud) and run 69's (30 % of volume), the residual raised by 0 / 3 / 5 dB, 11 ppm. DECISIONS B47.

**The trouble with short blocks**: a pilot on every 16th carrier, moved by one each symbol. In 8 symbols half the carriers have been seen once, in 4 a quarter, in 3 fewer still; 4096QAM needs the channel to ~-35 dB.

**The header as a pilot**: read, its sound is known to the sample. Received / sent over its symbol (the sent one with its clipped peaks, so the transmitter's noise cancels) gives the channel at every second carrier. Turned to the block's own pilots (they match to 0.9997), it is one more row for the channel filter (`wiener.rs`).

extreme-4096qam, 12 seeds, codewords and (whole files) at 0 / 3 / 5 dB, before -> with it:

| block | run 67's channel | run 69's channel |
|---|---|---|
| 3 symbols, 10 kB, of 576 | 292 / 51 / 2 -> 561 / 491 / 319 (0 / 0 / 0 -> 9 / 6 / 0) | 514 / 449 / 362 -> 569 / 550 / 530 (4 / 1 / 0 -> 10 / 8 / 7) |
| 4 symbols, 13.5 kB, of 768 | 659 / 260 / 12 -> 716 / 562 / 357 (5 / 0 / 0 -> 9 / 5 / 0) | 727 / 710 / 658 -> 748 / 738 / 724 (12 / 9 / 6 -> 12 / 10 / 9) |
| 5 symbols, 16.9 kB, of 960 | 928 / 563 / 68 -> 923 / 853 / 706 (11 / 1 / 0 -> 12 / 8 / 1) | 960 / 958 / 949 -> 955 / 955 / 956 (12 / 11 / 11 -> 12 / 11 / 11) |

A little is lost where nearly all was right before (5 symbols, 0 dB), and extreme-16384qam in 7-9 symbols loses more by it (1527 -> 992 of 1548): the header's own noise. So both ways, one after the other when codewords are lost; the header first only up to 5 symbols. As built, 0 / 3 dB:

| | run 67's | run 69's |
|---|---|---|
| 4 symbols | 760 / 605 (10 / 5) | 767 / 764 (12 / 12) |
| 5 symbols | 957 / 898 (12 / 8) | 960 / 958 (12 / 11) |
| 6 symbols, of 1152 | 1142 / 986 -> 1152 / 1103 (12 / 3 -> 12 / 9) | 1152 / 1150 -> 1152 / 1152 |
| 8 symbols, of 1548 | 1548 / 1526 -> 1548 / 1545 (12 / 11 -> 12 / 12) | all |
| extreme-16384qam, 8 symbols, of 1548 | 1469 / 492 -> 1509 / 720 (12 / 0 -> 12 / 0) | 1548 / 1544 -> 1548 / 1547 |

(4 and 5 symbols: with the end of 0.05 s, the others before it.)

**Other ways**: noise values below 0.001 in the filter: worse without the header (3 symbols 292 -> 255), the same with it. extreme-16384qam in 3, 4, 5 symbols with the header: 2, 10, 14 whole of 16 at best. 2 symbols of 4096QAM, 6 kB in 0.6 s: 11-13 of 16.

### E102 Run 70: why long files did not end

2026-12-29. The phone's recordings, decoded again on the PC block by block. DECISIONS B48.

| recording | what | codewords |
|---|---|---|
| 08:56 | video, extreme-4096qam, 20 blocks | 2576 of 2580 |
| 08:58 | video, air-1024qam, 58 blocks | 3562 of 3584; all 22 lost in one block, where the level fell by 4 dB |
| 09:10 | 7 MB, extreme-16384qam, stopped after 23 s | blocks 0-8 whole; 9-12 and 14 lost |
| 09:11 | the same from the start, 215 blocks, 330 s | 33193 of 33325: 126 in one block (a knock, saved by the second pass), 6 single ones |
| 09:16-09:19 | four "send more" rounds and two fresh starts, each stopped by hand | all that was sent, but for the block each stop cut |

**The long file**: the phone itself heard the same (its log: 33324 packets, 16 of 17 parts). Missing: 1 packet of part 7. "Send more" sent 30 % of each part, part after part: part 0 to 6 were served before the sender was stopped.

**09:10**: the level rose by 4 dB from 20.8 to 22.8 s, with knocks (15-25 dB more below 200 Hz): the volume was changed by hand. Within a block the points then have two sizes. The 7 kHz tone shows it (it rose by the same 4 dB), and the receiver follows it since (DECISIONS B49).

**The clock**: 11.4 ppm, constant; the pilot's delay stays within +-0.2 us in windows of 0.5 s. Nothing drifts that a header more often would mend.

### E103 The short start on other modems; live video

2026-12-29. DECISIONS B50, E16. Simulated: SNR in 3 kHz, `average`, a clock error of 30 ppm, 14 noises for each point; rooms 1-3 are measured responses.

**From how many dB 95 % of the starts are found and read** (the mark's length + the header's symbols):

| start | seconds | no room | room 1 | rooms 2, 3 |
|---|---|---|---|---|
| 20 ms + 1 (the extreme modems') | 0.12 | 5.9 | 16.5 | the mark never found |
| 20 ms + 2 | 0.22 | 1.9 | 14.9 | never |
| 40 ms + 3 | 0.34 | -0.1 | 5.9 | never |
| 80 ms + 8 | 0.88 | -4.1 | 1.9 | never |
| as now | 1.23 | -4.1 | 3.8 | 3.3, 11.5 |

**From how many dB half of the codewords come** (no room / room 1): air-bpsk 7.0 / 15.7, air-qpsk 11.0 / 22.4, air-16qam 18.5 / never, air-64qam 25.9 / never, air-256qam 34.7 / -, room-bpsk 3.0 / 11.1, room-qpsk 5.0 / 15.1, room-move-qpsk 9.0 / 18.3, room-firm-qpsk 5.0 / never. In room 2 only room-bpsk (9.1), room-qpsk (12.8) and room-firm-qpsk (11.2) pass, in room 3 none.

So the short start holds 5 dB more than the data of air-qpsk and denser; air-bpsk and room-* pass where it does not.

**Live video**, 6 pieces of a moving synthetic picture, one noise for each point; every start was found at every point below:

| modem | no room | in a still hand's echo | in a hand, +-1 cm |
|---|---|---|---|
| air-16qam, 192x108@8 | all from 18 dB (none at 15) | all from 21 | all from 24 |
| narrow-64qam, 160x90@5 | all from 15 | 4 of 6 at 21, all from 24 | 4 of 6 at 24, all at 30 |
| extreme-4096qam, 320x180@15 | 3 of 6 at 44, all from 48 | none | none |

The PC makes a piece of 3.0 s of air-16qam in 0.85 s, of 2.85 s of extreme-4096qam in 1.7 s (at most 2.1).

### E104 The short start of air in echoes

2026-12-29. DECISIONS B51. Simulated: SNR in 3 kHz, `average`, 30 ppm; "dense T": Gaussian taps over T ms, no direct sound; rooms 0-3 are measured responses.

**Whole transmissions of two blocks through the live receiver**, 6 of each, the same blocks behind both starts. With one peak alone (B46's search) the short start was read 0 times of 6 in every dense echo of 5, 15 and 30 ms at 15, 25 and 40 dB, the long one 6 of 6, and air-qpsk's data was whole there. With the echoes' energy (threshold 1.0) 6 of 6 but for 30 ms at 15 dB (2-6 of 6), and as many codewords as behind the long start. In a hand in a room (swings of 1 and 5 cm, 20 and 34 dB) both starts 6 of 6; air-qpsk 1007 codewords behind the short one, 889 behind the long, of 1152.

**Starts read of 7 / air-qpsk's codewords in 100**, threshold 0.85:

| echo | 9 dB | 11 | 13 | 15 | 18 | 21 |
|---|---|---|---|---|---|---|
| dense 15 ms | 5 / 0 | 7 / 0 | 7 / 66 | 7 / 100 | 7 / 100 | 7 / 100 |
| dense 30 ms | 0 / 0 | 1 / 0 | 6 / 12 | 7 / 100 | 7 / 100 | 7 / 100 |
| dense 60 ms | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 49 | 2 / 100 | 3 / 100 |
| room 1 | 0 / 0 | 0 / 0 | 0 / 0 | 3 / 0 | 7 / 0 | 7 / 100 |
| room 2 | 1 / 0 | 4 / 0 | 7 / 0 | 7 / 0 | 7 / 91 | 7 / 100 |

The long start was read 7 of 7 at each. In room 3 air-qpsk brings nothing up to 25 dB, and no short start was found.

**The first block has 1.1 s less of the pilot before it**: no harm. Codewords of the first block near the threshold, no echo, long / short: air-qpsk 340 / 367 of 384 (10.6 dB), air-16qam 756 / 761 of 768 (18), air-64qam 764 / 766 of 768 (23.5), air-256qam 644 / 705 of 768 (28), air-1024qam 294 / 604 of 768 (32.2).

### E105 A few words by air-qpsk: how short a block may be

2026-12-29. DECISIONS J18. A text object of the link through the live receiver, 10 of each, SNR in 3 kHz, `average`, 30 ppm. Whole of 10:

| echo | letters | codewords, block | 9 dB | 12 | 15 | 20 |
|---|---|---|---|---|---|---|
| none | 20 | 2, 0.20 s | 0 | 4 | 10 | 10 |
| none | 20 | 4, 0.41 s | 0 | 10 | 10 | 10 |
| none | 20 | 8, 0.82 s | 0 | 10 | 10 | 10 |
| none | 20 | 24, 2.05 s | 2 | 10 | 10 | 10 |
| dense 15 ms | 20 | 2 | 0 | 0 | 2 | 10 |
| dense 15 ms | 20 | 4 | 0 | 0 | 9 | 10 |
| dense 15 ms | 20 | 8 | 0 | 0 | 10 | 10 |
| dense 15 ms | 20 | 24 | 0 | 10 | 10 | 10 |
| room 1 | 20 | 2 and 4 | 0 | 0 | 0 | 0 |
| room 1 | 20 | 8 | 0 | 0 | 0 | 8 |
| room 1 | 20 | 24 | 0 | 0 | 0 | 10 |

200 letters (8 against 24 codewords a block): none 10 and 10 at 12 dB; dense 2 and 9 at 12 dB; room 1 9 and 10 at 20 dB.

**A session with sound** (`link_audio session`, a room of 0.4 s, 12 of each), 18 letters from the tap to "delivered": frames 6.2 s; air-qpsk 4.9 s at 16 dB and at 22 dB with fades of 3 dB; all 12 delivered in each.

### E106 For a new live camera: encoders, pieces, blocks

2026-12-29, after run 71 (DECISIONS E16). One synthetic scene (a photograph under a moving view, another one moving over it), 8 frames a second. Nothing of it is in the app.

**The encoders of the test phone** (Snapdragon 8 Gen 2, Android's MediaCodec), 192x112, a key frame each 2 s, constant rate where it is held. PSNR of the luma, dB:

| encoder | 10 kbit/s | 25 | 50 | 70 | ms a frame |
|---|---|---|---|---|---|
| the system's AV1, software (`c2.android.av1.encoder`) | 27.1 | 31.3 | 34.8 | 37.0 | 2.3-4.1 |
| H.265 of the chip (its "variable" mode) | 26.9 | 31.9 | 35.5 | 37.3 | 3-6 |
| VP9, software | 26.3 | 31.0 | 34.8 | 36.7 | 3-4 |
| H.264, software | 27.6 at 14.4 sent | 30.2 | 33.8 | 35.6 | 4-5 |

H.264 of the chip fails: nothing under 128 rows. So AV1 is not too heavy: ours was, which encoded each piece several times to hit its size. Heat over minutes was not measured.

**Pieces or strips** (x264 as a stand-in, 192x108, 22 kbit/s), mean PSNR with 0 / 3 / 14 % of 0.4 s blocks lost: pieces of 1 s 27.0 / 26.4 / 24.7, of 2 s 28.9 / 27.6 / 24.4, of 4 s 30.2 / 27.3 / 21.5; a picture renewed in strips over 2 s 26.2 / 24.7 / 20.9.

**Short blocks in echoes**, the phone at rest, 8 s of codewords, 2 of each; % whole. Dense: 15 ms with no direct sound; rooms 1 and 2 measured:

| modem | block | dense, near its threshold | rooms, the highest SNR |
|---|---|---|---|
| air-qpsk | 0.82 / 1.02 / 2.05 s | 94 / 95 / 100 (15 dB) | 50 / 66 / 99 (20 dB) |
| air-16qam | 0.82 / 1.23 / 2.25 | 52 / 58 / 50 (22) | 46 / 48 / 50 (27) |
| air-64qam | 0.82 / 1.02 / 2.05 | 57 / 63 / 74 (28) | 14 / 29 / 48 (33) |
| air-256qam | 0.82 / 1.23 / 1.44 | 18 / 35 / 25 (31) | 0 / 6 / 17 (40) |

**In a hand** (`hand_in_a_room`, 27 dB, swings of 1 and 3 cm, blocks of ~0.8 s): air-qpsk 100 and 99 %, room-move-16qam 95 and 62, air-16qam 81 and 1, air-64qam 0.

### E107 The new live camera: one pass, short blocks helped by those before, delays

2026-12-29. DECISIONS E17, B52.

**rav1e in one pass** (the PC; low latency, quantizer up to 255, no scene detection), E106's scene, 192x112 at 8 frames a second:

| speed | PSNR at 10 / 25 / 50 / 70 kbit/s, dB | ms a frame |
|---|---|---|
| 7 | 28.4 / 33.2 / 36.6 / 38.3 | 9-18 |
| 9 (taken) | 28.2 / 32.7 / 36.1 / 37.9 | 4.7 / 6.3 / 8.5 / 9.9 |
| 10 | 27.0 / 31.1 / 34.6 / 36.5 | - |

The rate is held. Its default quantizer limit (100) is not enough: 42 kbit/s came where 10 were asked. It holds 4 frames back.
The phone's own encoder: E106; its frames, without the separate settings buffer, are read by our decoder from any key frame (144 of 144).

**The channel of the last 3 blocks** (B52), measured rooms 1 and 2, the phone at rest; % of codewords whole, without -> with:

| modem | block | lower SNR | higher SNR | a 2 s block |
|---|---|---|---|---|
| air-qpsk (17 / 20 dB) | 0.82 s | 1 -> 9 | 50 -> 56 | 48 / 99 |
| | 1.02 s | 38 -> 46 | 66 -> 67 | |
| air-16qam (27 / 30 dB) | 0.82 s | 46 -> 49 | 90 -> 94 | 50 / 94 |
| air-64qam (33 / 36 dB) | 0.82 s | 14 -> 36 | 48 -> 50 | 48 / 60 |
| | 1.02 s | 29 -> 45 | 50 -> 55 | |

**What a modem carries** (`live.rs`, test `plans`), one of each delay:

| modem, delay | block | kbit/s | camera to screen, estimated |
|---|---|---|---|
| air-qpsk Small / Large | 0.82 / 2.05 s | 10.2 / 9.5 | 3.0 / 6.2 s |
| air-16qam Small / Moderate | 0.82 / 1.23 | 21.6 / 21.5 | 2.7 / 3.9 |
| air-4096qam Small | 0.82 | 66.4 | 2.7 |
| extreme-4096qam Small | 0.68 | 143 | 2.4 |

**Delays** through the live receiver, in real time, no noise; from the frame's time to its being decoded:

| modem, delay | frames | half within | the last | estimated |
|---|---|---|---|---|
| air-16qam Small | 96 of 96 | 2.10 s | 2.58 | 2.69 |
| air-qpsk Moderate | 60 of 60 | 3.20 | 4.40 | 3.80 |
| extreme-4096qam Moderate | 180 of 180 | 2.13 | 2.67 | 3.44 |

The sound card's and the microphone's own buffers come on top. **Not live yet.**

### E108 Run 73 of the live camera: lost starts, the mark and the pilot, delays, the phone's time
The recordings of the phone, run 73 (HARDWARE_TESTS), read again on the PC.

**Lost starts.** In a stream without gaps the mark lies on the echo of the block before it: scores 0.43-0.57 against 0.42 needed, and the piece is lost
if one of two searches misses it. With the next piece known from the one before (E18), whole blocks and frames, RX-80 -> RX-81:

| recording | whole blocks | frames shown |
|---|---|---|
| air-1024qam, air-4096qam, extreme-16384qam, 0.3 m and nearer | 139 -> 164 | 1136 -> 1315 |
| air-16qam across the room | 29 -> 34 | 254 -> 318 |

**The mark and the pilot.** A tone of 7 kHz (0.12) and the mark (peak 1): the tracker's delay is thrown by 0.293 samples at most, 35 degrees at 16 kHz.
Taking off the fit of the tone times 1, u, u^2: one term 0.0168 samples, three 0.0017-0.0020; 99.2 % of the energy is left. A hole of 3 kHz in the spectrum does as much
to the pilot, but spreads the mark in time. A live stream with noise only, the last block of each of 3 pieces, codewords of 64 (extreme) or 48 whole:

| modem, SNR | hole of 3 kHz | six signals taken off (TX-46) |
|---|---|---|
| extreme-16384qam, 48 dB | 0, 0, 0 (35.6-36.1 dB) | 32, 12, 12 (37.8-38.7 dB); the other blocks 0-55 |
| air-4096qam, 42 dB | all (30.5-32.7 dB) | all (32.4-32.7 dB) |

**Delays.** How much later than the promptest frame of its stream one came, and how many are too late for a player that holds back R seconds:

| stream | spread | R 1.5 | R 2.0 | R 2.5 |
|---|---|---|---|---|
| air-16qam D32 | 2.95 s | 14 of 318 | 0 | 0 |
| air-1024qam D64 / D32 | 2.22 / 1.33 | 2 / 0 | 0 | 0 |
| air-4096qam D64 / D48 | 2.57 / 1.52 | 63 / 1 of 248 / 216 | 16 / 0 | 0 |
| extreme-16384qam D64 | 0.87 | 0 | 0 | 0 |

The rule (a block + 0.7 of a key frame's time) gives 1.5-3.4 s for the same shapes: more than was needed, and it is what the sender itself keeps to.

**The phone's time.** The same receiver in a bare program on the S23+: 37 s for 286 s of sound, the longest step 0.47 s for 0.1 s. "The limit of iterations at once"
is codewords that cannot be saved, not a phone that is too slow. Inside the app, with the picture and the waterfall, it was not measured.

### E109 False short blocks of M-FSK that made the detector deaf
84 live recordings, at most 5 minutes of each, 2.5 h, fed to `mfsk::Live`. The short code (short192) finds a word in noise or in another modem's data now and then.
Its CRC was read after the detector, which had by then taken the word for a block: it looks for no other block until that one's end (1.4 s for fsk16, 2.5 s for its room block).

| | false words | true records | long blocks |
|---|---|---|---|
| RX-81 | 77 (75 of fsk16's short block) | 63 | 9 |
| the CRC inside the detector (RX-82) | 0 | 63 | 9 |

The price: 6 % more tries (the detector is no longer deaf), 38 ms of work for a second of sound instead of 37 with 14 threads busy.

**The score from which a frame is a candidate** (RX-83). The search, not the code, was the limit of room fsk16. Half heard, dB in 3 kHz:

| score | 3.5 | 3.0 | 2.7 | 2.5 |
|---|---|---|---|---|
| room fsk16, the link's frame | -7.9 | -8.7 | -9.2 | -9.5 |
| fsk16 | -7.9 | -8.2 | no more | |

2.7 for room fsk16 alone: no candidate in 14 h of white noise, and on the live recordings 4 times as many, each held to its CRC (without RX-82 it would have been 148 false words instead of 77).
### E110 Short receipts through the real detectors
Half heard / 90 % heard, dB in 3 kHz (average power), white noise, 100 frames a point, 30 ppm, any start against the detector's frames.

| frame | long | short |
|---|---|---|
| air QPSK | 1.44 s: -8.0 / -7.1 | 0.90 s: -8.1 / -7.1; 0.72 s: -7.1 / -5.8 |
| ultrasonic QPSK | 1.44 s: -7.6 / -6.3 | 0.90 s: -7.5 / -6.1; 0.72 s: -7.1 / -5.6 |
| fsk16 | 1.38 s: -7.9 / -7.1 | 0.69 s: -8.0 / -7.1 |
| room fsk16, air | 2.53 s: -9.3 / -8.3 | 1.15 s: -9.5 / -8.6 |
| room fsk16, ultrasound | 2.53 s: -9.3 / -8.5 | 1.15 s: -9.5 / -8.5 |
| room fsk64 | 5.50 s: -14.0 / -13.3 | 2.75 s: -13.9 / -13.1 |

Four measured rooms, 15 dB, a device moving at 0-50 cm/s: the short ones are heard as often as the long; air QPSK at 50 cm/s, of 32: long 8, 0.90 s 19. By ultrasound QPSK fails in movement at any length (long 79 of 128, 0.90 s 75, 0.72 s 71).
QPSK is taken from a score of 7, not 10 (10 costs 2 dB). 2.5 h of live recordings: no false receipt.

### E111 The silence between two turns of a link
50 logs of live links (runs 60-75) and 30 recordings beside them, phone and PC. Through the air, seconds (median):

| from the partner's end | |
|---|---|
| its frame is told | 0.13-0.15 |
| the pause, 0.5 and a piece of sound | 0.60 |
| the speaker starts | 0.06 phone, 0.20 PC |
| silence before the sound | 0.30 |

The partner's sound begins 0.96 s or more after our speaker is told quiet (runs 71-75), and we are deaf for 0.4 of them. Our own sound is 20 dB down 0.14 s (PC), 0.04 s (phone) before that moment through the air, 0.07 and 0.21 s after it by ultrasound.
By ultrasound a frame is told 1.25 s after its end (the movement is followed first): the largest part there, not touched.
From the data's last block to our reply: PC 0.96 s (55 cases), phone 1.24 (6), 0.6 of it the pause: the phone is no slower than it must be.

`link_sim room`, still, 25 dB, the pause 0.5 / 0.3 / 0.2 / 0.2 with 0.2 s less silence: 200 B 13.2 / 12.7 / 12.5 / 12.0 s; 2 kB 11.4 / 10.9 / 10.7 / 10.2; 21 kB 27.8 / 27.3 / 22.8 / 21.9 (a burst less). A phone held a third of the time, 16 dB,
21 kB: 35.6 / 32.9 / 42.8 / 41.2. All delivered, no link lost. `stress 5000`: delivered 8469 / 8480 / 8450 / 8467, both at once 9895 / 9856 / 9955 / 11025, 0 faults.

**The silence before the start** carries the pilot (`margin db`, 10 % of the codewords lost, dB in 3 kHz):

| silence | 0.3 s | 0.2 s | 0.1 s |
|---|---|---|---|
| air-qpsk still / moving / hand | 10.03 / 10.66 / 11.88 | 10.06 / 10.57 / 11.94 | 10.05 / **11.47** / 11.95 |
| air-16qam still / moving / hand | 17.69 / 17.81 / 24.19 | 17.70 / 17.82 / 24.22 | 17.73 / 17.82 / 24.41 |
| air-256qam still / moving | 27.91 / 28.17 | 27.90 / 28.17 | 27.92 / 28.14 |

### E112 Ultrasonic frames without the wait for the tone's follower

Local lab, not in git (`out/lab/ultra_latency/`): the real detectors, 56 frames a point (M-FSK 42), 30 ppm, noise in 3 kHz; still, in a hand in a room
(`hand_in_a_room`), a swing of +-5 cm at 1 Hz, a walk of 0.5 and 1 m/s (M-FSK). Seconds from the sound's end until the frame is told, median:

| frame | before | now |
|---|---|---|
| ultra-qpsk-x7 and its receipt, -3 .. +10 dB | 1.25 | 0.17-0.24 |
| the same, -5 dB | 1.25 | mostly the same |
| ultra-room-fsk16 and its receipt, -9 and -7.5 dB | 1.23 | 0.11 |
| ultra-room-fsk64 | 1.97 | 0.87 |
| its receipt | 2.73 | 1.63 |

**Lost**: QPSK none of those heard before; fsk16 1 lost and 7 won of 840, fsk64 none lost of 840. **Without the follower** the QPSK frame is lost amid a movement
(5 cm at 1 Hz, +5 dB: 0 of 42; 42 with it), a shorter follower (0.5 s) costs a sixth to a half of the frames near the threshold.
**False ends**: noise that jumps by 20 dB, 5600 s: 2 copies, no message. **Whole sessions** (`link_audio session`, 14 each, seconds, median), all delivered:
300 bytes at 15 dB 9.7 -> 8.9, at 3 dB 12.3 -> 11.4; 3 kB at 8 dB in an echo with fades 46.1 -> 42.6.

### E113 Run 76: what was lost, the start or the data

2026-12-30. The PC's recording, 954 s; every transmission of the phone by air-qpsk or air-16qam looked at where it lay: the mark's best score, the header read from there, the first block demodulated from there.

| transmission | one arrival (0.42 asked) | the header from there | codewords of the first block |
|---|---|---|---|
| near, 2 messages (found) | 0.35-0.36 | read | 8 of 8 |
| away, 2 messages (found) | 0.30-0.35 | read | 7, 6 of 8 |
| 78d7, found by its end only | 0.31 | read | 6 of 8 |
| c125, lost | 0.30 | read | 8 of 8 |
| ed46, lost | 0.30 | read | 7 of 8 |
| 398d by air-16qam, lost | 0.31 | read | 0 of 48 |
| 78be, lost | 0.25 | read | 0 of 8 |

Beside each mark the noise scored 0.12-0.16. **The rules** over both recordings (26 starts and ends): marks / headers read

| rule | the PC | the phone |
|---|---|---|
| share 0.85 (B51) | 36 / 14 | 835 / 26 |
| share 0.75 | 55 / 23 | 2634 / 26 |
| share 0.65 | 192 / 24 | 2981 / 26 |
| ... or 0.6 with an arrival of 0.22 | 46 / 24 | 835 / 26 |
| **... or 0.4 with an arrival of 0.20** | 47 / 25 | 838 / 26 |

**The link's changes** (J33), `link_sim`: `stress` over seeds 0-6000, 100,000-108,000, 200,000-208,000, 300,000-308,000: delivered 50,165 before, 50,177 now, links lost 11,000 and 10,981. A reply in the kind once heard, for good: 50,033 and 11,117.


### E114 Runs 78-80: a room's noise in the hopping blocks, a header beside its mark, what the link forgot

2026-12-30 / 31.

**The noise of every tone** (B54). Blocks decoded of 60 a point, the level common to the four groups -> of every tone:

| block | white noise | the author's room, recorded |
|---|---|---|
| room-fsk16 short | -10 dB: 20 -> 34 | echo, -7 dB: 18 -> 42 |
| room-fsk64 short | echo, -12.5 dB: 28 -> 27 | -15.5 dB: 1 -> 36; echo, -14 dB: 0 -> 16 |
| room-fsk64 | no loss | echo, -11.5 dB: 10 -> 34 |

About 1 dB in the room, nothing lost in white noise. Run 78's lost block decodes.

**A short header beside its mark** (B54), the recordings of runs 76, 78 and 79: 163 headers read, 167 with the six shifts, none of them false. Simulated, 12 echoes within 12 ms at 3 dB: 16 -> 24 of 60.

**The link's changes** (J34, J35), `link_sim`. `stress`, seeds 0-6000, 100,000-108,000, 200,000-208,000, 300,000-308,000: delivered 50,177 before, 50,091 with J34 alone, 50,408 with J35 too; links lost 10,981, 11,074, 10,935; transmissions 981,500 -> 937,800, 0 faults.
`away 1500`, A heard as before and B 31 dB quieter (run 80's case), seconds of the four messages and of 40 kB: 12.7 11.8 8.9 13.0, 39 before; 12.2 14.8 9.4 15.2, 37 with J34 alone; 12.2 8.9 8.9 7.3, 31 with J35, both at once 0.12 -> 0.03.
A 31 dB quieter: messages the same, all delivered 98.8 -> 99.1 %, 600 bytes 200 -> 217 s in the median. `room`: the same within its spread, swinging 0-10 % faster.
