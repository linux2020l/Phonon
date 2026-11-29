"""Streaming receiver: listen continuously, decode a transmission while it plays.

pipeline.receive() takes a whole recording. StreamReceiver takes the audio in
pieces as it comes from a microphone (feed()), and does the same work as soon
as the audio for it is there:

    idle       every HOP_S, look for a preamble in the newest audio (cheap)
    preamble   wait for the header's audio, read it; no header = false alarm
    segment    decode each block the moment its audio is complete
               (pipeline._SegmentDecoder, the same code the batch receiver uses)
    next       the next segment starts right after the last block: look for
               its preamble there; same settings = next segment, other settings
               of the same picture = next part (hybrid), another picture = a
               new transmission; no preamble after a full segment = it was
               lost, decode the segment at the predicted place anyway
    done       when every object is complete, or the transmission ended: if
               something is missing, one batch pass (pipeline.receive) over the
               audio kept so far recovers what the live pass could not (the
               blocks before the first preamble heard, a lost header); then the
               result goes out as the "done" event and the receiver listens again

Events: the same as pipeline.receive (preamble, layout, packet,
codeword_failed, object) plus "done" with result= a pipeline.ReceiveResult,
or None and reason= a text when nothing could be received. Preamble times are
counted from the first sample ever fed.

Two bands (since 2026-11-26): StreamReceiver runs one _BandReceiver on the
audio as it is and one on its near-ultrasonic band shifted down
(ultra.Downconverter), so an ultra-* transmission is received like any other,
without a setting. Both share the results and the memory.

Not changed: the protocol. A stream fed in pieces gives the same picture as
pipeline.receive() on the whole recording (tests/test_stream.py).
"""

import dataclasses

import numpy as np

from . import analog, doppler, header, packets, pipeline, sync, ultra as ultrasonic
from .pipeline import ProtocolParams

HOP_S = 0.25            # preamble search interval while idle
NEXT_TOLERANCE_S = 0.3  # search window around the predicted next preamble
KEEP_S = 60.0           # audio kept while idle (for the final batch pass)
CUT_BLOCKS = 2          # blocks without a packet before looking for a new transmission


class _Buffer:
    """A growing float64 array with amortised appends (doubling capacity) and a
    `base`: the absolute sample index of its first sample, so positions stay
    valid when old audio is dropped."""

    def __init__(self):
        self.data = np.zeros(1 << 16)
        self.n = 0
        self.base = 0

    def append(self, x: np.ndarray) -> None:
        need = self.n + len(x)
        if need > len(self.data):
            grown = np.zeros(max(need, 2 * len(self.data)))
            grown[: self.n] = self.data[: self.n]
            self.data = grown
        self.data[self.n: need] = x
        self.n = need

    def view(self) -> np.ndarray:
        return self.data[: self.n]

    @property
    def end(self) -> int:       # absolute index one past the newest sample
        return self.base + self.n

    def drop_before(self, absolute: int) -> None:
        k = min(max(0, absolute - self.base), self.n)
        if k:
            self.data[: self.n - k] = self.data[k: self.n]
            self.n -= k
            self.base += k


class StreamReceiver:
    """Listens on both bands: the audio as it is and its near-ultrasonic band
    (ultra-* modems). feed / flush / receiving / results / sources as one.
    With pipeline.USE_CORE (an app called rust_core.enable()) it is the core's
    receiver instead (rust_core.StreamReceiver, the same interface)."""

    def __new__(cls, *args, **kwargs):
        if cls is StreamReceiver and pipeline.USE_CORE:
            from . import rust_core
            return rust_core.StreamReceiver(*args, **kwargs)
        return super().__new__(cls)

    def __init__(self, events=None, sample_rate: int = 48000, keep_s: float = KEEP_S,
                 memory: pipeline.RxMemory | None = None, ultra: bool = True):
        """memory: where unfinished pictures are kept between transmissions
        (pipeline.RxMemory). Pass the same one to a new receiver (the GUI / app
        restarting "Listen") to keep them; default: a new, empty one.
        ultra: also listen for the ultra modems (costs a second preamble search)."""
        self.memory = memory if memory is not None else pipeline.RxMemory()
        self.results = []              # every "done" result of either band, in order
        self.sources = []
        self.bands = [_BandReceiver(events, sample_rate, keep_s, self.memory, False,
                                    self.results, self.sources)]
        if ultra:
            self.bands.append(_BandReceiver(events, sample_rate, keep_s, self.memory, True,
                                            self.results, self.sources))

    def feed(self, samples) -> None:
        for b in self.bands:
            b.feed(samples)

    def flush(self) -> None:
        for b in self.bands:
            b.flush()

    @property
    def receiving(self) -> bool:
        return any(b.receiving for b in self.bands)

    @property
    def pilot_locked(self) -> bool:
        """A Doppler pilot (air 7 kHz or ultra 17.2 kHz) is being followed now."""
        return any(b._down.tracker.locked for b in self.bands)


