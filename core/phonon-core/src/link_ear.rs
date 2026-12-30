//! What the receiver's events mean for the two-way link (EXPERIMENT exp/two-way, link.rs): frames heard, somebody
//! sending, a burst of the partner's over and what is still missing of its object. No sound and no clock here either:
//! the events of a [`StreamReceiver`](crate::stream::StreamReceiver) go in as they come, with the seconds of audio fed.

use std::collections::VecDeque;

use crate::link::{late_s, text_id, Blocks, Do, Frame, Lack, Station, Way, KIND_ULTRA, TEXT_PARTS};
use crate::rx::{Event, Locked, RxMemory};
use crate::stream::StreamEvent;
use crate::tx::TxParams;

const SR: f64 = 48000.0;
/// Objects received whole that are remembered: a partner that missed the receipt sends or asks again. Few: their ids are 16
/// bits, and a new object with the id of one of them would be taken for it (4: once in 16,000).
const WHOLE_MAX: usize = 4;
/// A frame whose SNR was not measured counts as this weak.
const SNR_UNKNOWN_DB: f64 = -6.0;
/// What follows a burst's last block (the postamble: half of Step::head_s) when its modem is not of the ladder.
const TAIL_S: f64 = 1.5;
/// No header of a long start is told before this, from its start.
const LONG_START_S: f64 = 1.0;
/// In hand after an end counted from a short start.
const TOLD_S: f64 = 0.1;
/// A postamble this long after the end its burst had said is another burst's.
const TAIL_LATE_S: f64 = 2.0;
/// An M-FSK block that does not say how many there are: the next is told a block later, and by so much more at most (run 74: a half of
/// room-fsk64's block, 9 s, was waited for nothing).
const NEXT_LATE_S: f64 = 2.0;
/// ... and for all of those that were asked for, when the next one is not heard, at most so much longer: not for a block of room-fsk64.
const DUE_MAX_S: f64 = 5.0;
/// After an OFDM burst's last block with packets missing: so long is its end waited for, whose processing can bring them (run 74: "53
/// missing", a second later whole, and the second receipt sounded over 20 s of packets nobody needed).
const DONE_LATE_S: f64 = 1.0;
/// A start seen early (Event::Hint) keeps us silent, but not longer than this: it can be nothing, and fsk256's block is 36 s.
const HINT_MAX_S: f64 = 6.0;

/// A burst being heard.
struct Hearing {
    id: u16,
    /// where its first header heard begins (samples)
    from: i64,
    last_block: i64,
    blocks: Blocks,
    /// the station was told of this very transmission already, which ended then: more has come of it since
    again: Option<f64>,
}

/// A short text being heard, frame by frame.
struct Texting {
    session: u16,
    n: u8,
    parts: [Option<Vec<u8>>; TEXT_PARTS],
    /// how many there are, by the last one
    of: Option<usize>,
    way: Way,
    snr_db: f64,
    /// no next frame by then: it was lost
    until: f64,
}

/// A burst the station was told of, for a log.
#[derive(Debug, Clone)]
pub struct Heard {
    pub id: u16,
    pub lack: Option<Lack>,
    pub blocks: Blocks,
}

#[derive(Default)]
pub struct Ear {
    /// the last one: whoever keeps a log takes it
    pub heard: Option<Heard>,
    hearing: Option<Hearing>,
    /// its last block is over
    ended: bool,
    /// its transmission is over: nothing more comes of it
    closed: bool,
    /// the content whose header was heard last (packets and objects name none), and whether a modem of the ladder sent it
    latest: Option<(u16, bool)>,
    /// when the burst heard last ends (seconds of audio, by its headers), and its object once the station was told of its
    /// end: the postamble comes after that and is not another burst (run 50: every long burst got two receipts)
    end: f64,
    told: Option<(u16, f64)>,
    whole: VecDeque<u16>,
    texting: Option<Texting>,
    /// what is here of one that was not whole: only the rest comes again
    begun: Option<Texting>,
    /// where the frame heard last ends (seconds of audio)
    framed: f64,
    /// the last short texts, by their objects
    texts: VecDeque<(u16, String)>,
}

