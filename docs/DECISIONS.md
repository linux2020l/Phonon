# Phonon: decisions and trade-offs

**What**: one record per decision: what was chosen, why, what was rejected, what it costs,
the evidence. **Read** before changing something a record covers: it says what broke the
last time it was different. **Not here**: the bit-level format ([PROTOCOL.md](PROTOCOL.md)),
the measurements in full ([DESIGN.md](DESIGN.md) E-numbers), how work is done
([RULES.md](RULES.md)).

When a decision changes: edit its record, move the old reasoning to
[Superseded](#superseded) (never delete it), and update PROTOCOL.md if it is on air.
Numbers are simulated unless marked **live**. Record fields: **Decision**, **Why**,
**Rejected**, **Cost**, **Evidence**, **Revisit if**, **Status** (only those that apply).

Updated 2026-12-09.

## Index

Status: **active** = in force; **open** = proposed or planned, not done; **superseded** =
replaced (text kept at the end).

| id | decision | status | date |
|---|---|---|---|
| A1 | One-way broadcast, no return channel | active | |
| A2 | Settings-free receiver | active | |
| A3 | Layers: codec -> objects -> fountain -> packets -> FEC -> modem | active | |
| A4 | Python reference first, a native core later | superseded by H1 | 2026-11-28 |
| A5 | Every on-air number is bounded | active | 2026-11-26 |
| A6 | Names: Phonon, AFT, PHY profiles | active | 2026-11-28 |
| A7 | The Rust core ported to equal the Python reference | superseded by H1 | 2026-11-28 |
| A8 | The protocol is not frozen: no backward compatibility yet | active | 2026-11-27 / 12-02 |
| A9 | Apps: one Compose Multiplatform UI on the Rust core, no Python | active | 2026-11-28 |
| A10 | License GPL-3.0-or-later | superseded by A11 | 2026-11-29 |
| A11 | License Apache-2.0 | active | 2026-12-09 |
| B1 | Own modem, standard everything else | active | |
| B2 | OFDM for data, 4-FSK only as fallback | active | |
| B3 | Profiles instead of one modem | active | 2026-11-25 |
| B4 | Scattered pilots 1 in 4 | active; 1 in 6 where enough: B30 | |
| B5 | Cyclic prefix per profile | active; a room's: B33 | |
| B6 | Soft decisions with per-carrier and per-symbol weights | active | 2026-11-27 |
| B7 | PAPR: clip + filter to a target per modulation | active (TX-10); narrow 16QAM waits for a live A/B | 2026-12-10 |
| B8 | Custom band `@LO-HI` | superseded by B15 | 2026-12-10 |
| B9 | Doppler pilot tone | active; also in wide-room (B33) | |
| B10 | Near ultrasound as a transverter | active | |
| B11 | Dense QAM (64-4096QAM) kept experimental | active | |
| B12 | The 7 kHz notch belongs to every profile | active | 2026-11-26 |
| B13 | Uneven 1024QAM for a weak low end (`air-1024qam-lo64`) | active, experimental | 2026-11-27 |
| B14 | BPSK data modems turn their carriers (quadratic phases) | active | 2026-12-05 |
| B17 | Frequency smoothing of the channel estimate chosen per block | active (RX-27) | 2026-12-14 |
| B18 | A block failing with the clock estimate is retried without it, every time | active (RX-28) | 2026-12-14 |
| B19 | The M-FSK modems: blocks with their own sync and header C, no segments | experimental | 2026-12-17 |
| B20 | The room block: M-FSK hopping over 4 tone groups, the echo gathered (room-fsk64 / -fsk256) | experimental (TX-26 / RX-46) | 2026-12-20 |
| B21 | M-FSK's sequence estimator for a room's echo: BCJR + PSP after the plain ways fail | in use (RX-47) | 2026-12-20 |
| B22 | room: a failed long block is tried with one delay for the block, not one per symbol | in use (RX-48) | 2026-12-22 |
| B23 | air / ultra: a failed block or air header is tried with the window in the middle of the prefix | in use (RX-49) | 2026-12-22 |
| B24 | ultra-room-bpsk / -qpsk / -16qam (32 + 80 ms symbols) and ultra-room-fsk64 | active; the symbol changed by B33 | 2026-12-22 |
| B25 | narrow / ultra: a failed block is tried with a longer channel average | in use (RX-51); since RX-58 the last way of B29 | 2026-12-22 |
| B26 | The soft bits' weights: volume, class, tone, short block | in use (RX-55) | 2026-12-23 |
| B27 | An impossible clock is not believed; fsk4 follows the drift | in use (RX-56) | 2026-12-23 |
| B28 | A tone near 7 kHz that is not the pilot: the delay stands still for modems without one | in use (RX-57) | 2026-12-23 |
| B29 | The channel of every cell from the pilots around it (Wiener), its likeness read from the block | in use (RX-58) | 2026-12-23 |
| B30 | Pilots 1 in 6 where they are enough | experimental (0.7.0) | 2026-12-24 |
| B31 | narrow in eight widths, 0.9 to 6 kHz | experimental (0.7.0) | 2026-12-25 |
| B32 | The slow OFDM: a codeword's bits several times, found by pilots, no header | experimental (0.7.0) | 2026-12-24 |
| B33 | A room's symbol of 160 + 45 ms: room, wide-room, ultra-room; room-16qam and denser retired | in use (0.7.0) | 2026-12-24 / 26 |
| B34 | 256QAM and 1024QAM for wide-room and ultra-room | experimental (0.7.0), not tried live | 2026-12-26 |
| B35 | The ultrasonic tone followed as the likeliest curve | in use (0.7.0) | 2026-12-24 |
| B36 | A lost block read again without the Doppler pilot's delay | in use (RX-61) | 2026-12-27 |
| B37 | A lost block decoded in rounds, its data as pilots | in use (RX-61) | 2026-12-27 |
| B38 | Three settings for a phone that moves: room-move, room-firm, ultra-move | experimental (branch exp/moving), not tried live | 2026-12-27 |
| B39 | All the slow OFDM with symbols of 160 ms: a hand may move the phone | experimental | 2026-12-27 |
| B40 | ultra-room-fsk16, hopping, in ultra-fsk16's place | experimental | 2026-12-27 |
| B41 | air is what wide-room was; air's old shape inside the densest modems only | experimental | 2026-12-27 |
| B42 | 4096QAM with the long symbol: air-4096qam, ultra-room-4096qam | experimental | 2026-12-28 |
| B43 | Longer blocks for the dense ultra-room; lo64 with the long symbol; room-move-16qam; air's second window | experimental | 2026-12-28 |
| B44 | The SNR shown counts the fades | in use (RX-72) | 2026-12-28 |
| B45 | eXtreme: two modems for the microphone at the speaker or a cable | experimental, one live success (run 68); points 2, 3 changed by B46 | 2026-12-29 |
| B46 | eXtreme: a start of 0.12 s, nothing at the end, no spare packets | experimental, live (run 69); points 3, 4 changed by B47 | 2026-12-29 |
| B47 | eXtreme: a picture in less than a second | experimental, simulated | 2026-12-29 |
| B48 | Long files: "send more" for every object at once; eXtreme: 1 % of repair, a header each 30 s | done, from run 70 | 2026-12-29 |
| B49 | A change of volume is followed by the 7 kHz tone | done, on recordings | 2026-12-29 |
| B50 | Where the short start is enough: air-qpsk and denser | measured, incomplete (echoes with no direct sound: B51) | 2026-12-29 |
| B51 | air-qpsk and denser: the short start for every content | experimental, simulated; a live test in a room is required | 2026-12-29 |
| B52 | A short block is read with the channel the blocks before it showed | active (RX-80), simulated | 2026-12-29 |
| B53 | A weak start mark in an echo: a lower share of the echoes with an arrival that stands out | active (RX-86), on a live recording | 2026-12-30 |
| B54 | A room's own noise in the hopping M-FSK blocks; a short header beside its mark | active (RX-87), on live recordings | 2026-12-30 |
| B53 | The start mark without what the pilot's filter hears of it | in use (TX-46), simulated | 2026-12-30 |
| C1 | Costas-array preamble + blip | active | |
| C2 | A segment header every ~30 s, three kinds | active; a fourth kind: C14 | |
| C3 | Robust-header retries at earlier timings | active | |
| C4 | No frequent sync word; a postamble instead | active | 2026-11-26 |
| C5 | Header v7: flags and round | the fields: superseded by C13 | 2026-11-26 |
| C6 | Rules for adding modems | active | 2026-11-27 |
| C7 | Header v8: the air header, frequency offset 0 for air | active; the frame's length by C13 | 2026-11-27 |
| C8 | Frequency offset from the cyclic prefixes (RX-13) | active | 2026-12-03 |
| C9 | The air header for the room modems too (TX-7) | active | 2026-12-03 |
| C10 | The end of the input is searched too (RX-14) | active | 2026-12-03 |
| C11 | The look back; a header-less preamble's frequency second (RX-33) | active | 2026-12-17 |
| C13 | The next format: a polar header of 32 bytes that says the objects' lengths; versions counted anew | in use (0.7.0) | 2026-12-24 |
| C14 | A header of its own for every ultrasonic OFDM modem | in use (0.7.0) | 2026-12-26 |
| C15 | A block timed by an echo is tried where its prefixes repeat | in use (0.7.0; from the window's backoff on since RX-62) | 2026-12-25 |
| D1 | LDPC with soft decisions, the only packet FEC (RS removed); layered f32 decoder | active | 2026-12-10 |
| D2 | Fountain code (random linear over GF(2)) | active | |
| D3 | Interleaving depth by modem | active | 2026-12-12 |
| D4 | Repair 10 %, 20 % for air and ultra | active | |
| D5 | Chase combining of repeats | built (RX-23) | 2026-12-12 |
| D7 | Kept packets in sets; complete only when the image_id fits | active (RX-52) | 2026-12-23 |
| D8 | Packets without what the header says: 7 bytes instead of 14 | in use (0.7.0) | 2026-12-24 |
| D6 | Beacon rounds alternate repeats and new symbols | open | 2026-11-26 |
| E1 | WebP, whole / tiles / hybrid preview | active | |
| E2 | Files, text, voice as wrapped objects | active | |
| E3 | Encryption: passphrase only; same bytes on a rebuild; receiver caps | active | 2026-12-02 |
| E4 | Signatures with a callsign (Ed25519) | active | 2026-11-26 |
| E5 | Greyscale; no dithering | active | 2026-11-26 |
| E6 | Codec registry and a compression-method byte | active | 2026-11-29 |
| E7 | No size limit by modem speed; a long-airtime warning | active | 2026-12-02 |
| E8 | AV1 pictures decoded by dav1d with Phonon's keep-partial patch | active | 2026-12-14 |
| E9 | Codec 3: an AV1 picture in strips, one stream, one fountain code (layout 4); the apps' default | active (TX-15) | 2026-12-14 |
| E10 | The AV1 encoder with its assembly and threads (same bits, 2.5-4.5x); strips stay one thread | active | 2026-12-14 |
| E11 | Layout 5: an AV1 picture with a quarter-size preview first, its own object with 100 % repair | active (TX-16, RX-30) | 2026-12-14 |
| E12 | Codec 4: black-and-white documents, lossless JBIG2 generic regions in strips; chosen by hand | active (RX-31, the apps TX-17) | 2026-12-16 |
| E13 | A file's own name is not sent unless the user allows it | active (the apps) | 2026-12-21 |
| E14 | A picture, its preview and its caption in one object | in use (the link) | 2026-12-25 |
| E15 | A video without sound, shown while it arrives: AV1 in an ordinary .ivf file, as fast as the modem | experimental, live | 2026-12-29 |
| E16 | A live camera: pieces of ~2 s, each a transmission of its own | replaced by E17 | 2026-12-29 |
| E17 | A live camera without a pause: a row of frames cut into blocks, the delay a choice | experimental, live (run 73); points 3, 5 changed by E18 | 2026-12-29 |
| E18 | Live video: the next piece needs no start, a constant delay | experimental, on run 73's recordings and simulated | 2026-12-30 |
| F1 | Line scan over OFDM replaced the DCT analog | active | |
| F2 | Analog shown while it arrives, 4 fronts | active | |
| F3 | `air-analog` name; neural modems as their own family | active | 2026-11-29 |
| F4 | Neural pictures at most 480p; shown as V1 / V2 | active | 2026-12-02 |
| F5 | Neural models in git, checked by hash in both builds | active | 2026-12-03 |
| H1 | The Rust core is the reference; Python is for experiments | active | 2026-11-30 |
| H2 | Receiving in bounded memory and time | active | 2026-12 |
| H3 | Transmitters stream; Build only where preparation is slow | active | 2026-12-03 |
| H4 | Picture receivers: the memory of one picture | active | 2026-12-03 |
| H5 | The apps: no core call or heavy work on the UI or microphone thread | active | 2026-12 |
| H6 | What a modem can do is one table, never its name | active | 2026-12-30 |
| I1 | Receivers without a shared global lock | active | 2026-12-04 |
| I2 | A typed core API, the bindings thin wrappers over it | done | 2026-12-04 |
| I3 | Python reaches the core through `phonon-py` only | done (with I4) | 2026-12-04 |
| I4 | Python only on the core: no second implementation of the protocol | done | 2026-12-04 |
| I5 | One Android UI: the old screens removed after parity | done | 2026-12-04 |
| I6 | `android/` renamed `apps/` | done | 2026-12-04 |
| I7 | `python/` split into CLI and lab | done | 2026-12-04 |
| I8 | One-shot app jobs on one bounded executor | active | 2026-12-04 |
| I10 | The phone's sound while sending: exclusive focus; only a pulled-out cable stops it | active | 2026-12-23 |
| J1 | The two-way link: a layer above the one-way modems, one receiver | experimental (0.7.0) | 2026-12-25 |
| J2 | The link's frames: 24 bytes in blocks of their own, two kinds through the air | experimental (0.7.0) | 2026-12-25 / 26 |
| J3 | Who hears chooses the speed; a lost step is remembered | experimental (0.7.0) | 2026-12-25 / 26 |
| J4 | The session in the CRC of a link's data | experimental (0.7.0) | 2026-12-26 |
| J5 | A location is a text, sent on a tap | experimental (0.7.0), not tried on a phone | 2026-12-26 |
| J6 | The link has a specification and a version of its own | experimental (0.7.0) | 2026-12-26 |
| J7 | Messages that wait go together | experimental (0.7.0) | 2026-12-26 |
| J8 | Silence does not end a link | experimental (0.7.0) | 2026-12-26 |
| J9 | A call given up is told; no link before the caller confirms | experimental | 2026-12-27 |
| J10 | A frame without a reply: the short kind once more, then the long one | experimental | 2026-12-27 |
| J11 | Not over what is not heard yet: late frames, a late receiver | experimental | 2026-12-27 |

The process rules that were section G are in [RULES.md](RULES.md) section 6.

---

## A. System level

### A1. One-way broadcast, no return channel
**Decision**: the receiver never talks back; everything it needs is in the signal.
**Why**: walkie-talkies, radios and a speaker in a room are one-way in practice; many
receivers may listen; a return channel doubles the airtime of every exchange.
**Rejected**: ARQ (ask for missing packets): needs a second transmitter and turns the
protocol into a session.
**Cost**: lost packets must be covered in advance (fountain repair, D2), and the receiver
must work without settings (A2).
**Beside it** since 0.7.0: a two-way link (J1), for two stations that both transmit; one transmission for many
listeners stays what it was.

### A2. Settings-free receiver
**Decision**: every segment header names the modem, FEC, depth, layout and band; the
receiver tries the ultrasonic band on its own.
**Why**: the user at the receiving end cannot know the sender's choices; it also lets a
receiver join mid-transmission.
**Cost**: a header every ~30 s (C2) and the rule that every on-air choice is an id in a
table (PROTOCOL 16).
**Evidence**: M6.

### A3. Layered: codec -> objects -> fountain -> packets -> FEC -> modem
**Decision**: classic layers, each replaceable; a packet is exactly one FEC codeword.
**Why**: a new modem, FEC or codec is one id in a table; tests per layer.
**Rejected**: joint source-channel coding for everything (the analog modem, F1, does that
for pictures only).
**Cost**: packet header + CRC = 14 bytes per codeword (6-11 %).

### A5. Every on-air number is bounded (PROTOCOL 16.3)
**Decision**: fixed limits for picture size, K per object, decompressed file size and the
analog meta frame; receivers refuse values outside them, transmitters do not send them; a
file that cannot be opened raises one error type (`filedata.BadFile`); a header of a NEWER
version is reported as such.
**Why**: the review of 2026-11-26 (`history/review-2026-11-26.md`): a valid header asked the picture composer for 12.9 GB, a 48 kB
zlib bomb inflated to 50 MB (4 GiB possible), a newer wrapped file crashed the GUI / app
(uncaught ValueError). CRCs do not help against a hostile or broken sender.
**Cost**: a 4K photo fits (8.3 of 33.5 Mpx); objects over 8192 symbols (~0.9-1.8 MB) must
be tiles or a file.
**2026-12-23 (RX-53, audit a2)**: places that had no limit, each found with a sound that a stranger
can play. An analog header of 0 x 0 made the receiver deaf until Stop; a tile of 38 bytes asked the
app for a gigabyte (its size must now be its box's, PROTOCOL 10); an M-FSK description was not checked
as a header is; a callsign with a space showed another person's key as merely "unknown"; a voice
message could be named as a script, and "Play" opened it (now only .opus / .ogg by name). Tests:
`tests/from_the_air.rs` (sounds our transmitter never makes, each followed by an honest text).
**Memory and time (RX-54)**: each number was within its cap, but the caps multiply. 11 s of sound
with 256 packets, each for another object of the largest size, kept 578 MB, eight such 4 GB: the
fountain's table is now 2 bytes a symbol (was 56), an unfinished object is solved for the result
only, and the pictures kept beside the one being received hold at most 64 MB
(`rx::MAX_KEPT_BYTES`: few packets first, then the oldest; the one being received is never cut).
An analog header holds the band for as long as it says, up to 5 minutes: PROTOCOL 12.1. A time
limit was rejected: a fade is no reason to end a picture. Test: `tests/kept_memory.rs`;
`examples/fuzz.rs` damages the input of every parser (COMMANDS 3). Open: depth 255 (a2-R2).

### A6. Names: Phonon, AFT, PHY profiles (2026-11-28)
**Decision** (the author's): the program is **Phonon**; the shared digital transport
(objects, fountain, packets, FEC) is **AFT**; the modems are grouped in PHY profiles
**ADP-1** (air-\*), **AHP-1** (fsk4, narrow-\*, room-\*), **AQP-1** (ultra-\*), **AAP-1**
(analog), **AXP-1** (reserved for cable / line-in), N = revision of the profile's spec.
**Why**: one name per thing a user picks (speed vs robustness vs quiet vs analog), and a
revision number per profile instead of one for everything. Not on air: the modem id
already implies the profile, so no format change.
**Cost**: "profile" in the code means the band (narrow / room / air / ultra); the docs say
"PHY profile" for the new groups. Kept: the Android package id `org.phonon.app` (a new id =
a new app on the phone) and the repository name.
**Rejected**: AQP folded into AXP (the author's first sketch called the extreme profile
"ultra", but the ultra-\* modems are the slow, quiet ones). "Phonon" is also a KDE / Qt
multimedia library: kept anyway (the author, 2026-11-28).

### A8. The protocol is not frozen: no backward compatibility yet (2026-11-27 / 12-02)
**Decision** (the author): until the author says "frozen", the format (header, packets,
modem ids, file prefix) may change for any improvement, and no design effort goes into
compatibility with older versions ("do not think about backward compatibility until I say
explicitly that the protocol is frozen", 2026-12-02).
**Why**: neural codecs, learned decoders and the room modems needed format changes; a
format kept for recordings nobody else has would block them.
**Cost**: older live recordings may stop decoding (C9: 6 room transmissions); they are read
with an older revision's receiver (VERSIONS.md: a worktree of it). Every change still updates PROTOCOL.md, its
test vector and this file in the same commit, and bumps TX / RX versions.
**Revisit if**: the freeze: then C6's rules apply (permanent ids, new header version read
alongside the old), after renumbering the modem ids. Planned (the author, 2026-12-04:
"probably"): frozen with 1.0, after all the live tests; new modem ideas then go on in
branches; a critical flaw found later may still break compatibility, and users update.

### A9. Apps: one Compose Multiplatform UI on the Rust core, no Python (2026-11-28)
**Decision** (the author): the 1.0 release is an ordinary installable app on the phone (APK)
and the PC (Windows installer, no Python). Both use one UI in Kotlin with Compose
Multiplatform (`apps/shared`) and the Rust core through JNI (`phonon-jni`; a `.dll` on
the PC); two thin shells (`apps/app`, `apps/desktop`).
**Why**: the author wants to give the app to other people and keep both apps identical: a
UI change is made once. Python in the APK (Chaquopy) was too slow and 118 MB.
**Cost**: Compose Multiplatform pins the Kotlin / AGP / BOM versions (CLAUDE.md 5); the
platform parts (audio, pictures, files, threads) are still written twice
(`androidMain` / `desktopMain`), so a problem found on one is checked on the other (RULES 3).
The old Android screens stay until the new UI reaches parity (I5); the old PySide GUI was
removed on 2026-12-04 (I4).

### A11. License Apache-2.0 (2026-12-09)
**Decision** (the author): the Apache License 2.0 for everything (`LICENSE`, README, the Rust
crates, the Python tools). Replaces A10 from the commit after v0.3.1-beta; the released
v0.3.0 / v0.3.1 stay GPL-3.0-or-later for those copies.
**Why**: the author wants Phonon to spread freely, as a protocol others adopt: anyone may use,
change and embed it, also in closed or commercial programs and radio firmware. Apache-2.0
adds an explicit patent grant over MIT and is the license of most of Phonon's own stack
(Kotlin, Compose, Android, Rust crates). A reimplementation from the spec was always possible.
**Rejected**: GPL-3.0-or-later (A10: blocks closed programs and devices); MPL-2.0 (changed
files must come back; the author preferred the simplest terms for the widest adoption);
LGPL (relinking rules awkward for a Rust static library and an Android app).
**Cost**: improvements need not come back (only welcomed); a new dependency must be
permissive (MIT, Apache-2.0, BSD, zlib, OFL); GPL / AGPL code cannot ship in the apps, LGPL /
MPL only as a separate library (e.g. Codec2, ROADMAP 4). MMSSTV's engine stays a PC-only test reference, never shipped. Possible only
because the author wrote every commit (no outside contributions before the change).
**Open**: the neural models were trained on DIV2K, whose terms may limit its use to
academic research: check them before the weights are used commercially.

## B. Modem

### B1. Own modem, standard everything else
**Decision**: the modem is our own (the project's novelty); image codec, FEC algorithms,
crypto are standard.
**Why**: the audio channel (FM pre-emphasis, limiters, rooms, phones) is where
off-the-shelf modems (SSTV, codec2 DATAC) lose; the rest is solved well elsewhere.

### B2. OFDM for data, 4-FSK only as fallback
**Decision**: OFDM with a cyclic prefix and scattered pilots for all fast modes; fsk4 kept
(FM without fading, ~0 dB).
**Why**: ~0.5 bit/s/Hz (FSK) -> 1-6 bit/s/Hz; echoes shorter than the prefix are equalized
with one complex gain per carrier.
**Rejected**: MFSK: too slow. SC-FDE (one carrier, lower PAPR): open, planned as an
experiment for radios (ROADMAP 13c).
**Cost**: PAPR ~10.5 dB natural (B7), sensitivity to Doppler (B9).
**Evidence**: M5, M6, hardware runs 5-13.

### B3. Profiles instead of one modem
**Decision**: narrow (radio), room (reverberant rooms), air (close acoustics, cable), ultra
(near ultrasound); bandwidth is a parameter, never a constant.
**Why**: a 2.2 kHz radio channel, a room with 40 ms of echo and a 20 kHz cable need
different spacing / prefix.
**Evidence**: DESIGN O7, M10b, T10, profile study 2026-11-25: air replaced acoustic and wide (beat
both live), their ids retired.

### B4. Scattered pilots (1 in 4, shifting by one carrier per symbol)
(Since 0.7.0 some modems have 1 in 6 (B30).)
**Decision**: every 4th carrier is a pilot, the comb shifts by one carrier per symbol;
every carrier is estimated over +-SMOOTH symbols.
**Why**: a 15 ms echo ripples the response every ~67 Hz: a fixed pilot comb cannot follow
it; with the shift every carrier is a pilot every 4 symbols.
**Rejected**: pilots 1/8 (E13: needs 3-6 dB more SNR for 1024QAM), decision-directed
estimates (E7 variant: lost badly on HF fading).
**Cost**: 25 % of the carriers.

### B5. Cyclic prefix per profile
(A room's symbol and prefix since 0.7.0: B33.)
**Decision**: narrow 8 ms (radio has little echo), room 45 ms (rooms reflect ~40 ms;
symbol doubled to 80 ms so the prefix stays ~1/3), air 20 ms (close range), ultra 16 ms.
**Rejected**: air prefix 10 ms (E13: only +4 %, no margin).

### B6. Soft decisions with per-carrier and per-symbol noise weights (E7, E19)
**Decision**: LLRs weighted by |H|^2 / sigma_k^2, sigma from the pilots' scatter, smoothed
over +-8 carriers, floored at 0.1 x median. Since E19 (2026-11-27) also per SYMBOL: a
symbol inside a dropout (pilots < 0.4 x median) gets weight 0, and every symbol is divided
by its own pilot scatter relative to the median symbol (never up-weighted). A dropout
reaches the LDPC as erasures, not as confident wrong bits. Receiver only.
**Rejected**: decision-directed noise; erasing by the level test alone (a symbol half
inside a dropout keeps 0.5-0.7 of its level and still breaks the block).
**Evidence**: per carrier: live recordings 768 -> 431 failed codewords; a noisy band 0/6
-> 6/6. Per symbol: air-16qam with 0.3 s dropouts at depth 72: 33 -> 9 % codewords lost;
HF hf_poor narrow-16qam 3/8 -> 8/8 at 24 dB, hf_disturbed narrow-bpsk from 12 -> 9 dB; 63
live recordings unchanged (1647 -> 1623 failed codewords).

### B7. PAPR: clip + filter to a target per modulation
**Decision** (TX-10, 2026-12-10): 4 dB (BPSK / QPSK), 7 (16QAM), 8 (64QAM), 9 (256QAM),
none for 1024 / 4096QAM; exceptions: narrow 16QAM 8 (the radio profile: through the FM
model 7 loses ~0.5 dB), room 64 / 256QAM 9 / 11 (room-256qam loses 2 dB at 9), ultra
256QAM 10 (ultra 64QAM now takes the general 8). The fast and air headers are BPSK blocks
and take the BPSK target too. Clipping: 8 clip-and-filter rounds at 0.95 of full scale (were 4 at full scale),
then the hard clip to +-1 cuts <= 0.03 % of the samples (was 2-4 %: broadband clicks, the
"stripes" on a narrow waterfall). Before TX-10: 6 / 8 / 9 / 11 dB, ultra 10 / 12 dB for
64 / 256QAM.
**Why**: equal PEAK power is what a radio or a speaker limits; QPSK gains ~3.5 dB at 6 dB
PAPR.
**Rejected**: ACE (E18: 0.1-0.5 dB more than clipping harder, at equal out-of-band power).
**Cost**: clipping noise floor (dense QAM: E12).
**Evidence**: M5, E12, ultra; E18 (lower targets gain ~1 dB at equal peak; ACE not
worth it); E37 item 7 (the targets were 0.4-1.8 dB too cautious on a peak-limited channel)
and item 8 (the clip stripes, the chosen table, the FM model: no modem worse except narrow
16QAM at 7).
**Status (open)**: narrow 16QAM 7 vs 8 dB and the 4 dB BPSK / QPSK targets live through a
radio (HARDWARE_TESTS 4: `abtest.py` plan "papr", through TxParams.papr_db, a
test-only override of the data blocks' target; the apps never set it).
**Revisit if**: SC-FDE (ROADMAP 13c) would lower PAPR at the source.

### B9. Doppler pilot tone (ultra 17.2 kHz, air 7 kHz in a notch)
(wide-room has it too (B33); followed in ultrasound as B35 says.)
**Decision**: a tone (~-11 dB of the signal) through the whole transmission; the receiver
follows its phase and undoes the warp before anything else; no pilot = audio unchanged.
**Why**: a phone in a hand is a time warp (0.1 m/s = 290 ppm); **live**: ultra-bpsk lost
packets only while the phone moved; simulated: air-16qam from 0.03 m/s, ultra-16qam from
0.13 m/s. The preamble's one offset per segment cannot follow a changing speed.
**Rejected**: Costas loop on the data (no power cost, but threshold, ambiguity, single
carrier only; OFDM has no simple equivalent); denser pilots / per-symbol tracking inside
OFDM (does not undo a warp that differs 60x across 300-20000 Hz).
**Cost**: ~0.3 dB of power, ~1-2 dB at ultra-qpsk's lowest edge, 12 air carriers (0.8 %),
~0.1 s receiver latency, CPU.
**Evidence**: DESIGN T9, E16: no codeword lost up to 0.63 m/s; unchanged standing still
and in measured rooms. Pitfalls found: a gate on phase consistency alone opens on noise; a
power-ratio gate fails for ultra (carriers 200 Hz away); a 200 ms confirmation left the
preamble undewarped; a pilot at 6 kHz collided with room-\* carriers (moved to 7 kHz).

### B10. Near ultrasound as a transverter
**Decision**: ultra = an audible narrow-band transmission shifted up 17 kHz
(17.4-20.4 kHz).
**Why**: all proven sync / header / OFDM code reused; only the frequency translation is
new.
**Cost**: ~3 kHz of band (0.5-5.9 kbit/s net), no radio, no lossy codecs (Telegram /
Bluetooth cut > 16 kHz).
**Evidence**: **live** nearly inaudible, speech next to it costs nothing; ultra-256qam
passed badly (needs ~24 dB).

### B11. Dense QAM (64-4096QAM) kept experimental
**Decision**: the dense air modems stay experimental.
**Rejected**: uneven QAM across the band (E10: same speed-for-SNR line), lower RMS for
headroom (costs more than it gains), "clean-\*" presets (the author: not worth it).
**Evidence**: **live** air-1024qam: a 4K photo at 53 kbit/s net at ~95 % of the channel's
Shannon limit; 4096QAM: headers fine, no codeword over the air (E12, E13).

### B12. The 7 kHz notch belongs to every profile (2026-11-26)
**Decision**: every OFDM profile leaves 6925-7075 Hz free where its band contains it, and
such a modem sends the Doppler pilot too.
**Why**: instead of forbidding custom bands near 7 kHz (a data carrier there, steady for
one 80-125 ms symbol, could open the dewarper's gate). No default band of narrow / room
reaches 7 kHz, so nothing changes for them; a custom band gets Doppler correction for free.

### B13. An uneven 1024QAM for a weak low end (E23, 2026-11-27, experimental)
**Decision** (the author): `air-1024qam-lo64` (id 29; the name is temporary): air-1024qam
with the carriers below 2.7 kHz at 64QAM. Format: a new modem id only, header unchanged
(PROTOCOL 6.3).
**Why**: on the measured live channel the laptop speaker's lowest band is ~12 dB below the
middle in every run; per-band QAM gains nothing while 1024QAM fits but turns the cliff (a
whole step down to 256QAM, -20 %) into -5 %: by the BICM model 10 of 10 morning runs decode
instead of 6.
**Rejected for now**: a per-band modulation field in the header (5G-like adaptation needs
a return channel, A1); a finer code-rate ladder (+12 % in E23) stays an option.
**Cost**: 4.9 % of the speed; chosen on the same recordings it is judged by (a live A/B
decides); other speakers have other low ends.

### B14. BPSK data modems turn their carriers (2026-12-05)
**Decision** (the author): in a BPSK data modem carrier j's pilots and data are multiplied
by `exp(i pi j^2 / n)` (Newman's quadratic phases, n = carriers); the receiver turns them
back right after its FFT. The fast and air headers (and analog's meta frame) stay real.
Format: PROTOCOL 6.3, vector `ofdm_narrow_bpsk`; header version unchanged (A8), TX-8.
**Why**: with every cell real each symbol is an even function of time, so is its clipping
error, and an even error's spectrum is real: all the clipping noise fell on the data axis
(the flat clouds of the live constellation, HARDWARE_TESTS run 19). Turned, it splits evenly
over both axes and only half of it reaches the decision. Simulation of the transmitter
(PAPR 6 dB, clip + filter, prefix, hard clip): clipping noise along / across the data axis
narrow 0.0159 / 0.0000 -> 0.0083 / 0.0084 (MER on the data axis 18.0 -> 20.8 dB), ultra
17.8 -> 20.8 dB, air 19.1 -> 22.1 dB; the same output RMS (0.463) and peak, so the same
power on air.
**Rejected**: alternating phases 1, i, 1, i (no effect on narrow / ultra: still 0.0165 /
0.0000); any linear phase (only a time shift, the symbol stays symmetric); turning every
modulation (QPSK / QAM are not symmetric anyway, and all live recordings would change);
turning the headers (the audio of every transmission would change, for no gain).
**Cost**: almost none for old recordings: the receiver estimates the channel per carrier
(every carrier is a pilot once in 4 symbols), so an unturned TX-7 BPSK recording is still
read; live 169 of 171 identical, 106 = 106 complete, only one old ultra-bpsk recording
(`live_20261128_175006`) loses a little (its complete transmission 0 -> 5 lost codewords:
the smoothing across carriers sees turned phases there). The gain in decoding is small: BPSK works at a channel
SNR far below its clipping noise (< 0.1 dB there); the point is a round constellation and a
data-axis SNR that is honest.

### B15. Every profile with every modulation (2026-12-10)
**Decision** (the author): any profile (narrow, room, air, ultra) may carry any modulation
up to 4096QAM; the missing pairs get new modem ids appended to MODEM_IDS (32-41:
narrow-64qam ... narrow-4096qam, room-64qam ... room-4096qam, ultra-1024qam, ultra-4096qam),
experimental like B11. Their defaults follow the rules every modem already has (LDPC 2/3 for
dense QAM; narrow and ultra the fast header, room the air header; repair 10 % / 20 % for
ultra; the PAPR target of the modulation, none above 256QAM). TX-9; header version unchanged.
**Why**: narrow stopped at 16QAM, yet narrow-16qam passed every time through two FRS
handhelds (HARDWARE_TESTS run 23): a good transceiver, or a cable, may carry more; the apps
will offer the channel and the density as two choices (ROADMAP 1).
**Rejected for now**: separate profile and modulation fields in the header (the header is
tidied before the release; until then ids are cheap: 42 of 256 used).
**Evidence**: `sweep.py`, ideal channel, default FEC, 4000 bytes, 2 trials, 2 dB steps
(`out/sweeps/b15/fec.csv`): the 3 kHz SNR from which every picture decoded, and that SNR per
carrier (3000 T_symbol / n_carriers: narrow +2.1 dB, room -0.5, air -7.2, ultra +1.5):

| | 16QAM | 64QAM | 256QAM | 1024QAM | 4096QAM |
|---|---|---|---|---|---|
| narrow | 10 (12.1) | **16 (18.1)** | **20 (22.1)** | **26 (28.1)** | **32 (34.1)** |
| room | 14 (13.5) | **20 (19.5)** | **26 (25.5)** | **32 (31.5)** | **38 (37.5)** |
| air | | 28 (20.8) | 34 (26.8) | 40 (32.8) | 44 (36.8) |
| ultra | | | 24 (25.5) | **28 (29.5)** | **32 (33.5)** |

Per carrier every new modem needs what the old ones of its modulation need (within 1-3 dB;
air needs the most), and each step of 2 bits ~6 dB more, as theory says. The transmitter's
audio of every old modem is unchanged (`tx_check hash`: 253 of 253 lines identical, 122 new).
The raw BER without FEC (`0/1`) does not follow theory even for the old modems (a lost header
counts as BER 0.5; clipping and the channel estimate set a floor): not used here, a measuring
item of its own (ROADMAP 4).

### B16. OFDM symbols cross-faded at their joints (WOLA, 2026-12-14)
**Decision** (the author): every OFDM modem (all profiles and modulations, the fast and air
headers, analog's OFDM) joins its symbols with a 1 ms raised-cosine cross-fade (48
samples, PROTOCOL 6.3 Joining): each symbol extended cyclically by 0.5 ms on both sides,
the neighbours overlapped and added; the block keeps its length and fades in / out over 1
ms at its two ends. Transmitter policy, TX-14; the receiver unchanged; vectors rewritten.
**Why**: butted symbols leave a step at every joint, heard as a click every symbol (the
author 2026-12-13, after TX-10 removed the clipping stripes) and splattered over the whole
audio band: on a radio that is power in the neighbouring channels and, behind FM
pre-emphasis, peaks for the deviation limiter.
**Evidence** (DESIGN E46): the modulator alone, 12 blocks back to back, power above the
band re the in-band power: narrow-16qam mean -31.3 -> -66.2 dB, 1 ms peak -7.9 -> -44.5;
ultra -33.3 -> -68.8 / -10.1 -> -48.8; room -40.7 -> -63.7 / -13.2 -> -53.3; air (21.5-23.5
kHz) -45.9 -> -79.8 / -21.7 -> -56.7. The receiver's thresholds unchanged (`sweep.py`, same
noise, w 0 vs 48: narrow-16qam / -bpsk on ideal, hf_moderate, fm_fading, room-64qam /
ultra-16qam / air-256qam on ideal and acoustic: every "picture from" SNR identical, codeword
loss within +-0.3 %).
**Rejected**: 0.5 ms (peak only -30 dB, 15 dB worse than 1 ms); a cross-fade taken wholly
from the prefix (the prefix's echo margin would pay all of it; centred on the joint it
uses the unused `backoff` tail too); carrying the last symbol's tail into the next block
(couples blocks and headers in the stream; a fade at the block's ends costs nothing).
**Cost**: 0.5 ms of echo margin at each side of the FFT window (narrow 4 -> 3.5 ms beyond
the window's backoff): not seen in any simulated channel. And mixed versions: the echo
canceller (`echo.rs`) re-modulates decoded blocks with this transmitter and subtracts them,
so its model of TX-13 audio is wrong at every joint. Live corpus (171 recordings, all
TX-13 or older) against the receiver before B16: 19 differ, 17 worse and 2 better, their
decoded symbols 7557 -> 7350 (-2.7 %), complete 106 -> 105 (`live_20261129_143110#2`); with
the echo model butted again (a probe) identical to before, 171 / 171: the whole cost is the
echo model. The same holds the other way: a TX-13 receiver (app 0.4.0) loses a little on
TX-14 audio. Accepted (the author, 2026-12-14): the echo canceller always models the
current transmitter (simple, nothing to guess wrong); the old transmitters leave the field
as the beta updates (the apps announce new versions, I9).
**Rejected for now**: the echo canceller choosing butted or cross-faded per transmission
(both models on its first block, the smaller residual wins): covers both directions'
new-receiver half, but adds a decision that a bad first block can get wrong and needs
TX-14 recordings to test (ROADMAP, postponed); a transmitter version in the header (a
format change for this alone).

### B53. The start mark without what the pilot's filter hears of it (2026-12-30, the author)
**Problem** (run 73): the block before a start was lost far more often than others: extreme-16384qam 0-5 of 64 codewords, in the 1.35 MB file 16 and 17 of 155. The mark sweeps through 7 kHz, where the receiver follows the pilot; that threw the measured delay by 0.29 samples, 35 degrees at 16 kHz, from ~30 ms before the mark to ~45 ms after.
**Decision** (TX-46): what of the mark lies on a tone of 7 kHz whose amplitude and phase change slowly (six signals, PROTOCOL 4.1) is taken out of it.
**Why so**: it keeps 99.2 % of its energy, so it is found as before, by older receivers too; a hole of 3 kHz cut in its spectrum smears it in time and lost more codewords. The receiver needs no change.
**Measured** (simulated, DESIGN E108): the throw 0.293 -> 0.0017 samples. The last block of a piece, extreme-16384qam at 48 dB: 36 -> 38-38.7 dB and 0 -> 12-32 of 64 codewords, as good as the others.

## C. Framing and sync

### B17. Frequency smoothing of the channel estimate chosen per block (RX-27, 2026-12-14)
**Decision** (the author): the receiver averages each block's channel estimate over +-f
carriers with f = 0, 1 or 2 (at most the profile's `freq_smooth`: 2 for every profile;
room and air had a fixed 0 until RX-35), the one with the smallest expected error = bias +
noise, both measured on the block's own pilots. A flat channel keeps the profile's
smoothing. Receiver behaviour.
**Why**: smoothing lowers the estimate's noise on a flat channel (radio, cable), but an
echo, even inside the guard, or a steep response edge turns the channel from carrier to
carrier and the average is biased: early arrivals alone cost narrow-4096qam 5.6 dB of MER,
a room like HARDWARE_TESTS run 26 70 / 88 codewords.
**Evidence** (DESIGN E47): narrow-4096qam first-look MER no echo 42.4 = 42.4, early
arrivals 36.8 -> 40.7, run 26-like 32.3 -> 35.0 (70 -> 42 / 88 lost); AWGN thresholds of
narrow-bpsk / -qpsk / -16qam / -256qam and ultra-qpsk identical at every point; live run 26
narrow lows +0.5..+2.3 dB, narrow-1024qam 1 -> 0 lost. Room and air (RX-35, 2026-12-17,
DESIGN E58): their fixed 0 predated the choice; with it, raw-BER loss against theory at
the threshold on the stream's blocks 0.74-1.76 -> 0.13-0.32 dB (room-bpsk / -qpsk, air-bpsk
/ -qpsk / -16qam), 0 on the measured rooms (the choice keeps 0 there); simulations 176 ->
181 complete, 70 cases fewer codewords lost, none worse; live 112 = 112 complete (99 air
transmissions from the phone), 7 better, 2 a little worse (12 -> 31, 79 -> 81 lost, both
still complete).
**Rejected**: smoothing 0 for narrow (-1.4 dB MER without echo, and the radio is narrow's
main use); a threshold on the delay spread (a constant to tune; the error estimate needs
none).
**Cost**: ~3 x carriers operations and three box sums per block.

### B18. A block failing with the clock estimate is retried without it, every time (RX-28, 2026-12-14)
**Decision** (the author): every block that decodes less than half its codewords with the
clock estimate (preamble line or block-timing slope) is demodulated again without it; the
try without is adopted, and the estimate dropped and built again from the following blocks,
when it decodes half or more, or at least max(4, n/8) codewords more. Receiver behaviour.
**Why** (DESIGN E45): with a locked pilot a slope from 3 noisy blocks (-4.9 ppm, inside
LOCKED_MAX_PPM 10) failed every later block of an air-4096qam phone recording; the one
retry per segment (RX-12) had been spent on a block that got 24 / 64 without it, below
the half needed, and the receiver stayed stuck.
**Evidence**: live 854 -> 397 lost on that recording, the other 171 identical; sim
238 / 240 identical, 175 -> 176 complete (air-256qam fades 898 -> 309 lost); none worse.
**Rejected** (each measured on both corpora): a limit of 0 or 3 ppm with a locked pilot,
a slope only above 3 standard errors (each made some recordings worse: 1-18 cases); C + D
together (2 live worse). They move a threshold; the retry removes the cause (being stuck).
**Cost**: one extra demodulation + decode per failing block that had an estimate; receiver
time on the regression corpora within noise.

### B19. The M-FSK modems: blocks with their own sync and header C, no segments (2026-12-17, experimental)
**Decision** (the author, stage 2b-1 of ROADMAP 4; PROTOCOL 19): fsk16 / fsk64 / fsk256
(SF 4 / 6 / 8, 500-2500 Hz, ldpc12, one codeword a block) as experimental modems beside
fsk4, compared live before any decision on fsk4. No preamble, segment header or postamble:
each block has 4 Costas arrays (E60) and **header C** in its codeword's first 5 bytes:
block_no (2), flags (last, round mod 8, format 0), and 2 bytes of an 8-byte description
(mode, grid, width, height, total_blocks) chosen by block_no mod 4; then a packet of 122
bytes (108 data) whose CRC-32 covers the whole message. The ids 200-202 only name the
modems to the apps (not on air: header::MODEM_IDS unchanged). A file object 0 of at most
110 592 bytes is the whole file (normative rule of 11.1's cut), so a text needs no
description. The receiver (`stream_mfsk.rs`) listens beside the bands on the raw audio
and holds a picture's object events until its layout is known.
**Why**: a separate header in a 4-36 s block mode costs a whole block, and its loss loses
the segment (E60: H2, the header inside the codeword, real sync then costs 0 dB). The
packet is self-describing (image id, object, esi, length), so the fountain collects from
the first block heard; only the picture's layout needs the description, 3 to 4 blocks.
**Names** (the author): fsk16 / fsk64 / fsk256, as fsk4 and the other modems (the number =
the states); not "mfsk16": MFSK16 / MFSK32 are fldigi's narrow HF modes (15.6 Hz spacing),
a ham would take ours for them. fsk4 keeps its name (another frame: preamble, segment header).
**Rejected**: the whole description in every block (10 bytes, 8.8 % instead of 4.4 %); the
mode byte in every block (6 bytes: a text does not need it, a picture needs width and
height anyway); a CRC-16 of its own for header C (the packet's CRC-32 covers it).
**Cost**: 5 of 113 symbol bytes (4.4 %): net 200.7 / 73.4 / 23.9 bit/s; a picture's
layout at most 4 blocks late (17 s / 47 s / 2 min 25 s) for a receiver that began in the
middle; 3.1 ms of CPU per second of audio for listening to all three modes (PC).
**Evidence**: `stream_mfsk` tests (a text from one block; a receiver begun in the middle
completes a 2-tile picture, layout after 4 blocks); `mfsk::tests::measure` unchanged (10 /
10 at -6 / -11 / -16 dB, 2-4 / 10 one dB lower). Found on the way: the detector of step 2
lost blocks back to back above ~10 dB (every Costas cell capped, also a quarter symbol off;
a later block's decode erased the earlier one's candidates): fixed (ties by the uncapped
energy, the earliest block first, earlier candidates kept): 5 / 5 from -4 dB to a clean
signal (test `strong_blocks_back_to_back`). Not yet: live through radios (stage 2b-3).
Known: a recording that starts exactly at a block's first sample loses that block (the
low-pass's warm-up); 50 ms earlier it is found.
**Four different Costas arrays** (2026-12-18, the author; TX-22 / RX-38; DESIGN E65): the
frame's arrays are A B E F (A = FT8's, B = A reversed, E = (6, 4, 0, 1, 3, 2, 5),
F = (1, 4, 5, 0, 2, 6, 3)) instead of A B A B. **Why**: A B A B repeats every half block, so
the detector's template half a block off matches 14 of 28 cells over one block and all 28
over two blocks back to back: near the threshold false candidates over it in 234 of 240
simulated trials (each a 50-iteration decode), every trial at 0 dB. Four different arrays:
at most 5 coinciding cells at any shift, 1 of 240. FT4 does the same (four different 4 x 4
arrays). The short block (ROADMAP "Short texts" (b)) gets its own four. **Rejected**:
A B B A (a quarter-block shift still lines up two arrays: 16 cells, 212 / 240); A B A B with
only the short block changed (keeps the long block's repeat). **Cost**: none on air
(the same 28 symbols); M-FSK recordings made before TX-22 no longer decode (no backward
compatibility before the freeze).
**The short block and its record** (2026-12-18, the author's design; PROTOCOL 19.5; ROADMAP
"Short texts" (b)): one short192 codeword (24 bytes, 576 bits) with 19.2's interleaver rule
over 576 bits and its own four Costas arrays (E65), which name the block to the receiver.
The 24 bytes: byte 0 = format (2 bits) | charset (1 bit: UTF-8 / KOI8-U) | length (5 bits,
at most 21); the text; zeros to byte 21; CRC-16/CCITT-FALSE (start 0xFFFF) of bytes 0..22
at a fixed place, bytes 22-23. **Why**: a 10-byte text took a 2040-bit block (fsk16 4.3 s,
fsk256 36 s); the short block takes 1.4 / 4.0 / 12.8 s and is 1-1.5 dB more sensitive (E63:
rate 1/3). KOI8-U makes a Cyrillic letter one byte (21 Ukrainian letters instead of 10);
RFC 2319's table (as Python's `koi8_u`), not WHATWG's, which puts Belarusian ў / Ў at 0xAE /
0xBE: so the core holds the 128 upper code points itself (generated from Python's codec,
checked by test_spec) instead of encoding_rs. The CRC's non-zero start rejects the all-zero
message that silence decodes to (E63); its fixed place makes the padding part of the
checked bytes. Transmitter policy: UTF-8 if it fits, else KOI8-U, else long blocks; only
for a text neither signed nor sealed (no room for a signature). **Rejected**: a file name,
transmission id or block number (repeats known by content; 21 bytes are the whole point);
a per-length pattern or length hypotheses (too many decodes, E63); the CRC right after the
text (moves with the length, the padding unchecked). **Cost**: a second code,
interleaver and pattern set in the core; the receiver's second template (step 3, RX-39);
3 bytes of 24 for the record's header and CRC. **Evidence**: `mfsk::tests::short_record`,
`short_block_threshold` (genie timing, ideal channel: 6 / 6 one dB over E63's thresholds,
0 / 6 four under), `round_trip_clean` for both blocks; vectors `mfsk_record_*`,
`koi8u_upper`, `fsk*_short_symbols`, `fsk16_short_block`, rebuilt from PROTOCOL's text by
test_spec.
**Its receiver** (RX-39, the author's yes 2026-12-18; PROTOCOL 19.4, 19.5): one spectrogram,
two templates (ROADMAP: "the detector scores both lengths from one spectrogram"), each with
its own candidates, groups and scoring point: a template scores a frame once its own block's
frames are heard (with the long block's reach a short block followed by silence was never
scored: fsk64 / fsk256 0 of 10 at any SNR until fixed). A decoded block silences both
templates over its span (E65: a strong block lifts the other template to ~7, never a
decode). The text becomes the object the apps send for one (`message.txt`, text flag), a
one-block transmission with the usual events: no change in phonon-api or the apps. The
record's CRC field is its id (the CRC of the whole record would be a constant), its state
stays out of the memory of pictures (a made-up id must not pick up or forget a picture's
packets), and a repeat is the same record bytes, not the same id (1 in 65 536 texts share
one). **Rejected**: a detector per block (twice the spectrogram, no shared silencing);
delivering the text as a new event kind (every app would need it). **Evidence**:
`mfsk::tests::measure` with the real sync (clock 30 ppm, offset +-200 Hz): short 7 / 10 at
-7.5, 10 / 10 at -12 and -17 dB (E63's thresholds), the long block unchanged (10 / 10 at -6 /
-11, 9 / 10 at -16); listening 3.4 ms of CPU per second of audio (3.3 before); tests
`finds_a_short_block`, `short_and_long_back_to_back` (-3, 10, 40 dB), `stream_mfsk`
`a_short_block_text` (each SF, both charsets), `short_repeats_known_by_content`,
`short_and_long_mixed`.
**Its transmitter** (TX-23, 2026-12-18): `tx::short_record` decides from the object itself:
an M-FSK modem and one file object equal to `filedata::wrap(text, "message.txt", text)`
(the object the receiver rebuilds: re-wrapping and comparing rules out signed, sealed,
voice and named files without listing them) whose text fits a record. The part's block
count stays the long path's (1; 2 with a user repair fraction, the second skipped by the
receiver as the tail), each block the same record. **Evidence**: `tx::tests::short_record_policy`,
`stream_mfsk` `a_short_text_through_the_transmitter` (each SF; fsk16 1.376 s on air instead
of 4.304); `tx_check hash` vs TX-22: 415 / 415 identical, 18 new M-FSK lines.

**The ultrasonic variant** (TX-24 / RX-40, the author 2026-12-18; PROTOCOL 19.6): ultra-fsk16 /
-fsk64 / -fsk256 = the same blocks moved into the ultra band as ultra-* OFDM is (13: shift up
17 kHz) but **without the pilot**, tones 17.5-19.5 kHz; the receiver's ultra front end
already gives the baseband with the Doppler removed, so a second M-FSK listener on it is the
whole receiver. The band is the variant's "profile": FC and B in mfsk.rs stay, no new
profile. Default repair 10 % (the M-FSK family's), not the ultra OFDM's 20 %. **Why**: the ultra
band had only OFDM, whose coherent carriers break on a moving phone (Doppler at 19 kHz is
2.5x that at 7 kHz); prior art in this band is slow, non-coherent or spread (Google Nearby's
DSSS 18.5-20 kHz at 94.5 bit/s, quiet's GMSK at 19 kHz; Tabak 2021's coherent QPSK leaves
motion open). Measured (E66, the real code, a 10 B text): ultra-fsk16 -7.0 dB still, -7.1
moving, against ultra-bpsk's +1.2 / +12.8, in 1.98 s instead of 9.36. **Rejected**: a 4-FSK
for the band (ROADMAP "ultra-fsk4"): the M-FSK family already is that, more robust per bit;
**the pilot** (the first TX-24 sent it, as ultra OFDM; the author, 2026-12-18: "a bug of the
TX", removed before it was pushed): with it and without it the same thresholds (fsk16 the
same within the trials, fsk64 / 256 within 0.3 dB), 2-3x stronger no better, and it costs
~0.7 dB of peak and a steady 17.2 kHz tone; its apparent 1.3 dB on fsk16 was the simulator
counting the pilot-only lead and tail as signal (E66). **Cost**: +1 listener (~3.4 ms of CPU per second
of audio while the ultra band is on). **Open**: ultra-fsk256 fails on a moving phone and
ultra-fsk64 loses 4 dB there: without a pilot nothing removes the Doppler, and the pilot
tracker (made for OFDM) did not either; 7.8 / 31 Hz tones need another answer (ROADMAP: the
wide-spaced 64-FSK of E67 or the M-FSK's own Doppler tracking). **Evidence**: `stream_mfsk::tests::the_ultrasonic_variant`
(each mode, a long text, a moving phone, neither listener hears the other's band), the vector
`ultra_fsk16_short_block`, E66.

**Start, progress and end** (2026-12-19 / 20, the author; TX-25 / RX-45; DESIGN E72;
PROTOCOL 19.4): nothing new on air for the start or the end of the blocks (the author: a
separate start marker would be "a loss for nothing" when the blocks' own arrays work). The
receiver hints a block's start from its first TWO Costas arrays (score >= 8.5; the first
alone is no hint: ordinary sounds score up to 11.4 on its 7 cells) ~1/4 block in, for the
apps' zoom and "fsk256 · block in N s"; header C's block_no / total_blocks give "block 3 of
12 · ~4:10 left"; the transmission ends early when the next block's first two arrays score
under 1.6 where it would start (a block scores >= 2.0 even 3 dB under its threshold): ~1/4
block after the last one instead of 2 block lengths. Transmitter policy: an **end sound**
after an audible M-FSK transmission, 0.1 s after its last block: 1800 Hz 120 ms, 20 ms
quiet, 1200 Hz 160 ms (the author chose it among 4 candidates: a downward sweep, two tones,
three beeps, a chime), so a person hears it is over (a half-duplex radio's "roger beep");
switch in the apps' settings, on by default; none on the ultra modems (not heard), none on
the other modems (their postamble). **Rejected**: a steady tone (a carrier gave a false SSTV
VIS live, run 34); the receiver using the sound (it needs none). **Cost**: +0.4 s on air
per M-FSK transmission (fsk16's short block 1.38 s -> 1.78 s); listening +0.7-0.9 ms of CPU
per second of audio. **Evidence**: `stream_mfsk` tests `the_first_block_is_hinted`,
`a_transmission_cut_off_ends_early`, `the_end_sound_after_an_mfsk_text`,
`no_detector_takes_the_end_sound_for_a_start`; `rx_status::an_mfsk_hint_then_its_blocks`;
E72.

### B20. The room block: M-FSK hopping over 4 tone groups, the echo gathered (2026-12-20, experimental)
**Decision** (made overnight under the author's mandate of 2026-12-20, "room modems that
work BY the echo, not only absorb it"; for the author's review; PROTOCOL 19.7, DESIGN E74):
a third M-FSK block, the room block, sent by two new modems room-fsk64 / room-fsk256 (ids
206 / 207, not on air). Frame symbol p sends in tone group p mod 4, a contiguous quarter of
the M tones; a data symbol carries SF - 2 bits; ldpc12 and header C as the long block; its
own four Costas arrays name it. The receiver measures the room's echo profile on the
block's own Costas cells and adds, for each data symbol, its group's tone powers over the
next 3 symbols weighted by that profile (a noncoherent RAKE).
**Why**: the room's echo, not noise, breaks M-FSK across a room (E68; live run 36: fsk64 at
the far end 26-38 % symbol errors, the previous tone 4-5 dB under the own one). A RAKE on
plain M-FSK loses (E68 reading 6: the echo lies under the next symbols' own tones);
hopping frees those bins, the standard answer of underwater acoustics, the hardest echo
channel (frequency-hopped MFSK: Green & Rice 2000; JANUS / STANAG 4748 FH-BFSK; WHOI
Micro-Modem FH-FSK). On measured rooms (run 30 / 31 IRs, the core end to end) fsk64 fails at
every SNR in a room at 2-3 m and through three rooms; room-fsk64 decodes there from -4 dB at
2 / 3 of fsk64's rate, room-fsk256 from -10 dB; the RAKE adds ~2 dB of it, the groups
(contiguous, not interleaved) the rest. Honestly, in the gain metric: room-fsk64 sits on
about fsk256's curve (2.1x faster, 2-4 dB less robust in rooms: the fastest modem that
passes a room), room-fsk256 is +1..+3 dB over fsk256 in rooms (-1.2 dB on a clean path).
**The ceiling on a symbol's SNR** (RX-46, the same night, E74 4; a receiver change of
fsk16 / 64 / 256 too): the noise level of a tone at least the symbol's signal / 100 (20 dB)
in the likelihood. Without it fsk64 / fsk256 failed on STRONG signals with an echo or a
steep response (confident wrong LLRs the LDPC cannot undo): fsk64 touching from +20 dB,
fsk256 through three rooms at any SNR. Near a threshold a symbol has ~9 dB: unchanged there
(E60 / E63 thresholds re-measured equal; live M-FSK runs 31-34 408 / 408 the same), the
author's rule that radio reception must not get worse.
**Rejected**: echo treated as noise in fsk16 / 64 / 256 (absorbs, does not use; stays an
option for the radio modems, RX only); interleaved groups (each group across the band: a
cut tone's leakage lands next to the next symbol's tones, 2-10 dB worse); SF 4 (8 ms symbols:
the echo outlasts 4 symbols, fails in a room); K = 8 (2 dB more in three rooms, 25 % slower);
SF 7 (hop128/4c: -8 dB everywhere at 78 b/s: a new detector size; ROADMAP).
**Cost**: rate SF - 2 of SF bits a symbol (room-fsk64 50.2 bit/s net vs fsk64's 73.4;
room-fsk256 18.3 vs 23.9); in white noise it still decodes 1 dB lower than the long block
(-12 / -17 dB, its longer block holds more energy per bit), so ~0.6 dB worse at equal rate;
no short block yet (a short text takes a whole room block, 17 s on room-fsk64); listening
+12 % CPU (a third template at SF 6 / 8: 4.1 -> 4.6 ms a second of audio); the prefix
"room-" shared with the OFDM room family (every use checked: the M-FSK path never reads a
profile from it).
**Evidence**: E74 (Python simulation on measured rooms; the core end to end on the same
rooms); `mfsk::tests::room_round_trip_clean`, `room_block_in_a_room` (synthetic room: fsk64
fails, room-fsk64 decodes), `stream_mfsk::tests::room_modems_through_the_transmitter`;
vectors `room-fsk64_symbols`, `room-fsk256_symbols`, `room_fsk64_block`, rebuilt from the
text by test_spec. Not yet: live.

### B21. M-FSK's sequence estimator for a room's echo (2026-12-20, RX-47)
**Decision** (the author, 2026-12-20: "згоден"; PROTOCOL 19.4, DESIGN E75): the receiver of
fsk64 / fsk256 (and ultra-fsk64 / -256), after every plain way fails for a group, decodes its
2 best candidates (score >= 8) once more with a noncoherent sequence estimator over the
room's echo: a BCJR over the previous symbol (M states), the echo two and three symbols back
from per-survivor paths (PSP), max-log, the echo profile from the block's own Costas cells.
RX only; the on-air format unchanged.
**Why**: in the far room (live runs 36 / 38 / 39) every fsk64 symbol was clear on the
waterfall, yet 27-38 % were read wrong, ~60 % of them the previous symbol's tone (its echo
stronger over the 32 ms window than the new tone in a dip of the room's response). The echo
of symbol n-1 is predictable once n-1 is known: a trellis makes it evidence for n-1, not a
rival of n (E68's RAKE on plain M-FSK lost because it could not tell whose tone a bin was).
On those 9 live blocks: symbol by symbol 1 decoded, BCJR 9, BCJR + PSP 9 (12-22 % symbol
errors); in E74's measured rooms (simulation) fsk64 now decodes at 1 m and 2-3 m (was -),
fsk256 through three rooms (-6 dB, was -). It complements the room modems (B20), which stay
for the heavy echo: through three rooms (live run 40) fsk64 has 36-40 % symbol errors and
fails even so (BCJR + PSP 26 %, at the edge), room-fsk64 8 %.
**The author's rule** (B20: echo robustness must not cost the radio modems): it runs only
after the plain ways fail and only for candidates with a score >= 8 (where a group could
have echo worth using: about 9 dB over the threshold; live false candidates score <= 6.0,
the rescued ones 11.3-13.9), so a radio's weak signal takes the same path as before. White
noise thresholds re-measured equal (`mfsk::tests::measure`: long 10 / 10 at -6 / -11 /
-16 dB, short -6.5 / -12 / -17); live M-FSK runs 31-34 409 / 409 (408 the same + 1 fsk64 newly
decoded), runs 35-39 every earlier decode the same + 8 new.
**Rejected**: (1) a longer memory for fsk16 (PSP depth 8 / 16 / 32: no gain at all in a
room, its 8 ms symbols' echo outlasts any useful model); (2) PSP with w >= 0.1 only (lost
the 2-3 m room); (3) the exact log-sum in the passes (kept behind the constant `MAX_LOG`): several times the CPU; max-log chosen for it; (4) running
it for every candidate (~130 false ones in 45 s of live audio: 0.7 s each at SF 8);
(5) for the room block (its RAKE does the job, B20). Per-tone normalisation, a shifted or
shaped FFT window, and an onset (rise) detector were measured on run 40 and lose or tie
(E75 live analysis): the tail lasts the whole next symbol.
**Cost**: CPU only when a group fails: SF 6 ~8 ms, SF 8 ~40 ms a try, 2 tries a group;
listening 5.4 ms a second of audio (RX-46 4.6; partly load, not separated); the decode of a
far-room fsk64 block comes ~18-19 s after its start instead of never; ~250 lines in
`mfsk.rs` (`decode_echo`).
**Evidence**: E75 (Python `e75_fsk_mlse.py live / sim`, `e75_live_tail.py`; the core:
`mfsk::tests::echo_sequence_estimator_in_a_room` (SF 6 and 8 in synthetic rooms decode,
symbol by symbol at the same sync does not, noise alone gives nothing),
`room_block_in_a_room` moved to a harsher room (RT60 1.2 s: since RX-47 fsk64 passes the
milder one, the test's premise, not the code, changed)).

### B22. room: one delay for a failed long block (receiver only, 2026-12-22, RX-48)
**Decision**: a block of a profile timed symbol by symbol (room, air) that is longer than
time_smooth + 1 = 13 symbols (today room-bpsk 27, room-qpsk 14) and does not decode whole is
demodulated once more with ONE delay for the block. Strictly more codewords decoded: kept
for the rest of the segment (a later failing block may switch back the same way); else the
first result stands. `RxModem::other_timing`, `SegmentDecoder::step`.
**Why**: the per-symbol delay is the phase slope between neighbouring pilots, and the pilots
sit on other carriers in the next symbol (they repeat every 4). In a long dense echo each of
the 4 sets reads another delay, even with the whole echo inside the prefix; the average over
+-12 symbols evens them out in the middle of a block but not near its ends, and the wrong
slope turns the outer carriers. A block of up to 13 symbols averages all of itself in every
symbol: no error, hence only the longest (most robust) modems suffered.
**Gain** (E78, measured rooms, 8 trials a point): room-bpsk and room-qpsk through three rooms
never (0 of 8 at +40 dB) -> from +25 dB; room-bpsk at 1 m +12 -> +9; the other points equal.
**Rejected**: (1) one delay always: the same gain here, but a phone moving evenly needs the
per-symbol delay it was made for, and trying the second way only after a failure cannot
lose a codeword; (2) taking each pilot set's own mean delay out before the average:
room-qpsk decodes, room-bpsk through three rooms still fails.
**Cost**: one more demodulation + LDPC of a failing long room block.
**Evidence**: `stream::tests::a_long_dense_echo_is_timed_by_the_block` (4 synthetic rooms, no
noise; without the second try 0 of 4 codewords); simulation only: no live recording of the
corpus gained or lost a transmission. Not yet: live, through three rooms.

### B23. air / ultra: a second FFT window for a failed block (receiver only, 2026-12-22, RX-49)
**Decision**: a block of air or ultra that does not decode whole is demodulated once more
with the window in the middle of the prefix (`Profile::early_backoff`: air 480 instead of 96
samples, ultra 384 instead of 192). Kept for the rest of the segment when more codewords
decode, or as many with an SNR read 1 dB higher; given up for the segment after 2 blocks it
did not help. The air header is retried the same way. `SegmentDecoder::step`,
`header::demodulate`.
**Why**: the preamble is found at the STRONGEST arrival. In a dense echo that is often not
the first; every arrival more than `backoff` (air: 2 ms) before it puts the next symbol into
the window, though the whole echo fits the prefix. Measured (E79): air-64qam in such a room
11-13 dB with the usual window, 22.4 dB 8 ms earlier.
**Rejected**: the middle always: on the live recordings with a failure it is worse (96
complete -> 84 with 8 ms, 89 with 4 ms), because usually the direct sound is the strongest
and the prefix is needed for the late echo. narrow has its window in the middle already.
room: left for its redesign (ROADMAP 1).
**Cost**: one more demodulation + LDPC on at most 2 failing blocks a segment: +2 % receiver
CPU on the recordings full of failures.
**Evidence**: `stream::tests::a_strongest_arrival_after_the_first_moves_the_window` (4
synthetic rooms; without the second window codewords are lost); live (43 recordings with a
failure, 172 transmissions): lost codewords 83 -> 72, 22 -> 11, 8 -> 4, 70 -> 66 in four, one
recording 1 symbol fewer, 96 = 96 complete.

### B24. The ultra-room modems (2026-12-22, TX-27 / RX-50)
(Since 0.7.0 the symbol is 160 + 45 ms (B33) and the header its own (C14).)
**Decision** (the author, 2026-12-22: format and transmitter changes are welcome when they
are for the better; proposed as options A and B): four experimental modems for a long echo
near ultrasound. (1) ultra-room-bpsk / -qpsk / -16qam (ids 42-44): the ultra band with twice
the useful symbol and the prefix, 80 + 32 ms, 240 carriers 12.5 Hz apart; pilots, FEC,
headers and the Doppler pilot as ultra's. (2) ultra-room-fsk64 (id 208, not on air): the room
block of B20 shifted up as the other ultrasonic M-FSK. The plain ultra modems stay.
**Why**: through three rooms 40 % of the ultrasonic energy comes after ultra's usable prefix
(E78), and the echo of fsk64's 32 ms symbol covers the next one (E77). Measured on the same
responses (E80, 6 trials a point), all decoded from:

| through three rooms, still | plain | room |
|---|---|---|
| ultra-bpsk | +16 dB | +9 dB |
| ultra-qpsk | never (2 of 6 at +25) | +12 dB |
| ultra-fsk64 | 0 dB | -6 dB |
| ultra-fsk64, moving +-5 cm at 1 Hz | never (2 of 6 at +6) | -3 dB |

ultra-16qam at 2-3 m +25 -> +20. Same speed as ultra (ultra-room-fsk64: 50 bit/s, ultra-fsk64
73).
**Rejected**: replacing ultra: closer carriers cost bpsk ~3 dB on a moving phone at 2-3 m;
24 + 80 ms (5 % faster, 3 dB worse through three rooms) and 45 + 80 ms (bpsk 1-2 dB better,
8 % slower); 32 + 40 ms (22 % slower, bpsk no better); 64QAM and denser (16QAM already fails
through three rooms); ultra-room-fsk256 (E77: no gain).
**Cost**: older receivers say "newer program" for ids 42-44; four more names in the lists. No
OFDM modem decodes a moving phone through three rooms: ultra-room-fsk64 does.
**Evidence**: E77, E78, E80 (simulation on measured rooms); vectors `ofdm_ultra_room_qpsk`
(rebuilt from the text by test_spec), `ultra_room_fsk64_block`;
`stream_mfsk::tests::the_ultrasonic_variant`. Not yet: live.

### B25. narrow / ultra: a longer channel average for a failed block (receiver only, 2026-12-22, RX-51)
**Decision**: a block of narrow, ultra or ultra-room that does not decode whole is demodulated
once more with the channel averaged over +-16 symbols instead of +-4
(`Profile::long_time_smooth`); kept for the segment when more codewords decode, given up
after 2 vain blocks. The three second ways (B22, B23, this) share one loop,
`SegmentDecoder::other_ways`.
**Why**: a segment's first block has no earlier block's channel to lean on (`with_prior`). Its
own estimate has ~2 pilot looks a carrier, and where the channel changes from carrier to
carrier it cannot be averaged over neighbours (B17): too noisy for a dense modulation. Live
narrow-1024qam at 25-27 dB lost the first block in 5 segments of 5 (0-2 of 8 codewords, the
next ones 7-8 at the same SNR); with this 7-8 of 8. (An old observation, DESIGN M8: "the first
blocks of the segment are bad"; the author remembered it, 2026-12-22.)
**Rejected**: +-16 always: on HF it loses (E79: narrow-qpsk at +6 dB, CCIR moderate 6 of 6 ->
4 with +-12).
**Cost**: one more demodulation + LDPC on at most 2 failing blocks a segment.
**Evidence**: E81; `stream::tests::a_segments_first_block_decodes_near_the_threshold`.

### B26. The soft bits' weights: volume, class, tone, short block (receiver only, 2026-12-23, RX-55)
**Decision** (the author; found by the December audit, a1 and a5):
1. A bit known for certain (an LDPC filler) weighs 1e30, not 1000.
2. In an uneven modem each class's soft bits are times (its scale / the first class's scale)^2.
3. A kept copy for a repeat (D5) weighs SNR / median |H|^2, not SNR.
4. narrow: a carrier over 10 x the median noise of its window (+-8 carriers) keeps its own noise and is left
   out of its neighbours' mean. The other profiles keep the plain mean.
5. A block that fails with a clock estimate but decodes half or more is also tried without it, and only
   the codewords it adds are taken: its clock, channel and soft bits stay (B18 is for less than half).
6. The median noise of a block's symbols (B6) is taken only over symbols whose noise can be seen.
**Why**: (1) soft bits are in units of |H|^2 and grow with the square of the input's level, to 15 000 - 30 000
from a cable; "certain" then was the least sure bit of its checks. (2) both classes meet in one codeword;
air-1024qam-lo64's 64QAM bits were 12 dB too weak, in the very band the modem is for (B13). (3) every copy was
counted by its received power once too often. (4) one whistle made 17 of narrow's 47 carriers look noisy.
(5) with better soft bits more blocks decode over half with a slightly wrong clock, and lost the rest.
(6) a carrier with one pilot look is its own estimate: room-64qam's blocks of 5 symbols had three symbols
with "no noise", and the other two were erased.
**Rejected**: (3) the mean |H|^2 (3 codewords worse on a live repeat); (4) a limit of 4 x the median (an echo
makes some carriers truly that much noisier: narrow-4096qam in a late one 73 -> 53 codewords, narrow-1024qam 93 -> 81;
it gains in a short echo and completes 2 more recorded transmissions: a trade, so not taken); (4) for air too (49 live recordings:
air-1024qam 1618 -> 1990 codewords lost; its window is 17 of 1564 carriers); (5) taking the whole other try
(narrow-1024qam at its threshold 665 -> 747 lost: it spoils the prior of the next blocks); a longer smoothing of
the Doppler track (+0.1-0.2 dB for air-qpsk, but 1.1 dB lost by air-1024qam on a moving phone): put off.
**Cost**: one more demodulation + LDPC for a failing block that had an estimate.
**Evidence**: DESIGN E83; `tests/receptions.rs`, `ldpc::tests::volume_does_not_matter`.

### B27. The clock: an impossible one is not believed; fsk4 follows the drift (receiver only, 2026-12-23, RX-56)
**Decision** (the author; audit a1-6, a1-9): (1) a clock ratio from the places of the preambles is used only within
300 ppm (`receiver::believable_clock`), as the one from the postamble already was; beyond it there is no estimate, and
the block is searched for its clock as usual. (2) fsk4's timing loop is of second order: half of each segment's error is
taken at once, a quarter goes into the drift per segment; the search is +-16 samples (was +-8).
**Why**: (1) in a live recording two false preambles gave -265 880 ppm, and 63 block decodings used it. (2) a clock error
is a steady drift, and a loop without a drift term lags behind it: fsk4, the modem of last resort, lost blocks from ~100
ppm on, though the receiver accepts 300.
**Cost**: none in time. At 300 ppm and 0 dB one block in three was still lost in the audit's trial.
**Evidence**: a block of 1020 bytes at 5 dB: 540 wrong bytes at +300 ppm -> 0, 12 at +150 -> 0 (`signals::tests::
fsk4_follows_the_clock`); at the threshold, 30 ppm: +0.02 dB still, +0.03 with an echo; at 150 ppm, -4 dB: 24 -> 0 of 72
codewords lost (audit).

### B28. A tone near 7 kHz that is not the pilot (receiver only, 2026-12-23, RX-57)
**Decision** (the author; audit a1-7): a modem without a pilot (narrow, room, fsk4) is received with the path delay
standing still (`Dewarper::stand_still`):
1. A header of such a modem, while the dewarper follows a tone that has moved the delay since the preamble: the band is
   made again from 0.1 s before the preamble, from the stored raw audio, and the preamble is found again there.
2. A header that does not decode while a tone is followed is read once more on the side, from the raw audio; if it is of
   such a modem, as in 1.
3. The delay stands still until the transmission ends (or until nothing is being received), then follows again.
   The look back and the post-processing read such a modem from the raw audio.
**Why**: the audible band always passes the dewarper (PROTOCOL 14), and a whistle or a carrier within ~70 Hz of 7000 Hz
passes its gate. 30 Hz off is read as 4300 ppm of motion: the whole transmission was lost, header included, already with
the tone 20 - 26 dB under the signal, and nothing said why.
**Rejected**: only 3 (the plan's "simple" form): the header is known ~1 s after the preamble, and that second is already
stretched (narrow-qpsk, narrow-64qam: 0 of 4 as before). Reading every modem from the raw audio too, always: twice the
work for a rare fault. A message on the screen: no recording has ever had such a tone (11.5 h).
**Not cured**: air-\* with a foreign tone beside its own pilot; a file read by the batch receiver (`receiver::receive`:
the Python tools); a tone that begins in the middle of a segment.
**Cost**: ~4 s of raw audio read once a transmission, only when a tone is followed. Without a tone nothing runs.
**Evidence**: DESIGN E84; `tests/receptions.rs`, `doppler::tests::a_foreign_tone_no_longer_stretches`.

### B29. The channel of every cell from the pilots around it (receiver only, 2026-12-23, RX-58)
**Decision** (the author): the channel of an OFDM cell is the weighted sum of the pilots up to 6 symbols and 6 carriers
away (on about its own carrier up to 16 symbols) with the least expected squared error (a Wiener filter, `wiener.rs`), for every OFDM modem and header. The weights
need to know how alike the channel is some symbols and carriers apart: seven numbers for ~200 carriers (an early cluster of
paths and the room's tail, each with its delay and its own speed of change; the noise), picked from a short list of values
by how well the block's own pilots are predicted from each other. A soft bit is weighted by the error expected in its own cell.
**The plain average** (B17, B25) stays for: a try with the channel of other blocks (`with_prior`), the ranking of the 14
clock errors (it costs a quarter), the analog pictures (their weights are measured with it), the SNR shown, and as the last
way for a block still not whole: of it only the lost codewords are taken, it is never kept for the segment.
**Why**: an average over +-1.2 s is right for a phone on a table and wrong for one in a hand, where the notches above
12 kHz move within 0.1-0.2 s (HARDWARE_TESTS run 44: air lost 10-20 dB). A shorter average alone does not help: the
channel also differs from carrier to carrier, and few pilots are noisy. No setting, nothing assumed about motion.
**Rejected**: a shorter time average (+-6 .. 0 symbols: worse, moving too); choosing between a few fixed averages a block;
a measured Doppler instead of the prediction test (the 7 kHz pilot sees the direct path only, not the echoes against it);
6 symbols for every pilot (the first version: in a still channel worse than B25's +-16, narrow and ultra lost 0.03-0.11 dB in
an echo; DESIGN E87 point 5); 16 symbols of all 6 carriers (as good within the noise, twice the work).
**Cost**: one PC core, a block: 1-7 ms -> 1-32 ms, 0.2-2 % of its sound's length (air the most); a phone not measured. A dropout's cells take the nearest pilots only:
with all of the block's a hostile or an unlucky long block took minutes (`wiener::tests::a_long_dropout`).
**Not cured**: 64QAM in a hand is on the edge, 1024QAM gets nothing: above 14 kHz the channel changes inside the 80 ms
symbol (a format matter, ROADMAP).
**Evidence**: DESIGN E87; `wiener::tests`, `tests/receptions.rs` `a_phone_in_a_hand`.

### B30. Pilots 1 in 6 where they are enough (2026-12-24, experimental)
**Decision**: narrow from 64QAM on and the BPSK / QPSK of room, wide-room and air have a pilot in every 6th cell; all else keeps every 4th
(PROTOCOL 6.3).
**Why**: +11 % speed for nothing else, since B29 reads the channel from the pilots around each cell and needs fewer.
**Price** (simulated, 10 % of the codewords lost): 0-0.25 dB still, 0.1-0.6 dB in an echo (narrow-256qam the most), 0.2-0.4 dB in a hand.
**Rejected**: 1 in 6 for narrow up to 16QAM (short-wave fading, paths 4 ms apart, 2 Hz: 20-90 % of the codewords lost against 0-5 %), for
air-16qam (in a hand 26 % against 4 %), for room's 16QAM (2 dB in a hand).

### B31. narrow in eight widths (2026-12-25, experimental)
**Decision** (the author's idea): `narrow-DENSITY@W`, W = 0.9 1.5 2.7 3.6 4.2 5.1 6.0 kHz beside the 2.2 kHz one; fixed steps, not any band
(B8, B15: a free band multiplies what has to be tested). The depth grows with the width, so a block lasts as long (D3).
**Why**: a radio that passes more than 2.2 kHz carries the same speed at a lower density: on the measured response of two FRS handhelds
16qam@3.6 has narrow-64qam's speed and stands 4 dB more hiss, 16qam@5.1 has 256qam's and stands 8 dB more.
**Not won**: narrower than 2.2 kHz gains nothing against noise alone. **Open**: which widths stay; the apps do not offer them; not tried live.

### B32. The slow OFDM (2026-12-24, experimental)
**Decision**: room-qpsk-x3 .. -x23 and ultra-qpsk-x3 .. -x21 (PROTOCOL 20): an M-FSK block's message in QPSK on 640 (320) carriers, every bit 3-23
times on other carriers and at other times; no preamble, no header, the pilots alone say where a block is and which modem it is.
**Why**: in a room M-FSK loses 5-7 dB to the echo's notches, for it cannot add its copies in phase; and it is slow. Through an echo measured in a flat
(run 53) room-qpsk-x3, -x6 and -x11 came 18 times of 18 at 20, 5 and 0 dB, where fsk16 and fsk64's short blocks came 0 of 24.
**Price**: movement. At 1 m/s an audible one is lost (0 of 24, fsk16 24 of 24): a walk is M-FSK's.
**Names**: x and the number of copies (the author). **Evidence**: HARDWARE_TESTS runs 47-49, `slow::tests`.

### B33. A room's symbol: 160 ms + 45 ms (2026-12-24, 2026-12-26)
**Decision**: room, the new wide-room (the same symbol in air's band, with air's pilot tone) and ultra-room have a symbol of 7680 samples behind a prefix of 2160.
room goes up to 8 kHz. room-16qam .. -4096qam are retired: wide-room took their place.
**Why**: room spent 36 % of its time on the prefix. Simulated in the rooms of runs 30 and 31: room-bpsk / -qpsk 1.6 times as fast at the same
threshold, room-qpsk through three rooms 37 -> 18 dB; wide-room-qpsk 1.9 times as fast as room-16qam was and 6 dB easier. ultra-room (it had 80 + 32 ms) after
run 58: 16QAM in an echo of 0.4 s 1 % -> 97 % of the codewords, 9 % faster.
**Live**: run 57, wide-room-16qam from the other end of a room: 8 pictures without a lost codeword; run 54: 2 of 2 where air-16qam gave 0 of 2.
**Price**: movement, for the carriers lie closer: wide-room up to 9 dB worse than air in a hand (so air stays for now), room-bpsk 1 dB, ultra-room-qpsk in
a hand AND a strong echo 94 -> 61-78 % of the codewords.
**Rejected**: a prefix of 20 ms (faster, QPSK lost through three rooms); the 7 kHz tone in room (helped at 2-3 m, cost 2 dB at 1 m).

### B34. 256QAM and 1024QAM for wide-room and ultra-room (2026-12-26, experimental)
**Decision** (the author: "we will make even denser ones"): wide-room-256qam / -1024qam, ultra-room-256qam / -1024qam. The link's ladders end with the 256QAM ones; 1024QAM
is chosen by hand only until it has passed live. ultra-room-1024qam has depth 5: with 4 it was no faster than 256QAM.

| modem (ldpc12) | bytes/s | 10 % lost at (3 kHz, noise) | a measured room, 45 / 35 / 28 dB |
|---|---|---|---|
| wide-room-64qam | 3746 | 19.8 dB | |
| wide-room-256qam | 5352 | 24.3 dB | 100 / 99 / 0 % |
| wide-room-1024qam | 6244 | 28 dB | 100 / 0 / 0 % |
| ultra-room-64qam | 585 | 12.1 dB | |
| ultra-room-256qam | 780 | 16.6 dB | 100 / 100 / 100 % |
| ultra-room-1024qam | 976 | 19.7 dB | 100 / 100 / 95 % |

**Limits**: from across a room (the second measured one) and in an echo of 0.4 s nothing above 64QAM passes, at any SNR; and none stands a moving hand.
**Rejected**: 4096QAM (no room passed it). **Evidence**: simulated only.

### B35. The ultrasonic tone followed as the likeliest curve (receiver only, 2026-12-24)
**Decision**: `tone_track.rs` follows the 17.2 kHz tone by a Viterbi search over its frequency, not step by step.
**Why**: the tone was lost below ~10 dB, and a moving phone's data with it. Simulated, 10 % of the codewords lost, the phone moving: ultra-room-qpsk 14.1 -> 2.2 dB,
ultra-qpsk 12.0 -> 2.1, ultra-bpsk 12.0 -> 0.7; still and in an echo the same.
**Price**: the ultrasonic band is decoded 1.1 s later; in a trembling hand 0.2-0.35 dB.

### B36. A lost block read again without the Doppler pilot's delay (receiver only, 2026-12-27)
**Decision** (the author's yes, 2026-12-26): a block still lost after the second pass is read again from the raw audio, first with the straight line nearest to the
pilot's track, then with one still delay (`doppler::Again`). Only for modems with a pilot, and only when the track is no straight line there.
**Why**: among echoes the pilot's own phase turns and the track slips by whole turns, so a small movement was made into a large one. Without the pilot altogether is worse: close by, and in a
larger movement, it is needed (run 44's hand: 99 of 128 codewords with it, 0 without).
**Why both**: neither alone saves what the two do. The line's slope is as wrong as the track where that slipped. **Price**: none for what decodes; two more decodings for a block that is lost.
**Evidence**: DESIGN E88; `a_small_movement_in_a_room`, `read_again_without_the_swing`.

### B37. A lost block decoded in rounds, its data as pilots (receiver only, 2026-12-27)
**Decision** (the author's yes, 2026-12-26): `rounds.rs`. The soft bits after the LDPC decoder say what each cell held, and how surely; the channel is estimated again from all the cells and the
codewords are decoded again, at most 8 times (turbo equalisation, known since the 1990s). After B36, before the echo canceller. Given up for the segment after 2 blocks in vain.
**Why**: a moving phone changes the channel faster than 1 pilot in 4 or 6 can tell; with the channel known a room's symbol stands a hand as well as air's does.
**How it stays cheap**: one set of weights a band (~1.2 kHz), the cells that are not sure filled with the round before, a cell never tells about itself; the likeness fitted in the first 3 rounds only.
**Rejected**: weights solved for every cell (up to 2.8 s a block, no better in simulation); smaller windows for the fit (5 times faster; air-qpsk in a hand at 1 m 72-80 % lost against 61).
**Not cured**: 16QAM and denser in a hand, wide-room-qpsk in a hand at 1 m.
**Evidence**: DESIGN E88; `rounds::tests`.

### B38. Three settings for a phone that moves: room-move, room-firm, ultra-move (2026-12-27, experimental, branch exp/moving)
**Decision** (the author: settings of the room modem for movement, for echo or for speed; test modes into the experimental version): three modems beside the old ones, nothing replaced.
- **room-move-qpsk**: 80 + 30 ms, 0.8-18 kHz, every 2nd cell a pilot, each codeword in its own part of the band (PROTOCOL 7.3). Movement takes the high part, the low one passes.
- **room-firm-qpsk**: the same symbol, 0.8-7 kHz only: slow, loses next to nothing in a hand, bears a weak signal.
- **ultra-move-bpsk**: ultra's symbol, every 2nd cell a pilot, and **no 17.2 kHz tone is sent**: the receiver, finding none, follows nothing.
**Why**: every echo of a room moves its own way. One common Doppler taken off gives nothing; the channel must be learnt again and again. The share of the signal this costs is at least echo x Doppler spread
(45 ms, 15 cm/s: 12 % at 3 kHz, 47 % at 12 kHz), so of movement, echo and speed two can be had.
**Price**: speed (whole 5.1 / 1.6 kbit/s against wide-room-qpsk's 10.7) and the longest echoes: in one of four other measured rooms the 30 ms prefix was too short (room-qpsk whole, room-firm half, room-move nothing).
**Rejected**: pilots uneven over the band (too few at the bottom); room-firm with 1 pilot in 3 (42 % lost at 20 cm/s against 3); the 7 kHz tone in room-move (no difference); a second reading without the
tone for ultra-move (more work for the receiver than not sending it).
**Evidence**: DESIGN E89, `receptions::modems_for_a_phone_that_moves`, simulated only; the simulation agrees with run 65 for the audible modems, in ultrasound it is not checked.

### B39. All the slow OFDM with symbols of 160 ms (2026-12-27, the author)
**Decision** (TX-34 / RX-66): room-qpsk-x3 .. -x23 have symbols of 160 + 20 ms, twice as many, in place of 320 + 20 ms: the signal of the ultrasonic ones and of the link's frames (J12). The same bits, copies and pilots.
**Why**: a hand. Simulated in the author's room, 6 movements, blocks heard: x3 at 20 cm/s 84 of 84 (49 of 90 before), at 50 cm/s 53 of 84 (2 of 90); x11 24 of 24 (19) and 19 of 24 (0).
**Price**, taken knowingly by the author: a block 6 % longer; in white noise about 0.1 dB for x3 and x6, 0.4 dB for x11 and x23. **Gain besides**: one detector for the audible band again.
**Rejected**: 80 + 20 ms: whole at 50 cm/s, but in the room of the longest echo x3 has 0 of 13. **By ultrasound** the x* stay as they are, for devices that lie still: with 40 ms and 1 pilot in 2 x3 holds
10 cm/s (57 of 60), not 20 (5 of 60); ultra-fsk64 as it is holds 50 cm/s.
**Evidence**: DESIGN E91, `slow::tests`; simulated only.

### B40. ultra-room-fsk16 in ultra-fsk16's place (2026-12-27, the author)
**Decision** (TX-35 / RX-67): the ultrasonic fsk16 is a hopping one: the room block of SF 4 (PROTOCOL 19.7), 16 tones in 4 groups, the echo of the next 3 symbols added; a short text in the short room block of 2.5 s.
ultra-fsk16 (id 203) is gone. The other M-FSK modems stay as they are.
**Why**: simulated in the author's room ultra-fsk16 has 9-10 blocks of 10 still and none of 60 from 10 cm/s on (0 of 10 at 2 cm/s). The hopping one, 6 movements: 42 of 42 at 10 and 50 cm/s, 41 of 42 at 1 m/s.
No sensitivity is lost: in white noise (3 kHz, 24 blocks a point) half of the blocks come at about -8.1 dB, ultra-fsk16's at -6.9; all of both from -6.5.
**Price**, half the speed (103 bit/s for 201; ultra-fsk64 has 73), a short text 2.5 s for 1.4; in the longest echo measured (room r3) 3 of 7 still and 1 of 7 at 20 cm/s, where ultra-room-fsk64 is the one to take.
**Evidence**: DESIGN E91, `stream_mfsk::tests::the_ultrasonic_variant`; simulated only.

### B41. air is what wide-room was; its old shape stays inside the densest modems only (2026-12-27, the author)
**Decision** (TX-36 / RX-68): `air-qpsk`, `-16qam`, `-64qam`, `-256qam`, `-1024qam` are wide-room's modems (B33, B34: symbols of 160 + 45 ms, ids 45-47, 49, 50, repair 10 %) under air's name;
air-bpsk (id 13) has that symbol too. The names wide-room-* and the ids 14, 15, 17, 20, 21 are gone. The old shape (80 + 20 ms; `air80` in the code) stays where the new one has no measured twin:
air-4096qam, air-1024qam-lo64, the analog and the neural pictures; and in the air header, whose sound is unchanged.
**Why**: nearly the same speed and 1-5 dB better at 1-3 m; live (runs 54, 57) wide-room-16qam came where air-16qam lost everything. One family less to choose from.
**Price**: a phone in a hand, 1-9 dB worse (B33). Here, 34 dB: 16QAM gets 162 of 288 codewords at once, 75 % and more before; the files still came whole, 3 of 3. QPSK 215 of 216. For movement: room-move, room-firm (B38).
**Evidence**: DESIGN's entries of B33 and B34; `receptions.rs` (`a_late_echo_in_the_room_modems`, `a_phone_in_a_hand`). air-bpsk with the new symbol is only simulated.

### B42. 4096QAM with the long symbol (2026-12-28, the author)
**Decision** (TX-37 / RX-70): air-4096qam takes air's shape (160 + 45 ms; id 22 stays, no compatibility); a new ultra-room-4096qam (id 56) with blocks of 16 codewords; ultra-4096qam leaves the app's lists (I13), the core keeps it.
Of air's old shape only air-1024qam-lo64 is left among the modems (until B43), and the analog and neural pictures and the air header.
**Why** (DESIGN E97, simulated): in six rooms with echoes, at rest, the short symbol lost everything at 42 dB (air 96 % even at 50); the long one 18 % (air) and 17 % (ultra): 4 and 5 rooms of 6 without a loss.
**Price**: air 0.25 dB without an echo and 2 % of speed; ultra none, and 9 % faster.
**Blocks of 16**: 4, ultra's default, are 2 symbols of this shape: at the same speed three rooms of 4 lost most, with 16 (8 symbols, air's rule) one. An error burst costs a longer block (1.6 s for 0.4).
**Rejected**: a switch Usual / Echo: the old shape wins nowhere by more than that 0.25 dB.
**Open**: live. air needs ~38 dB; room-4096qam was dropped once, no room gave it. Half a millimetre of movement is too much for either.

### B43. Four things for the dense modems (2026-12-28, the author)
**Decision** (TX-38 / RX-71; simulated, DESIGN E98):
1. Blocks of 8 codewords for ultra-room-256qam (were 4) and 12 for -1024qam (were 5). In the two-way link 256QAM keeps 4 (`tx::link_depth`): a burst there is short and its answer is waited for.
2. air-1024qam-lo64 takes air's shape (id 29 stays, no compatibility). No modem has air's old shape any more: only the air header, the analog and the neural pictures.
3. A new room-move-16qam (id 57), offered as 16QAM's "Movement" beside air-16qam (I12).
4. The receiver: `air` has a second FFT window for a failed block too (B23), 720 samples into the prefix. Without it a dense echo of 15 ms whose strongest arrival is not the first cost 1024QAM whole transmissions, which lo64's old shape had stood.
**Why**: (1) at rest in rooms with echoes 24 dB 21 -> 3 % lost, 28 dB 22 -> 6 %, the same speed or 3 % more. (2) at rest 38 dB 63 -> 0 %, for 2.4 % of the speed. (3) 40 % faster than air-qpsk in the blocks, about 20 with its 30 % of repair, and nothing lost up to 7 mm of swing.
**Price**: (1) in movement a little more is lost (0.1 cm at 34 dB 36 -> 47 %). (3) at 3 cm it loses 28 % where air-qpsk loses 8: for a hand, not for a walk. (4) one more try for a block that failed.
**Rejected**: room-move-16qam with ldpc12: air-qpsk's speed and strength, for a stronger signal.
**Live** (run 67): room-move-16qam did not beat air-qpsk far away, still or walked past, nor air-16qam in a hand at 1 m. It stays (the author): the case where it alone passes is not found yet.

### B44. The SNR shown counts the fades (2026-12-28, the author)
**Decision** (RX-72): the screen's SNR and the constellation's are those of an EVEN channel that would bring the decoder as much (`ofdm_rx::even_snr_db`): the noise found from the points themselves, then the exponential mean over them (EESM). The mark of what a modem needs has its own table on this scale (`rx_status::shown_need_db`). A point is drawn as bright as the decoder trusts it. Uneven modems (lo64) have their measured SNR limited by the points' scatter too, as the even ones always had.
**Why**: the number was the middle carrier's by the pilots' plain average. In an echo it said 13 dB where the code had 10; with a phone in a hand -5 where it had 8; for lo64 265 dB. Checked against the points really sent (run 67, 110 blocks): within about 1 dB (1.3 at the most), the old one up to 14 off. At 8.2-8.6 dB (16QAM needs 8.6) 29-81 % of air-16qam's codewords passed, at 8.8-9.2 94-100 %.
**Price**: some milliseconds a block. The number is lower than before in a room: it is not a loss.
**Rejected**: the mean SNR (a few strong carriers hide the faded ones).
**Open**: the receiver's own choices and the two-way link's steps keep the old `snr_db`: their thresholds were measured with it. In a moving hand it is far too low there, so the link can choose too slow a modem.

### B45. eXtreme: two modems for the microphone at the speaker or a cable (2026-12-29, the author)
**Decision** (TX-39 / RX-73; simulated on the channel of run 67, DESIGN E99): extreme-4096qam (id 58, 194 kbit/s raw) and extreme-16384qam (id 59, 207).
1. The points' density by frequency (the author: sparser ones on the weak parts of the band, denser on the strong): PROTOCOL 6.3's table. Fixed, not measured each time: one way, nobody answers.
2. Little protection: a prefix of 10 ms (45 in air), a pilot in every 16th or 12th cell (4th), LDPC 7/8, 5 % of repair, blocks of 1.4-1.5 s.
3. One preamble and header for the whole transmission, up to 255 blocks, and the postamble at its end (the author: no repeats). It saves 1.2 s in every 30.
4. PAPR 13 dB (10.5 for the other dense ones): their own clipping held them at 40-41 dB.
5. Depths up to 192: the header's 4 bits read a second list for these two (`EXTREME_DEPTHS`); the other modems' list is as it was.
6. In the receiver: a wider reach of the channel estimate; the long segment decoded in stretches of 30 s, so memory stays as for the other modems; a failed block read again without the pilot's tremble.
**Why**: 1 MB in 56 s for air-4096qam's 82; in the blocks 164 and 175 kbit/s of packets for 108.
**Price**: contact or cable only: in 4 simulated rooms of 4 everything was lost. Who comes after the start reads nothing until the end mark, and then the last ~60 s. 16384QAM gives 8 % of speed for ~3 dB more of signal (whole files up to +3 dB of added noise, 4096QAM up to +5). The app never takes either by itself.
**Rejected**: symbols of 80 ms or blocks of 4 symbols (slower); of 320 ms (4 % faster, bears less); denser points with ldpc23 (142-146 kbit/s for 164); replacing depth 7 in the common list (it would change what every other modem's header says).
**Changed by B46**: 5 % of repair and the postamble are gone. **Live** (run 68): the first try whole.
**Open**: the phone's time to decode; a cable measured (65536QAM could pass a flat one: 240 kbit/s from 53 dB); PAPR 13 dB for air-1024qam and -4096qam.

### B46. eXtreme: a start of 0.12 s, nothing at the end, no spare packets (2026-12-29, the author)
**Decision** (TX-40 / RX-74, DESIGN E100). Both extreme modems:
1. A start mark (a chirp of 20 ms, 1-16 kHz) and the header in ONE symbol (4 copies) for the preamble and the air header: 0.12 s for 1.23.
2. No postamble, and no repair packets by default. The packets keep their numbers: "send more" fills holes as before.
3. The block fits the content: on extreme-4096qam 5 to 8 symbols; on extreme-16384qam 8 or 9, for it loses codewords in a shorter one.
4. Silence of 0.1 s at both ends for 0.3.
**Why** (the author: the data needs a very good SNR, so the start need not bear more): the header was read 12 times of 12 with 22 dB more noise than run 67 had, the data dies at 3-5. 16 kB, a small picture, take 1.2 s in all; 300 kB 15.3 s for 19.4.
**Price**: one codeword that stays lost is a file with a hole; who misses the first 0.2 s gets nothing; a VOX or a squelch would eat the start (these modems are not for a radio). TX-39's extreme sounds are not read.
**Rejected**: blocks of 3 symbols (0-1 file of 12 whole); points of other densities: 16384QAM from 1 kHz on lost more on run 67's channel, no layout tried was better there.
**Live** (run 69): the start read 16 times of 16; 800 kB in 37 s, 166-173 kbit/s of content; the best volume ~30 %.
**Open**: a prefix of 5 ms (+3 % of speed, better on the two channels tried); the same start for air's dense modems.

### B47. eXtreme: a picture in less than a second (2026-12-29, the author's question)
**Decision** (TX-41 / RX-75, DESIGN E101):
1. On extreme-4096qam a content of up to 13.5 kB goes in a block of 4 symbols (5 before).
2. The receiver takes the header as a first look at the channel: its sound is known once it is read, and it has every second carrier; 4 symbols have pilots on a quarter of them.
3. 0.05 s of silence at the end for 0.1. In all 0.95 s: lead 0.1, mark 0.02, header 0.1, block 0.68.
**Why**: whole files of 12 on run 67's loud channel 5 -> 10; on run 69's (30 % of volume) with 3 dB more noise 9 -> 12. Longer blocks gain too and none lost. Nothing on air for it: no longer header, no more pilots.
**Price**: a small file bears less than in 5 symbols (loud channel, +3 dB of noise: 5 of 12 for 8); one more look at a first block that lost codewords.
**Rejected**: 3 symbols, 10 kB in 0.78 s (whole 13 and 15 of 16 at best, 7 with 3 dB more noise); extreme-16384qam in under 8 symbols (whole 0-10 of 16 in 4); finer noise steps for the channel filter (worse without the header, the same with it).
**Open**: live.

### B48. Long files: "send more" for every object at once; eXtreme: 1 % of repair, a header each 30 s (2026-12-29)
**Decision** (TX-42 / RX-76, DESIGN E102):
1. Every modem: a "send more" round mixes the objects' packets (it went object after object).
2. Every modem: the packets that fill the last block go to all objects by their size (all went to the first of the largest).
3. The extreme modems: 1 % of repair packets for a content of more than one block (none before; one block still has none).
4. The extreme modems: a start mark and a header each ~30 s, as the other modems have (one for the whole transmission before).
**Why**: run 70: 7 MB in 5.5 minutes on extreme-16384qam came but for ONE packet of 33 184. The last block had 141 spare ones, all for part 0; the missing one was of part 7, and four "send more" rounds, each stopped within 10-35 s, never got past part 6. Now a round's first block (1.5 s) has ~9 for each part.
Point 4 (the author's idea): 0.12 s in 30, 0.4 %; one who comes late, or whose start was lost, reads the rest. Not for the timing: that stood within 0.2 us for minutes.
**Price**: 1.4 % of an extreme modem's time.
**Rejected**: a header each 10 s (nothing on the recordings asks for it).
**Changes** B45 (one header for all) and B46 (no repair packets), for long contents only.
**Open**: live; a change of volume while it plays loses the blocks it is in (4 dB in 2 s: 5 blocks): B49.

### B49. A change of volume is followed by the 7 kHz tone (2026-12-29)
**Decision** (RX-77, receiver only): a block still lost in the second pass is read once more with its sound evened out: the pilot tone's level over 100 ms, made the same through the block. Only if that level changes by 0.5 dB or more; air and extreme modems.
**Why**: the volume turned by 4 dB in 2 s gives a block's points two sizes, and a dense modem loses it whole. Run 70, recordings: air-1024qam 22 codewords lost -> 0; extreme-16384qam 498 -> 359 (there were knocks too).
**Rejected**: evening out all the sound: good blocks of extreme-16384qam lost 1-3 codewords each.
**Price**: one more reading of a lost block, after the segment's end; a video gets it late.
**Open**: the ultrasonic modems (their tone is elsewhere in the band); live.

### B50. Where the short start is enough (2026-12-29)
**Measured** (DESIGN E103; the author's question: which modems can take it instead of the long one): the start of 0.12 s (B46) is found and read from 5.9 dB in quiet and 16.5 dB in a measured room, 5 dB or more before the data of air-qpsk and denser. air-bpsk and room-* need the long start (their data passes where the short one does not; in a dense echo no chirp is found at all), narrow and ultra a mark of their own.
**Decision**: only live video takes it now (E16, new on air anyway).
**Open**: air-qpsk and denser for every content, with a short end mark: a change of the format, waits for the author's yes.

### B51. air-qpsk and denser: the short start for every content (2026-12-29, the author)
**Decision** (TX-44 / RX-79, DESIGN E104, PROTOCOL 3.2, 4.1, 5.2):
1. air-qpsk, -16qam, -64qam, -256qam, -1024qam, -1024qam-lo64 and -4096qam begin each segment, and end, with the start mark and the header in one symbol: 0.12 s for 1.23. The silence of 0.3 s at the ends stays (the pilot needs it).
2. air-bpsk and room-* keep the long start (their data passes where the short one is lost, B50), narrow and ultra theirs.
3. The receiver looks for the mark by the energy of all its echoes within 12 ms too, not by one arrival alone.
4. It still reads the long start with these modems: the live recordings it is measured on have it.
**Why**: 2.2 s less for each transmission, a small picture or a burst of the two-way link most of all.
**Found on the way**: B50 looked at measured rooms and a direct sound. With echoes alone (the phone not in sight of the speaker) the mark was never found, 0 of 6, while the data came whole; point 3 brings 6 of 6.
**Price**: in echoes of 60 ms with no direct sound the start is lost more often than the data (read 2-4 times of 7 at 18-21 dB); the postamble and each 30 s are two more chances. A few words over the link go at air-qpsk or air-16qam where the steps under it, with the long start, now cost 2 s more.
**Rejected**: reading the header at other shifts from the mark (1 start more of 14); a lower threshold or a longer window (more false marks, no more headers read).
**Live** (run 71, across the room): 4 of 4 air-16qam transmissions whole, 13.2-14.9 dB; two of the starts were found with a score near the threshold (0.47-0.48). **Open**: turned away, in a moving hand. If starts get lost there: a header of two symbols, 0.22 s.

### B52. A short block is read with the channel the blocks before it showed (2026-12-29)
**Problem**: a block of 4 symbols has one pilot on each carrier, so the channel is as noisy as the data. Live video wants such blocks (E17), and in measured rooms they lost far more than blocks of 2 s.
**Decision** (RX-80): a block of at most 6 symbols that lost codewords is read once more, with what the last 3 blocks showed of the channel as one more pilot row. They need not have decoded: their pilots are enough. In live video the last block of a piece helps the first of the next.
**Why it cannot harm**: only after a loss, and only codewords whose CRC is right are taken from it.
**Rejected**: the known end of the block before as a training sound: it helps only where that block decoded, which is not where help is needed.
**Measured** (DESIGN E107), whole codewords in two measured rooms: air-qpsk 0.82 s at 17 / 20 dB 1 / 50 -> 9 / 56 %, air-64qam 0.82 s at 33 / 36 dB 14 / 48 -> 36 / 50 %. The live recordings: 175 the same, 22 -> 19 lost in the first pass of one. In noise alone (`margin quick`) the dense modems, whose blocks are this short, gain too: air-1024qam +12 %, air-4096qam +11 % of codewords near the threshold, no case worse.
**Price**: one more reading of a short block that lost something.

### B53. A weak start mark in an echo (2026-12-30, the author)
**Problem** (run 76): the phone some metres away, its volume low. The PC found 14 of 26 short starts; two messages by air-qpsk were lost by that alone, 7 and 8 of their 8 codewords were whole.
**Cause**: neither threshold is for a weak mark in a room. One arrival scored 0.25-0.36 (0.42 is asked), the echoes together 0.81-0.88 of the 0.85 asked.
**Decision** (RX-86): a share of 0.4 is enough where one arrival has a score of 0.20. Nothing on air changes.
**Why not a lower share alone**: 0.65 finds 24 of 26 too, but a quiet room's noise reaches 0.75, and the phone would read 2981 false headers in 16 minutes, not 835. Noise has no arrival over 0.16.
**Price**: 11 more marks at the PC, all true; 3 more at the phone.
**Evidence**: DESIGN E113, `sync::tests::a_weak_mark_in_an_echo` (0 of 20 before, 20 now).
**Open**: 16QAM and denser from there were too weak themselves; the header (4 copies) was read wherever the mark was.

### B54. A room's own noise in the hopping M-FSK blocks; a short header beside its mark (2026-12-30, the author)

1. **Problem**: run 78 lost a room-fsk64 block at -7.5 dB, 5 dB over its threshold. A hopping block's four groups of tones lie side by side; the noise level was measured after they had been put one over another, so the room's noise, all of it in the lowest group, counted for all four.
   **Decision** (RX-87): the level of every tone over the whole frame, gathered as the powers are.
2. **Problem**: run 79 threw away a burst with 24 of 24 codewords whole: its short header (B46) did not read at the strongest arrival, and did 1 ms beside it. **Decision** (RX-87): when it does not read, six more tries at +-1, 2, 3 ms, only where one arrival of the mark scores 0.2 or more: without that condition
   the phone's microphone gave 838 false marks to try.
Nothing on air changes.
**Evidence**: DESIGN E114; tests `noise_in_one_group_does_not_take_a_hopping_block` (0 -> 12 of 12), `a_short_header_is_read_beside_its_mark` (16 -> 24 of 60).

### C1. Costas-array preamble + blip
**Decision**: 7 tones x 50 ms (Costas: one clear correlation peak in time AND frequency,
+-300 Hz), then a 30 ms chirp whose direction tells the header kind.
**Why**: constant envelope (FM limiter); a single chirp broke with frequency offset (M2);
an up/down chirp pair sounded like an air-raid siren (unacceptable in Ukraine); 7 pure
tones time poorly in rooms (+-12 ms), the blip gives ~1 ms.
**Rejected**: Zadoff-Chu (chirp-like: offset becomes timing error; siren-like).

### C2. A segment header every ~30 s, three kinds
(Since 0.7.0 four kinds: the ultrasonic one is C14.)
**Decision**: every segment starts with a preamble and a header in one of three kinds
(PROTOCOL 5.2), chosen by the modem (`pipeline.uses_fast_header`): **air**, 8 air BPSK
symbols with 29 copies (0.8 s): air-\* (since C7) and room-\* (since C9) in their own band;
**fast**, the header's bytes in narrow-bpsk (0.24 s): 16QAM and denser, and air-\* in a
custom band; **robust** 4-FSK with frequency hopping (2.56 s, decodes wherever any data mode
does): everything else (fsk4, BPSK / QPSK), and any custom band without 400-2600 Hz.
**Why**: hardware runs: plain 4-FSK headers died in rooms (one tone in a notch every time);
without a header nothing is received. The fast and air kinds serve modes that need a good
channel anyway.
**Rejected**: soft-decoded / polar header (E9: no gain where it matters).
**Evidence**: v3 header 100 % on recorded rooms where v2 got 0-87 %; E9: the header never
fails before the data, except the 2 m room (E14).

### C3. Robust-header retries at earlier timings (E14, receiver only)
**Decision**: when the robust header fails, the receiver retries it at -4..-10 ms.
**Why**: in a reverberant room the preamble lands 9-10 ms late.
**Evidence**: the retries read 24/24 headers from 0 dB. Format unchanged.

### C4. Frequent sync word (from LRPT): not adopted -> a postamble instead (2026-11-26)
**Decision** (REVIEW 4): a POSTAMBLE (PROTOCOL 3.5): the preamble + header once more after
the last block, flagged; the receiver finds the transmission at its end and decodes the
audio it kept. Long robust transmissions get a fast-header postamble as an end marker
(the author: "for long ones just mark the end"); a robust postamble only when the last part
has one segment (until TX-18, below). Since 2026-11-27 preamble + postamble also measure the clock of a
one-segment transmission (receiver only).
**Why**: solves the short transmission that could not be joined late, a first preamble cut
by VOX / squelch, and marks the end. A frequent sync word was tested 2026-11-26: audio
dropouts do not shift time, clean blocks after a dropout are lost only rarely; its gain
would only be a faster live start when joining late, at 1-3 % always.
**Rejected**: a second preamble in the middle of a short transmission (same cost, no end
marker); a marker per block (1-3 % always).
**Cost**: 0.65 s with the fast header; a robust postamble 2.97 s.
**Changed (TX-18, 2026-12-16, the author): always the fast kind (air modems: air).** A robust
postamble was a fifth of a short message's airtime ("Привіт" on narrow-bpsk: 2.3 of 9.6 s).
Cost, measured (DESIGN E54): a message whose start was cut off (VOX, joined late) needs a
stronger signal: fsk4 on ssb from 9 dB peak SNR (was 0), narrow-bpsk 9 (3), narrow-qpsk 9 (6);
heard from its start it arrives nearly as before.
**Evidence**: live 1024QAM without the Doppler pilot, phone 12 ppm off: depth 24 0 -> 141
of 240 codewords, depth 48 12 -> 0 lost (DESIGN E20).

### C5. Header v7: flags and round (2026-11-26)
(The meaning of the postamble and the round stays; the layout of the header is C13's.)
**Decision**: the two reserved bytes became `flags` (bit 0 postamble) and `round` ("send
more" round, 0 = the transmission itself).
**Why** (round): Chase combining (D5) may only add the soft bits of IDENTICAL codewords;
block b of "send more" round 1 is another codeword than block b of round 0, and nothing
else in the header told them apart.

### C6. Rules for adding modems (2026-11-27, the author agreed)
**Decision**: PROTOCOL 16.2a: an unknown modem id in a sound header = "update the program"
(receiver done); experimental ids 200-254, redefinable while experimental; a permanent id
(< 200) is its definition forever after the freeze, an improvement is a new id; 255
reserved for an extension; frame changes after the freeze only with a new header version
that new receivers read alongside the old ones.
**Why**: old programs keep working and say why they cannot decode instead of showing
garbage; experiments do not use up the id space.
**Status (open)**: before the freeze: remove the retired ids, renumber in a fixed order.

### C7. Header v8: the air header, frequency offset 0 for the air modems (2026-11-27, E28)
(Since C13 the frame is 32 bytes, 36 times.)
**Decision**: the air modems (default band) send header, meta frame and postamble as 8
symbols of air BPSK on all air carriers, the 40 bytes 29 times (0.80 s, PROTOCOL 5.2);
their header and data are read with frequency offset 0 (after the pilot's dewarping), not
the preamble's.
**Why**: live 2026-11-27, laptop speaker -> phone at 50 cm: 2 of 23 transmissions, every
failure a header (S/N 27-44 dB in every band; the room's echo beyond 8 ms only 12 dB below
the direct sound, -26 dB with the phone touching the speaker). Simulated with that measured
response: the fast header has 18-22 of 40 bytes wrong at ANY SNR (8 ms prefix, 400-2600 Hz
where a laptop speaker radiates least), and the preamble's offset is -2 Hz off (the echo
builds up within each 50 ms tone, which `sync._tone_turn` assumes cannot happen): 66 % of
an air BPSK block's bits wrong with it, 1 % with 0.
**Rejected**: a longer prefix for the narrow fast header (it is the radio modes' header
too); fixing the preamble's offset estimate (the pilot makes it unnecessary for the air
modems; the narrow modes in a radio have no such echo).
**Cost**: +0.56 s per segment (~2 %); old v7 recordings only with an older revision's receiver.
**Evidence**: same simulation, new code: headers 2/2 for air-qpsk / 16QAM / 64QAM at 25-40
dB; air-qpsk and air-16qam (40 dB) complete.

### C8. Frequency offset from the cyclic prefixes (receiver only, 2026-12-03, RX-13, E32)
**Decision**: on the first OFDM block of a segment, if the preamble's offset (or that + the
pilots' residual) does not decode every codeword, the receiver also tries the offset from
the cyclic prefixes (`OfdmModem::cp_offset`: the second half of each prefix against the end
of its symbol; the turn over N samples is the offset alone, the channel cancels). It is
kept for the segment only when its block decodes strictly MORE codewords.
**Why**: E32 (100 simulated rooms) showed what C7 left open for the room-\* and narrow-\*
modems: the preamble's offset is biased by reverberation (no offset simulated, yet 0.64 Hz
median, 5.5 Hz at worst), beyond the room profile's own +-1 Hz; the prefixes' estimate was
0.02 Hz median, 0.11 Hz at worst for room.
**Rejected**: taking the prefixes' offset on a tie too (also "nothing decoded", when the
offset still serves the following blocks): one room more (room-bpsk 35 dB 68), but where
the echo outlasts half the prefix (narrow, 8 ms, in a room) its estimate is biased (0.2 Hz
median, 2 Hz at worst) and narrow-qpsk lost codewords in 12 rooms and a completion; with a
coherence gate of 0.7 still 6 simulations changed by +-1-2 codewords near the noise
threshold. Fixing the preamble's own estimate: its 50 ms tones cannot outlast a room's
reverberation.
**Cost**: one more demodulation + decoding of a segment's first block, only when it is not
all decoded.
**Evidence**: E32 at 20 / 35 dB complete room-bpsk 55 -> 68 / 55 -> 67, room-qpsk 56 -> 69
/ 60 -> 73 of 100; narrow-qpsk unchanged; `stream_regress` identical on all 177 live and
240 simulated transmissions.

### C9. The air header for the room modems too (TX-7, 2026-12-03, E32)
**Decision**: `room-bpsk`, `room-qpsk`, `room-16qam` (own band) send header, meta frame and
postamble in the air kind (C7), and their data is read with offset 0 (RX-13's C8 takes out
the rest). The header version is kept (A8): room recordings of TX-6 and older are no longer
read.
**Why**: E32, 100 simulated rooms: room-16qam's fast header (8 ms prefix) was not read in
73, the robust header of room-bpsk / -qpsk (4-FSK, 16 ms tones) in 24, the air header (8
air BPSK symbols, 29 soft-combined copies over 300 Hz - 20 kHz) in none.
**Rejected**: the robust header for room-16qam (24 rooms lost, 2.56 s); reading both kinds
for room (the kind read would have to replace the modem's kind in every segment position:
~8 places in the core for 9 test recordings); bumping the header version (every live
recording unreadable).
**Cost**: the robust header's reach below the data's threshold (it only helped completing a
picture over several repeats at ~0-2 dB); no real frequency offset for the room modems
(acoustic; a radio has narrow); not yet live-tested at 2-3 m, where a laptop speaker beams
the upper band; 6 room-bpsk / -qpsk live transmissions (all complete before) need `--rev`
(the 3 room-16qam ones are still read).
**Evidence**: complete of 100 rooms at 5 / 10 / 20 / 35 dB: room-bpsk 15 / 56 / 68 / 67 ->
31 / 59 / 68 / 70; room-qpsk 0 / 37 / 69 / 73 -> 0 / 45 / 72 / 76; room-16qam (fast -> air)
16 / 23 -> 21 / 33 at 20 / 35 dB (robust: 14 / 30). Noise only (no room, 10 seeds, 30 ppm):
the air header is lost below +2 dB, the robust one reads there, but room-bpsk's data needs
+4 dB either way (both 10/10 from +4); room-qpsk 0 -> 9/10 at +6 dB. The header is 0.8 s
instead of 2.56 s (robust) per segment. Simulated regression: 176 = 176 complete,
room-16qam's lost codewords fewer near the threshold, +3 at +4 / +10 dB.

### C10. The end of the input is searched too (receiver only, 2026-12-03, RX-14, E33)
**Decision**: at the end of the input (`StreamReceiver::flush`), while no transmission is
open, the band searches the audio its front end hands over last, and a preamble found there
gets its header read with the audio there is (`at_end`), instead of waiting for the longest
header kind of its blip (air, 0.8 s, for any fast blip).
**Why**: E33 (VOX at the transmitting radio): a single-segment narrow-16qam whose start the
VOX ate is found only by its postamble; in a file ending right after the transmission that
postamble sat in the front end's delayed tail, which `flush` appended but never searched,
and its 0.24 s fast header could not wait for 0.8 s of audio. Nothing at all was found,
while the batch receiver and the Python reference decoded it.
**Cost**: one search more per flush. Live listening never reaches it: the audio goes on.
**Evidence**: E33 part B narrow-16qam without a lead-in, 300 ms attack: 0 -> 2 of 2
complete, complete now up to a 0.9 s attack (1.2 s: header read, too little data left);
`stream.rs` test a_postamble_at_the_end_of_a_file_is_found fails without either half;
`stream_regress` live 171 and sim 240 identical (every corpus file has audio after its
transmissions).

### C11. The look back; a header-less preamble's frequency second (receiver only, 2026-12-17, RX-33, E55)
**Decision**: (1) when the first header the streaming receiver hears has first_block > 0,
the kept audio before it is decoded at once (batch receiver, `phonon-post` thread, a fresh
state merged packet by packet), not only by the post-processing at the end. (2) A segment
whose preamble's header did not decode starts with the frequency offset of the nearest (live:
the last) preamble whose header did; the preamble's own estimate is tried on the first block
when >= 1 Hz away and that block is not whole; the offset decoding more codewords is kept.
**Why**: E55, live ultra-bpsk: the post-processing, the only reader of that audio, is
declined above 10 % missing, i.e. always after a missed segment; a weak preamble's estimate
was 21 Hz off and turned a +3.5 dB segment into noise.
**Rejected**: (a) lowering POST_MAX_MISSING's bar for this: it runs only at the end, after the
transmission, and a new transmission cancels it; (b) the header's offset alone (simpler):
loses when the offset really moved (Doppler, drift, retuning) or the header failed for
another reason; the author chose both, the better wins.
**Cost**: the look back ~1 s of CPU on the PC per 70 s of ultra-bpsk, once per late-joined
transmission; one extra demodulation of a first block, only when the two offsets differ by
>= 1 Hz and the block failed. `finalize` waits for a look back still running.
The same sound again only within a budget (RX-54, audit a2-13): headers that each say "60 000
blocks before me" made the receiver decode the kept minute again for each (139 s for 36 s of
sound). Now all look backs together are at most twice as long as what was heard, and at most 4
minutes of them at once; beyond that only the sound since the last one. "Never twice" (simpler)
was rejected: of two overlapping transmissions joined late the second would lose its early
segments. For one transmission lost and found again the shorter look is the better one: a live
ultra recording gives 8-16 packets more.
**Evidence**: E55: first receptions 40 -> 63, 44 -> 52, 56 -> 60 of 71; `stream_regress`
live 185: 8 different, none worse; sim 240 identical; stream.rs test
the_segments_before_the_first_header_heard_are_decoded fails without (1).

### C12. Weak preambles count with their header (receiver only, 2026-12-17, RX-34, E57)
**Decision**: the preamble search reports preambles down to score 0.15 (was 0.3). One from
0.15 to 0.3 is kept only with a clear blip and a header that decodes (or one naming a newer
version); otherwise it is as if not found, in both receivers. From 0.3 up nothing changes.
**Why**: E57: after TX-19 the preamble (score 0.3) was fsk4's limit, 2 dB above its data;
the search finds accurate preambles ~4 dB lower, and the robust header reads there.
**Rejected**: (a) only a lower threshold: 87 false findings an hour on the live corpus,
each a header-less "segment start" for RX-33's rules; (b) a frequency-offset gate (real
SSB offsets are large); (c) 0.12 or lower: false findings in fsk4's own data.
**Cost**: one header read per weak finding with a clear blip (~5 / h on the corpus); a
weak preamble whose header fails is lost (as before, when it was not found at all).
**Evidence**: E57: headers 3-6 dB lower (fsk4 awgn -2 -> -6, fm 1 -> -3), fsk4 data on fm
1 -> -1; `stream_regress` live 185 and sim 240 the same; stream.rs test
a_weak_preamble_counts_only_with_its_header (fails without: every preamble there is weak).

### C13. The next format: a polar header that says more (2026-12-24)
**Decision** (the author, 2026-12-23 / 24): a segment header is 152 bits and a CRC-24 in a polar code of 256 bits (PROTOCOL 5.1), read by a list decoder. It says
the codec and the objects' lengths too, so the packets need not (D8). Versions are counted anew from 1. 0.7.0 reads nothing of 0.6.0 and older, nor they of it.
**Why**: at this length a Reed-Solomon code with hard decisions wastes 1.6-5 dB, and the header was what decided whether a radio's weak transmission was heard. It is also
a fifth shorter: robust 2.56 -> 2.05 s. Whole transmissions of 40 kB take 5-19 % less time (with D8, B30, B33).
**Price**: every old recording needs an old build. Fields are packed bits, no spare ones: a new meaning is a free value or a new version. A depth is one of 16 values, WebP tiles
are filled up to equal lengths.
**Rejected**: 200 bits on air (1.60 s: weaker than the old header in FM fading); a CRC of 16 bits (a list decoder tries many words: false "update the program" alarms, one CRC-24 false header in ~50 000 hours).
**Evidence**: `python/tests/test_spec.py` builds the header from the text; notes format-candidates.

### C14. A header of its own for the ultrasonic OFDM (2026-12-26)
**Decision**: every ultra-* and ultra-room-* OFDM modem sends its header as 3 symbols of ultra-room-bpsk, 0.62 s (PROTOCOL 5.2).
**Why**: run 58, live: 5 of 6 bursts of ultra-room-16qam and ultra-64qam were not heard at all. Their fast header has a prefix of 8 ms and died in the room's echo; with
the header supplied by hand 24 of 26 blocks decoded. The new one: 7-8 of 8 in echoes of 0.4-0.6 s (fast 0; robust, 2 s long: 8, 8, 1), in noise from -3 dB, under every modem's data.
**Price**: the BPSK modems' header was heard from -8 dB, the data after it need -1.

### C15. A block timed by an echo (receiver only, 2026-12-25)
**Decision**: a block that lost codewords is tried where its cyclic prefixes say its symbols begin (`OfdmModem::cp_late`).
**Why**: the start is taken from the preamble's strongest arrival, and in a room that can be an echo (run 55: 26 and 32 ms late, 0 of 144 and 110 of 176 codewords, 25-40 dB over the
quiet). The pilots, 6 carriers apart, see timing only modulo 26.7 ms and called such a window exact. The same recordings now give 120 of 144 and 176 of 176.
**Price**: one more try of a failed block. **Evidence**: `stream::tests::a_burst_timed_by_an_echo_past_what_the_pilots_see`; `margin quick` unchanged.
**Since RX-62 (2026-12-27) from the window's own backoff on** (2 ms in air, 3 in room and wide-room, 4 in the rest: less is not late), not from a third of what the pilots can see (13.3 ms with 1 pilot in 4, 8.9 with 1 in 6). That limit mistook seeing for mending: the pilots turn a late
window's phases back, but it still takes in the next symbol. Run 65, a phone in the middle of a room, 25 dB over the noise, the strongest arrival 10 ms after the first: wide-room-16qam 0 of 1056
codewords, wide-room-qpsk (the lower limit) whole; now 960 of 960. From 1 ms on, tried first, a clean block lost a codeword to the move. 90 pairs of recording and link (runs 54-64): 43172 -> 43402 codewords, none with fewer. **Evidence**: `stream::tests::a_burst_timed_by_an_echo_the_pilots_do_see` (two rooms, 32 and 9 of 96 before).

### C16. The blocks' timing is a clock only where the pilots agree (receiver only, 2026-12-28, RX-69)
**Decision**: a clock error estimated from the line through the timing of the blocks before is used only if the pilots' SNR is higher with it than without it (`SegmentDecoder::clock_that_helps`, by the plain average, as the clock search).
**Why**: in a room a block's timing moves by several samples. From two blocks of 1 s that is 50-200 ppm that are not there; run 66 (the clocks 9 ppm apart), room-move-qpsk's third block: +125 ppm taken, -4.1 dB shown, 8.8 without. The link chooses its speed by that number.
**Price**: two quick demodulations for a block that has such an estimate; the time of run 66's recordings is the same (74 s for 76).
**Rejected**: the estimate weighed against the clocks devices have (50 ppm) and the timing's scatter (3, 6, 12 samples): on a phone somebody walks past, some blocks still lost 10-18 dB to it.
**Evidence**: `segment::tests::the_blocks_timing_is_a_clock_only_where_the_pilots_agree` (a false and a real clock of 126 ppm); VERSIONS, RX-69.

## D. Error protection

### D1. LDPC (rate 1/2, 2/3, 7/8) with soft decisions, the only packet FEC
**Decision**: LDPC with soft decisions, the only packet FEC (RS removed 2026-12-10, below); all codes are 2040 bits so
blocks and interleaving are FEC-independent. The codes are 3GPP 5G NR's, rate-matched to
2040 bits (2026-12-10, below; the first, regular codes are received only until the freeze). Defaults: fsk4 1/2 since TX-19 (7/8 until then, "already at 0 dB"; E56: on
fading and HF that left it no better than narrow-bpsk at 1.6x the airtime, with 1/2 it needs
5-9 dB less than narrow-bpsk), BPSK /
QPSK 1/2 (QPSK + 1/2 is 4 dB more robust than BPSK + 7/8 at the same airtime), 16QAM and
denser 2/3.
**Why**: 2-3 dB over hard RS at the same rate.
**Cost**: LDPC decoding CPU (dense modes on a phone).
**Evidence**: M-H, hardware runs 6-7.
**RS (2026-12-10)**: E38 measured RS with erasures against LDPC at equal rate on burst
channels: LDPC never worse (2-6 dB ahead on ideal, fm_fading, hf_disturbed; equal or
better on fm_mobile's dropouts). Decided to remove RS before the freeze.
**RS removed (2026-12-10, RX-21)**: packet RS is gone from the transmitter, the receiver,
the apps' choice ("Reed-Solomon (old)"), phonon-py, measure.py / sweep.py (configs are now
`FEC/DEPTH[+REPAIR]`, e.g. `ldpc12/4+20`) and the per-byte erasures it alone used
(`use_erasures`). On air: fec_id 0 is retired (FEC_IDS keeps `None` there, append only,
as MODEM_IDS) and header byte 3 (fec_param, the RS parity) is reserved = 0; a header with
fec_id 0 or byte 3 != 0 is refused. The layout and VERSION 8 stay: every LDPC header
already had 0 there, so all recordings read as before (the corpus had no RS transmission:
regress identical); the byte goes with the header tidy before the freeze (ROADMAP 6), with
one version bump for all. The shortened RS of the headers and analog meta frames stays
(E9: a soft header code was not worth it). Lost: the one end-to-end "FEC matches theory"
test (RS codeword failure is binomial; LDPC has no closed form); the raw BER against
theory stays (fsk4, OFDM). Vectors: `rs_codeword` dropped, `interleaved_block` now of 4
LDPC 7/8 codewords.

**5G NR codes (2026-12-10, DESIGN E39, the author's yes the same day)**: our regular codes
(column weight 3) sat 1.0-1.6 dB (AWGN) / 2.0-2.4 dB (Rayleigh) from the BPSK capacity at
FER 1e-2, and exact BP gained them only 0.02-0.07 dB: the loss was the code. Measured
(`core/fec-lab`) against Wi-Fi 802.11n 1944, 5G NR rate-matched to our K and 2040 bits,
CCSDS AR4JA K 1024, all with the same decoders and channels: 5G NR the best at every rate.
Taken: fec ids 4-6 (`ldpc_nr.rs`: BG2 Z 104 for 1/2, BG2 Z 144 for 2/3, BG1 Z 88 for 7/8;
PROTOCOL 7.2), the same packets, blocks, interleaving and header. The tables are the
standard's numbers, not typed by hand: generated from ldpc-toolbox (MIT OR Apache-2.0) and
checked against syndrome (MIT), both used only by the measuring tool, not by the core or
the apps (the author 2026-12-10: a ready, time-tested solution unless ours is better).
Gain over the regular codes with the core's own decoder (`fec-lab core`, Es/N0 at FER 1e-2):
1/2 +0.38 dB AWGN / +0.44 Rayleigh (factor 0.75: 5G NR's punctured, irregular graph
prefers it, `fec-lab factors`), 2/3 +0.31 / +0.38, 7/8 +0.19 / +0.09. With exact BP the 5G
codes gain 0.4-0.7 dB at 1/2 and 2/3 (stage B: BP for the codewords min-sum fails;
stage C: a retry after Stop on weak phones; each its own design). Cost: decoding at the
threshold 1.8-2.7x the time per codeword (more edges, more iterations; on hopeless
codewords ~1.15-1.3x, the edges); the phone's speed to be measured. Kept: the regular codes
as ids 1-3 for reception (the live corpus stays decodable for `stream_regress`), names
`ldpc-reg` etc. (the names stay internal; "ldpc", "ldpc23", "ldpc12" now mean the 5G NR
codes, so the apps' and tools' choices are unchanged). Rejected: longer codes (5G NR 8160,
DVB-S2 short 16200; 0.1-0.8 dB more, below the agreed > 1 dB for several packets per
codeword: ROADMAP 4, postponed); our own irregular construction (5G NR is that, tuned);
AR4JA (no better with min-sum); Wi-Fi (0.2-0.45, below 5G NR). Revisit: the live A/B
through the radios; the header / preamble margin over data (E9) with the stronger code.

**Decoder: layered normalized min-sum, factor 0.8** (2026-12-02, stability B1b, receiver
only), replaced the reference's flooding min-sum (0.75). BPSK + AWGN, 2000 codewords per
point: FER lower at every point (e.g. 7/8 at Eb/N0 3.5 dB 0.337 -> 0.287, 1/2 at 1.5 dB
0.180 -> 0.118), 1.6-1.9x fewer iterations for the decoded ones. Factor 0.75 vs 0.8 vs 0.85
vs 0.9 layered: 0.8 best overall. Streaming regress (core): sim 240 cases 158 -> 160
complete, none worse, lost codewords 61366 -> 59321; live 106 transmissions: complete 47 =
47, lost 14851 -> 14705, one transmission (live_20261130_191037 #1, air-1024qam-lo64)
complete in both but 6 -> 17 codewords lost before the fountain (0.75 layered: 7). Cost:
one iteration costs 6-33 % more time than a flooding one (the next check waits for the
totals the previous one wrote); the hopeless codewords still run 50 iterations. Revisit:
factor 0.75 against new live dense-QAM recordings.

**No early stop for hopeless codewords** (2026-12-02, stability B1a, measured): they are
94 % of the LDPC work (32 % of the receiver on the live recordings, 60 % on the weak
simulated channels), but nothing measured separates them safely from codewords that still
decode. On the layered decoder late decoders keep 15-18 % of their checks unsatisfied for
the first 10 iterations, like hopeless ones; before decoding, even without the erased bits,
a codeword that decoded had 47 % (noise: 50 %): a rate 2/3 check covers 9 bits, so at a raw
bit error rate of 10 % it fails with (1 - 0.8^9) / 2 = 43 %. With a x1.25 margin no rule
saves more than ~2 % of the rate 2/3 work; a cap on the iterations loses decodable
codewords (30 iterations: 0.7 % of them live). The same LLRs are not decoded twice in
practice (live: 4 blocks of ~14 600). Revisit if: a learned or trend-based predictor; the
measuring code is in git history (commits 1e1c9cd, b4a55e5).

**Side by side in f32** (2026-12-02, stability B2, receiver only): the layered decoder is
limited by memory latency (each check waits for the totals the previous one wrote), not by
arithmetic: f32 alone was only 1.06x faster. The codewords of a block share H, so 8 of them
now walk the same edges together, one SIMD lane each (`[f32; 8]` arrays, no unsafe), and a
lane takes the next codeword as soon as its own is done. One core, BPSK + AWGN, 12 points x
512 codewords (`examples/ldpc_bench.rs`): 5.36 -> 0.84 s (6.4x; hopeless rate 1/2 codewords
385 -> 2839 per s), every codeword's result and iterations equal to the f64 decoder. Lanes
never mix: 8 lanes == 1 lane bit for bit (test). Streaming regress: live 105 transmissions
all the same; sim 238 of 240 the same, complete 160 = 160, two cases differ by one codeword
(air-1024qam snr-2: 669 -> 670 lost, fails in both; air-64qam snr+4 bursts: 247 -> 246,
complete in both): f32 rounding, reproducible; accepted by the author. Rejected: f64 lanes
(half the lanes per register for no measured gain), `std::simd` (nightly only).

**The short M-FSK block's code, short192** (2026-12-18, the author; PROTOCOL 7.2; ROADMAP
"Short texts" (b)): 5G NR BG2, K 192, 576 bits sent (rate 1/3), Z 32, from the standard's
tables like the packet codes (`fec-lab gen-table`; `fec-lab check`: H = ldpc-toolbox's,
197 / 197 circulants = syndrome's, 0 unsatisfied checks). **Why**: one codeword holds a
short text (21 bytes after a 1-byte record header and a CRC-16), at rate 1/3 the short
block beats today's 2040-bit block by 1-3 dB in a third of the time; K 192 keeps K 128's
thresholds at 0.5 dB resolution (DESIGN E62, E63). **Rejected**: rate 1/2 (1-3 dB lost on
fading channels: a short block is covered by a fade more easily); K 128 (13 bytes) and
K 256 (~1 dB lost on fm / HF at SF 6); two short codes (postponed: a third pattern set or
a decode per code for 1-3 s on texts up to 13 bytes). Not a packet code: no FEC id, no
redundancy versions; the core's code accepts any rate-matched length (`NrCode.n_tx`).

### D2. Fountain code (random linear) on top
**Decision**: a random linear fountain code per object; its coefficients are bytes, GF(256), up to 2048 symbols and bits, GF(2), above.
**Why**: a one-way link always loses some packets; any K (+ a few) packets rebuild an
object, from any transmission (RxMemory, "send more", beacons).
**Rejected**: LT codes (30-50 % overhead at our K), RaptorQ (complex, patents history).
**Cost**: O(K^3) decoding: objects limited to 2048 symbols (files are cut into objects).
**Evidence** (pitfall): a linear PRNG (xorshift) for the coefficients made the system
rank-deficient.
**Bytes in place of bits (TX-30, 2026-12-27, the author)**: with bits as many packets as are missing are enough in 29 % of the
cases, one more in 58; with bytes in 99.6 and 99.998. Whole one-way transmissions with the usual 10 % of repair packets
(`fountain_bench`, 4000 each), bits -> bytes: 5 packets with 5 % lost 87.6 -> 95.9 %, 20 packets 70.2 -> 90.7, 40 packets
72.5 -> 93.5, 170 packets with 8 % lost 63.0 -> 77.8. In the link little: 0-2.4 % of an object's time, for whole blocks go out.
**Cost**: adding / solving on the PC, symbols of 120 B: K 1000 with a tenth lost 5 / 3 ms (bits 1 / 0.4), K 2048 with a tenth
24 / 13 ms, with no source symbol at all 0.69 / 0.12 s and 2.9 MB (bits 0.015 / 0.008 s, 1.1 MB); the dearest packet 2.2 ms; a repair
packet made in 0.1 ms. The phone is not measured. Header version 2, packet v5, LINK-2.0: 0.7.0 would have built wrong files of
these packets without a word, now it drops them by their CRC and says "update".
**Rejected**: bytes for any K (64 MB of rows and seconds at 8192, where hundreds of repair packets go out anyway); several blocks
an object (Mercury's RaptorQ, 16 blocks: 5-17 % more frames); one spare packet in the link in place of a tenth (a weak channel
loses blocks: 4 kB 114 -> 123 s, while a steady one gains 0-7 %).

### D3. Interleaving depth by modem
**Decision**: by profile (`Profile::default_depth`): narrow 8 codewords (since TX-12,
2026-12-12), room / ultra / FSK 4; the air profile enough for >= 8 OFDM symbols (otherwise
half of air's carriers never see a pilot inside a block: 99 % loss).
**Cost**: a block of air-16qam is 1.1 s: a 0.3 s dropout destroys it (quick test
2026-11-26).
**Evidence** (E17 / E19, 2026-11-27): a deeper block alone made it worse (the dropout went
to the LDPC as errors); with E19's per-symbol weights depth 72 (3.2 s) cuts the loss for
0.3 s x 0.2/s from 21 to 9 %, but a 1 s dropout then costs more (11 -> 25 %), the airtime
grows (+20 %) and the first picture comes later. Kept as it is; the fountain repair and
"Send more" cover the rest.
**Narrow 4 -> 8 (2026-12-12, TX-12)**: E42's comparison with EasyPal showed ssb -> hf_moderate
costing narrow-qpsk 8 dB against EasyPal's 4. A narrow-qpsk block of 4 is ~3 s: a ~1 s fade
damages a third of every codeword's bits and the whole block is lost, more than 10 % repair
covers. `sweep.py` (out/hfdepth, 3432 bytes, 30 ppm, peak SNR, 10 trials, every picture from,
depth 4 -> 8): hf_moderate qpsk 16 -> 12 (and 4 lost 1 of 10 at 20 dB), 16qam 26 -> 22 (4: 8/10
at 30), bpsk 10 -> 10 (cleaner); fm_fading the same thresholds, the high-SNR losses gone. The
long-dropout cost found above did not come back: fm_mobile (0.5/s x 300 ms) qpsk 60-100 % ->
100 % from 14 dB, bpsk 90-100 % -> 100 % from 10 dB, 16qam 10 % -> 60 % at 26-30 dB (E19's
weights mark the dropout). Depth 16 or repair 30 % reach the same 12 dB on hf_moderate at +27 %
or +20 % airtime; 8 costs +9-11 %. ssb unchanged. Cost: airtime +9-11 %, the first part of a
picture ~3 s later (qpsk). The apps' setting is named after the trade-off ("Block length
(against fading)").
**Short content (TX-18, 2026-12-16, the author)**: a block is filled with repair packets, so a
message of one packet went out 4 times (fsk4) or 8 times (narrow). Now `fit_depth`: on fsk4 and
narrow the block is only as deep as its packets need, at least 2 packets and 8 OFDM symbols.
"Привіт": fsk4 22.9 -> 12.4 s, narrow-bpsk 18.5 -> 7.2, narrow-qpsk 12.5 -> 5.7 (with the
fast postamble, C4). Cost: fewer copies in a fade (DESIGN E54); a message that did not arrive is
sent again. A block length chosen by hand stays; room / ultra / air unchanged.
**room-256 / 1024 / 4096qam 4 -> 8 (TX-28, 2026-12-23, the author)**: 4 codewords are 3-4 of their
symbols, no longer than the pilots' period; in an echo of 13 ms nothing was received at any SNR, with 8
everything is (DESIGN E85). The thresholds (10 % of codewords lost) are 1.1 / 1.5 / 3.7 dB lower in noise
and 0.8 / 2.2 / 8.3 dB with a short echo; the airtime of 100 kB is 94.0 -> 83.4 / 71.9 -> 72.3 /
71.9 -> 59.9 s. **Cost**: a short text 0.25-0.4 s longer; with dropouts of 0.3 s, 0.2 a second, the first
pass brings enough packets in 28 of 75 trials instead of 35. **room-64qam stays at 4**: 8 would give
~0.5 dB and 9 % less airtime, but 14 -> 8 of 25 with the same dropouts, and at 4 it works in the echo.
**Rejected**: 8 for the whole room profile (the same reason).
**One codeword for one packet on FSK (TX-21, 2026-12-18, the author: "variant 2")**: the second
packet of a short text came from rounding 10 % of 1 packet up to a whole one. On fsk4 and
fsk16 / 64 / 256 a one-packet content (with no repair fraction chosen by the user) now goes
out without it (`tx::one_codeword`): a 10 B text fsk4 12.4 -> 8.3 s, fsk16 9.2 -> 4.9, fsk64
24.2 -> 12.4, fsk256 73.0 -> 36.8. Evidence (DESIGN E62, 212 trials a system, same noise):
cost 0 dB on fsk4 / 64 / 256 on the ideal, acoustic and fm channels, fsk16 +0.8 / 0 / +0.7 dB
(the author took fsk16 too: speed is what it is for; the edge goes to fsk64). Kept for the
OFDM modems (narrow +0.8, room +1.1, ultra +1.0 dB on the ideal channel). Cost: no second
copy against a dropout in the middle (not modelled); "Send more" or a repeat covers it, and
a repair fraction set by hand keeps the old behaviour.

### D4. Repair 10 %, 20 % for air and ultra (E1)
**Decision**: fountain repair symbols 10 % of K, 20 % for air and ultra.
**Why**: an air block of 1.1 s holds up to 24 codewords; one notification sound or hand
movement costs a whole block; 10 % left no margin for a second one (run 12).
**Rejected**: 8 % for 1024QAM (E13: run-12 lesson).

### D5. Chase combining of repeats (receiver, 2026-11-26)
**Decision**: a codeword that failed is kept as soft bits (LLRs) by (image, round,
settings, block, codeword); when the identical codeword fails again (beacon, "send
again"), the sum is decoded: noise adds up incoherently, the signal coherently: two
receptions ~ one at +3 dB. From LTE / 5G HARQ.
**Why**: a beacon at the edge of range lost the same weak codewords every round.
**Cost**: memory: 2040 int8 + one scale = ~2 kB per failed codeword, 16 MB for all pictures
(~8000 codewords; the oldest picture's go first); no airtime, no format change (the
header's `round` field, C5, was already there).
**Built (2026-12-12, RX-23, `core/phonon-core/src/chase.rs`)**, with three rules the
measurements gave:
- *Weighted by the block's SNR*, divided by the power it was received with (since RX-55, B26: the
  soft bits are scaled to the block's median |H|^2, so a louder copy counted by its volume too).
  Without the SNR a repeat 6 dB weaker made two copies 1.3 dB WORSE than one (loss_budget
  chase, narrow-qpsk); weighted by the demodulator's SNR estimate +0.67 dB (the true SNR: +0.75).
- *Only earlier transmissions are added.* The second pass, the retries and the stream
  receiver's post-processing read the same audio (the same noise) again; a transmission's
  soft bits are used from the next transmission of the picture on (RxMemory).
- *int8 storage* costs <= 0.04 dB (loss_budget, 2 and 3 copies, bpsk / qpsk / 16qam).
Rejected: float storage (8 kB per codeword for no measurable gain).
**Evidence**: loss_budget chase (AWGN, equal copies, gain at the picture threshold for 2 /
3 transmissions): bpsk +2.54 / +3.92 dB, qpsk +2.81 / +4.29, 16qam +2.76 / +4.29; taking
only the codewords decoded in some copy (the receiver before): +0.2..0.35. The real
receiver (narrow-qpsk, 3432 B, 30 ppm, peak SNR, 10 trials, 2 dB steps; every picture
from): ssb 1 tx 8 dB, 2 tx without / with chase 8 / 4, 3 tx 6 / 4; hf_moderate 12, 12 / 10
(9/10 at 8), 10 / 8; fm_fading 10, 10 / 8 (9/10 at 6), 10 / 6. Live corpus: 6 phone
recordings with repeats decoded more packets (one repeat 0 -> 7), none fewer.
**Open**: the second pass does not combine yet (the first pass does).
**IR-HARQ (2026-12-12, in progress)**: a repeat sends another redundancy version (RV) of
the 5G NR circular buffer (38.212 5.4.2.1): new parity instead of the same bits, so the
receiver ends with a lower-rate code, not only more energy. Measured with `fec-lab harq`
(the whole base graph, BPSK, codeword FER 1e-2, gain per transmission over one):
2 transmissions chase (0+0) / IR (0+2): rate 1/2 AWGN +3.0 / +3.8, Rayleigh +4.1 / +5.1;
2/3 AWGN +3.0 / +4.3, Rayleigh +4.7 / +6.4; 7/8 AWGN +3.0 / +5.7, Rayleigh +6.5 / +10.5;
3 transmissions (0+2+3) keep the same margin over chase, a 4th (RV1) ~1.3 dB more. A
listener who hears only a repeat: RV2 or RV1 alone never decodes (mostly parity); RV3
alone costs 0.4 / 1.3 / 1.35 dB (AWGN; Rayleigh 0.5 / 2.6 / fails on 7/8). So which RV
a repeat carries is transmitter policy with a trap: Send stays RV0, an IR repeat is an
explicit action (stage 2, to be decided with the apps' design). Stage 1 part A (no format
change): the core keeps the whole base graphs (`ldpc_nr.rs`; RV0's code is their first
blocks, bit-exact: tx_check 332 / 332 identical, live regress 171 / 171) and has
`ldpc::FullCode` (RV encoding, the whole graph's decoder); `fec-lab check`: the whole H =
ldpc-toolbox's, every circulant = syndrome's, the RV positions = fec-lab's model.
Part B (2026-12-12, RX-24; on air): the header's byte 3 is `rv` (PROTOCOL 5.1, 7.2: 0..3,
0 with the regular codes; an older receiver refuses rv != 0 as garbage, so it loses such a
repeat but never misreads it). The transmitter sends rv 0 unless asked (`TxParams.rv`,
the API's `BuildOptions.rv`, Python `transmit_objects(rv=)`; no app UI: stage 2); rv 0
is the base code's encoder, the audio unchanged. The receiver: rv 0 with nothing kept
decodes exactly as before; another rv, or a sum with kept soft bits, goes on the circular
buffer and is decoded by the whole graph **trimmed** to the checks the received versions
reach (`FullCode::code_for`: an extension check whose own column was not sent passes
exactly 0 to its other bits, so dropping it changes nothing; the whole graph costs
2.5-4.4 x per iteration, the trimmed rv0 graph = RV0's code). The chase store keeps one
2 kB slot per (codeword, rv) received, the same rv's copies summed in it (rv0 only: the
memory of RX-23); the key has no rv, so all versions of a codeword meet. Rejected: a whole
buffer per kept codeword (5-7 kB: 3.5 x fewer codewords in the same 16 MB for nothing on
an rv0-only receiver). Checks: vectors `ldpc_*_rv1..3` and the header with rv 2;
`test_spec.py` rebuilds every rv's rate matching from the text on the whole graph;
receiver test: at the highest SNR where rv 0 + rv 0 loses the picture, rv 0 + rv 2
decodes it; rv 3 alone (clean) decodes, rv 2 alone gives nothing.
Measured in the real receiver (narrow-qpsk, 3432 B, 30 ppm, peak SNR, 1 dB steps, 20
trials; two transmissions, every picture from): ssb chase (0+0) 4 dB, 0+2 3 (19/20),
0+3 4; hf_moderate 8 (19/20), 7, 7-8 (6 dB: 6 / 16 / 13 of 20); fm_fading 6 (18/20),
5, 6. One reception (2 dB steps, 10 trials): rv 3 alone = rv 0 alone (ssb 8, hf_moderate
12, fm_fading 10 dB), rv 2 alone never. So a first IR repeat sends rv 2 (~1 dB over
chase); rv 3 gains little after rv 0 (half of it is the message rv 0 carried) and is
the late listener's version.

### D6. Beacon rounds alternate repeats and new symbols (2026-11-26)
**Decision**: round sequence 0, 1, 0, 2, 0, 3, ...: the transmission itself (a late joiner
gets the layout and the robust preview; identical to the previous full round for D5), then
a "send more" round with new repair symbols.
**Why**: every packet of a "send more" round is useful to a receiver that kept the earlier
ones; an identical repeat is useful only where it fills a hole.
**Status (open)**: the author liked it; beacons to be discussed further.

### D7. Kept packets in sets; complete only when the image_id fits (receiver, 2026-12-23, RX-52)
**Decision**: the packets kept under one image_id are never assumed to belong together
(`core/phonon-core/src/whole.rs`):
- *Sets.* Packets of an object with the same codec, object length and symbol size form a set. A
  packet joins its own set and never deletes or changes another; at most 4 sets per object
  (the three LDPC rates and M-FSK's own size), then the one with the fewest packets goes.
- *Complete* = every object of the header's layout solved and CRC-32 of the objects joined
  & 0xFFFF = image_id. PROTOCOL 8 makes the value normative for it (the author, 2026-12-23).
- *Joined.* Sets of one object cut differently are the same bytes: the source symbols of one
  fill the holes of another, believed only if the image_id then fits.
- *Not fitting*: this transmission's packets alone, so a clean repeat always completes whatever
  was kept; at the end of a transmission also without each heard segment in turn (8 at most).
  Still not: `damaged`, "Damaged, send it again" on the screen; nothing is given out as received.
- The displays count the set this transmission feeds most; when another takes its place its row
  starts again with that set's packets (the "memory" event for one object).
- A file, or the last object of a picture, is announced only after the check.

**Why**: the first packet of a repeat with another FEC deleted everything kept, in the most
common case of all: the first try failed, the sender takes a stronger code. A file sent again
in another cut could be "complete" with the old cut's objects, wrong bytes and every later
repeat skipped; one packet of a stranger with the same 16 bits deleted a picture or spoiled it
unseen (audit 2026-12). Each fixed alone made another worse, hence one rule.
**Evidence**: live corpus: codewords equal, in 8 transmissions 7-295 more packets kept (an
air-1024qam-lo64 picture complete one transmission earlier); sensitivity equal to the codeword
(VERSIONS RX-52); tests in `whole.rs`, `stream.rs`, `receiver.rs` of the api.
**Cost**: the memory of up to 4 sets instead of one. Time: one CRC over a finished picture; more
only after a failed check, and again only with 5 % more packets.
**Limits**: 16 bits: wrong bytes pass once in 65 536 comparisons (at most 64 in one search). One
who knows the number can still build a whole false picture: only a longer number (a format
change) or a signature (E4) helps.
**Rejected**: refusing packets that differ from the first one (a stranger's first packet then
blocks the picture); a new transmission clearing the old one (loses what D2 and D5 are for);
keeping every version of a packet (a solver over all choices; the newest other one is
enough with "this transmission alone").

### D8. Packets without what the header says (2026-12-24)
**Decision**: an OFDM or fsk4 packet carries its object, its number, the data and the CRC-32: 7 bytes besides the data, not 14. Codec, image_id and the object's length come from
the segment header; the CRC still runs over the whole old packet, so it vouches for them too.
**Why**: 3-6 % of every packet said the same thing again. **Price**: a packet without a header is worth nothing (it was so before: no header, no modem). M-FSK and slow OFDM blocks have no
header and keep whole packets.

## E. Content

### E1. WebP, whole / tiles / hybrid preview
**Decision**: pictures as WebP, sent whole, as tiles, or as a robust preview first
(hybrid).
**Why**: smallest widely available lossy codec on Android and PC; a WebP prefix decodes
top-down (partial pictures). Tiles: a lost tile is a hole (+15-60 % bytes); hybrid: a
robust preview first.
**Revisit if**: AVIF / JPEG XL (~30 % smaller, needs NDK): deferred by the author. Strips
(1 x N tiles, top-down) agreed as a new mode (ROADMAP 13b).

### E2. Files, text, voice as wrapped objects
**Decision**: one mechanism for everything (CRC, name, flags, compression when smaller);
voice = Opus 6 kbit/s (built into Android).
**Revisit if**: Codec2 for voice: possible later without a format change.

### E3. Encryption: passphrase only (author's decision)
**Decision**: Argon2id + XChaCha20-Poly1305 via libsodium; the whole wrapped file sealed
before it is cut into objects (FEC, fountain, RxMemory unchanged; name, type and size
hidden). Off by default; illegal on amateur bands.
**Rejected**: public-key encryption ("military radio level, not needed"), size padding.

**Same bytes on a rebuild** (2026-12-02, stability C6a, transmitter policy): sealing takes a
fresh salt and nonce (signing: the time), so every build used to give other bytes and
another image_id: a receiver could not complete a copy it got partly from the build before.
The apps keep the sealed (and / or signed) bytes while the content, the passphrase (kept as
a BLAKE2b digest, never itself) and the signer stay the same; FEC, depth, repair or "Send
more" do not change them. A modem with another symbol size cuts them into other objects:
another image_id (unavoidable). Cost: a re-sent sealed picture repeats its salt and nonce,
which is safe (same key, same plaintext, same ciphertext: nothing new is revealed).

**Receiver caps** (2026-12-02, stability C6b, normative): a receiver accepted any cost up to
ops 16 and 2^28 bytes (256 MiB) from the sealed blob: a hostile transmission could make a
phone allocate 256 MiB (out of memory kills the app) and run Argon2 for seconds on every
try. Now ops 1..8, mem_log2 13..26: the transmitter's own cost (3, 2^26 = 64 MiB) with room
for more passes, no more memory. Rejected: a lower memory cap (64 MiB is libsodium's
"interactive" level; less weakens every passphrase against offline guessing).

### E4. Signatures with a callsign (Ed25519)
**Decision**: Ed25519 signatures with a callsign; the content stays readable; trust list per
receiver. v2 (2026-11-26): the signing time is inside the signature.
**Why**: legal on amateur bands. The time: a replayed message (recorded and sent again
later) shows its real age instead of looking new.
**Cost**: +4 bytes (v2).

### E5. Greyscale; no dithering (2026-11-26)
**Decision**: grey = a grey WebP (11-30 % fewer bytes; the analog modem drops chroma:
~25-30 % shorter).
**Rejected**: dithering / 1-bit pictures (no saving over grey; only a display matter for a
1-bit screen).
**Revisit if**: done for documents (text, maps, schemes) as E12, 2026-12-16: there 1 bit IS
smaller than grey. For photographs this decision stands.

### E6. Codec registry and a compression-method byte, before the freeze (2026-11-29)
**Decision**: two places carry the codec:
1. the packet's codec byte (it was already on air: 1 WebP, 2 file) becomes a REGISTRY
   (PROTOCOL 8.1): 3-254 reserved for later content codecs (JPEG XL, AVIF, neural image
   codecs), 0 / 255 never used. Normative receiver rule: decode only known ids; a packet
   with another id is dropped, never handed to the WebP decoder, and the transmission
   reported as "content in a newer format (codec N): update Phonon". Before this the apps
   chose picture or file by the header's layout alone, so a JPEG XL picture would have gone
   to the WebP decoder;
2. the wrapped file v2 (PROTOCOL 11.1): a method byte (0 stored, 1 zlib, 2-255 reserved:
   LZMA, Zstandard, Brotli, a dictionary for short messages, neural) instead of the zlib
   flag; an unknown method: "update". The picture flag means "a picture in a format the
   receiver knows by its signature" (not "WebP"), so a JPEG XL inside a signed or sealed
   file needs no new version.
**Why**: later codecs must arrive as new numbers, and an older receiver must say "update"
instead of showing garbage. The author: neural compression will come too.
**Rejected**: the codec in the segment header (every packet already carries it, and a
packet is what a receiver keeps); keeping the received objects of an unknown codec (an old
app could not save them in a useful form; the saved audio already lets a newer version open
the transmission); a method field of 3 bits inside the flags (no room for the methods to
come).
**Cost**: +1 byte per file. Version 1 files are still read. Which methods get numbers waits
for the measurements (ROADMAP 19).

### E7. No size limit by modem speed; a long-airtime warning (2026-12-02, stability plan E1)
**Decision**: only the protocol's limits refuse: the content a receiver opens
(MAX_FILE_BYTES, 100 MB) and 255 objects of 2048 symbols on air (59 MB with BPSK / QPSK
packets, 81 MB with 16QAM and denser, 109 MB fsk4), with a message that says how much this
modem carries. The apps warn under the modem list when the chosen modem needs longer than a
setting (10 min by default, 5-120 min or never; Settings -> Modes). Pictures were never
limited this way (tiles, MAX_K). Not on air: no protocol change.
**Why**: the transmitter streams now (TxStream, H3), so the length of a transmission costs no
memory. The author: "no more airtime limits". Before (the author, 2026-11-25): files, text
and voice were limited by the modem's speed (air-qpsk and faster warned above 1 MB and
refused above 10 MB, slower modems warned above 100 kB and refused above 1 MB) because the
transmitter built the whole signal in memory as f64.
**Rejected**: a per-modem limit in the table (it encoded a memory problem that is gone); the
warning in the core's text (a UI choice, so it lives in the UI with its setting).
**Cost**: a receiver of a big file holds it while it arrives (fountain decoders: about 1 kB
per symbol with K = 2048, ~250 MB for the largest file; the protocol allowed a sender that
much before too).
**The block counter (TX-28, 2026-12-23, audit a3-4)**: 16 bits, so a transmission has at most 65535
blocks; more is refused with words, in the airtime list and at the build. Before, the count wrapped
silently: who heard the start got the file, who joined later refused every header. The 59 / 81 MB above
need a depth of 8 or more; the smallest file refused: 3.7 MB (LDPC 1/2, depth 1, 100 % repair,
1.9-2.7 h on air), 37 MB with LDPC 2/3 at depth 4 and 10 %. **Rejected**: a deeper block chosen by itself when the
count overflows (the block length was the user's own choice). A wider counter: the next format.
**A file's cut (TX-28, a3-R1)**: for the FEC chosen, as sealed files always were. A plain file kept the
cut of the modem's default FEC: LDPC 1/2 on 16QAM and denser gave objects of up to 2828 symbols.
Receivers go on taking a file's object up to 8192 symbols (the author, 2026-12-23): refusing over 2048 would
protect nothing (a picture may have 8192) and would lose files v0.6.0 sends.

### E8. AV1 pictures decoded by dav1d with Phonon's keep-partial patch (2026-12-14)
**Decision** (the author): AV1 pictures (stage 1 of the new picture codecs; codec 3 comes
with its own record) are decoded in the core by dav1d 1.5.1 (VideoLAN, C, BSD-2), built
without assembly and 8-bit only by `core/third_party/dav1d/build.py` and called through a
thin C layer (`phonon_dav1d.c`, `av1.rs`), one thread, `frame_size_limit` = the size the
header promises. dav1d is **patched** (`keep-partial.patch`, 15 lines): a frame whose
decoding fails is still output with the rows decoded before the error. The rows below the
damage are never taken from the decoder's word: two decodes with different fillers, the
rows that agree cut to their superblock row and 8 more (loop filters; E9, DESIGN E49).
**Why**: Android (minSdk 24) has no AV1 decoder, so the core carries one. dav1d noticed
damage in 10-45 % of random holes (1-3 lost packets of 50, photos at 12 kB, one thread) and
then dropped the whole frame; with the patch those holes show the picture above them. 1000
randomly damaged streams through the patched decoder: no crash.
**Rejected**: rav1d (dav1d's Rust port: aborts the whole process on some damaged streams, a
panic inside an `extern "C"` function cannot be caught; a remote crash by one bad
transmission); unpatched dav1d (whole or nothing on those holes); a deeper patch that goes on
after a failed tile (AV1 tiles inside one frame): strips as separate pictures in one fountain
object give the same for no second patch (stage 1 design); dav1d's frame-threaded mode
(handles errors on a path the patch does not touch; one strip decodes in milliseconds).
**Guard against losing the patch**: `cargo test -p phonon-core --test av1`
(`keep_partial_patch_is_in`) fails with a dav1d built without it (checked against an
unpatched build); `build.py` stops when the patch does not apply. Updating dav1d:
`core/third_party/dav1d/README.md`.
**Cost**: C code in the core's build: MSVC Build Tools on the PC, the NDK for Android,
meson + ninja (pip, in a venv beside the libraries); build.py once (~1 min for three
targets). Libraries 0.6-0.8 MB per target.

### E9. Codec 3: an AV1 picture in strips, one stream, one fountain code (RX-29, 2026-12-14)
**Decision** (the author): a new content codec 3 with layout_mode 4 "picture stream"
(PROTOCOL 10.1). The picture is cut into N strips of equal height (N = 1..15; the apps
offer whole / 4 / 8, and "AV1, 4 strips" was their default picture mode: DESIGN E49; since E11 "AV1, preview + 4 strips"); each strip is its own AV1 still (4:4:4, ravif = rav1e, quality chosen
by the sender, no size search), raw OBUs, a 2-byte padding OBU `[i, N]` after its temporal
delimiter. The strips follow each other in ONE byte stream, cut into objects only as a file
is (past 2048 symbols, <= 15 objects): one fountain code over the whole picture, so any K
packets complete it whatever was lost. grid = (objects << 4) | strips. A receiver with holes
decodes each strip up to its first hole (E8's patched dav1d, two fillers) and shows only the
rows it is sure of: where the two decodes agree, cut down to a multiple of 64 rows (the
superblock row dav1d stopped in is not filtered yet) and 8 rows less (the loop filters).
**Why**: AV1 at equal bytes beats the WebP we send (stage 1 of the codec plan); strips keep
a lost piece to the rows of one strip while costing few bytes (photos at equal bytes: 4
strips -0.06 dB, 8 strips -0.24 to -0.5 dB, DESIGN E49); one stream keeps the fountain's
"any K packets" for the whole picture, where tiles in separate objects each need their own
K. The padding OBU is skipped by every AV1 decoder (AV1 spec 5.3.1) and gives a receiver
the start and the index of a strip after a hole without any container.
**Rejected**: AV1 tiles inside one frame (needs a second dav1d patch to go on after a
failed tile, E8); 4:2:0 (-0.2..-0.6 dB on photos, -16 dB on the test card's colour edges);
"agree minus 8 rows" (wrong 38 times of 3551 holes, by up to 56 rows, E49); "agree minus
64" (gives up 9.7 rows per hole where the superblock rule gives up 5.8, both never wrong);
an AVIF container on air for the strips (bytes for nothing; a sealed or signed AV1 picture,
whole or nothing anyway, IS sent as one .avif file: PROTOCOL 11, decoded by the core's
dav1d, since the PC's Skia and older Androids have none); a size search (the quality slider says what the sender gets).
**Cost**: the AV1 encoder in the core (ravif / rav1e, BSD-2); encoding time on a phone not
measured yet (stage 1 item 3; strips encode in parallel); the receiver decodes only
the strips that got bytes since the last look (5-6 ms per 640x480 12 kB photo on a PC).
**Evidence**: DESIGN E49; `cargo test -p phonon-core --test av1_picture` (an exact row equals
the whole picture's row over random holes), phonon-api `av1_picture_through_the_api` and
`av1_picture_cut_short` (end to end through the signal), test vector `av1_*_64x48_2`.

### E10. The AV1 encoder with its assembly and threads; strips stay one thread (2026-12-14)
**Decision** (the author): ravif is built with its features `asm` (rav1e's own SIMD
kernels: nasm for x86_64, the NDK's clang for aarch64) and `threading` (rayon). A strip is
still encoded with one rav1e thread (`with_num_threads(Some(1))`), the strips side by side
on our own threads; `encode_avif` (sealed / signed pictures) uses all cores.
**Why**: the encoder was the slowest step of sending a picture. Full HD on the PC (DESIGN
E50): 4 strips 1226 -> 465 ms, whole 3104 -> 1232 ms, AVIF 3058 -> 271 ms; every stream
**bit-identical** to the build without them (the hashes compared), so nothing on air and no
test vector changes, and the same input still gives the same bytes on every machine.
**Rejected**: rav1e's threads inside a strip (whole Full HD 284 ms, but ravif then cuts the
frame into tiles: +9-10 % bytes, a different stream, and the exact-row rule of E9 measured
with one tile only); no assembly to match dav1d (E8 built it without, for a simpler build;
the encoder's 2.5x is worth nasm on the PC).
**Cost**: nasm on the developer's PC (COMMANDS 1; a build tool only, nothing of it ships);
`nasm-rs` as a build dependency (MIT / Apache-2.0); rayon was already in the tree.
**Evidence**: DESIGN E50; `cargo run --release -p phonon-core --example av1_speed --
../samples/test_card_full.png` prints times and stream hashes.

### E11. Layout 5: an AV1 picture with a preview first (TX-16, RX-30, 2026-12-14)
**Decision** (the author): a new layout_mode 5 (PROTOCOL 10.2) for codec 3: object 0 = the
picture at a quarter of each side as a one-strip AV1 stream, objects 1.. = the picture's
stream of layout 4 unchanged. Transmitter policy: the preview ~2.5 % of the picture's bytes
with 100 % repair (as the hybrid preview), sent first, same modem. The receiver shows the
preview scaled up wherever the picture's rows are not exact. The apps offer "AV1, preview
+ 4 strips" beside the other AV1 modes, as their default picture mode (the author, after
E51); the receive screen marks where the exact rows end with one still white line.
**Why**: codec stage 2 asked for "a robust codec"; measured instead of assumed (DESIGN
E51): when the fountain code does not complete, today's AV1 shows nearly nothing (~10 dB,
a strip stops at its first hole), JPEG 2000 shows the whole picture coarser (23 dB from 10
% of the bytes) but is 5 dB worse whole; AV1 with a small preview first is as good as
JPEG 2000 under losses and 4.6 dB better whole. As its own object with repair the preview
survives random losses (20 % lost: 12.6 -> 22 dB) for 0.8 dB in all against plain AV1 whole.
Structure instead of another codec: no new library, the same decoder.
**Rejected**: the preview inside the stream as one more strip (no repair of its own: falls
with the first lost symbol, E51 table); JPEG 2000 as the robust codec (postponed, ROADMAP);
JPEG with restart markers, JPEG XL (E51); the hybrid's more robust modem for the preview
(a second part: not measured yet, later if a weak-signal case asks for it); a preview size
chosen by the sender (fixed quarter: nothing to signal, one rule for any picture).
**Cost**: ~5 % of the bytes (0.8 dB whole at equal airtime); a small busy picture's preview
can be over its share (quality 1: the 640x480 test card ~4.6 %); old receivers (RX-29)
refuse the header (layout_mode > 4: not frozen, no compatibility kept).
**Evidence**: DESIGN E51; `cargo test -p phonon-core --test av1_picture`
(`preview_of_layout_5`), phonon-api `av1_picture_with_preview_through_the_api` and
`av1_picture_with_preview_cut_short` (through the signal, cut at 2/5: the rows not exact
show the preview), desktopTest `av1PictureWithPreviewSentAndShown`, vectors
`header_stream_preview`, `av1_preview_16x12`, `av1_preview_planes_16x12`.
**Follow-up** (2026-12-15, the author): RX-29 is silent on layout 5, so the next layout
must not be: since RX-30 a header right in every field but its layout mode (> 5, bytes 16,
17 = 0) is reported as "picture layout N": update the program, as an unknown modem id is
(PROTOCOL 16.2). Receiver behaviour only, nothing on air changes. Evidence: header.rs
`unknown_layout_says_newer`.

### E12. Codec 4: black-and-white documents as JBIG2 generic regions in strips (RX-31, 2026-12-16)
**Decision** (the author): a new content codec 4 in layout 4 (PROTOCOL 10.3) for text, schemes
and maps: 1 bit per pixel, lossless, the strips and the one fountain code of codec 3 (E9). A
strip = `[i, N]` + one JBIG2 generic region payload (template 0, no typical prediction), no
JBIG2 headers. Our own coder and decoder (`jbig2.rs`, ~300 lines), checked pixel by pixel
against the independent `hayro-jbig2` (a test dependency only). Sealed or signed: whole, as a
.jb2 file. Chosen by hand: the program may say "this looks like a document", it never switches
a picture to black and white by itself (a photograph would be lost for good).
In the apps (TX-17): the codec choice AV1 / B/W / WebP; B/W has its threshold and the median
("Clean") in the places of Quality and Greyscale, 8 strips. After an AV1 encoding of a picture
that passes `looks_like_document` the preview offers B/W with the real ratio of the two sizes
(from 1.5x); after a B/W encoding larger than the AV1 one before it, the crop.
**Why**: at equal legibility a document is 3.3-4.9x smaller than as AV1 when it is clean (a
screenshot, a drawing) and 1.3-2.0x as a photo cropped to the sheet, 1.9-2.9x with the 3 x 3
median (DESIGN E52); AV1 at the same bytes smears small text. The payload's own end mark
FF AC cannot occur inside it, so a receiver finds the next strip after a hole for 2 bytes per
strip, and its own decoder knows which rows the hole cannot have touched: one decode, no
margin, 0 wrong of 320 holes (AV1 needs two decodes and gives up a superblock row, E9).
**Rejected**: symbol dictionaries (the smallest files, but a similar character may replace the
right one: the Xerox copiers of 2013 changed digits); G4 (simpler, but 2.1-3.1x bigger than
JBIG2 on the clean pictures); lossless WebP (no new code, but 1.6-3.4x bigger on them,
1.0-1.7x on photographs); the crate
jbig2enc-rust as the encoder (thousands of lines and a command line tool's dependencies for one
function); hayro-jbig2 as the decoder in the apps (young, does not say which rows are exact);
one threshold for the whole picture (the dark side of a photo turns black); an automatic
switch.
**Cost**: 8 strips cost 3-19 % of the bytes (a nearly empty scheme 50 %, of 1.5 kB); grey tones are lost; a photo with its background (a table, a street) is BIGGER than
AV1: crop to the sheet; RX-30 and older say "content in a newer format (codec 4): update".
**Evidence**: DESIGN E52, E53 (the document rule: 2 of 899 ordinary photos offered wrongly);
`cargo test -p phonon-core --test bilevel_picture`, Kotlin `blackAndWhiteSentAndShown`, phonon-api
`bilevel_picture_through_the_api` (whole and cut), `bilevel_picture_sealed_as_jb2`, vectors
`bilevel_*_61x45*`, `test_spec.py::test_bilevel_stream_from_spec`.

### E13. A file's own name is not sent unless the user allows it (2026-12-21)
**Decision** (the author): Settings -> Sending -> "Send file names", off by default. Off: the
apps send `file.<extension>`; the File panel shows both names ("report.pdf -> file.pdf"). The
queue follows the same setting, as it was when the run started. Transmitter policy only: the
name field (PROTOCOL 11.1) and the receiver do not change.
**Why**: a broadcast is heard by anyone, and a file name often holds a person's name or a
subject. The author believed the name was already removed; it was not (a picture has none).
**Rejected**: no name at all: the receiver could not open the file by its extension. Any text
after the last dot as the extension: "report.Smith" would leak; kept are 1-4 Latin letters
and digits with a letter among them, and a short list of longer ones.
**Cost**: received files are told apart only by their date; an unusual long extension is lost
(turn the setting on). The CLI (`tools/encode.py`) still sends the real name. The name INSIDE
a file (a document's author, a photo sent as a file) is not touched.
**Evidence**: Kotlin `theFilesNameStaysHome` (queue -> sound -> receiver), `airNames`,
`theNameSwitchMakesTheSignalAgain`.

### E14. A picture, its preview and its caption in one object (2026-12-25)
**Decision**: the link sends a picture as one object: caption, preview, stream, each behind its length (PROTOCOL 10.4, layout 5 with 0 stream objects).
**Why**: a burst of the link carries one object, and a receipt counts one. The packets go in order, so the words and the preview come first by themselves. One byte when there is no caption.
**Price**: the preview has no repair of its own (E11 gives it 100 %): the link sends what is missing instead.

### E15. A video without sound, shown while it arrives (2026-12-29)
**Decision** (the author's idea: for fun; the choices are Claude's, made at night). Nothing new on air:
1. The video is a FILE (codec 2), stored, not zipped, its name ending in `.ivf`: AV1 in the plain IVF container. An older receiver saves it, VLC plays it.
2. Encoded for the chosen modem, to play as fast as it arrives: 88 % of its measured rate (start, header and a little reserve take the rest), from air-qpsk up. Stretches of 2 s (4 s below 40 kbit/s: a key frame costs as much as seconds of what follows), each with its own key frame, at the finest quantizer that fits: its share of the time and half of what the stretches before left. Up to any moment never more bytes than the sound has brought.
3. A look, the author's choice of "clearer / smoother" (2026-12-29), at the same rate: usual / sharp / smooth from 80 kbit/s 320x180@15 / 426x240@15 / 320x180@30, from 40 256x144@12 / 320x180@10 / 256x144@20, from 16 (air-16qam, the one that crosses a room) 192x108@8 / 256x144@5 / 160x90@12, below 160x90@5 / 192x108@4 / 128x72@8. At most 60 s. Transmit shows its first frame, before and after it is made.
4. The receiver reports a file's bytes with their holes as they come if the file is a video; the player starts with 3 s in hand, waits when it runs dry, skips to the next key frame after a hole. "Play again" from the start.
5. A video file (mp4, mov, ...) is read by the system: Media Foundation on the PC, MediaCodec on Android. No sound in it: the modem's own sound fills the air.
**Why**: extreme-16384qam carries ~170 kbit/s live, AV1 needs ~100 for a small picture (a synthetic clip of 20 s: 94 kbit/s, 12.6 s on air, on the screen 3.3 s after the start, no waits). A file needs no new codec number, no header field, no version.
**Rejected**: 70 % of the rate and nothing carried over (the first form: 60-80 % of the air time was used, and live it came much faster than it played); rav1e's own rate control over the whole video (620 kbit in the second after a scene change for 110 on average; one thread: 14.5 s of work for 3.3); a codec number of its own (nothing gained); WebP frames (many times the bytes).
**Price**: rav1e and dav1d were in the app already; `windows` 0.54 (cpal's) for Media Foundation. HDR videos are refused on Android.
**The phone** (Galaxy S23+, 20 s of 1080p H.264): made in 25 s.
**Measured** (30 s of a shaking, panning picture; the whole chain, no channel): on air 29.7 s on air-qpsk (8.7 kbit/s), 30.1 on air-16qam (21.4), 29.7 on air-64qam, 27.8 on extreme-16384qam (159); it starts 3-6 s after the sound and never waits. Luma against the source: 35.1 dB at 16QAM, 42.3 / 41.5 / 40.1 at 152 kbit/s. air-16qam with 0.3 s of sound lost in each 10: nothing lost; with 0.8 s: waits of 1.5 s in all, a repeat fills the holes. Making it: 17-35 s on the PC.
**Live** (2026-12-29, the author, the first form): plays while it arrives, "surprisingly good".
**Open**: the new form live; 16QAM across a room. A camera sent as it films: E16.

### E16. A live camera: pieces of ~2 s, each a transmission of its own (2026-12-29)
**Decision** (the author's idea; plan agreed; TX-43 / RX-78, PROTOCOL 10.5): the phone's camera goes on air as it films, no file, no end, no sound.
1. The film is cut into pieces of 1.3-3 s (3-5 s under 16 kbit/s), each with its own start, header, key frame and image_id, a number and the stream's number (a new kind in the header, layout 6). One can join at any piece; a lost one costs its own time. The short start on air-qpsk and denser (B50), else the modem's usual one.
2. The length is not a round number of seconds but what whole blocks fill best: blocks cut to fit 2 s were 4-6 symbols long on 4096QAM and lost codewords with no channel at all.
3. 10 % of repair packets: nobody can ask for a lost one.
4. A device that does not keep up leaves pieces out, the delay does not grow: one piece waits for the encoder, two for the output. The encoder begins no round of tries that would end after half a piece's time, and takes a faster preset when it was late.
5. The receiver keeps, saves and repeats nothing of it; the picture's panel says LIVE and how many pieces were lost. The player has 0.6 s in hand; behind, it plays 15 % faster until it is not.
6. Transmit, Camera (I14). Android's own Camera2, no new library; the permission is asked for when it is opened.
**Why own transmissions**: one long one needs its length, and an image_id over all of it, before it begins; its receiver would keep all of it.
**Price**: 4 % of the time on air-16qam for starts; the picture is seen ~2 pieces and 1 s late (~7 s on air-16qam). An older receiver says a newer version is needed.
**Measured** (simulated; DESIGN E103): air-16qam 192x108@8, 25 kbit/s: all pieces whole from 18 dB, in a hand that moves +-1 cm from 24; narrow-64qam 160x90@5, 4.4 kbit/s: from 15 dB, in the hand 24-30; extreme-4096qam 320x180@15, 142 kbit/s: from 48 dB, none in a hand's echo, as its files.
**Live** (run 71, the phone in a hand to the laptop): poor. 10 of ~19, 0 of 10 and 3 of 17 pieces whole; a piece is one block over all its codewords, so it comes whole or not at all: whole under ~1 cm/s of the hand, lost above ~1.3 cm/s; air-256qam lost all even at 29 dB.
The phone's encoder left 0.6-1.7 s of silence between pieces. The delay of 7-11 s is built into the scheme. A new one is proposed, not decided (ROADMAP).
**Open**: sound (Opus) is a step of its own; radios; narrow's own short start.
**Replaced** by E17 (TX-45 / RX-80).

### E17. A live camera without a pause: a row of frames cut into blocks (2026-12-29, the author)
**Problem** (runs 71 and 72): E16's picture came 7-11 s late and broke off. A piece had to be filmed, then encoded several times to hit its size, then heard whole; the phone did not keep up and left silence between pieces; one lost codeword took the whole piece.
**Decision** (plan agreed; TX-45 / RX-80, PROTOCOL 10.5):
1. One signal without a pause. The coded frames are a row of bytes; each block takes the next part of it, is an object of its own and is used the moment it is decoded. A start and a header each ~4 s, to join at. A lost block costs what is up to the next key frame.
2. The encoder goes through the film once and holds the rate itself: on the phone the system's AV1 (MediaCodec, `PhoneAv1`), where there is none, or on the PC, our rav1e in one pass. When it falls behind, frames are left out; the delay does not grow.
3. The delay is the user's choice: Small, Moderate, Large. It sets the blocks' length and how often a key frame comes.
4. Modems: air-qpsk to air-4096qam with the symbol and prefix they have, and extreme-*. No new rows in the list: with the camera chosen all others, and folders of nothing else, are dark and cannot be chosen; a chosen one that cannot carry it gives way to air-16qam and comes back after.
5. The player shows a frame when it is due; one that comes late moves the clock, and what waits longer than it must for 8 s is made up a little faster.
**Why AV1 still**: on the phone it takes 3 ms a frame and holds 10 kbit/s, the chip's H.265 is no better and gives nothing under its own rate control, H.264 of the chip refuses so small a picture (DESIGN E106); every receiver has the decoder.
**Rejected**: a picture renewed in strips instead of key frames (worse at each loss, E106); a shorter symbol (the author: the echoes come first); a fight against movement (the same).
**Price**: 3 % of the time for starts, 10 % for repair; a short block in echoes loses more than a long one (B52 takes back most of it). The PC's encoder holds 4 frames back, 0.5 s at 8 a second. RX-79 and older do not read it, RX-80 does not read E16's.
**Measured** (simulated, from the camera to the frame decoded; DESIGN E107): air-16qam Small half of the frames within 2.1 s, the last 2.6; air-qpsk Moderate 3.2 and 4.4; extreme-4096qam Moderate 2.1 and 2.7. No frame lost.
**Open**: the phone's heat over minutes; sound; narrow and ultrasonic (postponed, the author).

### E18. Live video: the next piece needs no start, a constant delay (2026-12-30, the author)
**Problem** (run 73): a piece whose start was not heard, or heard and not found again when it was looked for a second time, was lost whole, 4 s of film: 3 of 13 at 30 dB. The start lies on the loud last block's echo. And the frames came 0 to 2.9 s apart from the promptest one with nothing lost at all (a key frame, a block being filled), so the player's delay grew at each late one and was made up again: "very unpredictable delays".
**Decision** (TX-46 / RX-81, PROTOCOL 10.5):
1. The pieces follow each other without a gap, so after the first one the receiver knows where the next begins and all its header says (its image_id is a sum over the stream's and the piece's number). It reads the header there; if it cannot, it goes on with what it knows. Two blocks with nothing good: the stream is over.
2. A key frame says the reserve: how much later than the promptest frame another may come. It is what the sender lets wait before it leaves frames out: a block and 0.7 of the time between key frames. The player begins that much after the promptest frame it has and keeps the delay. A frame later still moves it once.
3. On the Live tab and at the receiver the modems are called "Live 16QAM" ...: the same modems, a mode of its own on air; no new rows in the list.
**Rejected**: a lower threshold for the mark (more false starts for every content, and pieces are lost still); a player that learns the reserve by itself (it must be late once to know).
**Price**: the picture is as late from the first second as it used to become at its worst: air-16qam Moderate ~5 s, Small ~3.2 s; one byte in a key frame.
**Measured** on run 73: 1315 frames of air-1024qam and denser for 1136, 318 of air-16qam across the room for 254; 2.5 s of reserve is enough for each of its 6 streams (DESIGN E108).

## F. Analog and neural pictures

### F1. Line scan over OFDM replaced the DCT analog (E15)
**Decision**: row groups in 12 bands of carriers, local compaction (luma sum / difference +
32-point DCT, SoftCast gains, LLSE); a lost band costs rows, filled from neighbours.
**Why**: the DCT analog (E4) spread every coefficient of the whole picture over the whole
band; **live** a lost band (headset mic > 15 kHz, room notches) became noise over the whole
picture ("porridge").
**Rejected**: an FM line scan like SSTV (12 FM channels + pilot): 2-4x the airtime for the
same quality, smears in rooms (no equalizer); narrow analog for radio (classic SSTV covers
it).
**Cost**: weaker below ~12 dB (no global compaction), a fast AGC costs 4 dB (no per-symbol
gain).
**Evidence**: same airtime, same quality in noise from 15 dB, +4-9 dB on lost bands and a
measured room.

### F2. Analog shown while it arrives, 4 fronts
**Decision**: the picture is cut into 4 strips filled at once (3 channels each); a lost
band still costs only every 3rd group of one strip.
**Evidence**: **live** works as the author wants; decoding on the phone, slow in Python,
runs in the core now.

### F3. The line scan is named air-analog; neural modems join as their own family (2026-11-29)
**Decision** (the author): `air-scan-analog` is renamed `air-analog` (the on-air id is
unchanged, so old recordings decode as before; the name belonged to the retired DCT analog
of F1, whose id stays retired). Neural (DeepJSCC, E27) modems come into both apps as an
experimental family "Neural", named after their model and ending in `-ml`:
`air-jscc-c16-ml` (air_c16, 8.2 M parameters: better below 10 dB) and `air-jscc-h16-ml`
(air_h16, 23.8 M: +0.7-1.4 dB from 15 dB, worse below 10). Both, because neither is better
everywhere. The one Phonon analog moves into the Phonon tab of Transmit. Inference in the
core (tract, ONNX), CPU first.
**Cost**: ~16 + ~48 MB of models in each app; the ROADMAP's "1.0 without neural parts"
becomes "1.0 with them as experimental".

### F4. Neural pictures at most 480p; shown as V1 / V2 (2026-12-02, stability plan C2a)
**Decision** (the author): a neural picture is at most 848 x 480 (either orientation), on
both sides: the transmitter scales the chosen size down to it and the core refuses more; a
receiver treats a bigger header as invalid and never runs a network on it. The decoder runs
on its own thread ("phonon-neural"), not inside the feed. The networks keep one optimized
plan each, not three. In the apps the newer model (`air-jscc-h16-ml`) is shown as **V2**,
the older (`air-jscc-c16-ml`) as **V1**; the on-air names and ids stay.
**Why**: the networks' memory and time grow with the area (tract on a PC, decoder: 480p
~0.5 GB / ~4.5 s, 720p ~1.1 GB / ~10 s, 1080p ~2.7 GB / ~21 s; a phone is 3-5x slower). Out
of memory is an abort the app cannot catch: big neural pictures killed it on the
transmitter (encoder + preview) and on any receiver that heard one (a remote crash). The
decoder inside the feed held the core's lock for that long. h16 / c16 were easy to mix up.
**Rejected**: tiling the networks over a big picture (borders, untested quality); a smaller
preview on the transmitter (it would not be the picture a receiver gets).
**Cost**: no neural pictures above 480p (3.9 s on air at 480p, 5.4 s at 720p: little time
saved); old recordings of bigger neural pictures no longer decode.

### F5. Neural models in git, checked by hash in both builds (2026-12-03)
**Decision**: the networks (`apps/models/*.onnx`) are in git; `apps/models.sha256`
names each with its SHA-256, and the Gradle task `checkModels` (run by both apps' builds)
stops the build on a missing or changed model. A new model is a deliberate new line there.
**Why**: the networks are part of the protocol: a build without them, or with other
weights, makes an app whose neural modems cannot talk to the apps already out there.
**Cost**: ~64 MB in the repository. The exporter's stack traces (source paths) are stripped
at export (`export_onnx.py`; the models in history were cleaned 2026-12-04).

## H. The core's stability rework (2026-11-30 .. 12-03)

The Rust core began as a line-by-line copy of the numpy prototype: whole arrays, everything
recomputed from scratch for every new piece, event parity with Python. It worked on short
tests and failed on long ones: the fountain code was solved again for every piece, queues
had no bound, a whole transmission was kept as f64, there was a batch pass over the whole
recording, calls blocked, and receivers were never closed. The rework fixed this step by
step (plan A-E). The lessons are in [RULES.md](RULES.md).

### H1. The Rust core is the reference; Python is for experiments (2026-11-30, the author)
**Decision**: the receiver and the transmitter are judged on their results, not on matching
the Python reference event for event. A change must be "not worse" on `stream_regress`
(every live recording and 240 simulations), and identical where no change of behaviour is
meant. Python stays the place for experiments, sweeps and tools. The on-air format still
binds both: `test_spec.py`, `vectors.json`, PROTOCOL.md.
**Why**: event parity locked in the prototype's design: a fix that streams or bounds memory
changes when and how often events come.
**Rejected**: keep Python in lockstep (A7): that doubles every fix, and numpy idioms do not
stream.
**Cost**: the `tests/test_core.py` tests that compared event lists with the reference
failed after this; since 2026-12-03 they judge the outcome instead.
Still true from the port (A7): zlib runs on the C library (flate2 + libz-sys) so wrapped
files compress to the same bytes; the analog modem's picture <-> planes steps (PIL's colour
conversion and resampling) are only close (±2.5 levels), as they are not on air.
**Evidence**: baselines in [VERSIONS.md](VERSIONS.md).

### H2. Receiving in bounded memory and time (plan A, P1-P7)
**Decision**:
- Raw audio is kept in its source format (16-bit), spooled to disk by the apps
  (`PHONON_SPOOL` in the tools).
- The band buffer is trimmed behind the earliest sample the receiver still needs (~61 s).
- The fountain code is solved incrementally; the preamble search runs on a ring.
- The segment second pass runs on its own thread (`phonon-second`).
- Post-processing (a window-by-window retry from the store) runs on `phonon-post`, only when
  it has a chance (at most 10 % missing and every object heard), and a new transmission
  cancels it.
- A transmission's result is reported once.

**Why**: an app listens for hours; nothing may grow with time, and no call may block the
audio.
**Cost**: more states in `stream.rs` (closing, deferred finalize), and file replays need a
file mode (`set_wait`) to stay deterministic.
**Evidence**: longest single feed 3.05 -> 0.08 s on a real-time replay; a 16-minute file
peaks at 237 MB (was 944 MB), a 2.7-hour file at 105 MB; receiver memory flat over 30- and
60-minute simulations. At the largest file (81 MB, 225 objects, 2.8 h of air-4096qam) the
receiver holds at least ~335 MB: about 4 bytes per received byte, linear in the file's size.
**Revisit if**: very large files must be received on small phones: keep the completed
objects on disk.

### H3. Transmitters stream; Build only where preparation is slow (plan E, 2026-12-02/03)
**Decision**:
- `TxStream` codes each block when it is read (the plan holds only order and sources).
- The ultra mixer uses a table; the FM compensation scale is kept from the build.
- The analog line scan and SSTV are generated while they are read.
- The neural encoder runs when the picture is chosen, its preview in the background.
- The Build step stays only for encrypted content while Settings asks for it: Argon2id
  takes seconds on a phone.

The sent audio is unchanged (TX-6): `tx_check hash` over 253 cases, `streamed_equals_whole`
for analog and SSTV.
**Why**: Send must start the sound without a pause, and a long transmission must not be held
in memory.
**Evidence**: `TxStream::new` for an 8 MB picture 1.63 -> 0.03 s; ultra 13x -> 119x real
time; Send with FM compensation 16.4 -> 0.03 s; analog 2048 x 2048 transmit peak +374 ->
+107 MB.

### H4. Picture receivers: the memory of one picture (2026-12-03)
**Decision**:
- **Analog**: no copy of the received values for a preview, inverse DCT in place; at most
  ~40 previews per picture (`MAX_SHOWN`); the band buffer trimmed behind the analog
  receiver; no list of every OFDM cell: a table per pilot phase and channel
  (`channel_cols`); the row groups kept only for the Python comparison (`keep_groups`).
- **SSTV**: the live buffer holds 16-bit samples.

Every picture stays bit-identical.
**Rejected**: f32 coefficients would halve a preview's 72 MB, but may change pixels.
**Evidence** (4-megapixel analog, the protocol's largest: `out/regress/analog_4mp.wav`):
receiver time 85 -> 14 s for 292 s of audio; heap peak 445 -> 196 MB, buffer 292 -> 61 s;
picture hash `1f3bf7fc5f6f68f8` unchanged; live 177/177 and sim 240/240 identical. SSTV's
longest mode needs 39 MB instead of 78 MB, with identical events on 16-bit audio.

### H5. The apps: no core call or heavy work on the UI or microphone thread (plan C1, C4)
**Decision**:
- Both shells make and close the receiver on the decoder thread.
- A recorder error stops its thread and shows "Microphone lost".
- A WAV that cannot be written is closed, and listening goes on.
- Encoding, previews and received pictures run on latest-wins workers (`LatestWorker`): one
  decode at a time, OOM reported as "choose a smaller size".
- The received picture is drawn on its own thread, without a PNG round trip.

**Why**: an unplugged USB audio adapter spun the recorder thread at 100 % CPU, an exception
on it crashed Android, and every partial event recomposed the whole picture on the decoder
thread.
**Evidence**: desktopTest (RecorderTest, latest-wins tests). The live checks (a call while
listening, unplugging the adapter, 8K) wait for the next APK.

### H6. What a modem can do is one table, never its name (2026-12-30, the author agreed)
**Decision**: `phonon-core/src/modems.rs` has a row for each modem: how it is made (fsk4, OFDM, M-FSK, QPSK xN, analog, neural), what
it is for (radio, close, ultra: the apps' folder), its profile and modulation, the header its segments begin with, whether a Doppler
tone goes with it. The core asks `modems::of` and the short questions beside it; the apps get the same rows by `modem_properties`
(`CoreModems.facts` in Kotlin). The lists' own words (what is not offered, which modems are one row with a switch) are in
`make_modem_table.py`, no longer in Kotlin. The name of a modem is only shown and looked up.

**Why**: properties were read out of the name (`starts_with("air-")`, `endsWith("-analog")`) in ~50 places of the core and the apps.
A new modem needed all of them, and one forgotten was no error. Now a modem without its row, or a row without its modem, fails
`modems::tests::the_tables_agree` or `the_lists_name_the_cores_modems`.

**Not in it**: the ids on air (`header::MODEM_IDS`), the shapes (`ofdm::profile`, `mfsk::MODEMS`, `slow::MODES`) and the
transmitter's defaults by name (`tx.rs`): each is a table already. `ofdm::split_name` still reads a name, to make shapes that are no
modem (the headers' `air80-bpsk`).

**Evidence**: nothing on air and nothing on the screen changed. Every answer of the old code for the 58 modems, narrow's other widths
and the link's frames was written down before and compared after: the same, but `mfsk::is_room`, which said yes of OFDM modems too
(asked of M-FSK only). The lists, names and folders of the apps: the same, line by line.

## I. Architecture (2026-12-04, the author)

From the architecture discussion of 2026-12-04: the layers as they are, what is wrong with
them, and the agreed changes. The structure itself is in [ARCHITECTURE.md](ARCHITECTURE.md);
the order of the work in [ROADMAP.md](ROADMAP.md) 1.

### I1. Receivers without a shared global lock
**Decision**: each receiver handle in `phonon-jni` gets its own state and lock; the RxMemory
the receivers share (unfinished pictures) is locked only for the moment it is read or
changed.
**Why**: `rxapp.rs` keeps every receiver in one `static WORLD: Mutex<World>`, and every
`rx.feed` (the decoding itself) runs under that lock: a WAV file decoded while listening
waits for the live receiver and the other way round, and a status request waits for a whole
feed (RULES 1: no long work under a shared lock). The cause is the shared RxMemory, an
`Rc<RefCell>` (a single-thread reference) made `Send` by hand.
**Done 2026-12-04**: `rx::Locked<T>` (`Arc<Mutex<T>>`, poison-tolerant) replaces
`Rc<RefCell>` for the memory and the picture states in the core; `phonon-jni` keeps each
receiver as a `Locked<RxApp>` (the table is locked only to find one; a closed receiver goes
when its last call ends, outside the table's lock); `phonon-py` drops its global `RX_LOCK`
and its `unsafe` wrapper the same way. No `unsafe impl Send` is left in either binding.
Behaviour unchanged: the memory is still shared, so a WAV file can still complete a
picture heard live.
**Rejected**: a memory per receiver (a file could no longer complete a live picture); a
thread per receiver owning it (a bigger change for no gain).
**Cost**: a lock per step instead of a run-time borrow check: not measurable (below).
**Evidence**: `rxapp::tests::a_busy_receiver_never_blocks_another` (since I2 in phonon-api
`receiver::tests`; it fails with the old
single lock: "another receiver waited 2.0 s"); `stream_regress` live: 171 the same, 0
different against RX-14; decode time 86.1 s vs 88.5 s for the code before, same machine and
hour (the RX-14 baseline's 52.2 s was a faster state of the PC); core 104, `test_core` +
`test_rust_core` 149, desktopTest 65 tests green.

### I2. A typed core API, the bindings thin wrappers over it
**Decision**: a `phonon-api` crate with typed calls and handles and no process-wide state
(today `TX`, `HOME`, `NETS` in `phonon-jni`); `phonon-jni` and `phonon-py` become thin
wrappers over it. Replaces call-by-name + JSON one screen at a time. Whether the bindings are generated
(UniFFI-style) is decided once the API's shape is known.
**Why**: a renamed JSON field or call fails only at run time; one transmitter per process;
the core cannot be embedded in another shell or extended by a mod without touching the app
(the author's wish of 2026-12-02: adding modems and features must never break anything).
**Cost**: several sessions; desktopTest and stream_regress at each step.
**Shape** (the author, 2026-12-04: option A): the shells keep calling by name with JSON, but
the JSON is the typed results of `phonon-api` serialized (serde), and a contract test checks
the Kotlin classes against them; rejected: (B) one typed JNI function per call (~40 hand
written signatures on both sides, a wrong one crashes the process, and every other language
would need its own). Later the Kotlin classes may be generated from the Rust types (A+).
**Steps**: (1) crate `core/phonon-api`: `Station` (home, keys, the receivers' shared
memory), `Transmitter`, `Receiver`, the modem table, the probe, `Error`; `json.rs` = the
same by name in a `Session`; (2) `phonon-jni` and `phonon-py` thin over it (one `Session`
each), no Kotlin or CLI change; (3) Kotlin `@Serializable` classes + the contract test;
(4) a `Transmitter` handle each for TxModel and TxQueue. Tag `i2-before` before step 1.
**Status**: steps 1 + 2 done 2026-12-04 (one move: the names and the JSON stay; `TX`,
`HOME`, `WORLD` gone; each test its own transmitter, `two_transmitters_are_independent`).
Left process-wide: the neural networks (`nets.rs`), as the core's decoder hook
(`jscc::set_decoder`) is; a station's own networks need the core receiver to take a
decoder. Step 3 by groups of calls: (3a, 2026-12-04) the receiver's answers
(`status_json`, `file_info`, `parts`) are Kotlin classes (`apps/shared/.../app/CoreTypes.kt`:
`RxStatusView`, `FileInfo`, `SignatureInfo`, `Parts`, `LayoutInfo`), read through
`CoreJson`; `CoreContractTest` receives real transmissions (signed text, sealed: no and a
wrong passphrase) and fails on a key the core sends that Kotlin lacks or a Kotlin field
the core never sent (checked: renaming `snr_db` on one side fails it). The receiver's
events (`RxListener`) are still JSON. (3b, 2026-12-04) the transmitter: `CoreTx` (typed
calls: `encodeFile`, `set*`, `picturePlan`, `sizePresets`, `build(BuildOptions)`,
`buildMore`, `signal*`, `airtime`, `objectLimit`, `sstvSize`) returning `ContentSet`,
`BuildReport`, `MoreReport`, `SignalInfo`, `SavedSignal`, `PicturePlan`, `SizePresets`;
`Pictures.encodePicture` returns a `ContentSet` (its auto grid a field of the app's own, not
in the JSON); the contract test covers them (`NeuralPreview` only where the model files
are). (3c) the keys: `CoreKeys` (`mine()`: null without a key, `make`, `trusted`,
`trust`, `untrust`) with `KeyInfo`. (3d) `CoreModems` (`about`, `choices`,
`sstvChoices`, `takesBand`, `withBand`, `netRate`) and `CoreProbe` (`pcm16`, `analyze`,
`analyzeWav` -> `ProbeView` with `ProbeBand`, `ModemMargin`). (3e) `CoreStation`,
`CoreNets`, `CorePc` (the PC's dialogs, loopback, title bar); the receiver's events as
`RxEvent` (one class per kind, `RxEvent.parse`; a kind the app does not know is
`Unknown`, and the contract test fails on one); `Core.str` / `strWith` / `bytes` /
`json` are `internal`. Step 3 done 2026-12-04. Step 4: (4a, 2026-12-04) transmitters by
handle as the receivers (`Session::tx_new` / `tx_call`, `txNew` in JNI): `CoreTx` is now the
class `CoreTransmitter` (its own content, build and signal) and `CorePictures` (sizes and
layouts, no transmitter needed); `TxModel` owns one. The Python CLI keeps the session's own
transmitter (calls without a handle). (4b, 2026-12-04) `QueueTransmitter`: the queue's own
transmitter and player for one run, with the Transmit screen's settings at Send queue
(`QueueSettings`); the screen stays free to prepare the next picture, only Transmit waits
(one speaker). Rejected (the author chose): the screen following the file on air with its
packet map. Before, the queue drove `TxModel`: it replaced the draft, could send a picture
chosen meanwhile, and sent files in the clear when Encrypt was on without a passphrase.
I2 done.

### I3. Python reaches the core through `phonon-py` only
**Decision**: `phonon-ffi` (C ABI through ctypes, `python/phonon/native.py`) is removed.
**Why**: it was made for Chaquopy's Python on the phone (retired, A9); `phonon-py` already
gives Python the whole core. Two bindings = two places to keep in step.
**Cost**: not alone: `sweep.py` (the modem comparison) runs the Python receiver and is fast
only through `phonon-ffi` (LDPC, demapper, preamble search); without it 10-50x slower. So
it goes in I4 step 3, after `sweep.py` moved to the core (step 2).
**Status**: done 2026-12-04 (with I4 step 3: `core/phonon-ffi`, `core/build_native.py`,
`python/phonon/native.py` removed).

### I4. Python only on the core: no second implementation of the protocol
**Decision** (the author, 2026-12-04, replacing the first answer "keep the Python
transmitter as a cross-check"): Python keeps the CLI, the lab (sweeps, new experiments,
hardware tools) and `tests/test_spec.py`, all on the core through `phonon-py`. The Python
implementation of the protocol (transmitter and receiver), the PySide GUI and the finished
experiments are removed (git history keeps them; DESIGN.md keeps their results). Steps:
1. the format checks on the core: the vectors made by the core
   (`examples/make_vectors.rs`, `core/phonon-core/tests/vectors.json`), `test_spec.py`
   compared with the core (done 2026-12-04);
2. `sweep.py` on the core: `measure.py` sends and receives through `phonon-py`
   (`transmit_measured`, `receive_measured`: the core's blocks and the demodulated
   bytes, also of a failed attempt, for the raw BER); only the channel models
   (`channel.py`, a lab tool) and the theory curves stay Python (done 2026-12-04);
3. re-cut on 2026-12-04 (the transmitter and receiver share modules: `modem_ofdm`,
   `ldpc`, `analog`, `sstv`, `ultra`, `pipeline`; cutting the receiver out first would
   cut them twice):
   3a. what needs no replacement removed (done 2026-12-04, tag `python-reference-last`
       before it): the PySide GUI (its icon moved to `apps/desktop/icon.ico`; the app
       version moved to the root file `VERSION`), the core-vs-Python parity tests
       (`test_core.py` without its 7 lasting checks, now `test_core_checks.py`;
       `android_bridge.py`, `test_rust_core.py`, `test_native.py`), the finished
       experiments E3, E5, E6, E7-E10, E12, E17-E19, `stream_vs_batch`. Kept for now:
       `live_regress.py` (`abtest.py` and E29 use its helpers), E23 / E25 (E27's
       `save_irs.py` uses them);
   3b + 4 together: every remaining tool (`encode`, `decode`, `hwtest`, `probe`, `abtest`,
       `compare`, `constellation`, E29, the modem table) on `phonon-py`, then the whole
       Python protocol and `phonon-ffi` (I3) removed; the independent checks of
       `test_crypto`, `test_signing`, `test_segments` (libsodium) moved to the core;
       `python/` split (I7); then the "pipeline.X / Python" comments in the core rewritten
       to cite PROTOCOL / DECISIONS. Agreed per tool (the author, 2026-12-04):
       - `encode.py`, `decode.py`, `keys.py` are a third shell on **the apps' calls**
         (`app_call`, `rx_*`: `phonon/app.py`, with the pixels in `phonon/pictures.py` as
         Kotlin's `Pictures.kt`), so a CLI run runs exactly the apps' code (done
         2026-12-04: `tests/test_cli.py`). The classic SSTV modes are modems there
         (`--modem sstv-pd-120`, was `--sstv pd-120`); `decode.py` hears Phonon and SSTV at
         once, as the apps;
       - `channel.py` stays a Python lab tool: it only spoils sound (FM radio, Watterson,
         AGC, VOX, measured rooms), it is not a second protocol; the core's `channel.rs`
         keeps only what `stream_regress` needs;
       - E23, E25 and E27's `live.py`, `equal_airtime.py`, `save_irs.py` go (finished;
         `out/e27/irs/` is kept); E27's `model`, `train`, `channel_t` (its OFDM numbers from
         `protocol_tables`) and `export_onnx` stay;
       - `abtest.py` keeps the plans depth, all, lo64, fast, slow, lift on the core; `clip`
         (PAPR: B7's live A/B waits for a PAPR-target option in the core's transmitter) and `tx1024` (old revisions, answered 2026-12-02) go; its
         neural row is received by the apps' receiver; `live_regress.py` goes, its helpers
         move into the library.
**Why**: since H1 the Python receiver is not kept in step with the core, so measurements on
it drift from what the apps do, and a Python transmitter kept as a cross-check would make
every format change twice while the format is still open (A8). The independent check of
the format stays: `test_spec.py`, written from PROTOCOL.md's text (it found two ambiguities
in 2026-11), now against the core.
**Rejected**: keeping the Python transmitter as a second implementation (double work per
format change); quick numpy prototypes of the protocol (new receiver work is judged on
`stream_regress` in the core anyway, H1).
**Cost**: 3-4 sessions; Python measurements of internals the core does not expose need a
`phonon-py` function first.
**Evidence** (step 1): the core's vectors equal the Python-made file in every field (only
7 numbers are written differently: `1.96e-07` -> `1.96e-7`); `test_spec.py` 23 passed
against the core (a new test of the tables); a changed vector fails the core's test
naming the field.
(step 2): the same sweep (ideal, fm, acoustic x fsk4 RS 32/4e+20 and narrow-qpsk LDPC
4+20, -2..12 dB, 3 trials, 30 ppm, seed 1) on the Python receiver and on the core: all
90 points equal (BER, packets lost, image ok). The label and airtime are equal; the
printed bit rate of narrow-qpsk is 2742 instead of 2750 bit/s (the core's: block bytes
over the block's real length, not the modem's nominal rate). The older tests that call
`measure.run_trial` with `ProtocolParams` now measure the core too (`Config.of`).
(step 3a): full pytest green after the removal (the flaky parity test
`test_segment_decoder`, its seed from the per-process `hash()`, went with it).
(step 3b): every tool on the core, then 24 protocol modules, their 22 tests, `phonon-ffi`
removed: pytest 506 tests in 6:17 -> 118 in 1:37, all green; the robust header's hopping
check (was `test_segments.py`) moved to `test_spec.py`, now the whole signal from the
text (equal to the core's to 1e-9, was: the strongest tone per symbol).
**Status**: done 2026-12-04: steps 1-3, the split of `python/` (I7), the core's comments
cite PROTOCOL / DECISIONS / DESIGN (RULES 3), and `phonon-py` keeps only what Python
calls (about 45 wrappers of the parity tests removed).

### I5. One Android UI: the old screens removed after parity
**Decision**: `MainActivity`, the old `ReceiveScreen` / `TransmitScreen` and what only they
use in `apps/app` go once a parity list shows the new UI does all they do.
**Why**: two UIs on one core, the old one unmaintained.
**Parity list** (2026-12-04): the shared UI already did all but four things, now moved:
the lead-in tone for a VOX and the FM pre-emphasis compensation (Settings -> Radio, into
the core's build), the crash report (crash.txt shown at the next start; now on the PC
too), and the listening notification (it opened `MainActivity`; now `NewUiActivity`).
Locked by `OldScreensParityTest`.
**Status**: done 2026-12-04: `MainActivity`, the old `ReceiveScreen`, `TransmitScreen` and
`Widgets` removed (about 1560 lines); one launcher entry, "Phonon". `Voice.kt` and
`ListenService` stay (the shared UI uses them).

### I6. `android/` renamed `apps/`
**Decision**: the Gradle project folder becomes `apps/`, in one commit with every path
(Gradle, docs, CLAUDE.md, `make_shortcut.py`).
**Why**: it holds the PC app too.
**Status**: done 2026-12-04 (`git mv`, every `android/` path in code and docs; the history
in `docs/history/` keeps the old name).

### I7. `python/` split into CLI and lab
**Decision**: the flat scripts in `python/` are split into the CLI (encode, decode, ...) and
lab tools, in I4 step 4: `python/tools/` (encode, decode, keys, hwtest, probe, abtest,
spectrum, constellation, make_test_card, make_shortcut: real sound, files, hardware) and
`python/lab/` (sweep, simulate, compare, bench_codec2, `experiments/`: the simulator).
The library `phonon` is installed into each venv in editable mode (`pyproject.toml`,
`pip install -e .`), so every script imports it from its own folder without adding paths;
the repository's folder is `phonon.ROOT`, not counted from each script's place.
**Rejected**: each script adding `python/` to `sys.path` (one line per script, breaks on
every move).
**Status**: done 2026-12-04.

### I8. One-shot app jobs on one bounded executor
**Decision**: save-as, trust, open-sealed, the probes and similar one-shot jobs in the
Kotlin models run on one bounded executor instead of a new thread each.
**Why**: RULES 1 (no thread per event, no unbounded queue); each was a bare
`thread(name = ...)`.
**How** (done 2026-12-04): `org.phonon.app.Jobs`, 2 daemon threads (a quick save need not
wait behind a probe analysis), a queue of 16; a full queue refuses the job and the model
says "Busy, try again". A job's exception goes to the uncaught handler (CrashReport) with
the job's name, as before. Long-lived loops keep their own thread; "only the newest counts"
work stays on `LatestWorker`. The self-test's sleeping threads became UI-scope timers.
Checked by `JobsTest` (bounded, two at most, errors reported).
**Status**: done.

### I9. An update check through GitHub releases, asked first (2026-12-10, the author)
**Decision**: once a day at the start, on a `Jobs` thread, the apps ask
`api.github.com/repos/linux2020l/Phonon/releases/latest` (`HttpURLConnection`, 5 s
timeouts, the answer capped at 64 KB). A plain `vX.Y.Z` tag newer than `VERSION` (from the
core's About line; compared as numbers) becomes a **system notification** (the PC: a
Windows notification through the tray icon, whose click opens the page; Android: a quiet
notification, channel "Updates"), once per version; its click opens the release page in
the browser. Nothing is downloaded or installed. Only after the user answered the
first-start question (after the beta notice) with yes; Settings -> Updates has the switch
(on by default) and "Check now". No answer (no network, timeout, an error page) is logged
and retried at the next start; a draft, a pre-release, a tag that is not a plain version or
a link outside `github.com/linux2020l/Phonon/releases/` is never offered.
Android gets the INTERNET permission, used for nothing else.
**Addition (2026-12-14, the author: "one tap, no risk")**: the notification and Settings
open this platform's installer from the release (`Phonon-X.Y.Z.apk` on Android,
`Phonon-X.Y.Z.msi` on the PC) in the browser, the release page beside it in Settings. The
link is taken from the answer's `assets` only when it equals, character for character,
`https://github.com/linux2020l/Phonon/releases/download/<tag>/Phonon-<version>.<ext>`
(another host, repository, tag, version, file name or `..` is ignored, and the page is
offered as before; `UpdateCheckTest`). The browser downloads, the user installs: the app
still downloads and installs nothing. Test builds ("Phonon dev", both platforms) do not
check at the start ("Check now" still works): always newer than the release, and the
release must find its update itself.
**Addition (2026-12-31, the author)**: beside the one notification of a version, a thin line under the
top bar of every tab says that it is there, every day until the update: "Download" and an x that hides
it until tomorrow. Not while something is sent or received or a link is there; 3 s after that. The
found version is kept in the settings (`updateOffer`), so the line needs no internet; its links are
checked again. (`UpdateLine` in Shell2.kt, `UpdateCheck.offer`, `UpdateCheckTest`.) A beta that all
shall hear of must be an ordinary release with a plain tag: GitHub's "latest" leaves pre-releases out
(v0.7.0 was one, and nobody was told).
**Why**: there is no store; a user of a 0.x beta needs to know when the on-air format
changed (A8: both sides on one version). The author chose a system notification over an
in-app banner (a banner is seen only when the app is open).
**Cost**: each check shows GitHub the user's IP address (said in the question and in
Settings); the first network use of an app built for no internet.
**Rejected**: downloading or installing the update (a signed-installer chain is a project of
its own); asking at every start; a check without asking.
**How**: `UpdateCheck.kt` (logic + the UI-thread side), `UpdateUi.kt` (question, Settings
section), `UiHooks.updateFound` (each shell's notification), `UpdateNotice.kt` (Android).
Checked by `UpdateCheckTest` (the network faked: versions, answers, links, the cap, once a
day only after a yes).
**Status**: done 2026-12-10; useful once releases are tagged (1.0 preparation).

### I10. The phone's sound while sending: exclusive focus; only a pulled-out cable stops it (2026-12-23, the author)
**Decision** (Android, `SendingSound.kt`): while something is on air the app holds the audio focus
`GAIN_TRANSIENT_EXCLUSIVE`: Android plays no notification sounds and a music player pauses. A
call or a player started meanwhile takes the focus: sending goes on, and the screen says that a part
may be lost. The output goes away (`ACTION_AUDIO_BECOMING_NOISY`: a cable, Bluetooth): sending
and the queue stop, with words; not when the phone's own speaker is the chosen output.
Both apps, the queue: an output that fails, or is gone when the next file's turn comes, stops it with
words, the rest stays waiting (until then the next file could go to the default output).
**Why**: a message tone was mixed into the transmission, and after a pulled-out cable the rest
played from the phone's own speaker.
**Rejected**: stopping for a call or another player (the author). Pausing: the repair packets fill the
hole, and a pause makes none shorter. Ordinary focus (`GAIN`): notifications still sound.
**Evidence**: Android's documentation (audio focus); the words and the stop: `QueueTest`,
`NoticesTest`. Not tried on a phone yet (HARDWARE_TESTS 4).

### I11. The PC app's window is drawn by OpenGL (2026-12-28)
**Decision**: `-Dskiko.renderApi=OPENGL` in the PC app's options, beside `-Dsun.java2d.d3d=false`. Pictures made for a moment (decoding, encoding, the waterfall's 20 a second) are closed at once, not left to Java's collector.
**Why**: by Skiko's Direct3D the window lost ~90 kB of native memory at every frame, 14.6 MB/s at 165 frames/s: 11.4 GB after the evening of run 66. Only on the AMD adapter, and only in a program without a console (`Phonon.exe`,
`javaw.exe`), not in `java.exe`: so the flag of 2026-12-27 was taken for the whole cure. It ends another leak of the same size (Java's own Direct3D 9 beside Skiko's); both are needed.
**Cost**: none measured: the same frames a second, half the processor time (28 % of a core for 51 %). Not known: OpenGL on other computers' adapters.
**Rejected**: Skiko's drawing by the processor (64 frames/s and less); the NVIDIA adapter by `skiko.gpu.priority` (no leak, but it keeps a laptop's second adapter awake and most computers have one).
**Evidence**: DESIGN E94; `python/tools/app_memory.py` asks the built program (`.claude/rules/memory.md`).

### I12. One modem in several settings is one row with a switch (2026-12-28, the author)
**Decision**: in the transmit list air-qpsk, room-move-qpsk, room-qpsk and room-firm-qpsk are one row, QPSK, with a switch under it: Usual, Movement, Echo, Sturdy; ultra-room-bpsk and ultra-move-bpsk the same (`make_modem_table.py`, GROUPS).
The usual one is the fastest that bears somebody walking between the devices; the others are slower and bear more. air-qpsk moves for it from Close range to Room, and is the app's modem before the first choice (air-16qam was).
**Why** (the author): the settings are a choice within a modem, not modems of their own. Run 66, somebody walking: air-qpsk 94 of 96 codewords, room-qpsk 48 of 48, air-16qam 0 of 144.
**What does not change**: the names and ids on air, in the settings, the favourites and the recent row. 16QAM and denser have no such settings: none is made yet.
**Evidence**: `ModemFoldersTest.theSettingsOfAModemAreOneRow`, `ModeSwitchTest`.
**2026-12-29**: the switch is in Advanced, not in the list: I14.
**2026-12-28**: 16QAM in Close range has Usual (air-16qam) and Movement (room-move-16qam, B43), to be judged live.
**2026-12-28**: ultra-move-bpsk is no longer a setting: I13.

### I13. The ultrasonic list: the long symbol, and the short one as "Movement" (2026-12-28, the author)
**Decision**: ultra-64qam, -256qam and -1024qam leave the app's lists for their ultra-room twins; 16QAM, QPSK and BPSK are a row each with a switch, Usual (ultra-room) and Movement (plain ultra); ultra-move-bpsk leaves them too.
ultra-room-bpsk is the folder's default (was ultra-bpsk). ultra-4096qam left the same day, for ultra-room-4096qam (B42).
**Why** (DESIGN E96, simulated): in a room's echoes plain 256 and 1024QAM lose everything even at rest, the room ones 0 and 5 %; at 16QAM and below a hand's movement takes more from the long symbol. ultra-move-bpsk lost more in movement than ultra-bpsk, and is a third slower.
**Cost**: without an echo the room ones need 0.4 dB more at 64QAM, 1.4 at 256, 1.3 at 1024; 9 % faster.
**What does not change**: ids, the core, the link (it had the room ones already): a transmission of any of them is received. Only `NOT_OFFERED` in `make_modem_table.py` hides them.
**Evidence**: `ModemFoldersTest`, `ModeSwitchTest.ultrasound`. Not tried live.

### I14. The camera is a content of its own; a modem's kind is one of its settings (2026-12-29, the author)
**Changed by I15**: the content is called Live.
**Decision**:
1. Transmit has a fifth content, Camera, beside Picture, File, Text and Voice, where the device has a camera. Opening it shows the picture, nothing goes on air; Transmit starts it, Stop ends it. It was a button inside File, which the author did not find, and it went on air at once.
2. The PC has it too: the first camera Windows names, through Media Foundation (`phonon-jni/src/movie.rs`, no new library). Its light is on only while the content is open.
3. The switch Usual / Movement / Echo / Sturdy (I12, I13) leaves the modem list for Advanced, "Kind of this modem", for every modem that has one. The list stays one row a modem.
4. air-4096qam and extreme-4096qam are one row, 4096QAM, with the kinds Usual and eXtreme. extreme-16384qam has no usual twin and stays a row.
**What does not change**: ids, names on air, favourites, the recent row; nothing in what is sent.
**Evidence**: `LiveCameraTest`, `ModeSwitchTest`, `ModemFoldersTest`. The PC's camera itself is not opened by any test.

### I15. Live, a photo, no Room folder, a preview that opens (2026-12-30, the author)
**Decision**:
1. The content Camera is called **Live** ("Лайв").
2. Picture has "Take photo": on the phone its own camera app, on the PC a small window with the camera at its largest size. The photo is an ordinary picture from there on (crop, size, quality).
3. The preview opens over the whole screen by a tap, as the pictures of Storage do. On the Transmit screen itself stands a copy of at most 1600 px: an AV1 or black-and-white preview used to be drawn at its full size, 130 MB for an 8K photo. The whole one waits in a file.
4. No Room folder: air-qpsk with its kinds goes into Close range, and with it all that was there. BPSK too is one row with the kinds Usual (air-bpsk) and Echo (room-bpsk). QPSK xN and the room's FSK stand in blocks of their own at the folder's end.
**What does not change**: ids, names on air, favourites, the recent row.
**Evidence**: `SentPictureTest`, `ModemFoldersTest`, `LiveCameraTest`. The phone's camera app and the PC's camera are opened by no test.

### I16. Looks: the app in five colours, its icon too; a tab for them in Settings (2026-12-31, the author)

The author asked for themes, above all a blue one like X-ray pictures, for an icon that follows them and can be simple, for a tab
"Personalisation", and for the coloured waterfall by default ("it does its work better").
1. **Five looks** (`Look` in Theme.kt): Phosphor (as before, the default), X-ray (blue), Amber, Plasma (violet), Graphite (no colour); each dark and light.
   A look changes the ground, the lines and the accent; ok / warning / bad / on air keep their meaning and nearly their colour. `LookTest`: the contrast of words and signs in all ten.
2. **The waterfall** is "Classic" (blue - cyan - yellow - red) by default, or of the look's own colour, or grey. The setting got a new name
   (`waterfallColours`): files hold every setting, so the old default would have stayed with everybody. Who had chosen green chooses "Theme" again.
3. **The icon**: detailed, or simple (four points and the pulse, no texture), in the look's colours; all drawn by docs/design/icon/make_icons.py. On the PC the window and the
   tray; the shortcut and the installer keep the first one. On Android each icon is an entry of the launcher (activity-alias), one of them on. Android closes the windows of an entry
   that is turned off, so it is done when the app has left the screen, nothing is sent, heard or linked, and no file picker of ours is open. The first
   entry keeps the old activity's name, so shortcuts of older versions stay; the activity is `MainActivity` now.
4. **Settings** have two tabs, General and Personalisation (look, light or dark, icon, language, waterfall).
**Considered, not done**: a colour picker (words unreadable in many colours, and no icon for them); Android's own colours from the wallpaper (12 and up only, and the scope's meaning is lost).
**Cost**: ~0.5 MB in the APK, 0.8 MB in the PC app.

## J. The two-way link (2026-12-25, experimental)

### J1. A layer above the one-way modems (2026-12-25, the author)
**Decision**: two stations take turns: call, answer, data, a receipt "N missing", only those again ([LINK.md](LINK.md)). The data are ordinary transmissions; `link.rs` steers them, with no sound and no clock
in it. One receiver, one format. A device never sends by itself: a call and an answer need a tap.
**Why**: one way, the sender must guess the modem and the repair. In simulated channels 10 kB one modem step too fast arrived in 0-76 % of the cases; the link always arrives, and nobody chooses.
It is not faster than a lucky guess. A1 stays for everything else: one transmission for many listeners.
**The receipt counts what the fountain decoder lacks** (K less its rank), not packets: 8 repair packets for 5 missing leave an object open in 9 % of the cases.
**Rejected**: ARQ of single packets (a receipt costs ~5 s through a radio, so bursts of 30-60 s); full duplex (one channel); a station that starts when it likes (two starts at once are the one thing that
broke sessions in simulation).
**Evidence**: `examples/link_sim.rs` (300,000 random sessions), `examples/link_audio.rs` (with sound), HARDWARE_TESTS runs 50-59 through the air and by ultrasound. **Not tried**: radios.

### J2. Frames in blocks of their own, two kinds through the air (2026-12-25 / 26)
**Decision**: call, answer, question, receipt, goodbye and a short text are records of 24 bytes in one short block: fsk16's by radio; through the air room-qpsk-x7 (ultra-qpsk-x7), and one that was not
answered goes in a hopping short block of room-fsk64.
**Why**: live (run 53) the data passed and fsk16's receipts did not, 26 dB over the quiet: the echo is longer than its symbol. room-qpsk-x7, as long as fsk16's block, was then heard 22 times of 22 (run 55); the
hopping one, four times as long, passes a walk too. Radio keeps fsk16: no echo there, and it needs 3.5 dB less.
**The tap has 9 s** after a call, whatever its kind of frame (before: 4.6 s; run 59's tap came after 4.4, and the answer waited 14 s for the next call, in the slow kind). Price: with nobody
there the calls come 5 s further apart.
**A version** in the call and the answer: two builds that differ say so at once (run 52: an old build on one side, a broken picture and no reason told).

### J3. Who hears chooses the speed (2026-12-25 / 26)
**Decision**: the receiver tells the next step in every receipt, from the SNRs of the last 12 blocks: the one that would have brought the most through them. One code (ldpc12) for a whole ladder, so packets add up.
A step that lost most of a burst is not told again for 4 bursts or until the blocks come 4 dB better; the sender remembers the same of its own (run 58: 16QAM sent again after each loss, four times).
**What came whole is not taken back** (run 59: 56 of 56 codewords of 64QAM, 1.6 dB short of its threshold and margin, and 16QAM was told). After 12 blocks without a loss the next step is told though
the SNR is up to 3 dB short, once a session and only when the rest gains by it what a try for nothing costs (~20 s by ultrasound; without this rule 40 kB took 113 s for 95 just below 256QAM's threshold). The thresholds are of white noise, the readings scatter by more than the margin.
**A few words go sturdier** than told when it costs at most 2 s (ultra-room-qpsk for 64qam: 5.2 s for 3.5, 10 dB in hand): of the bursts of one block in runs 56-59 four were lost, and a loss costs ~9 s.
**Why an SNR is corrected**: a block's reading ends at the noise the transmitter makes by cutting peaks (room-qpsk 10.8 dB at best). Taken as it came, the link could never climb (run 51: 238 s for 90 kB, then 70).
**Price**: ldpc12 everywhere is a quarter slower than each modem's own code on a steady channel, and better in the worst 10 % of a fading one.

### J4. The session in the CRC (2026-12-26)
**Decision**: a link's headers and M-FSK messages have the session added to their CRC by XOR. No bits. The partner reads them, nobody else does, and a stranger's transmission amid a talk is told apart.
**Why**: run 58, a stranger's picture was taken for the partner's and got a receipt from both sides.
**Not a secret**: 65536 sessions are soon tried. Encryption and identity are to be designed (ROADMAP 1).
**Price**: a third listener can no longer receive a link's pictures.

### J5. A location is a text (2026-12-26, the author's wish)
**Decision**: `geo:LAT,LON;u=METRES` (RFC 5870) as an ordinary short text, shown as a card with the distance, the bearing and "open the map". Sent only on a tap, after a sheet that shows it and says that everybody in range
can read it. The phone's own receiver, up to 30 s, no library of Google's; the PC only receives.
**Why a text**: it fits two frames, needs no new kind on air, and an older app shows the numbers. **Rejected**: 7 bytes in a frame of its own (one frame shorter, a kind more); sending again and again while walking.

### J6. The link has a specification and a version of its own (2026-12-26, the author)
**Decision**: docs/LINK.md beside PROTOCOL.md; LINK-1.0, the first number on air (who differs is told so), the second for our station's behaviour. The count began anew at 1.
**Why**: the two change apart: a one-way transmission has no session, and a new wait or choice of speed changes nothing on air. The logs of a live test now say by which rules it went.
**With the first release that has the link the version goes back to 1** (the author, 2026-12-26): the experimental ones are forgotten.
**Rejected**: one version for both (every change of the link would seem to make recordings unreadable); a whole byte for it (3 bits are 7 versions, and any change of the frames can widen them).

### J7. Messages that wait go together (2026-12-26, the author)
**Decision** (LINK-2.0): messages of which nothing was sent yet are one transmission with one receipt, up to 1200 letters: a few words as one short text in frames, more as one object. Between two of them
stands the letter 5; every message has a number of its own (a byte, counted up), which marks name. A receipt of a short text says which of its pieces came, and only the others go again.
**Why**: run 61, two texts written while there was no link went one after the other: 14 s, the second's exchange alone 7.
**Rejected**: frames of several messages with a list of them in the receipt (a new kind of frame and a second kind of receipt; with the pieces' map the frames that were lost are named more finely than by
message); each message as an object of its own in one burst (every short one would fill whole packets).
**Price**: a pack shows only when all of it is here, a few seconds later for the first message when a part of it is lost; one message taken away after the pack went out is taken away at the partner's by a mark.

### J8. Silence does not end a link (2026-12-26, the author)
**Decision** (LINK-2.0): through the air and by ultrasound a silent link is checked every 10 minutes by an ask for object 0 (its receipt: "nothing"); six asks without a reply, over about 5 minutes, and it is
lost. By radio nothing is sent without a user: the link closes after 15 minutes.
**Why**: run 61, "where did the link go?" after 3 minutes. An ask needs no new frame, and six exchanges an hour of 2 x 2 s are under half a minute of sound.
**Rejected**: 15 minutes for all (the first idea; the link would still vanish), a check on every start of a message only (the user would not see that the partner is gone).
**Price**: the microphone listens as long as the link is there: the phone's battery.
**Seen by the user** (the author, 2026-12-26, LINK-2.2): the check is a "beacon" in the chat, one line whose time moves on, a new one only after other messages; above, the time to the link's end; the chat
closes when both have said goodbye (without the partner's it stays, with the words why).

### J9. A call given up is told (2026-12-27, the author)
**Decision** (LINK-1.1): who ends a call before there is a link is idle at once: the sound is cut, one goodbye goes out, nobody waits for its answer. The card there goes out at it. Whoever answers sees
"connecting" until the caller is heard, not "linked".
**Why**: run 64. A caller gave up in silence; the card stayed, was answered 10 s later, said "linked" with nobody there, and the goodbye took 48 s of three tries with no button to close it. A call given up
amid a slow frame sounded on for 6 s.
**Price**: 2 s of sound after a call given up. If that goodbye is lost, the card stays its 40 s, and an answer is told again that nobody is there.
**Rejected**: silence and only a sooner end at the one who answered (its user would still answer a dead call).

### J10. The short kind of frame once more, then the long one (2026-12-27, the author; its order replaced by J13)
**Decision** (LINK-1.1): a call, an answer, a question, a receipt or a goodbye without a reply is said again in the first kind; the third time in the second kind; then by turns. Where the partner was last heard
in the second kind, one try in the first is enough.
**Why**: run 64, 20 dB over the noise: what was lost met the other side's sound, and the repeat took 6 s for 2.
**Price**, taken knowingly by the author, for every frame, the call too: where only the long kind passes, it comes a try later. In `link_sim kinds 3000` a call amid a walk that never stops takes
48 s (31 before), amid an echo 40 (22); one side in an echo and the other walking, 95.4 % of the pictures arrive (97.3). Where nothing disturbs, nothing changes.
**Rejected for now**: one try in the short kind for the call only, two within a link.
**Evidence**: `link_sim kinds` and `stress`: VERSIONS, LINK-1.1.

### J11. Not over what is not heard yet (2026-12-27, the author)
**Decision** (LINK-1.2): (1) the short room block is told up to 2 s after its end, the other frames within 0.7: the wait for a reply and the silence while one is being heard count that. (2) A receiver
more than 0.5 s behind the sound says nothing until it has caught up, 30 s at the most; the log says what held it. (3) The last few packets of an object that came and said nothing new are not
a failure of their step.
**Why**: run 64: 5 collisions in 51 transmissions, 3 of them with the PC up to 15 s behind, one a question said into the end of a slow receipt; and 12 kB by narrow-qpsk in 107 s instead of 27.
**From others**: Mercury does not answer a frame decoded too late. Ours is answered, but not before the rest is heard: a late reply still saves the partner's question.
**Rejected**: timers for the caller only (Mercury): it would slow a talk; 4 spare packets instead of 1: +3 s for the last packets of every object, and GF(256) is to do it for nothing.
**Price**: none found. A phone that never catches up speaks 30 s late.
**Evidence**: `link_sim late 3000`, a talk of 5 minutes with a picture and 8 texts. Amid motion: 3.2 collisions (17.6 before), the last text after 103 s (255), links lost 0.2 % (2.0); with a computer up to
15 s behind besides: 3.8 (22.0), 128 s (329), 0.4 % (9.4). On a good channel 1.0 (1.4); up to 15 s behind 2.3 (4.9). `kinds`, `texts` and `stress 6000`: no worse, 0 faults. (3) alone: unit tests only.

### J12. The audible frame's symbols half as long (2026-12-27, the author)
**Decision** (LINK-3.0, TX-32 / RX-64): room-qpsk-x7 is 8 symbols of 160 + 20 ms in place of 4 of 320 + 20: ultra-qpsk-x7's signal, not shifted up. The same bits, copies and pilots, 1.44 s for 1.36.
**Why**: the author saw the link's frames fall apart in movement. In 320 ms a hand's Doppler (20 cm/s, 2.5 kHz: 1.5 Hz) is half of a carrier's 3.1 Hz. Simulated in the author's room, frames heard at
20 cm/s: 18 of 24 before, 24 of 24 now; at 50 cm/s 0 and 17 of 24. In white noise it needs 1 dB less.
**Rejected**: symbols of 80 ms: better at 50 cm/s (24 of 24), but in the room of the longest echo 2 of 12 still and 4 of 12 at 20 cm/s, where 160 ms has all. **A walk** (1 m/s) no shape of it passes: the
short room block does.
**Price**: a second detector for the audible band (0.3 % of a core); stations of LINK-2 hear a call in the short room block alone, and are told of the version.
**Evidence**: DESIGN E90, simulated only.

### J13. A third kind of frame between the two: room-fsk16 (2026-12-27, the author)
**Decision** (LINK-3.0, TX-33 / RX-65): the short room block of SF 4 (16 tones hopping over 4 groups, the echo of the next 3 symbols added), 2.5 s. A frame without a reply goes again in it, then in
room-fsk64's (5.5 s), then by turns in these two. Who hears the partner in a slower kind begins in it, and comes down one kind at a time.
**Why**: J10 said a frame twice in the kind that a movement destroys, and then took 5.5 s. 16 tones pass every speed to 1 m/s, by ultrasound too, where ultra-qpsk-x7 is lost from 6 cm/s.
**Simulated** (`link_sim`): amid a motion that never stops a link is made in 25 s (50 with J10), a picture with a third of the time each in quiet, echo and motion 68 s (80); a talk amid motion
(`late`): 1.05 collisions (3.2), the last text after 42 s (103). On a good channel nothing changes.
**Price**: room-fsk16 needs 6 dB more signal than room-fsk64 and fails in the longest echo, so there the third try is the first that passes, as before; the receiver looks for one more block at SF 4: M-FSK's listening
takes 1.4 % of a PC's core for 0.8 (audible band, noise only).
**Rejected**: 32 tones (3.5 s, 3 dB better than 16): a longer second try, and the third kind is there for a weak signal.
**Evidence**: DESIGN E90, `link_sim stress 6000`: 0 faults; simulated only.

### J14. A call given up amid its sound (2026-12-27, the author)
**Decision** (LINK-3.1, no frame changed): the sound is cut at once as before, but the goodbye, when it goes in the kind of frame that was cut, begins when that frame would have ended (1.4 s at most).
A call of the session of the last goodbye heard does not ring.
**Why**: a call is read from about 60 % of its sound. The receiver that read it heard no other frame of that kind before the call's full length was over, so a goodbye inside it was lost and the card stayed
on (`LinkTest.aCallGivenUp` failed by chance). A long call (room-fsk64, 5.5 s) cut at 3 or 5 s was told after the goodbye and rang anew.
**Rejected**: to wait for the end of every kind of frame, 5.5 s: the receiver tells the kinds apart, and the second rule cures the order.
**Evidence**: `phonon-api` link::tests::a_call_cut_in_the_middle, 11 cuts in the three kinds: 4 failed before, none now; `link_sim stress 20000`: 0 faults.

### J15. The receiver tells a movement, and has steps for it (2026-12-27, the author)
**Decision** (LINK-4.0): the receiver measures how fast the channel changes in every OFDM block and room-qpsk-x7 frame. Two of three over 1.4 rad/s: the phone moves. Then the partner is told steps for that,
room-firm-qpsk (257 bytes/s) or room-move-qpsk (727), over the two slowest, chosen by the frames' SNR and by what comes; three still ones in a row bring the ordinary steps back. The receipt says it in two bits of the
step's byte that were 0: the frame is no longer.
**Why**: amid a hand's movement a data block's SNR is told 10-20 dB too low though the noise is the same, so the link fell to room-fsk64 and room-qpsk-x3 (6 and 50 bytes/s) and stayed. The author asked
whether the receiver can tell movement, echo, a weak signal and noise apart, and choose by it.
**What can be told and what not**: movement, yes. A weak signal: the SNR, as before. A LONG ECHO, not reliably (27 of 48 blocks, 20 of 131 false in other rooms): not told. Loud noise against a weak
signal: not measured, and the cure is the same. The two bits over the movement's are left for these.
**Rules that came of the measurements**: radians a second, not a symbol (the first measure was 13 % false: its limit was another one for each modem); the early sound counts too (beside the speaker there is hardly a tail);
a band that is all noise says nothing (a fast hand looked still by it).
**Rejected**: choosing by the partner's word (the one who hears knows more); by ultrasound (its movement steps are the slowest ones already; its measure is not checked): nothing is told there, nor by radio.
**Evidence**: DESIGN E92; `link::tests::a_phone_that_moves_gets_steps_of_its_own`, `link_ear::tests::a_hand_is_heard` (with sound); simulated only.

### J16. A burst lost whole is news too; no second receipt; the whole band from the start (2026-12-27, the author)
**Decision** (LINK-4.1, no frame changed): (1) amid a movement a burst of which nothing came brings the steps for movement, then the next one down to room-qpsk-x3; a step that brought nothing waits twice as long
each time. (2) What is decoded after the partner's ask was answered is kept for the next receipt. (3) Our receipt counts as unheard when the ask's silence began 2.5 s before its end (1.0 before). (4) By a frame's SNR
alone air-qpsk is named 5 dB sooner, unless that frame says that the channel moves.
**Why**: run 66, the first live link of LINK-4.0: a phone swung by hand said "moving" and "step 5" (16QAM) five times on, for a burst without one readable block chose nothing. Two receipts sounded over the partner's
next burst, 17 s late. room-fsk64 (6 s a frame) was taken for a receipt that had been heard. And the link began with room-qpsk where air-qpsk passed (the author: do not begin with the narrow ones).
**Cost**: at 9 dB a still phone's 21 kB in the worst tenth 135 s for 125, 5 kB 52 for 41: air-qpsk tried for nothing. In a hand all the time at 25 dB 75 s for 71.
**Rejected**: sooner for every step and with no look at the movement (a phone in a hand: 87 s for 71; and room-qpsk did not pass live at 6-8 dB); a burst of another packet size that brought nothing counted as a failure
(no gain); a "wait, decoding" frame said unasked (nobody knows then that the partner listens): as the answer to an ask it stays an idea (ROADMAP 1).
**Evidence**: DESIGN E93; `link::tests::a_burst_lost_whole_amid_a_movement`, `a_burst_told_after_its_ask_has_no_second_receipt`, `the_whole_band_is_begun_sooner`. The faults are live, the cure is simulated only.

### J17. A picture's lost packets go again themselves (2026-12-28, the author saw the picture stand still)
**Decision** (LINK-4.2, no frame changed): after a receipt a picture's next burst begins with the source packets its map says are lost (`link::lost_again`), not with new repair packets; until now only with those of the caption and the preview.
**Why**: run 66, the author: a picture that lost frames does not grow, it is drawn at the end. A repair packet is worth as much to the fountain decoder, but shows nothing until as many have come as are missing; a source packet shows its rows at once.
**Cost**: none where the map names each packet (up to 104). A cell of a larger picture is several packets, and those the partner has already go for nothing: so only when the receipt's count says that these are a tenth at most, else as before.
In practice whole blocks are lost, which a map tells well; single packets lost here and there in a large picture still bring repair packets, and it stands still as before.
**Evidence**: `link::tests::a_picture_grows_on_after_a_loss` (fails without it), `the_first_packets_again`. Not tried live.

### J18. Longer texts at a good SNR go by air-qpsk; what is sent once more is told (2026-12-29, the author)
**Decision** (LINK-4.3, no frame changed):
1. Through the air, to a still partner that names step 4 or more and was heard lately, a text longer than one frame (18 letters) goes as an object by air-qpsk, never denser. Before, up to 72 letters went in frames of 2.0 s for each 18. What fits one frame goes in it as before, by the sturdy QPSK (the author).
2. Such a burst takes one block of 8-16 codewords (0.8-1.4 s) when the words fit, for 24 (2.05 s).
3. After a burst of words that did not come, the old way: frames, or a sturdier step.
4. An object that is whole here and that the partner's user sends again is told to the app ("again"): it stands in the talk at its new place too. A question after a lost receipt looks alike, so it counts only when the partner has gone on to something else or has heard that receipt.
**Why**: the author, run 71: air-16qam came whole across the room with the short start. And a picture sent twice was shown twice by its sender only.
**Measured** (DESIGN E105): a text of one block from the tap to "delivered" 4.9 s; one frame of 18 letters takes 6.2 s, and each further 18 letters a frame more. Of the 4.9 the receipt is 2.0 and the pauses about 1.6.
**Price**: a block of 8 needs up to 3 dB more than one of 24 in echoes; 4 codewords or fewer lost everything in a measured room, so none are used. Two receipts lost in a row can still pass for a repeat: 13 of 15,000 harsh sessions, a line too many.
**Evidence**: `link::tests::words_go_by_air_qpsk`, `sent_once_more`; `link_sim stress 15000`; `LinkTest.theSamePictureAgain`. Not tried live.

### J19. The first step by the best of the last frames, not by the last one (2026-12-29, the author)

**Why**: run 72: frames at 7.2, 6.5 and 3.2 dB, the last beside a noise; step 0 was told, and a picture began with one room-fsk64 packet, 17.8 s.
**Decision** (LINK-4.4, no frame changed): before any data the step is told by the best SNR of the last 3 frames, none older than 60 s. Amid a movement
the last one alone, as before.
**Checked**: `link_sim room ... noises` (a few words, then an object; 1 frame in 5 reads 3-9 dB less), 1500 sessions a row, seconds, median / 90 %:

| | 9 dB | 12 | 16 | 25 |
|---|---|---|---|---|
| 2 kB, before | 21 / 43 | 21 / 42 | 12 / 22 | 12 / 21 |
| 2 kB, now | 21 / 36 | 21 / 27 | 12 / 21 | 12 / 12 |
| 14 kB, before | 80 / 104 | 56 / 77 | 22 / 30 | 22 / 30 |
| 14 kB, now | 80 / 104 | 56 / 74 | 22 / 30 | 22 / 22 |

Without noises, at rest and in a hand: the same. **Not helped**: an object sent when only the call was heard (one frame, nothing to choose from).

### J20. A phone that moves: the faster step is tried, not only told by a frame's SNR (2026-12-30, the night's work the author allowed)

**Why**: a room's echo lets a frame read no more than 10-13 dB; room-move-qpsk is told from 12.6 on. In a hand a picture went by room-firm-qpsk to its
end, as long at 16 dB as at 12. A still phone has such a try (J3's step 5), one that moves had none.
**Decision** (LINK-4.5, no frame changed; the receiving side alone): after a burst at the slower step that came whole the faster one is told, if the last frame read at
least 9.6 dB and the rest goes sooner by more than a wrong try costs. The faster one stays while it brings more than the slower would.
**Checked**: `link_sim room 150 ... held` (a frame reads 12.5 dB at most there), seconds, median / 90 %, a hand that moves all the time:

| | 9 dB | 12 | 16 | 25 |
|---|---|---|---|---|
| 21 kB, before | 138 / 161 | 118 / 120 | 118 / 120 | 76 / 99 |
| 21 kB, now | 139 / 164 | 118 / 133 | 79 / 118 | 76 / 85 |
| 60 kB, before | 348 / 405 | 292 / 294 | 292 / 294 | 151 / 179 |
| 60 kB, now | 347 / 411 | 292 / 307 | 159 / 294 | 150 / 159 |

At rest: the same to the second. `stress`: 8000 sessions on new seeds, 0 faults. **Price**: up to 1 % at 9 dB, and at 12 dB the slowest tenth 4-11 % longer: a try that fails.
**Open**: live, a picture with the phone in a moving hand.

### J21. A receipt waits for the end of the transmission, and for a block that may follow not half a block (2026-12-30, run 74)

**Why**: run 74, 35 minutes, everything delivered; two receipts at the wrong time. (1) A picture's last block was told, the receipt said "53 of 144 missing"; a second
later the end of the transmission, whose processing goes over the blocks again, brought the rest, and the receipt "whole" sounded over 20 s of packets nobody needed.
(2) After a room-fsk64 block that does not say how many there are, one and a half blocks were waited for the next: 9 s of silence too many.
**Decision** (LINK-4.5, `link_ear.rs`, no frame changed): with packets missing after an OFDM burst's last block its end is waited for, 1 s at most; the next M-FSK block for one block
and 2 s at most.
**Checked**: run 74's recording through the new ear: one receipt, "whole", 0.5 s after the end; `link_audio session`, 4 channels, old and new: 40 of 40 delivered each, medians the same or
2.6 s less.

### J22. A message has a life: not sent after 6 tries, words go without the question (2026-12-30, the author)

**Why**: a message nobody answered for waited silently and went at some later link, when it might mean nothing any more; and after two quiet minutes a text was asked for first, 4-5 s for nothing.
**Decision** (LINK-5.0): 6 asks in a row without an answer (or 6 receipts with nothing new) make the message "not sent", with a button "Send again": the same number, so it is never there twice, and what
came of a picture stays. The partner's user decides nothing, ours does. Words through the air go at once, however long the silence was.
**Left as it was**: a text of up to 2 frames goes in frames after a silence: they never asked, and stand more than air-qpsk (not compared by the simulator). **Rejected**: the question kept on a weak
channel only (nobody knows after a silence that it is weak).
**Cost**: where the channel got much worse meanwhile a text is a little later (300 B at 5 dB: 54.0 s for 50.5 in the mean).
**Checked**: `link_sim silence 600`, words 200 and 500 s after a file, 24 cases: the mean better in 21, the median 9.6 -> 4.8 s at 16 dB and 12.9 -> 8.2 at 10 dB; `stress 8000`: 0 faults;
`LinkTest.sentAgain`, `aPartnerGone`. Not live yet.

### J23. A chat as in a messenger: either may delete, a place for what comes later, the station answers for itself (2026-12-30, the author; run 74's notes)

**Decision** (LINK-5.0, marks 6, 7, 8, 14; `closes` in the call and the answer; no bytes more on air):
- either partner may take away any message, or the whole talk, here or for both ("as in Telegram"); the tick for both is off at first, the whole talk's button waits 5 s. Such a request waits for the next link. What is
  deleted leaves the talk's file too. For a group, when there are groups: only its admin;
- words go before a picture, so the receiver is told the picture's place first and keeps it; whole out of sight, an arrow leads to it;
- `/signal`: the partner's program says how it hears us, its user does nothing;
- when a silent link closes is each user's setting (5, 15, 30, 60 minutes, never); the shorter holds.
**Rejected**: a receiver that puts the picture where its first packet came (the order is the sender's to know); a right to delete only one's own (the author).
**Checked**: `LinkTest.awayForBoth`, `aPlaceForWhatComesLater`; `link::tests::a_silent_link_closes_when_its_users_want`; `LinkScreenTest.choosingClearingCommands` and its pictures. Not live yet.
**After run 75** (the author): what is deleted at the partner's too stays here, marked "deleting…", until its receipt; the whole chat likewise.

### J25. `/test`: the channel tried both ways (2026-12-30, the author)

**Decision** (LINK-5.0, mark 8's words, no new frame): one probe block for each step, each with its own receipt, from below the present step up; the listener's codewords are the measure, for so few words are whole from one
codeword of eight. The sender goes on while the partner names no slower step than the probe's.
**Rejected**: one transmission with a block at each step (a third of the time, but a sequence of modems that no receiver of ours follows without changes, and a new kind of receipt).
**Cost**: 78-91 s in the simulation with 1 s before each transmission, not the 20-40 s that were first said.
**Found by it**: a longer text in one block of a slow modem (room-qpsk-x3, M-FSK) arrived without its words: its header does not say "a file" before the end. The words are now read whatever the header said.
**Checked**: `a_test_of_the_channel` 6 of 6 (one side 12 dB weaker: 5 and 2 are found every time), `a_probe_goes_once`, `LinkTest.aTestOfTheChannel`. Not live yet.

### J26. Whose turn it is, said in one place (2026-12-30, the author: a fundamental cure, not another symptom)

**Why**: the logs of 16 live links laid over each other: both spoke at once 6 times (and twice within the clocks' error). 3 were a second receipt for one transmission (run 64, 74, 75: "missing all", 0.6 s later whole; the
partner's text was lost under it), 2 our next words after a late answer to our question before the last (run 64), 1 two answers to one transmission (run 58, not explained). J11, J16 and J21 had each closed one way to it: whose
turn it was followed from timers and flags set in dozens of places.
**Decision** (LINK-5.1, no frame changed): (1) the station holds until when the turn is the partner's (`theirs`), and `due` obeys it. (2) One rule for news: of a sound that ended before our last transmission began they are taken in,
and are no turn of ours; an object told of since has no second receipt. (3) The receipt waits for the end of the transmission also when nothing was decoded, 1 s at most (J21 did so only for a part). (4) `link_sim`
brings lost packets late, and a second receipt with nothing heard in between is a fault there: the old rules had 30 in 6000 sessions.
**Cost**: up to 1 s more after a burst of which nothing came; now and then one wait for an answer more.
**Left**: two users who send within the same second (the start of room-qpsk-x7 is noticed only when it is decoded: ROADMAP, "After run 64", 2), and a receipt that is lost. The random wait is for them.
**Rejected**: silence while any sound is heard: a room's noise would hold the link.
**Checked**: `stress 60000`: answered twice 313 -> 0, both at once 91,546 -> 77,848, delivered 99,403 -> 99,621, links lost 18,530 -> 18,586; `late`, `texts`, `room`: the same or a little less; `link_audio session`, 4 channels of 8:
the same to the second; run 75's recording through the new ear: one receipt, "whole"; `one_reply_for_one_transmission`, `an_answer_to_an_earlier_question_gives_no_turn`. Tool: `python/tools/link_logs.py`.

### J27. The call: "it rings", then silence (2026-12-30, the author)

**Why**: the caller knew nothing until somebody tapped: up to 8 calls, each with 9 s of silence after it for the tap, one to two minutes of sound in a room; a tap just as the next call began waited for its end. Whether the partner's
device had heard the call at all, nobody saw.
**Decision** (LINK-2.0): (1) the device called says "it rings" by itself (frame 7, with its name), and the caller is silent from then on: the answer may come at any moment, in 120 s. (2) Not heard: 2 calls more by itself, each in
the next kind of frame, then silence and the button "Call again" (the author's idea). (3) By radio one call for one tap, and never a word without a hand. (4) A setting, on by default (the author's condition): "Say that it rings".
The last call says that it is the last, so with the setting off an answer still goes at once after it; the caller reads "No answer yet", not "not heard". (5) To "anybody" the word goes up to 3 s later, by chance.
(6) An unconfirmed answer is said 5 times, not 3: no call of the caller's brings another chance now (with 3: 3 % fewer messages delivered).
`kind` and "last" share a base-5 digit of the call's byte: no byte more on air.
**The number**: LINK_VERSION grows with published releases only (the author): 2 is the next release's, and holds what the builds since v0.7.0 had counted as 2-5.
**Cost**: with the setting off, or by radio, a call nobody heard is not repeated without a tap; two who call each other at the same time meet a little more often; a call given up is told up to 2 s later (it lets "it rings" end).
**Rejected**: the word also by radio (a transmitter keyed with nobody at it); the wait for the tap kept beside it.
**Checked**: `link_sim stress 3000`, the app's pause, before -> after: delivered 4876 -> 4951, linked 2477 -> 2550, 90 % linked through the air in 102 -> 73 s, both at once before the link 1633 -> 1849 (mostly two who call each
other); 0 faults. `a_call_that_rings_is_said_once`, `an_answer_waits_for_the_next_call`, with sound `a_call_given_up`, `a_call_cut_in_the_middle` (phonon-api), the vectors `link_frame_call`, `_answer`, `_rings`. Simulated only: not live yet.

### J28. In a link the receiver looks for the partner alone (2026-12-30, the author)

**Why**: a linked station knows its band, its frames and its steps, and still looked for every modem in both bands, and for SSTV. Each search is work and false starts, and somebody else's transmission held the receiver while the partner spoke.
**Decision** (RX-84, `stream::Seek`): one receiver with a list of what to look for, not a receiver for each kind of link: the code stays one. Linked: the session's band, its frames, its steps, nobody else's transmissions; SSTV off.
Our call goes out: frames alone. The front ends of both bands go on, so the time stays exact; a detector that slept begins anew.
**Without a link** (`link::Waits`): the user says which. The Receive tab: everything, and a call can come and be answered. The Link tab's "Wait for a call": calls alone, in all three ways, or in the one chosen in the
link's settings (less work, and a call made another way is not heard). A call that rings changes nothing of it: our user has agreed to nothing yet.
**One tab listens at a time**: there is one microphone and one receiver, and a Receive tab that is silently deaf to pictures would mislead. The other tab's button asks: stop it and go on here; a link is ended with its goodbye.
An answered call needs no question: the answer is the consent.
**Rejected**: everything in the Link tab too, as it was: the tab is there for calls.
**Cost**: during a link another's transmission, SSTV, and a call in the other band are not received. Headers are read as before: the partner chooses its step for every burst.
**Checked**: `a_link_looks_for_its_own_sound`, `a_stranger_amid_a_link`; in the app `oneTabListens`, `whoListens`.

### J29. The receipt "all of it is here" in half the time (2026-12-30, the author)

**Why**: the commonest frame of a talk says 5 bytes in the block of 24.
**Decision** (LINK-2.0, LINK.md 3): 8 bytes in the same code; its known zeros are not sent, and the receiver takes them for certain. Looked for by a linked station all the time: at first only while an object of ours was open, and the receipt of a text
sent beside the partner's picture was missed.
**On trial**: QPSK's in 5 symbols (0.9 s) or 4 (0.72 s), by a setting; the live test decides, by air and by ultrasound apart, and the other one goes.
**Evidence** (DESIGN E110): no loss with M-FSK and with 5 symbols; 4 cost 0.5-1 dB.
**Rejected for now**: shorter headers in a link (ROADMAP 6), 1-3 % of a long burst.

### J30. Shorter silence between two turns (2026-12-30, the author)

**Why**: through the air 1.1-1.3 s of silence at every change of the turn (DESIGN E111).
**Decision** (LINK-2.0): the pause 0.2 s, not 0.5, through the air and by ultrasound; a new shortest place in the table of pauses. Through the air alone: 0.1 s of silence before our sound, not 0.3 (0.2 before a modem with a pilot), and 0.2 s of our own deafness after it, not 0.4: our sound
is 20 dB down before the speaker is told quiet. By ultrasound it is so 0.2 s after: nothing more is cut there. By radio nothing: the radios switch slowly.
**Rejected**: 0.1 s before a modem with a pilot: air-qpsk lost 0.8 dB in movement.
**Not known**: whether a phone's speaker swallows the start after so short a silence; a live test.
**Checked**: `a_reply_is_not_lost_in_our_own_deafness`; `link_sim`, E111.

### J31. By radio the link is keyed by the sound, not by a hand (2026-12-30, the author)

**Why**: a button for every frame is no way to talk.
**Decision**: "PTT by hand" is gone from the link, with its banner and its waits. By a cable the radio is keyed by VOX (a tone first) or by the interface's own detector of sound (AIOC); by the interface's COM port later (ROADMAP). A radio beside the
speaker: one-way transmissions only, there the hand presses once.

### J32. By ultrasound a frame is told as soon as it ends (2026-12-30, the author)

**Problem**: the receiver holds the ultrasonic band back by ~1.2 s, for the follower of the 17.2 kHz tone reads the movement from what comes after as
well as before. A frame was told 1.25 s after its end, through the air 0.1 s, and the link was silent meanwhile.

**Decision** (RX-85; nothing on air changes):
1. The M-FSK blocks, frames and data, are read from the band as it comes, without the follower (`Downconverter::plain`): they read energies, not
   phases, and their own search finds a walk's shift.
2. The repeated QPSK does need the follower. When the tone is gone, a **copy** of the front end and of the detector is given silence and reads the frame
   now; the receiver itself goes on as if nothing was. Only the link's frames, only while a link is waited for or on, only when the frame would be over
   by now, and each once.

**Why a copy**: ending the receiver itself at the tone's end lost 1 frame in 42 here and there amid a movement (the tone fades for a moment).

**Price**: ~50 ms of a PC's core at each end of a tone; on the phone not measured. Weaker than about -4 dB the tone's end is not told from the noise: such a
frame comes as before, so the link's waits stay as they were. The end of a data burst (OFDM) is still told ~1 s late.

**Evidence**: DESIGN E112, `stream_mfsk::tests::a_frame_by_ultrasound_is_told_as_soon_as_it_ends`. Simulated only.

### J33. What a talk in a room at a distance taught (2026-12-30, the author)

Run 76, 16 minutes by air, the phone carried away and turned down. Nothing on air changes (LINK-2.1).
1. **A picture went at 16QAM where the channel had 5-12 dB**: 21 s for nothing. The step told was that of the messages side by side; those from afar came by room-bpsk, near the most this modem can tell, which is no news of faster
   steps. Decision: when the partner's frames are quieter by more than 4 dB, the blocks heard before count by as much less. Only frames of the first kind are compared: a hopping one reads ~10 dB less of the same channel.
2. **The PC answered in slow frames though the phone heard it at 13 dB** (the author): a reply went in the kind of the question. Decision: in the kind of our last receipt when the partner simply went on after it, if that is shorter. Only for 30 s:
   trusted for good, it cost 0.3 % of the messages on channels that fade (`link_sim stress`), for those fade both ways.
3. **A receipt sounded over the end of a burst**: of three blocks of room-qpsk-x3 the second was not heard, and an M-FSK block does not say how many follow. The receiver knows: the partner sends as many as it was told are missing. It waits for them, 5 s at most.
4. An edited message shows one tick until the partner has the new words.
**Rejected**: a trial burst for shorter pictures too (over 2 or 2.5 short bursts, not 3): `link_sim room` 6, 20 and 40 kB: nothing gained, up to 16 s lost.
**Evidence**: DESIGN E113; `what_was_heard_side_by_side_is_out_of_date` (the log's numbers: 16QAM to the end before, room-qpsk now), `a_reply_goes_in_the_kind_that_is_heard_there`, `a_lost_block_is_not_the_end`.

### J34. What two talks by air taught: the step follows the frames; `/ping` (2026-12-30, the author)

Runs 78 (the phone at a low volume) and 79 (side by side). Nothing on air changes (LINK-2.2).
1. **70 s for one text**: air-qpsk was told four times in a row at frames of -3 dB. The level kept beside a block was of a frame 4 minutes older, the best of three frames hid the fall, and an ask changed nothing. Decision: levels of the last minute only, the best of two; the
   step told goes down with the frames, and up again with them.
2. **1024QAM after 64QAM at 39 dB** cost a burst of 256QAM first. Decision: at once with 3 dB in hand over its 35.1 dB on the frames' scale (whole at 36, half lost at 32). Through the air alone: a radio distorts, and no run has shown it there.
3. **1024QAM told on after it lost half** of a burst. Decision: a step stays only while it brings more than the one before.
4. **Slow frames after fast data**: a whole burst of room-qpsk-x3, then 5.5 s a text. Decision: data over the slowest step that came bring back the first kind of frame; it is 6 dB sturdier than any of those.
5. **A reply in the slowest kind for 4 s too many**: 34 s since our receipt, all of them the partner's own repeats, 30 allowed. Decision: 8 s more for each kind that it tried before.
6. `/ping` (the author: "a very quick check whether there is a channel at all"): [LINK.md](LINK.md) 11.
7. The receipt "all of it is here" by QPSK (J29) has one length for each kind of link, no setting (the author, after runs 78-80): 0.72 s through the air (10 of 10 heard), 0.9 s by ultrasound (18 of 21 heard, down to -5.4 dB; 0.72 s was not tried there); by radio M-FSK's 0.69 s as before.
**Evidence**: DESIGN E114; tests `the_step_told_follows_the_frames`, `the_densest_step_needs_much_or_a_proof`, `data_that_came_bring_back_the_short_frames`, `a_ping_asks_and_the_link_stays`.

### J35. What a talk by ultrasound between two rooms taught (2026-12-31, the author)

Run 80: the laptop hears the phone at 5-8 dB, the phone hears the laptop at -6 .. -8. Nothing on air changes (LINK-2.2).
1. **Receipts not heard, again and again, 30-70 s each**: the kind of a receipt was chosen by how the partner is heard, and that one was not heard was forgotten with the next exchange. Decision: such a kind is left alone for 8 exchanges, then twice as many. A receipt lost costs 15-60 s, the longer
   kind 0.3-2 s.
2. **The same step failed twice within two minutes**, each time a text of one block. One lost block may be bad luck (run 56) and is forgotten after the next burst. Decision: the second time it counts as a failure.
3. **Back in the room, 14 dB, and room-bpsk was told**: eight blocks at 5 dB outvoted three. A fall was noticed (J33), a rise was not. Decision: two bursts in a row more than 4 dB better, and blocks of over a minute ago go.
4. **21 packets of 273 in a burst of their own**, 11 s (the author). Decision: a burst may last 10 s longer than its 45 when the object is whole then. Both sides reckon a burst's length so.
**Left as it is**: the step told lives for up to 120 s though the phone may be in another room by then (a message lost, ~13 s; asking first would cost every message 3-4 s); who only sends does not say how it hears (`/ping` brings that); by ultrasound there are no steps for a phone that moves.
**Evidence**: DESIGN E114; tests `a_kind_that_was_not_heard_is_left_alone`, `a_lone_block_lost_twice_is_a_failure`, `a_channel_that_got_better_is_believed`, `a_short_tail_goes_with_its_burst`.

### J36. A picture sent once more; the waterfall in a link (2026-12-31, the author)

Run 81: two links, the phone and the laptop at opposite ends of a room. Nothing on air changes (LINK-2.3).
1. **Slow frames after a picture sent twice**: only the last 4 whole objects are remembered (16-bit ids), so the PC answered the partner's question with "nothing", the picture came, and the PC took that for a receipt not heard: room-fsk16 next. In that room its tones are drowned by the
   far wall's echo; the partner, answering in the same kind, lost its goodbye (13 s). Decision: a receipt counts as not heard only if it said "all of it is here". **Rejected**: to remember more ids (a new object with an old one's id would never come).
2. **The waterfall of a link by radio or by ultrasound shows the link's band alone** (400-2625 Hz; 17.4-20.4 kHz; with a margin) from the call to the end, with the setting Auto (the author: the band is known and does not change). By air as before: its frames take 2 kHz, its data 20. The band
   is the union of the ladder's modems and the frames, from the core (`LinkView::band`).
**Evidence**: tests `what_we_said_we_lack_comes_and_our_frames_stay_short`, `aLinksBandStaysToItsEnd`.

### J24. 1024QAM in the link by radio and air (2026-12-30, the author)

**Decision** (LINK-5.0): narrow-1024qam after 256QAM by radio, air-1024qam (step 10) by air, told only after a burst of 256QAM came. Their thresholds: narrow-1024qam measured, 22.5 dB; air-1024qam's 28.0 dB is
wide-room-1024qam's, its own is not measured.
**Checked**: `link_audio session`, 400 kB at 36 and 42 dB: 104.7 -> 98.7 s; 40 kB at 16 and 34 dB the same as before. By a real radio not tried.

## Superseded

### B8. Custom band `@LO-HI` (superseded by B15, 2026-12-10)
**Was**: an OFDM data modem name could end in `@LO-HI` (Hz, 100 Hz steps, width >= 500,
containing 1000-2000 Hz); the modem kept its profile on the carriers inside the band, and
the band travelled in header bytes 16 / 17. Why then: a radio with a narrow filter, a noisy
part of the spectrum. Rejected then: subband puncturing with a mask (Wi-Fi 7): one-way, the
sender cannot know the receiver's noise.
**Why superseded**: B15 gave every profile every modulation, and the apps will offer the
channel and the density as two choices (ROADMAP 1); a third free choice made that harder and
the code branchier (header, header kind, postamble kind, robust preview, apps, CLI) for a
case no recording used (0 of 171 live, 0 of 240 simulated transmissions). Bytes 16 / 17 are
now reserved, 0 when sent; a header with anything else there is refused as garbage (RX-20).
The header is tidied before the release (B15), the bytes may then go.

### A10. License GPL-3.0-or-later (2026-11-29; superseded by A11, 2026-12-09)
**Was**: GPL-3.0-or-later for everything. Why then: no closed copies: anyone who distributes a
modified Phonon must publish its source. Cost then: every dependency GPL-compatible (LGPL
allowed). v0.3.0-beta and v0.3.1-beta were released under it.
**Why superseded**: it kept Phonon out of closed programs and devices; the author wants wider
use with improvements still coming back (A11).

### A4. Python reference first, a native core later (superseded by A7, then H1)
**Was**: the protocol is developed in Python (numpy / scipy); Android runs the same Python
via Chaquopy for testing; a C / C++ / Rust core comes after the format freeze. Changed
2026-11-28: Rust, started before the freeze (core plan 2, 11: history/core-plan-2026-11.md). Cost then: the phone was slow
(analog decoding, LDPC of dense modes); the Python receiver was the reference. The last
Chaquopy build is the tag `android-chaquopy-last`.

### A7. The Rust core ported to equal the Python reference (2026-11-28; superseded by H1)
**Was**: every module is ported to `core/` with the same steps and the same order of tries as
the Python reference, and is accepted only when `tests/test_core.py` shows it equal on the
same input: bit for bit for anything on air (vectors), to float rounding for signals, event
by event for the receivers (simulated channels and live recordings). Python stays the place
for experiments; the core never gets a feature Python lacks. Why: two implementations that
agree are the best test of both, and the apps can then move to the core without a behaviour
change. Details that followed: the receiver's states were shared (`Rc<RefCell>`) because
Python's RxMemory hands out the same object the live session holds; zlib on the C library;
the analog picture <-> planes steps only close (the last two still hold, see H1). Cost:
every receiver change made twice. Rejected then: a free rewrite tested only by round trips.
**Why superseded**: H1 (2026-11-30): event parity locked in the prototype's design.

### Earlier choices
- 4-FSK 250 baud header (v2): died in rooms -> robust hopping header (C2).
- Chirp-pair preamble: siren-like, offset-sensitive -> Costas + blip (C1).
- acoustic-\* and wide-\* profiles -> air (B3).
- DCT analog narrow-analog / air-analog -> air-scan-analog (F1), renamed air-analog (F3).
- fsk4 as the default modem -> narrow-bpsk (2026-11-26).
- Air pilot at 6 kHz -> 7 kHz (B9).
- Size limits by modem speed -> protocol limits + a long-airtime warning (E7).
- Flooding min-sum LDPC decoder (factor 0.75) -> layered (D1).
