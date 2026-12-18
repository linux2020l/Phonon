//! The M-FSK modems (mfsk.rs, EXPERIMENTAL) in the streaming receiver: a listener beside
//! the bands, fed the same raw 48 kHz audio. It has no preamble or segment to wait for:
//! mfsk::Live finds and decodes every block on its own (Costas arrays, E60), and each
//! block's header C (mfsk.rs) says where it belongs. The events and the "done" are those of
//! the other modems (PROTOCOL 19.4):
//!
//!   a block decoded   Preamble (a header made from header C, for the displays), Block,
//!                     its Packet (and Object / Partial as the fountain decoder gives them)
//!   the layout        Layout once the description's parts 0..2 are heard (a file's as
//!                     soon as its first object tells it, mfsk::file_layout); a receiver
//!                     that began in the middle holds the object events until then
//!   done              every object complete, the round's last block, another
//!                     transmission, or no block for END_BLOCKS block lengths
//!   after done        the blocks that follow a complete transmission without a gap (its
//!                     repair blocks: a one-packet text goes out in 2) are skipped without a
//!                     word; the same picture after a gap of END_BLOCKS lengths: Repeat
//!
//! Costs nothing measurable when nothing is sent (3.3 ms of CPU per second of audio for
//! the three detectors, E60 / mfsk.rs) and gives no event for a false start (a codeword
//! that does not decode, or a CRC-32 that fails, is dropped without a word).

use crate::header::{Header, Layout};
use crate::mfsk::{self, Description, Message};
use crate::packet::CODEC_FILE;
use crate::receiver::{make_result, n_objects, PartParams, ReceiveResult, Sync};
use crate::rx::{BlockParams, Event, Locked, RxMemory, SharedState};
use crate::stream::{Done, PostStats, StreamEvent};

/// No block for this many block lengths after the last one: the transmission ended. (The
/// detector reports a block about half a block after its end, E60: 2 lengths leave room.)
pub const END_BLOCKS: i64 = 2;

/// What the listener reports into: the stream's events (somebody listens) or its results.
pub(crate) struct Out<'a> {
    pub memory: &'a Locked<RxMemory>,
    pub listening: bool,
    pub events: &'a mut Vec<StreamEvent>,
    pub results: &'a mut Vec<Done>,
}

impl Out<'_> {
    fn emit(&mut self, e: Event) {
        if self.listening {
            self.events.push(StreamEvent::Rx(e));
        }
    }

    /// A "done" goes to one place (stream.rs report).
    fn done(&mut self, d: Done) {
        if self.listening {
            self.events.push(StreamEvent::Done(d));
        } else {
            self.results.push(d);
        }
    }
}

/// One transmission being received.
struct Session {
    image_id: u16,
    sf: u32,
    round: u8,
    st: SharedState,
    desc: Description,
    layout: Option<Layout>,
    /// object events waiting for the layout
    held: Vec<Event>,
    /// the first block heard (the result's "preamble")
    anchor: Sync,
    blocks: usize,
    n_before: usize,
    /// where the last block heard ends (samples of the audio fed)
    end: i64,
}

/// The M-FSK listener (all three modes).
pub(crate) struct MfskListener {
    live: mfsk::Live,
    fed: i64,
    session: Option<Session>,
    /// the last picture received complete: a repeat of it is skipped (stream.rs done_image)
    done_image: Option<u16>,
    /// that transmission's tail: (image_id, sf, where its last block ends). Its blocks after
    /// "done" are not a repeat: before RX-37 each one said "Already received" in the apps
    /// over the success just shown.
    tail: Option<(u16, u32, i64)>,
}

impl Default for MfskListener {
    fn default() -> Self {
        Self::new()
    }
}

/// The part parameters an M-FSK result names (ldpc12, one codeword a block).
fn params(sf: u32) -> PartParams {
    PartParams { modem: mfsk::name_of(sf).to_string(), fec: mfsk::FEC.to_string(),
                 block: BlockParams { fec: mfsk::FEC, depth: 1, rv: 0 } }
}

impl MfskListener {
    pub fn new() -> MfskListener {
        MfskListener { live: mfsk::Live::new(), fed: 0, session: None, done_image: None, tail: None }
    }

    /// A transmission is open.
    pub fn receiving(&self) -> bool {
        self.session.is_some()
    }

    pub fn feed(&mut self, x: &[f64], out: &mut Out) {
        let mut found = self.live.feed(x);
        found.sort_by_key(|f| f.start); // (the three modes' detectors one after another)
        self.fed += x.len() as i64;
        for f in found {
            self.block(f, out);
        }
        let ended = self.session.as_ref()
            .is_some_and(|s| self.fed > s.end + END_BLOCKS * mfsk::block_samples(s.sf, mfsk::Block::Long) as i64);
        if ended {
            self.finish(out);
        }
    }

