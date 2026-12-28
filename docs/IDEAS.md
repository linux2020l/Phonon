# Ideas and possible uses

Things Phonon could be used for or grow into that it was **not designed for**. Not plans:
nothing here is on the ROADMAP, nothing here is promised. Each entry: what, what it would
take, what speaks against it. An idea moves to ROADMAP.md only when the author decides to
work on it.

## Controlling home-made IoT devices

*Asked by the author, 2026-12-18; an answer, not a plan.*

A phone or PC sends a short command ("relay 3 on") as a short M-FSK block (ROADMAP "Short
texts" (b): K 192, 21 bytes) over near ultrasound or a slow audible mode; the device hears
it with a microphone and acts. ggwave is used this way.

- **Fits well**: a command is a few bytes, one short block: ~1.4 s on fsk16, with a CRC
  and no length agreed beforehand. Ultrasound is inaudible to people; a few metres in a room.
- **What is missing**: a receiver on the device. No microcontroller port exists (see below).
  The simplest today: a Raspberry Pi class board with a microphone; the Rust core builds for
  ARM Linux and the CLI receives from a microphone.
- **Against it**:
  - No protection against foreign or repeated commands: the short block is unsigned by
    design, so anyone can record and replay a command, or send their own. Harmless for a
    light, unacceptable for a lock. A signature alone does not stop a replay either: it needs
    a counter or a time inside the command.
  - Latency 1.4-4 s: fine for a switch, not for real-time control.
  - Ultrasound: pets (dogs, rodents) may hear it; cheap microphones are often deaf above
    18 kHz.

## Phonon on a microcontroller

*Estimated 2026-12-18 from the PC profile (DESIGN E64) and PROTOCOL 6.3, scaled by a PC core
being ~20-50x a 480 MHz Cortex-M7; not measured.*

- **Transmitting** (a beacon or a sensor that only sends): light on anything with an FPU and
  I2S or a DAC, even a Cortex-M4F. The short block's encoder is table XORs, the tones come
  from a sine table, the Costas patterns are constants; OFDM narrow is one 1920-point inverse
  FFT every 48 ms (under 1 MFLOPS). The heavy part is the codecs: Opus runs on M4 / M7,
  WebP is better prepared beforehand.
- **Receiving slow FSK** (fsk64 / fsk256): one SF only, likely a Cortex-M4F at 168 MHz
  (small FFTs, a moderate Costas search, LDPC of 2040 bits ~50-100 ms a block that lasts
  seconds); every SF at once with the search and false candidates: a Cortex-M7 (H7 class,
  1 MB RAM). An ESP32-S3 sits between them.
- **Receiving OFDM**: narrow / ultra (88-120 carriers, ~1-2 kbit/s) likely on an M7; its FFT
  length 1920 = 2^7 x 15 is not a power of two, which CMSIS-DSP does not do (a mixed-radix
  FFT is needed, e.g. KISS FFT, BSD). The heavy parts: sync at 48 kHz, channel estimation
  with smoothing, the 30 ppm correction. room (fft 3840, 416 carriers): an M7 at its limit.
  air (1564 carriers, 64QAM, ~55 LDPC codewords a second): no, a Cortex-A board.
- **Memory**: the fountain decoder keeps a picture's packets: fine in 1 MB, tight in 192 KB.
- **What a port needs**: the core uses std, a heap, threads and f64 in heavy stages; a
  microcontroller needs `no_std`, f32 and static buffers. The cheapest check of these
  estimates is not hardware: time one receiver mode single-threaded on the PC with an
  operation count and scale to M7 cycles.

## A gateway to the internet over a radio

*Asked by the author, 2026-12-28; an answer, not a plan. The times are estimates for 3 kbit/s of useful data, not measured.*

A radio and a computer with internet at one end, a radio and a phone at the other. Packet radio did this with TCP/IP at
1200 bit/s in the 1980s; Winlink (mail) and APRS gateways (positions, short messages) still do.

- **A transparent internet connection is not worth it**: a message of 200 bytes ~0.5 s, a letter of 5 kB ~15 s, the
  greeting of one HTTPS connection ~15 s, a present-day web page of 2.5 MB ~2 h. Half duplex is worse than the speed: every
  turn costs 0.3-1 s, TCP waits for its acknowledgements and a browser opens dozens of connections.
- **A gateway that does the work itself fits well**: the radio carries a short request, the computer answers with a few
  hundred bytes of text: weather, news, mail, a message passed on to a messenger, an encyclopedia's article shortened,
  readings of far sensors.
- **What is there**: the two-way link (LINK.md): the call, the receipts, what is missing sent again.
- **What is missing**: a station without a person: today a call and an answer need a tap (DECISIONS J1), so a gateway needs a
  decision of its own, off unless switched on. A program that reads the requests and answers them; the core has no server mode.
- **Against it**: anyone who hears the channel can ask and can read the answers: a list of partners who may, by their
  signatures (which alone do not stop a replayed request), and no passwords or private mail in the clear.

## A language model at the far end of the radio

*The author's idea, 2026-12-28; not a plan.*

The same gateway with a language model on the computer itself (an open one that runs at home, such as Qwen): the question goes
over the radio, the answer comes back. **No internet at either end**: a computer at home or in a car, a phone and a radio in the field.

- **Fits very well**: only text goes on air, and it is short. A question of 100 bytes and an answer of 500 are ~2 s of data at
  3 kbit/s (Ukrainian letters are 2 bytes each before compression). The model's own thinking takes longer than the radio.
- **What it takes beyond the gateway**: a program between the link and a model's local server (most offer the same HTTP
  interface); an instruction to answer in a few sentences; the last few questions kept for each partner, so that only
  the new one goes on air; the answer sent whole, or in parts as it is written.
- **More uses**: a voice message turned into text at the computer and answered; the model as the front of the gateway:
  "tell Ivan I am late" becomes a request; a reference library on the disk that the model searches.
- **Against it**: a small model makes things up with confidence, and over a radio nobody checks its sources: not for first aid
  or navigation without a source quoted. It keeps the channel busy: a limit of length and of requests an hour. The
  computer needs memory and power (a small model a few GB; a larger one a graphics card).
- **Where**: a separate program beside Phonon, not a part of the app. A model's licence is checked first (rule A11 is for
  what the project ships).
- **The cheapest trial**: no radio: two computers or a computer and a phone, by air in one room, a program that answers a chat.
