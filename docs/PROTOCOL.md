# Phonon: protocol specification

Status: **draft, not frozen** (rewritten 2026-12-26 for the format of 0.7.0, which reads nothing of
0.6.0 and older: DECISIONS C13). Header version 2 (counted anew in 0.7.0), packet v5, wrapped file v2, sealed v1,
signed v2, two-way link version 2. This document describes what is on air, bit by bit, and what a
transmitter and a receiver must do so that independent implementations interoperate.
It was first written from the Python code; the reference is now the Rust core
(`core/phonon-core/src/`, DECISIONS H1), whose module names the sections give: where
the two disagree, the core is right and this document has a bug.

Companion documents: [DECISIONS.md](DECISIONS.md) (why it is like this, what was
rejected, the trade-offs), [ARCHITECTURE.md](ARCHITECTURE.md) (the code's layers, threads, what
a second implementation must match), [DESIGN.md](DESIGN.md) (the research log with all measurements).

**Normative** = required for interoperability (a different choice breaks decoding).
**Transmitter policy** = a choice the sender makes; the receiver does not need to know
it (it reads everything it needs from the headers). **Receiver behaviour** = how the
reference receiver works; another receiver may do it differently and better.

Contents:
1. Conventions
2. Layers and data flow
3. The signal on air: transmission, segments, blocks
4. Preamble
5. Segment header
6. Modems (4-FSK, OFDM profiles)
7. FEC and interleaving
8. Packets
9. Fountain code
10. Objects and layouts (pictures)
11. Files, text, voice, encryption, signatures
12. Analog pictures (air-analog)
13. Near ultrasound (ultra-*)
14. Doppler pilot
15. Receiver behaviour (reference)
16. Identifiers and versioning rules
17. Test vectors
18. Known issues of the specification (fix before freezing)
19. The M-FSK modems (fsk16 / 64 / 256, experimental)
20. The slow OFDM modems (room-qpsk-x*, ultra-qpsk-x*, experimental)
21. The two-way link (experimental)

---

## 1. Conventions

- Sample rate **48 000 Hz**, mono, float samples in [-1, 1]. A sound card at another rate
  is resampled to 48 kHz by the receiver.
- Integers are **big-endian**. Bit order inside a byte is **MSB first** everywhere
  (modulation, LDPC, scrambler output).
- `fmix32(h)`: the MurmurHash3 32-bit finalizer, all arithmetic mod 2^32:
  `h ^= h >> 16; h *= 0x85EBCA6B; h ^= h >> 13; h *= 0xC2B2AE35; h ^= h >> 16`.
  Used for every pseudo-random sequence that must be reproduced exactly. Never a
  linear generator over GF(2) (xorshift broke the fountain code once, see 9).
- `CRC-32`: zlib / IEEE 802.3 (poly 0x04C11DB7 reflected, init 0xFFFFFFFF, final XOR).
  `CRC-16`: CRC-16/CCITT-FALSE (poly 0x1021, init 0xFFFF, no reflection, no XOR), i.e.
  Python `binascii.crc_hqx(data, 0xFFFF)`.
- Reed-Solomon: GF(2^8) with primitive polynomial 0x11D, generator alpha = 2, first
  consecutive root 0 (fcr = 0), systematic: message bytes then parity bytes. This is
  `reedsolo.RSCodec(nsym, nsize=255)` with its defaults. A shortened code is the same code with
  fewer message bytes. Only analog's meta frame (12) uses it: a segment header is a polar code (5),
  a packet LDPC (7).
- SNR, when quoted, is in a 3 kHz noise bandwidth against the signal's mean power.

## 2. Layers and data flow

```
TX: picture / file / text / voice
      -> content codec (WebP; or a wrapped file: 11)      [optional: sign, seal]
      -> objects (one or more byte strings, 10 / 11)
      -> per object: K source + R repair fountain symbols (9)
      -> packets: header + symbol + CRC-32 (8)
      -> FEC: one packet = one 255-byte LDPC codeword (7)
      -> blocks of D codewords, interleaved (7)
      -> modem: a block -> a fixed number of samples (6)
      -> segments: preamble + segment header + blocks (3, 4, 5)
      -> [ultra: shift up 17 kHz (13)] [Doppler pilot (14)] -> audio
RX: the reverse; it needs no settings (everything is in the segment headers).
```

The analog picture modem (12) replaces everything between "objects" and "modem"
with its own body; it shares the preamble and the segment header.

Names (informative, not on air; README "Names", DECISIONS A6): the layers from "objects"
to "FEC" are **AFT** (Acoustic Fountain Transport). The modems are grouped in **PHY
profiles**: ADP-1 (air-\*), AHP-1 (fsk4, narrow-\*, room-\*), AQP-1 (ultra-\*), AAP-1
(air-analog), AXP-1 (reserved: cable). The modem id (5, 16) implies the PHY
profile; the preamble and the segment header are shared by all of them.

## 3. The signal on air

### 3.1 Transmission

```
| lead 0.3 s | [lead-in tone] | segment | segment | ... | segment | [postamble] | tail 0.3 s |
```

- Lead and tail: silence (`LEAD_SILENCE_S = TAIL_SILENCE_S = 0.3`; an extreme modem 0.1 and 0.05; in a
  link through the air the lead is 0.1, before a modem with a pilot 0.2). Transmitter policy,
  but the Doppler pilot (14) runs through them, and the receiver relies on ~0.2 s of
  pilot before the first preamble (14).
- Lead-in tone (transmitter policy, off by default; `TxParams.lead_in_s`): a steady
  1500 Hz tone of that length (amplitude 0.5, 5 ms fades), then 20 ms of silence, before
  the first preamble. It keys a radio's VOX and lets a squelch / CTCSS open before the
  preamble. The receiver ignores it (a steady tone scores <= 0.2 on the preamble search).
- Postamble: 3.5.
- The whole signal is scaled by `AMPLITUDE = 0.5` (transmitter policy: headroom).
- A transmission has one or two **parts** (3.3). Every segment header carries
  `image_id`, `first_block` and `total_blocks` of the whole transmission.

### 3.2 Segment

```
| preamble 0.39 s | gap 20 ms | segment header | gap 20 ms | block | block | ... |
```

- The header is one of five kinds: robust (2.05 s), fast (0.19 s), air (0.80 s), ultra (0.62 s), short (0.10 s),
  see 5.2; the preamble's blip says robust or not (4).
- **A segment of an extreme modem, and of an `air-*` modem from QPSK up, starts shorter** (DECISIONS B46, B51): `| start mark 20 ms (4.1) | short header 0.10 s | block | ...`,
  no gaps: 0.12 s (5760 samples) for 1.23.
- `n_blocks` blocks follow, back to back, each exactly `samples_for_bytes(D * 255)`
  samples of the modem (6). No gaps between blocks or between segments.
- **Normative** (the receiver places segments whose preamble was lost with it, 15):
  blocks per segment `B = clamp((2 * 1440000 + b) // (2 * b), 1, 255)`, b = block
  samples (1 440 000 = 30 s, `SYNC_INTERVAL_S`; integer division, i.e. 30 s / block
  rounded half UP). Every segment of a part has B blocks except the last, which holds
  the remainder. An extreme modem (6.5) has them too (22 blocks of extreme-4096qam, 20 of -16384qam; B = 255 until TX-41),
  but no postamble (3.5).

### 3.3 Parts

All segments with the same (modem, fec, depth) form a part. Normally one
part. Hybrid picture mode (10) sends the preview in its own part first, with the next
more robust modem (`tx::more_robust`: e.g. air-16qam -> air-qpsk, both extreme ones -> air-1024qam, ultra-* stay
ultra-*), interleaving depth 1 unless the profile has `min_block_symbols`. Block
numbers (`first_block`) run across all parts.

### 3.4 Block

A block is D codewords of 255 bytes, interleaved (7.3), = D x 255 bytes = D x 2040
bits, modulated as one unit (6). The FEC rate and D are in the header.

### 3.5 Postamble

