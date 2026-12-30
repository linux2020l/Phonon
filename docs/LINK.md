# The two-way link

Two people exchange texts, pictures and files over one channel, taking turns. A device tells the other what it did not get, and only
that goes again; the modem is chosen by how well the partner is heard. Experimental: tried through the air and by ultrasound, not yet by radio.

This file is the link's own specification, as PROTOCOL.md is that of a one-way transmission. "P 19.5" = section 19.5 of
[PROTOCOL.md](PROTOCOL.md). Why it is so: [DECISIONS.md](DECISIONS.md) J1-J5. How it was tried: ROADMAP 1, "Half-duplex link". Its versions: [VERSIONS.md](VERSIONS.md).

| | what | who needs it |
|---|---|---|
| 1 | a session, step by step | everybody |
| 2 | version | everybody |
| 3-8 | what goes on air, and the pauses the partner counts on | **normative**: both sides must have it alike |
| 9-11 | states, times, losses, the choice of speed | how our station behaves; another may do it otherwise |
| 12 | code, vectors, simulators | who changes it |

## 1. A session, step by step

By ultrasound, a picture of 40 kB, nothing lost (seconds of `link_audio session 2 18 0 40000 1 trace`; the tap after 4 s):

| time | who | what | in |
|---|---|---|---|
| 0 | A | **call**: "A calls B, by ultrasound, session 22581" | frame, 2 s |
| 3 | B | shows the card "A is calling"; its device says at once **"it rings"** (a frame, 2 s; not by radio), and A calls no more; the user taps Answer | |
| 7 | B | **answer**: "B is here; send at step 5" (how well B hears A) | frame, 2 s |
| 11 | A | **burst** 1: 52 packets at step 5. Short: that step has not been tried yet | ultra-room-64qam, 13 s |
| 26 | B | **receipt**: "282 packets missing, go on at step 5" | frame |
| 29 | A | burst 2: 204 packets, 45 s at the most | |
| 76 | B | receipt: "78 missing" | frame |
| 80 | A | burst 3: 88 packets, a tenth more than asked for | |
| 102 | B | receipt: "0 missing" | frame |
| 105 | A | the message is marked "delivered" | |

The data are ordinary one-way transmissions. The link adds the frames, and the rule who speaks when.

## 2. Version

**LINK-2.2** = `LINK_VERSION`.`LINK_REVISION` (`link.rs`).
- **LINK_VERSION**, on air in the call and the answer (3 bits, 1-7): sections 3-8 as they stand. Stations with different ones do not link, and both users
  are told so. It grows with a **published release** whose sections 3-8 a station of the release before would not understand, not with every build (the author, 2026-12-30). 1: v0.7.0, the first
  release that has the link. 2, the next one: contents in packets of version 5 (P 9); room-qpsk-x7 with symbols half as long (P 20), the short room block of SF 4; a receipt says how the channel moves (3),
  steps for a phone that moves and of 1024QAM (5); how long a silent link stays (3); marks of messages (4); "it rings", and a call that says that it is the last one (3, 8).
  The builds between the two counted 2-5 for these (VERSIONS): two of them must be of the same day.
- **LINK_REVISION**, not on air: how our station behaves (9-11). One more when that changes, 0 again with a new LINK_VERSION. Any two
  revisions of one version understand each other.

The app shows it beside TX and RX, and every log of a session begins with it. No encryption and no identity yet: a name is what its sender typed.

## 3. Frames

A frame is a 24-byte record of P 19.5 with format 1, in one block of its own. All integers big-endian.

| offset | size | field |
|---|---|---|
| 0 | 1 | bits 7-6 format = 1; bits 5-3 type; bits 2-0 by the type |
| 1 | 2 | session: a random number the caller chooses |
| 3 | 19 | by the type, the rest 0 |
| 22 | 2 | CRC-16/CCITT-FALSE of bytes 0..22 |