class _BandReceiver:
    def __init__(self, events, sample_rate: int, keep_s: float, memory: pipeline.RxMemory,
                 ultra: bool, results: list, sources: list):
        """ultra: this one hears the ultrasonic band, shifted down as it comes in."""
        self.emit = events or pipeline._no_events
        self.memory = memory
        self.ultra = ultra
        # ultra: shifted down (and dewarped by its pilot); audible: dewarped by the air pilot
        self._down = ultrasonic.make_downconverter() if ultra else doppler.make_dewarper()
        self.sr = sample_rate
        self.keep = int(keep_s * sample_rate)
        self.buf = _Buffer()
        self.pre_len = int(round(sync.PREAMBLE_SECONDS * sample_rate))
        self.searched_to = 0           # absolute: preambles starting before this are handled
        self.last_search_end = 0
        self.done_image = None         # finished picture: its later segments are ignored
        self.results = results         # every "done" result (None for failures)
        self.sources = sources         # per result: "live" or "batch" (the final pass)
        self.session = None

    # --- input --------------------------------------------------------------------
    def feed(self, samples) -> None:
        """Add audio (float, any length) and do whatever it allows."""
        x = np.asarray(samples, dtype=np.float64)
        self.buf.append(self._down.process(x))
        self._process()

    def flush(self) -> None:
        """End of input: finish what is open."""
        self.buf.append(self._down.flush())         # what the filters still hold
        if self.session is not None and "analog" in self.session:
            if not self._receive_analog():          # the body was cut off
                self.results.append(None)
                self.sources.append("live")
                self.emit("done", result=None, reason="analog picture cut off")
                self.session = None
            return
        if self.session is not None:
            s = self.session
            if s["dec"] is not None:
                s["dec"].step(self.buf.view())
                self._finish_segment(s["dec"])
                s["dec"] = None
            self._finalize()

    @property
    def receiving(self) -> bool:
        return self.session is not None

    # --- the state machine ------------------------------------------------------------
    def _process(self) -> None:
        while True:
            if self.session is None:
                if not self._idle():
                    return
            elif not self._receive():
                return

    def _search(self, lo_abs: int, hi_abs: int) -> list:
        """Preambles starting in [lo_abs, hi_abs) whose whole preamble is in the
        buffer; SyncResult.start made absolute."""
        b = self.buf
        lo = max(lo_abs - b.base, 0)
        hi = min(hi_abs - b.base + self.pre_len, b.n)
        if hi - lo < self.pre_len:
            return []
        found = sync.find_all_preambles(b.view()[lo:hi], self.sr)
        out = []
        for s in found:
            start = s.start + lo + b.base
            if (s.score >= pipeline.MIN_PREAMBLE_SCORE and lo_abs <= start < hi_abs
                    and start + self.pre_len <= b.end):
                out.append(dataclasses.replace(s, start=start))
        return out

    def _header_ready(self, s) -> bool:
        """Is the audio of the header after preamble s complete?"""
        # blip unclear (None): wait for the longer, robust header
        longest = pipeline._sync_samples(self.sr, fast=pipeline.header.AIR if s.fast_header else False)
        return s.start + longest + pipeline.MAX_TIMING_STEP <= self.buf.end

    def _read_header(self, s):
        """(header or None, timing); self.newer = the version of a header too new
        for this receiver (for the "preamble" event), else None."""
        local = dataclasses.replace(s, start=s.start - self.buf.base)
        nv = []
        h, timing = pipeline._read_header(self.buf.view(), local, self.sr, self.ultra, nv)
        self.newer = pipeline.newer_version(h, nv)
        return h, timing

    def _idle(self) -> bool:
        """Look for a preamble. True = state changed (call again)."""
        b = self.buf
        if b.end - self.last_search_end < HOP_S * self.sr:
            return False
        self.last_search_end = b.end
        # Search from where the last search stopped (minus a preamble, so one
        # cut in half by the previous window is found whole now).
        for s in self._search(self.searched_to, b.end - self.pre_len + 1):
            if not self._header_ready(s):
                self.searched_to = s.start     # look at it again with more audio
                return False
            h, timing = self._read_header(s)
            self.searched_to = s.start + self.pre_len
            self.emit("preamble", sync=s, header=h, newer=self.newer)
            if h is None or h.image_id == self.done_image:
                continue                       # false alarm, or a picture we have
            if h.postamble:
                # The END of a transmission whose start we missed (joined late, or VOX /
                # squelch cut its preamble; PROTOCOL 3.5): decode the audio kept so far.
                self._late_join(s, h)
                return True
            self._start_session(s, h, timing)
            return True
        self.searched_to = max(self.searched_to, b.end - self.pre_len)
        if b.n > self.keep + self.sr:          # keep KEEP_S of audio while idle
            b.drop_before(b.end - self.keep)
        return False

    def _late_join(self, s, h) -> None:
        """A postamble heard while idle: one batch pass over the kept audio, up to the
        postamble's end (it places the segments before it), reported as "done"."""
        self._start_session(s, dataclasses.replace(h, postamble=False), 0.0)
        sess = self.session
        sess["dec"] = None
        sess["lookback_from"] = self.buf.base
        sess["rescan_from"] = s.start + pipeline._sync_samples(self.sr, pipeline.header.AIR if s.fast_header else False)
        self._finalize(resume_at=None)

    def _start_session(self, s, h, timing) -> None:
        if analog.is_analog(h.modem):
            # An analog picture: one header + body; decoded once all of it is here.
            self.session = {"analog": (s, h, timing), "image_id": h.image_id}
            self.emit("layout", layout=h.layout)
            return
        self.session = {"image_id": h.image_id, "layout": h.layout, "anchor": s,
                        "st": None, "syncs": 1, "headers": 1,
                        "start_abs": s.start, "dec": None, "part": None}
        # "layout" first: a display clears itself for a new picture on it; the
        # "memory" event (earlier packets of this picture) must come after.
        self.emit("layout", layout=h.layout)
        st = self.session["st"] = self.memory.state(h.image_id, self.emit)
        self.session["n_before"] = st.n_before   # packets from earlier transmissions
        st.emit = self.emit
        self._start_part(s, h, timing)
        # Audio a late joiner may still use: up to one segment before this preamble.
        self.session["lookback_from"] = s.start - self.session["part"]["seg_len"] - self.pre_len

    def _start_part(self, s, h, timing) -> None:
        p = ProtocolParams(h.modem, h.rs_parity, h.depth, fec=h.fec)
        # syncs: (segment number in the part, preamble start) of the preambles
        # actually heard; j counts segments, guessed ones included.
        self.session["part"] = {"params": p, "key": pipeline.key_of(h), "syncs": [], "j": -1,
                                "seg_len": pipeline._sync_samples(self.sr, p.fast_header)
                                + p.blocks_per_segment * p.block_samples}
        self._start_segment(s, h.first_block, h.n_blocks, timing)

    def _start_segment(self, s, first_block: int, n_blocks: int, timing: float) -> None:
        """Segment whose preamble is s (start absolute)."""
        sess, part = self.session, self.session["part"]
        p = part["params"]
        part["j"] += 1
        part["syncs"].append((part["j"], s.start))
        ratio = None
        if len(part["syncs"]) >= 2:
            # Segments follow each other at seg_len (sent samples): the
            # preambles' spacing gives the clock ratio, as in the batch receiver.
            ratio = np.polyfit(*zip(*part["syncs"]), 1)[0] / part["seg_len"]
        df = pipeline.data_freq_offset(p.modem, s.freq_offset_hz)
        data = (s.start - self.buf.base + pipeline._sync_samples(self.sr, p.fast_header)
                + int(round(np.clip(timing, -pipeline.MAX_TIMING_STEP, pipeline.MAX_TIMING_STEP))))
        sess["dec"] = pipeline._SegmentDecoder(data, n_blocks, first_block, df, p,
                                               sess["image_id"], sess["st"], ratio)
        sess["n_blocks"], sess["first_block"], sess["df"] = n_blocks, first_block, df
        sess["inferred"] = False

    def _receive_analog(self) -> bool:
        s, h, timing = self.session["analog"]
        local = dataclasses.replace(s, start=s.start - self.buf.base)
        if "arx" not in self.session:       # kept: decodes the body while it arrives
            self.session["arx"] = pipeline.analog_receiver(local, h, timing)
        try:
            r = pipeline.analog_result(self.buf.view(), local, h, timing, self.emit,
                                       self.session["arx"])
        except analog.NeedMoreAudio:
            return False
        self.results.append(r)
        self.sources.append("live")
        if r is not None:
            self.done_image = h.image_id
        self.emit("done", result=r, reason="" if r is not None else "analog meta frame lost")
        self.session = None
        self.searched_to = s.start + self.pre_len
        return True

    def _receive(self) -> bool:
        """Advance the open transmission. True = state changed (call again)."""
        sess = self.session
        if "analog" in sess:
            return self._receive_analog()
        st, dec = sess["st"], sess["dec"]
        view = self.buf.view()
        if dec is not None:
            dec.step(view)
            if self._cut_off(dec):
                return True
            if st.all_complete(sess["layout"]):
                self._finish_segment(dec)
                sess["dec"] = None
                self._finalize()
                return True
            if sess["inferred"] and dec.blk >= 2 and st.total - st.failed == sess["good_before"]:
                # A segment guessed after a lost preamble, and its first two
                # blocks gave nothing: the transmission has ended.
                self._note_empty_tail(dec)
                sess["dec"] = None
                self._finalize()
                return True
            if not dec.finished:
                return False
            self._finish_segment(dec)
            sess["dec"] = None
            sess["next_at"] = dec.start + self.buf.base     # the next segment starts here
        return self._next_segment()

    def _finish_segment(self, dec) -> None:
        """Second pass of the segment, and remember where its trailing blocks
        without a single packet began: a new transmission may start there (a
        short one cut off, then "send more" at once: its preamble falls inside
        the old segment's last blocks, before its header is complete, so
        _cut_off cannot read it yet). _finalize searches again from there."""
        dec.finish(self.buf.view())
        self._note_empty_tail(dec)

    def _note_empty_tail(self, dec) -> None:
        bad = 0
        for entry in reversed(dec.done):
            if any(entry[4]):
                break
            bad += 1
        if bad:
            self.session["rescan_from"] = dec.done[-bad][1] + self.buf.base
        else:
            self.session.pop("rescan_from", None)    # this segment ended well

    def _cut_off(self, dec) -> bool:
        """The transmission was cut off and a new one began (the sender stopped
        and sent again, or a "send more" round followed a picture heard only
        partly): the current segment would otherwise read the new transmission
        as its own missing blocks. Evidence required: CUT_BLOCKS blocks in a
        row without a single packet AND, after their start, a preamble whose
        header decodes. A fade alone (hand, notification) has no new header, so
        it never ends a transmission. True = finalized, resume at that preamble."""
        bad = 0
        for entry in reversed(dec.done):
            if any(entry[4]):
                break
            bad += 1
        if bad < CUT_BLOCKS:
            return False
        sess, b = self.session, self.buf
        frm = max(dec.done[-bad][1] + b.base, sess.get("cut_searched", 0))
        for s in self._search(frm, b.end - self.pre_len + 1):
            if not self._header_ready(s):
                return False
            h, _ = self._read_header(s)
            if h is not None:
                self.emit("preamble", sync=s, header=h, newer=self.newer)
                sess["dec"] = None
                self._finalize(resume_at=s.start)
                return True
        sess["cut_searched"] = max(frm, b.end - self.pre_len)
        return False

    def _next_segment(self) -> bool:
        sess, part = self.session, self.session["part"]
        b = self.buf
        tol = int(NEXT_TOLERANCE_S * self.sr)
        at = sess["next_at"]
        if b.end < at + self.pre_len + tol:
            return False                       # wait for the audio
        cands = self._search(at - tol, at + tol)
        if cands:
            s = max(cands, key=lambda c: c.score)
            if not self._header_ready(s):
                return False
            h, timing = self._read_header(s)
            sess["syncs"] += 1
            self.emit("preamble", sync=s, header=h, newer=self.newer)
            if h is not None:
                sess["headers"] += 1
                if h.image_id != sess["image_id"]:
                    # Another picture right after this one: finish this one, then
                    # let the idle search pick the new one up from its preamble.
                    self._finalize(resume_at=s.start)
                    return True
                if h.postamble:
                    # The transmission's end (PROTOCOL 3.5): nothing follows. Listening
                    # resumes after the postamble, so it is not taken for a late join.
                    sess["rescan_from"] = s.start + pipeline._sync_samples(self.sr, pipeline.header.AIR if s.fast_header else False)
                    self._finalize()
                    return True
                if pipeline.key_of(h) == part["key"]:
                    self._start_segment(s, h.first_block, h.n_blocks, timing)
                else:
                    self._start_part(s, h, timing)
                return True
            # Preamble without a header: same settings, the next blocks.
            if sess["n_blocks"] == part["params"].blocks_per_segment:
                self._start_segment(s, sess["first_block"] + sess["n_blocks"], sess["n_blocks"], 0.0)
                return True
            self._finalize()
            return True
        # No preamble where the next segment would start.
        if sess["n_blocks"] == part["params"].blocks_per_segment and not sess.get("inferred"):
            # A full segment: more may follow, its preamble lost. Decode at the
            # predicted place; give up if nothing decodes (_receive).
            ghost = sync.SyncResult(at, 0.0, sess["df"])   # "preamble" at the predicted place
            self._start_segment(ghost, sess["first_block"] + sess["n_blocks"],
                                sess["n_blocks"], 0.0)
            part["syncs"].pop()        # a guessed position must not steer the clock fit
            sess["inferred"] = True
            sess["good_before"] = sess["st"].total - sess["st"].failed
            return True
        self._finalize()
        return True

    def _finalize(self, resume_at: int | None = None) -> None:
        """Report the transmission ("done") and go back to listening."""
        sess = self.session
        st, layout = sess["st"], sess["layout"]
        complete = bool(st.objects) and st.all_complete(layout)
        result = None
        source = "live"
        if not complete:
            # One batch pass over everything kept: recovers the blocks before
            # the first preamble heard, segments whose header was lost, ...
            # Only news is passed on (no packet / object twice).
            seen = {(o, e) for o, ob in st.objects.items() for e in ob.decoder.symbols}
            reported = set(st.reported)

            def news(kind, **d):
                if kind == "packet":
                    if (d["obj"], d["esi"]) in seen:
                        return
                    seen.add((d["obj"], d["esi"]))
                elif kind == "object":
                    if d["obj"] in reported:
                        return
                    reported.add(d["obj"])
                elif kind in ("preamble", "layout", "codeword_failed", "memory"):
                    return
                self.emit(kind, **d)

            end = (resume_at if resume_at is not None
                   else sess.get("rescan_from", self.buf.end)) - self.buf.base
            start = max(sess["lookback_from"] - self.buf.base, 0)
            try:
                # Same memory: the live packets are in it already, the batch
                # pass adds what it finds (the news filter hides repeats).
                result = pipeline.receive_band(self.buf.view()[start:end], events=news,
                                               memory=self.memory, ultra=self.ultra)
                if result.image_id != sess["image_id"]:
                    result = None
                else:
                    source = "batch"
            except pipeline.ReceiveError:
                result = None
        if result is None and st.objects:
            result = pipeline._make_result(st, layout, sess["image_id"], sess["syncs"],
                                           sess["headers"], sess["anchor"], self.sr,
                                           sess["part"]["params"])
        if result is not None:
            # The batch pass ran on the same memory, so it counted this
            # transmission's live packets as "earlier": the count from the start.
            result = dataclasses.replace(result, earlier_packets=sess["n_before"])
        if result is not None and result.ok:
            self.done_image = sess["image_id"]
            self.memory.forget(sess["image_id"])
        self.results.append(result)
        self.sources.append(source)
        self.emit("done", result=result,
                  reason="" if result is not None else
                  packets.unknown_codec_text(st.unknown_codec) if st.unknown_codec is not None
                  else "no valid packet")
        self.session = None
        self.searched_to = (resume_at if resume_at is not None
                            else min(self.buf.end - self.pre_len,
                                     sess.get("rescan_from", self.buf.end)))
        self.last_search_end = 0
