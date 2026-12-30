# Rules for changing Phonon

**What**: what never to do, the checks a change needs (with times and what "pass" means), how
work is done, and the UI rules. **Read** before a change to the core, the apps or the tools.
**Not here**: why the protocol is as it is ([DECISIONS.md](DECISIONS.md)), every command
([COMMANDS.md](COMMANDS.md)).

All code in this project is written by Claude Code with the author. Sections 1-5 come from
the core's stability rework (2026-11-30 .. 12-03, DECISIONS H) and the UI rework (12-04):
what went wrong once, what found it, and how to keep it from coming back. Section 6 holds
the older lessons from the protocol work.

## 1. Never

**Memory and time**
- **Never hold a whole transmission or recording in memory, and never keep raw audio as
  f64.** The raw store keeps the source's sample format (16-bit) and spools to disk in the
  apps. Long buffers are trimmed behind what the receiver still needs.
- **Never recompute everything at every new piece.** This covers re-solving the fountain
  code, re-encoding all parts as base64, and rebuilding the whole picture for every
  preview. Work grows with what is new; previews are throttled (at most ~40 per picture).
- **Never keep a list as big as the signal when a small table gives the same answer.**
  The analog receiver had a list of every OFDM cell: 70 MB for a 4-megapixel picture,
  where a table per pilot phase and channel is a few kB (DECISIONS H4).
- **Never do long work under a shared lock, on the UI thread or on the microphone thread.**
  Decoders, second passes, post-processing, neural networks and pictures each run on their
  own named thread. A new transmission cancels post-processing.
- **No unbounded queues, no thread per event, no resource left open.** Receivers are closed
  explicitly; one worker per job keeps only the newest request (`LatestWorker`).
- **Never leave a native object to Java's collector**: it sees a few bytes of a picture of megabytes. `use { }`, or
  `PlatformImages.release`. And never call a leak cured from another program than the one people get (E94:
  `java.exe` was flat, `Phonon.exe` lost 14.6 MB/s).
- **Never trust a size read from the air before checking it against a cap.** In Rust an
  out-of-memory error is an abort, not an exception: a picture size from a header could
  crash the app remotely. The caps are in PROTOCOL.md (receiver caps, DECISIONS C6b, F4).

**Correctness**
- **Never swallow an error silently.** A failed recorder, a full disk or an OOM while
  encoding must reach the user as a message, and the app goes on.
- **Never change anything on air without PROTOCOL.md, its test vector and a DECISIONS
  record in the same commit.** The tile grid is 4 bits each way: 15 x 17 went out as 15 x 1
  without a word, until the header encoder refused it.
- **Never fix a test to match the code.** Find out which one is wrong. A test may be changed
  when it checked something that is no longer meant, and the commit says why. Example:
  test_sstv_live now feeds 16-bit audio, as the apps do. Also allowed: the test's own
  reference (a formula, a theory curve) shown wrong by independent evidence, the commit
  citing it (E58: theory_ber counted the cyclic prefix). A tolerance is never widened to
  pass (the 1.5 dB one hid that error); a real gap the code does not meet yet is marked as
  known with its DESIGN entry (`xfail(strict=True)`), not loosened.
- **Never let a test touch the author's things**: the Kotlin tests run with a home of their
  own (`build/test-home`, emptied each run; the monkey has its own), and no test writes the
  system clipboard, opens a link, plays sound or opens the microphone. (RxBudgetTest saved
  its pictures into the real received folder until 2026-12-04.)
- **Never quote a time from a parallel or file-mode run as an effect.** Fast replays wait
  for threads that a live microphone never waits for; use `PHONON_REALTIME=1` for real time.
- **Never compare a speed with an old baseline's time.** The same machine ran the old code
  1.7x slower on another day (I1, 2026-12-04): run the old code again now (`git stash` the
  change, run, `git stash pop`) and compare the two fresh runs.

## 2. Checklist for a change

Run from `core/` unless noted. Say how long each run takes before starting it.