| type | bits 2-0 | bytes 3 .. 21 |
|---|---|---|
| 0 call | LINK_VERSION | `kind, last + 5 closes + 25 pause` (1), the caller's name (9), whom it calls (9; empty: anybody) |
| 1 answer | bit 2 want | `pause << 4 \| step` (1), the answerer's name (9), LINK_VERSION (1, at offset 13), closes (1, at offset 14) |
| 2 ask | 0 | object (2), silent (1): seconds since the asker last heard the partner, at most 255 |
| 3 receipt | bit 2 want, bit 1 last, bit 0 more | object (2), missing (2), symbol (1), `moves << 4 \| step` (1), map (13) |
| 4 goodbye | 0 | - |
| 5 text, 6 the last piece of a text | bit 2 more, bits 1-0 part | n (1), letters (18) |
| 7 it rings | 0 | the name of whoever is called (9) |

- **Names** and text letters: KOI8-U (P 19.5), padded with 0; a name at most 9 letters, one KOI8-U has not is "?".
- **kind, last** (call): 0 radio, 1 air, 2 ultrasound, the ladder of the session (5); 3 air, 4 ultrasound, and the caller says no other call by itself (8). By radio a call is always the last.
- **step**: the ladder's step the partner may send at.
- **moves** (receipt, 2 bits; the two over them are 0, a receiver does not heed them): how the channel moves by what the receiver heard last: 0 not known, 1 it is still, 2 it moves, 3 it moves fast. For the partner's log
  and screen; the step that fits is named already.
- **pause**: how long the sender takes before it transmits (a VOX tone), by its place in 0.2, 0.5, 1, 1.5, 2, 3, 4, 5,
  7, 10 s. Both sides keep the longer of the two.
- **closes**: after how long a silence the sender's user wants the link closed: 0-4 = 5, 15, 30, 60 minutes, never. The shorter of the two holds; by radio "never" is an hour.
- **part**: 0-3, the piece's place in its text. **more** (text): another piece follows in this transmission.
- **want**: the sender of the frame has an object of its own to send. **last**: and goodbye. **more** (receipt): a short text
  follows in the same transmission.
- **missing**: how many more packets of `symbol` data bytes the receiver needs, i.e. K less the fountain decoder's rank;
  0 = the object is whole, 0xFFFF = nothing of it was heard. **object**: the content's image_id (P 8); a short text n: 0xFE00 | n.
- **map**: which parts of the object are here, for people: with K source packets and c = min(K, 104) cells, cell i (bit 7 of the
  first byte first) stands for packets floor(i K / c) .. floor((i + 1) K / c) - 1 and is 1 when all are here. All 0: not told.
  Of a short text: cell i = its piece i, `missing` counts pieces (at least 1 when the last was not heard), `symbol` = 18.
- A receiver of another LINK_VERSION reads only the names (an answer's version is at offset 13, a call's in byte 0) and tells its user.

**What a frame goes in** (normative): by radio the short block of fsk16 (P 19.5). Through the air one of three kinds: room-qpsk-x7 (P 20),
the **short room block** of SF 4 or that of SF 6; by ultrasound ultra-qpsk-x7 or the same two moved up (P 19.6). The short room block is
P 19.7's room block with one short192 codeword instead of ldpc12: N = 576 / (SF - 2) data symbols, the interleaver over 576 as
P 19.5, and Costas arrays of its own, in frame order (2, 1, 6, 4, 5, 0, 3), (0, 1, 5, 3, 6, 2, 4), (2, 3, 0, 6, 5, 1, 4),
(5, 0, 4, 2, 1, 3, 6). SF 4: 288 data symbols, 316 symbols of 8 ms, 2.528 s; SF 6: 144, 172 of 32 ms, 5.504 s. A receiver hears all three.

**The short receipt** (normative): a receipt with missing = 0 and more = 0 may go in half the time, in the kind of frame it would go in. A linked station hears both forms. Its 8 bytes: session (2), object (2),
`moves << 4 | step` (1; the two high bits 0), `want << 7 | last << 6` (1; the rest 0), CRC-16/CCITT-FALSE of those six (2). The message of the short code is these 8 and 16 zeros. Of the codeword's 576 bits only the L
that some value of the 8 bytes makes 1 are not known beforehand ("open", in their order in the word); the receiver takes the others for certain zeros.
- M-FSK (radio: SF 4 plain; air and ultrasound: SF 4 and 6 hopping as the short room block): the first 232 open bits, interleaved over 232 as P 19.5, in N = 232 / 4 data symbols (plain and SF 6) or 232 / 2 (hopping SF 4).
  Costas arrays, plain: (1, 4, 0, 5, 6, 3, 2), (4, 3, 6, 1, 2, 0, 5), (2, 3, 1, 5, 4, 6, 0), (6, 0, 3, 5, 4, 1, 2); hopping: (6, 0, 2, 1, 4, 5, 3), (5, 2, 0, 6, 1, 4, 3), (1, 3, 6, 2, 0, 5, 4), (3, 5, 2, 6, 0, 1, 4).
  0.688 s; 1.152 s; 2.752 s.
