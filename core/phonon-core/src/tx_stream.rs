//! The transmitter's signal in pieces (tx::transmit_objects, streamed): the same samples,
//! built while they play, so a long transmission (a big picture on a slow modem: hours of
//! audio, gigabytes as one array) needs only a few seconds of audio in memory.
//!
//! The plan (which packet goes in which block, the timeline) is made up front: it needs
//! no coding, so Send waits only for it (stability plan E2a; it used to code every packet
//! first: 1.6 s for 8 MB on a PC, and again on every Send). A block is coded (fountain
//! symbol, packet, FEC, interleaving) when the signal reaches it. The audio is made piece
//! by piece: lead-in, then per segment its preamble + header and its blocks (OFDM one
//! block at a time, FSK a segment at a time), the postamble, the tail. The steps that span
//! the whole signal are done in a streaming way with the same arithmetic:
//!   FM pre-emphasis compensation: the first-order filter carries its state; its peak
//!     rescaling needs the whole signal's peaks before and after the filter: a first
//!     pass computes them without keeping the audio (twice the work, no memory);
//!   ultra: the mixer repeats every 48 samples; the 261-tap high-pass needs 130 samples
//!     ahead and behind (a small window);
//!   the pilots: a cosine of the global sample index, faded in and out at the two ends.
//! `TxStream::collect` is therefore exactly tx::transmit_objects (which is built on it).

use std::collections::VecDeque;
use std::f64::consts::PI;

use crate::header::{self, Header, Kind, Layout};
use crate::link::Way;
use crate::receiver::is_ultra;
use crate::segment::RxModem;
use crate::signals;
use crate::tables;
use crate::tx::{self, BlockOnAir, TxError, TxParams, AMPLITUDE, GAP_S, TAIL_SILENCE_S};

const SR: f64 = 48000.0;

/// One piece of the signal before the whole-signal steps.
enum Piece {
    Zeros(usize),
    LeadIn(usize),
    /// the M-FSK end sound (tx::end_sound)
    EndSound,
    /// preamble, gap, header, gap
    Sync(Header, Kind),
    /// blocks [first, first + n) of part `part`
    Blocks { part: usize, first: usize, n: usize },
    /// an M-FSK part's blocks [first, first + n), back to back, one at a time (no
    /// preamble or header: each block has its own sync and header C, mfsk.rs)
    Mfsk { part: usize, first: usize, n: usize },
    /// one M-FSK short block with this record (a frame of the two-way link)
    Record([u8; crate::mfsk::RECORD_BYTES], u32, crate::mfsk::Block),
}

/// One part of the transmission: its modem, samples per block (OFDM), and plan.
struct Part {
    /// None: an M-FSK part (plan.params.mfsk_sf())
    modem: Option<RxModem>,
    /// an M-FSK part sent as short blocks: their one record (tx::short_record)
    short: Option<[u8; crate::mfsk::RECORD_BYTES]>,
    block_samples: usize,
    plan: tx::PartPlan,
}

/// The signal of one transmission, read in pieces with [`TxStream::read`].
pub struct TxStream {
    pieces: Vec<Piece>,
    parts: Vec<Part>,
    codec: u8,
    image_id: u16,
    lengths: Vec<usize>, // samples of each piece
    total: usize,
    timeline: Vec<BlockOnAir>,
    fm_scale: Option<f64>, // Some: FM compensation on, with this peak rescaling
    ultra: bool,
    /// ultra: the mixer's 48 values (it repeats every 48 samples; E2b: a cos() per filter
    /// tap made ultra 13x real time on a PC); the same expression, so the same numbers
    ultra_mix: [f64; 48],
    pilot_hz: Option<f64>,
    pilot_amplitude: f64,
    /// M-FSK: the description its blocks carry 2 bytes at a time, and the round (mfsk.rs)
    mfsk_desc: [u8; 8],
    round: usize,
    // reading state
    next_piece: usize,
    next_unit: usize, // within a Blocks piece of an OFDM modem: the next block
    stage: VecDeque<f64>, // after FM, before the ultra filter / pilot: samples [stage_base ..)
    stage_base: usize,
    produced: usize, // output samples handed out so far
    fm_state: (f64, f64),
}

impl TxStream {
    /// The same arguments as tx::transmit_objects.
    pub fn new(objects: &[&[u8]], l: &Layout, codec: u8, p: &TxParams, more: usize, more_fraction: f64)
               -> Result<TxStream, TxError> {
        Self::new_with_fm_scale(objects, l, codec, p, more, more_fraction, None)
    }

