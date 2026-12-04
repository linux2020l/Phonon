# Phonon: GUI redesign brief (prompt for AI design tools)

Paste everything below the line into the design tool. Attach screenshots of the current
Android app and the PC window if the tool accepts images.

---

You are a senior product designer. Redesign the user interface of **Phonon**, an app that
sends pictures, files, text and voice messages **as sound**: over a walkie-talkie or radio,
over a cable, or from a phone/laptop speaker to another device's microphone. It is a
modern, faster and more robust alternative to SSTV, for when there is no internet
(emergencies, the field, radio amateurs, off-grid groups). The protocol works; the current
UI is a long engineering form with every setting visible. Make it clear, calm and fast to
use without losing any capability.

## Platforms and constraints

- **Android phone** (primary; Jetpack Compose, Material 3) and **Windows desktop**
  (today PySide6, later the same Compose Multiplatform code). Design ONE design system and
  ONE set of screens that adapt: phone portrait = one column; desktop / tablet landscape =
  two or three panes side by side (settings | live view | log).
- Must be buildable with standard Material 3 components plus a few custom canvases (listed
  below). No web-only patterns, no hover-only controls (touch first), no custom fonts that
  are not free (Google Fonts are fine).
- Light and dark theme; dark is the default for field use at night. High contrast must
  stay readable in direct sunlight. Touch targets >= 48 dp. Works one-handed on a 6.1"
  phone. Text in English now, Ukrainian later: leave room for ~30 % longer labels.
- Accessibility: never colour alone for a state (add an icon or a word); WCAG AA contrast.
- Name: **Phonon**. Version line shown small in the header or About:
  "Phonon v0.2 · TX-5 · RX-10 · Rust core". Make a simple original mark (sound wave
  + picture / signal motif). Do not imitate any existing brand.

## Who uses it, and how

1. **Quick sender**: picks a photo, presses Send, holds the phone to the radio. Wants
   2 taps and a big progress indicator.
2. **Quick receiver**: presses Listen, puts the phone next to the radio's speaker, watches
   the picture appear part by part. Must see at a glance: "is anything coming in?", "is
   it working?", "is it done?".
3. **Experimenter / radio amateur**: chooses the modem, error correction, band, repair
   rate; reads SNR, codewords, preamble log; saves recordings for analysis.

Design for 1 and 2 by default; everything for 3 lives in collapsible **Advanced**
sections or a details drawer, never deleted.

## Screens and every function they must keep

### 1. Transmit
- **What to send** (segmented control): Picture / File / Text / Voice.
  - Picture: Pick picture, Test card; shows original size -> sent size, bytes, parts.
  - File: Pick file (any type); name and size, "on air" size, warnings when large / too
    large for the chosen modem.
  - Text: multi-line message field.
  - Voice: Record / Stop recording, Play; duration and size (~0.8 kB per second).
- **Preview**: the picture exactly as the receiver will see it (after compression).
- **Picture options**: Mode (whole picture / tiles / strips / hybrid = small preview first,
  then the full picture), tile grid (cols x rows), size limit (160x120 ... 1920x1080),
  quality slider (WebP 0-100; for the analog modem: "% of detail sent"), Greyscale switch.
- **Speed vs robustness**: today a dropdown of ~21 modems ranked fastest first, each with
  a speed label, e.g. "air-16qam (46.9 kbit/s, ~5 s/4 kB)", "narrow-bpsk (1.4 kbit/s,
  ~67 s/4 kB)", plus one experimental ANALOG modem. Propose a friendlier primary control
  (e.g. presets "Radio (robust)", "Room (speaker to mic)", "Close range (fastest)",
  "Ultrasound (experimental)") that maps to modems, with the full modem list under
  Advanced. Show a one-line description of the chosen modem.
- **Advanced**: custom band (from/to Hz, 100 Hz steps), FEC (auto / LDPC rates / Reed-
  Solomon + parity), interleaving depth (stepper, 0 = auto), fountain repair % (slider,
  auto), FM pre-emphasis compensation (switch), lead-in tone for the radio's VOX (off /
  0.5 s / 1 s).
- **Security**:
  - "Encrypt with a passphrase" switch + passphrase field. Show a clear warning: NOT
    allowed on amateur radio bands.
  - "Sign as CALLSIGN" switch (legal on amateur bands: proves who sent it). If there is
    no key yet: callsign field + "Make key"; "Copy my key" to share the public key.
- **Output**: audio output device, speaker (both / left only / right only), level slider.
- **Actions**: Build signal (shows a plan: airtime, bit rate, segments, blocks, packets),
  Play / Stop, **Beacon** (repeat until Stop), **Send more** (extra repair packets for
  receivers that missed parts), Save WAV.
- **While transmitting**: big progress (elapsed / total s), the current part, and the
  **packet map** (see components), plus a clear Stop button.