- room-qpsk-x7, ultra-qpsk-x7: P 20's block of 5 symbols (0.9 s; q = 106, by ultrasound 116) or of 4 (0.72 s; q = 107, 117); its bits: the open ones in the order of P 20's interleaver over 576, repeated as there.
  Both lengths are on trial: a live test is to say which stays (DECISIONS J29).

| kind | takes | passes (simulated, DESIGN E90) |
|---|---|---|
| 1. room-qpsk-x7 / ultra-qpsk-x7 | 1.4 s | an echo, and a hand that moves the phone (audible: to 20 cm/s; ultrasonic: not 6) |
| 2. the short room block of SF 4 | 2.5 s | a walk too; not the longest echoes |
| 3. the short room block of SF 6 | 5.5 s | those too, and a signal 6 dB weaker than the second |

A frame that was not answered goes again in the next kind, after the third by turns in the second and the third (DECISIONS J13); a reply goes in the kind its frame came in, or in a shorter one: that of our last receipt, when the partner simply went on after it within 30 s (DECISIONS J33: one device can hear well and be heard badly).

## 4. Objects

Every object is one fountain object (P 9), its image_id over that object alone:
- a **short text** (at most 4 x 18 letters of KOI8-U): frames of type 5, the last of type 6, part 0, 1, ..., one after another in
  one transmission. No packets; a receipt with missing = 0 says it came, another one which pieces did: only the rest goes again;
- a **longer text**, and through the air at a good SNR any over one frame (11): the wrapped file (P 11.1, flag text) as layout 3 with one object; its words begin with the letter 5 and the message's number n in 2 letters, `0x30 + (n >> 6)`, `0x30 + (n & 63)`;
- a file: the same without that;
- a picture: P 10.4's object, codec 3 or 4.

**A message's number** n (1 byte) is its name for both sides, in marks too: object 0xFE00 | n. The sender counts them up.

**Several messages** go together, as one short text or one longer one, with one receipt: between two of them stands the letter 5, and the next one's number is one more
(two such letters in a row: a number left out). The first one's is n of the frames, or stands before the words of the object. What is lost of them is a piece or a packet, and only that goes again.

**Marks**: a text, or a picture's caption, may begin with 4 letters: a control letter 1 (a reply to), 2 (these words instead of), 3
(take away), 4 (the rest of that object will not come), then three letters `0x30 + d`, d = 6 bits each, the high ones first, of the 18 bits
`own (1) | 0 (1) | object (16)`: the message it speaks of, `own` = 1 the writer's own. After 3 and 4 no words follow.
Either side may take away any message, its own or the other's (3, `own` = 0); an edit (2) of another's message is not heeded. Four marks are between the two programs:
- 6 (**its place is here**): the picture or file `object` of the writer's comes after the messages below it; words: `pWIDTHxHEIGHT` of a picture, `f` of a file. The receiver keeps its place in the talk;
- 7 (**all away**): the whole talk; object 0;
- 8 (**how do you hear me**): the word `signal`; the program answers itself, with 14. Also the words of a test of the channel (11): `probe` (says nothing, not answered), `test STEPS`, `tested STEPS`;
- 14 (**so I hear you**): words with a space between, `-` for what is not known: SNR of the data, SNR of the short frames (dB), moves (3), the step named to the partner, the fastest that came, the one that failed, the step the writer sends at; then the volume of its device (`5/15`), its signal level in %, its version. Or, of a test, `test STEP:PERCENT:SNR ...`.

**A place** is a text of the form of RFC 5870, `geo:LAT,LON;u=METRES` (degrees with 5 decimals, u = the radius of doubt): a receiver that knows
no such texts shows the words.

## 5. Ladders

`kind` of the call: 0 radio, 1 air, 2 ultrasound. A step is its place in the list, from 0; all with ldpc12, rv 0.