    /// As [`TxStream::new`], with the FM compensation's rescaling already known
    /// ([`TxStream::fm_scale`] of a stream of the same signal): no pass over the whole
    /// signal (E2c: the apps make it at Build and used to make it again at every Send;
    /// a 4 h narrow-bpsk signal: 16 s on a PC). None: computed when FM is on.
    pub fn new_with_fm_scale(objects: &[&[u8]], l: &Layout, codec: u8, p: &TxParams, more: usize, more_fraction: f64,
                             fm_scale: Option<f64>) -> Result<TxStream, TxError> {
        let part_list = if more == 0 { tx::parts(objects, l, p) } else { tx::more_part(objects, l, p, more, more_fraction)? };
        Self::of_parts(objects, l, codec, p, part_list, more, fm_scale)
    }

    /// A burst of the two-way link: `n` packets of a content of one object, those of `again`, then from `first` on (tx::burst_part); `round`: the
    /// how-manieth burst (two one after another must differ in it: the receiver takes one round for one transmission).
    pub fn burst(objects: &[&[u8]], l: &Layout, codec: u8, p: &TxParams, again: &[usize], first: usize, n: usize, round: usize) -> Result<TxStream, TxError> {
        Self::of_parts(objects, l, codec, p, tx::burst_part(objects, p, again, first, n)?, round, None)
    }

    /// A frame of the two-way link: `record` in one short block of the M-FSK modem of `sf` bits, with the lead-in tone and
    /// the FM compensation of `p`.
    pub fn frame(record: [u8; crate::mfsk::RECORD_BYTES], way: Way, p: &TxParams) -> Result<TxStream, TxError> {
        Self::frames(&[record], way, p)
    }

    /// The link's receipt "all of it is here" ([`crate::link::Frame::receipt`]) in its short block.
    pub fn receipt(receipt: [u8; 6], way: Way, four: bool, p: &TxParams) -> Result<TxStream, TxError> {
        Self::blocks(&[crate::mfsk::receipt_message(receipt)], way.receipt_block(is_ultra(&p.modem), four), p)
    }

    /// Several of them one after another (a short text).
    pub fn frames(records: &[[u8; crate::mfsk::RECORD_BYTES]], way: Way, p: &TxParams) -> Result<TxStream, TxError> {
        Self::blocks(records, way.block(is_ultra(&p.modem)), p)
    }

    fn blocks(records: &[[u8; crate::mfsk::RECORD_BYTES]], (sf, block): (u32, crate::mfsk::Block), p: &TxParams) -> Result<TxStream, TxError> {
        let mut pieces = Self::lead(p)?;
        pieces.extend(records.iter().map(|r| Piece::Record(*r, sf, block)));
        pieces.push(Piece::Zeros((TAIL_SILENCE_S * SR) as usize));
        let mut s = Self::empty();
        s.lengths = pieces.iter().map(|q| match q {
            Piece::Record(_, sf, block) => crate::mfsk::block_samples(*sf, *block),
            q => s.piece_len_simple(q, 0),
        }).collect();
        s.total = s.lengths.iter().sum();
        s.pieces = pieces;
        s.ultra = is_ultra(&p.modem);
        if s.ultra && crate::slow::mode(sf).is_some() {
            (s.pilot_hz, s.pilot_amplitude) = (Some(signals::ULTRA_PILOT_HZ), crate::slow::TONE);
        }
        if p.fm_emphasis_comp { s.fm_scale = Some(s.fm_peak_scale()?); }
        Ok(s)
    }

    fn empty() -> TxStream {
        TxStream {
            pieces: Vec::new(), parts: Vec::new(), codec: 0, image_id: 0, lengths: Vec::new(), total: 0, timeline: Vec::new(),
            fm_scale: None, ultra: false, ultra_mix: ultra_mix(), pilot_hz: None, pilot_amplitude: signals::PILOT_AMPLITUDE,
            mfsk_desc: [0; 8], round: 0, next_piece: 0, next_unit: 0, stage: VecDeque::new(), stage_base: 0,
            produced: 0, fm_state: (0.0, 0.0),
        }
    }

    /// The silence and the tone (for a radio's VOX) before a transmission.
    fn lead(p: &TxParams) -> Result<Vec<Piece>, TxError> {
        let mut pieces = vec![Piece::Zeros(p.silence_samples().0)];
        if p.lead_in_s != 0.0 {
            if is_ultra(&p.modem) {
                return Err(TxError::NotForUltra("a lead-in tone is for a radio's VOX, not for the ultra modems"));
            }
            pieces.push(Piece::LeadIn(p.lead_in_samples()));
            pieces.push(Piece::Zeros((GAP_S * SR) as usize));
        }
        Ok(pieces)
    }

