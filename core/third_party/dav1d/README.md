# dav1d with Phonon's keep-partial patch

[dav1d](https://code.videolan.org/videolan/dav1d) is VideoLAN's AV1 decoder (C, BSD-2:
`COPYING` here). Phonon decodes its AV1 pictures with it (DECISIONS E8), **patched**:

| file | what |
|---|---|
| `keep-partial.patch` | 15 lines against dav1d 1.5.1: `Dav1dSettings.keep_partial` (one of the reserved bytes, so the struct keeps its size). With it, a frame whose decoding fails is still output with the rows decoded before the error, instead of being dropped. |
| `phonon_dav1d.c` | the thin C layer the core calls (`phonon-core/src/av1.rs`), compiled by `phonon-core/build.rs` |
| `build.py` | fetches 1.5.1 (commit checked), applies the patch, builds static libraries for the PC and both Android ABIs into `%CARGO_TARGET_DIR%/dav1d` |

## Why the patch

A picture arrives as packets; when some are lost, the receive screen shows what the received
bytes give. AV1 has one entropy-coded stream per tile, so a hole makes everything after it
undecodable, but the rows before it are exact. dav1d notices some holes (an invalid value
in the damaged bytes) and then drops the whole frame: with photos and 1-3 lost packets of
50, 10-45 % of the cases (DESIGN, stage 1 measurements). The patch keeps those rows. Where
dav1d does not notice the damage it outputs the frame anyway, with wrong rows below the
hole: the core never trusts the decoder for this; it decodes twice with different fillers
and keeps the rows that agree, minus the reach of the loop filters (8 rows).

The patch works only with one thread and `max_frame_delay = 1` (the layer sets both). In
frame-threaded mode dav1d handles errors on another path, which the patch does not touch.

## Never lose the patch

- `cargo test -p phonon-core --test av1` has a **guard** (`keep_partial_patch_is_in`): with
  a dav1d built without the patch it fails and says to run `build.py`. Checked 2026-12-14
  against an unpatched build: it fails as it should.
- `build.py` stops if the patch does not apply.

## Updating dav1d

1. Change `VERSION` and `COMMIT` in `build.py` (the tag's commit: `git ls-remote`).
2. `& $py core/third_party/dav1d/build.py`. If the patch does not apply: port it by hand in
   the new source (`dav1d_submit_frame` in `src/decode.c`: the two places that call
   `dav1d_thread_picture_unref(&c->out)` after a failed decode; the field in `dav1d.h`,
   `internal.h`, `lib.c`), then `git diff > keep-partial.patch`.
3. `cargo test --release -p phonon-core --test av1` (the guard, random damage) and the
   other checks (`verify`). Note the update in DECISIONS E8.