| check | command | time | pass |
|---|---|---|---|
| core unit tests + vectors | `cargo test --release -p phonon-core` | ~1 min | all green |
| app layer | `cargo test --release -p phonon-jni` | ~1 min | all green |
| live recordings | `cargo run --release -p phonon-core --example stream_regress -- run ../out/regress/NAME.json` then `compare BASE.json NAME.json` | 5-8 min alone, ~15 beside other work | identical when no behaviour change was meant, else none worse; the verdict OK |
| sensitivity, every modem | `cargo run --release -p phonon-core --example margin -- quick ../out/regress/margin_NAME.json` then `margin -- compare BASE.json NAME.json` | ~45 s | the verdict OK (a loss of 0.5 dB in one modem fails; 0.02 dB passes) |
| sensitivity in dB (a change of the OFDM / M-FSK receiver) | `... margin -- db ../out/regress/db_NAME.json MODEM ...`, the modems it touches, then `compare` | ~25 s a modem and channel | no threshold worse; any loss, even in one modem, is the author's decision |
| simulations | `... stream_regress -- sim ../out/regress/sim_NAME.json 60 2` then `compare` | ~9 min | same rule |
| memory | `PHONON_HEAP=1` with `run` or `sim` (every step over 64 MB printed); `PHONON_NO_RX=1` for the transmitter's and channel's own share | as the run | no new large step; flat in time |
| real time | `PHONON_REALTIME=1 ... run OUT.json REC.wav` | the recording's length | longest feed well under a second |
| long transmissions | `sim OUT.json 1800 1 --only "CASE"`, `--grid CxR` (1..15), `PHONON_SPOOL=DIR` | 30-60 min | complete, bytes right, memory flat |
| Kotlin | `.\gradlew.bat :shared:desktopTest` and compile both shells (`:app:compileDebugKotlin :desktop:compileKotlin`) (from `apps/`) | ~7-9 min | green |
| UI hunt (a UI change) | `.\gradlew.bat :shared:desktopTest --tests "org.phonon.ui.MonkeyTest" -Pmonkey=2000 -PmonkeySeed=N` (from `apps/`; steps in `build/reports/monkey`) | ~3 min | OK in both windows |
| Python on the core | `& $py -m pytest tests/test_core_checks.py tests/test_spec.py tests/test_measure.py` (from `python/`; rebuild `phonon_core` with maturin first) | ~30 s | all green |
| transmitter audio | `cargo run --release -p phonon-core --example tx_check -- hash OUT` and compare with the reference hash file | a few min | identical unless the audio is meant to change (then TX_VERSION) |
| Python, all (before a commit that changes behaviour) | `& $py -m pytest` (from `python/`) | ~2 min | all green (E33: two failures of an earlier commit went unseen because only parts were run) |
| dav1d updated (DECISIONS E8) | port `keep-partial.patch`, `& $py core/third_party/dav1d/build.py`, then `cargo test --release -p phonon-core --test av1` (README there) | ~3 min | the guard `keep_partial_patch_is_in` green: never ship dav1d without the patch |
| the window's memory (a change of how it is drawn: Skiko / JVM options, Compose version, endless animation) | `& $py tools/app_memory.py` (from `python/`, after `createDistributable`; `verify` does both) | ~1 min | OK: it does not grow |
| PC app (after an app change) | `.\gradlew.bat :desktop:createDistributable -Pdev` then `& $py ../python/tools/make_shortcut.py --dev` (from `apps/`; "Phonon dev") | ~2 min | the installed app is the new one |

The `verify` skill (`.claude/skills/verify`) picks and runs the rows a change needs (cargo,
Kotlin, phonon-py + pytest, the live regression) and prints one table; the other rows stay
by hand. The current baselines are named in [VERSIONS.md](VERSIONS.md). If some cases get better and
others get worse, show the numbers and let the author decide. The APK is built only when
the author asks (the phone must be at hand).

## 3. How work is done