    fn of_parts(objects: &[&[u8]], l: &Layout, codec: u8, p: &TxParams, part_list: Vec<tx::TxPart>, more: usize,
                fm_scale: Option<f64>) -> Result<TxStream, TxError> {
        let image_id = crate::packet::make_image_id(objects);
        let gap = (GAP_S * SR) as usize;
        let ultra = is_ultra(&p.modem);
        let mut pieces = Self::lead(p)?;
        if p.fm_emphasis_comp && ultra {
            return Err(TxError::NotForUltra("FM pre-emphasis compensation is for a radio, not for the ultra modems"));
        }
        let seq = tx::send_order(l);
        let mut plans = Vec::new();
        for part in &part_list {
            let rank: Vec<usize> = part.objs.iter().map(|o| seq.iter().position(|s| s == o).unwrap_or(0)).collect();
            plans.push(tx::PartPlan::new(objects, part, &rank)?);
        }
        let total_blocks: usize = plans.iter().map(|b| b.n_blocks()).sum();
        // (from here on the header's `as u8` / `as u16` cut nothing)
        tx::check_limits(l, &part_list, total_blocks)?;
        // (an M-FSK transmission has no header: its packets say it all)
        let carried = if part_list.iter().all(|p| p.params.mfsk_sf().is_some()) { Default::default() } else {
            crate::header::Carried::of(l, codec, objects).map_err(TxError::Layout)?
        };
        let mut s = TxStream { codec, image_id, ultra, mfsk_desc: crate::mfsk::description(l, total_blocks as u16), round: more, ..Self::empty() };
        // sync lengths per kind (preamble + gaps + header; the header's length is fixed per kind)
        let mut sync_len = std::collections::HashMap::new();
        let mut at: usize = pieces.iter().map(|q| s.piece_len_simple(q, gap)).sum();
        let (mut segment, mut block_index) = (0usize, 0usize);
        let mut last_h: Option<Header> = None;
        for (pi, plan) in plans.into_iter().enumerate() {
            let pp = &plan.params;
            if pp.mfsk_sf().is_some() {
                // M-FSK (experimental): one codeword a block, numbered within the round; a
                // short text: short blocks, each its record (PROTOCOL 19.5)
                let short = tx::short_record(objects, l, pp);
                let (bs, n) = (tx::mfsk_block_samples(objects, l, pp), plan.n_blocks());
                for b in 0..n {
                    let pk = plan.packets(b);
                    let ks = vec![(pk[0].0, crate::packet::n_source(objects[pk[0].0].len(), pp.symbol_size()))];
                    s.timeline.push(BlockOnAir { start: at + b * bs, end: at + (b + 1) * bs, block: block_index + b,
                                                 segment, modem: pp.modem.clone(), packets: pk, n_source: ks });
                }
                pieces.push(Piece::Mfsk { part: pi, first: 0, n });
                at += n * bs;
                block_index += n;
                s.parts.push(Part { modem: None, short, block_samples: bs, plan });
                continue;
            }
            let m = pp.modem_obj();
            let per_seg = pp.blocks_per_segment();
            let bs = pp.block_samples();
            let n_blocks = plan.n_blocks();
            let k_of = |o: usize| crate::packet::n_source(objects[o].len(), pp.symbol_size());
            for first in (0..n_blocks).step_by(per_seg) {
                let n = per_seg.min(n_blocks - first);
                let h = Header {
                    modem: pp.modem.clone(), fec: pp.fec.clone(),
                    depth: pp.depth as u8, n_blocks: n as u8, first_block: (block_index + first) as u16,
                    image_id, layout: *l, total_blocks: total_blocks as u16, postamble: false,
                    round: crate::header::round_of(more), rv: pp.rv, carried, link: pp.link,
                };
                let kind = pp.header_kind();
                let sl = sync_piece_len(&mut sync_len, &h, kind, gap)?;
                at += sl;
                for j in 0..n {
                    let b = first + j;
                    let pk = plan.packets(b);
                    let mut ks: Vec<(usize, usize)> = Vec::new();
                    for &(o, _) in &pk {
                        if !ks.iter().any(|x| x.0 == o) {
                            ks.push((o, k_of(o)));
                        }
                    }
                    s.timeline.push(BlockOnAir { start: at + j * bs, end: at + (j + 1) * bs, block: block_index + b,
                                                 segment, modem: pp.modem.clone(), packets: pk, n_source: ks });
                }
                pieces.push(Piece::Sync(h.clone(), kind));
                pieces.push(Piece::Blocks { part: pi, first, n });
                at += blocks_len(&m, pp, n);
                last_h = Some(h);
                segment += 1;
            }
            block_index += n_blocks;
            s.parts.push(Part { modem: Some(m), short: None, block_samples: bs, plan });
        }
        let lp = &part_list.last().unwrap().params;
        let postamble = if lp.mfsk_sf().is_some() { None } else { lp.postamble_kind() };
        if let (Some(kind), Some(h)) = (postamble, last_h) {
            pieces.push(Piece::Sync(Header { postamble: true, ..h }, kind));
        }
        if lp.end_sound_samples() > 0 {
            pieces.push(Piece::Zeros((tx::END_SOUND_GAP_S * SR) as usize));
            pieces.push(Piece::EndSound);
        }
        pieces.push(Piece::Zeros(p.silence_samples().1));
        s.pieces = pieces;
        s.lengths = Vec::with_capacity(s.pieces.len());
        for i in 0..s.pieces.len() {
            let len = match &s.pieces[i] {
                Piece::Sync(h, k) => sync_piece_len(&mut sync_len, h, *k, gap)?,
                Piece::Blocks { part, n, .. } => {
                    let q = &s.parts[*part];
                    blocks_len(q.modem.as_ref().expect("not M-FSK"), &q.plan.params, *n)
                }
                Piece::Mfsk { part, n, .. } => n * s.parts[*part].block_samples,
                q => s.piece_len_simple(q, gap),
            };
            s.lengths.push(len);
        }
        s.total = s.lengths.iter().sum();
        if p.fm_emphasis_comp {
            s.fm_scale = Some(match fm_scale {
                Some(k) => k,
                None => s.fm_peak_scale()?,
            });
        }
        // the Doppler pilot (PROTOCOL 14): air's in the notch, every ultra OFDM
        // modem's at 17.2 kHz; none for M-FSK, audible or ultrasonic (TX-24, PROTOCOL 19.6:
        // E66 measured no gain from it, and it costs ~0.7 dB of peak)
        if p.mfsk_sf().is_none() {
            s.pilot_hz = if !crate::rx_status::has_pilot(&p.modem) { None } else if ultra { Some(signals::ULTRA_PILOT_HZ) } else { notch_hz(&p.modem_obj()) };
        } else if ultra && crate::slow::is_slow(&p.modem) {
            // (EXPERIMENT: coherent, so it needs one)
            s.pilot_hz = Some(signals::ULTRA_PILOT_HZ);
            s.pilot_amplitude = crate::slow::TONE;
        }
        Ok(s)
    }