| step | radio | air | ultrasound |
|---|---|---|---|
| 0 | fsk16 | room-fsk64 | ultra-room-fsk64 |
| 1 | narrow-bpsk | room-qpsk-x3 | ultra-qpsk-x3 |
| 2 | narrow-qpsk | room-bpsk | ultra-room-bpsk |
| 3 | narrow-16qam | room-qpsk | ultra-room-qpsk |
| 4 | narrow-64qam | air-qpsk | ultra-room-16qam |
| 5 | narrow-256qam | air-16qam | ultra-room-64qam |
| 6 | narrow-1024qam | air-64qam | ultra-room-256qam |
| 7 | - | air-256qam | - |
| 8 | - | room-firm-qpsk | - |
| 9 | - | room-move-qpsk | - |
| 10 | - | air-1024qam | - |

Steps 8 and 9 are for a phone that moves (11): over steps 0 and 1 in place of 2-7, slower and faster of the two. Step 10 is the one after 7.

The sender may go slower than it was told (its bursts that brought nothing; one block of a few words, when a sturdier step takes at most 2 s more), never needs to say so: the headers do. Packets of one
size only add up (108 bytes at the M-FSK and x3 steps, 120 at the others): a receipt counts packets of `symbol` bytes.

## 6. Whose data

Every segment header of a link's data has `0x5A0000 | session` added by XOR to its CRC-24 (P 5.1), and every M-FSK or slow OFDM block's message the same number
to its CRC-32 (P 19.3). A station in session s reads both kinds: with the mask, its partner's data; without, anybody's
transmission, which is no part of the talk. A receiver outside the session reads neither the header nor the packets of it. This is no
secret (65536 sessions are soon tried): it keeps two pairs, and a stranger's picture, apart.

## 7. A burst

A burst is an ordinary transmission of n packets of one object. Each says its esi, and the receiver takes any in any order; ours go in
order, source symbols, then repair symbols, a lost one not again but a new one in its place (exception: 10). Its header's `round` (P 19.3's too) counts the object's bursts: two in a row differ in it. n = whole blocks of the
step's default depth, or one block of a smaller depth of `DEPTHS` with at least 8 OFDM symbols (narrow, room); of words by air-qpsk 8, 10, 12, 14 or 16 (4-7 symbols).

## 8. What the partner counts on

1. Nobody transmits unless its user acted (call, answer, send, end), or in reply to the partner. Except, not by radio, the check of a silent link (9).
2. An exchange is one object and its receipts. Who starts it holds the only timer: it asks when no receipt came; the other side only replies.
3. A reply begins `pause` seconds after the partner's end, by the longer pause of the two.
4. **After a call** the device called may say "it rings" by itself, `pause` seconds after the call's end, in the call's kind of frame, if its user lets it; never by radio; to a call to "anybody" up to 3 s later, by
   chance (several may have heard it). The caller is silent for that long at least: its `pause` + an ordinary frame in that kind (1.4 s; the short room blocks 2.5 and 5.5) + twice the time a receiver takes to tell of a
   frame (0.7 s, by ultrasound 1.85) + those 3 s for "anybody". A device whose own pause is the longer one does not say it.
   Having heard "it rings", or having said its last call, the caller is silent until its user calls again, and an answer may begin at any moment. Else a tap later than the call's `pause` waits for the next call.
5. The caller confirms an answer by its data or by an answer of its own. Until then the called one does not count the link as made.
6. After a goodbye nobody sends data. A goodbye may be answered by a goodbye (9); that one is not answered.
7. A goodbye in the session of a call that is not a link yet ends the call, whoever says it. A call of the session of the last goodbye heard is not heeded: a long one that was cut can be told after the goodbye.

## 9. States and times

```
            our user calls               the answer is heard
   Idle ---------------------> Calling -----------------------> Linked <------------+
    |                             | silent for 135 s:             |                 |
    |                             | "does not answer"             |                 |
    |  a call is heard            v                               | an object       | whole at the partner's
    +---------> Ringing         Idle                              v                 |
                   |  our user answers: Linked (*)             Sending -------------+
                   |  120 s without a call: Idle                  | 6 asks, or 6 receipts with nothing new: unsent, lost
                   v                                              v
```

(*) No link yet: the user sees "Connecting" until the caller is heard, and "does not answer" when 5 answers were not confirmed.

