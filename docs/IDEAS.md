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
