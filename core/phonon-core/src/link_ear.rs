//! What the receiver's events mean for the two-way link (EXPERIMENT exp/two-way, link.rs): frames heard, somebody
//! sending, a burst of the partner's over and what is still missing of its object. No sound and no clock here either:
//! the events of a [`StreamReceiver`](crate::stream::StreamReceiver) go in as they come, with the seconds of audio fed.

use std::collections::VecDeque;

use crate::link::{Do, Lack, Station};
use crate::rx::{Event, Locked, RxMemory};
use crate::stream::StreamEvent;
use crate::tx::TxParams;

const SR: f64 = 48000.0;
/// Objects received whole that are remembered: a partner that missed the receipt sends or asks again. Few: their ids are 16
/// bits, and a new object with the id of one of them would be taken for it (4: once in 16,000).
const WHOLE_MAX: usize = 4;
/// A frame whose SNR was not measured counts as this weak.
const SNR_UNKNOWN_DB: f64 = -6.0;
/// A start seen early (Event::Hint) keeps us silent, but not longer than this: it can be nothing, and fsk256's block is 36 s.
const HINT_MAX_S: f64 = 6.0;

/// A burst being heard.
struct Hearing {
    id: u16,
    last_block: i64,
    /// the level of its modem's data against a frame's (link::Step::level_db)
    level_db: f64,
    snrs: Vec<f64>,
}

#[derive(Default)]
pub struct Ear {
    hearing: Option<Hearing>,
    /// its last block is over
    ended: bool,
    /// its transmission is over: nothing more comes of it
    closed: bool,
    /// the content whose header was heard last (packets and objects name none), and whether a modem of the ladder sent it
    latest: Option<(u16, bool)>,
    whole: VecDeque<u16>,
}

impl Ear {
    /// The receiver's events at `now` (seconds of audio fed); `memory`: the receiver's own. Call it after every piece fed,
    /// with no events too.
    pub fn hear(&mut self, now: f64, events: &[StreamEvent], memory: &Locked<RxMemory>, st: &mut Station) -> Vec<Do> {
        let mut out = vec![];
        for e in events {
            match e {
                StreamEvent::Rx(Event::Link { frame, snr_db, .. }) => {
                    let whole = &self.whole;
                    let have = |id: u16| if whole.contains(&id) { Some(Lack { missing: 0, symbol: 0 }) } else { memory.lock().lack(id) };
                    out.extend(st.frame(now, frame, snr_db.unwrap_or(SNR_UNKNOWN_DB), &have));
                }
                StreamEvent::Rx(Event::Preamble { header: Some(h), .. }) => {
                    let step = st.ladder().iter().find(|s| s.modem == h.modem);
                    let (ours, level_db) = (step.is_some(), step.map_or(0.0, |s| s.level_db));
                    self.latest = Some((h.image_id, ours));
                    // (an M-FSK block's header is told when the block is over, says "the last" in the postamble's place, and
                    // its first ones do not say how many there are)
                    let mfsk = crate::mfsk::is_mfsk(&h.modem);
                    let block_s = TxParams::new(&h.modem, Some(&h.fec), (!mfsk).then_some(h.depth as usize), None).map_or(0.0, |p| p.block_samples() as f64 / SR);
                    let (first, total) = (h.first_block as i64, h.total_blocks as i64);
                    let last = if mfsk && h.postamble { first } else { total - 1 };
                    if mfsk && last < 0 { st.busy(now + 1.5 * block_s); }
                    else if mfsk || !h.postamble { st.busy(now + (last + 1 - first - mfsk as i64).max(0) as f64 * block_s + 0.5); }
                    if ours && self.hearing.as_ref().is_none_or(|b| b.id != h.image_id) {
                        self.hearing = Some(Hearing { id: h.image_id, last_block: last, level_db, snrs: vec![] });
                        (self.ended, self.closed) = (false, false);
                    }
                    if let Some(b) = self.hearing.as_mut().filter(|b| b.id == h.image_id && ours) {
                        b.level_db = level_db;
                        if last >= 0 { b.last_block = last; }
                    }
                }
                StreamEvent::Rx(Event::Block { block, snr_db, .. }) => if let Some(b) = &mut self.hearing {
                    b.snrs.extend(snr_db.map(|v| v - b.level_db));
                    self.ended |= b.last_block >= 0 && *block >= b.last_block;
                },
                StreamEvent::Rx(Event::Object { obj: 0, .. }) => if let Some((id, true)) = self.latest {
                    self.is_whole(id);
                    // (after a receipt that said "1 missing": the partner is told now, not after its next burst)
                    if self.hearing.is_none() { self.over(id); }
                },
                // whole here, not decoded again: the partner missed the receipt
                StreamEvent::Rx(Event::Repeat { image_id, until }) => {
                    st.busy(*until as f64 / SR);
                    self.is_whole(*image_id);
                    self.over(*image_id);
                }
                StreamEvent::Rx(Event::Hint { end, .. }) => st.busy((*end as f64 / SR).min(now + HINT_MAX_S)),
                StreamEvent::Done(_) => {
                    (self.ended, self.closed) = (true, true);
                    if self.hearing.as_ref().is_some_and(|b| !self.whole.contains(&b.id)) { st.quiet(now); }
                }
                _ => {}
            }
        }
        if !self.ended { return out; }
        let Some(b) = &self.hearing else {
            self.ended = false;
            return out;
        };
        let lack = if self.whole.contains(&b.id) { Some(Lack { missing: 0, symbol: 0 }) } else {
            match memory.lock().lack(b.id) {
                // all its packets are there and the object is not told yet: it comes with the end of the transmission; and
                // if it does not come then, what was put together is not what was sent
                Some(l) if l.missing == 0 && !self.closed => return out,
                Some(l) => Some(Lack { missing: l.missing.max(1), ..l }),
                None => None,
            }
        };
        let b = self.hearing.take().expect("above");
        self.ended = false;
        out.extend(st.data(now, b.id, lack, &b.snrs));
        out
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
        if self.hearing.as_ref().is_none_or(|b| b.id != id) { self.hearing = Some(Hearing { id, last_block: 0, level_db: 0.0, snrs: vec![] }); }
        self.ended = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::header::Layout;
    use crate::link::{ladders, Config, Frame, Tell, KIND_AIR};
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

        fn says(&mut self) -> Frame {
            let at = self.st.due();
            let Do::Send(f) = self.st.tick(at).remove(0) else { panic!("a frame") };
            self.st.sent(at);
            f
        }
    }

