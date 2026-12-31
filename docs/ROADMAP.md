# Roadmap

**What**: what is being done now, what the 1.0 release waits for, what comes after, the
ideas to research, and what was studied and not adopted. Only OPEN items. **Read** when
choosing the next step. **Not here**: what is done (git history, [DECISIONS.md](DECISIONS.md),
[VERSIONS.md](VERSIONS.md)); the details and the author's decisions behind each item are in
the snapshot [history/roadmap-2026-12-04.md](history/roadmap-2026-12-04.md), cited as
"snapshot N". A numbered reference "ROADMAP N" (e.g. "ROADMAP 21", "ROADMAP 24.3") in the code
or in other docs means item N of that snapshot.

Updated 2026-12-14. A finding on the side of a step goes in here, not into the step
(RULES 3). An item is removed when done; its record lives in DECISIONS / VERSIONS / git.

## 1. Now (agreed with the author 2026-12-09)

Bugs first, then new modems; small features in any order between the big steps; the items
under "Lower priority" wait. Each step: a design, the author's yes, then code (RULES 3).

**Stage 1, bugs** (in this order; details in section 4)
1. **Loopback input**: code done 2026-12-09 (input "Loopback: default output (follows
   Windows)"; a missing saved input records the default microphone and says so; the input
   really used in the listening status; the list's error logged). Left: the author's live
   check (switch Windows' output while listening; a named output unplugged must stop with
   an error), then the phone's input routing on the S23+.
2. **SSTV recordings**: first ones 2026-12-09 (HARDWARE_TESTS run 22: two Scottie S2 on 80 m).
   More wanted, especially a picture with its VIS on 20 m and the author's own Martin M2.
3. **SSTV `finish()`**: done 2026-12-09 (RX-16): each line timed by its own sync pulse when
   the clock wandered; a robust local line over +-8 lines (the first line's pulse, merged with
   the VIS, reads ~1.2 ms early and must not pull its neighbours); a steady clock keeps the
   old straight fit. Simulator `clock_wander`; +-1500 ppm: Martin M2 10.1 -> 23.4 dB, Robot 36
   8.7 -> 23.8 dB. Left: (a) the live picture still uses one straight fit (7-15 dB under such
   wander, the final one fixes it); (b) a clean wandering picture stays ~10 dB below a steady
   one (one pixel rate per picture, not per line); (c) check on the author's WebSDR
   recordings (bug 2): the regression corpus has no SSTV.
4. **SSTV picture not detected in HF noise**: done 2026-12-09 (RX-17): the tuning from the
   strongest tone (`tone_peak`) instead of freq(), which a WebSDR's SSB filter pulled by
   15-200 Hz: VIS read through that filter from +10 dB down to -3 dB (before: not even at
   +10 dB), tuning within 1 Hz; run 22's weak picture: VIS read, +19.9 Hz, 256 rows.
   (a) done 2026-12-09 (RX-18): the pixel band narrows with the picture's SNR (the mode's
   own from 30 dB, +-500 Hz from 10 dB down, centred on the tuning): through an SSB filter
   the mean brightness no longer falls (Martin M2 at 0 dB: -60 -> -1 of 255), PSNR at
   0-4 dB +6-8 dB; clean pictures unchanged (no noise identical, 40 dB within -0.3 dB);
   run 22's weak picture as bright as Black Cat's through a virtual cable. Next (each a
   design first): (d) Scottie S2 at 0 dB with +20 Hz stays at ~8 dB PSNR where Martin M2
   reaches 16 (something Scottie-specific); (b) a picture joined mid-way (no VIS) starts at row 0: find the line index from the
   buffer (a targeted VIS search at the ~256 possible places, the rhythm's first pulse, or
   the end). (c) done 2026-12-09 (RX-19): a picture without a VIS starts 2-7 s after it
   began (was 15-17 s at 10-20 dB): the first look 5 s after listening begins (was 20 s),
   the last 5 / 10 / 20 s of the window scored shortest first, rows from where the pulses'
   rhythm begins; pure noise still 0 starts. Next: (c2) such a picture is not found at all
   at +6 dB and below (with a VIS: down to -3 dB): `diag_novis` shows the pulse search by
   freq() fails, at +6 dB the noise narrows the pulses under the width check (0.63-0.65 of
   the sync length, 0.7 passes), at +3 dB only 2-15 of 100 pulses are found. Design first:
   a rough tuning from the strongest tone near 1200 Hz in the window, then the pulses by
   that tone's energy (`pulses(.., Some(off))`, as RX-17 did for the VIS).