    fn piece_len_simple(&self, q: &Piece, _gap: usize) -> usize {
        match q {
            Piece::Zeros(n) | Piece::LeadIn(n) => *n,
            Piece::EndSound => tx::end_sound().len(),
            _ => 0,
        }
    }

    /// The FM compensation's rescaling (None: FM compensation off), for
    /// [`TxStream::new_with_fm_scale`].
    pub fn fm_scale(&self) -> Option<f64> {
        self.fm_scale
    }

    /// Samples of the whole signal.
    pub fn total_samples(&self) -> usize {
        self.total
    }

    /// One entry per block (where it is on air, its packets), as transmit_objects.
    pub fn timeline(&self) -> &[BlockOnAir] {
        &self.timeline
    }

    /// The bytes of block `block` (numbered over the whole transmission, as
    /// BlockOnAir.block and the receiver's raw_blocks) as they go into the modem: coded
    /// and interleaved. For measurements (sweep.py: the raw BER compares these with what
    /// the receiver demodulated); None past the last block. Coded again on every call,
    /// as the signal codes a block only when it reaches it.
    pub fn block_bytes(&self, block: usize) -> Option<Vec<u8>> {
        let mut first = 0;
        for q in &self.parts {
            let n = q.plan.n_blocks();
            if block < first + n {
                if q.modem.is_none() {
                    return Some(match q.short {
                        Some(r) => r.to_vec(),
                        None => self.mfsk_message(q, block - first),
                    });
                }
                return Some(q.plan.block(block - first, self.codec, self.image_id));
            }
            first += n;
        }
        None
    }

    /// An M-FSK part's block b: its 127 message bytes (header C + packet).
    fn mfsk_message(&self, q: &Part, b: usize) -> Vec<u8> {
        let n = q.plan.n_blocks();
        let k = 2 * (b % crate::mfsk::N_PARTS);
        let h = crate::mfsk::BlockHeader { block_no: b as u16, last: b + 1 == n,
                                           round: (self.round % crate::mfsk::ROUND_MOD) as u8,
                                           part: [self.mfsk_desc[k], self.mfsk_desc[k + 1]] };
        q.plan.mfsk_message(b, self.codec, self.image_id, &h)
    }

    /// Samples handed out so far.
    pub fn position(&self) -> usize {
        self.produced
    }