- **Design first**: the problem with measurements, the concrete change, what it costs, how
  it will be checked. Code only after the author's "yes", also for steps that were planned.
- **Small steps**: one commit per step, its tests green; a push only when the
  maintainer asks for it at that moment. A finding on the side goes
  into the queue (ROADMAP), not into the current step.
- **Measure before and after**: the first Rust ports were slower than numpy, and a guess
  about where memory goes was wrong twice (S5: the one-time list, not the previews).
  `PHONON_HEAP`, `stream_regress` (`run`, `sim`, `trace`), the `profile` spans in the core and `tx_check` exist for this.
- **Heavy runs use every core** (the author, 2026-12-14): a test, sweep, regression or
  simulation that is run often or computes for more than ~30 s spreads its independent
  pieces (points, cases, recordings, test classes) over all CPU cores by default, not one
  after the other; the OS keeps what the system needs. Processes for Python work (the GIL
  lets threads use one core), threads in Rust. The result must not depend on the number of
  workers: each piece has its own seed, rows come back in the plan's order (checked once:
  1 worker and all workers give identical output). A `--jobs N` / `PHONON_JOBS=N` option
  sets fewer (1 = the old sequential run). `sweep.py` 8 min 53 s -> 1 min 11 s on 16 cores;
  `stream_regress` and `cargo test` already do this; pytest and the Kotlin tests next
  (ROADMAP).
- **Results stay the same unless a change is meant**: a picture hash, every live
  transmission, the transmitter's audio hash. "Probably the same" is not checked.
- **A problem found on one platform is checked on the other** (the author, 2026-12-04): a bug
  or slowness seen in the PC app is looked for in the phone app, and the other way round,
  before the fix is designed; the finding says where it was checked and what was found
  there. Most of the UI is one code (`apps/shared`), but audio, pictures, files and
  threads are not (`desktopMain` / `androidMain`): e.g. the PC microphone came in 250 ms
  bursts from Java Sound's 1 s buffer, Android's AudioRecord reads differently.
- **Write the state down at milestones** (memory, these docs) and start the next large step
  in a fresh session rather than one long one.
- **Code cites the spec, not another implementation** (DECISIONS I4): a comment says which
  PROTOCOL section a rule comes from and where its reason is (DECISIONS, DESIGN), never
  "as the Python version does". A rule that matters for a port (a tie, a rounding) is
  stated in words ("the first of equals wins", "round half to even"). The first Python
  reference is history (tag `python-reference-last`), cited only as such.

## 4. Adding things without extra work

- **A modem**: its row in `modems.rs` (H6: what it can do; no `starts_with` on a name anywhere), DECISIONS C6 (id appended to `header.MODEM_IDS`, never reordered; PROTOCOL.md
  and a vector; `sweep.py` against the previous one; `table.json` regenerated; its
  distance to theory at the threshold, RULES 6).
- **A content kind**: the codec registry (DECISIONS E6, PROTOCOL 8.1), not a new layout.
- **A setting**: `Settings` in the shared UI (the `detectSstv` pattern), with its
  translation in `Strings.kt`.
- **A receiver event**: `StreamEvent` in the core, its `RxEvent` in phonon-api `receiver.rs`, the Kotlin
  `RxModel.onEvent`; never heavy work in the event handler itself.
- **Tools to reuse**: `stream_regress` (live + sim + compare), `trace` (every event of one
  recording or case), the channel simulator (`channel.rs`), `constellation`, `probe.py`.

## 5. The apps' UI (the UI rework, from 2026-12-04)

The UI gets the same treatment as the core: audit with numbers, then one fix at a time, each
measured before and after, on both platforms (section 3). The rules found so far:

- **A panel's size and place never depend on background work.** Something that comes later
  (a build, a decode) is shown in a place kept for it, or the last result stays dimmed
  while the next is made; a panel does not appear and vanish with a job. (C3: the packet
  map came back after every automatic build and took half of the crop editor's space.)
- **An editor works on a draft.** A drag or a typed character changes only the editor's
  own state; the model gets the result once, on Done, and only then is anything encoded or
  built. Cancel drops the draft. (C3: every move of the crop frame was the real edit, so
  every pause re-encoded a 12 MP photo, ~0.7 s on the PC, and rebuilt the signal.)
- **An editor is a mode of its own**: while it is open, what would replace its subject
  (other pickers, the queue, size lines) waits; nothing around it comes or goes.
- **What changes many times a second is read while drawing**, not while composing (a
  `Canvas` reads the state): a new waterfall row redraws a picture, it does not compose a
  card with its labels again. `UiCounters` counts compositions for the tests.
- **Nothing but reading on the microphone thread** (section 1): the work on each block runs
  behind a bounded `ChunkPump`; a block dropped there is counted and shown, never silent.
- **Background work reaches the UI in batches**: changes from a worker thread go into one
  ordered queue that the UI thread applies together at most ~20 times a second, never one
  UI-thread run per event (`RxModel.post`). A budget test counts the runs (`RxBudgetTest`).
- **What comes later gets its place kept**: a line that a job fills (progress, a note, the
  SNR text) keeps its lines while empty; a button that is not usable now is greyed out,
  not removed; something whose height follows the content (the packet map) goes last, so
  nothing stands under it. A button whose text changes is as wide as its widest text
  (`StableText`). What the USER opens (a switch with its settings) may move only what stands
  below it. `LayoutStabilityTest` walks every screen through its states and fails when an
  element moves; a new screen or state goes into it (every new feature comes with its UI
  test), and its pictures of the states are looked at too: a hole or a squeezed panel moves
  nothing.
- **A frequent change wakes only what shows it**: a value that changes many times (an
  airtime per modem, a lamp, a slider) is read by the smallest composable that shows it;
  one entry of a `SnapshotStateMap` is read through `derivedStateOf` (a plain read wakes
  every reader of the map). `RecomposeBudgetTest` holds a budget per change.

## 6. Lessons from the protocol work (before the rework)

- **Every on-air choice is an id in an append-only table**; retired ids are never reused.
- **Test vectors are computed by running code, never typed in**, ideally checked by an
  independent implementation. `tests/test_spec.py` is that implementation, written from
  PROTOCOL.md's text only; its first run found two places where the text did not define the
  signal (REVIEW 2.1, 2.3). A failing test_spec means the code or the text is wrong: fix one
  of them, never the test to match the code.
- **No `round()` on an on-air value** (Python rounds half to even, C / Rust do not):
  integer formulas only (REVIEW 2.4).
- **Ideal-channel BER must match theory**; if not, the measurement is wrong.
- **A modem's distance to theory is measured at its threshold, not only high** (E58: room /
  air lost 0.7-1.8 dB for months, unseen at high SNR where their estimates are accurate; and
  on the blocks the stream sends: a longer test block showed a loss the apps never have):
  (1) the block's raw BER on the ideal channel within 0.5 dB of the (correct) theory at the
  modem's threshold SNR; (2) every receiver estimate (timing, frequency, channel, noise)
  checked at the threshold SNR and on the motion / echo models; (3) a "distance to the
  limit" table per modem (theory -> raw BER -> codeword) kept current in DESIGN.
- **Compare modems with the same SNR reference** (average favours OFDM by its PAPR; peak is
  what a peak-limited radio sees) and always with a clock error (`--ppm 30`).
- **Simulate the real defect before fixing it** (moving phone, lost band, room IR): every
  live failure of 2026-11-25/26 was reproduced in `channel.py` first.
- **A receiver-side improvement that cannot be checked on old recordings is suspect**: keep
  recordings, replay them after changes (format changes break them: note it).
- **Measure a port, do not assume it is faster**: the first Rust preamble search and ultra
  downconverter were slower than numpy (linear FFT correlations of 65536 points, a direct
  261-tap FIR).
- **Gates and detectors need a "nothing there" test** (noise, every other modem): the
  Doppler gate passed motion tests and silently warped every other modem until the full
  test suite caught it.