- Settings changed after a build: say "press Build signal again" (nothing rebuilds
  silently).

### 2. Receive
- **Input**: input device, microphone source (e.g. voice recognition / unprocessed),
  "Save audio (for analysis on the PC)" switch.
- **Actions**: Listen / Stop listening (the main, largest button), Open WAV (decode a
  recording), Save (the received picture or file).
- **Status strip** (always visible while listening): input level in dBFS, and six
  **status lamps**: input, pilot, preamble, header, data, picture. Each lamp: off (grey),
  ok (green), warn (yellow), bad (red). Below it the **SNR bar** (see components) and one
  line like "SNR 22.5 dB (needs ~9 for air-16qam: margin +13.3); block 1: 24/24 codewords".
- **The picture**, large, building up as parts arrive: a blurry preview first (hybrid),
  tiles appearing one by one, a partly received tile shows its top rows and a dimmed guess
  below. A "complete" moment should feel rewarding but quiet.
- **Received file / message**: name, size, "Saved: path", Save as, for text the message
  itself in a readable card, for voice a Play button.
- **Encrypted**: "received complete, enter the passphrase" + field + Open; a wrong
  passphrase says so and lets the user retry.
- **Signed**: four states with distinct icons and words: trusted (valid, key in your
  list), unknown (valid, key not in your list: show fingerprint + "Trust this key"),
  mismatch (ANOTHER key than the one you trust for this callsign: a warning), invalid
  (content changed or forged: an alarm).
- **Result summary**: "Picture complete" / "3 of 5 parts" / "Nothing received", with a
  details line (modem, FEC, preambles, codewords, frequency offset). A picture received
  partly is kept: the next transmission of it completes it; say that in plain words.
- **Details drawer** (experimenter): packet map of what arrived, codeword counters, and
  the preamble log (newest first: time, score, frequency offset, header text like
  "air-16qam, ldpc23, depth 24, blocks 0-1 of 2, ~5 s left").

### 3. Channel (planned; design an empty-but-inviting placeholder)
Play a test signal / analyze a recording of it: SNR per frequency, echoes, clock error,
which modems to try first.

### 4. Keys & Settings (new, small)
Own key (callsign, fingerprint, copy), trusted keys list (add from text / remove),
theme, language, where received files and recordings are saved, About (version line).

## Custom components to design (precisely)

- **Status lamps row**: 6 small round lamps with labels; compact on phone (icons + tiny
  labels), full on desktop.
- **SNR bar**: horizontal bar 0-40 dB with the current SNR fill and a vertical **needed
  SNR marker** for the chosen modem; the gap = safety margin (green when positive, red
  when negative).
- **Packet map**: a grid per object (picture, tile 1,1, preview, file part 2...), one cell
  per packet: grey = not sent / not received, colour = done, orange = on air now;
  "K" = packets needed to decode that object (any K of them suffice). Must stay
  legible with 300+ cells (wrapping rows, small cells).
- **Transmit progress**: elapsed / total seconds, a timeline of segments and blocks.
- **Input level meter**: dBFS with zones (silent / ok / hot / clipping).
- **Picture viewer**: fit to width, pinch / scroll to zoom, a subtle overlay showing which
  tiles are missing.

## States to show for each main screen

Idle, picking content, building, ready, transmitting, beacon running, done; listening
with silence, signal detected, receiving, complete, partial, failed, encrypted-locked,
signed in each of the four states; errors (no microphone permission, file too large for
the modem, analog modem cannot carry files or encryption).

## Tone and visual direction

Utility first, like good aviation or marine instruments: calm neutral surfaces, one
accent colour for the main action, semantic green / yellow / red only for status. Clear
typographic hierarchy, numbers in a tabular / monospace face. No decorative gradients,
no glassmorphism, no emoji. Dense information must stay scannable on the desktop; the
phone shows the essentials first and details on demand.

## What to deliver

1. Design tokens: colour palette (light + dark, with roles), type scale, spacing, corner
   radii, elevation; as Material 3 colour roles so they map straight to Compose.
2. Component sheet: the custom components above in all their states.
3. Screens: Transmit, Receive, Keys & Settings, Channel placeholder; each for a phone
   (portrait, 412 x 915 dp) and the desktop (1440 x 900), light and dark; plus the key
   states listed above (at least: Transmit idle / transmitting; Receive listening /
   receiving with a half-built picture / complete with a signed message /
   encrypted-locked).
4. The main flows as short storyboards: send a photo in 2 taps; receive and save a
   picture; open an encrypted message; trust a signer's key.
5. A short rationale: what you moved into Advanced and why, and how a beginner and an
   expert each get what they need.

Do not remove or invent protocol features; if something above seems unnecessary, keep it
in Advanced and say why you would hide it.