    /// The raw samples (before the whole-signal steps) of piece i from its unit j on: an
    /// OFDM piece of blocks comes one block at a time (j = the block within the piece),
    /// coded here; every other piece whole. true: the piece is done.
    fn unit(&self, i: usize, j: usize) -> Result<(Vec<f64>, bool), TxError> {
        let gap = (GAP_S * SR) as usize;
        if let Piece::Record(r, sf, block) = &self.pieces[i] {
            return Ok((crate::mfsk::modulate_block(r, *sf, *block).expect("a record's length"), true));
        }
        if let Piece::Mfsk { part, first, n } = &self.pieces[i] {
            let q = &self.parts[*part];
            let sf = q.plan.params.mfsk_sf().expect("an M-FSK part");
            let x = match q.short {
                Some(r) => crate::mfsk::modulate_block(&r, sf, crate::mfsk::record_block_of(&q.plan.params.modem).expect("a modem of records")),
                None => crate::mfsk::modulate_block(&self.mfsk_message(q, first + j), sf, q.plan.params.mfsk_block()),
            }.expect("the block's message length");
            debug_assert_eq!(x.len(), q.block_samples);
            return Ok((x, j + 1 == *n));
        }
        if let Piece::Blocks { part, first, n } = &self.pieces[i] {
            let q = &self.parts[*part];
            return Ok(match q.modem.as_ref().expect("not M-FSK") {
                RxModem::Ofdm(o) => {
                    let x = o.modulate_block(&q.plan.block(first + j, self.codec, self.image_id));
                    debug_assert_eq!(x.len(), q.block_samples);
                    (x, j + 1 == *n)
                }
                RxModem::Fsk(_) => {
                    let blocks: Vec<Vec<u8>> = (*first..first + n).map(|b| q.plan.block(b, self.codec, self.image_id)).collect();
                    (tx::modulate_blocks(q.modem.as_ref().unwrap(), &blocks), true)
                }
            });
        }
        Ok((match &self.pieces[i] {
            Piece::Zeros(n) => vec![0.0; *n],
            Piece::LeadIn(n) => tx::lead_in_tone(*n),
            Piece::EndSound => tx::end_sound(),
            Piece::Sync(h, kind) => {
                if *kind == Kind::Short {
                    let mut v = signals::start_mark();
                    v.extend(header::modulate(h, *kind).map_err(TxError::Header)?);
                    return Ok((v, true));
                }
                let mut v = signals::preamble(*kind != Kind::Robust);
                v.extend(vec![0.0; gap]);
                v.extend(header::modulate(h, *kind).map_err(TxError::Header)?);
                v.extend(vec![0.0; gap]);
                v
            }
            Piece::Blocks { .. } | Piece::Mfsk { .. } | Piece::Record(..) => unreachable!("above"),
        }, true))
    }

    /// The FM compensation's rescaling: peak before / peak after the filter, over the whole
    /// signal (a pass that keeps nothing).
    fn fm_peak_scale(&self) -> Result<f64, TxError> {
        let (num, den) = tx::fm_compensation_filter();
        let (mut xp, mut yp) = (0.0, 0.0);
        let (mut before, mut after) = (0.0f64, 0.0f64);
        let (mut i, mut j) = (0, 0);
        while i < self.pieces.len() {
            let (raw, done) = self.unit(i, j)?;
            (i, j) = if done { (i + 1, 0) } else { (i, j + 1) };
            for x in raw {
                let y = (num[0] * x + num[1] * xp - den[1] * yp) / den[0];
                xp = x;
                yp = y;
                before = before.max(x.abs());
                after = after.max(y.abs());
            }
        }
        Ok(if after > 0.0 { before / after } else { 1.0 })
    }

    /// Move the next piece into the stage (after the FM filter, if on). false at the end.
    fn stage_next(&mut self) -> Result<bool, TxError> {
        if self.next_piece >= self.pieces.len() {
            return Ok(false);
        }
        let (raw, done) = self.unit(self.next_piece, self.next_unit)?;
        if done {
            self.next_piece += 1;
            self.next_unit = 0;
        } else {
            self.next_unit += 1;
        }
        if let Some(scale) = self.fm_scale {
            let (num, den) = tx::fm_compensation_filter();
            let (mut xp, mut yp) = self.fm_state;
            for x in raw {
                let y = (num[0] * x + num[1] * xp - den[1] * yp) / den[0];
                xp = x;
                yp = y;
                self.stage.push_back(y * scale);
            }
            self.fm_state = (xp, yp);
        } else {
            self.stage.extend(raw);
        }
        Ok(true)
    }

    fn pilot_at(&self, i: usize, hz: f64) -> f64 {
        let n = self.total;
        let mut v = self.pilot_amplitude * (2.0 * PI * hz * i as f64 / SR).cos();
        let r = (n / 2).min((0.02 * SR) as usize);
        if i < r {
            v *= 0.5 - 0.5 * (PI * i as f64 / r.max(1) as f64).cos();
        } else if i >= n - r {
            let k = n - 1 - i;
            v *= 0.5 - 0.5 * (PI * k as f64 / r.max(1) as f64).cos();
        }
        v
    }