**The call** (DECISIONS J27). Through the air and by ultrasound the station calls up to 3 times by itself, each in the next kind of frame, and stops as soon as the partner's device says that it rings. Then it is silent, and
its user sees "Ringing at NAME" or "No answer yet" with the button **Call again** (`Station::may_call_again`): one tap calls on, in the kind the partner was heard in, or from the first kind when it was not.
By radio a tap is one call, and nothing is said by a device itself. "No answer yet" does not say that the call was not heard: the partner may have the setting "Say that it rings" off (on by default), and then its card
rings all the same. An answer tapped before "it rings" has gone takes its place; one that has to wait for the caller's next call says so (`answer_waits`). A call given up lets "it rings" end before the goodbye goes.

**A call given up** (while calling, or after our answer and before the caller has confirmed it): idle at once, the sound on air is cut, and one goodbye goes out (in the kind of the frame that was cut: when that frame would have ended, 1.4 s at most, for whoever has read half of it hears no other before); nobody waits for a reply to it. A
partner that goes on with that session (its answer, its call, a question) is told again, 3 times at the most. The card there goes out and leaves "Missed call"; whoever had answered it reads
that the caller has stopped. A new call of the same partner takes the place of the card of its last one.

**A frame without a reply** is said again: in the first kind of frame once more, then in the second, then by turns. Where the partner is heard only in the second kind, once in the first is enough (10).

A goodbye, the user's or the partner's, leads from any state to Idle. The partner's is answered by our own, and heard again, answered again. After our
user's we wait for the partner's: heard, both stop listening; not heard, ours is said twice more, the last time in the second kind of frame, and the link is over.

**A message nobody answered for** (6 asks in a row, or 6 receipts with nothing new) is told to its user as not sent, and the link is over; it goes once more only when the user says so,
under the same number, so the partner never has it twice and what came of a picture is not sent again. Any answer begins the count anew. What waited behind it goes on waiting for the next link.

**Silence does not end a link** through the air or by ultrasound: after 10 minutes the caller **asks** for object 0, which nobody has; the receipt "nothing" says that the partner
is there. (The called one asks 30 s later if the caller did not.) With no reply: twice more at once, the third time in the second kind of frame, then four times a minute apart, and the link is lost. By radio nothing goes out
unattended: the link closes after 15 minutes. These are the times for the usual 15 minutes of `closes` (3): with another they grow and shrink with it, with "never" nobody asks and nothing closes.
After 2 minutes in which the partner was not heard an object is asked for before it is sent (through the air not words: they go at once), and the choice of speed begins anew.
Both users see it: a line of the chat, "Beacon: NAME is there" with the time of the last one (a new line only after other messages), and beside "Listening" how long it is until the link ends if the
partner is not heard (`Station::closes_at`, about 15 minutes; by radio only that). After an exchange of goodbyes the chat closes on both sides.

**Messages that wait** (for the link, for the end of a burst) go together, up to 1200 letters; those of which something was sent are not joined by others.

Texts go before pictures and files. Between two bursts of a picture or a file goes a short text (frames, before the next burst or right after a
receipt) or a longer one, an object: the picture waits until that is whole and goes on from where it was. While the partner's object is coming, only frames go: then a text up to 72 letters does.