    /// The end of the audio: the last blocks, then the open transmission's "done".
    pub fn flush(&mut self, out: &mut Out) {
        for f in self.live.flush() {
            self.block(f, out);
        }
        if self.session.is_some() {
            self.finish(out);
        }
    }

    /// One decoded block.
    fn block(&mut self, f: mfsk::Found, out: &mut Out) {
        let sync = Sync { start: f.start, score: f.score, freq_offset_hz: f.offset_hz, fast_header: None, span: None };
        let (h, pkt) = match mfsk::parse_message(&f.message) {
            None => return, // the CRC-32 failed: a false start that decoded by chance
            Some(Message::Newer(v)) => {
                out.emit(Event::Preamble { start: sync.start, score: sync.score, freq_offset_hz: sync.freq_offset_hz,
                                           header: None, newer: Some(format!("M-FSK header format {v}")),
                                           fast_header: None });
                return;
            }
            Some(Message::Block(h, pkt)) => (h, pkt),
        };
        let same = self.session.as_ref().is_some_and(|s| s.image_id == pkt.image_id && s.sf == f.sf
                                                          && s.round == h.round);
        if !same && self.session.is_some() {
            self.finish(out);
        }
        if self.session.is_none() {
            // a block of the transmission just completed, no gap before it (the same gap
            // that would have ended it): its tail, nothing new and nothing to say
            if let Some((id, sf, end)) = self.tail.as_mut() {
                if *id == pkt.image_id && *sf == f.sf && f.start <= *end + END_BLOCKS * mfsk::block_samples(f.sf, mfsk::Block::Long) as i64 {
                    *end = (*end).max(f.start + mfsk::block_samples(f.sf, mfsk::Block::Long) as i64);
                    return;
                }
            }
            if self.done_image == Some(pkt.image_id) {
                out.emit(Event::Repeat { image_id: pkt.image_id });
                return;
            }
            self.start(&sync, f.sf, h.round, pkt.image_id, out);
        }
        let sess = self.session.as_mut().unwrap();
        if !sess.desc.add(h.block_no, h.part) {
            // the same image id with another description: another transmission
            self.finish(out);
            self.start(&sync, f.sf, h.round, pkt.image_id, out);
            self.session.as_mut().unwrap().desc.add(h.block_no, h.part);
        }
        let sess = self.session.as_mut().unwrap();
        sess.blocks += 1;
        sess.end = sess.end.max(f.start + mfsk::block_samples(f.sf, mfsk::Block::Long) as i64);
        let modem = mfsk::name_of(f.sf).to_string();
        let header = Header {
            modem: modem.clone(), fec: mfsk::FEC.into(), depth: 1, n_blocks: 1, first_block: h.block_no,
            image_id: pkt.image_id, layout: sess.layout.unwrap_or_default(),
            total_blocks: sess.desc.total_blocks().unwrap_or(0), postamble: h.last, round: h.round, rv: 0,
        };
        out.emit(Event::Preamble { start: sync.start, score: sync.score, freq_offset_hz: sync.freq_offset_hz,
                                   header: Some(header), newer: None, fast_header: None });
        let codec = pkt.codec;
        let evs = {
            let mut s = sess.st.lock();
            s.total += 1;
            s.add_mfsk_packet(pkt, h.block_no as i64);
            s.events.push(Event::Block { block: h.block_no as i64, ok: 1, n: 1, snr_db: None, modem, fec: mfsk::FEC.into(),
                                         view: Default::default() });
            std::mem::take(&mut s.events)
        };
        if sess.layout.is_none() {
            let obj0 = sess.st.lock().objects.get(&0).map(|o| o.first.obj_len);
            sess.layout = match sess.desc.layout() {
                Some(l) if crate::header::layout_problem(l.mode, l.width as u32, l.height as u32).is_empty() => Some(l),
                _ if codec == CODEC_FILE => mfsk::file_layout(&sess.desc, obj0),
                _ => None,
            };
            if let Some(l) = sess.layout {
                out.emit(Event::Layout(l));
                for e in std::mem::take(&mut sess.held) {
                    out.emit(e);
                }
            }
        }
        if sess.layout.is_some() {
            for e in evs {
                out.emit(e);
            }
        } else if out.listening {
            sess.held.extend(evs);
        }
        let complete = match sess.layout {
            Some(l) => sess.st.lock().all_complete(n_objects(&l)),
            None => false,
        };
        if complete || h.last {
            self.finish(out);
        }
    }