5. **PC app's slow first start after an update**: measured 2026-12-09: 4.5 s to the window
   the first time after an install, 1.6 s after; 1.8 s when the files were read once
   before. So ~2.8 s is the first open of 192 freshly copied files (most likely Windows
   Defender's scan; the second read of the same 196 MB takes 0.08 s), spread over all
   of them (the core DLL 0.37 s, small jars 0.1-0.2 s each; the 56 MB of neural models
   hardly count). Agreed: no code now; fewer files (a ProGuard release build merging the
   jars) is a release item (section 2).

**Small feature done 2026-12-09: live SSTV every 0.4 s.** `PROGRESS_S` 2.0 -> 0.4. Measured
first (PC): a progress event costs 3-7 ms, the PNG ~1 ms in the core and ~5 ms to decode in
Kotlin; the cost was the new picture's VIS look (`vis_candidate`, 20-70 ms) tied to every
progress: at 0.4 s it would take 14-18 % of a core (Martin M2, Robot 36). It now has its own
2 s timer (`VIS_DURING_S`, as before): 2-4.5 % of a core (2 s refresh: ~3 %). Regression
identical. "Rows only" (the core hands only the new rows, not a PNG) is postponed: ~6 ms a
event on the PC; measure on the phone when at hand, do it only if it shows there.

**Next, design first (the author 2026-12-10): profile and modulation chosen apart.** Today a
modem is a fixed pair (`narrow-16qam`, `air-64qam`, ...): narrow stops at 16QAM, though
narrow-16qam passed every time through two FRS handhelds (HARDWARE_TESTS run 23). The author:
every profile with every modulation (narrow up to 4096QAM: a good transceiver may carry it);
for now the missing pairs as new modem ids appended to MODEM_IDS (no header change: the header
is tidied, dead bits removed, before the release); the custom band (`@LO-HI`) removed from
every modem, the UI keeping the modulation and the options under it (a UI proposal for the
author). Each new pair checked with `sweep.py` against theory. Step A done 2026-12-10 (TX-9,
DECISIONS B15: ids 32-41); step B done 2026-12-10 (RX-20: the custom band removed, DECISIONS
B8 superseded); C+D done 2026-12-10 (the choice as a tree:
the tabs Phonon / ML / SSTV / ★ stay; inside, folders, one open at a time, each remembering
its last mode, a click on a folder picking it; SSTV folders = families; Phonon folders = the
channel Radio (narrow, fsk4 first) / Room / Close (air, + lo64, analog) / Ultrasound with the
modulations inside; a setting may group Phonon by modulation instead; defaults Radio
narrow-bpsk, Room room-qpsk, Close range air-16qam, Ultrasound ultra-bpsk; times on air only for
the open folder and each closed one's mode). Waits for the author's live look (PC, phone).

**Done 2026-12-10 (DECISIONS I9): update check through GitHub releases**, as a system
notification (the author's choice; live look on the PC and the phone pending). Once a day
at start, in the background (never on the UI thread, a short timeout, no network = skipped,
an error logged), `api.github.com/repos/linux2020l/Phonon/releases/latest`: a newer tag than
the file `VERSION` shows a notice with a button opening the release page; nothing is
downloaded or installed. A setting "Notify about new versions", **on by default**; at the
first start the app asks once whether to receive such notices and says this needs network
access (each check shows GitHub the user's IP address). Android gets the INTERNET permission.
Useful once releases are tagged `vX.Y.Z` (part of the 1.0 preparation).

**Next small feature (agreed 2026-12-09, after item 4c): a faster digital picture preview.**
A WebP picture's preview updates each time its received start grows by 10 % of K
(`rx.rs` `PARTIAL_STEP`): ~10 updates a picture whatever its length (a 60 s picture: one every
~6 s); the analog one updates every 8 symbols (~0.75 s, at most `MAX_SHOWN` = 40). Each update
hands the whole prefix (base64 JSON) and the app decodes the partial WebP again: total work
grows with the square of the picture. Idea: the later of 3 % of K or ~1 s of audio (the author
wants it faster still if cheap). Measure first: one update's cost (core + Kotlin WebP decode)
for a large picture, PC and phone. If it hurts, the step becomes a setting; "only the new
bytes" is the bigger alternative.

**Stage 2, new modems** (in this order)
1. ML modems for the radios, step 3 (section 2 table: ids, narrow framing, the core's neural
   receiver follows the clock).
2. FT8 / FT4 ideas: a-priori header decoding first (helps today's modems too), then a slow
   FT8-style FSK.
3. CW receiver, later a transmitter and a CW callsign ID.
4. The rest of "Modems and format" (section 4) after their measurements.

**Small features, any time**: the scan line over the preview
while sending (all modes); the compact packet map; "Send without a pause" measured on the
phone (all in section 4).

**M-FSK symbol map** (the author 2026-12-20; as DESIGN E75's marked spectrograms).
Step 1 DONE 2026-12-20: a decoded block's map in the constellation's place (the core's
mfsk::SymbolMap: each tone's power in each symbol, the tones sent = the decoded block coded
again, the tones picked; green ring = picked right, blue ring + red cross = picked wrong and
put right by the code; cyan lines = the Costas arrays; after the author's look: marks only
on the wrong ones). Step 2 DONE 2026-12-20: the map fills LIVE from the block's hint (its
start refined on the first array: the hint was 0.75 symbol early) and from where the next
block starts (raw picks, amber; the verdict when it decodes, held 4 s). Seen live: fsk16
over a phone's speaker misses mostly its lowest tones (12 %): a room profile could avoid
them (to measure). Later, maybe: a failed block's map (only its 28 array
symbols known); the block's start / end marked on the waterfall.

**Storage tab** (the author 2026-12-20; after the symbol map): UA "Сховище" / EN "Storage",
the 4th place of the bottom bar instead of Keys (keys its inner tab). Tabs Received (sorted
/ filtered by type) | To send | Recordings | Keys; save to the gallery, send, share, delete.
Design agreed in the session; steps: (a) Received + Recordings + gallery + keys, (b) To send
+ "From Storage" on Transmit, (c) partial receptions, multi-select, a recordings size limit.

**Lower priority** (the author 2026-12-09)
- **A full picture viewer** (the author's idea, 2026-12-14): open the received picture
  whole inside the app (full screen, zoom and pan, on the phone and the PC), not only the
  fitted preview on the receive screen. A UI change: design first.
- **PC receive screen layout** (the author, 2026-12-18): the packets' panel sits where the
  phone has it, while the PC window has much more room below it; place it for the PC.
  Not urgent. A UI change: design first (look at it with the author on a screenshot).
- **UI v2 the only one** — **DONE 2026-12-20**: v1's Receive features in ReceiveScreen2
  (v2's look, v1's layout decisions; the lines under the meters: (a), the M-FSK line only,
  in the status line's place while it says "Listening…"; the picture's caption at the
  bottom left), v1's ReceiveScreen / PhononApp and the Settings switch deleted, the layout,
  budget and constellation tests on v2. History: (the author 2026-12-20: v2's receive screen is better, v1 has
  things to take; decided: v2 stays, v1 goes). Since 2026-12-04 v1 got ~30 changes, v2 4
  (the author had v1 open; 343dab6's M-FSK line went into v2 only and never showed on the
  phone). Only the shell and the Receive screen differ (`Main.kt`: PhononApp2 +
  ReceiveScreen2; Transmit, Settings, Keys, Channel shared). Into v2, one at a time, each
  checked on a phone screenshot: (1) the constellation on the waterfall's panel
  (`ScopePanel`: a tap switches, shown by itself after a reception); (2) the packet strip in
  the status card (fixed height, FEC-margin colours, pale late packets, "412/495" under each
  part's K) instead of v2's packet map card; (3) the lines over the arriving part (amber exact
  rows, white landing line; AV1: one still white line); (4) a text message in the picture's
  panel, grey while it arrives, white when checked; (5) the panel stays when a file arrives
  (its name in it; v2 removes it and the screen jumps, layout check L8); (6) the PC: picture
  full height, no packet map under it (2026-12-14: the packets shown twice); (7) no empty
  file card for a complete text. v2 keeps its own: the M-FSK line, the shield signature box,
  icons in the saved list, the preamble log folded on the phone, the dock. **Open (the
  author)**: the lines under the meters: v1 has none (the author 2026-12-14: they repeated
  the lamps), v2 up to four (SNR margin, core text, M-FSK, progress): (a) the M-FSK line
  only, (b) all as v2, (c) M-FSK in the lamps (lamp "fsk64", "data" 3/12), no lines; the
  author's other wishes for v2 added here. Then v1 deleted (`ReceiveScreen.kt`, `PhononApp`,
  the Settings switch) and its tests moved. After it: the final polish below.
  **The whole app in v2's style** — **first pass DONE 2026-12-20**: the shared parts every
  screen is built of (Section, SwitchRow, Segmented, Hint, the buttons, the PC's Panel /
  DeskButton / DeskTabs / DeskSelect, Material's corners via the theme) now draw in Kit2's
  look, so Transmit, Settings, Keys and Channel follow; the gear and key icons redrawn; the
  layout and budget tests render in V2Theme as the app does. Next: the author looks and
  corrects; then the design system doc and screen-by-screen fitting. History
  (the author 2026-12-20): only the Receive screen is v2 so
  far and it "stands out, several times better" than the rest (it still needs fitting, with
  the author); Transmit, Settings, Keys, Channel and the shell move to the same style, one
  screen at a time, each checked on phone and PC screenshots with the author. The style's
  reference: the earlier UI mockup, `docs/design/mockup/phonon_ui.html` (= the author's
  artifact; OLD: where it differs from a later decision, the decision wins, the author
  2026-12-20). Order (agreed 2026-12-20): (1) v1's features into v2 and v1 deleted
  (above); (2) **a design system first**: `docs/DESIGN_SYSTEM.md` + one Compose theme
  (palette with state colours, type, spacing, corners, the shared components: card, lamp,
  status line, button), taken from the Receive screen and the mockup, which the author
  likes; design variants as artifacts in a session of their own; (3) the screens one at a
  time from the most used (Transmit, Settings, Keys, Channel), built from those parts.
  Design first per screen. To check on the way: run 38's stale "RECEIVED · AUTO-SAVED" banner after blocks that
  never decoded (UI v1; HARDWARE_TESTS runs 38-39 note 3).
- **A waterfall palette of our own** (the author, 2026-12-31): as readable as the classic one, but at home in the app's
  looks (DECISIONS I16). Until then the classic one is the default.
- **Final UI polish**: at its very end details and icons to redraw, which look better in
  the mockup artifact (the author lists them).
- **APK + live checks + checkpoint tag TX-8 / RX-18** (with the phone): HARDWARE_TESTS 4,
  including the notifications' phone check (notifications done 2026-12-05: `Notices`,
  Android `TransmitService` + `ReceivedNotice`, the PC tray, toasts and taskbar bar).
- Radio cable test (section 5); the related-projects experiments (section 4); the 1.0
  release items (section 2).
- **Echo-resistant modems for every band, after the UI** (the author 2026-12-21; each a
  design first, prior art first): (1) **room-ultra M-FSK**: the echo-resistant room-fsk64 /
  room-fsk256 (hopping + RAKE, E74) exist only in the audible band; the same in the ultra
  band (was "postponed, no date" in section 4); (2) **ultra OFDM** made more robust to echo
  (the echo beyond the cyclic prefix: section 4's "same idea for OFDM", a longer prefix or a
  slower variant, measured on E74's rooms); (3) **room OFDM greatly improved and redone**
  (section 4 item (e): the room OFDM modems redone on the E74 measurements; with "room has
  no Doppler compensation" in section 2). **Simulated 2026-12-22** (DESIGN E77, E78): (1) only
  room-fsk64 is worth it in the ultra band; (2) 32 + 80 ms (same airtime) or 45 + 80 ms
  instead of 16 + 40: **both done** as ultra-room-fsk64 and ultra-room-bpsk / -qpsk / -16qam
  (TX-27 / RX-50, DECISIONS B24, DESIGN E80; left: live); (3) first step done,
  receiver only (RX-48, DECISIONS B22: a timing fault); left: Doppler compensation (nothing
  of room's OFDM survives a moving phone), 16qam's 5-10 dB of late echo.
- **Blocks of 16 codewords by themselves for a big content on narrow and room** (measured 2026-12-25; proposed, not
  decided; the depth is in the header, no format change). Whole transmissions of 96 packets with 10 % repair at the same
  airtime (room-qpsk 9 % shorter), received of 12, the sum over 5 levels from 3 to 16 dB above the threshold
  (of 60), today's depth -> 16:

  | channel | narrow-qpsk (8) | narrow-16qam (8) | room-qpsk (4) |
  |---|---|---|---|
  | gaps of 0.4 s, 0.3 a second | 50 -> 55 | 12 -> 29 (24: 45) | 4 -> 30 |
  | fading 0.5 Hz (hf_moderate) | 44 -> 47 | 32 -> 40 (24: 40) | 31 -> 35 |
  | slow fading 0.1 Hz | 40 -> 41 | 32 -> 33 (24: 41) | 29 -> 36 |

  Not worse in plain noise (narrow, steps of 0.5 dB) nor in a moving hand (room-qpsk). Price: the first part of a picture
  later (narrow-qpsk 6 -> 12 s, narrow-16qam 3 -> 6 s, room-qpsk 1 -> 4 s); a small content would only be padded, so it
  keeps today's depth (D3). 12 trials a point, simulated: a live check first.
- **After run 66** (live, 2026-12-27; HARDWARE_TESTS, DESIGN E93), in this order, each: numbers, then the author's yes:
  1. The receiver's own fall of 13-15 dB at room-move-qpsk's third block: found and cured (DECISIONS C16, RX-69). Left: the false "moves fast" of a clean file.
  2. The app's default modem must bear somebody walking between the devices and a phone at rest in a hand (the author). Done for now: air-qpsk, with sturdier settings to choose (DECISIONS I12). Something faster that bears it: room-move-16qam (B43), for a hand and not for a walk, to be judged live. Before it: air-16qam with ldpc23 lost all of it, with ldpc12 it came once, at the limit.
     To compare: ldpc12, more pilots or shorter symbols, a better receiver, air-qpsk as the default.
  3. A modem for a swung phone (0.2-0.4 m/s) between room-qpsk-x3 (50 bytes/s) and steps 8, 9 of the link (they do not pass it): a low band, since the shift grows with the frequency.
  4. The strip's colours: by something an echo does not spoil (the decoder's iterations?).
  5. Plain ultra OFDM replaced by the ultra-room modems in the lists: done for 64QAM and denser; 16QAM and below keep it as "Movement", ultra-move-bpsk is out (DECISIONS I13). Live check left. Longer blocks for the dense ones and lo64 with the long symbol: done (B43).
  6. A frame "wait, still decoding, N s", for slow devices (the author): only as the answer to an ask, when the partner surely listens (the author: at the edge of the SNR a lost one must not set both talking).
  7. The PC app held 11.4 GB after a link: found and cured (DECISIONS I11, DESIGN E94); the blinking dot draws 10 times a second, not 165. Left: the processor's load of it on the phone, and the window by OpenGL seen by eye.
  8. A picture in the link that lost packets showed nothing new until it was whole: it grows on now (DECISIONS J17, LINK-4.2; live check left). Low: the Receive screen names the modem late when they change fast.
- **Half-duplex link with two-way contact, at the very end** (the author 2026-12-21: its own
  tab on the main screen): the two sides take turns (call -> answer -> data in blocks ->
  a receipt "N packets missing" -> only those again: the fountain code makes the receipt a
  count). To design: TX -> RX turnaround for radios (PTT / VOX tails), who speaks first,
  collisions and time-outs; the receipt's format (on air: PROTOCOL.md + vector + DECISIONS).
  How it stands to the one-way mode (agreed 2026-12-25):
  - ONE receiver and one format; the two-way part is a layer above. Its data are ordinary
    transmissions, so a third listener receives them too. The tab only steers a session (whom
    to call, the channel's quality, the end), the calls are heard on any screen.
  - A call heard shows a card "NAME is calling: Answer / Ignore". The device never sends by
    itself: an answer needs a tap; "answer automatically" is a setting, off by default.
  - The call and the receipt can be new kinds of content: the header's kind has 4 bits, 9 values
    used. The receipt says how many packets are missing and "faster / slower / the same".
  - Few states (calling, sending, waiting for the receipt) and two simulated stations that lose
    blocks and receipts at random, thousands of sessions, before any radio.
  Addresses (proposed 2026-12-25, not agreed yet): from / to (a callsign or a name, or "to
  all") only in the call and its answer; a short session number in the blocks and receipts, so
  that two pairs on one frequency do not take each other's receipts; one-way transmissions keep
  no address. An address hides nothing and can be forged: a signature (DECISIONS E4) proves it.
  To study beside it: VARA (closed; its paper and numbers in `notes/related-projects.md` 8).
  **Sketched 2026-12-25, branch `exp/two-way`** (no app, no receiver, no format changed): the session's logic without
  sound or clock (`link.rs`), two stations without sound (`examples/link_sim.rs`: thousands of sessions in seconds), two
  stations with our real transmitter and receivers (`examples/link_audio.rs`). Found:
  - More than 300,000 random sessions without sound (losses up to half, both talking, one switched off, users tapping at
    any moment): no hang, no endless sending, no false "delivered". A dozen faults of the first version were found this
    way; the rules that came of them are at the head of `link.rs`.
  - With real sound (white noise, the SNR wandering, 30 ppm; 24 sessions a channel): 96 of 96 objects arrived, and the
    model without sound says the same times, median with / without: 3 dB +- 3, 3000 bytes 56 / 60 s; 12 dB +- 4, 3000
    bytes 28 / 29, 10 000 bytes 56 / 57; -3 dB, 500 bytes (under narrow-bpsk's threshold) 60 / 42.
  - **A frame** (call, answer, receipt, question, goodbye): fsk16's short block, 24 bytes, 1.38 s, down to -7 dB. The
    receiver tells it 1.6 s after its end (its detector compares with ~2 s of sound; fsk64: 1.0 s after a frame of 4 s),
    data are told 0.8 s before their end. So a receipt costs ~5 s with a turn of 1 s; the late frame is 1/3 of it.
  - **A burst before a receipt: 30-60 s** (our segment heads are 1.8-3.7 s: bursts of 8 s take 1.5-1.7 times as long in all). A turn of
    0.3 or 2 s instead of 1 s: a few seconds in 10 kB.
  - **Against one transmission**, 10 kB, seconds (the best modem and repair for that channel, known only afterwards /
    the link's median / within which 90 % are done; ldpc12 everywhere), + ~8 s to make the link: steady 12 dB 29 / 47 / 47, steady 22 dB
    14 / 23 / 23, walking 51 / 58 / 102, slow fading 83 / 47 / 92, weak 143 / 155 / 226. The link is not faster than a lucky
    choice; it always arrives and nobody has to choose. One way with 10 % repair and a modem one step too fast: 0-76 %.
  - **The receipt counts what the fountain decoder lacks (K less its rank), not packets received**: its repair packets are
    random sums over GF(2), and 8 of them for 5 leave an object open in 9 % of the cases (computed by the code itself;
    sums over GF(256) leave practically none: so since TX-30, D2). And whether an object is
    whole the receiver says (its Object and Repeat events, which can come a second after the last block), not a count
    beside it.
  - **Below -2 dB the frames pass and narrow-bpsk's data do not**: at -5 dB 500 bytes arrive in 10 % of the
    sessions, with fsk16's long blocks as the slowest step in 100 %, 32 s (without sound only).
  - The packets of ldpc12 (120 bytes) and ldpc23 (163) do not add up. Each modem's own code is a quarter faster on a
    steady channel; ldpc12 everywhere is simpler and better in the worst 10 % of slow fading. ldpc12 lowers
    narrow-16qam's threshold by 2.6 dB (8.0 -> 5.4, measured; for 64 and 256qam assumed).
  - A station must listen before it sends, not only decode: the model has no such thing, and one session of
    300,000 is lost on a good channel for it (two bursts at once, then the asks after them).
  **In the core and its API since 2026-12-25** (same branch; the author agreed: names of up to 9 letters in the call and
  the answer only, ldpc12 for every step, fsk16 as the slowest step of data):
  - The receiver itself hears the frames, measures their SNR (+-0.3 dB, -6 to 15 dB) and says what an object lacks; the
    transmitter plays a frame or a chosen range of an object's packets (`tx_stream.rs`). `link_ear.rs` joins the
    receiver's events to the station, `phonon-api link.rs` is one app's side: contents, texts, what is shown. An app's own
    sound is silence for its receiver.
  - Two ladders of modems: a radio (fsk16, narrow bpsk to 256qam) and the air (fsk16, room bpsk / qpsk, wide-room qpsk
    to 64qam). All SNRs on one scale, a frame's: OFDM data go out 2.2-6.2 dB weaker at the same peak.
  - An object is known by its content's id, so one broken off goes on in the next session **with the same partner** from
    where it stopped; another partner never gets it. The pause before a reply is told in the call and the answer, the
    longer one is the session's.
  - 96 talks with sound and the real receiver, six channels: 96 of 96 delivered. Median / longest, s: radio 3000 bytes at
    3 +- 3 dB 64 / 194, at 12 +- 4 dB 32 / 80; radio 300 bytes at -5 dB 26 / 40; air 3000 bytes at 5 +- 3 dB 20 / 148,
    10 000 at 12 +- 4 dB 48 / 122, 20 000 at 20 +- 5 dB 22 / 108.
  - 300,000 random sessions without sound: no hang, nothing told wrongly; 2 on a good channel ended as "lost" (a receipt
    lost, then both asked at the same moment four times running) and would go on at the next call.
  - A goodbye waits for the end of the partner's sending, and a receipt still owed says goodbye itself (one bit of the
    frame): before, a link ended right after an object arrived left the partner without the receipt.
  - Later: one packet size for the whole ladder (108 bytes; now fsk16's packets do not add to the OFDM ones'), a tenth of
    the OFDM speed for the worst 10 % at 0-3 dB.
  **In the app since 2026-12-25** (same branch, "Phonon exp" only): the screen "Link" (name, Call, messages, a picture or
  a file with what part of it has arrived, PRESS THE PTT) and the card "X is calling" over any screen. `LinkModel.kt`
  makes the core's calls on the decoder thread between two pieces of audio; `LinkTest.kt` is the real app talking with
  another station, without a speaker.
  **First live link 2026-12-25** (run 50, laptop <-> phone by air): everything heard in the recording was delivered both
  ways, two pictures of 88 and 13 kB, seven texts. The big one took 272 s where its data alone are 169 s: a long burst got two receipts (its last
  block, then its postamble), the second was taken for a new one that brought nothing: a slower step and the next burst
  at once, over the partner's receipt; and a receipt could begin in the partner's postamble. All three fixed. In the simulator
  (4 sessions each): frames a session 12 -> 7.8 by air, 8 -> 5.8 by radio, 12 000 bytes by radio 118 -> 78 s. Each listening with a link now
  leaves its log in `links/` of the app's folder (LinkLog.kt; no names, no contents). Not tried live since, nor the radios.
  Contents waiting to be sent are lost when listening is stopped (shown as "not sent").
  **Faster exchange and a live chat, 2026-12-25** (same branch, from run 50's lessons):
  - A text of up to 36 letters by air (54 by radio) goes in fsk16's frames themselves, 18 letters each, not in a file object:
    one sentence, call and answer included, 10 -> 6 s (sound simulator). Letters outside KOI8-U or a longer text: an
    object as before, in an OFDM block no deeper than it needs.
  - A frame is told 0.1 s after its block instead of 1.1-2.0 s: the receiver tries a loud start at once and its ordinary
    way goes on beside it (24 seeds each from -7.5 to +10 dB, nothing lost; sensitivity of all modems the same).
  - The pause before a reply by air 1 -> 0.5 s. A bolder choice of the step was measured and dropped: slack 1, 0.5 or 0 dB,
    the same times.
  - Files gain little (28 sessions each, median / longest, s): 20 kB at 11 +- 3 dB 50 / 122 -> 48 / 116, at 17 +- 3 dB
    24 / 90 -> 22 / 22, 5 kB at 7 +- 3 dB 30 / 126 -> 28 / 92.
  - **Both writing at the same moment** was the weak place: two texts each way took 39 s, and with a radio's
    pause of 7 s 1 % of the sessions lost one. Now 30 s and 0 of 80,000 (link_sim texts): a station whose own text is unanswered says it again right after its receipt for the
    partner's, and the wait before a repeat no longer grows (grown, it cancelled the difference between caller and called).
  - A picture goes with its preview in the link's one object (layout 5 with 0 objects of stream: the preview's length, the
    preview, the stream). The chat shows its place from the header on, then the preview with the exact rows over it, the
    packet map under it, and the modem of every line.
  - **Echo is not solved** (simulated rooms, 15 dB, share heard): fsk16's frames 0 % at 3 m in a room of RT 0.4 s and 0 %
    from another room, while fsk64's short block (4 s) passes 100 / 80 %, room-bpsk 100 / 100 %, room-qpsk-x3 and -x6
    100 / 100 %, wide-room-qpsk 23 / 13 %. The link dies of its frames where its data would still pass.
  **The step chosen by the channel, not by the receiver's ceiling, 2026-12-25** (run 51, by air: 9 of 9 contents
  delivered, but a picture of 90 kB took 238 s):
  - The SNR told of a block ends at the noise the transmitter makes itself by cutting peaks (room-qpsk 10.8 dB however
    good the channel), and the step above asked for 11.0: by room-qpsk's bursts the link could never climb. It was also
    told in the modem's own band against thresholds in 3 kHz (4.4 dB too low for room, 9-10 for wide-room). Both are now
    taken off (`Step::on_frames_scale`, numbers from `link_audio levels`).
  - The first choice comes from one fsk16 frame, whose SNR an echo pulls down (5 dB told, 25 or more there for OFDM). A step not
    tried in the session yet goes out as a burst of two turns (~8 s by air) when all of it would take three times that.
  - From one band to a wider one: its slowest modem first. A step that lost most of a burst is not told for 4 bursts.
  - Median of 8-12 sessions with sound before -> after, s: 90 kB in a room with RT 0.4 s at 30 dB 232 -> 70, 20 kB there
    74 -> 33; without echo 20 kB at 17 dB 22 -> 22, at 11 dB 73 -> 43, 5 kB at 7 dB 28 -> 28; radio 20 kB at 20 dB 47 -> 52 (a
    trial where the first choice was right), at 12 dB 100 -> 103. 12,000 random sessions without a fault. Not live yet.
  - A header from the middle of a burst, heard after its picture was whole, opened the picture again as "coming": fixed.

  **Pictures as in a messenger, 2026-12-25** (the author, after run 51: "look how Telegram does it"):
  - Ours and the partner's equally large, edge to edge in the bubble (0.76 of a phone's width, at most 430 on the PC), the
    time, the modem and the state on the corner; a tap opens the file. One paper clip; a picture gets a sheet first: how it
    will look there, a caption, 240p / 480p / 720p and about how long it takes with the modem in use.
  - The caption goes at the front of the picture's object: `[u8 length][UTF-8][u16 preview length][preview][stream]`, at
    most 255 bytes (`picture::join_preview`); it shows with the preview. It costs one byte when there is none.
  - What comes in a link is kept in a folder for each partner (`talks/`), not among the one-way receptions, and no partial
    picture is saved after every burst any more.

  **Talks, 2026-12-25** (the author: "sessions saved in the same tab, an old one goes on without typing anything"):
  - One talk for each partner, in `talks/<name>/`: `talk.jsonl` (one JSON a line; it only grows, a changed line is written
    again under its number) and the pictures and files. The Link tab is a list of them; a tap opens one, and its call goes
    to that partner the way of the last link (radio or air).
  - What is written without a link waits as a line of the talk and goes in its order when that partner is linked. An
    object that a broken link left unfinished goes on in the same line.
  - Storage shows a talk as one entry that opens it, not a file for each picture. The Channel tab is a page inside Link.

  **Run 53, 2026-12-25: the fast modems pass, the frames do not** (phone and laptop by air, a445092 on both sides):
  - 62 kB in one burst of 21.5 s (wide-room-64qam, 576 of 576 codewords); from the phone wide-room-16qam. The step climbs
    after the first burst, as meant.
  - Further away a text came whole at once (wide-room-16qam, 48 of 48), and its receipt was not heard: six asks, 42 s, until
    the phone was carried nearer. The other way the same with wide-room-64qam, two asks, 25 s.
  - Why: the lost receipt was 26 dB over the quiet, but 63 % of its energy came later than 10 ms, and a symbol of fsk16 is 8 ms.
    That echo (deconvolved from the recording, 0.5-2.5 kHz) put on new frames at 20 and 5 dB: fsk16 0 of 24, fsk64's short block
    0 of 24, **room-fsk64 11 of 12**. The author's idea, and what E74 had found: a frame for a room must hop.
  - Through the same echo the robust QPSK is as sure and far faster (the author): room-qpsk-x3 / -x6 / -x11 18 of 18 each at 20, 5
    and 0 dB. It dies of motion instead (1 m/s: 0 of 24; fsk16 24 of 24). So the frames got both (next entry).

  **Frames of two kinds, and a step for echo** (2026-12-26, DONE, to be tried live):
  - `room-qpsk-x7` (`ultra-qpsk-x7`): a frame's 24 bytes in the short code (short192), 4 symbols of 340 ms (8 of 180), every bit 6.7
    times: 1.36 s (1.44), as long as fsk16's. Not modems anybody chooses (slow::FRAMES).
  - Heard of 24, fsk16 / room-qpsk-x7: run 53's echo at 20, 5, 0, -3 dB 0 / 24 each; synthetic echoes of 0.4 and 0.8 s at 15 dB
    0 / 24; motion of 0.3 m/s 24 / 24, 1 m/s 24 / 0. Half of them heard in plain noise at -8 / -7.5 dB of their own power, which at the
    same peak is 3 dB lower: 3.5 dB less sensitive. Ultra, of 12: echo 0 / 12, 1 m/s 12 / 12, noise alike (5.3 dB of power less).
  - The kind follows what became of the last frames: unanswered -> the other one; asked for what was just told -> the other one (an
    Ask says for how many seconds the asker has heard nothing, so the partner knows whether its receipt was lost or the data); the
    first reply in the kind that was heard. A radio: fsk16 alone. Without sound, 20 kB and a text back, delivered with fsk16 alone ->
    with both: echo all the time 0 -> 100 %, half of the time 62 -> 100, echo and motion by turns 85 -> 100, each direction its
    own 74 -> 100; with neither the same 62 s (link_sim kinds).
  - The ladder by air had nothing for that echo either (under room-bpsk came fsk16): room-qpsk-x3, 53 bytes/s, with fsk16's packets.
    With real sound through the measured echo: no link at all -> 3 kB in 105 s, 12 of 12 (20 kB: 500 s). Weak with an echo (5 dB,
    0.4 s): 144 -> 104 s. Without an echo nothing changed (22 and 33 s).
  - The robust QPSK is told one symbol sooner, with the same scores; `margin quick`: every modem as before (3814 codewords).
  - **A version in the call and the answer** (link::LINK_VERSION): two builds that differ say so at once (run 52 was an old build on
    one side: a broken picture and no reason told).

  **Run 55, 2026-12-25: frames of two kinds live** (phone and laptop by air, the phone carried about a room; 4aba331):
  - Everything was delivered, up to wide-room-64qam. Frames heard: room-qpsk-x7 22 of 22, fsk16 8 of 11 (further away 0 of 3, 30 dB
    over the quiet). The author: fsk16 is not fit for a room at all. A text of 14 letters took four tries, 38 s: two of them in
    fsk16, and one receipt in fsk16 to a text heard in room-qpsk-x7.
  - **A fault of the receiver found** (the preamble search is the same in main): two bursts were lost, 0 of 144 and 110 of 176
    codewords, 25-40 dB over the quiet. The start is taken from the preamble's strongest arrival (`sync::refine`, `blip_timing`), and
    that was an echo 26-32 ms after the first sound, so every symbol's window took a part of the next symbol. The pilots cannot tell: 6
    carriers apart, their slope repeats every 7680 / 6 samples = 26.7 ms. With the window moved back the same recordings give 120 of
    144 and 176 of 176. The cyclic prefix shows the place without the pilots. The bans of a step after it made the next 32 kB
    go at 1/3 of the speed.
  - Proposed: (1) a block that loses codewords is tried where the prefix says the symbols begin; (2) by air frames go in room-qpsk-x7,
    fsk16 only every third try (it alone passes at 1 m/s), and a reply always in the kind just heard; (3) a failed step
    is forgotten when the SNR has risen; (4) after a goodbye both programs stop listening (the author).
  - **Done the same evening** (the author's yes; LINK_VERSION 2, both sides need the new build):
    - The receiver tries a block that lost codewords where its prefixes say it begins (`OfdmModem::cp_late`, `SegmentDecoder::fix_start`).
      The two bursts lost live: 176 of 176 and 120 of 144. The author's one-way comparison of the same day (run 54): two
      of wide-room-16qam that gave 0 of 240 come whole, so in that place it passes 2 of 2 and air-16qam 0 of 2, told 4-5 dB more. `margin quick`: no modem lost sensitivity. Main has the same fault: to carry over.
    - Through the air a frame goes in room-qpsk-x7 (1.4 s), and one not answered in a new short block of room-fsk64 (5.5 s; mfsk
      `Block::RoomShort`, 24 bytes hopping over the 4 groups, Costas arrays of its own). On the bench, 4 tries each: heard at -12 dB
      (fsk16 -7, room-qpsk-x7 -7 at the same peak), in echoes of 0.4 and 0.8 s, at 0.3-2 m/s, and at 1 m/s in an echo of 0.8 s, where
      neither of the others was. Radio keeps fsk16. Where the partner is heard only in the long kind, two of three exchanges begin in it.
    - link_sim kinds: an echo all the time 62 s for 20 kB (128 with fsk16 first), nothing lost in any of the mixes; motion all the time 77 s.
      The first rule (every exchange begins in the short kind) lost half of the links at -2 dB: both sides said the long frames at once.
    - The slowest step through the air is room-fsk64 too: it passes a walk and an echo together, at a quarter of fsk16's speed. Its threshold
      is measured: -12 dB (2026-12-26, below).
    - A failed step is forgotten when the SNR is 4 dB better; an object the partner has nothing of begins from its first packet, not with
      repair packets (the author: "0 % arrived"); after a goodbye both stop listening, who said it 12 s later.
  - **Run 56, 2026-12-25** (still the build before that): a burst of wide-room-16qam lost live (31 of 144) comes whole with the new
    receiver. **Open**: a burst of one block of wide-room-qpsk, 0 of 24 with the new one too, in a clean signal; the author's question
    why a text was lost where pictures passed. The cut: out/hwtest/run56/cuts/c56_m7869.wav.
  - **Run 57, 2026-12-26: this build live**: all 24 texts and pictures, 21 of 23 bursts whole at the first try, wide-room-16qam from the
    other end of the room without a lost codeword in 8 pictures; room-fsk64 frames kept the link where room-qpsk-x7 was not heard, and the
    link came back to the short ones by itself. **Open**: three bursts lost in runs 56 and 57 were all of one block, at a steady level, with
    a low SNR in that block alone (cuts in out/hwtest/run56, run57): the phone moving after the tap, or a fault of the receiver.
  - The author's remarks in the talk of run 56: a map of the partner's packets (the receipt has 13 spare bytes: 104 cells for nothing);
    a message cannot be copied; one lost block of a one-block burst must not ban a modem for 4 bursts; fewer spare fountain packets
    (`Config::extra`, 10 %) on a good channel; the code rate is always ldpc12 in the link (to look at: a step with less of it).
  - To do next: a short text goes with the receipt while the partner's picture is still coming (the author; now it waits for all of it).
  - Later (the author): why a text of 70 letters goes by a fast modem. It is over two frames, so it goes as an object, in the step of the
    link, a whole block of wide-room-16qam at least (5.3 s; four frames would take about as long). A surer modem of the same duration.

  **Added 2026-12-26 (LINK_VERSION 3)**, after runs 56 and 57:
  - A receipt's 13 spare bytes are a map of the partner's packets (104 cells): the progress of a sending, under the picture.
  - A sending can be stopped: the burst is cut and the partner is told that the rest will not come.
  - A short text does not wait for the end of a picture: its receiver sends it in one transmission with the receipt, its sender before
    the next burst.
  - Reply, edit, delete, copy (a tap on a message; on a PC the right button). What a message says of an earlier one is 4 letters
    before its words (`link::Mark`), so a short reply still fits one frame, and receipts and repeats are the text's own.
  - A burst of one block that is lost bans its modem for one burst, not for four.
  link_sim stress, 4000 sessions: no faults, 5962 objects delivered.

  **The link by ultrasound, 2026-12-26 (KIND_ULTRA, LINK_VERSION 4)**, a third choice beside air and radio (17-19.5 kHz). Not tried live.
  - Frames: ultra-qpsk-x7 first, ultra-room-fsk64 where it is not heard. Measured, each at the same peak as fsk16: the first from -8 dB, in echoes of
    0.4-0.8 s and at 1 m/s; the second from -12 dB, in echoes, only up to 0.3 m/s. At 2 m/s only ultra-fsk16 is heard: not used, an echo of
    0.4 s kills it. A walk of 1 m/s and an echo of 0.8 s together kill all three.
  - Data: ultra-room-fsk64, ultra-qpsk-x3, ultra-room-bpsk / qpsk / 16qam, ultra-64qam, ultra-256qam: 6 to 714 bytes/s, 10 % lost at -12.6, -3.1, -1.2, 2.0, 7.3,
    11.8, 15.8 dB of their own signal (ldpc12, white noise).
  - The receiver tells of this band 1.15 s later (it follows the movement first): the waits are longer by that. (Since RX-85 most frames come at once, DECISIONS J32; the end of a data burst is still ~1 s late: next.) A text takes 8 s against 6 through the
    air, 6000 bytes 28 s against 12 (15 dB, fades of 3 dB, link_audio session).
  - Fault found on the way: the receiver took the frame of ultra-qpsk-x7 for the start of an M-FSK block, and each reply waited 5 s for nothing.
  - room-fsk64's need was an estimate (-11 dB): measured, 1 of 4 codewords at -13 and 4 of 4 at -12; the ladder has -12 now.

  **After run 58, 2026-12-26 (LINK_VERSION 5)**. Run 58: through the air 7 pictures and 3 texts, 2256 of 2256 codewords. By ultrasound
  ultra-room-qpsk without a loss, but of the bursts of ultra-room-16qam and ultra-64qam 5 of 6 not heard at all: their fast header (8 ms
  of prefix) died in the echo, and with the header supplied 24 of 26 blocks decode.
  - ultra-room has wide-room's symbol, 160 ms + 45 ms (was 80 + 32). Simulated: 16qam in an echo of 0.4 s 1 % -> 97 % of the codewords, 9 %
    faster, the same in a hand; the price: qpsk in a hand and a strong echo together 94 -> 61-78 %. Thresholds in white noise as before
    (bpsk 0.2 dB worse).
  - Every ultrasonic OFDM modem has a header of its own (`Kind::Ultra`: 3 symbols of ultra-room-bpsk, 0.62 s), read without the preamble's
    frequency offset. In white noise from -3 dB (bpsk data need -1; the robust header of 2 s read from below -8), in echoes of 0.4-0.6 s
    7-8 of 8 (robust: 8, 8, 1; fast: 0).
  - ultra-room-64qam (modem id 48, 585 bytes/s, 12.1 dB) in the link in ultra-64qam's place. It passes 2-3 m, no echo of 0.4 s.
  - A stranger's picture amid the link was taken for the partner's and got a receipt from both. The session is now in the CRC of a link's headers and
    M-FSK messages (`header::link_mask`, no bits): the link takes only its own, a stranger's goes to Receive, nobody else reads the link's. No encryption.
  - The sender remembers a step that brought nothing: 4 good bursts, or a partner heard 4 dB better, before it is tried again, by a short burst.
  - The packet map stays with a message and is shown by a tap on its time and modem; the call's card counts the seconds left.
  - **To do (the author): ultra-room-256qam and denser**, together with the dense QAM below; done, see below.

  **After run 59, 2026-12-26 (LINK-1.0)**. Run 59, ultrasound in another room: 18 of 18 messages, 1024 of 1044 codewords, a picture of 59 kB in 147 s; run 58's
  fault is gone.
  - **The PC lost sound of its microphone**: 25 ms at a time, 1-2.4 s a session (one block of a picture was lost so). The input buffer was 100 ms; now 1 s as on the phone,
    read as it comes: 0 ms in 60 s, the old way beside it 79. What the system drops is counted by the clock and stands in the logs (`SoundClock`).
  - The tap after a call has 9 s (was 4.6), DECISIONS J2. A burst that came whole is not followed by a slower step; the next step is tried when a long rest gains by it; a
    few words go at a sturdier step (J3): simulated with sound, the longest wait of a text of 200 letters 19 -> 10 s, the usual one 9 -> 10.
  - The notes say who called and who ended; deleting asks first; a swipe to the left answers.
  - Clipped at the PC's microphone, the phone near and loud: the phone's receipts and short texts (up to 15000 samples of one), all received, and an SNR 2-3 dB lower; the pictures were
    just under the limit (0.83-0.94). The phone's own recording is far from it.
  - Density against code, measured (ultra-room, bytes/s, SNR at 10 % lost in white noise / with an echo of 0.4 s): qpsk 7/8 351, 7.4 / 14.6; 16qam 1/2 390, 7.9 / 12.6; 16qam 2/3 530,
    10.4 / 18.4; 64qam 1/2 585, 12.8 / 29; 16qam 7/8 702, 14.5 / never; 64qam 2/3 795, 16.4 / never; 256qam 1/2 780, 17.6 / never. At about one speed: against the weak code (7/8) the
    denser modulation with the strong one wins in an echo (16qam 1/2 over qpsk 7/8); against the middle code (2/3) it does not (64qam 2/3 needs 1.2 dB less than 256qam 1/2, 16qam 2/3
    2.4 dB and in the echo 11 dB less than 64qam 1/2 for a tenth of the speed). Open: ldpc23 in the link's ladders (its packets have another size, and packets of one size only add up).
  - Wish: a longer caption (125 Cyrillic letters now; its length is one byte on air): with the next change of the format.
  - Open: the single blocks lost in runs 56 and 57 have no gap in the sound.
  - **LINK-1.1** (the author asked whether the look back works in a link too): it did not since the session went into the headers' CRC (0b153a9). A burst of 46 s without its first
    header: 40 of 136 packets by ultra-room-16qam, none by wide-room-qpsk; now all, and the receipt waits for them. (`link_ear`: a_lost_header_costs_nothing.)
  - What the receiver hears is seen beside a talk: a card on the PC (level, SNR, waterfall, points), on the phone a line above the talk and a sheet by a tap. An overloaded
    microphone is told in red, on Receive too. The waterfall goes on while nobody sees it (run 63: paused, it had a gap when opened again).

  **After run 60, 2026-12-26 (LINK-1.2)**. Run 60, LINK-1.1: 13 of 13 messages. Through the air 2528 of 2528 codewords, up to wide-room-64qam (257 kB in 108 s); by ultrasound 5 of 456
  lost from the PC, none from the phone, ultra-room-256qam for the first time live, 188 of 188.
  - A noise of 0.25 s over the first block: no preview until the picture was whole, 105 s later, for the repair packets bring packet 0 with the last one. Now the next burst begins with
    the lost packets of the caption and the preview (at most 2.5 % of the picture).
  - The author's wishes: a goodbye is answered, so both stop listening at once; texts before pictures, a long one between two bursts too; on the PC Enter sends, Shift+Enter is a new line.
  - The level bar shows the sound above 150 Hz (`LevelMeter`): a laptop's stood at 66 % in silence, a rumble of 10-20 Hz.
  - The PC's file dialog showed for a part of a second and vanished, a few times, then no more; the cause was not found. Now it belongs to the app's window, has a thread of its own, one that
    closes within 0.4 s is opened once more and the log says so (`PcDialogs`). A picked file that cannot be read is told.
  - Open: a text over 72 letters written while the partner's picture is coming waits for its end.

  **After run 61, 2026-12-26 (LINK-2.0)**. Run 61, LINK-1.2 by ultrasound: 8 of 8 messages, 776 of 776 codewords; 42 kB in 87 s to the phone (256QAM whole), in 146 s back (16QAM all the way).
  - The author's wishes: messages that wait go together with one receipt, of a damaged one only what is lost goes again (J7); the link is not closed by silence but checked now and then (J8); the chat stays
    at its end for who is there, and goes there when they write; the tab's icon, an arrow up and one down over the wave.
  - The way back could have gone at 64QAM. Tried: the next step after 8 clean blocks instead of 12 (`link_audio session 2 SNR 2 41900 8`). Median at 10 / 14 / 18 dB 278 / 165 / 118 s against 271 / 154 / 118:
    no gain, left as it was. What is open there: ldpc23 at the top, and how the SNR of a phone's 16QAM is told.
  **After run 63, 2026-12-26 (LINK-2.1 by ultrasound, LINK-2.2 through the air)**: everything but the photo of a walk arrived at the first try, 256QAM through the air at 35.5 kB in 15 s; the beacon, the time to the end, the chat closed
  after the goodbyes, a link broken amid a photo and called again. Mended by LINK-2.3: 256QAM came only with the fifth photo; an app started again sent the beginning of a photo once more; after a walk the link stayed at room-fsk64 for good.
  - **A walk stays the link's weak place** (run 47, 63): no OFDM comes through, room-fsk64 carries 6 B/s: words arrive, a photo waits until the person stands. With the work on Doppler.
  - From others' protocols (notes/related-projects.md 9): by radio the partner tells how long a VOX tone it heard (ARDOP); a step that failed is tried again after a time, not after bursts (Mercury): simulate.
  - **From Mercury** (studied 2026-12-27 after run 64, notes/related-projects.md 9; ideas only, its code is GPL-3.0). Done in LINK-1.2 (J11): (1) nothing is said while heard sound waits; the late
    slow frame is waited for; the log says what held the receiver; the last packets that brought nothing new are not a failed modem. Offered, no word yet: (2) the start of a frame that is heard keeps us silent to its end (room-qpsk-x7 is noticed only when decoded); (3) done: tools/link_logs.py (J26); (4) in link_sim each rule of whose turn it is broken on purpose: the collisions must come back. Later: (5) an impulse blanker (claps, keys, a door; measure in a
    room, where a click rings on); (6) a step that failed tried again after 60 s, then rarer, a burst nobody answered = one loss; (7) a receipt inside a data burst (format; saves turns by radio).
    Not to repeat (their negative results): a memory of the partner's best step, an early stop of LDPC, timers for the caller only (it would slow a chat).
  - **A short receipt "whole"** (the author likes it, 2026-12-30; design and numbers first): the receiver's receipt is 24 bytes, 13 of them the map of what is here, which "whole" does not need. A block of ~11 bytes: ~0.7-0.8 s for
    1.44 (an estimate, not measured), about 0.7 s less for every message. To find out: how much sooner it is lost in an echo, a movement and a short noise (a lost receipt costs 5-10 s), and the price of one more
    detector. On air: LINK_VERSION, PROTOCOL.md, a vector.
  - (done 2026-12-27: GF(256) for the repair packets, TX-30 / LINK-2.0, DECISIONS D2. Left: its time on a phone; whether short one-way contents can now do with fewer repair packets.)
  - **Keys and encryption of a chat: design first, after the plain chat works well** (the author, 2026-12-26). The author's: the chat says which it is in both cases, not encrypted (everybody in
    range can read it) and encrypted (by radio with the warning that it is not allowed everywhere); by a key rather than a password. Proposed, not agreed: a key as the base, a password only as a second way
    to make the first acquaintance (a PAKE, so that a short one cannot be guessed from a recording), the state as a lock at the top of the chat, "checked" or "not checked".
  - **A group's chat, postponed, no date** (the author, 2026-12-26: first the chat of two works well, then keys, then this). For it: all hear everybody, and the fountain code mends different
    losses of several receivers by the same packets, so a picture goes out once. To design: receipts by turns (a slot each, in the order of the group's list; about 2 s a member through the air), the speed by
    the weakest or the rest sent to it alone, two members who do not hear each other, who is in and who has left, one key of the group. Perhaps 3-5 members. For the format with keys (2026-12-27): leave
    room for a sender's number in every frame and burst, so that the format is not changed again for this.

  **Dense QAM for a room, 2026-12-26** (the author: 256qam and denser; DECISIONS B34; simulated, **to be tried live**): wide-room-256qam (5352 bytes/s in the
  link, 24.3 dB) and -1024qam (6244, 28 dB), ultra-room-256qam (780, 16.6 dB) and -1024qam (976, 19.7 dB). The link's ladders end with the 256qam ones
  (LINK_VERSION 6); 1024qam is a one-way modem until it has passed live. About 1 m, both lying still: from across a room and in an echo of 0.4 s nothing over 64qam
  passes. If wide-room is as good as air at every density, air-* goes and its tab is joined with "close range".
  - **Movement breaks them all** (open, the author: separately): an even speed stretches the whole sound, and the receiver could measure that within a block and take it
    back (no change on air): first. Paths that move differently cannot be put right so: denser pilots or a shorter symbol, both cost speed.
  - Peaks: 4096qam needs more than our clipping leaves (33 dB); no room passed it: dropped. Back since 2026-12-28 in air and ultra-room (DECISIONS B42), to be tried live.
  - To check with it: the single blocks lost in runs 56 and 57.

  **Added to the link 2026-12-26** (the author's wishes of the day before; to be tried live):
  - **A location**, on a tap (DECISIONS J5): an ordinary text `geo:LAT,LON;u=M`; the partner sees a card with the distance and the bearing and can open a map. The Android app finds
    the place itself (up to 30 s, no library of Google's); the PC only receives. Not tried on a phone yet. Left: repeated while walking, an offline map.
  - **How a picture is encoded** (the author, 2026-12-26: as in Transmit, without WebP): AV1 or 1-bit, the size, AV1's quality by a slider and greyscale, 1-bit's threshold and
    Clean, in the sheet before sending, with the bytes and the seconds; kept for the next one. A picture that looks like a document offers 1-bit.

## 2. Release 1.0

**Beta first** (the author 2026-12-05): v0.3.0-beta as a GitHub pre-release with the MSI and
the signed APK, the repository renamed to `Phonon` and made public; performance presets and
the ML radio step 3 come after the beta.

Agreed 2026-11-29: ship first, then grow. Neural modems are in 1.0 as experimental
(DECISIONS F3).

| item | status |
|---|---|
| new Compose screens, EN + UK | in use on both platforms; UI v2 the only one (section 1), v1 deleted after |
| **final UI polish** (the author: in 1.0, 2026-12-04) | open: section 1 (lower priority); decided 2026-12-20: UI v2 stays, v1's features move into it, then v1 is deleted (section 1 "UI v2 the only one"); the UI tests cover every screen |
| classic SSTV, main modes | done (40 modes, live) |
| channel test with a verdict (snapshot 24) | Channel screen and verdict in the apps; verdict levels proven on live recordings (24.3): open, needs the ladder recording (every modem at stepped levels: real SNR curves instead of E29's single marks); in 1.0 only levels 1 guaranteed, 2 reliable live and 4 at the edge (level 3 "maximum with Try harder" comes with Try harder, after 1.0) |
| airtime estimate, crop, simple callsign on the picture | done |
| Easter eggs among the test pictures (the author has several, 2026-12-12) | open |
| **architecture review** (the author 2026-12-11: much was added lately, it must not start to fall apart) | done 2026-12-13 (DESIGN E45): every rescue layer kept; the complexity is in stream.rs's threads and the twice-existing segment placement; splitting stream.rs into files (post-processing, tests) postponed by the author |
| **the clock estimate with a locked pilot loses data** (E45) | done 2026-12-14 (RX-28, DECISIONS B18): a failing block is retried without the estimate every time; live 854 -> 397 lost on the phone air-4096qam, sim +1 complete, none worse; narrower limits made some cases worse |
| **optimisation stage** (the author 2026-12-11: without harming quality; the core, the UI and the apps) | open, after the review: measured hot spots only (the LDPC decoder is plain min-sum without SIMD; the dense air modes are heavy on the phone); every change with `stream_regress compare` identical. The author 2026-12-17: after the receiver's improvements, the extra demodulations (frequency and clock retries, the look back, the second pass, the post-processing) must not overload the CPU: measure what each costs per audio second (`PHONON_PROFILE=1`), on the phone too |
| **bug hunt before the release** (the author 2026-12-17: "much work"; found so far by chance: fsk4's unscrambled steady tone, E54; a header-less preamble's frequency trusted and the audio before a late first header never read, E55) | open: a plan by layer (transmitter, air format, receiver, protocol) and by class of error: signal blind spots (steady tones, unscrambled stretches), estimates from a weak signal trusted (frequency, clock, timing), thresholds that throw away what is useful (POST_MAX_MISSING was one), rare state transitions (start missed, two parts, a repeat, a new transmission during the post-processing); for each class how to search and what proves it (a test, `stream_regress`, a simulation). Found so far: (1) RX-33's look back places the segments before the first header heard with that header's part settings, so a WebP hybrid's preview (layout 2, its own part on a more robust modem) missed at the start is not recovered (the main picture is); (2) the AV1 picture's preview (layout 5, the apps' default) goes on the picture's own modem with only 100 % repair, while the WebP hybrid's goes on the next more robust modem: at the main modem's edge the AV1 preview may not arrive where the WebP one would (by design in E51, not measured against each other); (3) E57 / E58 (2026-12-17): the preamble score 0.3 cost 4 dB (fixed, RX-34), the postamble's fast header is 8-15 dB weak, room / air lost 0.7-1.8 dB at their threshold to a fixed freq_smooth 0 (fixed, RX-35; the "3-8 dB in the per-symbol timing" was a test block longer than the stream's): thresholds and estimates nobody measured at the threshold SNR, nor on the blocks the stream sends, the class to hunt systematically (the simulation campaign below) |
| **simulation campaign to find gaps** (the author 2026-12-17: "very many varied simulations before the release"; agreed as the systematic form of the bug hunt) | design agreed in outline, next session: (0) profile where simulation time goes (`PHONON_PROFILE=1`); (1) cheaper runs: simulate at the right layer (block -> segment -> whole transmission; the header-only and one-block studies of E57 / E58 were ~1000x cheaper), threshold search by bisection with early stopping instead of SNR grids (~3x), the TX signal once per config, the channel in Rust (`stream_regress sim`: streamed, no whole f64 transmission in memory; the Python runs ran out of memory with 15 processes), big runs at night; (2) an impairment generator in `stream_regress`: SURGICAL (cut / mute the preamble, header, postamble, first block, a middle one, the end; a late start, an abrupt end; a click or dropout exactly at a segment joint; two transmissions back to back; speech / music around) and CHANNEL (noise, Watterson fading, FM dropouts, echoes and measured room IRs, phone / hand motion, frequency offset, clock ppm and wander, AGC, limiter, VOX and squelch tail, an interfering tone, impulse noise), per channel only the fitting ones, x modem x content; (3) invariants as the oracle, not just "decoded": never wrong data; monotonic (decodes at 5 dB -> decodes at 7 dB; with a header -> also without the postamble); loss no larger than the damage (one block muted must not lose the transmission); no panic / hang, time and memory bounds, sane event order; (4) every failure kept with its seed, into the regression corpus. First questions: room's per-symbol timing (27-symbol blocks; one slope per block gains 0.14 dB at threshold on the ideal channel, E58) with a phone in a hand through the whole stream; ultra's ~0.45 dB block loss. Cost ~3-5 days + night runs + triage. GPU: not worth it (a second receiver to keep equal, not what the apps run; only for narrow studies like LDPC curves to 1e-6, in the ML venv) |
| **room has no Doppler compensation** (found 2026-12-17, E58 follow-up; the author: "room later") | postponed, no date: room's band (800-6000 Hz) does not hold the 7 kHz pilot, so nothing dewarps a moving phone; at 0.3 m/s the top carriers shift ~5 Hz of 12.5 Hz spacing (ICI). One block with a phone in a hand: raw BER ~45 % at 30 dB with every receiver setting (that block has no frequency tracking, so the stream may do better). Needs live room-qpsk / -bpsk recordings still / in a hand / waved, against air-qpsk (has the pilot); then a pilot for room (format change, step B) or a receiver-only time-warp estimate from the OFDM pilots |
| **TX / RX versions before the release** (the author 2026-12-18: "too many TX and RX versions were bred") | open: decide before 1.0 what the numbers are for (today every change of the sent audio or of what is decoded gets one: TX-24, RX-40); e.g. restart at 1.0 with the release, keep the history in VERSIONS, and count only changes between releases |
| **Stop takes 2 minutes on the phone** (run 65, the author) | measured 2026-12-28 (DESIGN E95): the second pass over lost dense transmissions, one block after another on one core. The blocks now go 4 at a time: 20.2 -> 11.6 s on the PC for that recording, the results the same; RX-62 had already ended a part of such losses. Left: time it on the phone; less of it in vain (a pass that cannot succeed given up sooner: a trade of sensitivity, the author's decision, with figures) |
| **a modem for a moving phone in a room** (run 65: QPSK and 16QAM, air and wide-room, all 0 codewords at ~10 cm/s, 1.5 m) | open, next: measured on those four recordings with the signal known. (1) One common Doppler taken off gives nothing: every echo moves its own way. (2) Above ~9 kHz nothing gets through whatever the pilots, and the codewords spread over the whole band drown in it: 0.16-0.37 of the bits, ~0.55 needed. (3) Up to 5-7 kHz with 1 pilot in 3 (now 1 in 6): 0.57-0.87. So: QPSK, a band to 5-7 kHz, 1 pilot in 3, rounds (B37) on top, ~3-4 kbit/s after the code. First room-qpsk (800-8000 Hz) moved, live: not recorded yet. **2026-12-27: three test modems on branch exp/moving, room-move-qpsk, room-firm-qpsk, ultra-move-bpsk (DECISIONS B38, DESIGN E89), simulated only; next: live in movement, then the link choosing the setting by what it hears** |
| **a shorter hopping frame of the link** | done 2026-12-27: room-fsk16, the second kind (DECISIONS J13). Left: live recordings of it |
| **the echo of the last symbol taken off** (run 65; the author: could a good receiver save air-16qam?) | idea: with the signal known, air-16qam in a hand held still had 7-8 dB from the 20 ms of its prefix and 15-24 dB with 120 ms of echo used (16QAM 2/3 needs ~11): decode, make the symbol again, take its echo off the next, decode again. It gives nothing in movement (0-9 dB even with the channel known every 0.25 s) and wide-room needs it less; price: one more round of `rounds.rs` with a longer channel |
| **the simulator's SNR favours pilot modems in short transmissions** (E66) | open: `channel.active_power` counts the pilot-only lead and tail as signal, so the mean power drops and less noise is added (fsk16's short block with a pilot: 1.6 dB; ultra-bpsk / air-* short texts ~0.3-0.7 dB); measure the power over the data part (the transmitter's timeline) instead, then re-check the thresholds quoted for short texts. Done in `margin -- quick` (2026-12-27): there the ultra header (C14, 0.62 s), 4 dB louder than dense data, gave its 5 s cases ~0.5 dB more noise, and ultra-1024qam read 120 -> 59 codewords, a loss `margin -- db` did not find (23.99 -> 23.95 dB); now the noise is taken from the whole data blocks' power and the block cut on purpose is not counted |
| **the lamps show nothing at a weak signal** (the author 2026-12-17, ultra-bpsk through rooms, decoding near the noise) | open: what the lamps measure and why they stay dark when blocks still decode |
| About (author, licences), dated names, auto-save | done; **system requirements** (measured, README + About): open |
| waterfall speed, spectrum plot, colour themes | done |
| **third-party licence texts in the apps** (the author 2026-12-14, found with dav1d) | open: MIT / BSD / Apache require their notice with every binary; the apps name the technologies only (About). A generated list of every Rust crate (`cargo about` or `cargo-deny`'s data, S2), the Kotlin / Compose libraries, dav1d (`core/third_party/dav1d/COPYING`), the fonts (OFL), shown under About and shipped beside the MSI / APK |
| **packet map with the FEC-margin gradient** (the author: in 1.0) | done 2026-12-05: each packet coloured by the bytes its FEC corrected (green / yellow-green / yellow, `rx::margin_class`, DESIGN E34; M-FSK by its LDPC's iterations since 2026-12-23, E86), one line of advice after a reception; not yet seen live |
| **performance presets from a benchmark** (the author: in 1.0) | open: Weak / Normal / Powerful per device class, what runs live and after Stop, default from a short benchmark (snapshot 21) |
| **installers in GitHub Releases** (the author 2026-12-05: no paid code signing; they must install normally from a release) | open: the Windows MSI (`:desktop:packageMsi`, WiX 3) unsigned, so SmartScreen asks once ("More info -> Run anyway"): said in the README and the release notes; the Android release APK signed with our own key (free; the keystore outside git and backed up: a lost key means no update can install over the app); a release checklist: install, update over the previous version, uninstall, on a clean Windows and on a phone |
| PC app's slow first start after an update (the author noticed; later starts 1.7 s) | measured 2026-12-09 (section 1, bug 5): ~2.8 s is the first open of 192 new files (most likely Defender); open: a ProGuard release build with fewer jars |
| **live constellation view** on Receive (the author: in 1.0, 2026-12-04) | done (live check on the phone: next APK); FSK tone energies in its place: an idea |
| typed core API (DECISIONS I2) | done |
| **ML modems for the radios, narrow band** (the author: in 1.0, 2026-12-05) | steps 1 and 2 DONE (E35: the air networks work on narrow + FM unchanged, -0.4 dB from 8 dB CNR, ~20.5 dB at 4 dB; the receiver must follow the clock; V2rf = V2 fine-tuned: +3-5 dB at 0-2 dB CNR, the green / magenta edges sharp, worse on a clean channel, so its own id); next: step 3. Steps: (1) the existing networks over the narrow grid (~400-2600 Hz, ~9x the air airtime: 640x480 in ~10 s) through the FM model (E33), at equal airtime against SSTV PD120 and narrow digital, no training; (2) if needed, fine-tuning from the trained weights on narrow + FM (~1-2 h GPU), down to 0 dB, and against the green bar's blurred edges (E27's observation: a loss in luma/chroma or synthetic colour patches); (3) the modem ids, the narrow header: PROTOCOL + vector + DECISIONS |

## 3. After 1.0

- **The chat, planned by the author 2026-12-30** (each a design first):
  - `/test` in one transmission, a block at each step (now one probe at a time, 1-2 minutes; J25);
  - video in the chat: quality by the user, the bitrate shown, a limit of size by the mode, compressed by itself;
  - an account kept on the device: a key, an id made from it, and a nickname (its uniqueness is not promised); groups after that, where only the admin may delete for all;
  - further commands: `/where` (the partner's place, with its user's consent), `/volume`, `/slow`, `/fast`, `/auto`, `/resend`, `/battery`, `/sos` (`/ping` is done, J34);
  - haptic feedback on the phone (the author, 2026-12-30): a short touch of the vibrator when a message has come, when ours is delivered, when a call rings.
- Asked by the author 2026-12-05, each a design first: switching to a connected audio device
  (USB-C, headset, Bluetooth) with a "use this device?" question, on the phone and the PC
  (covers the USB-C item in 4); a custom sound for the received notification.

- **Voice messages on the PC**: recording needs an Opus encoder there (today "cannot",
  `apps/desktop` Main.kt); playing works.
- **SSTV**: the smear at the right edge in a room (Robot 36's green stripe: an echo
  equaliser from the sync pulses, DESIGN E30 6); receiver mode Auto / Phonon / SSTV and an SSTV view (snapshot 1.0 table); the
  missing modes (Robot 12 / 24 colour, B/W 36, FAX480, AVT, MN / MC); MMSSTV's preamble
  before the VIS and its FSK ID with the callsign; a no-VIS picture placed by its end; an
  SSTV test corpus of several encoders, MMSSTV's engine as a PC-only test reference, never
  shipped (snapshot 25).
- **Receiving other digital picture modes** (the author 2026-12-11, agreed: after 1.0):
  HamDRM / EasyPal (the most used on HF), then maybe COFDMTV, KG-STV. Receive first, so
  their users' pictures show in Phonon. Before any code: (1) licenses (QSSTV / HamDRM are
  GPL: never linked into the core, at most a separate program; EasyPal and KG-STV are
  closed: only from a published signal description; COFDMTV's to check); (2) the
  comparison in our simulator (ROADMAP 4, "Compare with the other picture / data modes"),
  to know what the interop is worth. No dB gain for our own modem: a reach feature.
- **Neural**: models on an NPU (snapshot "Later: NPU"); a neural image codec with an
  integer entropy model (snapshot 19); bigger DeepJSCC trained for days with pause / resume
  and better data (snapshot 23); a model trained down to 0 dB; neural modems' live test and
  speed on the phone; a "repeats" setting (2-4x, +3 dB per doubling).
- **eXtreme** (two modems, done 2026-12-29: DECISIONS B45, DESIGN E99; a shorter start: B46, E100; runs 68, 69; a picture in 0.95 s: B47, E101). Left:
  the 0.95 s live; still shorter: 3 symbols (0.78 s, 10 kB) with a stronger code or a resend;
  a prefix of 5 ms for 10 (+3 %, better on both channels tried); a test sound at 19-23 kHz with the next live run (does the speaker reach that far?);
  the decoding time on the phone; a cable measured, then a denser modem for it (65536QAM); the 7 kHz pilot smoothed over
  200 ms instead of 40 (whole files at 1-2 dB more noise, an estimate); PAPR 13 dB for air-1024qam and -4096qam (+3 dB of
  their own noise, waits for the author's word).
- **Video while it is received** (done 2026-12-29: DECISIONS E15). Left: air-16qam across a room live; HDR videos on Android; a video kept in Storage played there; in the two-way link.
- **Live camera** (new form 2026-12-29: DECISIONS E17; run 73 and what it led to: E18, DESIGN E108). Left: a **live test** of E18 (is the delay constant; across the room by air-qpsk); the phone's heat over minutes; sound with it (Opus); the 4 frames the PC's encoder holds back; narrow and ultrasonic later (the author).
- **The longest texts** faster than air-qpsk at a high SNR (the author, run 72): to be chosen.
- **The short start of air-qpsk and denser** (done, simulated, 2026-12-29: DECISIONS B51, DESIGN E104). Left: **live in a room, required** (the author):
  with the phone in sight of the speaker and not, near and across the room, air-qpsk and air-16qam; if starts get lost, a header of two symbols (0.22 s).
  air-bpsk and room-* keep the long one. **For the radio modes too** (the author, 2026-12-30), for a narrower band; the condition: the header at least
  a little sturdier than the data. A radio (narrow) needs a mark of its own:
  300-2600 Hz, ~80-100 ms by estimate, a way to know an SSB receiver's frequency offset, a tone before it for the VOX; it would save less (0.62 s now).
- **The second pass at once, block by block** (agreed, the author, 2026-12-28; a timing on the phone first): it saves most of
  what movement breaks, but runs at the end of a transmission; a block's soft rounds take 0.03-0.17 s on the PC.
- **The two-way link over air into a good state, before the radios** (the author, 2026-12-30: the radios and their cables come about 2027-01-01, then
  the link by radio is the work).
- **The program has become too complex** (the author, 2026-12-30: "most release functions are there, if not all"; the architecture of what came after v0.7.0
  was never discussed). First a review with numbers and a proposal of what to put together, what to split and what to drop; then the author's yes.
  Since v0.7.0: 44 commits, 15 files each on average; the core 34.5 -> 38.8 thousand lines. Most often changed: `link.rs` (3621 lines), `TxModel.kt`,
  `tx.rs`, `stream.rs` (2816), `segment.rs`, `header.rs`. The longest function: `ofdm_rx.rs` `demodulate_inner`, ~450 lines.
- **The two-way link's steps by the shown SNR** (B44): its thresholds measured again on the new scale.
- **Try harder** after Stop (moved out of 1.0 by the author 2026-12-04): deep
  post-processing of the saved audio on request or automatically. A plain batch pass over
  the saved audio wins nothing over the live receiver (measured 2026-11-29, 20 live
  transmissions), so it needs new receiver algorithms, each measured on live recordings
  first: Chase combining across beacon repeats, decision-directed channel tracking, echo
  combining (snapshot 22, 20). With it: the channel test's verdict level 3 (snapshot 24.2)
  and Try harder for SSTV.
- **Phonon Lite**: both apps without the neural parts (snapshot 19).
- **FT8-compatible reception** (the author 2026-12-11: compatibility is separate work, after
  1.0): WSJT-X's FT8 / FT4 decoded in Phonon; our own FT-style text modes (section 4) need not
  be compatible.
- **A bridge to Meshtastic and a gateway to the internet** (the author 2026-12-11, "months of
  work"): Phonon as the long link through any radio, Meshtastic (LoRa mesh) as the local
  net, a gateway joining them.
- **Streaming modes, experimental and separate** (the author 2026-12-12; the file modems
  keep their design and format): first voice through a radio (Codec2 700-1200 over
  narrow-qpsk ~1.2 kbit/s, Codec2 3200 / Opus over narrow-16qam ~3.3 kbit/s, as FreeDV);
  then voice over ultrasound (Codec2 1600-3200 over ultra-16qam, ~0.5-0.8 s one way: a
  2040-bit LDPC word ~0.32 s, sync ~0.1 s, device buffers 0.05-0.2 s; a 512-bit word for
  ~0.25-0.4 s at ~1-1.5 dB less code gain); a very low-quality video over air / cable only.
  No depth-8 interleaving there (seconds of delay); the phone needs a faster dense-QAM
  decoder (optimisation stage).
- **A PR review bot (CodeRabbit or similar)** (the author 2026-12-11: "not now, later"):
  when outside contributors send pull requests.
- App icon choice in Settings (snapshot 21); callsign style (outline, shadow, fonts).
- **A phone at rest is rarely taken for a moving one** (found 2026-12-31, phonon-api's test `a_test_of_the_channel`): after a burst lost to weak sound a receipt says "moving", so a faster
  step is told for one exchange. 1 of 100 runs of the test before LINK-2.2, 3 of 72 after: not known to be more often. The test fails by it now and then. Not looked into yet.
- **Around the releases** (the author, 2026-12-31). Before the next beta, a must: the README brought up to date, its text and all of its screenshots (they show the old interface). Before the full release: photos of the radios, and perhaps two videos on YouTube, through
  the air and by radio, with a basic edit. After it: spreading the word.
- README showcase with the real app: screenshots, measured numbers, a demo page.
- **All our test data put in order, the most telling of it in the README** (the author 2026-12-24): one table of every live run
  (HARDWARE_TESTS, `out/hwtest/`): the modem, the place, the distance, the SNR, received of sent, the versions; then a few plain facts and
  pictures for the README. Candidates: ultra outdoors by distance (run 47: up to 42 m, the message received while the
  waterfall shows nothing, seven spectra), through three rooms (runs 40, 44), two FRS handhelds (run 46), a picture's airtime beside SSTV.
  Only what was measured live; a computed or simulated number says so.
- Android loopback (AudioPlaybackCapture): maybe never (snapshot 1.0 table).

## 4. Research and ideas (each: measure first, then a design for the author)

**Modulations (DESIGN E36, 2026-12-10), in order of value; nothing agreed yet**
- Loss budget done (DESIGN E37, 2026-12-10); next, each a design first: (a) lower PAPR
  targets: done (TX-10, DECISIONS B7; the live A/B through a radio waits, HARDWARE_TESTS
  4); (a1) the Doppler pilot inside the peak budget (air output peak 0.56 vs 0.5, ~1 dB of
  data on peak-limited channels; needs joint clipping of data + pilot); (a2) sweeps of short transmissions count the louder preamble / headers in the SNR
  (air's "system" 2.4-5.2 dB): measure with long ones or a data-only reference; (b) air's
  channel estimate 1.3-1.6 dB (receiver only); (c) room: resample by the clock ratio
  before the FFT (~3 dB at room-1024qam, 30 ppm); (d) the code 1.3-2.5 dB: only a stronger
  code helps (format, before the freeze; exact LLRs and a bit interleaver: no gain).
  Measured (DESIGN E39, 2026-12-10): 5G NR rate-matched to our 2040 bits gains 0.3-0.5 dB
  with our min-sum, 0.4-0.7 dB with exact BP at 1/2 and 2/3; a design to adopt it (stage A
  the code, B exact BP for failed codewords, C a retry after Stop on weak phones) waits for
  the author's yes. Stage A done (TX-11 / RX-22). Stage C (the author 2026-12-11): streamed
  only (blocks read back from the raw store window by window, never the whole recording)
  and only for the last transmission: retrying older ones would mix segments of
  different transmissions and compete with the live receiver.
- **Long codes, postponed, no date** (DESIGN E39 part 2, 2026-12-10): 5G NR at 8160 bits (4
  packets per codeword) or DVB-S2 short (16200) gain only 0.1-0.8 dB over 5G NR at 2040
  (most at 7/8 on fading), below the agreed > 1 dB for several packets per codeword (a big
  format change, coarse fountain steps for small pictures, 4-8x memory and time per
  codeword). Revisit if: the format gets multi-packet codewords for another reason, or
  large files dominate.
- **The simulation regression's SNR reference** (found 2026-12-10, out/papr_sim): `stream_regress
  sim` sets the noise against the AVERAGE power, so a lower PAPR target shows only its clip
  noise: TX-10 looked like 176 -> 167 complete. At the same PEAK (what a DAC or a radio
  limits) TX-10 wins: 5 modems x edge SNRs, 90 cases, complete 52 (TX-10) vs 48 (old targets)
  vs 40 (TX-10, average reference); air-qpsk snr+2 6/6 vs 4/6. Idea: a peak reference option
  for `sim` (design first: the baselines' comparability).
- **Next after the 5G NR codes (agreed with the author 2026-12-11), in this order:**
  (1) the mistuned-SSB measurement: done (DESIGN E40, 2026-12-11: no shift >= 1 dB from
  -200 to +150 Hz; only -200 Hz costs narrow-qpsk / 64qam 0.5 / 0.5-1 dB; no change);
  (2) COFDMTV: done (DESIGN E41, 2026-12-11: no mode below 12 dB; 2-4 dB ahead of
  narrow-16qam at 10-16 s on fm / ssb; lost on fading). HamDRM / EasyPal: done (DESIGN
  E42, 2026-12-12: four modes; ours 6-12 dB lower at equal airtime, 10 at the robust end;
  EasyPal floors at ~14 dB peak in every mode). MMSSTV, Black Cat SSTV and RX-SSTV: done
  (DESIGN E43, 2026-12-13). All through our channels by the virtual cable (`python/lab/
  loopback_bench.py`: record the program's TX once, play every channel x SNR into it,
  count / PSNR the pictures it saves). Tests through the cable only: nothing from the
  speakers (the author). KG-STV and VARA later the same way.
- **QSSTV's HamDRM receiver, postponed, no date** (the author 2026-12-11): open HamDRM,
  compatible with EasyPal, so only a second receiver of the same signal: it would show
  whether EasyPal's receiver is weak, moving our 6-12 dB lead (E42) by maybe 1-2 dB.
  Mostly Linux (a Windows build uncertain), and a grid of hours. Revisit if: EasyPal's
  results look suspicious against what DRM should reach (E42's ~14 dB floor in every mode,
  E / 4QAM no better than B / 4QAM, may be such a sign).
- **Reception under CPU load (the author 2026-12-11: after the EasyPal runs, short
  tests)**: during the EasyPal grid a simulation on 8 of 16 threads (below-normal
  priority) went with failed receptions at 22-24 dB on fm that pass unloaded; either
  EasyPal or our real-time player (`loopback_bench.py play`) lost audio. Never measured
  for our own receiver (H5 keeps heavy work off the microphone thread, but driver
  overruns are not excluded). Short checks through the virtual cable, a full-core load
  (e.g. `sweep.py`) on and off: (1) our player into our PC app's receiver; (2) the same
  recording played twice, so a player gap shows in the received audio; later the phone.
  2026-12-13: a play into the cable while 200 decodes loaded the CPU broke the bottom of an
  SSTV picture in MMSSTV and Black Cat alike (E43): most likely the player.
- **Cable bench method** (E42's lessons, 2026-12-12): (1) cable transparency first: play a
  known signal, record, align, the difference must be below ~-90 dB (16-bit); (2) then one
  point at 40 dB; (3) then the grid. Record the cable in EVERY point (ours and the other
  programs': `--record-rx`) and mark a point with a gap inside the transmission "invalid,
  repeat" (the cable drops ~10 ms about once per recording, cause unknown). Check each
  recorded TX's start and length (E42 lesson 5: re-record `easypal_B_4_HI_c`, then its
  column alone, ~45 min). More than 3 trials at the key points (3/3 at 3 trials is +-2-4 dB).
- **Timing-slip robustness: built and measured, postponed, no date** (DESIGN E44; the author
  2026-12-13: very unlikely with the buffers on both sides, and the receiver is complex
  enough). A jump of the audio in time (>= 5 ms inserted or lost) in mid-transmission loses
  the block of the jump and every block after it (one segment, no later preamble). Never seen
  in the live corpus (76 recordings, 3031 blocks). The fix is on the local branch
  `timing-slip` (5b7ddc0: a search within +-20 ms after a block that fails with a 10 dB SNR
  drop, taken only on CRC-passing codewords; every check identical, test passes). Revisit if:
  radio or phone recordings show such a jump. SSTV's live sync slips (below) are separate.
- **A lower drive into an FM radio** (E42's PAPR): in the fm channel's limiter our signal
  has 48 % of its samples clipped (EasyPal 13 %) at the programs' natural levels. Measure
  `sweep.py` on fm / fm_fading at several drive levels; then maybe a transmitter policy.
- **Interleaving across blocks** (2026-12-12, after TX-12's depth 8): a convolutional
  interleaver spreading each codeword over K blocks. Depth 16 gained nothing over 8 on
  hf_moderate (~1 s fades), so measure the optimal K on hf_poor and hf_disturbed, where 8-16
  may hit a ceiling; latency (a word ends K blocks later) and memory (~0.13 MB per narrow-qpsk
  block of 8 in f64) for each K. No file-size limit (it is a stream). The cost is the code:
  segment edges, the second pass, retries, Chase.
- **Chase, the rest** (DECISIONS D5): for the FSK modems (they have no SNR estimate yet, so
  Chase is off there; 7/8 is fsk4's default) and in the second pass (only the first pass
  combines today).
- **narrow-wide, 300-3000 Hz** (the author 2026-12-12: "not sure there is a point now"):
  ~+20-25 % rate as one fixed profile the user picks (a one-way link cannot adapt to the
  far radio; the per-modem band `@LO-HI` was removed, B8 -> B15). Costs SSB's mistuning
  margin (E40: -200..+150 Hz held because of the edges) and the radios' weak band edges.
  First measure the radios' response with a swept tone in the cable test (HARDWARE_TESTS 4).
- **Then, decoder / transmitter gains (agreed with the author 2026-12-11), in this order**
  (dB per hour of work; each: a measurement, then a design, code after the author's yes):
  (1) room: resample by the clock ratio before the FFT (~3 dB at room-1024qam, 30 ppm;
  receiver only, item (c) above); (2) Chase combining of repeats (Receiver below; the
  header's `round` is ready): built (D5, RX-23 / RX-24); (3) SC-FDE / DFT-s-OFDM: lowered
  (Modems below, measured 2026-12-12: TX-10 already beats it); then (4) BICM-ID: iterative demapping, the LDPC's soft output fed back
  to the demapper for 16QAM and up (0.5-1 dB in the literature, not measured here; Gray
  mapping gains little from it, another bit labelling would be a format change; 2-4x the
  decode time); measure first with fec-lab.
- Compare with the other picture / data modes (looked up 2026-12-10, sigidwiki and the
  authors' pages; HamDRM / EasyPal / FreeDV+Video publish no numbers): **COFDMTV**
  (aicodix, Android: OFDM, differential QPSK / 8PSK, 6.25 Hz carriers, polar code 2/3,
  up to 5380 B in 9-24 s in 1.6-3.2 kHz, used on PMR446 / FRS / UHF CB: the closest rival,
  no SNR threshold published; its modem is open source, so run it through our simulator
  beside narrow-*, or live with its app through the same handhelds); **codec2 DATAC**
  (FreeDV data modes: DATAC1 0.98 kbit/s at 5 dB, DATAC0 / 3 ~0.3 kbit/s at 0 dB on
  multipath HF; `lab/compare.py --systems codec2` exists); KG-STV (MSK / 4FSK 1200 Bd,
  K=7 code, block resend). Yaesu C4FM (System Fusion) is not comparable: it is the radio's
  own 4FSK RF modulation (12.5 kHz, data up to 9600 bit/s, pictures from a camera mic),
  needing C4FM radios; Phonon goes through any radio's audio.
  Also on the cable bench (the author 2026-12-11): **APRS** (AX.25, AFSK 1200 Bd, packet
  9600): our direct rival on an FM radio's audio (positions, short messages, digipeaters,
  internet gateways); **JS8Call** (FT8's modem with free text and relaying): the reference
  for our text mode on HF; **VARA** (HF / FM, closed) later, as KG-STV.
- A longer smoothing of the Doppler track for air-bpsk / qpsk / 16qam only: +0.1 - 0.2 dB for air-qpsk; denser modems lose
  1.1 dB by it on a moving phone (DECISIONS B26). Postponed, no date (the author, 2026-12-23).
- narrow on FM: narrow-64qam's floor through the FM model with
  --fm-comp; a constant-envelope (CPM) modem only if radios still need it (at most 3-5 dB).
- A chirp (LoRa-like) text mode for SSB / HF: ~27 bit/s from ~-20 dB (3 kHz), 15 dB below
  fsk4; needs its own preamble and header working there. **Stage 1 done (DESIGN E59, 2026-12-17,
  genie sync)**: chirps fail on every HF model at audio chip rates (0.5 ms chips vs 0.5-4 ms
  paths) and equal M-FSK elsewhere (1-3 dB better only through FM); the reference LoRa's hard
  Hamming is 2-4 dB behind soft LDPC. M-FSK + ldpc12 works everywhere: 250..10 bit/s from
  -6..-21 dB, hf_disturbed too; at fsk4's rate (16-FSK) +2 dB AWGN, +4..+9 HF, -1 FM. Chirps are
  **postponed, not rejected** (the author 2026-12-17: "maybe we look again later"; their one
  win is FM, +1-3 dB; a RAKE receiver for the HF paths is untried). **Stage 2a done (DESIGN
  E60)**: Costas arrays in the mode's own symbols (4 a block, 5-10 % of the airtime) and the
  header inside the codeword: real sync costs 0 dB against genie on every channel, with
  clock, offset and drift; detector threshold 3.5 (corpus 3-111 false starts / h, one LDPC
  decode each). Next: stage 2b = the family as **experimental modems** (ids 200-254) in the
  core, fsk4 kept; compared live (FM cable with the Cobras) before deciding fsk4's fate (the
  author 2026-12-17). **Stage 2b-1 done (2026-12-17, TX-20 / RX-36, PROTOCOL 19, DECISIONS
  B19)**: fsk16 / fsk64 / fsk256 (ids 200-202) sent and received by the core (header C in
  each block, a receiver may begin at any block; net 200.7 / 73.4 / 23.9 bit/s). **Stage 2b-2
  done (2026-12-17)**: in both apps' transmit list (folder Radio beside fsk4, below the line
  "FSK"; the author), airtime and texts from the modem table; received as before. Next: the
  APK; 2b-3 the live FM cable test with the Cobras. **Compared with ggwave (done
  2026-12-19, DESIGN E61)**: per bit ours is ahead (fsk16 -6.3 dB vs ggwave Normal +1.4 at
  ~83 bit/s; ggwave's 1-tone MT even with our curve at 45 bit/s); short texts are ggwave's
  (10 B in 1.1-1.8 s against our 6.4-24 s minimum): see "Short texts" below. A design of its own first (modem, sync search beside today's
  preamble, the H2 header's fields, the receiver's CPU, the apps). Candidate family: **16-FSK** (SF4, 250 bit/s, -6 dB; fsk4's rate, a
  possible successor), **64-FSK** (SF6, 94 bit/s, -11), **256-FSK** (SF8, 31 bit/s, -16,
  7.8 Hz spacing ~ FT8's 6.25); SF10 (2 Hz spacing) only for stable radios. Per bit 256-FSK
  is about even with FT8 (-30.9 vs ~-29.6 dB; FT8's figure has its real sync, 27 % of the
  time, and a 50 % decode point), 3x faster, but 2 kHz wide against FT8's 50 Hz. To take
  from FT8: Costas-array sync, GFSK tone shaping (spectral splatter), a-priori decoding; a
  narrow member (8-16 tones at ~6 Hz) only if crowded bands need it. Open: radio drift and
  tuning offsets at 8 Hz spacing, the clock, noise estimates under fading, the sound. A design of its own. Its sound
  (slow chirps can sound like a siren, the reason against chirp preambles in DECISIONS
  C1) does not rule it out: the author 2026-12-11, "who minds picks another modem".
  **Short texts** (open; E61, E62): a 10 B text costs 2 codewords of 2040 bits (fsk16
  9.2 s, fsk64 24 s, fsk256 73 s) where ggwave's MT Fastest needs 1.8 s at -9 dB. (a) One
  codeword (transmitter policy, no format change; measured E62): **done 2026-12-18, TX-21**
  on fsk4 / fsk16 / fsk64 / fsk256 (half the airtime; 0 dB, fsk16 +0.7..0.8); the BPSK
  modems keep two codewords (~+1 dB). (b) A short codeword plus a compact text record (on-air
  format change: PROTOCOL + vector + DECISIONS): 5G NR K 128 loses 1.0 dB at rate 1/2,
  0.35 at 1/3 (E62). Simulated with the real receiver (E63): K 128 at rate 1/3 beats today's
  block by 1-3 dB on ideal / fm / HF, fsk16 0.99 s, fsk64 2.94 s, fsk256 9.7 s; the
  transmitter picks the step by size (2-3 steps, e.g. K 128 / ~400 / today's, each with its
  own Costas pattern so the receiver knows the length; no per-byte lengths: too many
  hypotheses). False codewords: 0 from noise and the live corpus (E63; the all-zero word from
  silence needs a CRC with a non-zero start). **Design agreed (the author, 2026-12-18)**, code
  next session: M-FSK only (fsk16 / 64 / 256); a short block as PROTOCOL 19.2 with its own
  Costas patterns (the detector scores both lengths from one spectrogram; E65: 4 distinct arrays
  in each block, the short block's (0,6,4,5,2,1,3) (6,3,1,2,4,0,5) (4,6,3,2,0,5,1)
  (1,5,0,2,3,6,4); the long block's A B A B -> A B E F done 2026-12-18, TX-22 / RX-38); 5G NR BG2 rate 1/3 from the standard's tables (fec-lab
  gen-table, checked against two sources); a compact record: byte 0 = format (2 bits),
  charset (1 bit: UTF-8 / KOI8-U, RFC 2319, so a Cyrillic letter is one byte), length
  (5 bits, bytes of text, at most 21); the text; CRC-16/CCITT-FALSE (start 0xFFFF); no file name or id (repeats
  known by content). The transmitter sends it for an unsigned, unsealed text that fits, else
  today's path; the apps get an ordinary text. PROTOCOL 19.5 + vectors (code table, block
  symbols, both charsets) + DECISIONS, a short M-FSK case in tx_check (**done 2026-12-18**: the
  code, PROTOCOL 19.5 and vectors, the receiver RX-39, the transmitter TX-23; left: live
  tests with the rebuilt apps, after ultrasonic FSK). The
  **Capacity decided (the author, 2026-12-18): ONE short code, K 192 at rate 1/3** (21 bytes
  of text, fsk16 1.4 s, fsk64 4.0 s, fsk256 12.8 s): the same thresholds as K 128 at 0.5 dB
  resolution, K 256 loses ~1 dB on fm / HF at SF 6 (E63). Postponed, no date: two short codes
  (K 128 + K 192: saves 1-3 s on texts up to 13 bytes, costs a third pattern pair or a decode
  per code, a second table and vectors) and the middle step (K ~400). **The middle step: after
  the 1.0 release** (the author, 2026-12-18): sealed and signed short texts will be used on the
  slow modes too, and neither fits the short record (sealing adds 60 bytes, a signature 64+):
  today they take a long block (fsk256 36 s); a K ~400 code would hold ~50 bytes in about half
  that time (estimate, to be measured as E63).
  **The short code on the OFDM modems** (the author 2026-12-18; after the short block and
  ultrasonic FSK): short192 on narrow / room / ultra-bpsk. Measure the WHOLE path (preamble
  + segment header + one short codeword) against TX-21's two 2040-bit codewords: a 10 B text
  on narrow-bpsk is 7.2 s, its codewords only ~2.2 s (short: ~0.3 s), so ~2 s shorter; the
  short block's gain on M-FSK came mostly from rate 1/3, and on OFDM the header may then set
  the threshold instead of the data (E9): measure which one does.
  **The receiver's CPU** (the author 2026-12-18): measure what the M-FSK search costs now
  (profile stage, live corpus, an hour of noise); if it is expensive, first optimise it
  without loss (no recomputation of old frames, one baseband for all SF, f32); only if it
  stays expensive a cheaper search, and if that costs dB, a switch "slow modes: full
  sensitivity" (on by default).
  **f32 in the receiver** (the author asked, 2026-12-18): the raw audio is already 16-bit, the
  LDPC f32 x 8 lanes, the M-FSK spectrogram f32; the rest works in f64. f32 alone gave the
  LDPC only 1.06x (DECISIONS D1): the gain is SIMD width and memory, so only where the profile
  is heavy (front end 29 %, preamble search 15 % of the receiver, E64's table) and only kept
  with `stream_regress` 0 different or better (an RX version). Phase and time over long
  recordings stay f64. Not urgent: the receiver takes ~6 % of one core on real audio. Also from E61: ggwave has no CRC and gives wrong 10 B texts (up to 8 %): never
  drop ours.
  Also an **ultrasonic** variant (ultra band, 16.5-21 kHz; none of our ultra-* modems is
  slower or more robust than ultra-bpsk): short messages between phones nearby, where the
  channel is weak (phone speakers and mics roll off) and motion's Doppler is 2.5x that at
  7 kHz; chirps / M-FSK need no phase and take a frequency shift. (**Done 2026-12-18** as
  ultra-fsk16 / -fsk64 / -fsk256, TX-24 / RX-40, PROTOCOL 19.6, DESIGN E66, no pilot:
  ultra-fsk16 -7.0 dB still, -7.1 moving, against ultra-bpsk's +1.2 / +12.8, a short text in
  2 s. Left: live tests with the rebuilt apps (laptop -> phone, rooms, a moving phone); **a
  moving phone on ultra-fsk64 / -fsk256** (-4 dB / fails, E66; the pilot did not help):
  **E67 measured** (2026-12-18, numpy prototype calibrated on the core): wfsk64 = 64 tones
  31.25 Hz apart, 128 ms symbols: -18.0 dB still, -14.8 moving (ultra-fsk256 fails), never
  behind fsk256 on ssb / fm / HF (per bit equal, hf_moderate +0.8 dB), 24 % longer; summing
  a tone's neighbour bins does not pay. A per-symbol Doppler tracker (dynamic programming,
  tried only when the plain decode fails) gives fsk64 +2.7 dB moving. **Proposed, waits for
  the author**: (a) the tracker in the core's M-FSK receiver (RX only); (b) then wfsk64 as a
  modem in place of ultra-fsk256 (on-air change); **ultra-bpsk on a moving phone**: +12.8 dB in E66 against T9's "from
  8 dB" (another test): check with T9's own set-up whether something got worse.)
  **M-FSK in real noise: a noise estimate per tone** (DESIGN E69 `mix`, E71; done in
  RX-44, 2026-12-19): the sync was never the problem; with a noise level per tone one
  carrier in band costs nothing (fsk64 / fsk256 / ultra +1..+3 dB -> <= -26 dB), rooms,
  speech and a fan 2-10 dB less (fsk256 speech -7.6 -> -15.4), white noise ~0.03 dB.
  Left: E70 way C live again (the author's go); the bursty rooms (kitchen, office, washing
  machine) stay 6-15 dB over white: impulses inside a symbol, another receiver question.
  **M-FSK: the room's echo as noise, measured on the Costas arrays** (the author
  2026-12-19, open, after the early hint; design first): the receiver knows the symbol
  length, so the echo of symbol n-k lands on the bins of the tones of symbols n-1..n-4
  (E68: fsk16 -2..-3 dB at one symbol back, fsk64 -6.5). The 28 Costas symbols of a block
  are known: the echo profile (dB at 1..4 symbols back) from them, no decisions needed; then
  `noise_levels` adds that echo power to those bins (less trust, nothing subtracted).
  RX only, ~30 lines. E68's bound: ideal removal takes fsk64 three rooms 21 -> 11-15 %
  symbol errors and does NOT save ultra-fsk16 there (29-42 %); nothing on a cable or radio
  (no echo). Check on run 31's room recordings (and the simulator's room channel when it
  exists).
  **M-FSK: the zoom comes late** (the author 2026-12-20, "for several sessions"; FIRST in
  the next session): `mfsk_hint zoomlag` on run 34: a strong fsk16 hint 0.8 s after the
  start, fsk256's short block hinted at 5.0 s; near the threshold no hint, the zoom waits
  for the first block: fsk16 1.8-2.8 s, fsk256 13-15 s (the block 12.8 s). Causes in the
  core: (1) the hint needs ~6 dB over the threshold; (2) the detector's noise reference is
  made per ~2 s block of frames, so nothing is scored before its block is complete (~2 s
  added to the hint and to every decode). Proposed: a causal reference (the previous ~2 s
  for the new frames), false starts and thresholds measured again (E60 / E72); a coarser
  early sign for weak signals measured separately. **2026-12-20** (the author: fsk64,
  "~15 s by feel", laptop -> phone): the core hinted 4.9 s after the start (second array
  a quarter block in, ~3.1 s, + the ~2 s reference), the first block 12.9 s; live with
  screenshots every 0.5 s: zoomed at +5.5 s but EMPTY (a band change cleared the waterfall),
  full only at +12 s = "the zoom with the first block". Fixed: a band change draws the
  rows again from the last 8 s of audio (`Waterfall.kt` redraw, WaterfallTest). The phone
  showed no "block in N s" line: it runs UI v1, the line is in v2 only (section 1 "UI v2
  the only one"). Next (the author 2026-12-20): faster by tiers: a strong signal hinted by
  the FIRST array alone at a high threshold (E72: ordinary sounds reach 11.4 on it, the cap
  20: the margin to measure), two arrays as now, a weak one zoomed with its first or second
  block (the author: fine at the edge); together with the causal reference, else every hint
  still waits ~2 s. RX only; measured with `mfsk_hint` noise / signal / corpus first.
  **Measured 2026-12-20** (`mfsk_hint --arrays 1`, out/e73; goes into DESIGN E73 with step
  1): the first array's score is capped at 13.86 (all 7 cells at the cap). False hints at
  >= 13.0: 0 on 4 h of white noise (max 4.5), 0 on 5.7 h of live audio without M-FSK (max
  11.4: margin 1.6, the two arrays' 8.5 has 0.7 over 7.8), 0-0.7 an hour inside M-FSK
  transmissions (harmless for the zoom: one band for all three). Hinted at >= 13.0: at
  +12 dB over the decode threshold 100 % of blocks for all three; at +6 dB fsk64 78-100 %,
  fsk256 85-100 %, fsk16 2-20 % (the two arrays: 100 % at +6 dB, E72). So by tiers (the
  author 2026-12-20: "the ideas are good"), SNR in 3 kHz: first array >= 13.0 from fsk16
  +6 / fsk64 +1 / fsk256 -4 dB (fsk64 ~0.3 s after the array + the reference); two arrays
  >= 8.5 from 0 / -5 / -10 dB (~3.1 s + the reference); below that the zoom comes with the
  first decoded block (the decode thresholds -6 / -11 / -16 dB). No early sign AT the
  decode threshold is possible: by time t a hint has only the symbols heard so far (7 or 14
  of fsk64's ~370 + the LDPC gain: 14-17 dB less energy), and it searches every frame and
  +-300 Hz (thousands of tries a second), so its threshold must be high.
  Steps: (1) DONE 2026-12-20 (DESIGN E73): the first array as a tier of its own beside the
  two arrays (13.0 / 8.5, `HINT_TIERS`); the author's live fsk64 hinted 0.8-2.2 s after the
  start (was 4.9 s); live UI check on the phone next (needs UI v2 on the phone or the hint
  line in v1);
  (2) the causal noise reference (changes the decoding: RX_VERSION, compare, E60's false
  starts again; design first). Ideas to fill the gap between two arrays and the block:
  (a) a THIRD tier, three arrays = half a block (fsk64 ~6 s instead of ~12), a few dB below
  the two arrays: measure with `mfsk_hint --arrays 3` (~20 min, tool ready); (b) the two
  arrays' threshold lower than 8.5: more false zooms on ordinary sounds (500-2500 Hz for
  about a block, fsk256 up to ~40 s, then back); E72's tables give the rate per threshold.
  Also: `mfsk_hint` faster (~20 min -> ~3-5 min, not measured): the corpus' true block
  starts saved once, later runs score hints only (no LDPC); `signal` with the sent mode's
  detector only.
  **Plain M-FSK through a room's echo: a sequence estimator** — **DONE 2026-12-20**
  (DESIGN E75, DECISIONS B21, RX-47): BCJR + PSP after the plain ways fail; far-room fsk64
  9 / 9 blocks (was 1 / 9), fsk256 through three rooms in simulation. Next, each measured
  in Python first on runs 39 / 40: (a) **turbo equalization** (the LDPC's partial result
  back into the BCJR): **measured in Python** (DESIGN E75 7: run 40 through three rooms 3 / 3
  blocks, was 1 / 3; simulated ~2 dB in rooms, no wrong decode); with the core's math
  (max-log BCJR, min-sum; E75 8) the first pass already gains that and turbo moves no
  simulated threshold (live still 1 -> 3 of 3): **postponed, no date** (the author
  2026-12-20); back if a fresh live recording through three rooms in a quiet flat has blocks
  `e75_turbo.py live core` rescues (the core's design then: LDPC soft output, a
  `phonon-echo` thread, temperatures 0.3 / 0.1 / 0.04); also the clip of the LLRs to +-50
  (70-83 % beyond it) with a factor that fits live and simulated audio both; (b) the echo profile from all
  symbols (decision-directed) instead of the 28 Costas cells (run 40: -4.6 / -10 / -13 dB
  true vs w1 0.25-0.34 measured); (c) a finer frequency sync for the estimator; (d) **the
  same idea for OFDM** (the author 2026-12-20, agreed): the echo beyond the cyclic prefix
  (air 20 ms, room 45 ms; measured tails -4.6 / -10 / -13 dB at 32 / 64 / 96 ms) removed
  iteratively in the receiver (decode, rebuild the previous symbol, subtract its tail,
  decode again): no rate loss, RX only. Simulation first on E74's rooms, room and air
  profiles at several modulations, with and without it (expected: air's low orders go
  farther from the speaker, 4096qam's ~35 dB unlikely through a room); together with (a),
  the same mechanism; (e) **parallel M-FSK** (the author 2026-12-20): the band split into K
  groups, each sending one of M tones at once (e.g. 10 x 64 tones, 32 ms: ~1.9 kbit/s raw,
  ~13x fsk64, each tone -10 dB); noncoherent, so (a)-(c) apply per group; the same grid as
  OFDM with the bits in WHICH carrier is on (OFDM with index modulation in the literature).
  Prior art first (MT63, Olivia, OFDM-IM), then a simulation against the room OFDM on E74's
  rooms at equal rate (the gain metric); sound samples in `out/listen/`; (f) **other
  modulations for rooms, prior art first** (the author 2026-12-20: "дослідимо потім"):
  DSSS with a RAKE (a long pseudo-random spreading code a bit; the echo separates by delay
  and its paths add: the RAKE was invented for it; an ultrasound DSSS at 94.5 bit/s is in
  DECISIONS' prior art) and OTFS (modulation in the delay-Doppler plane, made for channels
  with echo and motion; research level, look for audio uses first). Studied before, not
  repeated: chirp / LoRa (ROADMAP 4: equal to M-FSK except FM), SC-FDE (lowered 2026-12-12).
  Postponed,
  no date: **room-ultra** modems (the plain ultra stay, for outdoors; BCJR already applies
  to them; moved up to section 1 by the author 2026-12-21); **slow echo-resistant OFDM** for rooms (the author: "later, at least
  simulations"). Live, postponed (the author 2026-12-20, a noisy flat): the balcony and the
  far ends of rooms (fsk64 / room-fsk64 / ultra-fsk64), the audible set in the far small
  room, a quiet repeat of run 40's audible part.
  **Echo-resistant modems: frequency hopping, the echo used (RAKE)** — **DONE as an
  experiment 2026-12-20 night** (the author's overnight mandate; DECISIONS B20, PROTOCOL
  19.7, DESIGN E74; TX-26 / RX-46): room-fsk64 / room-fsk256, the room block (4 contiguous
  tone groups, p mod 4; SF - 2 bits a symbol; the echo profile from the block's own Costas
  cells; a RAKE over 4 symbols). Left: (a) ~~live~~ done (runs 38-40: the far room and
  three rooms, room-fsk64 8 % symbol errors where fsk64 fails); (b) a SHORT room block
  (short192 + hopping: a text in ~5.5 s on room-fsk64 instead of 17 s; a fourth Costas set);
  (c) SF 7 (hop128/4c: -8 dB in every measured room at 78 bit/s raw, between the two; a new
  detector size); (d) K per room (the echo profile says how long: K = 8 gained 2 dB through
  three rooms); (e) the room OFDM modems redone on these measurements (item below). The
  original plan, kept for the record (the author 2026-12-20, prior art first: JANUS (NATO,
  FH-BFSK, 13 hops), WHOI Micromodem FH-FSK): (1) measure the room's power-delay profile and the energy
  share in 1..4 symbols on run 30 / 31 (IRs, recordings); the simulator's room channel
  calibrated on run 31 (E68); (2) the echo item above (RX only); (3) an experimental
  `fsk16-hop`: consecutive symbols use disjoint tone groups (a group again only after K
  symbols, when its echo has died), so an echo lands on bins nobody uses, and the receiver
  ADDS it to its symbol (noncoherent RAKE: the tone's energy at the direct and echo delays,
  weighted by the profile measured on the Costas arrays) instead of fighting it. Cost: M / K
  tones a group (fsk16, K = 4: 2 bits a symbol, half the rate); gain to measure (~1-3 dB if
  direct and echo are similar at 2-3 m, plus diversity against the room's notches). Compared
  with fsk16 at equal rate (dB), simulated room and live.
  **The room modems redone** (the author 2026-12-20, after the echo item: "no use from them
  now"): room-bpsk / -qpsk / -16qam ... rebuilt on what the echo measurements and the
  hopping / RAKE experiment show; design first.
  **The order, agreed 2026-12-23** (after live run 44): (1) air on a moving phone: the channel
  followed faster (run 44: a hand costs 10-20 dB): **done, RX-58** (DECISIONS B29, DESIGN E87; its live test on a
  phone waits). Left for later, no date: the codewords already decoded as extra pilots (64QAM in a hand is on
  the edge); a shorter symbol for motion above 14 kHz, where the channel changes inside the 80 ms one (format:
  with the new room modem); (2) this item: DSSS + RAKE, OTFS and a new
  OFDM (Doppler, shorter symbols) against today's room-fsk in one comparison, prior art first,
  then a simulation at equal rate on the measured rooms and with a moving hand: the winner is
  the new room modem; (3) the next on-air format in one change (the author, 2026-12-24: before the
  headers' a-priori decoding, which would otherwise be written twice): shorter header, smaller packets, a longer
  picture id, the robust postamble, and **fewer pilots**: every 4th cell is one today (25 %), RX-58 uses them better;
  every 6th / 8th would be 11 / 17 % faster (1/8 was rejected with the old channel estimate: 3-6 dB for 1024QAM,
  DECISIONS B4, E13), its cost in sensitivity and in motion to be measured, first in (2), where the new OFDM needs the
  answer too. Every number of the format is first sorted into measured / reasoned / habit (the author). What was measured before RX-58 with an OFDM receiver is measured again;
  (4) FT8's a-priori header decoding for every modem (section 1, stage 2 item 2), the slow FSK itself after it.
  **M-FSK: impulses erased** (the author 2026-12-19, open, with the echo item): a symbol
  whose whole energy is far over its neighbours' (a click, a knock: E71's kitchen / washing
  machine) gets its bits' LLRs lowered (a soft erasure); the symbol's bounds are known.
  Check on E69 `mix` kitchen / office / washing machine; white noise must lose nothing.
  **SSTV false VIS on a carrier in noise** (run 34, 2026-12-19, open): during E70's
  fsk64 + one drifting carrier the app reported "SSTV PD 160" and drew noise (the author's
  screenshot; recording `live_20261219_180133`). The VIS detector accepts a steady tone in
  noise; reproduce offline on that recording, then a stricter VIS check (its start bit,
  parity, the 1900 Hz leader's length).
  **M-FSK: an early hint, and start / progress / end shown** (the author 2026-12-19, open,
  after the noise level per tone): the app's zoom and mode appear only once a whole block
  has decoded (fsk16 ~2.7 s, fsk64 ~4 s, fsk256 ~13 s after the start: run 34): the 4
  Costas arrays sit at 0, 1/4, 1/2, 3/4 of the block and the detector's score takes all 28
  cells. Score the first one / two arrays too, at a higher threshold (~6 / ~3 dB above the
  decode threshold), as a hint (mode, band, offset, the block's end) for the zoom and a
  progress bar; after the first block its header C gives the whole transmission's progress;
  an end shown before END_BLOCKS = 2 block lengths when the signal is gone. Receiver and UI
  only; nothing new on air (the author 2026-12-19: no markers between blocks; the start is
  the first block's first array, the end the next block's missing arrays). **Done** (DESIGN E72, RX-45,
  2026-12-20): the first two arrays at 8.5 (the first alone is no hint), the apps' zoom,
  "fsk256 · block in N s", "block 3 of 12 · ~4:10 left", the early end (next block's
  arrays under 1.6). Left: live tests.
  **M-FSK: a short end sound** (**done** 2026-12-20, TX-25, DECISIONS B19: two tones
  1800 / 1200 Hz, the author's choice B of 4; the text below is the plan) (the author 2026-12-19, after the early hint; M-FSK
  only: the other modems end with their postamble): ~0.3 s after the last block, so a
  person hears the transmission is over (a half-duplex radio's "roger beep"); the receiver
  needs none (the last block's flag, the hint's end). Transmitter policy, a TX bump; not a
  steady tone (a carrier gave a false SSTV VIS in run 34): a short downward sweep or two
  different tones; checked that no detector (SSTV, M-FSK, OFDM) takes it for a start.
  A switch in the transmitter's settings, on by default (the author). The receiver may
  also recognise it (a known sweep: one matched filter, cheap) and mark the end with it:
  then a lost last block still ends the transmission at once, not by the missing arrays.
  Design first: the sound, its length, the receiver's mark.
  **A long text shown as it arrives** (done 2026-12-19, every modem): rx.rs sends a text
  message's start received in order every 2 % of K (`TEXT_STEP`), filedata::preview_text
  inflates it (zlib streams) up to the last whole character (cap 256 kB), file_info gives
  it as `message` with complete false, the apps show it grey until the file is checked.
  It stops at a lost block until repair symbols fill the hole; sealed text cannot stream.
  **A family, not one mode** (the author 2026-12-11): the spreading factor trades rate for
  robustness (each SF step: half the rate, ~2.5 dB). **First a reference LoRa exactly as
  specified** (whitening, Hamming 4/5-4/8, diagonal interleaver, Gray-coded chirp symbols,
  low-data-rate optimization), then any change measured against it on the same channels;
  if ours does not win, LoRa's choices stay (the author 2026-12-11, who has worked with
  LoRa: its designers had their reasons: Gray symbols make a +-1 bin slip cost 1 bit, the
  interleaver spreads a symbol over codewords, LDRO drops 2 bits per symbol at SF11-12 to
  survive clock drift, hard-decision Hamming fits a tiny MCU). A soft LDPC instead of
  Hamming is a hypothesis to measure (short packets shrink a long code's lead). Rough
  rates and thresholds for 2.4 kHz (LoRa's own thresholds moved to 3 kHz, the rate with a
  code ~1/2): SF6 ~110 bit/s from ~-6 dB, SF7 ~65 / ~-8.5, SF8 ~37 / ~-11, SF9 ~21 /
  ~-13.5, SF10 ~12 / ~-16, SF12 ~3.5 / ~-21 (130 bytes: 9 s ... 5 min); ultrasonic
  (~4.5 kHz wide) ~1.9x faster at the same SF, but not free: the wider band takes in
  ~2.7 dB more noise for the same signal power (to be checked as the rest). Text encryption as everywhere (DECISIONS
  E3: passphrase, off by default, the amateur-band warning).
- Probabilistic shaping for 256-4096QAM (0.9-1.9 dB) after the loss budget; PAS needs a
  code rate >= 1 - 2 / m.

**Apps**
- **Receive lamps wrong after a successful reception** (the author, run 25, 2026-12-11, the
  phone; an old bug): after an air-4096qam picture arrived complete, the "picture" lamp was
  red and "data" grey. Expected: both show success. Reproduce on the PC too (RULES 3); the
  lamp logic is in the core's status_json and Strings.kt.
- SSTV picture fitting (the author's idea 2026-12-04): **done 2026-12-24**, without a switch (the author): the
  picture goes whole on black by itself (before: cut to cover the frame, without a word), and the crop editor offers the
  mode's own ratio ("SSTV", only for an SSTV mode) to fill the frame, so the user sees and chooses what is cut. A
  mode change never rewrites the crop: thin black bars then, seen in the preview. Left: `compare.py` could give each
  SSTV mode its native size (today one 320x240 reference, Martin M1 padded to 320x256).

**Receiver**
- Chase combining of repeats: built (DECISIONS D5, RX-23; IR-HARQ RX-24); the rest in
  section 4 ("Chase, the rest").
- Decision-directed channel tracking: decoded codewords as extra pilots (dense QAM, motion).
- Use the echo beyond the prefix instead of only removing it (RAKE-like; snapshot 20).
- Header kind as a parameter (the read kind carried through the segment layout).
- B3: a faster preamble search, waits for measurements on the phone.
- **SSTV from a WebSDR** (the author's comparison with MMSSTV and Black Cat SSTV, 2026-12-09,
  HARDWARE_TESTS run 21, screens in out/hwtest/run21; no audio was saved: record again with
  Save audio on). Ours held sync best on a clean acoustic path and once beat MMSSTV, but:
  (a) at the end a readable Martin M2 / Robot 36 picture turned into slanted mush: `finish()`
  (sstv.rs) renders every line again with ONE straight timing fit, while the WebSDR's clock
  wanders (-4231 ... -1741 ppm between and within pictures; -93 ppm from our own sound): time
  each line by its own sync pulse (outliers bridged), and the final picture never worse than
  the live one (RX-16; its "wandered" test fixed in RX-25, DESIGN E43: the live lines are kept
  unless the timing really bends); (b) a Martin M2 picture with real HF noise was not detected at all (no VIS
  read, no sync-pulse find) while MMSSTV and Black Cat received it; the screen kept the
  previous picture and its status. Recordings first, then a measurement and a design.
- **SSTV after the loopback night** (DESIGN E43, the author 2026-12-13), each measured on the
  night's recordings (`out/loopback/sstv_s1/rx_wav`, ~10 s each) before a design:
  (a) **colour scale of the YCbCr modes**: DONE 2026-12-13 (TX-13 / RX-26, E43 5: BT.601
  studio range as MMSSTV); open: the grey modes (still full range, not measured) and a
  second sender's scale (Black Cat's PD 120 by `loopback_bench record`);
  (b) **grain vs sharpness at high SNR**: `pixel_band()` / `pixel_width()` keep the widest
  band from 30 dB up (grain 4.7 vs Black Cat 1.6); sweep that curve, judged by SSIM and by
  the author's eye;
  (c) **live sync slips** (Robot 36: 14 of 20 pictures at >= 12 dB with bands of rows off),
  with the timing-slip robustness work; then a robust slant fit in mid-picture held to the
  end, as RX-SSTV does;
  (d) MMSSTV's LMS filter tested on its own (borrow if it helps);
  (e) levels below -9 dB only if something still decodes there (nothing of ours at -6).
- **Done 2026-12-17: Waterfall band zoom** (the author 2026-12-13 and 12-17): Settings ->
  Waterfall -> Band: Full 0-24 kHz / Auto (default) / Manual from-to. Auto zooms to the band
  of the transmission being received (the core's preamble event carries `band`, from
  `receiver::on_air_band_hz`: the profile's band, ultra shifted up 17 kHz, fsk4 875-1875 Hz;
  SSTV 1100-2300 Hz after a VIS) plus 15 % on each side, and goes back to full at its end.
  A narrower band takes a longer FFT by itself (narrow: 8192, 5.9 Hz a bin, the long window
  the author liked, run 30). Only the UI's `WaterfallModel`; the receiver decodes the full
  band. Open: a live look on the PC and the phone.
- **Waterfall auto-zoom for the slow FSK** (agreed with the author 2026-12-18, not yet
  designed): (c) today the zoom comes only after the first decoded block (fsk16 / 64 / 256:
  ~6 / 18 / 54 s); idea: an earlier event from the Costas sync with a stricter condition.
  (d) The zoomed FFT length is chosen by the column width only, not by the modem's symbol:
  8192 samples = 171 ms smears ~5 fsk64 symbols (32 ms) into one row, and 20 rows/s cannot
  show 32 ms symbols. Choose the FFT by the symbol too (window <= ~1 symbol, rows >= 1 per
  symbol where the CPU allows).
- Very large files: completed objects on disk (~335 MB held at the largest file, DECISIONS
  H2); measure the transmitter's share too.
- Dropouts in the dense QAMs.
- LDPC normalisation 0.8 vs 0.75 on new live dense-QAM recordings (so far 2 : 1 for 0.8:
  0.75 better on live_20261130_191037 #1, worse on live_20261202_162716 and _182940).
- Irregular LDPC codes (open since the review of 2026-11-26): measured in DESIGN E39 (5G NR
  is one, already tuned; our own construction not built: 5G NR is that, ready).

**Tools**
- **Every heavy test on every core** (RULES 3, the author 2026-12-14): `sweep.py` done
  (8 min 53 s -> 1 min 11 s); next pytest through `pytest-xdist` (`-n auto`, MIT; ~2 min ->
  ~40 s) and the Kotlin tests (`maxParallelForks`, each fork its own test home: they share
  `build/test-home` now; ~1.5 min -> ~40 s). Agreed with the author, after B16.

**Modems and format**
- **Done 2026-12-14 (DECISIONS B16, DESIGN E46, TX-14): clicks at the OFDM symbol joints**:
  a 1 ms raised-cosine cross-fade (WOLA) between symbols; out-of-band power on narrow -31 ->
  -66 dB (peak -8 -> -45), every profile 23-35 dB lower; receiver thresholds identical.
  Open: a live look (waterfall, ear) on the PC and the phone, and a live FM test (a real
  pre-emphasis + limiter may gain, the simulator's FM does not).
- **Echo canceller for mixed transmitter versions** (postponed, no date; DECISIONS B16):
  it models the current transmitter's joining (TX-14 cross-fade), so TX-13 audio loses
  -2.7 % symbols on the affected live recordings (17 of 171 worse, one complete lost).
  Option: try both models on a transmission's first block, keep the smaller residual. Worth
  it only if old transmitters stay in use; needs TX-14 live recordings to test.
- **1024 / 4096QAM still click from the hard clip** (DESIGN E46): without PAPR reduction
  the final clip at full scale leaves a -16 dB out-of-band peak on narrow-1024qam (the
  others ~-45 after B16). Options to measure: a mild PAPR target for the dense QAMs (costs
  their in-band clipping noise, which they cannot afford: why they have none), or a soft
  limiter / backoff of the level. Measure first.
- **narrow live below air in a room: ~3-4 dB, not 8-10** (the author 2026-12-13,
  HARDWARE_TESTS run 26, `out/hwtest/run26/`: laptop speaker -> S23+, one position;
  analysed 2026-12-14 from the receiver's block dumps). The first reading (receiver SNR
  air-4096qam 31.4 against narrow-1024qam 22.7) compared different QAMs (each has its own
  transmitter ceiling: air-256 / -1024 / -4096 give MER 25 / 30 / 35 on the same channel)
  and the pilot-based SNR shown, which is 1-5 dB off the data's MER either way. Same QAM,
  MER of the data points: 4096 air 34-36 / narrow 32-35 dB, 1024 air 29-31 / narrow
  28.6-30 dB, 256 air 24-26 / narrow 23-25 dB. Ruled out: the Doppler pilot (narrow's audio
  is untouched, air without dewarping has the same SNR), drift inside a block (MER flat
  over the symbols of a block), the clock (5 ppm costs nothing; residual offset 0.05-0.1
  Hz). What remains, two parts:
  1. echo past narrow's guard (cp 8 ms - backoff 4 ms): the room's response from air's
     channel estimate (12.5 Hz carriers, 80 ms span) has arrivals at 1-3 ms (-18..-20 dB),
     4-5 ms (-26 dB, at narrow's edge) and ~10 ms (-25..-30 dB). ISI + ICI limit: narrow
     ~33-34 dB, air ~37-38, room ~41-47. narrow-4096qam (MER ~31) failed on it. Through a
     cable to a radio there is no echo: it matters only for narrow used acoustically.
     Simulation (narrow-4096qam, 45 dB, arrivals as measured: 1.5 / 2.5 ms -18 / -20 dB,
     5 / 10 ms -26 dB, 12 / 14 ms -30 / -31 dB): first-look MER 42.4 -> 32.3 dB, 70/88
     codewords lost, as live. Rejected (the author 2026-12-14): a longer narrow prefix
     (guard 12 ms: +4-6 dB, but -14 % rate always, also on a cable where there is no echo;
     room exists for rooms). Receiver-only remedies, in this order (each acts only where
     the channel calls for it; air and room have freq_smooth 0 already):
     a. adaptive frequency smoothing of the channel estimate: **done 2026-12-14 (RX-27,
        DECISIONS B17, DESIGN E47)**.
     b. **the late-echo canceller (E26) is broken on narrow / ultra**: its impulse response
        (H1 in a hard 350-2625 Hz mask) rings (sinc tail -21 dB past the 3 ms cut), and
        the cut subtracts the ringing as echo: with a perfect reference and NO late echo
        it injects -28.3 dB, with echo it takes -21.5 only to -28.5 dB. Fine on air (wide
        band, cut at 17 ms). Replacement: RISIC (Kim & Stueber 1998), every symbol made
        cyclic with the FULL response (the ringing cancels): carrier error -25.4 ->
        -45.5 dB with the true response, -30.5 with the H1 estimate (its in-band error
        -31 dB); end to end 70 -> 36/88 lost (estimate) and 15/88 (true response) before
        (a). Prototype outside the repository, genie reference only so far.
     c. a better impulse-response estimate (e.g. from the receiver's per-carrier channel
        prior), to bring (b) to its true-response result.
     Live evidence (HARDWARE_TESTS runs 29-30, 2026-12-17): on the desk at ~50 cm the dense
     modems (narrow-1024qam, narrow / room / ultra-4096qam) fail at ~24-25 dB whatever the
     level; the probe at 5 / 15 / 30 / 50 / 100 cm finds noise 37-72 dB and THD ~0.3 %, but
     the echo outside the prefix growing with distance (raw SIR narrow 17 -> 1 dB, room
     27 -> 11, air 34 -> 5). (b) / (c) extended to the long tail and to room would be the
     receiver-side lever: **postponed, no date** (the author 2026-12-17: interesting, later;
     until then 1024QAM is the room's ceiling at a distance, 4096QAM close or by air).
     d. the FFT window placed from the measured response (model: guard 4 -> 7 ms, +1-2 dB).
  2. the low carriers: 400-600 Hz lose 5-7 dB of MER on narrow, ~2 dB on air. Part of it
     was the frequency smoothing across the steep response edge (-7 dB at 400 Hz; RX-27
     gives +0.5..+2.3 dB there). The speaker's non-linearity is **ruled out** (HARDWARE_TESTS
     run 27): at 0 / -6 / -12 dB the MER stays the same within 1 dB, at the lows and in the
     middle; with the phone ~10 cm from the speaker (more direct sound against the room)
     narrow-1024qam gains ~+8 dB in the middle (~29.5 -> 37-40) and +5-6 dB at 400 Hz. So
     the lows are the room too (likely its longer reverberation at low frequencies), and
     the whole remaining gap is linear: (1b)-(1d) have a live target of ~7 dB (far ~30-35,
     near ~38, simulated without echo 42).
  The SNR the receiver shows depends on the smoothing (narrow-1024qam 22.7 -> 27.0 dB with
  freq_smooth 0, data MER unchanged): its noise estimate is biased by the same smoothing.
  Also to check: room-1024qam is clock-sensitive in simulation (clean 44.6 dB at 0 ppm,
  31.7 at 30 ppm; narrow and air lose <= 2 dB): may be room's missing gain live.
- **The raw BER (`sweep.py`, measured before FEC) does not follow theory**, not even for old modems
  (narrow-16qam at 18 dB 7e-4 against 2e-6; air-64qam 0.34 up to 34 dB): a lost header counts
  as BER 0.5 and clipping / the channel estimate set floors (DECISIONS B15). Measure the
  per-carrier BER of decoded blocks only, against theory with the PAPR target's clipping noise.
- **Digital radio modems under a mistuned SSB** (the author 2026-12-09): fsk4 and narrow-\*
  through a 300-2300 Hz SSB filter with offsets -200 / -50 / +20 / +150 Hz (the WebSDR
  case of HARDWARE_TESTS run 22): does the SNR threshold move from the no-offset one?
  The preamble search covers +-300 Hz, but only +20 Hz (the `ssb` channel preset) has been
  simulated. Done (DESIGN E40, 2026-12-11): no shift >= 1 dB; -200 Hz costs the dense
  modes 0.5-1 dB (cause not measured). Open: 300-2300 against 300-2700 at 0 Hz.
- **Phonon analog (air-analog) needs much work** (the author 2026-12-09): poor picture even
  with a good signal; the smallest frequency offset covers the picture with artefacts at
  once. Large; analysis later. A first lead: its values carry no FEC, so a residual offset
  turns the carriers' phase straight into the picture (digital blocks hide it in LDPC).
  First agreed order (the author 2026-12-13; superseded the same day by "HDA first" in the
  analog ideas below, its measurements now serve HDA's analog part): (1) air-analog fixed first, measured on the
  simulator (PSNR against residual offset 0 / 0.5 / 1 / 2 / 5 Hz and against SNR; where the
  clean ceiling comes from: PAPR clip, channel estimate, phase tracking); (2) then a narrow
  line scan for radios (the same scan on the narrow profile: it inherits the fixes);
  (3) compared at equal airtime through `fm_rf` with classic SSTV (Robot 36, PD 120), the
  neural modems on narrow (E35) and narrow-16qam; DECISIONS F1 ("SSTV covers radio")
  stands unless it wins.
  **Analog ideas** (the author 2026-12-13: all liked; each first gets a study of HOW IT IS
  ALREADY DONE: existing systems, products, open-source code, papers with working
  implementations, what they chose and why; then a small simulator test; then work). Today's analog is part digital (header,
  RS-coded meta frame with keep and the SoftCast variances, QPSK training), part analog
  (the DCT coefficients). Improving it: (1) per-symbol phase / timing tracking from the
  pilots (receiver only); (2) a classical post-filter using the known noise variance of
  each coefficient across neighbouring rows / blocks (receiver only); (3) unequal
  protection: low frequencies with more power or twice (format). New modes: (4) true
  hybrid digital-analog (HDA): the digital part carries a small LDPC-protected WebP base,
  the analog part only the residual (a clean floor on a weak signal, detail without a
  cliff on a strong one; literature: SoftCast, HDA-JSCC; check whether digital-analog FPV
  video links work this way); (5) nonlinear Shannon-Kotelnikov mappings (2:1 bandwidth
  compression, closer to the bound than linear analog: most useful on narrow); (6)
  repetition with combining, also with an earlier transmission (as chase); (7) global
  compaction of the low frequencies for below ~12 dB (E15's weak spot); (8) analog voice
  (SoftCast-like speech over OFDM). Order (the author 2026-12-13, after E27's equal-airtime
  numbers: the line scan alone is 5-7 dB below jscc at equal airtime, ~17 dB PSNR even at
  30-40 dB, and digital x4 is 4-8 dB above it): **4 (HDA) is the main direction** (the
  digital part takes the picture's structure; the residual is noise-like, where linear
  analog is near optimal); 1-2 only as far as HDA's analog part needs them; the plain
  line scan stays as the no-ML mode; then narrow; then the equal-airtime comparison;
  3 / 5-8 when chosen.
- **Digital with graceful degradation** (the author 2026-12-13, part of the same study as
  the analog ideas, prior art first): a digital picture without the one cliff, as a
  staircase of layers. Today the hybrid picture mode (PROTOCOL 3.3, layout 2) is two
  steps (preview on a more robust modem with 100 % repair, then the tiles). Study and
  test: a progressive codec instead of WebP (JPEG XL / libjxl BSD, JPEG 2000: any prefix
  is a picture; check what EasyPal / DRM sends), 3-5 layers with unequal protection on the
  fountain code (Priority Encoding Transmission), hierarchical modulation revisited for
  more than two layers (E36 rejected it for a small preview); then compared at equal
  airtime with HDA (analog idea 4): digital steps below, analog detail on top.
- **The neural modems' picture is poor and nothing in the app improves it** (the author
  2026-12-13): a 480p picture is ~3 s on air whatever is chosen. By design (E27): the
  networks have a fixed ratio (C = 16 latent channels per 16x16 patch, 1/96 of the
  picture's values), so the airtime follows the area only; sizes above 480p are hidden and
  capped (decoder memory, F4); the quality slider is not passed to `set_neural` at all. The
  model's own ceiling is ~31 dB PSNR on a 720p photo live (E27) and ~22-24 dB on E35's
  pictures, so a longer transmission of the same model gains only on a weak signal.
  Options, cheapest first: (a) the UI says that size / quality are fixed for an ML modem;
  (b) the body repeated N times and combined, as a "robustness" choice (weak signal only);
  (c) models with C = 32 / 64 trained as a "quality" choice (hours to days of GPU; joins
  "bigger DeepJSCC" in the later list). Not started; after the receiver review.
- SC-FDE / DFT-s-OFDM for radios: **lowered** (2026-12-12, PAPR on the narrow grid, no
  clipping: plain OFDM 11.7 / 11.8 dB QPSK / 16QAM, DFT-s-OFDM 9.0 / 9.8, with spectrum shaping
  beta 0.3 (-23 % rate) 7.0 / 8.4; our OFDM after TX-10's clipping 5.2 / 7.6). At most ~1-2 dB
  from less clipping at the same peak, and on frequency-selective HF its equaliser lifts
  noise where OFDM's per-carrier LLRs do better. If revisited: SC-FDE clipped to the same
  peak against OFDM + TX-10.
- The live A/B of the PAPR targets through a radio (DECISIONS B7, HARDWARE_TESTS 4):
  ready (`abtest.py` plan "papr"), waits for the radios (the old `clip` plan went with the
  Python twin, DECISIONS I4).
- room-\* against heavy reverberation (E32: room-16qam limited by late echo above ~-13 dB):
  longer prefix, other carrier spacing (TX changes allowed for room-\*).
- Bit loading / skipping notched carriers (E23, HARDWARE_TESTS run 17).
- A Morse (CW) receiver, later a transmitter; a CW callsign ID at the end of a transmission
  (the author 2026-12-09).
- FT8 / FT4 ideas on a branch: a-priori header decoding, WSJT-X-compatible FT8 / FT4 for
  short text, a slow FT8-style FSK for pictures; SC-FDMA vs ACE (radio stage). Our own
  FT-style text modes need not be WSJT-X-compatible (the author 2026-12-11: compatibility
  is separate work, maybe later) and come as a family of rates, as WSJT-X's own: FT4 (4.5 s,
  ~-17.5 dB) -> FT8 (12.6 s, -21) -> Q65 / JT65 (to ~-24...-30 on long periods) -> WSPR (50
  bits in 110 s, ~-29).
- **A compact frame for short text** (the author 2026-12-11, chose this over policy-only
  tweaks): today a ~50-byte text in narrow-qpsk takes ~9-10 s (estimate from PROTOCOL 3:
  lead / tail 0.6 s, preamble 0.43 s, robust header 2.56 s, one depth-4 block ~3 s that is
  ~95 % padding, robust postamble ~3 s), the data a fraction of a second. Plan: (1) measure
  the airtime and threshold of 20 / 100 / 500-byte texts as they are; (2) a design: the
  preamble + ONE short codeword carrying the header's fields and the text together (no
  separate header, no postamble; repeat the whole frame instead), a code made for short
  blocks (5G polar, as 5G's control channel, or our 5G NR LDPC at small sizes; compare
  them), target ~1-1.5 s for 50-100 bytes at the robust header's threshold or better. A
  format change: PROTOCOL + vector + DECISIONS. Relation to FT8 / FT4 (above): those are a
  fixed 77-bit message for very weak signals (FT8 ~-20 dB in 2.5 kHz, 12.6 s); this frame
  is for free text at our modems' SNR; the FT8-compatible mode stays its own item.
  With it: (a) text compression by a built-in language model (Ukrainian + English) with
  arithmetic coding: the author's 443-character message is 788 bytes as UTF-8, 411 with
  today's zlib, 308 as cp1251 + zlib, ~130 with a static model (~2.3 bit/char, an
  estimate), ~80 with a neural one: as much as a modem step; (b) the most robust text
  modes compared at equal rate: narrow-bpsk with a low-rate code (5G NR LDPC to ~1/5,
  no new modem; sync at very low SNR is the hard part) against M-FSK / chirps with LDPC
  (the chirp item above), on fm, ssb, hf_moderate.
- A two-way automatic channel test that picks the modem (a "link report" format; per-band
  bit loading can ride on it).
- ultra-\* receive much worse live than their audible twins: measure (probe over 17-20.4
  kHz, speaker / MEMS response, beaming, Doppler), then fix or label "short range"; their
  SNR marks sit high (refit from ultra recordings).
- Which dense mode becomes the fast default for close acoustics (air-16qam today).
- Cable test (USB-C / line-in): 1024QAM with LDPC 7/8 (~70 kbit/s simulated).

**Content**
- Compression methods for files and text (Deflate / LZMA / Zstandard / Brotli + a dictionary
  for short messages) and lossless pictures (WebP-lossless / PNG / JPEG XL); AVIF / JPEG XL
  vs WebP for photos: measure, then give them numbers (DECISIONS E6).
- Codec2 voice (1.2-3.2 kbit/s; NDK on Android, FreeDATA's DLL on the PC): worth the work?
- Lossy audio links in the channel (Bluetooth SBC / AAC, Opus voice notes, AMR / EVS calls):
  simulate them only if the author wants that scenario (asked 2026-12-03, open).
- **Black-and-white documents** (codec 4, DECISIONS E12; in the apps since TX-17): a live test
  PC <-> phone, and the encoding time on the phone.
- **E37, picture codecs against packet loss**: done 2026-12-14 as DESIGN E51 (AV1 strips,
  AV1 + preview, JPEG with RST, JPEG 2000, JPEG XL at equal bytes, symbols lost, no
  repair). Next: the AV1 preview mode (design first); JPEG 2000 postponed, no date (a
  "very weak signal" mode: +1-2 dB only when cut to 30-90 %, -5 dB whole, OpenJPEG in the
  core); JPEG with RST and JPEG XL rejected.
- **SVT-AV1 against rav1e, postponed, no date** (the author 2026-12-14: "later, but
  interesting"): SVT-AV1 (BSD + the AOM patent licence) is usually faster than rav1e and a
  little smaller at equal speed. Measure against rav1e with asm (DECISIONS E10): bytes at
  equal PSNR and time on the PC and the phone; a C library with its own Android build.
- **Damaged-picture preview**: branch `exp/damaged-preview` (pushed, checks green, kept
  apart by the author): an incomplete whole WebP shown with its missing symbols
  zero-filled and a "damaged" mark (garbage after the hole: VP8's arithmetic coder,
  out/e36). Decide together with E37.

**Core and apps**
- **The live band buffer as f32** (the author 2026-12-11): `stream.rs` `Buffer` keeps f64,
  60 s while idle = ~23 MB per band (~46 MB with the ultrasonic band); f32 halves it.
  Storage only: blocks are read out as f64 and the DSP stays f64. Lossless for 16- and
  24-bit sources (24-bit mantissa); the raw store already keeps the source format. A
  larger buffer would not decode more (a block needs only its own audio + ~1 s margin).
  Check: `stream_regress` identical or within noise, cargo tests. Design first.
- USB-C audio on Android: reopen the stream when the device is unplugged / plugged.
- Long tests by hand (`-Plong`): an 8K picture on air-1024qam (~33 min), a 10-20 MB file,
  the receiver's peak memory over an hour on the phone, with `--ppm 30` (BigBuildTest and
  LoopbackTest exist; these runs: to check).
- A compact packet map in the waterfall's place when the waterfall is off.
- **The PC's loopback input was not used** (2026-12-09, the WebSDR session): with the input
  set to loopback the app still heard the microphone (the laptop's speaker into its mic).
  Likely ours (read in the code, not reproduced yet): RxModel looks the saved input up by its
  label and, when it is not in today's list, passes no device, so Recorder opens the default
  microphone with no word to the user; `loopbacks()` also swallows its error into an empty
  list. The saved input was "Loopback: Headphones", while the WebSDR played on the Speakers.
  Fixed 2026-12-09 (section 1, bug 1; the author chose: record on the microphone with a
  warning rather than refuse). The cause is not confirmed: on 12-09 Windows listed
  "Headphones (Realtek)" as present, so either the list lacked it then or the loopback list
  failed; both now show in the status line and the log.
- The live SSTV picture: done 2026-12-09 (every 0.4 s, section 1).
- **SSTV listening costs ~7 % of a core with no picture** (measured 2026-12-09, PC): while
  waiting, `look_for_vis` runs every 1 s (~50 ms: the 2.5 s window's baseband, a 255-tap
  complex FIR per output sample, + `find_vis`) and `look_without_vis` every 5 s (~97 ms, a
  20 s window); the phone likely 3-5 times more. Ideas: keep the baseband of the window
  between looks (only the new 1 s is filtered), a cheap 1900 Hz leader gate before
  `find_vis`. Measure, then a design for the author.
- A scan line moving over the picture preview while transmitting, for every mode (SSTV: the
  current line; digital: by the share of the airtime sent) (the author 2026-12-09).
  2026-12-14: the receive screen has it now (a white line led by the packets, an amber one
  where the exact rows end, `FrontLine`); the transmit side the same way, with the transmit
  tab's rework. One line or two is open (the author): the sender has the whole picture, so
  probably one, exact to the audio played; maybe the part already sent dimmed during repair.
- **Receiver lab** (the author 2026-12-09; goal: the most robust demodulator with no or
  minimal speed loss): one window, one input (mic, loopback or WAV), several experimental
  receivers side by side with switches inside them (echo canceller, noise reduction, ...);
  each interesting case saved into the stream_regress corpus. The author runs several at
  once on the desktop. A design first. (Noise reduction: little gain expected for LDPC with
  soft weights, maybe some for SSTV: measure.)
- Archiving several files into one transmission (to discuss).
- Send without a pause: sound should start within ~0.5 s of Send on the device; where the
  preparation is slower (the neural encoder on a phone, Argon2id, very big files) Build
  stays as its own step so Send can start at an exact moment (a radio). Measure on the phone.
- Simulation: measured room impulse response sets; a port of the radio model to
  `channel.rs` only with the author's yes.

- **From the related-projects study** (approved by the author 2026-12-06; details by code
  in `notes/related-projects.md`, the author's local notes, not in the repository):
  - receiver fuzzing with `cargo fuzz` (S1, singled out); sync % / ok % split in live
    results, simulated results never in real-air tables (S4, singled out);
  - `cargo-deny` for licences (S2); a warning when OS voice processing is on (S3);
  - compare the radio modems with ProjectUltra's HF table (U6); measure ggwave against
    `fsk4` / `narrow-bpsk`: is 16-FSK better per bit (G6, done: DESIGN E61); try sonance against Phonon in
    the simulator and live (S6);
  - ProjectUltra as one example (not a reference) for the future two-way protocol (U7), after U6.
  - per-carrier erasures, impulse blanker (U4); CSS profile, chirp-code preambles (S5);
  - for spreading, later: browser demo in WASM (G1), README video with sound (G2),
    `pip install phonon` (G3), short-text airtime (G4: measured in E61, see "Short
    texts" in the M-FSK item), receiving ggwave (G5).
  - "send more": continue the fountain on request, BSR-like (P3); an unattended station:
    schedule, headless Linux / Pi, on-receive hook (P4).
  - from LOMP: modes in plain words + "start safe, step up / back" tips (L1); a simulated
    self-test with no sound (L2); README Privacy section (L3) and versions table (L5);
    a single-file web app supports G1 (L4).
  - from quiet: a cable profile for the reserved AXP-1, measure `air-*` over a cable first
    (Q1); two links in separate bands for full duplex in a room (Q2); browser audio
    processing off for G1 (Q3); modem parameters as data for a local lab mode (Q4); measure
    its robust profiles beside ggwave, the author found the demo fairly robust (Q5).
  - preamble kept (Costas + blip, C1); ideas: a Zadoff-Chu training symbol for channel
    estimation (X1); a longer preamble if a ~-9 dB modem comes from G6 (X2).

### ~~ultra-fsk4~~ (the author 2026-12-17; closed 2026-12-18)

The ultrasonic band had OFDM modems only. Closed by the ultrasonic M-FSK modems (TX-24,
DESIGN E66): measured against ultra-bpsk on an ultrasonic channel with motion, ultra-fsk16
won by ~10 dB still and ~21 dB moving; a 4-FSK is not needed (the M-FSK family is more
robust per bit).

## 5. Hardware

- **Radio tests** (the author 2026-12-06: the next big step; a video of a picture through
  a radio is the strongest thing to show): first a **cable test with no transmission**
  (the Cobra FRS-100 band is not allowed in Ukraine), on air only with an allowed radio /
  band (PMR446, LPD) after checking the rules; measure every modem group, the channel
  test's verdict, the radios' passband (U3). Results: HARDWARE_TESTS.md 4.
- **HF on air through a licensed amateur, received by WebSDR** (the author's idea,
  2026-12-11): a licensed operator transmits our narrow modems (and EasyPal / SSTV for the
  same path) on an HF band where data / pictures are allowed in their country; we receive
  through public WebSDRs at several distances, recording the WebSDR's audio (the PC's
  loopback input, see "The PC's loopback input" below). The first real HF channel for our
  modems (E42 asks this: DRM's home channel hf_moderate gives our smallest lead). Before
  it: the operator's band plan and rules (CLAUDE.md 7; no encryption), test files
  without anything personal, a schedule. A WebSDR adds its own path (SSB filter, AGC,
  lossy audio stream, clock): measured before with SSTV (2026-12-09), so a known part.
- **Acoustic range test** (the author 2026-12-11, after the robust text modes exist): two
  phones outdoors, distance in steps, the audible band and ultrasound apart, from air-bpsk
  to the most robust modes. Rough budget (to be measured): ultrasound ~35-40 dB SNR at 1 m
  from a phone speaker, air absorption ~0.3-0.5 dB/m at 16-20 kHz (the limit), so ~40-60 m
  in quiet open air for a ~-20 dB mode, ~15-25 m for ~-8 dB, walls stop it; audible 1-3
  kHz: little absorption, ambient noise the limit, hundreds of metres in a quiet open place
  for a ~-20 dB mode, tens in a street. Keep ultrasound levels sane (dogs, some children
  hear it).
- **Waterfall and sound of our modems through the simulator's channels** (the author
  2026-12-11, after EasyPal's waterfall in the cable test): for each narrow / air modem and
  channel, the clean and the channel-distorted audio as WAV plus a waterfall picture, the
  way EasyPal shows its own; to look at and listen to (pilots, fading, clipping). Light:
  channel.simulate + a spectrogram, no receiver run.
- **A continuous pilot for radios, postponed, think first** (the author 2026-12-11: "it
  works well without it"): DRM / EasyPal sends a few boosted continuous carriers (frequency
  reference) besides scattered pilots; ours: scattered pilots + the preamble's frequency
  estimate, no loss from -200 to +150 Hz mistuning (E40). A continuous tone costs power
  and some PAPR; it could help only where the channel changes fast within a segment
  (fm_mobile). Only after a measurement on fm_mobile shows a loss that the scattered
  pilots cannot follow.
- **Radio by a ready-made cable, nothing to solder** (the author 2026-12-27: neither the author nor the users want to; prices of that day, without delivery). None of these is tried with Phonon yet.
  - Today, any radio: the phone beside it, no cable.
  - Baofeng / Quansheng / Kenwood K1 plug: BTECH APRS-K1 PRO (USB-C sound card, keys PTT by itself when there is sound: nothing to write; one complaint of a tablet that did not key), or AIOC (from $25, open hardware).
    AIOC can key by the sound itself too (its firmware from v1.3.0: PTT source VPTT, set once from a PC): no COM port needed then.
  - A pair to test with, nothing to solder (advised to the author 2026-12-27, not decided): two Quansheng UV-K5 (1300-1670 UAH each; not the V3 / K1) with AIOC. M0LTE/quansheng-packet (Apache-2.0) gives that pair a flat
    audio path, no squelch, sound 16 ms after PTT; packet-net/pdn-soundmodem plans FM OFDM through it (issues 825, 1068: never on the charger during a test, it modulates the carrier).
  - The author's Cobra FRS-100 (HARDWARE_TESTS 4), and Icom handhelds: Digirig Mobile $54.95 + its Icom HT cable $20.95, about $76 for one radio; the seller names the FRS100, from an "unverified" list. Before that is
    bought: an Icom two-pin headset with PTT (TE-S103-I, 185 UAH in Ukraine) shows whether the plug fits and keys the radio.
  - NOT Kenwood's plug in the Cobra: the two jacks have the opposite functions.
    Postponed, no date (the author, 2026-12-30): a passive adapter from the AIOC to Icom-like jacks (the Cobra): the two sounds crossed, a common ground, a resistor from PTT to the microphone's contact; how the Cobra is keyed
    is to be measured first. Firmware cannot do it: each contact of the AIOC has its own circuit.
  - The author, 2026-12-30: two AIOC (firmware 1.4.1) come that day, Quansheng K1 radios the next. The AIOC keys PTT by the sound itself (PTT1 source VPTT, VPTT_TIMCTRL 800 = 50 ms: its usual 20 ms are as long as our own gaps). The link by radio is by cable alone, keyed by VOX or the interface (DECISIONS J31).
  - To write (a design first, when the radios are here): **PTT by the interface's COM port**: AIOC DTR = 1 and RTS = 0, Digirig RTS; a choice in Settings -> Radio, on the PC first, then Android (a USB serial library).
    Released at the end, on an error and by a time limit whatever happens (P1).
- **PTT control** (the author: a cable that keys PTT makes reception and use much better;
  today VOX, a one-way transmission by hand too): a design first. PTT kinds (U1), lead / tail and the deaf window
  after sending (U2), always released + a transmit time limit (P1), a lead tone for VOX (P2).
  **PTT tone on the other channel** (design agreed with the author 2026-12-09; code when the
  cable exists, to check it live): Settings -> Radio -> "PTT tone (cable)": off / right /
  left, off by default; when on, the data goes on the other channel (the cable standard:
  data left, tone right) and the Speaker choice is locked. A ~1 kHz sine at ~0.9 full scale
  (the interface is not known yet: tune it then), from 300 ms before the data (choice
  300 / 500 / 1000 ms; the author: not less than 300) to 100 ms after it. In the core
  (phonon-api's stereo conversion and the signal reader) so the PC, the phone, WAV saving,
  the channel test and the queue all follow it; the core reports the lead in frames so the
  packet map stays aligned. Not on air (the radio gets the data channel only): no PROTOCOL
  change, a DECISIONS entry. Checks: a core test of both channels and the frame count; the
  plain signal byte-identical (tx_check hash). Persisting the Speaker choice: with the cable.
- From OpenPal: a cheap-kit guide (Baofeng + K1 cable + USB sound card) after the tests (P5).
- An SDR receiver to measure the radios (RTL-SDR Blog V4 to receive: deviation, emphasis,
  VOX timing, IQ recordings; ADALM-Pluto only if transmitting). Technical notes for LPD433
  (ERC 70-03): a 10 % duty cycle in part of 433.05-434.79 MHz matters for minutes-long
  transmissions, 434.04-434.79 MHz has none at 10 mW / 25 kHz; an SDR transmitter needs a
  433 MHz band-pass filter. A cable with attenuators stays the better measurement.
- Later, SDR as its own RF protocols (complex baseband, 100 kHz - MHz wide), receive-only
  first (snapshot "Later: SDR").

## 6. Before the format freeze

- **Short headers inside a two-way link** (postponed, no date; the author 2026-12-30: "when all the rest is sorted out"). The partner knows the ladder, the
  object and, after the first burst, its sizes: ~40-60 bits of fields for 152, half the time on air. The CRC of 24 bits stays (16 would save 5 % and let 256 times more
  chance headers through). Gain: narrow-bpsk / -qpsk 2.05 -> ~1 s, room-* 0.80 and ultra 0.62 -> 0.2-0.4 s, nothing for air-qpsk and up; 1-3 % of a long burst, more of a
  short one. Cost: a second header format, and the full one until the partner has heard one. Estimated, not measured.
- **A shorter header** (the author 2026-12-17: the gain goes into a SHORTER header, not a
  stronger one; it must not be the bottleneck, and there is no point in it being stronger
  than the data). Step 1: repack the 24 bytes to ~19 (version + flags, fec + rv, layout +
  round in one byte each, the two reserved bytes gone): 40 -> 35 on air, robust 2.56 -> 2.24 s.
  Step 2: a soft-decoded short code instead of hard RS(40,24) (D1 found LDPC 2-3 dB over
  hard RS for packets; FT8's LDPC(174,91), 5G's CRC-aided polar code for short messages):
  measure first, a header-only simulation (RS hard / RS soft / 1-2 candidates, fm,
  fm_fading, ssb, hf_moderate); if it gains < ~1.5 dB, no format change. Estimated: robust
  header ~1.2-1.4 s at today's robustness. One version bump or two: decided after the
  measurement. Postponed: the modem in the preamble's pattern, layout / size moved into the
  first packet, no header at all (each has a cost: search CPU and false alarms, a later
  layout, guessing); they return with the slow (chirp) modes, whose header must be
  rethought anyway (a 40-byte header is ~27 s at SF10).
  Measured (DESIGN E57, header only): CA-polar L=8 beats hard RS(40,24) by 2-6 dB at
  2.24 s and equals it at 1.60 s (200 bits); the header has a 2 dB margin over fsk4's data
  after RX-34, more on the other modems: the candidate is 19 bytes + 5G's CA-polar,
  ~200-240 bits (1.6-1.9 s).
- **The postamble in the robust kind** for the robust-header modems (E57: its fast header
  reads 8-15 dB above the segment headers, never on fm fsk4 / hf_poor; RX-33's late join
  and "guessing" lean on it): +2.3 s per transmission today, ~+1.3 s with the short header;
  with the short header, one version bump.
- Review the packet / header / segment layout once more; remove the reserved header bytes
  16 and 17 (the custom band) with one version bump (byte 3, the RS parity until
  2026-12-10, carries the redundancy version `rv` since 2026-12-12, DECISIONS D5).
- **Drop the modems nobody needs** (the author 2026-12-24: "all the spare ones, which ones we will work out"; not now): before the
  freeze and before the ids are renumbered. First candidates: ultra-qpsk and ultra-bpsk, ultra-room-\* being never worse at the same speed
  (run 47: qpsk 9 against 7 of 11, bpsk 11 against 9); wide-room against air, and the slow OFDM (room-qpsk-x*, ultra-qpsk-x*) against the M-FSK, once compared live.
  Kept in mind: walking, only fsk64 / room-fsk64 pass in ultra. Decide from the table of all live runs (section 3).
- Modem ids (DECISIONS C6): remove the retired ids, renumber in a fixed order, experimental
  modems to 200-254.
- Reading older header versions: optional (today a receiver reads its own version only).

## 7. Studied and NOT adopted (keep the reasons)

| idea (source) | why not | where |
|---|---|---|
| FM line scan like SSTV, 12 channels in parallel (author's idea) | 2-4x the airtime for the same quality, smears in rooms; the same line scan over OFDM won | E15, DECISIONS F1 |
| Faster 4-FSK for FM, 500-600 baud (review) | narrow-bpsk is faster at the same thresholds; same code loses 6-12 dB | E8 |
| Soft-decoded header (polar) (review) | the header never fails first; where it fails, the preamble fails too | E9 |
| Uneven QAM across the air band (Wi-Fi 8 UEQM) | same speed-for-SNR line as the uniform modes | E10 |
| Hierarchical modulation (DVB-T) for preview + detail | gains only where the base takes most of the weak receiver's capacity; a preview is a small share, time sharing as good or better | E36 |
| DCM (Wi-Fi 6) | a repetition code; LDPC 1/4 would be stronger; codewords already span all carriers | - |
| Subband puncturing with a mask (Wi-Fi 7) | one-way: the sender cannot know the receiver's noise; the profiles + E7 cover it | DECISIONS B8 (superseded) |
| Zadoff-Chu preamble (LTE) | chirp: frequency offset becomes timing error; sounded like a siren | DECISIONS C1 |
| Decision-directed noise estimate (E7 variant) | lost badly on HF fading | E7 |
| A frequent sync word (LRPT) | replaced by the postamble | DECISIONS C4 |
| ACE for PAPR | 0.1-0.5 dB more than clipping harder | E18, DECISIONS B7 |
| Lower RMS as headroom for the dense modes | removes the clean floor but costs more SNR than it gains | E12 |
| "clean-\*" presets | not worth it (the author) | DECISIONS B11 |
| Deeper air interleaving alone | dropouts got worse without per-symbol weights; with them a 1 s dropout costs more | E17, DECISIONS D3 |
| Dithering / 1-bit pictures | no saving over grey; only a display matter | DECISIONS E5 |
| Public-key encryption, size padding | "military radio level, not needed" | DECISIONS E3 |
| An early stop for hopeless LDPC codewords | nothing separates them safely from late decoders | DECISIONS D1 |
| Tiling the neural networks over a big picture | borders, untested quality | DECISIONS F4 |

## 8. Related projects (checked 2026-12-06, GitHub)

ggwave, quiet, ProjectUltra, sonance, LOMP, OpenPal, AudioModem, hamtransfer; outside
GitHub EasyPal / KG-STV, VARA, ARDOP, FreeDV, fldigi, JS8Call. None has the whole of Phonon.
Study notes and takes (codes U / G / S / P): `notes/related-projects.md` (local).