| time or count | value | in `link.rs` |
|---|---|---|
| calls by itself, unless "it rings" is heard; by radio 1 | 3 | `CALL_TRIES` |
| "it rings" to a call to anybody comes later by up to | 3 s | `RING_SPREAD_S` |
| between two calls, besides the wait for "it rings", by chance | up to 3 frames | `CALL_RANDOM` |
| the card of a call stays | 120 s after the last one heard | `RING_S` |
| the silent caller waits longer than the card by | 15 s | `CALL_LONGER_S` |
| answers that nobody confirmed, then given up | 5 | `ANSWER_TRIES` |
| a burst, at the most | 45 s | `BURST_S` (phonon-api) |
| a burst that tries a step for the first time | two turns: 13-18 s | `short_s` |
| asks without a reply before "not sent" and "lost" | 6 | `TRIES` |
| a receipt was not heard: the partner's silence, told by its ask, began so long before the receipt's end | 2.5 s | `UNHEARD_S` |
| receipts one after another with nothing new before "lost" | 6 | `STALLS` |
| ... of the last few packets, not counted (11) | 3 | `DULL`, `DULL_BITS` |
| the short room block of SF 6 is told later than the other frames by up to | 1.4 s: the wait for a reply, and the silence while one is heard, are longer by that | `HOP_LATE_S` |
| sound that waits to be decoded, at the most, to begin to speak | 0.5 s; put off for 30 s at the most | `BEHIND_S`, `BEHIND_MOST_S` (phonon-api) |
| nothing heard of the partner: the object is asked for first (air: not words) | 120 s | `IDLE_S` |
| silence after which the partner is asked whether it is there (for `closes` of 15 minutes; others in proportion) | 600 s, the called one 630 | `CHECK_S`, `CHECK_LATER_S` |
| such asks without a reply before "lost" | 7: three at once, then a minute apart | `CHECK_TRIES`, `CHECKS_AT_ONCE`, `CHECK_GAP_S` |
| radio: silence after which the link closes; a new object begins with a new call | 900 s; 60 s before that | `CLOSE_S`, `CLOSING_S`, `CLOSES_S` |
| a goodbye said again to a partner that goes on | 3 times | `GOODBYES` |
| a goodbye nobody answered said again | 2 times | `GOODBYE_AGAIN` |
| a short text in frames, at the most | 2 frames, by radio 3, while the partner's object is coming 4 (18 letters each) | `TEXT_FRAMES_*` (phonon-api) |