    /// Up to `max` samples of the signal (amplitude as transmit_objects: AMPLITUDE scale,
    /// pilots added); empty at the end.
    pub fn read(&mut self, max: usize) -> Result<Vec<f64>, TxError> {
        let end = (self.produced + max).min(self.total);
        let h = &tables::ULTRA_HP;
        let d = (h.len() - 1) / 2;
        // the stage must reach `end` (+ d ahead for the ultra filter)
        let need = if self.ultra { (end + d).min(self.total) } else { end };
        while self.stage_base + self.stage.len() < need && self.stage_next()? {}
        let mut out = Vec::with_capacity(end - self.produced);
        let n = self.total as i64;
        self.stage.make_contiguous(); // one slice for the filter's inner loop (E2b)
        let stage = self.stage.as_slices().0;
        for o in self.produced..end {
            let v = if self.ultra {
                // ultra_shift_up: mixer, then the full convolution's samples d .. d + n
                // (the same products summed in the same order: i ascending)
                let c = o as i64 + d as i64;
                let lo = (c - (h.len() as i64 - 1)).max(0) as usize;
                let hi = c.min(n - 1) as usize;
                let c = c as usize;
                let (mut acc, mut k) = (0.0, lo % 48);
                for (x, t) in stage[lo - self.stage_base..=hi - self.stage_base].iter().zip(h[c - hi..=c - lo].iter().rev()) {
                    acc += x * self.ultra_mix[k] * t;
                    k = if k == 47 { 0 } else { k + 1 };
                }
                acc + self.pilot_hz.map_or(0.0, |hz| self.pilot_at(o, hz))
            } else {
                let x = stage[o - self.stage_base];
                match self.pilot_hz {
                    Some(hz) => x + self.pilot_at(o, hz),
                    None => x,
                }
            };
            out.push(v * AMPLITUDE);
        }
        self.produced = end;
        // keep only what the ultra filter still needs behind the next sample
        let keep_from = if self.ultra { end.saturating_sub(h.len()) } else { end };
        while self.stage_base < keep_from && !self.stage.is_empty() {
            self.stage.pop_front();
            self.stage_base += 1;
        }
        Ok(out)
    }

    /// The whole signal (transmit_objects).
    pub fn collect(mut self) -> Result<(Vec<f64>, Vec<BlockOnAir>), TxError> {
        let mut out = Vec::with_capacity(self.total);
        loop {
            let chunk = self.read(1 << 16)?;
            if chunk.is_empty() {
                break;
            }
            out.extend(chunk);
        }
        Ok((out, self.timeline))
    }
}

fn sync_piece_len(cache: &mut std::collections::HashMap<(bool, u8), usize>, h: &Header, kind: Kind, gap: usize)
                  -> Result<usize, TxError> {
    let key = (kind != Kind::Robust, kind as u8);
    if let Some(&n) = cache.get(&key) {
        return Ok(n);
    }
    let start = if kind == Kind::Short { signals::start_mark().len() } else { signals::preamble(kind != Kind::Robust).len() + 2 * gap };
    let n = start
        + header::modulate(h, kind).map_err(TxError::Header)?.len();
    cache.insert(key, n);
    Ok(n)
}

/// The ultra mixer over one period (ultra_shift_up's cosine at sample i % 48).
fn ultra_mix() -> [f64; 48] {
    std::array::from_fn(|k| 2.0 * (2.0 * PI * signals::ULTRA_SHIFT_HZ * k as f64 / SR).cos())
}

/// Samples of n blocks (each block_bytes long: depth codewords), without coding them.
fn blocks_len(m: &RxModem, p: &TxParams, n: usize) -> usize {
    match m {
        RxModem::Ofdm(_) => n * p.block_samples(),
        RxModem::Fsk(f) => n * p.block_bytes() * 4 * f.samples_per_symbol(),
    }
}