impl Ear {
    /// The receiver's events at `now` (seconds of audio fed); `memory`: the receiver's own. Call it after every piece fed,
    /// with no events too.
    pub fn hear(&mut self, now: f64, events: &[StreamEvent], memory: &Locked<RxMemory>, st: &mut Station) -> Vec<Do> {
        let mut out = vec![];
        for e in events {
            // (a frame that is here is over, and what began within it was the frame itself: the ultrasonic robust QPSK's looks like the
            // start of an M-FSK block, and every reply to it came 5 s late)
            if let StreamEvent::Rx(Event::Link { end, .. }) = e {
                self.framed = *end as f64 / SR;
                st.quiet(now);
            }
            match e {
                StreamEvent::Rx(Event::Link { frame: Frame::Text { session, n, part, last, more, letters }, way, snr_db, turns, .. }) => {
                    if *session == st.session() { st.felt(now, *turns); }
                    // (a text whose last frame was lost, and the next one here already)
                    if self.texting.as_ref().is_some_and(|t| (t.session, t.n) != (*session, *n)) { out.extend(self.text_over(now, st)); }
                    let begun = self.begun.take().filter(|t| (t.session, t.n) == (*session, *n)).map(|t| Texting { snr_db: f64::INFINITY, ..t });
                    let t = self.texting.get_or_insert_with(|| begun.unwrap_or_else(|| Texting { session: *session, n: *n, parts: Default::default(), of: None, way: *way, snr_db: f64::INFINITY, until: 0.0 }));
                    t.way = *way;
                    t.parts[*part as usize] = Some(letters.clone());
                    t.snr_db = t.snr_db.min(snr_db.unwrap_or(SNR_UNKNOWN_DB));
                    if *last { t.of = Some(*part as usize + 1); }
                    let block_s = way.block_s(st.kind() == KIND_ULTRA);
                    if *more {
                        // (near the threshold a frame is told up to 2 s late)
                        t.until = now + block_s + 2.0;
                        st.busy(now + block_s + way.late_s());
                    } else {
                        out.extend(self.text_over(now, st));
                    }
                }
                StreamEvent::Rx(Event::Link { frame, way, snr_db, turns, .. }) => {
                    let whole = &self.whole;
                    let have = |id: u16| if whole.contains(&id) { Some(Lack::of(0, 0)) } else { memory.lock().lack(id) };
                    // (of a call the session is ours only after it)
                    let ours = frame.session() == st.session();
                    if ours { st.felt(now, *turns); }
                    st.sounded(self.framed);
                    out.extend(st.frame(now, frame, *way, snr_db.unwrap_or(SNR_UNKNOWN_DB), &have));
                    if !ours && frame.session() == st.session() { st.felt(now, *turns); }
                }
                StreamEvent::Rx(Event::Preamble { start, header: Some(h), .. }) => {
                    let step = st.ladder().iter().find(|s| s.modem == h.modem);
                    // (a stranger's: it goes where it would without a link, and gets no receipt)
                    let ours = step.is_some() && h.link.is_some();
                    self.latest = Some((h.image_id, ours));
                    // (an M-FSK block's header is told when the block is over, says "the last" in the postamble's place, and
                    // its first ones do not say how many there are)
                    let mfsk = crate::mfsk::is_mfsk(&h.modem);
                    let block_s = TxParams::new(&h.modem, Some(&h.fec), (!mfsk).then_some(h.depth as usize), None).map_or(0.0, |p| p.block_samples() as f64 / SR);
                    let (first, total) = (h.first_block as i64, h.total_blocks as i64);
                    let last = if mfsk && h.postamble { first } else { total - 1 };
                    let left = (last + 1 - first - mfsk as i64).max(0) as f64 * block_s;
                    // (blocks not heard yet, by what the partner was asked for: with the second of three lost, our receipt sounded over the third
                    // and was not heard, run 76)
                    let due = if mfsk && last < 0 { step.and_then(|s| st.ladder().iter().position(|l| l.modem == s.modem)).and_then(|i| st.blocks_due(h.image_id, i)) } else { None };
                    let more_s = due.map_or(0.0, |n| (n as i64 - first - 2).max(0) as f64 * block_s).min(DUE_MAX_S);
                    let postamble = h.postamble && !mfsk;
                    let same = postamble && self.told.is_some_and(|t| t.0 == h.image_id) && now <= self.end + TAIL_LATE_S;
                    // (a postamble is told as it ends: that is the end of the burst, whatever its first header promised)
                    self.end = if postamble { now }
                        else if mfsk && last < 0 { now + block_s + more_s + (0.5 * block_s).min(NEXT_LATE_S) }
                        // (by where the block lay, not by when it was told: the robust QPSK's 0.6 s after its end, fsk16's 0.1)
                        else if mfsk && left > 0.0 { *start as f64 / SR + block_s + left + 0.6 + late_s(st.kind()) }
                        else if mfsk { now }
                        // (the short start is told sooner than the long one ends: by where it lay, for it is told 0.4 s late, a half of a
                        // short text's sound)
                        else if crate::receiver::starts_short(&h.modem) && now - (*start as f64) / SR < LONG_START_S {
                            *start as f64 / SR + 2.0 * crate::receiver::sync_samples(crate::receiver::header_kind(&h.modem)) as f64 / SR + left + TOLD_S
                        }
                        else { now + left + step.map_or(TAIL_S, |s| s.head_s / 2.0) };
                    st.busy(self.end);
                    // (an M-FSK block that says it is the last: over too, sooner than the one before it promised)
                    if postamble || mfsk && last >= 0 && left == 0.0 { st.quiet(now); }
                    if same { continue; }
                    // (whole already: the rest of the burst that completed it, or the partner missed the receipt, and that
                    // Event::Repeat says. Taken for a new one it stayed "coming" for good, run 51)
                    if self.whole.contains(&h.image_id) { continue; }
                    self.told = None;
                    let at = st.ladder().iter().position(|s| s.modem == h.modem);
                    if ours && self.hearing.as_ref().is_none_or(|b| b.id != h.image_id) {
                        self.hearing = Some(Hearing { id: h.image_id, from: *start, last_block: last, blocks: Blocks::default(), again: None });
                        (self.ended, self.closed) = (false, false);
                    }
                    if let Some(b) = self.hearing.as_mut().filter(|b| b.id == h.image_id && ours) {
                        b.blocks.step = at;
                        if last >= 0 { b.last_block = last; }
                    }
                }
                StreamEvent::Rx(Event::Block { block, snr_db, turns, ok, n, .. }) => if let Some(b) = self.hearing.as_mut().filter(|b| self.latest == Some((b.id, true))) {
                    if let Some(s) = b.blocks.step.and_then(|i| st.ladder().get(i)) { b.blocks.snrs.extend(snr_db.map(|v| s.on_frames_scale(v))); }
                    b.blocks.turns.extend(turns);
                    b.blocks.came += ok;
                    b.blocks.of += n;
                    self.ended |= b.last_block >= 0 && *block >= b.last_block;
                },
                StreamEvent::Rx(Event::Object { obj: 0, .. }) => if let Some((id, true)) = self.latest {
                    self.is_whole(id);
                    // (after a receipt that said "1 missing": the partner is told now, not after its next burst)
                    if self.hearing.is_none() { self.over(id); }
                },
                // whole here, not decoded again: the partner missed the receipt
                StreamEvent::Rx(Event::Repeat { image_id, until, link }) => {
                    st.busy(*until as f64 / SR);
                    // (a burst that sounds now: an ask before it did not ask for this)
                    self.end = self.end.max(now);
                    if !link { continue; }
                    self.told = None;
                    self.is_whole(*image_id);
                    self.over(*image_id);
                }
                StreamEvent::Rx(Event::Hint { modem, start, end, .. }) => if *start as f64 / SR > self.framed - 0.1 {
                    let hop = if modem.ends_with(Way::Hop64.modem(false)) { Way::Hop64.late_s() } else { 0.0 };
                    st.busy((*end as f64 / SR + late_s(st.kind()) + hop).min(now + HINT_MAX_S))
                },
                // (the end of a transmission before the one being heard: its post-processing gives way to the new header and may be told
                // after it. Taken for the new one's end, a receipt goes out over the partner's burst: that is how run 64's log
                // reads, though a replay of its recording did not show it)
                StreamEvent::Done(d) if self.hearing.as_ref().is_some_and(|b| d.head_at < b.from) => {}
                StreamEvent::Done(_) => {
                    (self.ended, self.closed) = (true, true);
                    if self.hearing.as_ref().is_some_and(|b| !self.whole.contains(&b.id)) { st.quiet(now); }
                }
                _ => {}
            }
        }
        if self.texting.as_ref().is_some_and(|t| now > t.until) { out.extend(self.text_over(now, st)); }
        if !self.ended { return out; }
        let Some(b) = &self.hearing else {
            self.ended = false;
            return out;
        };
        let lack = if self.whole.contains(&b.id) { Some(Lack::of(0, 0)) } else {
            // (its first header was lost, and what came before the next one is being decoded: else the partner sends that again)
            let memory = memory.lock();
            if memory.looking(b.id) && !self.closed { return out; }
            match memory.lack(b.id) {
                // all its packets are there and the object is not told yet: it comes with the end of the transmission; and
                // if it does not come then, what was put together is not what was sent
                Some(l) if l.missing == 0 && !self.closed => return out,
                // (nothing decoded is no last word either: run 75's "missing all" was whole 0.6 s later)
                _ if !self.closed && now < self.end + DONE_LATE_S && b.blocks.step.and_then(|i| st.ladder().get(i)).is_some_and(|s| !crate::mfsk::is_mfsk(&s.modem)) => return out,
                Some(l) => Some(Lack { missing: l.missing.max(1), ..l }),
                None => None,
            }
        };
        let mut b = self.hearing.take().expect("above");
        b.blocks.until = b.again.unwrap_or(self.end);
        self.ended = false;
        self.told = Some((b.id, b.blocks.until));
        self.heard = Some(Heard { id: b.id, lack, blocks: b.blocks.clone() });
        out.extend(st.data(now, b.id, lack, &b.blocks));
        out
    }

    /// The text being heard has ended: whole or not, its sender gets a receipt.
    fn text_over(&mut self, now: f64, st: &mut Station) -> Vec<Do> {
        let Some(t) = self.texting.take() else { return vec![] };
        let heard = t.parts.iter().flatten().count();
        // (its last frame not heard: at least that one is missing)
        let missing = t.of.map_or(1, |of| of - t.parts[..of].iter().flatten().count());
        let here = (0..TEXT_PARTS).filter(|&i| t.parts[i].is_some()).fold(0u8, |m, i| m | 0x80 >> i);
        let (id, mut again) = (text_id(t.n), false);
        if missing == 0 {
            let text = crate::mfsk::koi8u_decode(&t.parts[..heard].iter().flatten().flatten().copied().collect::<Vec<u8>>());
            again = self.texts.iter().any(|(i, s)| (*i, s) == (id, &text));
            if !again {
                self.texts.retain(|(i, _)| *i != id);
                self.texts.push_back((id, text));
                if self.texts.len() > WHOLE_MAX { self.texts.pop_front(); }
            }
        }
        let (session, way, snr_db) = (t.session, t.way, t.snr_db);
        if missing > 0 { self.begun = Some(t); }
        st.sounded(self.framed);
        st.text(now, session, id, (missing, here), way, snr_db, again)
    }