**Whose turn** (`Station::due`, `theirs`; DECISIONS J26). After our question (an ask, a text, a burst), and after a receipt that says what is missing, the turn is the partner's: we say nothing until it is heard, or
until the wait for it is over (the times above). Only a transmission that ended after our last one began gives the turn back. News of an earlier one (decoded late, or brought by the processing at a transmission's end) are
taken in and shown, and are no turn: an object we have told the partner of since has no second receipt, and an answer to our question before the last one does not let us speak before the answer to the last.
A receipt for an OFDM burst with anything missing, or with nothing decoded at all, waits for the end of the transmission, 1 s at most.

**What the receiver looks for** (`Station::seek`; DECISIONS J28). In a link: this session's band, its frames, its short receipts and its steps' modems, of this session alone. While our call goes out: the frames alone. Without a link,
and while we ring, as the user has it: everything, a call among it (the Receive tab), or calls alone, in every way or in one (the Link tab); no short receipts.

**A receiver that is behind** (the computer had no time for it) says nothing until it has heard all that is recorded: what waits may be the partner speaking, and while we speak the rest of it would be
taken for our own sound. The app tells the core before every piece (`link_behind`), and its log says what held the receiver when it is more than a second behind.

When both start at once, both hear nothing and both ask: the caller sooner, the called one a frame later, with a random part.

## 10. When something is lost

| what is lost | what happens |
|---|---|
| a call | the next one: in the second kind of frame, then the third (through the air, by ultrasound); after that, and by radio at once, the user calls again |
| "it rings" | the caller calls on, up to its third; the device called says it again after each |
| the partner is heard only in a slower kind of frame | our exchanges begin in it too, every third in the kind before it; a receipt in that one after which its data simply go on was heard: that kind from then on (run 62), and so down to the first |
| an answer | the called one says it again, 5 times in all |
| a piece of a short text | the receipt says which pieces came; the others go again |
| a part of a burst | the receipt says how many packets are missing; that many and a tenth more go |
| the first packets of a picture | the next burst begins with them (`first_again`): without its caption and preview nothing shows, and new packets would bring them only with the last one of all |
| other packets of a picture | they themselves go again, before new ones (`lost_again`), where the receipt's map names them well enough (at most a tenth of them sent for nothing): so the picture grows on. Else, and for a file, new repair packets |
| the first header of a burst | what came before the next one, or before the postamble, is decoded from the sound kept (a minute of it), as of any transmission; the receipt waits for that |
| a whole burst | nobody replies, the sender **asks** ("what have you got of object X?"); the receipt says "nothing"; again a step slower. Amid a movement the receipt names it: 11 |
| ... and it is still being decoded when the ask comes | the ask is answered with what is there; what the decoding brings after that goes into the next receipt, not into a second one: that sounded over the partner's next burst (run 66; "Whose turn", 9) |
| a receipt | the sender asks, the receipt is said again; no data go twice |
| an ask or its reply | the ask again, in the kinds of frame as a call, 6 at the most; the receipt that was not heard likewise |
| the link itself, amid an object | what came is kept: at the next link the sender asks first and sends only the rest, also after its app was started again |
| the goodbye, or its answer | the goodbye again, twice; a partner that goes on is told again |

## 11. The choice of speed

The one who hears chooses: every receipt names the step for the next burst.
0. Before any data: by the best SNR of the last 3 frames (none older than 60 s: a noise beside one is not the channel; the last one alone when it says that the channel moves), 2 dB in hand (`margin_db`). A room's own echo keeps that SNR at 10-13 dB where the data's is 23: a step of the whole band (air-qpsk) is named
   5 dB sooner, from 9.9 dB on, unless the last frame says that the channel moves.
1. From the SNRs of the last 12 blocks: the step that would have brought the most through them (its speed x the share of the blocks over its threshold and 1 dB).
   A block within 3 dB of the most its modem lets be told says only "at least this": it is forgotten once a burst of a denser modem has told more.
   When the partner's frames of the first kind (the best of the last 2, none older than 60 s) have become quieter by more than 4 dB since a block, that block counts by as much less (J33), and the step told goes down with the frame itself, not with the next block; up again when they are as loud as before (J34).
   Two bursts in a row more than 4 dB better than a block of over a minute ago: that block is forgotten (J35). A few words that came by a sturdier step, near the
   most its modem can tell, are no news, but let such an old choice go.
2. Of a wider band only its slowest modem, until something came in that band.
3. Never slower than a burst that has just come whole.
4. After 12 blocks in a row without a loss the next step is tried, though its threshold is up to 3 dB away: once a session (again when the partner comes 4 dB louder), and only when the
   rest gains by it what a try for nothing costs.
5. A step that lost more than half of a burst is not told for 4 bursts (of one block: for one, the second time for 4), or until the partner comes 4 dB louder.
   Louder than its blocks and than the last frame were: movement breaks OFDM (its carriers are 6.25 Hz apart, a walk shifts 4 kHz by ~12 Hz, each echo by another
   amount), and M-FSK heard well beside it says nothing against that.
6. 1024QAM (radio 6, air 10) only after a burst at the step before it came: its threshold is for a still, quiet place, and an SNR alone does not promise that. Through the air also at once, 3 dB over its threshold (J34).
7. A step whose lost blocks cost more than it is faster than the one before is not told on (J34).

**The kind of frame**. A new exchange begins in the kind the partner was heard in, or in a shorter one that it has heard of us within 30 s (8 s more for each kind that it tried before). After two exchanges in a longer kind the one before it is tried. Data of ours
over the slowest step that came bring back the first kind (J34). A kind in which our receipt was not heard is left alone for 8 exchanges, then 16, 32, 64, or until the partner is heard 4 dB louder or data of ours over the slowest step come (J35):
how the partner is heard here says nothing of how we are heard there.

**A burst** ends after 45 s; it goes on for up to 10 s more when the object is whole then (J35).

**What each side remembers.** Each knows only how it hears the other. What it is told of the other direction comes in receipts and answers alone: whoever only sends never says how it hears.

| who | what | how much | forgotten |
|---|---|---|---|
| the receiver, of the partner's sound | the SNR of its frames | the last 3; of the first kind the last 2 | after 60 s |
| | the SNR of its data blocks, with the frames' level and the time | the last 12 | 120 s of silence; a change between still and moving; blocks of over a minute ago when the channel is clearly better |
| | the step that failed | one, for 4 bursts (a lone block: 1, the second time 4) | so many bursts; the partner 4 dB louder |
| | the fastest step that came, and blocks in a row without a loss | one, a count | as the blocks |
| | how fast the channel changes | the last 3 (air only) | 120 s of silence |
| | the step it tells the partner | one | never by itself: it goes out in every receipt and answer |
| the sender, of its own sound | the step told by the partner | the last one | **never within a session**: an old one stays until the next receipt |
| | the fastest step that has brought something | one | a loss at it; still / moving |
| | its own step that brought nothing | one, for 4 bursts | so many bursts; the partner 4 dB louder; a receipt that names a slower step |
| | bursts in a row for nothing | a count | a burst that brought something |
| | the kind of frame that is heard there, the kinds that are not | one, one | above; 120 s of silence |

Nothing of this outlives the session: the next link with the same partner begins anew.

**A ping**, by the user's `/ping` (J34): the ask of a silent link (object 0) and its receipt, "nothing", 3-4 s; up to 3 times, in the first, the second and the third kind of frame. It waits for a pause between two bursts. The user sees the time, how the
reply was heard and the step it names, or "no answer"; the link stays either way. It also brings the sender a fresh step.

**A test of the channel**, by the user's `/test`. A probe is an object of a few words (mark 8, `probe`) in one whole block at a step the sender chooses itself, sent once: its receipt ends it, whole or not. The first is
a step or two below the present one; they go up until one does not come well (its receipt lacks something, or names a slower step), and when that is the first, down until one does. Then `test` and the steps tried: the
partner answers with the share of the codewords and the SNR of each as it heard them, and tries its own direction, which ends with `tested`. The link goes on from there by the rules above. 1-2 minutes.

**Words** (air). To a still partner that names step 4 or more, heard within the silence that forgets the channel, a text that does not fit one frame goes as an object at step 4, no denser; not while the partner's own object is coming. After one that did not come: frames, or a sturdier step.

**A phone that moves** (air). Every block and every room-qpsk-x7 frame says how fast its channel changes, in radians a second, by its pilots (`wiener.rs`; the slow OFDM's, whose band is low, times
1.5); one that looks like noise says nothing. 1.4 and more in two of the last three: it moves; in none of three: it is still. Of a phone that moves
- the step is one of 0, 1, 8, 9, by the last frame's SNR (a data block's is 10-20 dB too low there), and what came of a burst: 3 and 5 hold;
- after a burst at 8 that came whole, 9 is told when the last frame read 9.6 dB or more and the rest goes sooner by more than a wrong try costs; 9 stays while
  it brings more than 8 would (a room's echo lets a frame read no more than 10-13 dB, and 9 alone needs 12.6);
- but a step of 2-7 at which the partner's last burst brought more than step 9 can stays;
- a burst of which nothing came (told by its last header, or by an ask though our last receipt was heard) leads to these steps at once, and from 9 to 8 to 1. The step that brought nothing
  is left alone for 4 bursts, then 8, 16, 32, 64, until one of 8 or 9 comes.
With the phone still again the others come back, by the SNR; what was known of the steps before counts no more, either way. The sender told a step of the other set forgets likewise what its bursts brought.

The last few packets can all come and say nothing new (each does once in 2^missing). When the partner answered such a burst itself, not an ask, and names no slower step, the step has not failed.

The sender goes slower than told by a step for every burst that brought nothing, remembers such a step as in 5 unless the receipt names a slower one (then the partner heard that burst and
decides when the step comes again), and sends a few words (one block) at the sturdiest
step that takes at most 2 s more. After a faster step brought nothing, the bursts at each of the two slowest steps (air, ultrasound) last at most 15, 30, 45 s, one after
another: a walk often ends soon. The thresholds are white noise's, measured (`link.rs`, `RADIO`, `AIR`, `AIR_MOVES`, `ULTRA`): an echo or movement can need more, and 5 is for that.

## 12. Code, vectors, simulators

| | |
|---|---|
| `core/phonon-core/src/link.rs` | the frames, the ladders, the station: no sound and no clock in it |
| `core/phonon-core/src/link_ear.rs` | what the receiver's events mean for the station |
| `core/phonon-api/src/link.rs` | contents, sounds, the log; what the apps call |
| `examples/link_sim.rs` | thousands of random sessions without sound: `stress` finds what must never happen |
| `examples/link_audio.rs` | two stations with real sound through a simulated channel |
| `python/tools/link_logs.py` | two devices' logs of a live link over each other: where both spoke at once |

Vectors: `link_frame_call`, `link_frame_rings`, `link_frame_answer`, `link_frame_ask`, `link_frame_receipt`, `link_frame_text` (the 24 bytes), `link_texts_object` (the words of three messages in an object),
`link_frame_room_symbols` (the receipt's short room block, its tones), `header_coded_link` (P 5.1), `mfsk_message_link` (P 19.3), rebuilt from this text by
`python/tests/test_spec.py`. A change of 3-8: this file, LINK_VERSION, the vectors (`make_vectors`), DECISIONS J and VERSIONS in one commit.