/// The middle of the notch, the audible Doppler pilot's place, of a modem whose band holds it.
pub(crate) fn notch_hz(modem: &RxModem) -> Option<f64> {
    let RxModem::Ofdm(m) = modem else { return None };
    let (n0, n1) = m.profile.notch_hz?;
    let c = (n0 + n1) / 2.0;
    (m.profile.band_hz.0 < c && c < m.profile.band_hz.1).then_some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read in small odd pieces == the whole signal, bit for bit (the ultra filter's window
    /// and the FM state across piece boundaries, the pilot's fades at both ends).
    #[test]
    fn pieces_equal_whole() {
        let data: Vec<u8> = (0..3000u32).map(|i| (i * 7 % 251) as u8).collect();
        let raw = Layout { mode: 0, width: 0, height: 0, cols: 1, rows: 1 };
        for (modem, lead, fm) in [("air-16qam", 0.0, false), ("ultra-qpsk", 0.0, false), ("narrow-bpsk", 1.5, true),
                                  ("fsk4", 0.0, false)] {
            let mut p = TxParams::new(modem, None, None, None).unwrap();
            p.lead_in_s = lead;
            p.fm_emphasis_comp = fm;
            let (whole, _) = TxStream::new(&[&data], &raw, crate::packet::CODEC_WEBP, &p, 0, tx::MORE_FRACTION).unwrap().collect().unwrap();
            let mut s = TxStream::new(&[&data], &raw, crate::packet::CODEC_WEBP, &p, 0, tx::MORE_FRACTION).unwrap();
            assert_eq!(s.total_samples(), whole.len(), "{modem}");
            let mut got = Vec::new();
            for step in [1usize, 997, 31, 48000, 7].iter().cycle() {
                let c = s.read(*step).unwrap();
                if c.is_empty() {
                    break;
                }
                got.extend(c);
            }
            assert!(got.len() == whole.len() && got.iter().zip(&whole).all(|(a, b)| a.to_bits() == b.to_bits()), "{modem}");
        }
    }

    /// TxParams.papr_db (live A/B only): its default value gives the default audio bit for
    /// bit; another target changes the data blocks only, never what comes before the first
    /// block (preamble, header), nor the length.
    #[test]
    fn papr_override_changes_only_the_data() {
        let data: Vec<u8> = (0..3000u32).map(|i| (i * 7 % 251) as u8).collect();
        let raw = Layout { mode: 0, width: 0, height: 0, cols: 1, rows: 1 };
        let run = |p: &TxParams| TxStream::new(&[&data], &raw, crate::packet::CODEC_WEBP, p, 0, tx::MORE_FRACTION).unwrap().collect().unwrap();
        let same = |a: &[f64], b: &[f64]| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits());
        let base = TxParams::new("narrow-16qam", None, None, None).unwrap();
        let (x0, tl) = run(&base);
        let mut p = base.clone();
        p.papr_db = crate::ofdm::default_papr_db("narrow", "16qam");
        assert!(same(&run(&p).0, &x0), "the default target given explicitly");
        p.papr_db = Some(7.0);
        let (x1, _) = run(&p);
        let first = tl[0].start;
        assert_eq!(x1.len(), x0.len());
        assert!(same(&x1[..first], &x0[..first]), "preamble and header unchanged");
        assert!(!same(&x1[first..tl[0].end], &x0[first..tl[0].end]), "the first block changed");
    }

    /// A stream made with the FM rescaling of an earlier one (E2c) == one that computes it.
    #[test]
    fn known_fm_scale_gives_the_same_signal() {
        let data: Vec<u8> = (0..3000u32).map(|i| (i * 7 % 251) as u8).collect();
        let raw = Layout { mode: 0, width: 0, height: 0, cols: 1, rows: 1 };
        let mut p = TxParams::new("narrow-bpsk", None, None, None).unwrap();
        p.fm_emphasis_comp = true;
        let first = TxStream::new(&[&data], &raw, crate::packet::CODEC_WEBP, &p, 0, tx::MORE_FRACTION).unwrap();
        let k = first.fm_scale().expect("FM on");
        let (a, _) = first.collect().unwrap();
        let (b, _) = TxStream::new_with_fm_scale(&[&data], &raw, crate::packet::CODEC_WEBP, &p, 0, tx::MORE_FRACTION, Some(k)).unwrap().collect().unwrap();
        assert!(a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));
        p.fm_emphasis_comp = false;
        assert_eq!(TxStream::new(&[&data], &raw, crate::packet::CODEC_WEBP, &p, 0, tx::MORE_FRACTION).unwrap().fm_scale(), None);
    }

    /// Audit a3-4 (PROTOCOL 5.1, 16.3): what the header's fields cannot hold is refused, by the signal
    /// and by the airtime alike: 65535 blocks go out and are numbered right, one more does not.
    #[test]
    fn what_no_header_holds_is_refused() {
        let file = |n: usize| Layout { mode: 3, width: n as u16, height: 0, cols: 1, rows: 1 };
        let both = |objs: &[&[u8]], l: &Layout, p: &TxParams| {
            let codec = if l.mode == 3 { crate::packet::CODEC_FILE } else { crate::packet::CODEC_WEBP };
            let (s, a) = (TxStream::new(objs, l, codec, p, 0, 0.3), tx::airtime_objects(objs, l, p, 0, 0.3));
            assert_eq!(s.as_ref().err(), a.as_ref().err(), "{} {l:?}", p.modem);
            s
        };
        for (modem, depth) in [("air-4096qam", 1), ("ultra-4096qam", 4), ("fsk16", 1)] {
            let p = TxParams::new(modem, None, Some(depth), Some(0.0)).unwrap();
            // 255 objects of 257 blocks: 65535; of a byte more each, that is a packet more: too many
            let size = 257 * depth * p.symbol_size();
            let one = vec![7u8; size + 1];
            let over = (255 * (257 * depth + 1)).div_ceil(depth);
            assert_eq!(both(&vec![&one[..]; 255], &file(255), &p).err(), Some(TxError::TooManyBlocks(over)), "{modem}");
            let s = both(&vec![&one[..size]; 255], &file(255), &p).unwrap();
            assert_eq!(s.timeline().len(), 65535, "{modem}");
            let last = s.pieces.iter().rev().find_map(|q| match q { Piece::Sync(h, _) if !h.postamble => Some(h), _ => None });
            if let Some(h) = last {
                assert_eq!((h.first_block as usize + h.n_blocks as usize, h.total_blocks), (65535, 65535), "{modem}");
            }
        }
        let data = [7u8; 300];
        for modem in ["air-16qam", "narrow-bpsk", "fsk16"] {
            let p = TxParams::new(modem, None, None, None).unwrap();
            let picture = |width, height| Layout { mode: 1, width, height, cols: 1, rows: 1 };
            for l in [picture(8193, 10), picture(8000, 8000), picture(0, 0), file(300), Layout { mode: 7, ..picture(64, 48) }] {
                assert!(matches!(both(&[&data], &l, &p).err(), Some(TxError::Layout(_))), "{modem} {l:?}");
            }
            assert!(both(&[&data], &picture(64, 48), &p).is_ok(), "{modem}");
        }
        let deep = |d| both(&[&data], &file(1), &TxParams::new("air-16qam", None, Some(d), None).unwrap()).err();
        assert_eq!((deep(64), deep(63), deep(256)), (None, Some(TxError::Depth(63)), Some(TxError::Depth(256))));
    }

    /// tx::airtime_objects (the plan only, no encoding: what the apps' modem list shows,
    /// stability plan C5a) == the streamed signal's length, for every digital modem and kind
    /// of content: one object, a file of several, a hybrid picture (robust preview part +
    /// the rest), tiles, a "send more" round, a lead-in tone, a custom band.
    #[test]
    fn airtime_from_the_plan_equals_the_signal() {
        let obj = |n: usize, s: usize| -> Vec<u8> { (0..n).map(|i| ((i * 31 + s * 7) % 251) as u8).collect() };
        let one = vec![obj(3000, 0)];
        // (cut evenly, as the header says it: Contents::obj_len)
        let file = vec![obj(3734, 1), obj(3734, 2), obj(3732, 3)];
        let hybrid = vec![obj(700, 4), obj(3950, 5), obj(3950, 6), obj(3950, 7), obj(3949, 8)];
        let tiles = vec![obj(2550, 9), obj(2550, 10), obj(2550, 11), obj(2550, 12)];
        let contents: [(&str, Vec<Vec<u8>>, Layout); 4] = [
            ("raw", one, Layout { mode: 0, width: 0, height: 0, cols: 1, rows: 1 }),
            ("file", file, Layout { mode: 3, width: 3, height: 0, cols: 1, rows: 1 }),
            ("hybrid", hybrid, Layout { mode: 2, width: 640, height: 480, cols: 2, rows: 2 }),
            ("tiles", tiles, Layout { mode: 1, width: 640, height: 480, cols: 2, rows: 2 }),
        ];
        let modems: Vec<String> = header::MODEM_IDS.iter().flatten()
            .filter(|m| !crate::analog::is_analog(m) && !crate::jscc::is_neural(m)).map(|m| m.to_string()).collect();
        for modem in &modems {
            for (what, objs, l) in &contents {
                let refs: Vec<&[u8]> = objs.iter().map(|o| o.as_slice()).collect();
                for (more, lead) in [(0usize, 0.0), (1, 0.0), (0, 1.5)] {
                    let mut p = TxParams::new(modem, None, None, None).unwrap();
                    if lead > 0.0 && is_ultra(modem) {
                        continue; // (no lead-in tone on the ultra modems)
                    }
                    p.lead_in_s = lead;
                    let codec = if *what == "file" { crate::packet::CODEC_FILE } else { crate::packet::CODEC_WEBP };
                    let s = TxStream::new(&refs, l, codec, &p, more, tx::MORE_FRACTION).unwrap();
                    let plan = tx::airtime_objects(&refs, l, &p, more, tx::MORE_FRACTION).unwrap();
                    let signal = s.total_samples() as f64 / SR;
                    assert!(plan == signal, "{modem} {what} more {more} lead {lead}: plan {plan} s, signal {signal} s");
                }
            }
        }
    }
}