    fn start(&mut self, s: &Sync, sf: u32, round: u8, image_id: u16, out: &mut Out) {
        let (st, note) = out.memory.lock().state(image_id, out.listening);
        if let Some(note) = note {
            out.emit(Event::Memory { image_id, note });
        }
        let n_before = {
            let mut g = st.lock();
            g.current_params = Some(params(sf));
            g.n_before
        };
        self.session = Some(Session { image_id, sf, round, st, desc: Description::default(), layout: None, held: vec![],
                                      anchor: s.clone(), blocks: 0, n_before, end: s.start });
    }

    /// The open transmission's result and "done".
    fn finish(&mut self, out: &mut Out) {
        let sess = self.session.take().unwrap();
        let mut result: Option<ReceiveResult> = None;
        let mut reason = String::new();
        {
            let mut s = sess.st.lock();
            match sess.layout {
                Some(l) if !s.objects.is_empty() => {
                    let main = s.main_params.clone().unwrap_or_else(|| params(sess.sf));
                    let mut r = make_result(&mut s, &l, sess.image_id, sess.blocks, sess.blocks, &sess.anchor, &main);
                    r.earlier_packets = sess.n_before;
                    result = Some(r);
                }
                // its packets stay in the memory: a repeat completes it
                None if !s.objects.is_empty() => reason = "the picture's description was not heard".into(),
                _ => {}
            }
            if result.is_none() && reason.is_empty() {
                reason = match s.unknown_codec {
                    Some(c) => crate::packet::unknown_codec_text(c),
                    None => "no valid packet".into(),
                };
            }
        }
        if result.as_ref().is_some_and(|r| r.ok()) {
            self.done_image = Some(sess.image_id);
            self.tail = Some((sess.image_id, sess.sf, sess.end));
            out.memory.lock().forget(sess.image_id);
        } else {
            self.tail = None;
        }
        out.done(Done { result, reason, batch: false, post: PostStats::default() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::header::Layout;
    use crate::packet::CODEC_WEBP;
    use crate::picture::LAYOUT_FILE;
    use crate::stream::StreamReceiver;
    use crate::tx::{TxParams, MORE_FRACTION};
    use crate::tx_stream::TxStream;

    fn signal(objects: &[&[u8]], l: &Layout, codec: u8, modem: &str) -> Vec<f64> {
        signal_with(objects, l, codec, modem, None)
    }

    fn signal_with(objects: &[&[u8]], l: &Layout, codec: u8, modem: &str, repair: Option<f64>) -> Vec<f64> {
        let p = TxParams::new(modem, None, None, repair).unwrap();
        TxStream::new(objects, l, codec, &p, 0, MORE_FRACTION).unwrap().collect().unwrap().0
    }

    fn receive(x: &[f64]) -> (Vec<StreamEvent>, Vec<Done>) {
        let mut rx = StreamReceiver::new(true, false, None);
        for piece in x.chunks(4800) {
            rx.feed(piece);
        }
        rx.flush();
        let ev = rx.take_events();
        let done = ev.iter().filter_map(|e| match e { StreamEvent::Done(d) => Some(d.clone()), _ => None }).collect();
        (ev, done)
    }

    /// A short text on fsk16: one packet, sent in ONE block (tx::one_codeword, DESIGN E62),
    /// the file's layout from object 0 alone; received whole.
    #[test]
    fn a_short_text_in_one_block() {
        let text = crate::filedata::wrap("Привіт, світ".as_bytes(), "message.txt", true, false, false);
        let l = Layout { mode: LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        let x = signal(&[&text], &l, CODEC_FILE, "fsk16");
        let p = TxParams::new("fsk16", None, None, None).unwrap();
        // 0.6 s of silence + 1 block of 4.304 s
        assert_eq!(x.len(), (0.6 * 48000.0) as usize + p.block_samples());
        let (_, done) = receive(&x);
        assert_eq!(done.len(), 1, "{done:?}");
        let r = done[0].result.as_ref().unwrap();
        assert!(r.ok());
        assert_eq!(r.objects[&0].as_deref(), Some(text.as_slice()));
    }

    /// The same short text with a repair fraction the user chose (10 %): 2 blocks, "done"
    /// after the first, the second (repair) block skipped without a word (RX-37).
    #[test]
    fn a_short_text_with_its_repair_block() {
        let text = crate::filedata::wrap("Привіт, світ".as_bytes(), "message.txt", true, false, false);
        let l = Layout { mode: LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        let x = signal_with(&[&text], &l, CODEC_FILE, "fsk16", Some(0.1));
        let p = TxParams::new("fsk16", None, None, None).unwrap();
        // 0.6 s of silence + 2 blocks of 4.304 s
        assert_eq!(x.len(), (0.6 * 48000.0) as usize + 2 * p.block_samples());
        let (ev, done) = receive(&x);
        assert_eq!(done.len(), 1, "{done:?}");
        let r = done[0].result.as_ref().unwrap();
        assert!(r.ok());
        assert_eq!(r.objects[&0].as_deref(), Some(text.as_slice()));
        assert_eq!(r.modem, "fsk16");
        // the layout came before the object
        let li = ev.iter().position(|e| matches!(e, StreamEvent::Rx(Event::Layout(_)))).unwrap();
        let oi = ev.iter().position(|e| matches!(e, StreamEvent::Rx(Event::Object { .. }))).unwrap();
        assert!(li < oi);
        // its second block (the repair one) after "done": skipped without a word (RX-37;
        // before, a Repeat the apps showed as "Already received" over the success)
        assert!(!ev.iter().any(|e| matches!(e, StreamEvent::Rx(Event::Repeat { .. }))), "a repeat in its own tail");
        assert_eq!(ev.iter().filter(|e| matches!(e, StreamEvent::Rx(Event::Preamble { .. }))).count(), 1);
    }

    /// The same text sent again after a gap of END_BLOCKS block lengths: no new "done",
    /// its blocks say Repeat (the apps: "Already received"), as the other modems do.
    #[test]
    fn the_same_text_again_after_a_gap_is_a_repeat() {
        let text = crate::filedata::wrap(b"CQ CQ", "message.txt", true, false, false);
        let l = Layout { mode: LAYOUT_FILE, width: 1, height: 0, cols: 1, rows: 1 };
        let one = signal(&[&text], &l, CODEC_FILE, "fsk16");
        let gap = vec![0.0; (END_BLOCKS as usize + 1) * mfsk::block_samples(4, mfsk::Block::Long)];
        let x: Vec<f64> = one.iter().chain(&gap).chain(&one).copied().collect();
        let (ev, done) = receive(&x);
        assert_eq!(done.len(), 1, "{done:?}");
        assert!(done[0].result.as_ref().unwrap().ok());
        let repeats = ev.iter().filter(|e| matches!(e, StreamEvent::Rx(Event::Repeat { .. }))).count();
        // one block a sending since tx::one_codeword (DESIGN E62; two before)
        assert_eq!(repeats, 1, "the second sending's one block");
    }

    /// A receiver that begins in the middle (50 ms before block 3 of a 2-tile picture):
    /// the description is collected from the blocks heard (parts 3, 0, 1, 2), the objects'
    /// events wait for it, the picture is complete (fountain repair, 1.0).
    #[test]
    fn begun_in_the_middle() {
        let a: Vec<u8> = (0..700).map(|i| (i * 7 % 251) as u8).collect();
        let b: Vec<u8> = (0..500).map(|i| (i * 13 % 241) as u8).collect();
        // (a picture in 2 tiles: the payloads are not WebP, the receiver only collects them)
        let l = Layout { mode: 1, width: 64, height: 32, cols: 2, rows: 1 };
        let p = TxParams::new("fsk16", None, None, Some(1.0)).unwrap();
        let (x, tl) = TxStream::new(&[&a, &b], &l, CODEC_WEBP, &p, 0, MORE_FRACTION).unwrap().collect().unwrap();
        assert!(tl.len() >= 10);
        let cut = tl[3].start - 2400;
        assert!(cut > tl[2].start);
        let (ev, done) = receive(&x[cut..]);
        let r = done[0].result.as_ref().unwrap();
        assert!(r.ok(), "{:?}", done[0].reason);
        assert_eq!(r.objects[&0].as_deref(), Some(a.as_slice()));
        assert_eq!(r.objects[&1].as_deref(), Some(b.as_slice()));
        let li = ev.iter().position(|e| matches!(e, StreamEvent::Rx(Event::Layout(_)))).unwrap();
        let first_packet = ev.iter().position(|e| matches!(e, StreamEvent::Rx(Event::Packet { .. }))).unwrap();
        assert!(li < first_packet, "held until the layout");
        // the layout needs parts 0..2: blocks 3, 4, 5, 6 heard (3 = total, 4 = mode, 5, 6)
        let blocks_before = ev[..li].iter().filter(|e| matches!(e, StreamEvent::Rx(Event::Preamble { .. }))).count();
        assert_eq!(blocks_before, 4);
    }
}