Right after the last block of the transmission (where a next segment would start):
`| preamble | gap 20 ms | header | gap 20 ms |`, the header a copy of the last segment's
header with the postamble bit set ("this header describes the segment that ENDS here"). A
postamble may come in the FAST kind whatever the modem (the exception to 5.2's rule). The described segment starts `n_blocks * block_samples +
sync_len` samples before the postamble's preamble (sync_len = preamble + gaps + header).

Use: a receiver that missed the start (joined late; VOX or squelch cut the first
preamble) finds the transmission at its end and decodes the audio it kept; every receiver
learns that the transmission ended (not a fade).
Receiver behaviour (reference): when a one-segment part's preamble AND postamble are
heard, their distance over the sent one is the clock ratio (error ~3 ppm): a candidate of
the clock search on the first blocks, and the clock of the second pass if none was found.

Transmitter policy (`TxParams.postamble`, None = auto), not for analog and never for the extreme modems
(DECISIONS B46: who misses their start gets nothing): one postamble, in the
modem's own kind when that is air or ultra, in the robust kind for narrow's widths that do not hold the
fast header (6.3: @0.9, @1.5), else in the fast kind (0.60 s), whatever the length. Until TX-18 a transmission of one segment had it in its own header kind, 2.97 s
for the robust modems (DECISIONS C4).

## 4. Preamble (`sync.rs`, `signals.rs`)

Normative. 0.39 s, peak amplitude 1.0 before `AMPLITUDE`.

Conventions for every continuous-phase signal here and in 5.2 / 6.2: the phase is the
INCLUSIVE running sum of the frequency, `phase[n] = 2 pi / 48000 * (f[0] + ... + f[n])`
(so sample 0 already has phase 2 pi f[0] / 48000), and the signal is `sin(phase[n])`. A
fade of r samples multiplies the first r samples by `w[n] = 0.5 - 0.5 cos(pi n / r)`,
n = 0 .. r-1, and the last r samples by w reversed (w[r-1-n]).

1. **Costas pattern**, 7 slots of 50 ms (2400 samples), continuous phase sine, 5 ms
   (240-sample) fades at its start and end. Slot i carries
   `TONE_HZ[COSTAS[i]]`, `COSTAS = (3, 1, 4, 0, 6, 5, 2)`,
   `TONE_HZ = (775, 1010, 1245, 1425, 1595, 1745, 1960)` Hz
   -> 1425, 1010, 1595, 775, 1960, 1745, 1245 Hz.
   (Tones deliberately off a regular grid: lowest timing side lobe, DESIGN M8.)
2. **Gap** 10 ms (480 samples) of silence.
3. **Blip**: linear chirp, 30 ms (1440 samples), `sin(2 pi (f0 t + 0.5 k t^2))` with
   t = n / 48000, n = 0 .. 1439 (phase 0 AT sample 0), k = (f1 - f0) / 0.03 s, 2 ms
   (96-sample) fades. **Up 800 -> 2000 Hz =
   the robust header follows; down 2000 -> 800 Hz = the fast header follows.**

Test vectors: `preamble_robust`, `preamble_fast` (17); from this text:
`tests/test_spec.py::test_preamble_from_spec`.

Receiver behaviour: coarse search on a 6 kHz decimated copy (share of band energy on
the 7 expected tones, per slot, 5 ms hop, +-300 Hz offset in 5 Hz steps, threshold
0.15), refinement on 48 kHz (joint timing / offset correlation, then offset from the
phase turn within the tones, then timing from the blip's matched filter, which also
gives its direction). Details in `sync.rs`'s module comment. A preamble scoring 0.3 or
more is trusted on its own; one from 0.15 to 0.3 only with a clear blip and a header that
decodes (RX-34, DESIGN E57: ~4 dB lower, and speech or noise found that weak is dropped).

### 4.1 The start mark (extreme modems, air from QPSK up)

Normative. In the preamble's place: a linear chirp from 1000 up to 16 000 Hz, 20 ms (960 samples),
`sin(2 pi (f0 t + 0.5 k t^2))`, t = n / 48000, k = 15 000 Hz / 0.02 s, 2 ms (96-sample) fades (4). From the faded chirp its
least-squares fit by the six signals `u^p cos(2 pi 7000 t)`, `u^p sin(2 pi 7000 t)`, p = 0, 1, 2, u = n / 480 - 1, is taken away
(since TX-46: else a receiver following the pilot (14) takes that part for it), then it is scaled to peak 1.0, before
`AMPLITUDE`. The short header (5.2) follows at once. Vector `start_mark`; from this text:
`tests/test_spec.py::test_start_mark_from_spec`.

Receiver behaviour (`sync::find_marks`): the correlation with the mark over the powers of both, 0.42 or more, in the audible
band. Among echoes with no direct sound no single arrival reaches that; there the correlation's energy over 12 ms is taken
together: 0.85 or more of the energy of the 32 ms of sound times the mark's (a mark gives up to 1.6, other sounds of the band
~0.6; 0.4 is enough where one arrival reaches 0.20, a weak mark in a room, DESIGN E113), and the mark stands at the strongest arrival in those 12 ms (DESIGN E104). Either way one whose header does not decode is dropped (DESIGN E100). It tells no frequency offset: these modems have the pilot (14).

## 5. Segment header (`header.rs`)

### 5.1 Fields (152 bits)

Packed without gaps, in this order, each most significant bit first:

| bits | field | notes |
|---|---|---|
| 3 | version | 2 |
| 1 | postamble | this header describes the segment that ends here (3.5) |
| 7 | modem | the modem's number (16.1) |
| 2 | fec | 0 ldpc (7/8), 1 ldpc23, 2 ldpc12 (7.2); 3 is garbage |
| 2 | rv | redundancy version 0..3 of the segment's codewords (7.2; DECISIONS D5) |
| 4 | depth | D, codewords per block, by its place in `DEPTHS` = (1, 2, 3, 4, 5, 6, 7, 8, 10, 12, 14, 16, 24, 32, 48, 64); an extreme modem's in `EXTREME_DEPTHS` = (1, 2, 4, 8, 16, 24, 32, 40, 48, 64, 80, 96, 112, 129, 155, 192) |
| 8 | n_blocks | blocks in this segment |
| 16 | first_block | index of this segment's first block in the transmission |
| 16 | total_blocks | blocks in the whole transmission (all parts); 0 = unknown |
| 16 | image_id | of the content (8) |
| 4 | kind | layout and codec together, by the place in `KINDS` below (append only) |
| 13 | width - 1 | pixels; a file: number of objects - 1; raw: 0; live video: the piece's number (10.5) |
| 13 | height - 1 | pixels; a file, raw: 0; live video: the stream's number |
| 4 | cols | layouts 1 and 2: tiles in a row, 0 reads as 1; layouts 4 and 5: the stream's objects (10.1, 10.2; 0 in layout 5: 10.4) |
| 4 | rows | layouts 1 and 2: rows of tiles, 0 reads as 1; layouts 4 and 5: the strips; live video: the piece's blocks |
| 3 | round | 0 = the transmission itself; "send more" round r (9): ((r - 1) mod 7) + 1; a repeat of a transmission (beacon, "send again") keeps its round and may change rv. In the two-way link: LINK.md 7 |
| 13 | first | layouts 2 and 5 (not 10.4): the bytes of object 0, the preview. All others: the upper bits of `rest` (together below 2^32) |
| 23 | rest | the bytes of all other objects together. A layout without a preview: `first x 2^23 + rest` |

`KINDS` (layout, codec): 0 (0, WebP), 1 (1, WebP), 2 (2, WebP), 3 (3, file), 4 (4, AV1), 5 (4,
black-and-white), 6 (5, AV1), 7 (5, black-and-white), 8 (0, file), 9 (6, file: live video, its form since TX-45). Layouts: 10, codecs: 8.1.

**The objects' lengths** (normative; the packets do not repeat them, 8): the objects after the preview are one
byte string of `rest` bytes cut into n pieces of `ceil(rest / n)` bytes, the last one what is left; n = the
layout's objects without the preview (10). An object that would begin past the end does not exist. A
transmitter whose objects are cut otherwise cannot say so and refuses.

**Code** (`polar.rs`): the 152 bits, then their CRC-24 = 176 bits in a polar code of 256 bits = **32 bytes
on air**.
- CRC-24: polynomial 0xB2B117 (5G's CRC24C), register started from 0xFFFFFF, bits in the order above, no
  final XOR; sent most significant bit first. A header of a two-way link's session s has `0x5A0000 | s`
  added to it by XOR (LINK.md 6).
- Places: u[0..256] holds the 176 bits in ascending places, all other u are 0. The places are the 176 with the
  smallest Bhattacharyya bound z_i, a tie to the lower place: z starts at 0.5, and for the bits of i from the
  highest (weight 128) to the lowest, 0: z = 2 z - z^2, 1: z = z^2.
- x = u G, Arikan's transform without bit reversal: x_j = the sum mod 2 of all u_i whose i has every 1 bit
  of j (i AND j = j).
- Order on air: x_j goes to place `order[j]`; order = Fisher-Yates over 0..256 (`for i in 255 down to 1:
  swap(i, x mod (i + 1))`, x the next output of the xorshift32 of 19.2, seeded with 0x9E3779B9). Packed MSB
  first into 32 bytes.

**Receiver validation** (a header failing any rule is garbage): the CRC matches (plain, or with the mask of the
session this receiver is in), version = 2, fec <= 2, the modem number names a modem (not a retired one), the
kind is in `KINDS`, `n_blocks` <= B (3.2), `first_block + n_blocks <= total_blocks` when total_blocks > 0, the layout and its sizes
as 16.3 (layouts 4 and 5: strips valid for the height, 10.1, and at least 1 object, but 10.4), an analog or
neural modem only with layout 1.

Receiver behaviour: a list decoder of 8 paths on soft bits, the CRC choosing the path. Against the header
until 0.6.0 (24 bytes, RS(40, 24), hard bits) it is read 1.6-5 dB lower and a fifth shorter.

### 5.2 Modulation of the header

- **Robust header** (`header-fsk4`): 4-FSK, 62.5 baud (768 samples = 16 ms per symbol),
  tones `1000 + 250 * GRAY[v] + hop[k mod 4]` Hz, `GRAY = (0, 1, 3, 2)`, hop =
  (0, 62.5, 125, 187.5) Hz for symbol k, 2 bits per symbol MSB first, continuous phase
  (inclusive running sum, 4), 1 ms (48-sample) fades at the start and end of the header. 32 bytes =
  128 symbols = **2.05 s**. Band 1000-1937.5 Hz.
- **Fast header**: the 32 bytes as one block of the OFDM modem `narrow-bpsk` (6.3, without
  the carrier turn), scrambler included: 4 symbols = **0.19 s**, band 400-2600 Hz.
- **Air header**: BPSK of the profile air80 with pilots 1 in 4 (6.3, without the carrier turn), one block of 8 symbols = 1173
  bytes: the 32 bytes repeated 36 times (copy k = bytes 32k..32k+31 of the block), then 21 zero bytes;
  scrambler, pilots and prefix (20 ms) as any air block. **0.80 s**, band 300 Hz - 20 kHz. It is read with
  frequency offset 0 (the pilot's dewarping, 14, removes the clock error and the Doppler; the preamble's own
  offset is biased by a long room echo: -2 Hz at 50 cm, DESIGN E28), and so is the data of these modems. The
  room modems send no pilot: their data is read with 0 too, the receiver's first-block check (15.3: the
  cyclic prefixes' offset) taking out what is left.
- **Ultra header** (since 2026-12-26, DECISIONS C14): `ultra-room-bpsk` (6.3, without the carrier turn), one
  block of 3 symbols = 135 bytes: the 32 bytes repeated 4 times, then 7 zero bytes. **0.62 s**, in the
  ultrasonic band (13). Read with frequency offset 0, as the air header.
- **Short header** (DECISIONS B46): one symbol of the air header's modem = 146 bytes: the 32 bytes repeated 4 times, then 18
  zero bytes. **0.10 s**. Read with frequency offset 0, as the air header.
- The receiver adds the copies' soft bits (reference; any combining is allowed).
- **Which**: `receiver::header_kind(modem)` (normative, the receiver checks it):
  1. every ultrasonic OFDM modem (`ultra-*`, `ultra-room-*`): ultra;
  2. every `extreme-*` modem, and every `air-*` modem but air-bpsk, air-analog and the neural pictures: short, after a start mark (4.1),
     no gaps (3.2); air-bpsk, those pictures and every `room-*` modem: air;
  3. the other modems whose modulation is 16QAM or denser: fast, unless their carriers are fewer than the fast
     header's 88 (narrow @0.9, @1.5): robust;
  4. otherwise robust.
  The blip (4) says robust (up) or not (down). In the audible band after a down blip the receiver tries the
  fast and the air header; the ultrasonic path tries the ultra header alone, whichever way the blip went. A
  header received in another kind than its modem requires is garbage (but 3.5's postamble). (The reference receiver
  also takes the air header with the `air-*` modems of point 2: the project's recordings from before TX-44 have it.)

## 6. Modems

### 6.1 Interface

A modem maps a block of `n` bytes to exactly `samples_for_bytes(n)` samples (so the
receiver knows where every block starts) and back; the reference demodulator also
returns per-byte quality (the meta frame's RS erasures), per-bit LLRs (LDPC, the header's polar code) and the block's timing
offset (clock drift tracking). Receiver behaviour (reference, DECISIONS B6): an LLR is
weighted by its carrier's |H|^2 / noise and by its symbol's trust (0 inside a dropout,
else 1 / the symbol's pilot scatter relative to the median symbol, at most 1).

### 6.2 4-FSK (`fsk4`, id 0)

Each block's bytes are XORed with the scrambler of 6.3 (`S[i]`, i = byte index in the block,
restarted every block; since TX-18 / RX-32: the zeros that fill a packet were a steady 1000 Hz
tone for up to 11 s). Then 250 baud (192 samples), 2 bits per symbol MSB first, tones
`1000 + 250 * GRAY[v]` Hz, continuous phase sine (inclusive running sum, 4), no hopping. All blocks of a segment are
modulated as ONE continuous-phase signal (no phase jumps between blocks) with 1 ms
(48-sample) fades at its start and end. 500 bit/s raw.

### 6.3 OFDM

**Profiles** (`ofdm::profile`; carrier spacing = 48000 / fft):

| profile | band (Hz) | fft | spacing | cyclic prefix | symbol | backoff* | carriers | for |
|---|---|---|---|---|---|---|---|---|
| narrow | 400-2600 | 1920 | 25 Hz | 384 (8 ms) | 48 ms | 192 | 88 (bins 16..103) | radio (FM, SSB, HF) |
| room | 800-8000, notch 6925-7075 | 7680 | 6.25 Hz | 2160 (45 ms) | 205 ms | 144 | 1128 (128..1280 minus the notch) | speaker -> mic across a room |
| air | 300-20000, notch 6925-7075 | 7680 | 6.25 Hz | 2160 (45 ms) | 205 ms | 144 | 3128 (48..3200 minus the notch; 3126 with ps = 6) | the same, fast, the phone lying still; cable |
| air80 (no modem's name: the air header, analog, neural) | 300-20000, notch 6925-7075 | 3840 | 12.5 Hz | 960 (20 ms) | 100 ms | 96 | 1564 (24..1600 minus the notch; 1560 with ps = 6) | air's shape until TX-35 (B41): close acoustics, cable |
| ultra | 400-3400 (baseband, 13) | 1920 | 25 Hz | 768 (16 ms) | 56 ms | 192 | 120 (16..135) | near ultrasound |
| ultra-room | 400-3400 (baseband, 13) | 7680 | 6.25 Hz | 2160 (45 ms) | 205 ms | 192 | 480 (64..543) | near ultrasound, a long echo |
| room-move (exp.) | 800-18000, notch 6925-7075 | 3840 | 12.5 Hz | 1440 (30 ms) | 110 ms | 144 | 1364 (64..1440 minus the notch) | speaker -> mic across a room, the phone moving in a hand |
| room-firm (exp.) | 800-7000, notch 6925-7075 | 3840 | 12.5 Hz | 1440 (30 ms) | 110 ms | 144 | 490 (64..553) | the same, slower and more robust |
| ultra-move (exp.) | 400-3400 (baseband, 13) | 1920 | 25 Hz | 768 (16 ms) | 56 ms | 192 | 120 (16..135) | near ultrasound, the phone moving slowly |
| extreme (exp.) | 300-20000, notch 6925-7075 | 7680 | 6.25 Hz | 480 (10 ms) | 170 ms | 96 | 3120 (48..3192 minus the notch) | the microphone at the speaker, or a cable; nothing moving, no echo |

\* backoff and the receiver settings (the channel estimate: DECISIONS B17, B29;
per-symbol timing) are receiver behaviour; band, fft, prefix and the notch are normative.

**Pilots 1 in 6** (normative, `ofdm::data_profile`, DECISIONS B30): narrow from 64QAM on and the BPSK and
QPSK of room and air have a pilot in every 6th cell, all other modems, every header (5.2) and
the analog pictures in every 4th; room-move, room-firm and ultra-move (DECISIONS B38) in every 2nd; extreme-4096qam in every 16th and
extreme-16384qam in every 12th (B45). `ps` below is that 16, 12, 6, 4 or 2. A narrow modem with ps = 6 has the band
400-2625 Hz, so 90 carriers (16..105).

**Widths of narrow** (normative, DECISIONS B31): a narrow modem's name may end in `@` and a width; its carriers
are then these bins, everything else as narrow. All hold the preamble and the robust header.

| width | first bin | carriers | band | default depth |
|---|---|---|---|---|
| (none) | 16 | 88 (90 with ps = 6) | 400-2575 (2625) Hz | 8 |
| @0.9 | 41 | 36 | 1025-1900 Hz | 3 |
| @1.5 | 29 | 60 | 725-2200 Hz | 6 |
| @2.7 | 13 | 108 | 325-3000 Hz | 10 |
| @3.6 | 16 | 144 | 400-3975 Hz | 12 |
| @4.2 | 16 | 168 | 400-4575 Hz | 16 |
| @5.1 | 16 | 204 | 400-5475 Hz | 16 |
| @6.0 | 16 | 240 | 400-6375 Hz | 24 |

**Notch**: every audible profile has the Doppler pilot's notch 6925-7075 Hz; it removes carriers
only where the band contains it (room, room-move, air, air80, extreme).
The air and the extreme modems also send the 7 kHz pilot (14); room leaves its notch empty (at 1 m the tone cost BPSK
2 dB), and so does room-move. ultra-move sends no 17.2 kHz pilot (13).

**Carriers**: bins `ceil(lo / spacing) .. floor(hi / spacing)`, minus bins whose
frequency lies inside the notch (inclusive), then truncated (from the top) to a
multiple of ps. The carrier INDEX j = 0..n-1 counts these bins in ascending order
(j < 4096: the pilot key below has 12 bits for it).

**Symbol**: an inverse real FFT of length fft with the carrier values on their bins
(all other bins 0), then the last `cp` samples copied in front (cyclic prefix).

**Pilots** (scattered): carrier j of symbol s (s counted from the block start) is a
pilot if `(j + s) mod ps == 0`. Its value is real `1 - 2 * (fmix32((s << 12) | j) & 1)`.
So every symbol has n/ps pilots, and every carrier is a pilot once in ps symbols.

**Carrier turn** (BPSK data modems only, DECISIONS B14): before the inverse FFT, carrier j's
value (pilot or data) is multiplied by `exp(i * pi * j^2 / n)`, n = the modem's carrier count
The receiver multiplies by the conjugate right after its FFT.
Not turned: every QPSK / QAM modem, the uneven modems, the fast, air and ultra headers and analog's
meta frame (real BPSK as before). Why: with every cell real a symbol is even in time, and so
is its clipping error, whose noise would then lie wholly on the data axis.

**Data**: the block bytes are zero-padded to fill whole symbols, then XORed with the
scrambler `S[i] = fmix32(i + 0xA5A5) & 0xFF` (i = byte index in the block, restarted
every block), then turned into bits MSB first, and mapped onto the data cells (= not
pilot) **symbol by symbol, carriers ascending**, `bits_per_carrier` bits per cell.

**Constellations** (`ofdm::modulation`):
- BPSK: bit b -> `1 - 2b` (real; then the carrier turn above).
- Square QAM with 2m bits: the first m bits select the I level, the last m bits the Q
  level, each through Gray-coded 2^m-PAM: level index i carries the bits of `i ^ (i >> 1)`
  MSB first; levels `-(L-1), ..., -1, 1, ..., L-1` (step 2, L = 2^m). Scale to unit mean
  energy: QPSK 1/sqrt(2), 16QAM 1/sqrt(10), 64QAM 1/sqrt(42), 256QAM 1/sqrt(170),
  1024QAM 1/sqrt(682), 4096QAM 1/sqrt(2730), 16384QAM 1/sqrt(10922). (QPSK: bit 0 -> +1.)

**Level** (transmitter policy): body RMS 0.3 before `AMPLITUDE`, or the PAPR target's
RMS `10^(-papr/20)` with iterative clipping + out-of-band filtering
(`ofdm::default_papr_db`, by profile and modulation; 8 rounds, each clipping at 0.95 of
full scale so that what the filter grows back stays under the final clip), then hard clip
to +-1. Different PAPR
handling is compatible; it only changes the clipping noise.

**Joining** (transmitter policy, TX-14, DECISIONS B16): the symbols are cross-faded, not
butted (a step at every joint splatters a click over the whole audio band). With
`w = 48` samples (1 ms, every profile) and `h = w / 2`: symbol s's periodic signal
`x_s(u) = body_s[(u - cp) mod fft]` (u counted from the start of its prefix, so
`0 <= u < cp` is the prefix itself) is taken for `u = -h .. sym + h - 1` (sym = fft + cp),
except from `u = 0` for the block's first symbol and up to `u = sym - 1` for its last,
multiplied by `g(u)` and added into the block at sample `s * sym + u`. `g` rises over the
first w samples of that span as `r(k) = sin^2(pi (k + 0.5) / (2 w))`, k = 0..w-1, falls
over its last w as `1 - r(k)`, and is 1 in between; a rise and the neighbour's fall
overlap sample for sample and sum to 1. The block keeps `n_sym * sym` samples. Level
(PAPR reduction on the bodies) comes before, the hard clip after. The cross-fades lie
outside the receiver's FFT window (it starts `cp - backoff` into a symbol and ends `backoff`
before its end, with `h <= backoff` and `w <= cp - backoff`), so demodulation needs nothing:
butted symbols (TX-13 and before) are read the same way. A receiver that re-modulates decoded
blocks (the echo canceller, 15) should join them as the transmitter does; ours always uses
TX-14's joining, which costs a little on TX-13 audio (DECISIONS B16).

**Samples per block** = `ceil(bits / bits_per_symbol) * (fft + cp)`,
bits_per_symbol = data cells per symbol (n - n/ps) x bits_per_carrier.

**Uneven modems** (`ofdm::uneven`, experimental, DESIGN E23, E99): a carrier's modulation goes by its frequency
(bin x spacing), from the table below: a dense one where the band is strong, a sparser one where it is weak, each with
its own constellation and scale. Data cells are filled in the same order, each taking ITS carrier's number of
bits, so the bits per symbol depend on the pilot row (s mod ps): a block has the fewest
symbols whose data cells hold all its bits, the bytes are zero-padded to those cells
(rounded up to whole bytes) before scrambling. Rules by modulation (header
kind, display) take the main modulation.

| modem | from (Hz): modulation | carriers of each | bit/s raw |
|---|---|---|---|
| air-1024qam-lo64 | 0: 64QAM, 2700: **1024QAM** | 384, 2744 | 108820 |
| extreme-4096qam | 0: 256QAM, 600: 1024QAM, 1000: **4096QAM**, 14000: 1024QAM | 256QAM 48, 1024QAM 1017, 4096QAM 2055 | 194195 |
| extreme-16384qam | 0: 256QAM, 600: 1024QAM, 1000: 4096QAM, 4000: **16384QAM**, 12000: 4096QAM, 16000: 1024QAM | 256QAM 48, 1024QAM 697, 4096QAM 1120, 16384QAM 1255 | 206865 |

(bold: the main modulation; raw: the mean over the ps pilot rows)

### 6.5 Modem list (ids are on air)

| id | modem | raw bit/s | default FEC | default depth | default repair | header (5.2) |
|---|---|---|---|---|---|---|
| 0 | fsk4 | 500 | ldpc12 | 4 | 10 % | robust |
| 1 | narrow-bpsk (**default**) | 1375 | ldpc12 | 8 | 10 % | robust |
| 2 | narrow-qpsk | 2750 | ldpc12 | 8 | 10 % | robust |
| 3 | narrow-16qam | 5500 | ldpc23 | 8 | 10 % | fast |
| 32-35 | narrow-64qam / 256qam / 1024qam / 4096qam (exp.) | 9375 / 12500 / 15625 / 18750 | ldpc23 | 8 | 10 % | fast |
| 64-112 | narrow at another width: 64 + 7 (w - 1) + m, w = the width's row in 6.3's table (1 = @0.9 .. 7 = @6.0), m = 0 bpsk, 1 qpsk, 2 16qam, 3 64qam, 4 256qam, 5 1024qam, 6 4096qam (exp.) | x carriers / 88 (90) | as narrow | 6.3 | 10 % | as narrow; @0.9, @1.5: robust |
| 10 | room-bpsk | 4585 | ldpc12 | 4 | 10 % | air |
| 11 | room-qpsk | 9171 | ldpc12 | 8 | 10 % | air |
| 13 | air-bpsk | 12707 | ldpc12 | 12 | 10 % | air |
| 45 | air-qpsk | 25415 | ldpc12 | 24 | 10 % | air |
| 46 | air-16qam | 45776 | ldpc23 | 48 | 10 % | air |
| 47 | air-64qam | 68663 | ldpc23 | 64 | 10 % | air |
| 49, 50 | air-256qam / 1024qam (exp.) | 91551 / 114439 | ldpc23 | 64 | 10 % | air |
| 22 | air-4096qam (exp.; air80 until TX-36) | 137327 | ldpc23 | 64 | 20 % | air |
| 29 | air-1024qam-lo64 (exp., uneven: < 2.7 kHz 64QAM; air80 until TX-37) | 108820 | ldpc23 | 64 | 20 % | air |
| 28 | air-analog (exp., 12) | - | none | - | - | air |
| 30, 31 | air-jscc-c16-ml, air-jscc-h16-ml (exp., neural, 12.2) | - | none | - | - | air |
| 23, 24 | ultra-bpsk / qpsk (exp.) | 1607 / 3214 | ldpc12 | 4 | 20 % | ultra |
| 25-27, 40, 41 | ultra-16qam / 64qam / 256qam / 1024qam / 4096qam (exp.) | 6429 / 9643 / 12857 / 16071 / 19286 | ldpc23 | 4 | 20 % | ultra |
| 42, 43 | ultra-room-bpsk / qpsk (exp.) | 1756 / 3512 | ldpc12 | 4 | 20 % | ultra |
| 44, 48 | ultra-room-16qam / 64qam (exp.) | 7024 / 10537 | ldpc23 | 4 | 20 % | ultra |
| 51 | ultra-room-256qam (exp.) | 14049 | ldpc23 | 8 (in the two-way link 4) | 20 % | ultra |
| 52 | ultra-room-1024qam (exp.) | 17561 | ldpc23 | 12 | 20 % | ultra |
| 53 | room-move-qpsk (exp.) | 12400 | ldpc12 | 6 | 30 % | air |
| 54 | room-firm-qpsk (exp.) | 4455 | ldpc12 | 4 | 10 % | air |
| 55 | ultra-move-bpsk (exp.) | 1071 | ldpc12 | 4 | 20 % | ultra |
| 56 | ultra-room-4096qam (exp.) | 21073 | ldpc23 | 16 | 20 % | ultra |
| 57 | room-move-16qam (exp.) | 24800 | ldpc23 | 12 | 30 % | air |
| 58 | extreme-4096qam (exp., uneven: 6.3) | 194195 | ldpc | 129 | none | short |
| 59 | extreme-16384qam (exp., uneven: 6.3) | 206865 | ldpc | 155 | none | short |
| 4-9, 12, 14-21, 36-39 | retired (acoustic-*, wide-*, room-16qam .. -4096qam: air has them, air-qpsk .. -1024qam of the old shape (B41), wide-64qam, narrow-analog, the DCT air-analog) | | | | | |

Defaults are transmitter policy (the header carries the actual choice, a depth of `DEPTHS`, 5.1). Default
depth: the profile's `default_depth` (narrow 8, its widths by 6.3's table; the others 4), or for a profile with
`min_block_symbols` (air, air80, room, room-move, room-firm: 8) the smallest of 4, 6, 8, 12, 16, 24, 32, 48, 64 whose block has
at least that many OFDM symbols; ultra-room-256qam 8, -1024qam 12, -4096qam 16 (6, 7 and 8 symbols);
extreme-4096qam 129 and -16384qam 155, what 8 and 9 symbols hold (1.36 and 1.53 s).
Short content on fsk4 and narrow-\*: when all its packets (source + repair, at
least 2; on fsk4 1 for a one-packet content, 9) fit into a shallower block than
the default, D = the smallest of `DEPTHS` that holds them, but a block of at least 8 OFDM symbols.
On the extreme modems: a content of one block takes the smallest of `EXTREME_DEPTHS` that holds it, from 64 (4 symbols;
extreme-16384qam from 129, 8 symbols); a longer one on extreme-4096qam the depth of 112 and 129 that takes the fewest symbols.

## 7. FEC and interleaving

### 7.1 Codeword

Every packet becomes ONE 255-byte (2040-bit) codeword. The packet size is therefore
fixed by the FEC:

| fec (5.1) | code | packet bytes | data bytes, OFDM and fsk4 (8) | data bytes, M-FSK and slow OFDM (8) |
|---|---|---|---|---|
| ldpc (0) | 5G NR LDPC, K 1784, 2040 bits sent, rate 7/8 | 223 | 216 | - |
| ldpc23 (1) | 5G NR LDPC, K 1360, 2040 bits sent, rate 2/3 | 170 | 163 | - |
| ldpc12 (2) | 5G NR LDPC, K 1016, 2040 bits sent, rate 1/2 | 127 | 120 | 108 |

### 7.2 LDPC: the 5G NR codes (`ldpc.rs`, `ldpc_nr.rs`)

The quasi-cyclic LDPC codes of 3GPP TS 38.212 5.3.2, with that document's base graphs and
shift tables (V_ij of Table 5.3.2-2 / -3), rate-matched here to one 255-byte codeword.

| fec | base graph | Z (set iLS) | kb | blocks kept (rows x columns) | columns n | checks |
|---|---|---|---|---|---|---|
| ldpc | BG1 | 88 (5) | 22 | 5 x 27 | 2376 | 440 |
| ldpc23 | BG2 | 144 (4) | 10 | 7 x 17 | 2448 | 1008 |
| ldpc12 | BG2 | 104 (6) | 10 | 12 x 22 | 2288 | 1248 |
| short192 | BG2 | 32 (0) | 10 | 14 x 24 | 768 | 448 |

(38.212's choices for K message bits with no CRC: BG2 if K <= 3824 and K / 2040 <= 0.67,
else BG1; kb = 10 on BG2 for K > 640, 22 on BG1; Z the smallest lifting size with
kb * Z >= K.)

**short192**: K = 192, **576 bits sent** (72 bytes) instead of 2040, everything else as
below. Not a packet code and no FEC id: the short M-FSK block (19.5) uses it and
names it by its own Costas arrays. 38.212 picks its Z with kb = 6 (K <= 192): Z = 32;
the code keeps BG2's 10 information column blocks, so columns 192 .. 319 are fillers. No
redundancy versions. Test vector `ldpc_short192` (24 message bytes, the vectors' message);
the table checked against two sources (`fec-lab check`, DECISIONS D1).

H: the first `rows` row blocks and `columns` column blocks of the base graph; an entry V_ij
becomes the Z x Z identity cyclically shifted by P = V_ij mod Z (row r of the block has its
1 in column (r + P) mod Z), an empty entry a zero block. (The extension rows dropped each
own one parity column that is never sent: they carry nothing.)

Codeword x (n bits, one per column of H):
- columns 0 .. K-1: the message bits, MSB first from the packet bytes;
- columns K .. kb Z - 1: filler bits = 0;
- columns kb Z .. n-1: parity, the unique x with H x = 0 (the parity part of H is square
  and invertible; any solver gives the same x).

Sent: the 2040 bits (short192: 576) x_c for c = 2Z, 2Z+1, ... in this order, skipping the
fillers (redundancy version 0 of 38.212 5.4.2.1), packed MSB first into 255 bytes (72).
The first 2Z columns and the parity past the last sent bit are punctured (never sent).

**Redundancy versions** (header field `rv`, 5.1; 38.212 5.4.2.1 with N_cb = the whole
buffer, no limited buffer). The same code extended to the WHOLE base graph (BG1 46 x 68
blocks, BG2 42 x 52; n = 68 Z or 52 Z columns, the shifts of the same table): x is the
unique codeword of that H with the same message and fillers. Its first `columns` columns
are exactly the x above (the extension rows each add one new parity column, the XOR of
the bits of its row, 38.212's identity part). The circular buffer is columns 2Z .. n-1
(N_cb = 66 Z on BG1, 50 Z on BG2); rv sends 2040 bits from buffer position
k0 = (0, 17, 33, 56)[rv] Z (BG1) or (0, 13, 25, 43)[rv] Z (BG2) on: x_c for
c = 2Z + (k0 + j) mod N_cb, j = 0, 1, ..., skipping the fillers, until 2040 bits are taken
(wrapping past the end of the buffer), packed MSB first into 255 bytes. rv 0 is the
codeword above. Every codeword of a segment uses its header's rv; the receiver may add the
soft bits of the same codeword's receptions with any rv at their buffer positions and
decode the whole graph (receiver behaviour: weighted as in 15). rv 3 alone decodes on a
good channel (it holds the message bits); rv 1 and rv 2 alone mostly not (parity).
Which rv a repeat sends is transmitter policy (DECISIONS D5): a transmission sends rv 0.

Receiver behaviour (not normative): the decoder of 7.2a on this H; punctured bits start
with LLR 0, fillers as known zeros; normalization factor 0.75 for ldpc12, 0.8 for ldpc23,
ldpc (DESIGN E39) and short192 (E63).

Locked by the three codeword vectors and the three codes' rv 1-3 vectors (17); the circulant table (`ldpc_nr.rs`, generated
from ldpc-toolbox's 38.212 tables) is checked against a second source (syndrome's 38.212
tables) by `core/fec-lab check`, and `python/tests/test_spec.py` rebuilds the bit layout
and the rate matching from this text.

### 7.2a LDPC: the regular codes (`ldpc.rs`; not on air since the header of 5.1)

Kept in the code and its tests for comparisons; no header can name them.

Normative construction of the parity-check matrix H (M = 2040 - K checks c = 0..M-1,
column weight 3). Variables v = 0, 1, ..., 2039 in this order each get 3 distinct checks,
edge e = 0, 1, 2 one after another. For edge e of v:
1. candidates = the checks not yet chosen for v;
2. for e >= 1: remove from the candidates every check that shares a variable with one of
   v's checks chosen so far (a variable u < v that is already in that check and in the
   candidate: this would close a 4-cycle), **unless that would remove all of them**;
3. among the remaining candidates keep those with the lowest current degree (number of
   variables already connected);
4. among those take the one with the smallest `fmix32((v << 16) | (c << 2) | e)`.
The order of steps 2 and 3 matters: the other order gives a different H for the rate-7/8
code. Variable v is added to its 3 checks after all three are chosen. Locked by the three LDPC
codeword vectors (17) and an independent implementation (`tests/test_spec.py`).

Systematic encoding: a column of H is a **pivot** if it is not a sum (GF(2)) of the
columns before it. All three codes' H have full rank M (checked), so there are exactly M
pivots and K non-pivot columns. Message bit i (MSB first from the packet bytes) goes to
the i-th non-pivot column in ascending order; the parity bits on the pivots are then
determined: the codeword is the unique x with H x = 0 (any solver gives the same x; the
reference uses Gauss-Jordan elimination). The 2040 codeword bits are packed MSB first into
255 bytes.

Receiver behaviour: layered (check by check) normalized min-sum (factor 0.8), up to 50
iterations, early stop when all checks hold; only codewords not yet decoded iterate. The
core computes in f32, 8 codewords side by side (SIMD lanes; a codeword's result does not
depend on its neighbours). (The retired Python receiver flooded with factor 0.75,
DECISIONS D1.)

### 7.3 Interleaving

A block of D codewords c_0 .. c_{D-1} is sent **column by column**: byte i of
codeword r is at block position `i * D + r`. For LDPC the 8 bits of a byte travel
together (the LLRs are de-interleaved per byte).

**By frequency** (EXPERIMENT, normative for `room-move-*`, `interleave::places`, DECISIONS B38): each codeword stays in one part of the
band. The parts Q = the largest of 4, 3, 2 that divides D (none does: the order above). Let R be the data bits of one OFDM symbol
(1364 for room-move-qpsk).
1. The block positions b = 0 .. 255 D - 1 are sorted by `(8 b + 4) mod R` (where the byte's middle stands among the symbol's data bits, low
   carriers first), equal ones by b.
2. That list is cut into Q equal parts, part q for the codewords q D/Q .. (q + 1) D/Q - 1.
3. Each part is sorted by b again; its k-th position (from 0) holds byte `k div (D/Q)` of codeword `q D/Q + (k mod (D/Q))`.

## 8. Packets (`packet.rs`)

**The whole packet** (what the CRC vouches for; on air in M-FSK and slow OFDM blocks, which have no segment
header):

| offset | size | field |
|---|---|---|
| 0 | 1 | version = 5 |
| 1 | 1 | codec: the content codec (8.1) |
| 2 | 2 | image_id |
| 4 | 1 | obj: object number (10, 11) |
| 5 | 3 | obj_len: object length in bytes (<= 16 777 215) |
| 8 | 2 | esi: encoded symbol id (9) |
| 10 | n | data: one fountain symbol, n = packet bytes - 14 |
| 10+n | 4 | CRC-32 of bytes 0 .. 9+n |

**On air in an OFDM or fsk4 block** (normative, DECISIONS D8): only what the segment header does not say,
`obj (1) | esi (2) | data (n = packet bytes - 7) | CRC-32 (4)`. The CRC is still that of the whole packet
above, with codec, image_id and obj_len (5.1) taken from the segment's header: a packet of another transmission,
or under a wrongly read header, fails it. A packet whose obj the header's layout does not have is dropped.

- `image_id = CRC-32(object 0 || object 1 || ...) & 0xFFFF` over all objects of the
  transmission in order, without their padding (normative since RX-52, DECISIONS D7; before,
  transmitter policy). It is the same in all packets and headers of a transmission and the
  same for the same content, however it is cut into objects and symbols, so a later
  transmission of the same picture adds to what a receiver kept.
- Receiver behaviour (normative): the content is complete when every object of the header's
  layout is solved AND the objects joined give the image_id. Otherwise packets of something
  else are among them: nothing is given out as received, and the next transmission with this
  image_id is heard, not skipped. Packets whose codec, obj_len or symbol size n differ are
  never solved together as symbols of one code.
- Exceptions: a short M-FSK block has no image_id (19.5: its record's CRC stands in); an
  analog or neural picture has no packets.
- A packet with a bad CRC or another version is dropped (the CRC catches the LDPC
  "corrections" to a wrong codeword).
- K of an object = `ceil(obj_len / n)` (at least 1); every packet, or its header, tells it.

### 8.1 Content codec registry (since 2026-11-29, DECISIONS E6)

| codec | content |
|---|---|
| 0 | never used |
| 1 | WebP picture objects (10) |
| 2 | a wrapped file (11) |
| 3 | an AV1 picture in strips, one byte stream (layout 4, 10.1; since 2026-12-14, DECISIONS E9), or the same after a preview (layout 5, 10.2, 10.4; DECISIONS E11) |
| 4 | a black-and-white picture in strips, one byte stream, lossless (layout 4, 10.3; since 2026-12-16, DECISIONS E12; layout 5 only as 10.4) |
| 5 .. 254 | reserved for later codecs (picture codecs such as JPEG XL, neural image codecs) |
| 255 | never used |

All packets of a transmission carry the same codec (a segment header says it by its `kind`: a new codec
there is a new number of `KINDS`, 5.1). Receiver behaviour (normative):
decode only the codecs it knows. A packet with another codec is dropped (its codeword
still counts as decoded for the receiver's own tracking) and never handed to a decoder
of another codec; a transmission of which only such packets arrived is reported as
"content in a newer format (codec N): update". A new codec = a new number here, the
same commit as its decoder, test vector and DECISIONS record.

## 9. Fountain code (`fountain.rs`)

Systematic random linear code, one per object: over GF(256) for K <= 2048, over GF(2) above (DECISIONS D2).

- Source symbols: the object zero-padded to K x n bytes, cut into K symbols s_0..s_{K-1}.
- Encoded symbol esi (16 bits): `esi < K`: s_esi itself. `esi >= K`: the sum of all source
  symbols, each times its coefficient, byte by byte. The coefficients come from words:
  `key = ((image_id & 0xFFFF) << 16) | esi`; for word w = 0, 1, ...:
  `word = fmix32(key + (w + 1) * 0x9E3779B9 mod 2^32)`.
  - K <= 2048: byte j (j = 0..3, the least significant first) of word w is the coefficient of
    s_{4w + j}, a number of GF(256): bytes as polynomials over GF(2), bit i the coefficient of
    x^i, multiplied modulo x^8 + x^4 + x^3 + x^2 + 1 (0x11D); a sum is an XOR.
  - K > 2048: bit j (LSB first) of word w is the coefficient of s_{32w + j}: the XOR of the
    symbols whose bit is 1.
  - If all K coefficients are 0, coefficient `esi mod K` is 1.
- Any K linearly independent received symbols determine the object; K + m random ones
  fail with probability about 256^-(m + 1) (K <= 2048) or < 2^-m (above). Decoding by
  Gaussian elimination (receiver's choice).
- Transmitter policy: K source symbols then `ceil(K * repair)` repair symbols per object
  (repair default 10 %, air and ultra 20 %; the preview of layouts 2 and 5 100 %, at least 3), the
  total rounded up to whole blocks with more repair symbols: each to the object that has had the fewest of these for its
  size (the largest first; until TX-41 all to the largest). An extreme modem: none for a content of one block, else 1 %. Since
  TX-21 (DECISIONS D3, DESIGN E62): a content of ONE source symbol in all (a short text) on
  fsk4 / fsk16 / fsk64 / fsk256 gets no repair symbol unless the user chose a repair
  fraction: one codeword, half the airtime, measured 0 dB cost (fsk16 +0.7..0.8 dB).
  "Send more" round r sends `ceil(0.3 K)` NEW repair symbols per object (esi values no
  earlier round used), same image_id, so a receiver adds them to what it kept. The objects' packets are mixed evenly, so the
  first block has some for each (TX-42, DECISIONS B48).
- Test vectors: `fountain_repair_symbol` (K <= 2048), `fountain_repair_symbol_bits` (above; 17); the coefficients from this text:
  `tests/test_spec.py::test_fountain_from_spec`.

## 10. Objects and layouts (pictures, `picture.rs`)

The header's layout fields say how objects form the picture:

| layout_mode | objects |
|---|---|
| 0 raw | object 0 = opaque payload (tests) |
| 1 image | objects 0 .. cols*rows-1 = tiles, row-major (1x1 = the whole picture) |
| 2 preview | object 0 = a preview (ceil(w/4) x ceil(h/4)), objects 1 .. cols*rows = tiles |
| 3 file | objects 0 .. width-1 = pieces of a wrapped file (11); height 0 |
| 4 stream | objects 0 .. cols-1 = pieces of ONE picture stream (codec 3: 10.1, codec 4: 10.3); rows = its strips |
| 5 stream + preview | object 0 = the preview (10.2), objects 1 .. cols = pieces of the picture stream as in layout 4; rows = its strips. cols = 0: one object with a caption, the preview and the stream (10.4) |
| 6 live | objects 0 .. rows-1 = the blocks of a piece of live video (10.5) |

Tile borders (normative, integer arithmetic): x edge i = `(2 i width + cols) // (2 cols)`,
y edge j = `(2 j height + rows) // (2 rows)` (i * width / cols rounded half up).
Tiles are equally long on air (5.1): the shorter ones are filled up with zeros after the WebP file, which says its own length.
Every picture object is a complete WebP file (lossy, any quality: transmitter policy;
"greyscale" is a WebP of a grey picture) whose own width and height are exactly its place's: its
box's, the preview's ceil(w/4) x ceil(h/4) (normative since RX-53; our transmitter always did so).
A receiver reads the size from the file's head and does not decode another one: a WebP of 38
bytes can say 16383 x 16383 (DECISIONS A5). Transmitter policy: send order =
preview, then tiles from the centre outwards (`tx::send_order`), strips (a 1 x N grid,
the apps' picture mode "strips", ~64 rows each) from the top down, each object's packets
together (`TxParams.sequential`).

Receiver behaviour: shows the preview scaled up, every complete tile on top, and for
an incomplete object the top rows its received source symbols give (a WebP prefix
decodes top-down: the apps' `Pictures.decodePartial`).

### 10.1 AV1 picture stream (`av1_picture.rs`, codec 3, layout 4)

Header: layout_mode 4, width x height = the picture, grid = `(objects << 4) | N`: the
stream is cut into 1..15 objects (as a file: `filedata::split`, at most 2048 symbols each,
nearly equal; objects in order, concatenated = the stream), N = 1..15 strips.

Strips (normative): strip height `S = 8 * ceil(height / (8 N))`; strip i holds rows
`i S .. (i + 1) S - 1`, the last strip filled down to S by repeating the picture's last
row. N is valid for the height only if `(N - 1) S < height` (no strip of filling only);
a header with an invalid N is garbage. Each strip is its own AV1 still picture (AV1 spec;
a key frame, shown; size width x S; 8-bit), sent as raw OBUs with size fields, in this
order:

```text
12 00                temporal delimiter OBU
7A 02 i N            padding OBU with 2 bytes: the strip's index i (0-based) and N
0A ..                sequence header OBU (the same in every strip)
32 ..                frame OBU
```

The stream = strip 0, strip 1, ..., strip N-1, nothing between or after. The padding
OBU (which AV1 decoders skip, AV1 spec 5.3.1) lets a receiver find the start of a strip
after a hole: the 6 bytes `12 00 7A 02 i N`. Transmitter policy: 4:4:4, quality (the
encoder's scale) chosen by the sender; N = 1, 4 or 8 by the apps' setting;
objects sent in order, sequentially.

Receiver behaviour (not normative; the reference, DECISIONS E8 / E9, DESIGN E49): the
picture is shown as it arrives and after an incomplete transmission. Every source symbol
known (received or solved) is placed at its offset in the stream (an object not heard at
all: a gap as long as the longest one heard); strips are found by their 6 start bytes; each
strip is decoded from its start up to its first unknown byte, twice (unknown bytes 00, then
FF; the patched dav1d keeps the rows before an error, E8). The rows where the two decodes
agree, cut down to a multiple of 64 (AV1's superblock row) and then 8 rows less (the loop
filters), are shown as exact; the rest of the strip is not shown. A strip below a hole is
not touched by it. A complete strip is decoded once, as an ordinary AV1 picture.

### 10.2 AV1 picture stream with a preview (codec 3, layout 5)

Header: layout_mode 5; width, height and grid as in layout 4 (10.1), where `objects`
counts the picture stream's objects only. The transmission has `objects + 1` objects:

- **object 0, the preview** (normative): the same picture at `ceil(width / 4)` x
  `ceil(height / 4)`, as a picture stream of ONE strip in the form of 10.1 (strip height
  `8 * ceil(ph / 8)`, rows past the preview filled by repeating its last row; the padding
  OBU says `00 01`). One object, whatever its size.
- **objects 1 .. objects**: the picture stream of 10.1, cut as there; concatenated in object
  order they are the stream of layout 4.

Transmitter policy (`av1_picture::encode_preview`, `tx::object_repairs`, DESIGN E51; a preview over the header's
8191 bytes even at quality 1, of a detailed 8K picture, is left out: layout 4): the
preview is the picture shrunk (mean of each 4 x 4 block), at the highest quality whose
bytes stay within `PREVIEW_SHARE` = 2.5 % of the picture stream's (quality 1 when even that
is over: a small busy picture, e.g. the 640x480 test card at quality 60, gets ~4.6 %); its
repair fraction is that of the hybrid preview (9: 100 %, at least 3 symbols); it is sent
first (objects in order, sequentially), with the same modem (no separate part, unlike
layout 2's preview).

Receiver behaviour (not normative; the reference, `phonon-api` `Receiver::av1_picture`):
the picture stream is assembled as in 10.1 from objects 1 ..; once object 0 is complete it
is decoded (once) and every row of the picture that is not exact shows the preview scaled
up (bilinear, preview pixel i centred on picture pixel 4 i + 1.5); exact rows are the
picture's own. Without a complete preview the rows not exact are mid-grey, as in layout 4.

### 10.3 Black-and-white picture stream (`bilevel_picture.rs`, `jbig2.rs`, codec 4, layout 4)

For documents, schemes and maps: 1 bit per pixel (1 = black), lossless. Header, objects, N
and the strip height S as in 10.1 (layout_mode 4 only); strip i holds rows `i S ..
min((i + 1) S, height) - 1`: the last strip is NOT filled down. The stream = strip 0, ...,
strip N-1, nothing between or after; a strip is

```text
i N                  its index (0-based) and the number of strips, 1 byte each
..  FF AC            the payload: its rows as one JBIG2 generic region
```

Payload (normative): the arithmetic-coded data of the generic region decoding procedure of
ITU-T T.88 (ISO/IEC 14492) 6.2.5 with MMR = 0, GBW x GBH = the strip, GBTEMPLATE = 0,
TPGDON = 0, USESKIP = 0 and the adaptive pixels at their nominal places ((3, -1), (-3, -1),
(2, -2), (-2, -2)); coder and probability table: T.88 Annex E, every strip with fresh
statistics, ended by its FLUSH (E.2.9), so by the marker FF AC. No JBIG2 header of any kind is
sent. In words: pixel (x, y)'s context is the 16 pixels (x-2 .. x+2, y-2), (x-3 .. x+3, y-1),
(x-4 .. x-1, y), white outside the strip; each context has its own adaptive state.

Inside a payload FF is never followed by a byte above 8F (T.88 E.2.8), so FF AC occurs only at
its end: after a hole a receiver finds the next strip by FF AC and the two bytes behind it.

Transmitter policy: black and white by `threshold` (a pixel is black when it is at least 15 %
(adjustable) darker than the mean of the square of 1/8 of the width around it, optionally
after a 3 x 3 median); N = 8 (DESIGN E52); objects sent in order, sequentially. Symbol
dictionaries are not used: a similar character could replace the right one (DECISIONS E12).

Receiver behaviour (not normative): known bytes are placed as in 10.1; each strip is decoded
once, from its start to its first unknown byte. The decoder counts how far into the bytes
each row has read: the rows that needed nothing past the hole are exact, the others are
mid-grey.

### 10.4 A picture in one object (`picture::join_preview`, codecs 3 and 4, layout 5 with cols = 0)

What the two-way link sends (LINK.md), whose bursts carry one object each; any transmitter may. The one object:

| offset | size | field |
|---|---|---|
| 0 | 1 | C = the caption's bytes (0: none) |
| 1 | C | the caption, UTF-8 (a receiver drops control characters but the line feed) |
| 1 + C | 2 | V = the preview's bytes (0: none) |
| 3 + C | V | the preview, as object 0 of 10.2 |
| 3 + C + V | the rest | the picture stream of 10.1 or 10.3 |

Width, height and rows (the strips) as in 10.1. Its packets go in order, so the words and the preview come first. A black-and-white
picture (codec 4) has no preview. In a header the object's length is said as in a layout without a preview (5.1). Receiver behaviour: as 10.2, the offsets known once the bytes that say them are.

### 10.5 Live video (`live.rs`, codec 2, layout 6; since TX-45, DECISIONS E17, E18)

A camera's film without a known length. Its coded frames are one row of bytes, cut into the **blocks**; every few blocks a new
**piece** begins, a segment (3.2) with its own start, header and image_id, where a receiver can join. No postamble, no silence between
pieces: the next one's start follows the last block at once. Only on the modems with the short start (3.2); garbage on the others.

Header: width - 1 = the piece's number, from 0, after 8191 again 0; height - 1 = the stream's number, any, the same in all its
pieces; cols 0 or 1; rows = the piece's blocks, 1 .. 15; `rest` = the bytes of all its objects. Object n (from 0) is the content of
block n, all of the same length `rest / rows`, and every packet of block n is of object n: a block is read without the others.
The image_id is `make_image_id` (7) over the stream's number and the piece's (u16 little-endian each): no sum over the bytes, which
do not exist yet when the header goes out. So a receiver knows the next piece's whole header, and its place.

An object, little-endian:

| offset | size | field |
|---|---|---|
| 0 | 2 | the block's number in the stream, from 0, after 65535 again 0 |
| 2 | 2 | where in the row's part below the first frame begins that begins in this block; 0xFFFF: none does |
| 4 | the rest | the next part of the row of bytes |

The row, one record after another, across blocks and pieces:

| size | field |
|---|---|
| 1 | kind: 0 the rest of this block is nothing; 1 a frame; 2 a key frame; others: garbage |
| 2 | L, the length of the frame's data |
| kind 1: 1 | the low byte of the frame's number |
| kind 2: 2, 2, 2, 1, 1 | the frame's number; width, height (1 .. 2^20 pixels together); frames a second, 1 .. 60; the reserve in 0.1 s (since TX-46): how much later than the promptest frame another may come |
| L | the frame: an AV1 temporal unit (what an IVF frame holds) |

A frame's time is its number / the frames a second; a number that is not there was left out by the sender. A frame of kind 1 needs
all since the last key frame.

Transmitter policy: a block of 0.5-0.95, 0.95-1.3 or 1.4-2.3 s (the user's choice of the delay; the modem's longest where it has
none so long), of the depths that carry the most; at least 10 % of repair packets in each block; pieces of ~4 s; a key frame each
1, 2 or 4 s (2, 3, 4 under 2000 bytes a second); not on a modem under 800 bytes a second. Frames are left out when more waits than
a block and 0.7 of a key frame's time, which is also the reserve said.
Receiver behaviour: the next piece is read at its place whether or not its start or header is heard there; two blocks of one that
was not heard, without a good codeword: the stream is over. A player begins the reserve after the promptest frame. A piece is not kept for later, nor "received already", nor saved, nor read a second time. After a block that did
not come the row begins again at the next block's first frame, and nothing is shown until a key frame. The channel that the last
blocks showed helps a short one (DECISIONS B52), across the start of a piece too.

## 11. Files, text, voice, encryption, signatures

### 11.1 Wrapped file (`filedata.rs`, codec 2, layout 3)

Version 2 (since 2026-11-29, DECISIONS E6):

| offset | size | field |
|---|---|---|
| 0 | 1 | version = 2 |
| 1 | 1 | flags: bit 1 text (UTF-8), bit 2 voice (Ogg/Opus), bit 3 picture (a format the receiver knows by its signature: WebP, AVIF); bits 0, 4-7 = 0 |
| 2 | 1 | compression method: 0 stored, 1 zlib (RFC 1950); 2 .. 255 reserved |
| 3 | 4 | size of the content before compression |
| 7 | 4 | CRC-32 of the content before compression |
| 11 | 1 | N = name length (<= 200 bytes UTF-8) |
| 12 | N | file name (no directories; the receiver cleans it again) |
| 12+N | ... | content (compressed by the method) |

Receiver behaviour: a method or a version it does not know: "newer: update", never
decoded as something else. Version 1 (2026-11-25 .. 11-28) is still read: the same
without the method byte (the size at offset 2), flags bit 0 = zlib.
Reserved method numbers are given after the measurements (ROADMAP 19: LZMA, Zstandard,
Brotli, a dictionary for short messages, neural).

Objects: the wrapped (or signed / sealed) bytes cut into `n = ceil(len / (2048 *
symbol bytes))` nearly equal pieces (`step = ceil(len / n)`), at most 255. The symbol bytes are
those of the FEC the transmission is sent with (7.1), not of the modem's default one (until TX-28
the apps cut a plain file for the default). Header: layout_mode 3, width = n.

Transmitter policy: compress only when smaller; a name over 120 characters or 200 bytes is
cut before its extension; text = name `message.txt`, bit 1;
voice = Opus 6 kbit/s, 16 kHz mono in Ogg (`ogg.rs` repacks the pages), name
`voice_<time>.opus`, bit 2. A file: the apps send `file.<extension>` (or `file`) in place of
its own name unless the user allows it (Settings, "Send file names", off by default;
DECISIONS E13): the field itself is the same.

### 11.2 Signed (`signing.rs`), legal on amateur bands

Signed v2: `0x83 | time (4, unsigned, seconds since 1970-01-01 UTC, the sender's clock) |
N (1..16) | callsign (ASCII A-Z 0-9 / -) | Ed25519 public key (32) | wrapped file |
Ed25519 signature (64) over every byte before it`. Overhead 102 + N. The time is inside
the signature, so a replayed message shows its true (old) signing time; the receiver
shows it with the signature (v1, magic 0x82, had no time: replays looked new).

### 11.3 Sealed (`crypto.rs`), NOT allowed on amateur bands

`0x81 | kdf = 1 (Argon2id, libsodium crypto_pwhash v1.3) | ops | mem_log2 | salt (16)
| nonce (24) | XChaCha20-Poly1305 ciphertext + tag (16)`, AAD = bytes 0..43, key =
Argon2id(NFC-normalized UTF-8 passphrase, salt, ops, 2^mem_log2 bytes), 32 bytes.
Transmitter default ops 3, mem_log2 26 (64 MiB); receiver refuses ops outside 1..8 or
mem_log2 outside 13..26 (64 MiB: no more than a transmitter uses; 1..16 / 13..28 until
2026-12-02, DECISIONS E3). Overhead 60.

### 11.4 Order and recognition

Plain: wrapped. Signed: sign(wrapped). Encrypted: seal(wrapped). Both: seal(sign(wrapped)).
The first byte of the reassembled objects tells: 0x01 wrapped, 0x81 sealed, 0x83 signed.
A signed or sealed picture is sent as ONE picture file in a wrapped file with bit 3
(layout 3), never as tiles or strips (so a sealed picture looks like any file): a WebP
(`picture.webp`), or for an AV1 picture (codec 3) an AVIF file (`picture.avif`, the whole
picture as one still, ISO/IEC 23000-22; since 2026-12-14, DECISIONS E9), or for a
black-and-white picture (codec 4) a JBIG2 file (`picture.jb2`, T.88 Annex D.1 sequential
organisation, one page with one immediate lossless generic region coded as in 10.3, the whole
picture; since 2026-12-16, DECISIONS E12). Receiver behaviour: an AVIF is decoded from the AV1
data of its top-level `mdat` box; a .jb2 of any other form is kept as a file.

## 12. Analog and neural pictures (`analog.rs`, `air-analog`, id 28, experimental)

### 12.1 Line scan (`air-analog`)

No packets, no FEC: the picture's values ride on the air profile's OFDM carriers.

```
| lead | preamble (fast) | gap | header | gap | meta frame | gap | body | tail |
```

- Header: as 5, modem `air-analog`, fec "ldpc", depth 1, n_blocks 1, first = rest = 0,
  layout 1 (width, height, 1x1); an analog or neural modem with another layout is garbage.
- **Meta frame**: 22 bytes padded, + CRC-16 (1), + 16 Reed-Solomon parity bytes (1) = 40 bytes,
  modulated as the air header (5.2) with these 40 bytes repeated 29 times, then 13 zero bytes: `flags (bit 0 grey) | n_sym (2) | keep (1..32)
  | 18 bytes: log2 variance per kind (luma sum, luma difference, chroma) x 6
  coefficient bins (0, 1, 2-3, 4-7, 8-15, 16-31), b = 8 (log2 lambda + 4)`.
- **Picture -> row groups**: YCbCr (JPEG / PIL conversion) minus 128; group g = rows 2g,
  2g+1 (odd height: last row repeated): `[(Y0+Y1)/sqrt2 | (Y0-Y1)/sqrt2 | Cb | Cr]`,
  chroma = the picture box-resized to (w/2, rows/2); each part padded to whole
  32-sample segments by repeating its last value.
- **Per segment**: orthonormal DCT-II of 32 values; the first `keep` coefficients are
  sent, each multiplied by `g = lambda^-1/4` (lambda from the meta table), all g scaled
  so the mean of g^2 lambda over a segment's coefficients is 0.5.
- **Placement**: 12 channels = the air carriers cut into 12 equal index ranges
  (`j * 12 // n_carriers`); 4 FRONTS = horizontal strips of `ceil(G / 4)` groups;
  channel k serves strip `k mod 4`, sending in slot j the group
  `strip_start + j * 3 + k // 4`. Each channel's values fill its data cells symbol by
  symbol, carrier by carrier, 2 reals per cell (I, Q). Pilots as 6.3.
- **Training**: every 16th body symbol (s mod 16 == 0, s counted from the body start)
  carries known QPSK on all its data cells: data cell c (0-based among the symbol's data
  cells, carriers ascending) gets `((1 - 2 b0) + i (1 - 2 b1)) / sqrt2`, b0 / b1 = bit 0 /
  bit 1 of `fmix32(0xE4E4E4E4 xor ((s << 12) | c))`.
- **Blocks** (each modulated as 6.3: pilots and their values restart at its first
  symbol): `q, r = divmod(n_sym, 48)`; blocks of 48 symbols, and the remainder r is its own
  last block if r >= 24, else added to the last block (q = 0: one block of r). Every
  block starts at a multiple of 48, so the pilot pattern is the body-wide one and the
  placement above sees the carriers it describes. PAPR target 14 dB, pilot (14) added.
- **Size**: width x height <= 2^22 (and 16.3); n_sym must equal the value the receiver
  computes from (width, height, grey, keep).

Receiver behaviour: LLSE per coefficient with noise per carrier from the training
symbols; a channel below 0 dB SNR is dropped and its groups are interpolated from the
neighbouring groups; decodes block by block while the body arrives ("analog_progress"). A
decodable header inside the body ends the picture ("cut off") and is received, if the picture's
own signal is gone since: two training symbols after it correlate below 0.15 with their known
values. Else it is another sender's, or the picture had a fade, and the picture goes on (RX-54).

### 12.2 Neural pictures (`jscc.rs`, `air-jscc-h16-ml` id 31, `air-jscc-c16-ml` id 30, experimental)

DeepJSCC (DESIGN E27, DECISIONS F3): framed exactly as 12.1 (preamble, AIR header with the
neural modem's id, the meta frame, the body with its training symbols and blocks); the
meta frame has keep = 0, grey = 0, lam = 0. The model is named by the modem id; the
networks are not part of this specification (their files: apps/models), the values'
format is:
- **Picture**: width and height multiples of 16 (the transmitter centre-crops), at most
  848 x 480 either way round (the "480p" box cut to multiples of 16; DECISIONS F4). A
  header naming a neural modem with a bigger picture is invalid: the receiver drops it
  without running a network (`jscc::size_ok`). Pictures only: no files, text or voice.
- **Values**: the encoder's latent (C = 16, H/16, W/16) as C/2 complex values per place,
  value k in (channel, row, column) order = lat[c] + i lat[c + C/2], scaled to mean power
  1; n = W/16 x H/16 x C/2.
- **Sending order**: v[i] = z[p[i]], p = Fisher-Yates (i from n-1 down to 1, j = r mod
  (i + 1)) driven by xorshift32 (`x ^= x << 13; x ^= x >> 17; x ^= x << 5`, 32 bits)
  seeded with (0xE27 x 2654435761 + n) mod 2^32 (1 if 0). Vector: n = 1000 begins 861,
  153, 111, 223, 775, 509, 24, 831; n = 5 is [3, 4, 2, 1, 0].
- **Body**: the data cells of the non-training symbols, symbols in order, cells ascending,
  carry v[0..n), then 0; n_sym = the fewest symbols (training included) with room for n.
- **Picture id**: make_image_id(meta bytes, the first 64 values as int8 of round(64 x re),
  round(64 x im) interleaved, clipped to -128..127).

Receiver behaviour: per cell the equalized value and its reliability |H|^2 / N0 (N0 per
carrier from the training symbols, +-4 carriers, as 12.1); the decoder's input is
(C + C/2, H/16, W/16): re and im back in place (clipped at +-4), then log10 of the
reliability (at least 1e-3). No partial pictures: decoded when the body is complete, by a
streaming receiver on a thread of its own (the audio goes on meanwhile).

## 13. Near ultrasound (`ultra.rs`, ultra-*, experimental)

The whole transmission (lead, preamble, header, blocks, tail) is built exactly as an
audible one with the ultra or ultra-room profile (6) and the ultra header (5.2) in the
**baseband** 400-3400 Hz, then:

1. multiplied by `2 cos(2 pi 17000 n / 48000)` (17/48: an exact 48-sample table);
2. high-passed (linear-phase Kaiser FIR, 70 dB, transition 16.6-17.4 kHz, delay
   compensated) to remove the lower sideband: on air 17.4-20.4 kHz;
3. the ultra Doppler pilot (14) added: 17.2 kHz (not for ultra-move).

The header's modem id (ultra-*) confirms the band: a header read in the other band is
garbage. The ultrasonic M-FSK modems (19.6) have no header (their band says what they are)
and no pilot. Receiver behaviour: the same high-pass, a complex mix down, a low-pass, the
pilot's time warp removed (14), then the normal receiver.

## 14. Doppler pilot (`doppler.rs`)

A plain tone through the whole signal (lead and tail included): `0.12 cos(2 pi P n /
48000)`, n counted from the first sample of the transmission, before `AMPLITUDE` (~-11 dB of
the OFDM power), with fades (4) of r = min(960, n_total // 2) samples at both ends:

- every air-* and extreme-* modem, air-analog:
  **7000 Hz**, in the notch 6925-7075 Hz (6.3);
- every ultra-* and ultra-room-* OFDM modem but ultra-move-*, which sends none (DECISIONS B38): **17 200 Hz** (on air, below the band); the slow OFDM's
  ultrasonic modems (20) the same tone at amplitude 0.19; no M-FSK modem.

Receiver behaviour: follows the pilot's phase -> path delay D(t) (two-stage filter,
consistency gate: steady envelope + consistent phase steps for 100 ms, smoothing
+-40 ms), then reads the audio at t = s + D(s) (32-tap windowed sinc; ultra: cubic
Lagrange interpolation of the complex baseband, plus the rotation 2 pi 17 kHz D). Without a pilot the audio passes unchanged. The
audible receiver always runs through it, so transmissions without a pilot must not
contain a steady tone near 7 kHz for 100 ms (no carrier can sit there: 6.3). A tone followed while a
modem without a pilot is received is somebody else's: the delay then stands still (RX-57, DECISIONS B28).

## 15. Receiver behaviour (reference)

Not normative, but what the reference receiver relies on:

1. Audible path: dewarp (14), find all preambles (score >= 0.3, or >= 0.15 with a clear
   blip and a header that decodes, 4), read the header after
   each (kind from the blip, fast = the fast or the air header; if unclear or failing,
   the other kinds; robust header
   retried at -4, -8, -6, -2, -10, +2 ms in reverberant rooms). If nothing: the ultra
   path (13) on the same recording, with the ultra header alone.
2. Group segments into parts: runs, in time order, of segments with the same image_id, layout
   and settings, each where the one before it says (within 10 ms or 300 ppm); a repeat in the same
   recording is a part of its own (RX-52). Segment j of a part starts
   at anchor + j x segment length (a preamble timed by an echo: a block that lost codewords is tried where the
   symbols' prefixes repeat, `OfdmModem::cp_late`, from the window's backoff on (RX-62); more codewords there: the segment's window is moved); found preambles give exact positions, lost ones are
   interpolated (this also absorbs the clock drift and recovers blocks before the first
   preamble heard). A segment whose preamble was found but whose header did not decode
   starts with the frequency offset of the part's nearest preamble whose header did; the
   preamble's own estimate (weak, may be far off: DESIGN E55) is tried on the first block
   too, and the offset decoding more codewords is kept (RX-33, DECISIONS C11).
3. Per block: timing slope, common phase, then the channel of every cell as the
   least-mean-square-error (Wiener) sum of the pilots up to 6 symbols and 6 carriers away (on about its own carrier up to 16 symbols; an extreme modem's, further apart: 8 symbols and 16 carriers); how alike
   the channel is over time and frequency is read per ~200 carriers from the block's own pilots, each
   predicted from the others (RX-58, `wiener.rs`, DECISIONS B29, DESIGN E87); LLRs weighted by |H|^2 /
   the error expected in that cell, all constellations of one codeword in one unit; LDPC, the
   filler bits (7.2) surer than any soft bit at any input level (RX-55, DECISIONS B26). Clock drift from the preambles' spacing (within 300 ppm) or a search
   (+-15..105 ppm) when the first blocks fail; frequency residual checked on the first
   OFDM block of a segment: the preamble's offset, that + the pilots' residual, and (RX-13,
   when the block is not all decoded) that + the cyclic prefixes' turn (each prefix's second
   half against the symbol's end, unambiguous +-fs / 2N); the one decoding the most
   codewords is kept, the prefixes' only when strictly more (DECISIONS C8, DESIGN E32). A
   block longer than 13 symbols of a profile timed symbol by symbol (room-bpsk, room-qpsk)
   that is not all decoded is tried with one delay for the whole block, kept for the
   segment when strictly more codewords decode (RX-48, DECISIONS B22, DESIGN E78). An air or
   ultra block that is not all decoded is tried with the window in the middle of the prefix
   (backoff 480 / 384 / 768 for air / ultra / ultra-room), kept for the segment when more codewords decode or the
   SNR reads 1 dB higher, at most 2 vain tries a segment; the air header likewise (RX-49,
   DECISIONS B23, DESIGN E79); any OFDM block still not whole with the plain average of the pilots
   (over +-16 symbols for narrow, ultra and ultra-room, +-12 for the others: RX-51, DECISIONS B25,
   DESIGN E81), of which only the lost codewords are taken (RX-58). A block that fails is retried with the channel of the
   segment's earlier blocks added to its own (pilots only, decoded or not); a second pass
   with the channel estimate of all the segment's blocks. Still lost, a modem with a Doppler pilot, and the pilot's
   delay over the block is no straight line: the block's audio is read once more from the input, with the nearest
   straight line for a delay, then with one still delay (RX-61, DECISIONS B36); an extreme modem's block however
   straight the delay is, as the pilot's own tremble costs it codewords (RX-73, DESIGN E99). Still lost, air and extreme, and
   the pilot's level changes by 0.5 dB or more over the block: once more with that level made even (RX-77, DECISIONS B49).
   Still lost, a block of one
   modulation: in rounds, at most 8, every cell a pilot as sure as the soft bits after the LDPC decoder make it
   (RX-61, DECISIONS B37); no more in the segment after 2 blocks it did not help. Still lost (RX-9, DESIGN E26):
   the room's echo beyond the usable prefix is subtracted from a copy of the audio (the
   transmitted audio rebuilt from the receiver's decisions through `modulate_block`, the
   impulse response estimated from it; twice, deciding again in between), and the lost
   codewords retried. Every try only adds codewords that were lost.
   Timing is learned only from blocks where at least half the codewords decoded (a block
   half inside a dropout must not bias it). A postamble (3.5) is turned into the position
   of the segment it describes (a real preamble of that segment wins).
4. Packets with a good CRC go to the object's fountain decoder, one per way the object is
   cut (codec, obj_len, symbol size; at most 4, `whole.rs`): a repeat with another FEC adds
   to what is kept, and the source symbols one of them knows fill the holes of another. Solved
   objects that do not give the image_id (8) are tried again from this transmission's packets
   alone and, at its end, without each of the segments in turn (at most 8) (RX-52, DECISIONS
   D7). `RxMemory` keeps
   unfinished pictures by image_id across transmissions (8; one with under 8 packets goes
   first, else the oldest), and the soft bits of failed LDPC
   codewords are kept by (image_id, round, settings, block, codeword; not rv), on the
   positions of the redundancy versions' buffer (7.2), so a repeat of the same codeword
   (the same rv: Chase combining; another rv: incremental redundancy) that fails again is
   decoded from the sum of the receptions, each weighted by its SNR / its received power (DECISIONS D5).
5. Streaming (`stream.rs`): the same, block by block as the audio arrives, two bands
   (audible, ultra) in parallel; a final batch pass over the kept audio when a
   transmission ends incomplete. When the first header heard is not the transmission's
   first (first_block > 0), the kept audio before it (up to ~60 s) is decoded at once by
   the batch receiver on a thread of its own and its packets join the transmission's
   (RX-33, DECISIONS C11). Of an extreme one there is no final batch pass;
   who joins it late reads from the next segment on (RX-76).
   A segment's first block comes right behind the short header, whose sound is known once it is read: that sound's last
   symbol, received divided by sent, is the channel at every second carrier, and joins the block's pilots as one more
   symbol before it (turned to their phase and delay). First in a block of up to 5 symbols; in a longer one, or when
   codewords are lost, the other way is tried too (RX-75, DECISIONS B47).
6. A picture stream (codec 3 or 4) is decoded around its holes as 10.1 and 10.3 describe.

## 16. Identifiers and versioning rules

### 16.1 MODEM_IDS (append only; a retired id is never reused)

```
0 fsk4, 1 narrow-bpsk, 2 narrow-qpsk, 3 narrow-16qam, 4-6 retired (acoustic-*),
7-9 retired (wide-*), 10 room-bpsk, 11 room-qpsk, 12 retired (room-16qam), 13 air-bpsk,
14-15, 17, 20-21 retired (air-qpsk, -16qam, -64qam, -256qam, -1024qam of the old shape: now 45-47, 49, 50),
16 retired (wide-64qam), 18-19 retired (narrow-analog, the DCT air-analog),
22 air-4096qam, 23 ultra-bpsk, 24 ultra-qpsk, 25 ultra-16qam, 26 ultra-64qam,
27 ultra-256qam, 28 air-analog, 29 air-1024qam-lo64, 30 air-jscc-c16-ml,
31 air-jscc-h16-ml, 32 narrow-64qam, 33 narrow-256qam, 34 narrow-1024qam,
35 narrow-4096qam, 36-39 retired (room-64qam .. -4096qam), 40 ultra-1024qam,
41 ultra-4096qam, 42 ultra-room-bpsk, 43 ultra-room-qpsk, 44 ultra-room-16qam,
45 air-qpsk, 46 air-16qam, 47 air-64qam, 48 ultra-room-64qam,
49 air-256qam, 50 air-1024qam, 51 ultra-room-256qam, 52 ultra-room-1024qam,
53 room-move-qpsk, 54 room-firm-qpsk, 55 ultra-move-bpsk, 56 ultra-room-4096qam, 57 room-move-16qam,
58 extreme-4096qam, 59 extreme-16384qam, 60-63 free, 64-112 narrow at the widths of 6.3 (6.5), 113-127 free
```

The header has 7 bits for it. The codes a header names: 5.1 (`FEC_SENT`: 0 ldpc, 1 ldpc23, 2 ldpc12, append
only). M-FSK and slow OFDM blocks carry no modem number: their ids, from 200 on, are names for the apps (19.1, 20).

### 16.2 Rules

- A change to anything normative bumps the version of its layer (header, packet,
  wrapped, sealed, signed) or, for a modem, needs a NEW modem id.
- Exception while not frozen (author's decision, 2026-11-26): changes may break old
  recordings; the reference receiver reads header version 2 of 5.1 only (0.7.0 sent 1: its
  repair packets are another code, 9; 0.6.0 and older another header, v8, which it does not hear as one).
- A header has no reserved bits: a new meaning is a free value (a modem number, fec 3, `KINDS` 9-15) or a new
  header version.
- Every change to a normative part must update this document, its test vector, and
  DECISIONS.md.
- A header whose CRC is right but whose version is HIGHER than the receiver's is
  reported as "sent with a newer protocol version: update the program" (not as garbage).
  The same for a wrapped file of a higher version, and for a header of the receiver's own
  version whose modem number it does not know (reported as "modem id N"), or whose `kind` it does not know
  (reported as "picture layout N") while every other field is valid.

### 16.2a Adding modems (agreed with the author 2026-11-27)

1. **Unknown id = "update"**: a receiver that reads a sound header (CRC, its version)
   with a modem id it does not know reports a newer modem and does not decode it (done).
2. **Experimental modems** are marked so in 6.5 and the apps; while experimental a modem's
   definition may change under the same id (a receiver with another definition loses
   codewords, the packet CRCs keep wrong data out).
3. **A permanent id is its definition forever** after the freeze: profile, carriers,
   pilots, mapping, classes, interleaving. An improved modem is a NEW id; the old one stays
   decodable.
4. **127 is reserved** (the modem number): an extension, e.g. the real id in a field of
   a later header version.
5. **After the freeze**, a change of the frame (preamble, header layout) only with a new
   header version; a new receiver reads the older versions too, an older one says "update
   the program". A rewrite stays possible for something critical or a large gain.

Before the freeze (planned): the retired ids and placeholders are removed and the ids
renumbered in a fixed order (by profile and speed); this breaks old recordings once (allowed while not frozen, 16.2). Until then the
current ids stay.

### 16.3 Limits (normative for receivers and transmitters)

Every number read from the air is bounded before anything is allocated from it. A
receiver treats a value outside these limits as garbage (header, packet) or as a file it
cannot open; a transmitter refuses to send it.

| what | limit | where |
|---|---|---|
| picture (layout 1, 2; analog) width, height | 1 .. 8192 each, width x height <= 2^25 | header |
| file (layout 3) | 1 .. 255 objects, height 0 | header, M-FSK description (19.3) |
| picture stream (layouts 4, 5) | width, height as pictures; 1 .. 15 objects (0 only in layout 5: 10.4); 1 .. 15 strips with (N - 1) S < height (10.1) | header |
| live video (layout 6) | width, height 1 .. 8192 (numbers); cols 0 or 1, rows 1 .. 15 objects; the frames' own fields as 10.5 | header, frame |
| the objects' bytes together | a preview < 2^13, the rest of a picture < 2^23, without a preview < 2^32; one object < 2^24 (the whole packet's obj_len) | header |
| source symbols K of one object | <= 8192; a transmitter cuts a file into objects of <= 2048 (11.1), a receiver takes a file's object up to 8192 as well | packet (obj_len) |
| blocks of one transmission (or "send more" round) | <= 65535: first_block, total_blocks and the M-FSK block number have 16 bits | header, M-FSK block (19.3) |
| depth D | one of the modem's list (5.1), at most 64, an extreme modem's 192 | header |
| file content after decompression | <= 100 000 000 bytes | wrapped file |
| analog n_sym | exactly the value 12 computes from (width, height, grey, keep), <= 65535 | meta frame |
| sealed KDF | ops 1..8, mem_log2 13..26 | sealed blob |
| callsign | 1..16 bytes, each A-Z 0-9 / - (else the signature is invalid) | signed blob |
| a picture object's own width, height | exactly its place's (10) | WebP |

Receivers raise one kind of error for a file they cannot open (damaged, hostile, newer
format), besides the passphrase errors.

## 17. Test vectors

All computed by running the reference code (the Rust core), never typed in:
- `core/phonon-core/tests/vectors.json` (written by `cargo run --release -p phonon-core
  --example make_vectors`, computed in `core/phonon-core/tests/common/make_vectors.rs`,
  checked by `cargo test -p phonon-core --test vectors`):
  a whole packet, the image_id of two objects (8), header (with postamble bit, round and rv 2), the same in a two-way
  link's session (LINK.md 6), the six LDPC codewords (5G NR and regular), the 5G NR codes' redundancy versions 1-3 (`ldpc_*_rv1..3`), interleaved block (4 ldpc codewords, 5G NR), a fountain repair symbol, OFDM blocks (narrow BPSK with the carrier turn / QPSK / 16QAM,
  room QPSK, air 16QAM, air80 1024QAM, ultra and ultra-room QPSK, room-move and room-firm QPSK, ultra-move BPSK, both extreme ones; no PAPR reduction; joined with the 1 ms cross-fade, TX-14), fsk4 block, robust header
  signal, the air, the ultra and the short header's block bytes and signal (no PAPR reduction, unturned), both preambles, the start mark, wrapped file, an AV1 picture
  stream (codec 3, 64x48 in 2 strips: the reference encoder's bytes, the strips' places, the
  decoded Y / U / V planes of each strip), the header of the same picture with a preview
  (layout 5) and that preview (16x12: its bytes and decoded planes, 10.2), a black-and-white
  picture (codec 4, 61x45 in 2 strips: its pixels, its stream, the same as a .jb2 file), a block of live video and a piece's header (10.5), analog meta frame, analog training values, analog
  block split, ultra shift-up of a known baseband, air pilot tone, the header kind of every
  modem (5.2 "Which"), the M-FSK modems (19: a description, one block's 127 message
  bytes with header C, its frame's tone numbers for each SF, the fsk16 block's audio; the
  short block: KOI8-U's upper half, a record in each charset, its frame for each SF and its
  fsk16 audio, 19.5; the room block: that message's frame on room-fsk64 / -fsk256 and the
  room-fsk64 audio, 19.7). Bytes as SHA-256 + the
  first bytes; signals as SHA-256 of round(x * 2^24) (int32) + the first samples.
- An independent implementation from this document's text: `python/tests/test_spec.py`
  (a black-and-white stream encoded from 10.3's text, regular LDPC H and encoder, the 5G NR bit layout and rate matching with every redundancy version, fountain, packet, header with own CRC-24, polar code and order on air, the robust header's
  hopping 4-FSK and `fsk4`, OFDM blocks, preambles, the M-FSK message, frames and fsk16
  audio of 19, the short block's record, KOI8-U, frames and fsk16 audio of 19.5, the room
  block's frames and room-fsk64 audio of 19.7), compared with the core.
- sealed blob and signed v2 blob: the core's libsodium vectors (`crypto.rs`, `signing.rs`)
  and `python/tests/test_core_checks.py` (both ways with PyNaCl, an independent libsodium
  binding: layout and signature).

## 18. Known issues of the specification (fix before freezing)

1. ~~Analog training symbols from numpy's PCG64~~ resolved 2026-11-26: fmix32 (12).
2. ~~LDPC encoder depends on a Gaussian elimination order~~ resolved 2026-11-26: the
   encoder is defined by H alone (7.2; review 2026-11-26 2.2, `docs/history/`).
3. **PAPR reduction, AMPLITUDE, lead / tail, the hard clip** are transmitter policy;
   say so in the code too (some look normative).
4. **WebP** is libwebp's format; the receiver needs a WebP decoder (Android: the
   platform's; PC: Pillow). A future codec needs a new codec id (8.1; JPEG XL preferred over
   AVIF: a prefix of a progressive JPEG XL file is the whole picture at lower quality,
   review 2026-11-26 5).
5. ~~The air pilot vs custom bands~~ resolved 2026-11-26: the 7 kHz notch belongs to every
   profile (6.3).
6. ~~Timing after a dropout~~ resolved 2026-11-26 (receiver): timing is learned only
   from blocks where at least half the codewords decoded.
7. ~~Late join of a short transmission~~ resolved 2026-11-26: the postamble (3.5).
8. **Round-half-even** in the reference: on-air values use integer formulas since
   2026-11-26 (3.2, 10, 12); a new `round()` on an on-air value is a bug.

## 19. The M-FSK modems (`mfsk.rs`, `stream_mfsk.rs`; fsk16 / 64 / 256, ultra-fsk* and room-fsk*, experimental)

A family of slow, robust modems for radios and HF (ROADMAP 4, DESIGN E59, E60, DECISIONS
B19). **Experimental**: the definition may still change (16.2a). It has **no preamble,
segment header or postamble**: every block carries its own sync (Costas arrays) and its own
header inside its codeword (header C; the short block of 19.5 a compact text record), so a
receiver can begin at any block.

### 19.1 Modems

| name | SF | M = 2^SF tones | spacing | symbol T | block | net data rate | threshold (E60, 3 kHz) |
|---|---|---|---|---|---|---|---|
| fsk16 | 4 | 16 | 125 Hz | 8 ms | 538 symbols = 4.304 s | 200.7 bit/s | -6 dB |
| fsk64 | 6 | 64 | 31.25 Hz | 32 ms | 368 symbols = 11.776 s | 73.4 bit/s | -11 dB |
| fsk256 | 8 | 256 | 7.8125 Hz | 128 ms | 283 symbols = 36.224 s | 23.9 bit/s | -16 dB |

The ids 200, 201, 202 name the modems to the apps only: **no id is on air** (the
symbol length and the Costas arrays name the mode). Band 500-2500 Hz for every SF. The
ultrasonic variant ultra-fsk64 / -fsk256 (ids 204, 205): 19.6; the room block
there, ultra-room-fsk64 / -fsk16 (ids 208, 217): 19.7. The room
variant room-fsk64 / -fsk256 (ids 206, 207), its data symbols hopping over 4 tone groups for
a room's echo: 19.7. Not fldigi's MFSK16 / MFSK32 (narrow, other spacing): no compatibility.

### 19.2 Block (normative)

- Tone s (0 .. M) at FC + (s - M / 2) B / M, FC = 1500 Hz, B = 2000 Hz; T = M / B (24 M
  samples at 48 kHz). Each symbol a cosine starting at phase 0 (a whole number of cycles
  per symbol: 0.25 M + s), so the phase is continuous. Peak 1.0 before `AMPLITUDE`; a 1 ms
  raised-cosine fade (4) at both ends of every block.
- One block = one ldpc12 codeword (7.2, rv 0): 127 message bytes (19.3), 2040 coded bits in
  the code's air order. Air bit i = codeword bit perm[i]: perm = Fisher-Yates over
  0..2040 (`for i in 2039 down to 1: swap(i, x mod (i + 1))`, x the next xorshift32 output
  `x ^= x << 13; x ^= x >> 17; x ^= x << 5`), seeded with (0xE60 * 2654435761 + 2040) mod
  2^32. The N = ceil(2040 / SF) data symbols take SF air bits each, MSB first (padded with
  0), as a Gray label g; the tone is the s with s ^ (s >> 1) = g.
- Frame: 4 Costas arrays of 7 symbols, all different, A B E F, each followed by a quarter
  of the data symbols (data symbols [N i / 4, N (i + 1) / 4) after array i).
  A = (3, 1, 4, 0, 6, 5, 2) (FT8's), B = A reversed = (2, 5, 6, 0, 4, 1, 3),
  E = (6, 4, 0, 1, 3, 2, 5), F = (1, 4, 5, 0, 2, 6, 3); pattern value c is tone
  floor((2 c + 1) M / 14). Four different arrays (TX-22; before: A B A B): a repeated pair
  makes the frame repeat every half block, a false frame half a block off (DECISIONS B19,
  DESIGN E65).
- Blocks follow each other without a gap (transmitter policy: lead-in tone, silence before
  and after, FM pre-emphasis compensation as 3.1, 6; no Doppler pilot).

### 19.3 Header C and the packet (normative)

The 127 message bytes, integers big-endian:

| offset | size | field | notes |
|---|---|---|---|
| 0 | 2 | block_no | the block's number in its round, from 0 |
| 2 | 1 | flags | bit 7 `last` (the round's last block); bits 6-4 `round` mod 8 (0 = the transmission itself, r = "send more" round r, 9); bits 3-2 reserved (sent 0, ignored on receive); bits 1-0 `format` = 0 |
| 3 | 2 | part | bytes 2k, 2k + 1 of the description, k = block_no mod 4 |
| 5 | 122 | packet | 8 with 108 data bytes (one fountain symbol, 9, of 108 bytes); its CRC-32 runs over bytes 0..122 of the message, header C included |

**Description** (8 bytes, sent 2 a block): `mode (1) | grid (1) | width (2) | height (2) |
total_blocks (2)`, the fields of 5.1 (grid = (cols << 4) | rows; a file: grid 0x11, width =
objects, height 0; total_blocks = the blocks of this round, 0 = unknown).

Overhead: 5 of 113 symbol bytes (4.4 %) against a segment's packet of the same code; no
preamble or segment header. A receiver that **begins in the middle** has the picture's
layout after the blocks with parts 0, 1, 2 (at most 4 blocks without losses).

**In a two-way link** of session s the CRC-32 is sent with `0x005A0000 | s` added by XOR (LINK.md 6).

**Receiver validation**: the codeword decodes, the CRC-32 matches (else the block is
dropped), format = 0 (else "a newer format: update", 16.2); the layout as 5.1 / 16.3, by the same rules as a
header's (a mode above 5: "a newer format: update").

**A file without its description** (normative for the transmitter as 11.1 already is): a
file object 0 of at most 1024 x 108 = 110 592 bytes is the whole file (one object): a file
cut into n >= 2 objects has more than 1024 symbols in each. So a short text or file is
received from any one of its blocks.

### 19.4 Receiver behaviour (reference)

- The audio mixed down by FC and low-passed to complex 4 kHz; per mode a detector: |STFT|^2
  at T / 4 hops and half-bin steps over +-300 Hz, each cell divided by a noise reference
  (the frame's median, the bin's median over ~2 s, a floor 30 dB under the typical frame),
  score = the mean of the 28 Costas cells capped at 20 each, times ln 2; frames above 3.5
  (2.7 for the short block of room-fsk16) are candidates. Half a block after the best candidate within half a block of the
  earliest one, up to 8 of its neighbours (a symbol apart, best first; equal scores ranked
  by the cells' uncapped sum) are refined (each array alone, time T / 32, frequency 1/32
  bin; time and frequency as lines over the block) and decoded until one decodes.
  A record (19.5) without its CRC-16 has not decoded (since RX-82).
  Before that (since RX-41; RX-43: of all pending candidates): the best pending candidate
  alone, as soon as its own block's audio is heard and 2 symbols more are scored after it,
  again whenever a better one is ready (up to 8 a group); if one decodes, that is the
  block (no wait of half a block more: fsk256's short block came 7.9 s after its end, now
  1.9 s), else the group is tried as above without them.
  Noncoherent soft bits with local signal and noise levels (E60), the noise level per
  tone since RX-44 (DESIGN E71: the colour over +-125 Hz and the block, a narrow line over
  ~0.5 s; a carrier in band is one lost tone, white noise unchanged); since RX-46 a tone's
noise level is at least the symbol's signal / 100 (a 20 dB ceiling, DESIGN E74: an echo or
a leakage 20-35 dB under a strong signal made confident wrong decisions). A candidate whose block
  does not decode with the offset line is decoded once more (since RX-42) with a
  per-symbol offset within +-40 Hz of the line, chosen by dynamic programming over the
  block (each symbol scored by its known or strongest tone at quarter-bin steps, over the
  local noise; penalty 0.005 per (Hz change)^2 between symbols; DESIGN E67): a moving
  phone's Doppler (ultra-fsk64 on +-5 cm at 1 Hz: -8.0 -> -11.1 dB).
- Since RX-47 (DESIGN E75): when none of a group's candidates decodes as above, its best
  2 long-block candidates (SF 6 / 8, not the room block) with a score of at least 8 are
  decoded once more by a noncoherent sequence estimator over the room's echo: the profile
  w[1..3] as 19.7's (the block's Costas cells); a BCJR over the previous symbol (M states)
  with per-survivor x[n-2], x[n-3] (PSP), max-log; a row's evidence ln I0(2 sqrt(y lam) / N)
  - lam / N with lam = A at x[n], A w1 at x[n-1], A w2 / A w3 at the survivors (bins that
  coincide add), A = the Costas cells' mean power less their noise, N = 19.4's level with
  the 20 dB ceiling; the Costas positions fixed to their tones; the symbol posteriors give
  the Gray bits' LLRs. Skipped when A < the cells' noise level (noise alone would decode the
  all-zero word) or A w1 < that level (no echo to use). Live far-room fsk64 (runs 36 / 38 /
  39): 9 of 9 blocks decode, symbol by symbol 1 of 9; white-noise thresholds unchanged.
- Two templates on the same spectrogram (since RX-39; three at SF 6 / 8 since RX-46, the
  room block's, 19.7): the long block's arrays and the short block's (19.5), each scoring a frame once its own block's frames are heard (a short
  block followed by silence is not kept waiting for a long block's length), each with its
  own candidates and groups (half its own block). A decoded block of either kind makes no
  new candidates of either over its span, and the other kind's candidates inside it are
  dropped. A short block right after a long one may be reported before it.
- An early hint (DESIGN E72): each template also scores every frame with its first TWO
  arrays alone (14 cells, the same score) as soon as they are heard; the best frame of a
  run at or above 8.5 (none on 4 h of white noise, 4.9 h of live audio without M-FSK, or
  inside simulated M-FSK transmissions; every block at 6 dB over its threshold) is a hint,
  reported when no transmission is open and outside a finished transmission's tail, once
  per block: its modem, start, end and offset, ~1/4 block after the start (fsk256's long
  block ~10 s instead of ~36 s). A hint is not data: nothing decoded by its end = nothing.
  The first array alone is no hint (ordinary sounds score up to 11.4 on its 7 cells).
  After a transmission complete before its last block (DESIGN E76), another kind's hint
  waits until the next block's first two arrays are scored where it would start: >= 6 (a
  repair block, whose tones can look like a start) drops the hints inside it, less lets
  them out, ~1/4 block after that place. A hint inside a block already received is dropped.
- The early end (since RX-45, DESIGN E72): after each block of a transmission still open,
  its next block's first two arrays are scored where it would start (+-2 frames, +-2 half
  bins of the block's offset); under 1.6 (a block scores >= 2.0 even 3 dB under its
  threshold; noise alone < 1.5 in 78-95 % of places) the transmission is done at once,
  ~1/4 block after its last block instead of 2 block lengths (fsk64 cut off: 4.2 s, not
  23.6). A score above it keeps the usual wait.
- A block's packet joins its transmission (its image_id, mode and round); events as the
  other modems: Preamble (with a header made from header C), Block, Packet, Object /
  Partial; Layout once known, the object events held until then. "Done": every object
  complete, the round's last block, another transmission, or no block for 2 block
  lengths. After a complete transmission, its blocks that follow without such a gap (its
  repair blocks) are skipped without an event; the same picture after the gap: Repeat.
  Packets of an incomplete transmission stay in the memory of pictures (15).
- Transmitter policy as 9 (repair 10 %; a one-packet text goes out in ONE block since
  TX-21, two before, either one enough; since TX-23 a text that fits a record in short
  blocks, 19.5). Since TX-25 an audible M-FSK transmission ends with an **end sound**, 0.1 s
  after its last block: 1800 Hz for 120 ms, 20 ms quiet, 1200 Hz for 160 ms, 8 ms
  raised-cosine fades, at the tones' level (DECISIONS B19), so a person hears it is over;
  a switch in the apps, on by default; none on the ultra modems. The receiver needs none
  and no detector takes it for a start.

### 19.5 The short block: a compact text record (normative)

A block of its own for a short text (ROADMAP "Short texts" (b), DESIGN E62, E63, E65): the
tones, Gray labels, modulation and frame rule of 19.2, with three differences:

- **one short192 codeword** (7.2): the 24 bytes of the record below, 576 bits in the code's
  air order;
- **the interleaver** of 19.2 over 0..576: Fisher-Yates with the same xorshift32, seeded with
  (0xE60 * 2654435761 + 576) mod 2^32; N = ceil(576 / SF) data symbols (144 / 96 / 72), a
  quarter after each array as 19.2;
- **its own 4 Costas arrays**, in frame order (0, 6, 4, 5, 2, 1, 3), (6, 3, 1, 2, 4, 0, 5),
  (4, 6, 3, 2, 0, 5, 1), (1, 5, 0, 2, 3, 6, 4); pattern value c is tone floor((2 c + 1) M /
  14) as 19.2. They tell the receiver which block it hears (no length field); with each
  other and with the long block's at most 5 of 28 cells coincide at any shift (DESIGN E65).

| modem | symbols | block | threshold, 3 kHz (E63: ideal / fm / HF) | the long block (E60, ideal) |
|---|---|---|---|---|
| fsk16 | 172 | 1.376 s | -7.5 / -5.5 / -2.5 dB | -6 dB, 4.304 s |
| fsk64 | 124 | 3.968 s | -12 / -10 / -9 dB | -11 dB, 11.776 s |
| fsk256 | 100 | 12.8 s | -17 / -14.5 / -14.5 dB | -16 dB, 36.224 s |

**The record** (24 bytes):

| offset | size | field | notes |
|---|---|---|---|
| 0 | 1 | format, charset, length | bits 7-6 `format` = 0 (1: a frame of the two-way link, LINK.md 3); bit 5 `charset`: 0 UTF-8, 1 KOI8-U; bits 4-0 the text's length L in bytes, 0..21 |
| 1 | L | text | in its charset |
| 1 + L | 21 - L | padding | zeros (sent 0; covered by the CRC, otherwise ignored on receive) |
| 22 | 2 | CRC | CRC-16/CCITT-FALSE (1: start 0xFFFF) of bytes 0..22, big-endian |

KOI8-U is RFC 2319's (Python's `koi8_u`): bytes below 0x80 ASCII, 0xAE and 0xBE box
drawing. WHATWG's "KOI8-U" (browsers, encoding_rs) puts Belarusian ў / Ў there: not this
one. A Cyrillic letter is one byte, so 21 Ukrainian letters fit where UTF-8 holds 10. No
file name, transmission id or block number: a repeat is known by its content.

**Receiver validation**: the codeword decodes and the CRC matches, else the block is
dropped (the start 0xFFFF fails the all-zero message, what silence decodes to); format = 0,
else "a newer format: update" (16.2); L <= 21, else dropped. UTF-8 that is not valid (no
transmitter of ours sends it) is shown with U+FFFD in place of the bad bytes. The text
reaches the apps as an ordinary text message: the core's receiver (since RX-39) makes it the
object the apps send for a text (11.1's wrapped file named `message.txt` with the text flag)
and reports it as a transmission of one block (events as 19.4, the code named `short192`);
the record's CRC field stands in for the image id, and its state is not kept in the memory of
pictures (15). A repeat is the same record bytes: right after (within 2 short block lengths
of the last one) skipped without an event, after a gap Repeat.

**Transmitter policy** (since TX-23): a text that is neither signed nor sealed (11.2, 11.3)
goes out as short blocks when it fits: UTF-8 if it is at most 21 bytes, else KOI8-U if every
character has a byte there and it is at most 21 bytes; anything else in long blocks (19.3).
The core decides by the object itself: one file object that is exactly 11.1's wrapped text
named `message.txt` (what the apps send for a text, and what the receiver rebuilds), so a
signed, sealed, voice or named file never qualifies. As many short blocks as the long path
would send (1; 2 with a repair fraction the user chose; a "send more" round's count), each
the same record.

Locked by the vectors `koi8u_upper` (bytes 0x80..0xFF as UTF-8 text), `mfsk_record_utf8`
("Привіт, 73!"), `mfsk_record_koi8u` ("Їжак Ґава є: Phonon", 28 bytes in UTF-8, 19 in
KOI8-U), that record's frame for each SF (`fsk16_short_symbols`, ...) and its fsk16 audio
(`fsk16_short_block`); rebuilt from this text by `python/tests/test_spec.py`.

### 19.6 The ultrasonic variant: ultra-fsk64 / -fsk256 (normative)

The same blocks (19.2, 19.3; the short block 19.5) and the same transmitter policy, built
in the baseband exactly as fsk64 / 256 (lead and tail silence included), then moved
into the ultra band by 13's steps 1-2 (multiplied by `2 cos(2 pi 17000 n / 48000)`, the same
high-pass) **without the Doppler pilot** (14): it gave M-FSK nothing measurable (DESIGN E66)
and cost ~0.7 dB of peak. Tones 17.5-19.5 kHz, inside the ultra band 17.4-20.4 kHz. Nothing on air
names the variant: the band does (a receiver hears it only through its ultra path). Ids
204, 205 for the apps only. (ultra-fsk16, id 203, until TX-34: replaced by ultra-room-fsk16, 19.7, DECISIONS B40.) Default repair 10 % as the audible M-FSK (not the
ultra OFDM's 20 %).

Receiver behaviour (reference, since RX-40): the ultra path's front end (13: high-pass, mix
down, low-pass; with no pilot heard the time warp stays off) gives the baseband 400-3400 Hz; a second M-FSK
listener (19.4) runs on it and names its blocks ultra-fsk*. The audible listener never hears
them (17.5 kHz is far outside its low-pass), the ultra one never hears fsk16 / 64 / 256.

| modem | threshold, 3 kHz (E66: channel `ultrasonic`, 30 ppm, a 10 B text) | phone moving +-5 cm at 1 Hz | a short text on air |
|---|---|---|---|
| ultra-fsk64 | -12.1 dB | -8.0 dB | 4.57 s |
| ultra-fsk256 | -17.1 dB | fails (decodes from ~+20 dB only) | 13.4 s |
| (ultra-bpsk, with its pilot: ~0.3 dB optimistic, E66) | +1.2 dB | +12.8 dB | 9.36 s |

Locked by the vector `ultra_fsk64_short_block` (the fsk64 short block of 19.5's KOI8-U
record, shifted up, no pilot).

### 19.7 The room block: room-fsk64 / -fsk256 (normative)

For a speaker and a microphone in a room (DESIGN E74, DECISIONS B20): a room's echo lasts
~50-100 ms, longer than fsk64's 32 ms symbol, so the previous symbol's tone rings into the
next one (live run 36, the far end of a room: fsk64 26-38 % symbol errors, 61-86 % of them
that echo). The room block moves consecutive symbols to different tone groups, so the echo
of a symbol lies on tones no other symbol uses for the next 3 symbols, and the receiver adds
that echo to the symbol instead of fighting it. The tones, modulation, header C and packet
of 19.2 / 19.3, one ldpc12 codeword, with three differences:

- **tone groups**: frame symbol p (0-based, the arrays counted) belongs to group
  g = p mod 4, the tones g M / 4 .. (g + 1) M / 4 - 1 (a contiguous quarter of the band).
  A data symbol carries SF - 2 bits: air bits i = k (SF - 2) .. (k + 1)(SF - 2) - 1 of data
  symbol k, MSB first, are a Gray label of SF - 2 bits; its tone is g M / 4 + s with
  gray(s) = the label, g the group of the symbol's frame position. The Costas symbols keep
  their tones of 19.2 (floor((2 c + 1) M / 14), any group);
- **N = ceil(2040 / (SF - 2)) data symbols** (SF 4: 1020, 6: 510, 8: 340), the interleaver of 19.2 (over
  0..2040, the same seed), a quarter after each array as 19.2;
- **its own 4 Costas arrays**, in frame order (2, 6, 0, 3, 5, 4, 1), (3, 0, 1, 6, 2, 5, 4),
  (6, 4, 1, 5, 0, 3, 2), (5, 3, 4, 0, 2, 1, 6): with the long and short blocks' at most 4
  of 28 cells coincide at any shift (DESIGN E74, E65's method). They tell the receiver
  which block it hears. In the audible band SF 4 has no room block (its 8 ms symbols' echo outlasts 4 symbols:
  E74), but the two-way link has a short one of it for its frames (LINK 3).

| modem | SF | id | symbols | block | net data rate | threshold, 3 kHz (white, RX-46) |
|---|---|---|---|---|---|---|
| room-fsk64 | 6 | 206 | 538 | 17.216 s | 50.2 bit/s | -12 dB (in a room, E74: -4 dB at 2-3 m and through three rooms, where fsk64 fails) |
| room-fsk256 | 8 | 207 | 368 | 47.104 s | 18.3 bit/s | -17 dB (in a room, E74: -10 dB) |

Receiver behaviour (reference, since RX-46): the room template is a third one in the SF's
detector (19.4). For a candidate: every frame symbol's M tone powers and 3 symbols after
the block (their echo); the room's echo profile w[d], d = 0..3, from the block's own 28
Costas cells (known tones, all different within an array): the power on a cell's tone d
symbols after it, less the noise (a row's median / ln 2), summed, over the same at the cell,
w[0] = 1, each clamped to 0..1; then for each data symbol at frame position p (group g) and
tone s of its group the sum over d of w[d] x power[p + d][g M / 4 + s] (a noncoherent RAKE),
and 19.4's soft bits on those M / 4 values (the symbol time and spacing of the SF). No
Doppler tracker (the room block is audible, a still device's). A clean channel measures
w ~ (1, 0, 0, 0): the plain detector.

Transmitter policy: a room modem sends every content in room blocks (a text that fits a
record too: the short block has no echo defence); otherwise as 19.4 (repair 10 %, the end
sound).

**ultra-room-fsk64** (normative, TX-27 / RX-50, DECISIONS B24; id 208, for the apps only):
the room-fsk64 block moved into the ultra band exactly as 19.6 moves the others (no pilot).
A room block the ultra listener hears is named so. No ultrasonic room-fsk256: it gains
nothing over ultra-fsk256 (DESIGN E77).

**ultra-room-fsk16** (normative, TX-35 / RX-67, DECISIONS B40; id 217, for the apps only): the room block of SF 4, 1020 data symbols
of 2 bits, 1048 symbols of 8 ms = 8.384 s, 103 bit/s, moved up the same way. Up there the echo is short enough for it. A text that fits a
record (19.5) goes in the **short room block** of SF 4 (LINK 3: 316 symbols, 2.528 s) with record format 0. In the ultrasonic band a receiver
listens at SF 4 to these two blocks alone, in the audible one to the long, the short and the short room block.

Locked by the vectors `room-fsk64_symbols`, `room-fsk256_symbols` (19.3's vector message
as a room block's frame), `ultra-room-fsk16_symbols` and `room_fsk64_block` (its audio), rebuilt from this text by
`python/tests/test_spec.py`; `ultra_room_fsk64_block` (that audio shifted up), `ultra_room_fsk16_short_block` (19.5's KOI8-U record).

## 20. The slow OFDM modems (`slow.rs`; room-qpsk-x3 .. -x23, ultra-qpsk-x3 .. -x21, experimental)

Between the M-FSK modems and the OFDM ones (DECISIONS B32): every bit of a codeword goes out several times, on
other carriers and at other times, and the receiver, which knows the channel from pilots, adds the copies in
phase. No preamble, segment header or postamble: a block is found, and its modem told, by its pilots.

**A block's content** is an M-FSK long block's: the 127 message bytes of 19.3 (header C and the whole packet, 108
data bytes) in one ldpc12 codeword, 2040 bits in the code's air order (7.2). Files, rounds, repeats and what a
receiver does with them are 19.3 / 19.4's.

| modem | code q | symbols S | block | copies of a bit | id (apps) |
|---|---|---|---|---|---|
| room-qpsk-x23 | 101 | 96 | 17.28 s | 22.6 | 209 |
| room-qpsk-x11 | 102 | 48 | 8.64 s | 11.3 | 210 |
| room-qpsk-x6 | 103 | 24 | 4.32 s | 5.6 | 211 |
| room-qpsk-x3 | 104 | 12 | 2.16 s | 2.8 | 212 |
| ultra-qpsk-x21 | 111 | 90 | 16.20 s | 21.2 | 213 |
| ultra-qpsk-x11 | 112 | 45 | 8.10 s | 10.6 | 214 |
| ultra-qpsk-x5 | 113 | 22 | 3.96 s | 5.2 | 215 |
| ultra-qpsk-x3 | 114 | 11 | 1.98 s | 2.6 | 216 |

Two more carry the two-way link's frames (LINK.md 3), 24 message bytes in one short192 codeword of 576 bits (7.2), and
nothing else: **room-qpsk-x7** (q 105, S = 8, 1.44 s) and **ultra-qpsk-x7** (q 115, S = 8, 1.44 s), 6.7 copies.

**The signal** (normative):
- Band 500-2500 Hz: fft 7680 (6.25 Hz), prefix 960 (20 ms), 320 carriers (bins 80..399), a symbol of 180 ms (the audible
  ones had fft 15360 until TX-33, DECISIONS B39). The ultrasonic ones are then shifted up as 13 (17.5-19.5 kHz on air), with the 17.2 kHz tone of 14
  at amplitude 0.19.
- Symbols as 6.3 (inverse real FFT, prefix, joining); the level (target PAPR 4 dB) is transmitter policy.
- **Pilots**: carrier j (0 .. n-1) of symbol s (0 .. S-1) is a pilot when `(s + j) mod 4 == 0`; its value is real,
  a(s) b(j), with `a(s) = 1 - 2 (fmix32(s + 64 q + 0x5A000) & 1)`, `b(j) = 1 - 2 (fmix32(j + 0x510) & 1)`.
- **Data**: the other cells, symbol by symbol, carriers ascending, take the stream's bits in pairs, the first on I,
  the second on Q, each `(1 - 2 bit) / sqrt(2)`. With L = 2040 (576) and P = the interleaver of 19.2 over 0..L (its
  seed with L), the stream's bit i is codeword bit `P[(i + 577 floor(i / L)) mod L]`, inverted when
  `fmix32(i + 65536 q) & 1` is 1.
- Blocks follow each other without a gap. No scrambler besides.

Receiver behaviour (reference): spectra every 5 ms; the products of neighbouring pilots, whose signs are known,
added up over ~1 s find a block and its modem; the channel of every cell from the pilots around it (15.3); the copies'
soft bits added. A transmission waits at least 12 s for its next block. Transmitter policy as 19.4 (repair 10 %, a
one-packet text in one block, the end sound on the audible ones); a text never goes in a record.

Vectors: `room_qpsk_x3_block`, `ultra_qpsk_x3_block` (the baseband, no shift), `room_qpsk_x7_block` (no PAPR
reduction), rebuilt from this text by `python/tests/test_spec.py`.

## 21. The two-way link

Its own specification with its own version: [LINK.md](LINK.md). It sends ordinary segments (3) and blocks (19, 20), and frames of its own in blocks of 19.5-19.7 and 20.