    /// The partner sends no more of its object `id`.
    pub fn forget(&mut self, id: u16) {
        if self.hears() == Some(id) { (self.hearing, self.ended) = (None, false); }
    }

    /// The words of a short text received (link::Tell::Received).
    pub fn text(&self, id: u16) -> Option<&str> {
        self.texts.iter().find(|t| t.0 == id).map(|t| t.1.as_str())
    }

    /// The object being heard.
    pub fn hears(&self) -> Option<u16> {
        self.hearing.as_ref().map(|b| b.id)
    }

    fn is_whole(&mut self, id: u16) {
        if self.whole.contains(&id) { return; }
        self.whole.push_back(id);
        if self.whole.len() > WHOLE_MAX { self.whole.pop_front(); }
    }

    /// A burst of `id` that needs no more waiting.
    fn over(&mut self, id: u16) {
        if self.hearing.as_ref().is_none_or(|b| b.id != id) { self.hearing = Some(Hearing { id, from: i64::MIN, last_block: 0, blocks: Blocks::default(), again: self.told.filter(|t| t.0 == id).map(|t| t.1) }); }
        self.ended = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::header::Layout;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use crate::link::{ladders, Waits, Config, Frame, Moves, State, Tell, KIND_AIR};
    use crate::packet::{make_image_id, CODEC_FILE};
    use crate::stream::StreamReceiver;
    use crate::tx_stream::TxStream;

    struct Hears {
        rx: StreamReceiver,
        ear: Ear,
        st: Station,
        now: f64,
    }

    impl Hears {
        /// All of `x` and two seconds of silence; what the station then has to do, what it was told.
        fn hear(&mut self, x: &[f64]) -> Vec<Do> {
            let mut out = vec![];
            for c in [x, &[0.0; 96000]].concat().chunks(4800) {
                self.rx.set_link(self.st.linked_session());
                self.rx.set_seek(self.st.seek());
                self.rx.feed(c);
                while self.rx.has_jobs() {
                    while self.rx.running() { std::thread::sleep(std::time::Duration::from_millis(1)); }
                    self.rx.feed(&[]);
                }
                self.now += c.len() as f64 / 48000.0;
                let (ev, memory) = (self.rx.take_events(), self.rx.memory.clone());
                out.extend(self.ear.hear(self.now, &ev, &memory, &mut self.st));
            }
            out
        }

        /// The frames a receiver that looks for this alone tells: each with its kind and its length.
        fn tell(&mut self, seek: Option<crate::stream::Seek>, x: &[f64]) -> Vec<(Frame, Way, i64)> {
            self.rx.set_seek(seek);
            x.chunks(4800).for_each(|c| self.rx.feed(c));
            self.rx.take_events().into_iter().filter_map(|e| match e { StreamEvent::Rx(Event::Link { frame, way, start, end, .. }) => Some((frame, way, end - start)), _ => None }).collect()
        }

        fn says(&mut self) -> Frame {
            let at = self.st.due();
            let Do::Send(f, _) = self.st.tick(at).remove(0) else { panic!("a frame") };
            self.st.sent(at);
            f
        }
    }

    /// As an app: the station speaks when it is due, 2 s a frame, while the sound goes on. When it began to say what
    /// (run 50: a long burst got its receipt twice, and a receipt went out into the partner's postamble).
    fn talk(h: &mut Hears, x: &[f64], says: &mut Vec<(f64, Frame)>) {
        let mut over = f64::INFINITY;
        for c in [x, &[0.0; 5 * 48000]].concat().chunks(4800) {
            h.rx.set_link(h.st.linked_session());
            h.rx.set_seek(h.st.seek());
            h.rx.feed(c);
            while h.rx.has_jobs() {
                while h.rx.running() { std::thread::sleep(std::time::Duration::from_millis(1)); }
                h.rx.feed(&[]);
            }
            h.now += c.len() as f64 / 48000.0;
            let (ev, memory) = (h.rx.take_events(), h.rx.memory.clone());
            h.ear.hear(h.now, &ev, &memory, &mut h.st);
            if h.now >= over { h.st.sent(h.now); over = f64::INFINITY; }
            if h.st.due() <= h.now {
                for d in h.st.tick(h.now) { if let Do::Send(f, _) = d { says.push((h.now, f)); over = h.now + 2.0; } }
            }
        }
        if over.is_finite() { h.st.sent(h.now); }
    }

    /// Run 74: after the last block "53 missing", the end of the transmission a second later brought the rest, and its receipt sounded over
    /// packets nobody needed. The end is waited for, not for ever.
    #[test]
    fn a_receipt_waits_for_the_end_but_not_long() {
        let cfg = Config { ladders: ladders(), ways: crate::link::ways(), turn_s: 0.5, lead_s: 0.0, frame_s: 1.4, decode_s: 0.5, burst_s: 30.0, extra: 0.1, rings: true, margin_db: 2.0 };
        let told = |modem: &str, end_too: bool| {
            let mut b = Hears { rx: StreamReceiver::new(true, true, None), ear: Ear::default(), st: Station::new("B", cfg.clone(), 1), now: 0.0 };
            let call = Frame::Call { session: 5, kind: KIND_AIR, pause: 0, closes: 1, last: true, from: "A".into(), to: "b".into() };
            b.ear.hear(0.0, &[StreamEvent::Rx(Event::Link { frame: call, way: Way::Qpsk, snr_db: Some(9.0), turns: None, start: 0, end: 67200 })], &b.rx.memory.clone(), &mut b.st);
            b.st.answer(0.0);
            let at = b.st.due();
            b.st.tick(at);
            b.st.sent(at + 1.4);
            let step = ladders()[KIND_AIR as usize].iter().find(|s| s.modem == modem).cloned().unwrap();
            let mut r = crate::channel::Rng::new(3);
            let noise: Vec<u8> = (0..5 * step.per_block * step.symbol - 60).map(|_| r.next_u64() as u8).collect();
            let bytes = crate::filedata::wrap(&noise, "a.bin", false, false, false);
            let file = Layout { mode: crate::picture::LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
            let mut p = TxParams::new(&step.modem, Some(&step.fec), None, None).unwrap();
            (p.end_sound, p.link) = (false, Some(5));
            let x = TxStream::burst(&[&bytes[..]], &file, CODEC_FILE, &p, &[], 0, 5 * step.per_block, 0).unwrap().collect().unwrap().0;
            let (mut now, mut closed, mut heard) = (at + 2.0, None, None);
            let from = now;
            // (a part of it is silence: packets are missing)
            let gone = x.len() / 3..x.len() / 2;
            let x: Vec<f64> = x.iter().enumerate().map(|(i, v)| if gone.contains(&i) { 0.0 } else { *v }).collect();
            for c in [&x[..], &[0.0; 6 * 48000]].concat().chunks(4800) {
                b.rx.set_link(b.st.linked_session());
                b.rx.set_seek(b.st.seek());
                b.rx.feed(c);
                while b.rx.has_jobs() {
                    while b.rx.running() { std::thread::sleep(std::time::Duration::from_millis(1)); }
                    b.rx.feed(&[]);
                }
                now += c.len() as f64 / 48000.0;
                let mut ev = b.rx.take_events();
                if ev.iter().any(|e| matches!(e, StreamEvent::Done(_))) { closed = closed.or(Some(now)); }
                if !end_too { ev.retain(|e| !matches!(e, StreamEvent::Done(_))); }
                b.ear.hear(now, &ev, &b.rx.memory.clone(), &mut b.st);
                if heard.is_none() && b.ear.heard.take().is_some() { heard = Some(now); }
            }
            (heard.expect("told") - from, closed.expect("ended") - from, x.len() as f64 / SR)
        };
        let (heard, closed, _) = told("air-qpsk", true);
        assert!((heard - closed).abs() < 0.05, "with the end, {heard} and {closed}");
        let (heard, _, long) = told("air-qpsk", false);
        assert!(heard < long + DONE_LATE_S + 0.6, "without it soon too, {heard} of {long}");
    }

    /// The ultrasonic robust QPSK's frame looks like the start of an M-FSK block: nobody waits for the end of that.
    #[test]
    fn a_frame_is_not_the_start_of_something_else() {
        let cfg = Config { ways: crate::link::ways(), ladders: ladders(), turn_s: 0.5, lead_s: 0.0, frame_s: 2.0, decode_s: 0.7, burst_s: 45.0, extra: 0.1, rings: true, margin_db: 2.0 };
        let mut b = Hears { rx: StreamReceiver::new(true, true, None), ear: Ear::default(), st: Station::new("B", cfg, 1), now: 0.0 };
        let call = Frame::Call { session: 5, kind: KIND_ULTRA, pause: 0, closes: 1, last: true, from: "A".into(), to: "b".into() };
        b.hear(&[0.0; 48000]);
        b.hear(&TxStream::frame(call.to_bytes(), Way::Qpsk, &TxParams::new("ultra-room-fsk16", None, None, None).unwrap()).unwrap().collect().unwrap().0);
        assert_eq!(b.st.state, State::Ringing);
        b.st.answer(b.now);
        assert!(b.st.due() < b.now + 0.6, "{} s", b.st.due() - b.now);
    }

    /// A piece of a text lost on the way comes alone afterwards: the text is whole with it, and told once.
    #[test]
    fn the_lost_piece_of_a_text_is_enough() {
        let (mut ear, memory) = (Ear::default(), Locked::new(RxMemory::default()));
        let cfg = Config { ladders: ladders(), ways: crate::link::ways(), turn_s: 0.5, lead_s: 0.0, frame_s: 1.4, decode_s: 0.5, burst_s: 30.0, extra: 0.1, rings: true, margin_db: 2.0 };
        let mut st = Station::new("Ivan", cfg, 1);
        let call = Frame::Call { session: 9, kind: KIND_AIR, pause: 0, closes: 1, last: true, from: "Olha".into(), to: String::new() };
        let mut now = 1.0;
        let mut say = |now: f64, f: &Frame, st: &mut Station| ear.hear(now, &[StreamEvent::Rx(Event::Link { frame: f.clone(), way: Way::Qpsk, snr_db: Some(9.0), turns: None, start: ((now - 1.4) * SR) as i64, end: (now * SR) as i64 })], &memory, st);
        say(now, &call, &mut st);
        st.answer(now);
        now = st.due();
        st.tick(now);
        st.sent(now + 1.4);
        let pieces = crate::link::text_frames(9, 5, &"раз два ".repeat(6), TEXT_PARTS).unwrap();
        assert_eq!(pieces.len(), 3);
        let receipt = |st: &mut Station| {
            let t = st.due();
            let Do::Send(Frame::Receipt { missing, map, .. }, _) = st.tick(t).remove(0) else { panic!() };
            st.sent(t + 1.4);
            (missing, map[0], t + 3.0)
        };
        say(now + 4.0, &pieces[0], &mut st);
        say(now + 6.8, &pieces[2], &mut st);
        let (missing, map, t) = receipt(&mut st);
        assert_eq!((missing, map), (1, 0xA0));
        let again = crate::link::text_frames_lacked(pieces, map);
        assert_eq!(again.len(), 1);
        assert_eq!(say(t, &again[0], &mut st), [Do::Tell(Tell::Received(text_id(5)))]);
        assert_eq!(receipt(&mut st).0, 0);
        assert_eq!(ear.text(text_id(5)), Some("раз два ".repeat(6).as_str()));
    }


    #[test]
    fn a_burst_gets_one_receipt_after_its_end() {
        let l = ladders();
        for (step, blocks, k_more) in [(3, 10, 8), (3, 3, 0), (2, 1, 4), (4, 2, 24), (3, 1, 0), (1, 6, 0), (1, 4, 5)] {
            let s = l[KIND_AIR as usize][step].clone();
            let cfg = Config { ways: crate::link::ways(), ladders: l.clone(), turn_s: 1.0, lead_s: 0.0, frame_s: 2.0, decode_s: 1.7, burst_s: 45.0, extra: 0.1, rings: true, margin_db: 2.0 };
            let mut b = Hears { rx: StreamReceiver::new(true, false, None), ear: Ear::default(), st: Station::new("B", cfg, 1), now: 0.0 };
            b.hear(&[0.0; 48000]);
            b.hear(&TxStream::frame(Frame::Call { session: 5, kind: KIND_AIR, pause: 0, closes: 1, last: true, from: "A".into(), to: "b".into() }.to_bytes(), Way::Qpsk, &TxParams::new("fsk16", None, None, None).unwrap()).unwrap().collect().unwrap().0);
            b.st.answer(b.now);
            b.says();
            let n = blocks * s.per_block;
            let mut r = crate::channel::Rng::new(3);
            // (whole one block before the end, or `k_more` packets short)
            let k = if k_more == 0 { (n - s.per_block).max(1) } else { n + k_more };
            let noise: Vec<u8> = (0..k * s.symbol - 60).map(|_| r.next_u64() as u8).collect();
            let object = crate::filedata::wrap(&noise, "a.bin", false, false, false);
            let file = Layout { mode: crate::picture::LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
            let mut p = TxParams::new(&s.modem, Some(&s.fec), None, None).unwrap();
            (p.end_sound, p.link) = (false, Some(5));
            let x = TxStream::burst(&[&object[..]], &file, CODEC_FILE, &p, &[], 0, n, 0).unwrap().collect().unwrap().0;
            let sound = x.iter().rposition(|v| v.abs() > 1e-6).unwrap() as f64 / 48000.0;
            let (t0, mut says) = (b.now, vec![]);
            talk(&mut b, &x, &mut says);
            let at: Vec<String> = says.iter().map(|(t, f)| format!("{:+.1} s: {f:?}", t - t0 - sound)).collect();
            println!("{} x {blocks}: the sound {sound:.1} s; from its end {at:?}", s.modem);
            assert_eq!(says.len(), 1, "{at:?}");
            assert!(matches!(says[0].1, Frame::Receipt { missing, .. } if (missing == 0) == (k_more == 0)), "{at:?}");
            // (the robust QPSK's block is told 0.9 s after its end)
            assert!((0.9..if step == 1 { 2.1 } else { 1.6 }).contains(&(says[0].0 - t0 - sound)), "{at:?}");
        }
    }

    /// A burst of M-FSK too short to say what it is a part of: its station learns how it was heard all the same. Nothing did, and a photo
    /// stayed at the slowest step for good (run 63).
    #[test]
    fn every_burst_tells_how_it_was_heard() {
        let l = ladders();
        for (kind, blocks) in [(KIND_AIR, 1), (KIND_AIR, 2), (crate::link::KIND_ULTRA, 1), (crate::link::KIND_RADIO, 1)] {
            let s = l[kind as usize][0].clone();
            assert!(crate::mfsk::is_mfsk(&s.modem));
            let cfg = Config { ways: crate::link::ways(), ladders: l.clone(), turn_s: 1.0, lead_s: 0.0, frame_s: 2.0, decode_s: 1.7, burst_s: 45.0, extra: 0.1, rings: true, margin_db: 2.0 };
            let mut b = Hears { rx: StreamReceiver::new(true, true, None), ear: Ear::default(), st: Station::new("B", cfg, 1), now: 0.0 };
            let call = Frame::Call { session: 5, kind, pause: 0, closes: 1, last: true, from: "A".into(), to: "b".into() };
            b.ear.hear(0.0, &[StreamEvent::Rx(Event::Link { frame: call, way: Way::Fsk, snr_db: Some(9.0), turns: None, start: 0, end: 67200 })], &b.rx.memory.clone(), &mut b.st);
            b.st.answer(0.0);
            b.says();
            b.hear(&[0.0; 48000]);
            let object = crate::filedata::wrap(&(0..200 * s.symbol).map(|i| (i * i % 251) as u8).collect::<Vec<_>>(), "a.bin", false, false, false);
            let file = Layout { mode: crate::picture::LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
            let mut p = TxParams::new(&s.modem, Some(&s.fec), None, None).unwrap();
            (p.end_sound, p.link) = (false, Some(5));
            let n = blocks * s.per_block;
            b.hear(&TxStream::burst(&[&object[..]], &file, CODEC_FILE, &p, &[], 0, n, 0).unwrap().collect().unwrap().0);
            b.hear(&[0.0; 6 * 48000]);
            let h = b.ear.heard.take().unwrap_or_else(|| panic!("{} {}: {:?}", s.modem, blocks, b.st.state));
            assert_eq!((h.blocks.step, h.blocks.came, h.blocks.of, h.blocks.snrs.len()), (Some(0), blocks, blocks, blocks), "{}: {h:?}", s.modem);
            // (its end: an ask heard after that was answered for it, Station::data. The silences fed are 2 s and 8; told late: link.rs)
            let late = h.blocks.until - (b.now - 10.0);
            assert!((-1.0..1.0 + crate::link::late_s(kind) + crate::link::HOP_LATE_S).contains(&late), "{}: over at {}, {} now", s.modem, h.blocks.until, b.now);
        }
    }

    /// Run 51: the receiver has the picture whole two blocks before the burst's end, and a header in the middle of the
    /// burst comes after that: the object must not begin again (it stayed "coming" for good).
    #[test]
    fn whole_before_its_burst_ends_it_does_not_begin_again() {
        let l = ladders();
        let s = l[KIND_AIR as usize][4].clone();
        let cfg = Config { ways: crate::link::ways(), ladders: l, turn_s: 0.5, lead_s: 0.0, frame_s: 1.4, decode_s: 0.5, burst_s: 45.0, extra: 0.1, rings: true, margin_db: 2.0 };
        let mut b = Hears { rx: StreamReceiver::new(true, false, None), ear: Ear::default(), st: Station::new("B", cfg, 1), now: 0.0 };
        b.hear(&[0.0; 48000]);
        b.hear(&TxStream::frame(Frame::Call { session: 5, kind: KIND_AIR, pause: 0, closes: 1, last: true, from: "A".into(), to: "b".into() }.to_bytes(), Way::Qpsk, &TxParams::new("fsk16", None, None, None).unwrap()).unwrap().collect().unwrap().0);
        b.st.answer(b.now);
        b.says();
        let mut r = crate::channel::Rng::new(3);
        let noise: Vec<u8> = (0..(14 * s.per_block + 3) * s.symbol - 60).map(|_| r.next_u64() as u8).collect();
        let object = crate::filedata::wrap(&noise, "a.bin", false, false, false);
        let file = Layout { mode: crate::picture::LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        let mut p = TxParams::new(&s.modem, Some(&s.fec), None, None).unwrap();
        (p.end_sound, p.link) = (false, Some(5));
        let x = TxStream::burst(&[&object[..]], &file, CODEC_FILE, &p, &[], 0, 18 * s.per_block, 0).unwrap().collect().unwrap().0;
        let mut says = vec![];
        talk(&mut b, &x, &mut says);
        assert!(matches!(says[..], [(_, Frame::Receipt { missing: 0, .. })]), "{says:?}");
        assert_eq!(b.ear.hears(), None);
    }

    /// A burst that lost blocks is still being post-processed when the partner's next one begins: its end, told after the new
    /// header, is not the new one's, or a receipt goes out over that. (Read from run 64's log; its recording, replayed, does not
    /// show it.)
    #[test]
    fn the_end_of_the_burst_before_is_not_this_ones() {
        let l = ladders();
        let s = l[KIND_AIR as usize][4].clone();
        let cfg = Config { ways: crate::link::ways(), ladders: l, turn_s: 0.5, lead_s: 0.0, frame_s: 1.4, decode_s: 0.5, burst_s: 45.0, extra: 0.1, rings: true, margin_db: 2.0 };
        let (mut ear, memory, mut st) = (Ear::default(), Locked::new(RxMemory::default()), Station::new("B", cfg, 1));
        let link = |frame: Frame, at: f64| StreamEvent::Rx(Event::Link { frame, way: Way::Qpsk, snr_db: Some(9.0), turns: None, start: (at * SR) as i64, end: ((at + 1.4) * SR) as i64 });
        ear.hear(2.0, &[link(Frame::Call { session: 5, kind: KIND_AIR, pause: 0, closes: 1, last: true, from: "A".into(), to: "b".into() }, 0.6)], &memory, &mut st);
        st.answer(2.0);
        let t = st.due();
        st.tick(t);
        st.sent(t + 1.4);
        ear.hear(8.0, &[link(Frame::Ask { session: 5, id: 9, silent: 0 }, 6.6)], &memory, &mut st);
        let t = st.due();
        st.tick(t);
        st.sent(t + 1.4);
        let at = |s: f64| (s * SR) as i64;
        let header = |start: f64, postamble: bool| StreamEvent::Rx(Event::Preamble { start: at(start), score: 1.0, freq_offset_hz: 0.0, newer: None, fast_header: None, header: Some(crate::header::Header {
            modem: s.modem.clone(), fec: s.fec.clone(), depth: 1, n_blocks: 5, first_block: 0, image_id: 7, layout: Layout { mode: crate::picture::LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 },
            total_blocks: 5, postamble, round: 0, rv: 0, carried: Default::default(), link: Some(5) }) });
        let done = |head: f64| StreamEvent::Done(crate::stream::Done { result: None, reason: String::new(), batch: false, post: Default::default(), head_at: at(head) });
        ear.hear(33.0, &[header(31.0, false), done(20.0)], &memory, &mut st);
        assert!(ear.hears() == Some(7) && ear.heard.is_none());
        assert!(st.due() > 34.0, "not into its sending: {}", st.due());
        // its own
        ear.hear(45.0, &[header(43.0, true), done(43.0)], &memory, &mut st);
        assert_eq!((ear.hears(), ear.heard.take().map(|h| h.id)), (None, Some(7)));
        assert!(matches!(st.tick(46.0)[..], [Do::Send(Frame::Receipt { id: 7, .. }, _)]));
    }

    /// A burst whose first header was lost: what came before the next one (or before the postamble) is decoded from the kept
    /// sound, as of any transmission, and the receipt waits for that. (The headers read there were taken for broken ones, for
    /// their CRC has the session: of 136 packets 40 were left, or none.)
    #[test]
    fn a_lost_header_costs_nothing() {
        let l = ladders();
        let one = |modem: &str, blocks: usize, lost: usize| {
            let s = l[KIND_AIR as usize].iter().find(|s| s.modem == modem).unwrap();
            let cfg = Config { ways: crate::link::ways(), ladders: l.clone(), turn_s: 0.5, lead_s: 0.0, frame_s: 1.4, decode_s: 0.5, burst_s: 45.0, extra: 0.1, rings: true, margin_db: 2.0 };
            let mut b = Hears { rx: StreamReceiver::new(true, false, None), ear: Ear::default(), st: Station::new("B", cfg, 1), now: 0.0 };
            b.hear(&[0.0; 48000]);
            b.hear(&TxStream::frame(Frame::Call { session: 5, kind: KIND_AIR, pause: 0, closes: 1, last: true, from: "A".into(), to: "b".into() }.to_bytes(), Way::Qpsk, &TxParams::new("fsk16", None, None, None).unwrap()).unwrap().collect().unwrap().0);
            b.st.answer(b.now);
            b.says();
            // (the partner has heard the answer: else it is said again amid the burst)
            b.hear(&TxStream::frame(Frame::Ask { session: 5, id: 9, silent: 0 }.to_bytes(), Way::Qpsk, &TxParams::new("fsk16", None, None, None).unwrap()).unwrap().collect().unwrap().0);
            b.says();
            let n = blocks * s.per_block;
            let mut r = crate::channel::Rng::new(3);
            let noise: Vec<u8> = (0..(n - s.per_block) * s.symbol - 60).map(|_| r.next_u64() as u8).collect();
            let object = crate::filedata::wrap(&noise, "a.bin", false, false, false);
            let file = Layout { mode: crate::picture::LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
            let mut p = TxParams::new(&s.modem, Some(&s.fec), None, None).unwrap();
            (p.end_sound, p.link) = (false, Some(5));
            let (mut x, at) = TxStream::burst(&[&object[..]], &file, CODEC_FILE, &p, &[], 0, n, 0).unwrap().collect().unwrap();
            // (a segment's sync lies before its first block)
            let mut heads: Vec<(usize, usize)> = vec![(0, at[0].start)];
            heads.extend(at.windows(2).filter(|w| w[0].segment != w[1].segment).map(|w| (w[0].end, w[1].start)));
            assert!(heads.len() >= lost, "{} segments", heads.len());
            for (from, to) in &heads[..lost] { x[*from..*to].fill(0.0); }
            let mut says = vec![];
            talk(&mut b, &x, &mut says);
            assert!(matches!(says[..], [(_, Frame::Receipt { missing: 0, .. })]), "{} without {lost} of {} headers: {says:?}", s.modem, heads.len());
            heads.len()
        };
        // the first of two; the only one there is, so the postamble says what it was
        std::thread::scope(|t| {
            let one = &one;
            let two = t.spawn(move || one("room-bpsk", 24, 1));
            let only = t.spawn(move || one("air-qpsk", 6, 1));
            assert_eq!((two.join().unwrap() >= 2, only.join().unwrap()), (true, 1));
        });
    }

    /// Run 76: "1 missing" was said, three blocks of the robust QPSK came for it, the first brought it, the second was not heard: the receipt
    /// sounded over the third. The partner sends as many as it was asked for, so their end is known.
    #[test]
    fn a_lost_block_is_not_the_end() {
        let l = ladders();
        let s = l[KIND_AIR as usize].iter().find(|s| s.modem == "room-qpsk-x3").unwrap();
        let cfg = Config { ways: crate::link::ways(), ladders: l.clone(), turn_s: 0.5, lead_s: 0.0, frame_s: 1.4, decode_s: 0.5, burst_s: 45.0, extra: 0.1, rings: true, margin_db: 2.0 };
        let mut b = Hears { rx: StreamReceiver::new(true, false, None), ear: Ear::default(), st: Station::new("B", cfg, 1), now: 0.0 };
        let frame = |f: Frame| TxStream::frame(f.to_bytes(), Way::Qpsk, &TxParams::new("fsk16", None, None, None).unwrap()).unwrap().collect().unwrap().0;
        b.hear(&[0.0; 48000]);
        b.hear(&frame(Frame::Call { session: 5, kind: KIND_AIR, pause: 0, closes: 1, last: true, from: "A".into(), to: "b".into() }));
        b.st.answer(b.now);
        b.says();
        b.hear(&frame(Frame::Ask { session: 5, id: 9, silent: 0 }));
        b.says();
        let mut r = crate::channel::Rng::new(3);
        let object = crate::filedata::wrap(&(0..150).map(|_| r.next_u64() as u8).collect::<Vec<_>>(), "a.bin", false, false, false);
        assert_eq!(object.len().div_ceil(s.symbol), 2);

        let file = Layout { mode: crate::picture::LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        let mut p = TxParams::new(&s.modem, Some(&s.fec), None, None).unwrap();
        (p.end_sound, p.link) = (false, Some(5));
        let burst = |from: usize, n: usize| TxStream::burst(&[&object[..]], &file, CODEC_FILE, &p, &[], from, n, 0).unwrap().collect().unwrap();
        let mut says = vec![];
        talk(&mut b, &burst(0, 1).0, &mut says);
        assert!(matches!(says[..], [(_, Frame::Receipt { missing: 1, .. })]), "{says:?}");
        let (mut x, at) = burst(1, 3);
        assert_eq!(at.len(), 3);
        x[at[0].end..at[1].end].fill(0.0);
        let (from, end) = (b.now, at[2].end as f64 / 48000.0);
        says.clear();
        talk(&mut b, &x, &mut says);
        assert!(matches!(says[..], [(t, Frame::Receipt { missing: 0, .. })] if (end..end + 3.5).contains(&(t - from))), "from {from}, end {end}: {says:?}");
    }

    /// With sound: a phone in a hand that swings and loses a burst by that says so and asks for a step for it (a swing across the way
    /// to the partner breaks nothing: no matter then); the same phone at rest does not.
    #[test]
    fn a_hand_is_heard() {
        let l = ladders();
        let cfg = Config { ways: crate::link::ways(), ladders: l.clone(), turn_s: 0.5, lead_s: 0.0, frame_s: 1.4, decode_s: 0.5, burst_s: 45.0, extra: 0.1, rings: true, margin_db: 2.0 };
        let broken = AtomicUsize::new(0);
        std::thread::scope(|s| for (swing, seed) in [(0.05, 1), (0.05, 2), (0.05, 3), (0.05, 4), (0.05, 5), (0.0, 1), (0.0, 2)] { let (l, cfg, broken) = (&l, cfg.clone(), &broken); s.spawn(move || {
            let mut b = Hears { rx: StreamReceiver::new(true, false, None), ear: Ear::default(), st: Station::new("B", cfg, 1), now: 0.0 };
            let frame = |f: Frame| TxStream::frame(f.to_bytes(), Way::Qpsk, &TxParams::new("fsk16", None, None, None).unwrap()).unwrap().collect().unwrap().0;
            let mut noise = crate::channel::Rng::new(seed);
            let mut hand = |x: Vec<f64>| -> Vec<f64> { crate::channel::hand_in_a_room(&[&[0.0; 4800][..], &x, &[0.0; 48000]].concat(), swing, seed).iter().map(|v| v + 0.003 * noise.normal()).collect() };
            b.hear(&hand(frame(Frame::Call { session: 5, kind: KIND_AIR, pause: 0, closes: 1, last: true, from: "A".into(), to: "b".into() })));
            b.st.answer(b.now);
            b.says();
            b.hear(&hand(frame(Frame::Ask { session: 5, id: 9, silent: 0 })));
            b.says();
            let step = &l[KIND_AIR as usize][5];
            let object = crate::filedata::wrap(&(0..200 * step.symbol).map(|i| (i * i % 251) as u8).collect::<Vec<_>>(), "a.bin", false, false, false);
            let file = Layout { mode: crate::picture::LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
            let mut p = TxParams::new(&step.modem, Some(&step.fec), None, None).unwrap();
            (p.end_sound, p.link) = (false, Some(5));
            b.hear(&hand(TxStream::burst(&[&object[..]], &file, CODEC_FILE, &p, &[], 0, 3 * step.per_block, 0).unwrap().collect().unwrap().0));
            b.hear(&[0.0; 4 * 48000]);
            let lost = b.ear.heard.as_ref().is_some_and(|h| 2 * h.blocks.came < h.blocks.of);
            let Frame::Receipt { step, moves, .. } = b.says() else { panic!() };
            if swing > 0.0 && lost { broken.fetch_add(1, Ordering::Relaxed); assert!(matches!(moves, Moves::Slowly | Moves::Fast) && l[KIND_AIR as usize][step as usize].moves, "{moves:?}, step {step}"); }
            else if swing == 0.0 { assert!(!lost && moves == Moves::Still && (4..8).contains(&step), "{moves:?}, step {step}"); }
        }); });
        assert!(broken.load(Ordering::Relaxed) >= 2, "the case meant: {broken:?}");
    }

    /// Run 58: a stranger's picture amid a link was taken for the partner's and got a receipt from both. It is received, and
    /// not by the link; a link's burst is read by nobody else.
    #[test]
    fn a_stranger_amid_a_link() {
        let l = ladders();
        let cfg = Config { ways: crate::link::ways(), ladders: l.clone(), turn_s: 0.5, lead_s: 0.0, frame_s: 1.4, decode_s: 0.5, burst_s: 45.0, extra: 0.1, rings: true, margin_db: 2.0 };
        let file = Layout { mode: crate::picture::LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        // an OFDM modem, the robust QPSK, an M-FSK one: the session is in the header's CRC or in the message's
        let one = |step: usize| {
            let s = &l[KIND_AIR as usize][step];
            let mut b = Hears { rx: StreamReceiver::new(true, false, None), ear: Ear::default(), st: Station::new("B", cfg.clone(), 1), now: 0.0 };
            b.hear(&[0.0; 48000]);
            b.hear(&TxStream::frame(Frame::Call { session: 5, kind: KIND_AIR, pause: 0, closes: 1, last: true, from: "A".into(), to: "b".into() }.to_bytes(), Way::Qpsk, &TxParams::new("fsk16", None, None, None).unwrap()).unwrap().collect().unwrap().0);
            b.st.answer(b.now);
            b.says();
            // (the partner has heard the answer: else the link is given up in the 17 s of a slow block)
            b.hear(&TxStream::frame(Frame::Ask { session: 5, id: 9, silent: 0 }.to_bytes(), Way::Qpsk, &TxParams::new("fsk16", None, None, None).unwrap()).unwrap().collect().unwrap().0);
            b.says();
            let object = crate::filedata::wrap(&[step as u8 + 1; 60], "a.bin", false, false, false);
            let burst = |link: Option<u16>| {
                let mut p = TxParams::new(&s.modem, Some(&s.fec), None, None).unwrap();
                (p.end_sound, p.link) = (false, link);
                TxStream::burst(&[&object[..]], &file, CODEC_FILE, &p, &[], 0, s.per_block, 0).unwrap().collect().unwrap().0
            };
            let headers = |x: &[f64], link: Option<u16>| {
                let mut rx = StreamReceiver::new(true, false, None);
                rx.set_link(link);
                rx.feed(&[0.0; 48000]);
                [x, &[0.0; 3 * 48000]].concat().chunks(4800).for_each(|c| rx.feed(c));
                rx.flush();
                rx.take_events().iter().filter_map(|e| match e { StreamEvent::Rx(Event::Preamble { header: Some(h), .. }) => Some(h.link), _ => None }).collect::<Vec<_>>()
            };
            for link in [Some(6), None] {
                let (x, mut says) = (burst(link), vec![]);
                talk(&mut b, &x, &mut says);
                assert!(says.is_empty() && b.ear.hears().is_none(), "{} of {link:?}: {says:?}", s.modem);
                // (a stranger's was received beside the talk until DECISIONS J28: the receiver looks for the partner alone)
                assert_eq!(b.ear.latest, None, "{}: neither a stranger's nor another link's is received", s.modem);
                // (an M-FSK block of 17 s takes long to look for)
                assert!(step == 0 || headers(&x, None).is_empty() == link.is_some(), "{}", s.modem);
            }
            let (x, mut says) = (burst(Some(5)), vec![]);
            assert!(step == 0 || headers(&x, Some(5)).iter().all(|l| *l == Some(5)));
            // (the same object from the partner after the stranger's: ours)
            talk(&mut b, &x, &mut says);
            assert!(matches!(says[..], [(_, Frame::Receipt { missing: 0, .. })]), "{}: {says:?}", s.modem);
        };
        std::thread::scope(|t| for step in [3, 1, 0] { let one = &one; t.spawn(move || one(step)); });
    }

    /// The real receiver's events: a call, a burst with a part of an object, the rest of it, the same once more.
    #[test]
    fn bursts_through_the_receiver() {
        let l = ladders();
        let s = l[KIND_AIR as usize][2].clone(); // room-qpsk
        let cfg = Config { ways: crate::link::ways(), ladders: l, turn_s: 0.5, lead_s: 0.0, frame_s: 2.0, decode_s: 1.5, burst_s: 45.0, extra: 0.1, rings: true, margin_db: 2.0 };
        let mut b = Hears { rx: StreamReceiver::new(true, false, None), ear: Ear::default(), st: Station::new("B", cfg, 1), now: 0.0 };
        let frame = |f: Frame| TxStream::frame(f.to_bytes(), Way::Qpsk, &TxParams::new("fsk16", None, None, None).unwrap()).unwrap().collect().unwrap().0;
        let call = frame(Frame::Call { session: 5, kind: KIND_AIR, pause: 0, closes: 1, last: true, from: "A".into(), to: "b".into() });
        // (a detector that has just begun tells a second later)
        assert_eq!(b.hear(&[0.0; 48000]), []);
        assert_eq!(b.hear(&call), [Do::Tell(Tell::Ringing("A".into()))]);
        b.st.answer(b.now);
        assert!(matches!(b.says(), Frame::Answer { session: 5, .. }));

        let mut r = crate::channel::Rng::new(3);
        let noise: Vec<u8> = (0..20 * s.symbol).map(|_| r.next_u64() as u8).collect();
        let object = crate::filedata::wrap(&noise, "a.bin", false, false, false);
        let (id, k) = (make_image_id(&[&object[..]]), object.len().div_ceil(s.symbol));
        let file = Layout { mode: crate::picture::LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        let mut p = TxParams::new(&s.modem, Some(&s.fec), None, None).unwrap();
        (p.end_sound, p.link) = (false, Some(5));
        let burst = |first: usize, n: usize, round: usize| TxStream::burst(&[&object[..]], &file, CODEC_FILE, &p, &[], first, n, round).unwrap().collect().unwrap().0;
        assert_eq!(b.hear(&burst(0, 16, 0)), [Do::Tell(Tell::Linked("A".into()))]);
        assert!(b.st.due() >= b.now - 3.0, "not while it was sending");
        let Frame::Receipt { id: of, missing, symbol, step, .. } = b.says() else { panic!() };
        assert_eq!((of, missing as usize, symbol as usize), (id, k - 16, s.symbol));
        assert!(step > 2, "heard without noise: faster, {step}");
        assert_eq!(b.hear(&burst(16, 8, 1)), [Do::Tell(Tell::Received(id))]);
        assert!(matches!(b.says(), Frame::Receipt { missing: 0, .. }));
        // its receipt was lost: the partner asks, or sends again; told once
        assert_eq!(b.hear(&frame(Frame::Ask { session: 5, id, silent: 12 })), []);
        assert!(matches!(b.says(), Frame::Receipt { missing: 0, .. }));
        assert_eq!(b.hear(&burst(24, 8, 2)), []);
        assert!(matches!(b.says(), Frame::Receipt { missing: 0, .. }));
    }

    /// A station's receiver looks for its session's sound alone (DECISIONS J28): another's transmission does not open, its own band's
    /// frames come as ever, the other band's do not; and what slept hears again, at the right time.
    #[test]
    fn a_link_looks_for_its_own_sound() {
        let cfg = Config { ladders: ladders(), ways: crate::link::ways(), turn_s: 0.5, lead_s: 0.0, frame_s: 1.4, decode_s: 0.5, burst_s: 30.0, extra: 0.1, rings: true, margin_db: 2.0 };
        let st_cfg = cfg.clone();
        let mut st = Station::new("B", cfg, 1);
        assert_eq!(st.seek(), None, "no link: everything");
        let frame = |modem: &str, way: Way| {
            let p = TxParams::new(modem, Some("ldpc12"), Some(1), None).unwrap();
            let r = Frame::Ask { session: 7, id: 9, silent: 3 }.to_bytes();
            let mut x = crate::tx_stream::TxStream::frame(r, way, &p).unwrap().collect().unwrap().0;
            x.extend(vec![0.0; 192_000]);
            x
        };
        let plain = {
            let p = TxParams::new("air-qpsk", Some("ldpc12"), Some(4), None).unwrap();
            let object = vec![5u8; 600];
            let l = crate::header::Layout { mode: crate::picture::LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
            let mut x = crate::tx_stream::TxStream::new(&[&object], &l, crate::packet::CODEC_FILE, &p, 0, 0.0).unwrap().collect().unwrap().0;
            x.extend(vec![0.0; 192_000]);
            x
        };
        let mut rng = crate::channel::Rng::new(5);
        let mut rx = StreamReceiver::new(true, true, None);
        let mut fed = 0i64;
        // (the starts of the frames told, by kind; the headers read; seconds of work for one of sound)
        let mut hear = |rx: &mut StreamReceiver, seek: Option<crate::stream::Seek>, x: &[f64]| {
            rx.set_seek(seek);
            let t = std::time::Instant::now();
            let (mut frames, mut headers) = (vec![], 0);
            for c in x.chunks(4800) {
                let c: Vec<f64> = c.iter().map(|v| v + 1e-3 * rng.normal()).collect();
                rx.feed(&c);
                for e in rx.events.drain(..) {
                    match e {
                        StreamEvent::Rx(Event::Link { way, start, .. }) => frames.push((way, start - fed)),
                        StreamEvent::Rx(Event::Preamble { header: Some(_), .. }) => headers += 1,
                        _ => {}
                    }
                }
            }
            fed += x.len() as i64;
            (frames, headers, t.elapsed().as_secs_f64() * 48000.0 / x.len() as f64)
        };
        let (air, ultra) = (("air-qpsk", KIND_AIR), ("ultra-room-qpsk", KIND_ULTRA));
        // everything, then each band's own twice: the second time its detectors have slept
        for (modem, kind) in [("", 9), air, ultra, air, ultra, ("", 9)] {
            let seek = (kind != 9).then(|| { st.state = State::Linked; st.kind = kind; st.seek().unwrap() });
            for (m, k) in [air, ultra] {
                for way in [Way::Qpsk, Way::Hop16, Way::Hop64] {
                    let (frames, _, work) = hear(&mut rx, seek.clone(), &frame(m, way));
                    println!("looks for {modem:16} sent {m:16} {way:?}: {frames:?}, work {work:.3}");
                    if kind == 9 || k == kind {
                        assert_eq!(frames.len(), 1);
                        assert!(frames[0].0 == way && (0..96_000).contains(&frames[0].1), "{frames:?}");
                    } else {
                        assert_eq!(frames, []);
                    }
                }
            }
            let headers = hear(&mut rx, seek, &plain).1;
            assert_eq!(headers > 0, kind == 9, "a transmission of nobody we are linked with");
        }
        // the receipt "all of it is here", in half the time: by a station that is linked, and nobody else
        let r = Frame::Receipt { session: 0x1234, id: 0x5678, missing: 0, symbol: 0, step: 5, moves: Moves::Slowly, want: true, last: false, more: false, map: crate::link::NO_MAP };
        for (modem, kind) in [air, ultra] {
            for (way, four, seconds) in [(Way::Qpsk, false, 0.9), (Way::Qpsk, true, 0.72), (Way::Hop16, false, 1.152), (Way::Hop64, false, 2.752)] {
                for linked in [true, false] {
                    (st.state, st.kind) = (if linked { State::Linked } else { State::Calling }, kind);
                    let p = TxParams::new(modem, Some("ldpc12"), Some(1), None).unwrap();
                    let mut x = TxStream::receipt(r.receipt().unwrap(), way, four, &p).unwrap().collect().unwrap().0;
                    x.extend(vec![0.0; 192_000]);
                    let heard: Vec<_> = Hears { rx: StreamReceiver::new(true, true, None), ear: Ear::default(), st: Station::new("B", st_cfg.clone(), 1), now: 0.0 }.tell(st.seek(), &x);
                    let want = if linked { vec![(r.clone(), way, (seconds * 48000.0f64).round() as i64)] } else { vec![] };
                    assert_eq!(heard, want, "{modem} {way:?} linked {linked}");
                }
            }
        }
        // while it calls: frames, no data; while it rings: everything
        st.state = State::Calling;
        assert!(st.seek().is_some_and(|s| s.data.is_none() && s.blocks[1].len() == 3 && s.blocks[0].is_empty()));
        st.state = State::Ringing;
        assert_eq!(st.seek(), None);
        // who only waits for a call hears calls, in every band or in the chosen one, and no transmission
        for (waits, by_air, by_ultra) in [(Waits::Calls, 1, 1), (Waits::CallsBy(KIND_AIR), 1, 0), (Waits::CallsBy(KIND_ULTRA), 0, 1)] {
            for state in [State::Idle, State::Ringing] {
                (st.state, st.waits) = (state, waits);
                let mut rx = StreamReceiver::new(true, true, None);
                for (modem, n) in [(air.0, by_air), (ultra.0, by_ultra)] {
                    assert_eq!(hear(&mut rx, st.seek(), &frame(modem, Way::Qpsk)).0.len(), n, "{waits:?} {modem}");
                }
                assert_eq!(hear(&mut rx, st.seek(), &plain).1, 0, "{waits:?}");
            }
        }
        let radio = |w| { let mut s = Station::new("B", st_cfg.clone(), 1); s.waits = w; s.seek().unwrap() }.blocks[0].contains(&Way::Fsk.block(false));
        assert_eq!((radio(Waits::Calls), radio(Waits::CallsBy(crate::link::KIND_RADIO)), radio(Waits::CallsBy(KIND_AIR))), (true, true, false));
    }
}