    /// The real receiver's events: a call, a burst with a part of an object, the rest of it, the same once more.
    #[test]
    fn bursts_through_the_receiver() {
        let l = ladders();
        let s = l[KIND_AIR as usize][2].clone(); // room-qpsk
        let cfg = Config { ladders: l, turn_s: 0.5, lead_s: 0.0, frame_s: 2.0, decode_s: 1.5, burst_s: 45.0, extra: 0.1, margin_db: 2.0 };
        let mut b = Hears { rx: StreamReceiver::new(true, false, None), ear: Ear::default(), st: Station::new("B", cfg, 1), now: 0.0 };
        let frame = |f: Frame| TxStream::frame(f.to_bytes(), 4, &TxParams::new("fsk16", None, None, None).unwrap()).unwrap().collect().unwrap().0;
        let call = frame(Frame::Call { session: 5, kind: KIND_AIR, pause: 0, from: "A".into(), to: "b".into() });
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
        p.end_sound = false;
        let burst = |first: usize, n: usize, round: usize| TxStream::burst(&[&object[..]], &file, CODEC_FILE, &p, first, n, round).unwrap().collect().unwrap().0;
        assert_eq!(b.hear(&burst(0, 16, 0)), [Do::Tell(Tell::Linked("A".into()))]);
        assert!(b.st.due() >= b.now - 3.0, "not while it was sending");
        let Frame::Receipt { id: of, missing, symbol, step, .. } = b.says() else { panic!() };
        assert_eq!((of, missing as usize, symbol as usize), (id, k - 16, s.symbol));
        assert!(step > 2, "heard without noise: faster, {step}");
        assert_eq!(b.hear(&burst(16, 8, 1)), [Do::Tell(Tell::Received(id))]);
        assert!(matches!(b.says(), Frame::Receipt { missing: 0, .. }));
        // its receipt was lost: the partner asks, or sends again; told once
        assert_eq!(b.hear(&frame(Frame::Ask { session: 5, id })), []);
        assert!(matches!(b.says(), Frame::Receipt { missing: 0, .. }));
        assert_eq!(b.hear(&burst(24, 8, 2)), []);
        assert!(matches!(b.says(), Frame::Receipt { missing: 0, .. }));
    }
}
