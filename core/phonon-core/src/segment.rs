//! The segment decoder (PROTOCOL 15): the blocks of one segment demodulated and decoded into the receiver state, in steps
//! for a stream (step() decodes every block whose audio is there), then a second pass
//! over the blocks with lost codewords (the segment's frequency residual, its channel
//! as a prior, the late-echo canceller). The reasons for the order of the tries and the
//! thresholds: DECISIONS B and DESIGN (the first Python receiver's docstrings, tag
//! python-reference-last, python/phonon/pipeline.py, have the longer story).

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use rustfft::num_complex::Complex64;

use crate::doppler::Again;
use crate::signals::AIR_PILOT_HZ;
use crate::echo::{self, EchoBlock};
use crate::ofdm::OfdmModem;
use crate::ofdm_rx::DemodResult;
use crate::chase;
use crate::header::Lead;
use crate::rx::{add_air, buffer_len, channel_prior, codeword_llrs, fec_decode_block, fec_decode_buffers, BlockParams, Event,
                RxState};
use crate::signals::{fsk_demodulate_data, FskParams};

pub const MAX_TIMING_STEP: f64 = 48.0;
pub const MIN_RESIDUAL_HZ: f64 = 0.05;
/// RX-33: a second frequency offset (`alt_df`) is tried on the first block only when it
/// is at least this far from the first: closer, the pilots' residual (fix_offset) covers it.
pub const ALT_DF_MIN_HZ: f64 = 1.0;
pub const CLOCK_SEARCH_BLOCKS: usize = 3;
pub const CLOCK_SEARCH_DECODE: usize = 2;
pub const FIRST_PASS_PRIOR: bool = true;
pub const ECHO_CANCEL: bool = true;
/// The late-echo canceller on? ECHO_CANCEL, unless the environment variable
/// PHONON_NO_ECHO is set (not "0"): a switch for experiments that measure what the
/// canceller adds (E32 rooms). Read at every second pass, so one process can measure
/// both (a second pass is rare; reading the environment costs microseconds).
pub fn echo_cancel_on() -> bool {
    ECHO_CANCEL && !std::env::var("PHONON_NO_ECHO").is_ok_and(|v| v != "0" && !v.is_empty())
}
pub const ECHO_ITERATIONS: usize = 2;
/// With the Doppler pilot locked the front end has already taken out the clock error:
/// what is left was within -5.7 .. +2.5 ppm in 322 simulated and +-6 ppm in the live
/// segments (2026-11-30). A clock estimate beyond this is noise (two blocks' timing gave
/// -32 .. +65 ppm) and is not applied.
pub const LOCKED_MAX_PPM: f64 = 10.0;

/// CLOCK_SEARCH_PPM = [s * m for m in range(15, 106, 15) for s in (-1, 1)].
pub fn clock_search_ppm() -> Vec<f64> {
    (1..=7).flat_map(|i| [-15.0 * i as f64, 15.0 * i as f64]).collect()
}

/// SegmentDecoder::other_ways: a way is given up for the segment after this many blocks it
/// did not help (a weak signal must not cost several times the CPU on every block).
const WAY_TRIES: usize = 2;
/// The rounds are given up for the segment after this many blocks they did not help.
const ROUND_TRIES: usize = 2;
/// The audio read again for a lost block begins and ends this much beside it (0.1 s: a window may lie a little
/// before its block).
const AROUND_BLOCK: i64 = 4800;
/// ... the last of them (see there)
const PLAIN_WAY: usize = 2;
/// ... and with no codeword more the other window is kept when the block's SNR reads this
/// much higher.
const WAY_GAIN_DB: f64 = 1.0;

/// A data modem as the receiver sees it (pipeline's p.m).
pub enum RxModem {
    Ofdm(OfdmModem),
    Fsk(FskParams),
}

impl RxModem {
    /// "fsk4" or an OFDM modem name (with a band suffix, uneven, ultra baseband).
    pub fn by_name(name: &str) -> Option<RxModem> {
        if name == "fsk4" {
            return Some(RxModem::Fsk(FskParams::data()));
        }
        OfdmModem::by_name(name).map(RxModem::Ofdm)
    }

    /// The same modem with the other way to time a block's symbols (Profile's
    /// timing_per_symbol: each symbol's own delay, or one for the block); None where they
    /// are the same: a profile with one delay, or a block no longer than one side of the
    /// per-symbol average + 1 (every symbol then averages the whole block).
    fn other_timing(&self, per_symbol_profile: bool, n_bytes: usize) -> Option<RxModem> {
        match self {
            RxModem::Ofdm(m) if per_symbol_profile && m.n_symbols(n_bytes) > m.profile.time_smooth + 1 => {
                let mut m = m.clone();
                m.profile.timing_per_symbol = !m.profile.timing_per_symbol;
                Some(RxModem::Ofdm(m))
            }
            _ => None,
        }
    }

    fn other_window(&self) -> Option<RxModem> {
        match self {
            RxModem::Ofdm(m) => m.other_window().map(RxModem::Ofdm),
            RxModem::Fsk(_) => None,
        }
    }

    /// The same modem with the plain average of the pilots (OfdmModem::plain); None: it is
    /// that already.
    fn plain(&self, long: bool) -> Option<RxModem> {
        match self {
            RxModem::Ofdm(m) if m.wiener => Some(RxModem::Ofdm(m.plain(long))),
            _ => None,
        }
    }

    fn times_each_symbol(&self) -> bool {
        matches!(self, RxModem::Ofdm(m) if m.profile.timing_per_symbol)
    }

    pub fn samples_for_bytes(&self, n: usize) -> usize {
        match self {
            RxModem::Ofdm(m) => m.samples_for_bytes(n),
            RxModem::Fsk(p) => p.samples_for_bytes(n),
        }
    }

    /// One block demodulated; Err = the audio ends too early. An FSK result has an empty
    /// channel (FSK has no carriers to estimate).
    pub fn demodulate(&self, samples: &[f64], start: i64, n_bytes: usize, df: f64, ratio: Option<f64>,
                      prior: Option<&(Vec<Complex64>, Vec<f64>)>) -> Result<DemodResult, ()> {
        let _p = crate::profile::span(crate::profile::Stage::Demod);
        if start < 0 {
            return Err(());
        }
        match self {
            RxModem::Ofdm(m) => m.demodulate_block(samples, start as usize, n_bytes, df, ratio,
                                                   prior.map(|(h, l)| (h.as_slice(), l.as_slice())))
                .map_err(|_| ()),
            RxModem::Fsk(p) => fsk_demodulate_data(samples, start as usize, n_bytes, p, df)
                .map(|(data, quality, timing_offset, llr)| DemodResult {
                    data, quality, timing_offset, llr, residual_hz: 0.0, channel: vec![],
                    channel_looks: vec![], snr_db: None, turns: None,
                    view: Default::default(),
                })
                .ok_or(()),
        }
    }
}

fn has_channel(d: &DemodResult) -> bool {
    !d.channel.is_empty()
}

/// A block's codewords: the message (None = lost) and the bits corrected.
type Decoded = Vec<(Option<Vec<u8>>, i64)>;

fn n_ok(results: &[(Option<Vec<u8>>, i64)]) -> usize {
    results.iter().filter(|(m, _)| m.is_some()).count()
}

/// The codewords lost in `results` that another try of the same block decoded.
fn take_lost(results: &mut Decoded, other: Decoded) {
    for (r, r2) in results.iter_mut().zip(other) {
        if r.0.is_none() && r2.0.is_some() {
            *r = r2;
        }
    }
}

/// A decoded block of the first pass: (block index, start, clock ratio, demodulation,
/// ok per codeword; the second pass sets oks to true as it rescues codewords).
pub struct DoneBlock {
    pub blk: usize,
    pub start: i64,
    pub ratio: Option<f64>,
    pub demod: DemodResult,
    pub oks: Vec<bool>,
}

/// Slope of the least-squares line through (x, y) (np.polyfit(x, y, 1)[0]).
fn slope(pts: &[(usize, f64)]) -> f64 {
    let n = pts.len() as f64;
    let mx = pts.iter().map(|p| p.0 as f64).sum::<f64>() / n;
    let my = pts.iter().map(|p| p.1).sum::<f64>() / n;
    let sxy: f64 = pts.iter().map(|p| (p.0 as f64 - mx) * (p.1 - my)).sum();
    let sxx: f64 = pts.iter().map(|p| (p.0 as f64 - mx).powi(2)).sum();
    sxy / sxx
}

pub struct SegmentDecoder {
    /// shared: a streaming receiver keeps the decoder between pieces of audio
    pub modem: Arc<RxModem>,
    /// the known sound right before the first block (header::Lead), and whether that block is read with it
    lead: Option<Arc<Lead>>,
    led: bool,
    pub p: BlockParams,
    pub image_id: u16,
    pub start: i64,
    pub n_blocks: usize,
    pub first_block: i64,
    pub df: f64,
    pub clock_ratio: Option<f64>,
    ratio_guess: Option<f64>,
    post_guess: Option<f64>,
    df_checked: bool,
    searches: usize,
    pub blk: usize,
    pub drift: f64,
    seen: Vec<(usize, f64)>,
    pub done: Vec<DoneBlock>,
    block_samples: usize,
    /// (modem, FEC) names for the "block" events (the part's header)
    pub names: (String, String),
    /// the part's round (header): with names, the key of a kept codeword (crate::chase)
    pub round: u8,
    /// the front end's Doppler pilot was locked when the segment began (set by the
    /// stream receiver): the clock is corrected already, only a small residual is believed
    pub pilot_locked: bool,
    /// the segment's number in the picture's state (RxState::new_tag): its packets carry it,
    /// also those its second pass brings while the next segment is already being decoded
    pub tag: u32,
    /// RX-33 (DESIGN E55): another frequency offset for the first block, tried when that
    /// block does not decode whole with `df`; the one decoding more codewords is kept for
    /// the segment (`df` on a tie). Set for a segment whose preamble's header did not
    /// decode: `df` = the last header's offset, this = the preamble's own estimate (which
    /// is right when the offset really moved, wrong when the preamble was weak).
    pub alt_df: Option<f64>,
    /// the modem's profile times each symbol (`modem` itself may have been switched to one
    /// delay for the block: RxModem::other_timing)
    per_symbol: bool,
    /// other_ways: blocks each way did not help (timing, window, average)
    way_tries: [usize; 3],
    /// the channel and its looks in the last block of the live piece before this one
    pub before: Option<(Vec<Complex64>, Vec<f64>)>,
}

impl SegmentDecoder {
    #[allow(clippy::too_many_arguments)]
    pub fn new(modem: Arc<RxModem>, p: BlockParams, image_id: u16, start: i64, n_blocks: usize,
               first_block: i64, df: f64, clock_ratio: Option<f64>, clock_guess: Option<f64>) -> Self {
        let block_samples = modem.samples_for_bytes(p.block_bytes());
        let per_symbol = modem.times_each_symbol();
        SegmentDecoder {
            modem, lead: None, led: false, p, image_id, start, n_blocks, first_block, df, clock_ratio, ratio_guess: None,
            post_guess: clock_guess, df_checked: false, searches: 0, blk: 0, drift: 0.0, seen: vec![],
            done: vec![], block_samples, names: Default::default(), round: 0, pilot_locked: false, tag: 0, alt_df: None,
            per_symbol, way_tries: [0; 3], before: None,
        }
    }

    /// The first block comes right behind a header whose sound is known. A block of a few symbols has too few pilots of its
    /// own; in a longer one they know more than one symbol before it does (the other way is tried when codewords are lost).
    pub fn after(mut self, lead: Option<Lead>) -> Self {
        const FEW_SYMBOLS: usize = 5;
        if let RxModem::Ofdm(m) = &*self.modem {
            self.led = lead.is_some() && m.n_symbols(self.p.block_bytes()) <= FEW_SYMBOLS;
            self.lead = lead.map(Arc::new);
        }
        self
    }

    /// A clock ratio as applied: none if the pilot is locked and the ratio is further
    /// from 1 than LOCKED_MAX_PPM.
    fn believable(&self, ratio: Option<f64>) -> Option<f64> {
        ratio.filter(|r| !self.pilot_locked || ((r - 1.0) * 1e6).abs() <= LOCKED_MAX_PPM)
    }

    pub fn finished(&self) -> bool {
        self.blk >= self.n_blocks
    }

    /// The audio `samples` index 0 moved k samples later (the stream receiver dropped the
    /// audio before it, stability plan 5.4): every position the decoder holds moves with
    /// it (the clock estimate's points too: a slope through points from before and after
    /// a shift would be wrong).
    pub fn shift(&mut self, k: i64) {
        self.start -= k;
        for x in self.done.iter_mut() {
            x.start -= k;
        }
        for p in self.seen.iter_mut() {
            p.1 -= k as f64;
        }
    }

    /// The earliest audio position (index into `samples`) this decoder may still read:
    /// its next block, or its first decoded one (the second pass reads them again).
    pub fn earliest(&self) -> i64 {
        let lead = self.lead.as_ref().map_or(0, |l| l.sound.len() as i64);
        self.done.iter().map(|x| x.start).min().unwrap_or(self.start).min(self.start) - lead
    }

    fn demod(&self, samples: &[f64], df: f64, ratio: Option<f64>,
             prior: Option<&(Vec<Complex64>, Vec<f64>)>) -> Result<DemodResult, ()> {
        if let (true, 0, None, Some(l), RxModem::Ofdm(m)) = (self.led, self.blk, prior, &self.lead, &*self.modem) {
            let _p = crate::profile::span(crate::profile::Stage::Demod);
            return m.demodulate_led(samples, self.start as usize, self.p.block_bytes(), df, ratio, (&l.sound, l.fft)).map_err(|_| ());
        }
        self.modem.demodulate(samples, self.start, self.p.block_bytes(), df, ratio, prior)
    }

    /// The channel the last blocks showed, whether they decoded or not, when this one has too few symbols to tell it alone: a
    /// block of 4 has one pilot a carrier, and as much noise in the channel as in the data (DECISIONS B52).
    fn shown_before(&self) -> Option<Vec<Complex64>> {
        const FEW_SYMBOLS: usize = 6;
        const BLOCKS: usize = 3;
        let RxModem::Ofdm(m) = &*self.modem else { return None };
        if m.n_symbols(self.p.block_bytes()) > FEW_SYMBOLS { return None; }
        let own = self.done.iter().filter(|x| has_channel(&x.demod)).map(|x| (&x.demod.channel, &x.demod.channel_looks));
        let all: Vec<_> = self.before.iter().map(|(h, l)| (h, l)).chain(own).collect();
        if all.is_empty() { return None; }
        let last: Vec<_> = all[all.len().saturating_sub(BLOCKS)..].iter().map(|(h, l)| ((*h).clone(), (*l).clone())).collect();
        let (h, looks) = channel_prior(&last);
        Some(h.iter().zip(&looks).map(|(h, &l)| if l > 0.0 { *h } else { Complex64::new(0.0, 0.0) }).collect())
    }

    fn demod_after(&self, samples: &[f64], ratio: Option<f64>, before: &[Complex64]) -> Result<DemodResult, ()> {
        let RxModem::Ofdm(m) = &*self.modem else { return Err(()) };
        m.demodulate_after(samples, self.start as usize, self.p.block_bytes(), self.df, ratio, before).map_err(|_| ())
    }

    fn decode(&self, d: &DemodResult) -> Vec<(Option<Vec<u8>>, i64)> {
        fec_decode_block(&d.llr, &self.p, 0)
    }

    fn chase_key(&self, block: i64, codeword: usize) -> chase::Key {
        chase::Key { modem: self.names.0.clone(), fec: self.p.fec, depth: self.p.depth, round: self.round,
                     block, codeword }
    }

    /// Codewords of block `b` still lost, with soft bits kept from earlier transmissions
    /// of this picture: decoded again with those added (crate::chase). A result replaces
    /// the lost one only when usable (CRC, image id).
    fn chase_try(&self, d: &DemodResult, results: &mut [(Option<Vec<u8>>, i64)], b: i64, st: &RxState) {
        if !st.chase.has_earlier() {
            return; // the usual case: no repeat (no cost)
        }
        // PHONON_NO_CHASE (not "0"): off, for experiments that measure what it adds (as
        // PHONON_NO_ECHO; read only when there is something to combine)
        if std::env::var("PHONON_NO_CHASE").is_ok_and(|v| v != "0" && !v.is_empty()) {
            return;
        }
        let Some(w) = chase::weight(d.snr_db, &d.channel) else { return };
        let lost: Vec<usize> = (0..results.len())
            .filter(|&j| !RxState::codeword_usable(results[j].0.as_deref(), &self.p, self.image_id)
                && st.chase.knows_earlier(&self.chase_key(b, j)))
            .collect();
        if lost.is_empty() {
            return;
        }
        let cw = codeword_llrs(&d.llr, &self.p);
        let n = crate::ldpc::N;
        let len = buffer_len(&self.p);
        // each lost codeword's sum on its circular buffer: this copy (version p.rv) and the
        // kept versions at their positions; grouped by the set of versions (one decoder
        // graph per set: FullCode::code_for)
        let mut groups: BTreeMap<u8, (Vec<usize>, Vec<f64>)> = BTreeMap::new();
        let mut this: Vec<f64> = vec![0.0; n];
        for &j in &lost {
            let mut buf = vec![0.0; len];
            this.iter_mut().zip(&cw[j * n..(j + 1) * n]).for_each(|(t, v)| *t = v * w);
            add_air(&self.p, self.p.rv, &this, &mut buf);
            let mask = (1 << self.p.rv) | st.chase.add_earlier(&self.chase_key(b, j), |rv, v| add_air(&self.p, rv, v, &mut buf));
            let g = groups.entry(mask).or_default();
            g.0.push(j);
            g.1.extend_from_slice(&buf);
        }
        for (mask, (js, bufs)) in groups {
            for (j, r) in js.into_iter().zip(fec_decode_buffers(&bufs, mask, &self.p, 0)) {
                if RxState::codeword_usable(r.0.as_deref(), &self.p, self.image_id) {
                    results[j] = r;
                }
            }
        }
    }

    /// The segment's codewords at its end: the lost ones' soft bits are kept for a repeat
    /// (weighted: crate::chase), the decoded ones forgotten. Only `now`: the next
    /// transmission uses them, never this one (the same audio may be read again).
    fn chase_keep(&self, st: &mut RxState) {
        let n = crate::ldpc::N;
        for x in &self.done {
            let b = self.first_block + x.blk as i64;
            let w = chase::weight(x.demod.snr_db, &x.demod.channel);
            let mut cw: Option<Vec<f64>> = None;
            for (j, &ok) in x.oks.iter().enumerate() {
                let k = self.chase_key(b, j);
                if ok {
                    st.chase.decoded(&k);
                } else if let Some(w) = w {
                    let cw = cw.get_or_insert_with(|| codeword_llrs(&x.demod.llr, &self.p));
                    let v: Vec<f64> = cw[j * n..(j + 1) * n].iter().map(|v| v * w).collect();
                    st.chase.record(k, self.p.rv, &v);
                }
            }
        }
    }

    /// A block that did not decode whole, demodulated in the modem's other ways, one after
    /// the other; each is kept for the rest of the segment when more codewords decode (the
    /// window also with as many and the SNR read WAY_GAIN_DB higher: the second pass and a
    /// repeat then start from the better soft bits), and given up for the segment after
    /// WAY_TRIES blocks it did not help. Only after a failure: each is worse than the usual way elsewhere.
    /// The last way, the plain average of the pilots, is never kept: it is worse on nearly every block, and
    /// one lucky codeword must not hand it the segment. Only the lost codewords it decodes are taken.
    fn other_ways(&mut self, samples: &[f64], ratio: Option<f64>, mut d: DemodResult,
                  mut results: Decoded) -> (DemodResult, Decoded) {
        for way in 0..self.way_tries.len() {
            if n_ok(&results) == results.len() {
                break;
            }
            if self.way_tries[way] >= WAY_TRIES {
                continue;
            }
            let other = match way {
                // one delay for the block or one per symbol: a symbol's delay is read from its
                // own pilots, which sit on other carriers in the next symbol; in a room's long
                // dense echo each set of carriers reads another delay, unevenly averaged near
                // the block's ends (room-bpsk: 27 symbols). DECISIONS B22, DESIGN E78
                0 => self.modem.other_timing(self.per_symbol, self.p.block_bytes()),
                // the window in the middle of the prefix: the preamble is found at the
                // strongest arrival; when a room's first ones come more than `backoff`
                // earlier, the usual window reaches into the next symbol. Less room for a late
                // echo, the usual case. DECISIONS B23, DESIGN E79
                1 => self.modem.other_window(),
                // the plain average of the pilots, over the longer time where the profile has one
                // (DECISIONS B25: right for a channel that stands still) instead of crate::wiener
                _ => self.modem.plain(true),
            };
            let Some(other) = other else { continue };
            if way == PLAIN_WAY {
                let had = n_ok(&results);
                if let Ok(d2) = other.demodulate(samples, self.start, self.p.block_bytes(), self.df, ratio, None) {
                    take_lost(&mut results, self.decode(&d2));
                }
                if n_ok(&results) == had {
                    self.way_tries[way] += 1;
                }
                continue;
            }
            let before = std::mem::replace(&mut self.modem, Arc::new(other));
            let better = self.demod(samples, self.df, ratio, None).ok()
                .map(|d2| (self.decode(&d2), d2))
                .filter(|(r2, d2)| match n_ok(r2).cmp(&n_ok(&results)) {
                    std::cmp::Ordering::Equal => way == 1 && matches!((d.snr_db, d2.snr_db),
                                                                      (Some(a), Some(b)) if b >= a + WAY_GAIN_DB),
                    o => o.is_gt(),
                });
            match better {
                Some((r2, d2)) => (d, results) = (d2, r2),
                None => {
                    self.modem = before;
                    self.way_tries[way] += 1;
                }
            }
        }
        (d, results)
    }

    /// Decode every block whose audio is complete (samples = the recording so far,
    /// index 0 = the same sample as for `start`).
    pub fn step(&mut self, samples: &[f64], st: &mut RxState) {
        let bs = self.block_samples as i64;
        while self.blk < self.n_blocks {
            if crate::cancel::requested() {
                return; // (a post-processing window no longer wanted: crate::cancel)
            }
            if self.start < 0 {
                self.start += bs; // this block began before the recording did
                self.blk += 1;
                continue;
            }
            if self.start + bs > samples.len() as i64 {
                return; // its audio is not (yet) there
            }
            let mut ratio = self.believable(self.clock_ratio);
            if ratio.is_none() && self.seen.len() >= 2 {
                let slope = self.believable(Some(slope(&self.seen) / bs as f64));
                ratio = self.clock_that_helps(samples, slope);
            }
            if ratio.is_none() {
                ratio = self.ratio_guess;
            }
            let Ok(mut d) = self.demod(samples, self.df, ratio, None) else { return };
            let mut results = self.decode(&d);
            if n_ok(&results) < results.len() {
                if let Some(Ok(d2)) = self.shown_before().map(|b| self.demod_after(samples, ratio, &b)) {
                    let r2 = self.decode(&d2);
                    if n_ok(&r2) > n_ok(&results) { d = d2; }
                    take_lost(&mut results, r2);
                }
            }
            if self.blk == 0 && self.lead.is_some() && n_ok(&results) < results.len() {
                self.led = !self.led;
                match self.demod(samples, self.df, ratio, None).map(|d2| (self.decode(&d2), d2)) {
                    Ok((r2, d2)) if n_ok(&r2) > n_ok(&results) => {
                        d = d2;
                        take_lost(&mut results, r2);
                    }
                    other => {
                        self.led = !self.led;
                        if let Ok((r2, _)) = other { take_lost(&mut results, r2); }
                    }
                }
            }
            if let Some(alt) = self.alt_df.take() {
                // (before fix_offset: its pilots' and prefixes' corrections then start from
                // the better of the two)
                if n_ok(&results) < results.len() && (alt - self.df).abs() >= ALT_DF_MIN_HZ {
                    if let Ok(d2) = self.demod(samples, alt, ratio, None) {
                        let results2 = self.decode(&d2);
                        if n_ok(&results2) > n_ok(&results) {
                            self.df = alt;
                            (d, results) = (d2, results2);
                        }
                    }
                }
            }
            if n_ok(&results) < results.len() && has_channel(&d) {
                (d, results) = self.fix_start(samples, ratio, d, results);
            }
            if !self.df_checked && has_channel(&d) {
                (d, results) = self.fix_offset(samples, ratio, d, results);
            }
            if n_ok(&results) < results.len() && has_channel(&d) {
                (d, results) = self.other_ways(samples, ratio, d, results);
            }
            // a wrong clock estimate must not hold for the rest of the segment: EVERY block
            // that fails with it (less than half its codewords) is tried without it; if
            // that makes the block good (half or more) or clearly better (at least
            // max(4, n/8) codewords more), the estimate is dropped and built again from
            // the blocks that follow. ("One more codeword" is not enough: one lucky
            // codeword would throw a good estimate away.) Once per segment was not enough
            // (DECISIONS B18, DESIGN E45): a slope from 3 noisy blocks (-4.9 ppm with a
            // locked pilot) failed every later block, and the single retry had been spent
            // on a block that got only 24 of 64 without it. The extra demod runs only on
            // failing blocks; on the regression corpora it cost no measurable time.
            // A block that lost less than half (RX-55) keeps its estimate, and only gains the
            // codewords the try without it decodes: a slightly wrong clock loses some of a dense
            // block (live: +5.9 ppm, 32 of 48, without it 48). Its clock, channel and soft bits
            // stay: taking the other try whole spoiled the prior of the blocks after it
            // (narrow-1024qam at its threshold: 665 codewords lost -> 747, DECISIONS B26).
            if ratio.is_some() && has_channel(&d) && n_ok(&results) < results.len() {
                if let Ok(d2) = self.demod(samples, self.df, None, None) {
                    let results2 = self.decode(&d2);
                    let failed = 2 * n_ok(&results) < results.len();
                    let clearly_better = n_ok(&results2) >= n_ok(&results) + (results.len() / 8).max(4);
                    if failed && (clearly_better || 2 * n_ok(&results2) >= results2.len()) {
                        (ratio, d, results) = (None, d2, results2);
                        self.clock_ratio = None;
                        self.ratio_guess = None;
                        self.seen.clear();
                    } else {
                        take_lost(&mut results, results2);
                    }
                }
            }
            // (with the pilot locked the search's clock errors are all beyond LOCKED_MAX_PPM)
            if ratio.is_none() && !self.pilot_locked && has_channel(&d) && self.searches < CLOCK_SEARCH_BLOCKS
                && n_ok(&results) < results.len() {
                self.searches += 1;
                if let Some((r, d2, res2)) = self.search_clock(samples, n_ok(&results)) {
                    (ratio, d, results) = (Some(r), d2, res2);
                    self.ratio_guess = Some(r);
                }
            }
            if FIRST_PASS_PRIOR && has_channel(&d) && n_ok(&results) < results.len() {
                (d, results) = self.with_prior(samples, ratio, d, results);
            }
            let b = self.first_block + self.blk as i64;
            self.chase_try(&d, &mut results, b, st);
            if st.keep_raw {
                st.raw_blocks.insert(b, d.data.clone());
            }
            let mut oks = Vec::with_capacity(results.len());
            st.tag = self.tag;
            for (message, n_fixed) in &results {
                st.total += 1;
                oks.push(st.add_codeword(message.as_deref(), *n_fixed, &self.p, self.image_id, b));
            }
            st.failed += oks.iter().filter(|&&o| !o).count();
            if st.listening {
                st.events.push(Event::Block { block: b, ok: oks.iter().filter(|&&o| o).count(), n: oks.len(),
                                              snr_db: d.snr_db, turns: d.turns, modem: self.names.0.clone(),
                                              fec: self.names.1.clone(),
                                              view: std::mem::take(&mut d.view) });
            }
            // clock tracking: only from blocks where at least half the codewords decoded
            let mut step = 0i64;
            if 2 * oks.iter().filter(|&&o| o).count() >= oks.len() {
                self.seen.push((self.blk, self.start as f64 + d.timing_offset));
                step = d.timing_offset.clamp(-MAX_TIMING_STEP, MAX_TIMING_STEP).round_ties_even() as i64;
            }
            self.done.push(DoneBlock { blk: self.blk, start: self.start, ratio, demod: d, oks });
            self.drift += step as f64;
            self.start += bs + step;
            self.blk += 1;
        }
    }

    /// A block that lost codewords is tried where its cyclic prefixes say its symbols begin, when that is not where it was
    /// taken ([`crate::ofdm::OfdmModem::cp_late`]); more codewords there: the rest of the segment moves too.
    /// Less than the profile's `backoff` is not late: the window is taken that much before the prefix's end, and moved for one
    /// codeword of a clean block it cost another (tests/receptions.rs, a_slightly_wrong_clock_costs_nothing).
    /// (Until RX-62 only from a third of what the pilots can see, 13.3 ms in air-16qam. But the pilots only turn a
    /// late window's phases back, they do not move it: 10 ms late it lost 1056 of 1056 codewords, live, 2026-12-27.)
    fn fix_start(&mut self, samples: &[f64], ratio: Option<f64>, d: DemodResult,
                 results: Vec<(Option<Vec<u8>>, i64)>) -> (DemodResult, Vec<(Option<Vec<u8>>, i64)>) {
        let (RxModem::Ofdm(m), Ok(start)) = (self.modem.as_ref(), usize::try_from(self.start)) else { return (d, results) };
        let Some(late) = m.cp_late(samples, start, self.p.block_bytes()).filter(|l| l.abs() > m.profile.backoff as i64) else { return (d, results) };
        let (was, to) = (self.start, self.start - late);
        if to < 0 || to + self.block_samples as i64 > samples.len() as i64 { return (d, results); }
        self.start = to;
        if let Ok(d2) = self.demod(samples, self.df, ratio, None) {
            let results2 = self.decode(&d2);
            if n_ok(&results2) > n_ok(&results) {
                // (the blocks timed before say nothing about the clock from here on)
                self.seen.clear();
                return (d2, results2);
            }
        }
        self.start = was;
        (d, results)
    }

    /// The first OFDM block: the preamble's offset, corrected by the pilots' residual
    /// and, separately, by the cyclic prefixes' (OfdmModem::cp_offset, DESIGN E32: a
    /// room's reverberation biases the preamble's estimate by up to ~5 Hz, beyond the
    /// pilots' +-1 Hz in room). The offset whose block decodes the most codewords is
    /// kept for the segment; the prefixes' only when it decodes strictly more (on a tie
    /// the pilots', then the preamble's, as before): taking it on a tie too gained one
    /// room in E32 but cost codewords where the echo outlasts half the prefix (narrow in
    /// a room) and near the noise threshold (DECISIONS C8).
    fn fix_offset(&mut self, samples: &[f64], ratio: Option<f64>, d: DemodResult,
                  results: Vec<(Option<Vec<u8>>, i64)>) -> (DemodResult, Vec<(Option<Vec<u8>>, i64)>) {
        self.df_checked = true;
        let base = self.df;
        let res = d.residual_hz;
        let mut tried = vec![base];
        let mut best = (base, d, results);
        if res.abs() >= MIN_RESIDUAL_HZ {
            tried.push(base + res);
            if let Ok(d2) = self.demod(samples, base + res, ratio, None) {
                let results2 = self.decode(&d2);
                if n_ok(&results2) >= n_ok(&best.2) {
                    best = (base + res, d2, results2);
                }
            }
        }
        // (all decoded already: the prefixes' offset cannot decode more, not computed)
        let cp = match (self.modem.as_ref(), usize::try_from(self.start)) {
            (RxModem::Ofdm(m), Ok(start)) if n_ok(&best.2) < best.2.len() =>
                m.cp_offset(samples, start, self.p.block_bytes(), base),
            _ => None,
        };
        if let Some((c, _coherence)) = cp {
            let df = base + c;
            if tried.iter().all(|t| (df - t).abs() >= MIN_RESIDUAL_HZ) {
                if let Ok(d3) = self.demod(samples, df, ratio, None) {
                    let results3 = self.decode(&d3);
                    if n_ok(&results3) > n_ok(&best.2) {
                        best = (df, d3, results3);
                    }
                }
            }
        }
        self.df = best.0;
        (best.1, best.2)
    }

    /// The block again with the segment's earlier channel as a prior; kept only if it
    /// decodes more (the display's SNR stays the block's own).
    fn with_prior(&self, samples: &[f64], ratio: Option<f64>, d: DemodResult,
                  results: Vec<(Option<Vec<u8>>, i64)>) -> (DemodResult, Vec<(Option<Vec<u8>>, i64)>) {
        let before: Vec<(Vec<Complex64>, Vec<f64>)> = self.done.iter().filter(|x| has_channel(&x.demod))
            .map(|x| (x.demod.channel.clone(), x.demod.channel_looks.clone())).collect();
        if before.is_empty() {
            return (d, results);
        }
        let prior = channel_prior(&before);
        let Ok(mut d2) = self.demod(samples, self.df, ratio, Some(&prior)) else { return (d, results) };
        let results2 = self.decode(&d2);
        if n_ok(&results2) > n_ok(&results) {
            d2.snr_db = d.snr_db;
            return (d2, results2);
        }
        (d, results)
    }

    /// The clock from the blocks' timing, only where the pilots are clearer with it than without: a room moves the timing
    /// of a block by several samples, and two blocks of 1 s then gave +-50..200 ppm that were not there (run 66: -4 dB
    /// shown for 8.8). Of two blocks alone nobody can tell such a slope from a real clock; the pilots can.
    fn clock_that_helps(&self, samples: &[f64], ratio: Option<f64>) -> Option<f64> {
        ratio?;
        // (the plain average, as in search_clock: a quarter of the cost)
        let Some(quick) = self.modem.plain(false) else { return ratio };
        let snr = |r| quick.demodulate(samples, self.start, self.p.block_bytes(), self.df, r, None).ok().and_then(|d| d.snr_db);
        match (snr(ratio), snr(None)) {
            (Some(with), Some(without)) if without > with => None,
            _ => ratio,
        }
    }

    /// Clock errors of CLOCK_SEARCH_PPM on this block; the two with the best pilot SNR
    /// (and the postamble's guess, first) are decoded; the most codewords above n_now win.
    /// The SNR comes from the plain average of the pilots: 14 demodulations a block, and
    /// crate::wiener costs four times as much.
    #[allow(clippy::type_complexity)]
    fn search_clock(&self, samples: &[f64], n_now: usize)
                    -> Option<(f64, DemodResult, Vec<(Option<Vec<u8>>, i64)>)> {
        let _p = crate::profile::span(crate::profile::Stage::ClockSearch);
        let plain = self.modem.plain(false);
        let quick = plain.as_ref().unwrap_or(&self.modem);
        let mut cands: Vec<(f64, f64)> = Vec::new();
        for ppm in clock_search_ppm() {
            let ratio = 1.0 / (1.0 + ppm * 1e-6);
            let d = quick.demodulate(samples, self.start, self.p.block_bytes(), self.df, Some(ratio), None).ok()?;
            cands.push((d.snr_db.unwrap_or(f64::NEG_INFINITY), ratio));
        }
        // stable sort, best SNR first (equal SNRs keep their order)
        cands.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        let searched = cands.into_iter().take(CLOCK_SEARCH_DECODE).map(|c| c.1);
        let tries: Vec<f64> = self.post_guess.into_iter().chain(searched).collect();
        let mut best = None;
        let mut best_n = n_now;
        for ratio in tries {
            let d = self.demod(samples, self.df, Some(ratio), None).ok()?;
            let results = self.decode(&d);
            let n = n_ok(&results);
            if n > best_n {
                let all = n == results.len();
                best = Some((ratio, d, results));
                best_n = n;
                if all {
                    break;
                }
            }
        }
        best
    }

    /// The second pass, then a "codeword_failed" event for every codeword still lost.
    pub fn finish(&mut self, samples: &[f64], st: &mut RxState) {
        let rescue = second_pass_compute(samples, &mut self.done, self.first_block, self.df, &self.modem, &self.p,
                                         self.image_id, self.post_guess, self.block_samples, None);
        let done = std::mem::take(&mut self.done);
        self.finish_with(done, rescue, st);
    }

    /// The second pass as work for another thread (the stream receiver: it would block
    /// the live receiver for seconds near the threshold), or None when there is nothing
    /// to retry: then finish() costs nothing. The blocks go with it (finish_with brings
    /// them back); the audio is a copy of the segment with a margin.
    pub fn second_pass_job(&mut self, samples: &[f64]) -> Option<SecondPass> {
        let all_ok = |x: &DoneBlock| x.oks.iter().all(|&o| o);
        if self.done.iter().all(all_ok) || !self.done.iter().any(|x| has_channel(&x.demod)) {
            return None;
        }
        // the echo canceller reads ECHO_TAPS around the blocks, the demodulator a few
        // samples: 1 s on both sides gives the same results as the whole recording
        let margin = 48_000i64;
        let lo = (self.done.iter().map(|x| x.start).min().unwrap() - margin).max(0);
        let hi = (samples.len() as i64)
            .min(self.done.iter().map(|x| x.start).max().unwrap() + self.block_samples as i64 + margin);
        let mut done = std::mem::take(&mut self.done);
        for x in done.iter_mut() {
            x.start -= lo;
        }
        Some(SecondPass {
            audio: samples[lo as usize..hi.max(lo) as usize].to_vec(), lo, done, first_block: self.first_block,
            df: self.df, modem: self.modem.clone(), p: self.p, image_id: self.image_id, clock_guess: self.post_guess,
            block_samples: self.block_samples, again: None,
        })
    }

    /// The second pass's blocks and rescued codewords into the state (on the receiver's
    /// thread), then a "codeword_failed" event for every codeword still lost.
    pub fn finish_with(&mut self, done: Vec<DoneBlock>, rescue: Rescue, st: &mut RxState) {
        self.done = done;
        st.max_drift = st.max_drift.max(self.drift.abs());
        st.tag = self.tag;
        rescue.apply(&self.done, self.first_block, &self.p, self.image_id, st);
        self.chase_keep(st);
        if st.listening {
            for x in &self.done {
                for (i, &ok) in x.oks.iter().enumerate() {
                    if !ok {
                        st.events.push(Event::CodewordFailed { block: self.first_block + x.blk as i64, index: i });
                    }
                }
            }
        }
    }
}

/// A segment's second pass to run on another thread (SegmentDecoder::second_pass_job):
/// everything it reads, owned (the audio a copy, block starts relative to it).
pub struct SecondPass {
    audio: Vec<f64>,
    lo: i64,
    done: Vec<DoneBlock>,
    first_block: i64,
    df: f64,
    modem: Arc<RxModem>,
    p: BlockParams,
    image_id: u16,
    clock_guess: Option<f64>,
    block_samples: usize,
    /// the lost blocks' audio with a straight delay (set by the stream receiver)
    again: Option<Again>,
}

impl SecondPass {
    /// Where the blocks with lost codewords lie, with AROUND_BLOCK, in the audio given to second_pass_job.
    pub fn lost(&self) -> Vec<(i64, i64)> {
        self.done.iter().filter(|x| !x.oks.iter().all(|&o| o))
            .map(|x| (x.start + self.lo - AROUND_BLOCK, x.start + self.lo + self.block_samples as i64 + AROUND_BLOCK)).collect()
    }

    /// `again` counts samples as the audio given to second_pass_job.
    pub fn with_again(&mut self, mut again: Again) {
        again.count_from(self.lo);
        self.again = Some(again);
    }

    /// Run it: the blocks (starts as before) and what it rescued, for finish_with.
    pub fn run(mut self) -> (Vec<DoneBlock>, Rescue) {
        let rescue = second_pass_compute(&self.audio, &mut self.done, self.first_block, self.df, &self.modem,
                                         &self.p, self.image_id, self.clock_guess, self.block_samples,
                                         self.again.as_ref());
        for x in self.done.iter_mut() {
            x.start += self.lo;
        }
        (self.done, rescue)
    }
}

/// What a second pass rescued, in the order it found it: codewords (index into done,
/// codeword, message, corrected bytes) and the raw bytes of tries that decoded more.
#[derive(Default)]
pub struct Rescue {
    codewords: Vec<(usize, usize, Vec<u8>, i64)>,
    raw: Vec<(i64, Vec<u8>)>,
}

impl Rescue {
    /// Into the state, as the second pass used to add them itself.
    fn apply(self, done: &[DoneBlock], first_block: i64, p: &BlockParams, image_id: u16, st: &mut RxState) {
        if st.keep_raw {
            st.raw_blocks.extend(self.raw);
        }
        for (i, _, message, n_fixed) in self.codewords {
            let b = first_block + done[i].blk as i64;
            let added = st.add_codeword(Some(&message), n_fixed, p, image_id, b);
            debug_assert!(added, "codeword_usable and add_codeword disagree");
            st.failed -= 1;
        }
    }
}

/// `work` for each of the blocks `which`, several at a time, their results in the order of `which`. The lost blocks of a
/// second pass do not need each other, and one after another a lost dense transmission held Stop for minutes on a phone
/// (run 65). Half of the cores and at most 4: the sound, the screen and the live receiver want theirs. `work` is also
/// given the threads its LDPC may use: all when the blocks go one by one.
pub(crate) fn each_block<T: Send>(which: &[usize], work: impl Fn(usize, usize) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(1, |t| t.get() / 2).clamp(1, 4).min(which.len());
    if threads < 2 {
        return which.iter().map(|&i| work(i, 0)).collect();
    }
    let next = AtomicUsize::new(0);
    let mut out: Vec<(usize, T)> = std::thread::scope(|s| {
        let run = || {
            let mut mine = Vec::new();
            while let Some((k, &i)) = Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|k| Some((k, which.get(k)?))) {
                mine.push((k, work(i, 1)));
            }
            mine
        };
        let hands: Vec<_> = (0..threads).map(|_| s.spawn(run)).collect();
        hands.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    out.sort_by_key(|(k, _)| *k);
    out.into_iter().map(|(_, t)| t).collect()
}

/// What the tries read of a pass, the same for all its blocks.
struct Pass<'a> {
    modem: &'a RxModem,
    p: &'a BlockParams,
    image_id: u16,
    first_block: i64,
}

impl Pass<'_> {
    /// Block `i` of done, `x`, on `audio` (index 0 = recording sample `offset`) with each channel prior in `tries`; the
    /// codewords still lost (`oks`, marked as they come) into the rescue.
    #[allow(clippy::too_many_arguments)]
    fn retry(&self, audio: &[f64], offset: i64, i: usize, x: &DoneBlock, oks: &mut [bool], tries: &[Option<&(Vec<Complex64>, Vec<f64>)>],
             df: f64, ratio: Option<f64>, rescue: &mut Rescue, threads: usize) {
        let _p = crate::profile::span(crate::profile::Stage::Retry);
        for prior in tries {
            if oks.iter().all(|&o| o) {
                break;
            }
            let Ok(d) = self.modem.demodulate(audio, x.start - offset, self.p.block_bytes(), df, ratio, *prior) else { break };
            let results = fec_decode_block(&d.llr, self.p, threads);
            if n_ok(&results) > oks.iter().filter(|&&o| o).count() {
                rescue.raw.push((self.first_block + x.blk as i64, d.data.clone()));
            }
            // only codewords still lost are added: a try never replaces one that decoded
            for (j, (message, n_fixed)) in results.into_iter().enumerate() {
                if !oks[j] && RxState::codeword_usable(message.as_deref(), self.p, self.image_id) {
                    oks[j] = true;
                    rescue.codewords.push((i, j, message.unwrap(), n_fixed));
                }
            }
        }
    }

    /// `tries` for each of the blocks `which` (several at a time), then their results into done and the rescue in order.
    fn blocks(&self, done: &mut [DoneBlock], which: &[usize], rescue: &mut Rescue,
              tries: impl Fn(usize, &DoneBlock, &mut Vec<bool>, &mut Rescue, usize) + Sync) {
        let found = each_block(which, |i, threads| {
            let (mut oks, mut mine) = (done[i].oks.clone(), Rescue::default());
            tries(i, &done[i], &mut oks, &mut mine, threads);
            (oks, mine)
        });
        for (&i, (oks, mine)) in which.iter().zip(found) {
            done[i].oks = oks;
            rescue.codewords.extend(mine.codewords);
            rescue.raw.extend(mine.raw);
        }
    }
}

/// The second pass over the blocks with lost codewords (module comment): computed (sets
/// done's oks, returns what it rescued) and added to the state at once.
#[allow(clippy::too_many_arguments)]
pub fn second_pass(samples: &[f64], done: &mut [DoneBlock], first_block: i64, df: f64, modem: &RxModem,
                   p: &BlockParams, image_id: u16, st: &mut RxState, clock_guess: Option<f64>,
                   block_samples: usize) {
    let rescue = second_pass_compute(samples, done, first_block, df, modem, p, image_id, clock_guess, block_samples, None);
    rescue.apply(done, first_block, p, image_id, st);
}

/// The second pass without the state: marks the rescued codewords in done's oks and
/// returns them (Rescue::apply adds them).
#[allow(clippy::too_many_arguments)]
pub fn second_pass_compute(samples: &[f64], done: &mut [DoneBlock], first_block: i64, df: f64, modem: &RxModem,
                           p: &BlockParams, image_id: u16, clock_guess: Option<f64>,
                           block_samples: usize, again: Option<&Again>) -> Rescue {
    let _p = crate::profile::span(crate::profile::Stage::SecondPass);
    let mut rescue = Rescue::default();
    let all_ok = |x: &DoneBlock| x.oks.iter().all(|&o| o);
    let mut failed: Vec<usize> = (0..done.len()).filter(|&i| !all_ok(&done[i])).collect();
    let with_channel: Vec<usize> = (0..done.len()).filter(|&i| has_channel(&done[i].demod)).collect();
    if failed.is_empty() || with_channel.is_empty() {
        return rescue; // all decoded, or not OFDM
    }
    // the offset left over: the blocks' residuals weighted by their pilot looks
    let w: Vec<f64> = with_channel.iter().map(|&i| done[i].demod.channel_looks.iter().sum()).collect();
    let wsum: f64 = w.iter().sum();
    // (all looks zero: numpy's average raises; here no correction)
    let residual = if wsum > 0.0 {
        with_channel.iter().zip(&w).map(|(&i, &wi)| done[i].demod.residual_hz * wi).sum::<f64>() / wsum
    } else {
        0.0
    };
    let prior = channel_prior(&with_channel.iter()
        .map(|&i| (done[i].demod.channel.clone(), done[i].demod.channel_looks.clone())).collect::<Vec<_>>());
    let tries: Vec<Option<&(Vec<Complex64>, Vec<f64>)>> =
        if residual.abs() >= MIN_RESIDUAL_HZ { vec![None, Some(&prior)] } else { vec![Some(&prior)] };
    let dfr = df + residual;
    let pass = Pass { modem, p, image_id, first_block };
    pass.blocks(done, &failed, &mut rescue, |i, x, oks, out, threads|
        pass.retry(samples, 0, i, x, oks, &tries, dfr, x.ratio.or(clock_guess), out, threads));
    failed.retain(|&i| !all_ok(&done[i]));
    // Still lost: the block's audio with a straight delay, then with a still one, instead of the pilot's
    // (DECISIONS B36). In a room the echoes turn the pilot's phase too, and the delay read from it moves
    // the whole band by what only 7 kHz saw. The channel prior and the block's clock are of the audio
    // as it was: not used.
    if let Some(again) = again {
        pass.blocks(done, &failed, &mut rescue, |i, x, oks, out, threads| {
            let from = x.start - AROUND_BLOCK;
            let to = x.start + block_samples as i64 + AROUND_BLOCK;
            for still in [false, true] {
                if oks.iter().all(|&o| o) {
                    break;
                }
                if let Some(audio) = again.read(from, to, still) {
                    pass.retry(&audio, from, i, x, oks, &[None], df, None, out, threads);
                }
            }
        });
        failed.retain(|&i| !all_ok(&done[i]));
    }
    let RxModem::Ofdm(ofdm) = modem else { return rescue };
    // Still lost: the volume was turned while the block played: its points have two sizes. The pilot tells it (DECISIONS B49).
    if ofdm.profile.notch_hz.is_some_and(|(a, b)| a < AIR_PILOT_HZ && AIR_PILOT_HZ < b) {
        pass.blocks(done, &failed, &mut rescue, |i, x, oks, out, threads| {
            let from = (x.start - AROUND_BLOCK).max(0);
            let to = (x.start + block_samples as i64 + AROUND_BLOCK).min(samples.len() as i64);
            if from >= to { return; }
            if let Some(audio) = crate::doppler::even_level(&samples[from as usize..to as usize], AIR_PILOT_HZ) {
                pass.retry(&audio, from, i, x, oks, &[None], df, x.ratio.or(clock_guess), out, threads);
            }
        });
        failed.retain(|&i| !all_ok(&done[i]));
    }
    // Still lost: in rounds, what is decoded of the block helping to decode the rest (rounds.rs, DECISIONS B37)
    let mut in_vain = 0;
    for &i in &failed {
        if in_vain == ROUND_TRIES {
            break;
        }
        in_vain += 1;
        let x = &done[i];
        let (from, to) = (x.start - AROUND_BLOCK, x.start + block_samples as i64 + AROUND_BLOCK);
        let still = again.and_then(|a| a.read(from, to, true));
        let mut known: Vec<Option<Vec<u8>>> = fec_decode_block(&x.demod.llr, p, 0).into_iter().map(|r| r.0).collect();
        for (k, (word, ok)) in known.iter_mut().zip(&x.oks).enumerate() {
            if !ok { *word = None; }
            if let Some(w) = rescue.codewords.iter().find(|w| w.0 == i && w.1 == k) { *word = Some(w.2.clone()); }
        }
        let audio = [(samples, x.start, x.ratio.or(clock_guess)), (still.as_deref().unwrap_or(&[]), AROUND_BLOCK, None)];
        for (audio, start, ratio) in audio {
            if audio.is_empty() || start < 0 || all_ok(&done[i]) { continue; }
            let Ok(cells) = ofdm.demodulate_cells(audio, start as usize, p.block_bytes(), df, ratio) else { continue };
            let Some(words) = crate::rounds::decode(ofdm, cells, p, &known) else { continue };
            for (j, word) in words.into_iter().enumerate() {
                if !done[i].oks[j] && RxState::codeword_usable(word.as_deref(), p, image_id) {
                    done[i].oks[j] = true;
                    in_vain = 0;
                    rescue.codewords.push((i, j, word.clone().unwrap(), 0));
                    known[j] = word;
                }
            }
        }
    }
    failed.retain(|&i| !all_ok(&done[i]));
    if !echo_cancel_on() || failed.is_empty() {
        return rescue;
    }
    // Still lost: the late echo subtracted from a copy of the audio, from every OFDM
    // block's decisions; iterated (blocks demodulated again on the cleaned audio).
    // (start, clock ratio, decisions, timing): all the rebuild needs (P7a: not a clone of
    // every block's whole demodulation)
    let mut blocks: Vec<(i64, Option<f64>, Vec<u8>, f64)> = with_channel.iter()
        .map(|&i| (done[i].start, done[i].ratio.or(clock_guess), done[i].demod.data.clone(), done[i].demod.timing_offset))
        .collect();
    let tries2 = [None, Some(&prior)];
    for it in 0..ECHO_ITERATIONS {
        let eb: Vec<EchoBlock> = blocks.iter()
            .map(|(s, r, d, t)| EchoBlock { start: *s, ratio: *r, data: d, timing_offset: *t }).collect();
        let Some((off, audio)) = echo::cancel(samples, &eb, ofdm, block_samples, df) else { break };
        pass.blocks(done, &failed, &mut rescue, |i, x, oks, out, threads|
            pass.retry(&audio, off, i, x, oks, &tries2, dfr, x.ratio.or(clock_guess), out, threads));
        failed.retain(|&i| !all_ok(&done[i]));
        if failed.is_empty() || it == ECHO_ITERATIONS - 1 {
            break;
        }
        let all: Vec<usize> = (0..blocks.len()).collect();
        let read = each_block(&all, |k, _| {
            modem.demodulate(&audio, blocks[k].0 - off, p.block_bytes(), dfr, blocks[k].1, None).ok().map(|d| (d.data, d.timing_offset))
        });
        for (b, d) in blocks.iter_mut().zip(read) {
            if let Some(d) = d { (b.2, b.3) = d; }
        }
    }
    rescue
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::{Channel, ChannelParams, Rng};
    use crate::packet::CODEC_WEBP;
    use crate::tx::{transmit_objects, TxParams};

    /// The blocks of a second pass come back in their order whatever thread took them, each once.
    #[test]
    fn blocks_side_by_side_keep_their_order() {
        for n in [0, 1, 3, 40] {
            let which: Vec<usize> = (0..n).map(|i| 7 * i).collect();
            let out = each_block(&which, |i, _| {
                std::thread::sleep(std::time::Duration::from_micros((i * 37 % 11) as u64 * 100));
                i
            });
            assert_eq!(out, which);
        }
    }

    /// Two blocks whose timing a room moved by 6 samples say 126 ppm. Without a clock error the third block is read
    /// without them; with a real one of 126 ppm (the same two points) it is read with them.
    #[test]
    fn the_blocks_timing_is_a_clock_only_where_the_pilots_agree() {
        let name = "room-move-qpsk";
        let modem = Arc::new(RxModem::by_name(name).unwrap());
        let p = TxParams::new(name, None, None, Some(0.0)).unwrap();
        let mut r = Rng::new(3);
        let payload: Vec<u8> = (0..5 * p.depth * p.symbol_size()).map(|_| r.next_u64() as u8).collect();
        let layout = crate::header::Layout { mode: crate::picture::LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let (sig, tl) = transmit_objects(&[&payload], &layout, CODEC_WEBP, &p, 0, 0.0).unwrap();
        let block = BlockParams { fec: crate::ldpc::name_of(&p.fec).unwrap(), depth: p.depth, rv: 0,
            contents: crate::packet::Contents { codec: CODEC_WEBP, first: None, n: 1, rest: payload.len() as u32 }, row: 0 };
        let power = sig[tl[0].start..tl[0].end].iter().map(|v| v * v).sum::<f64>() / (tl[0].end - tl[0].start) as f64;
        for ppm in [0.0, -126.0] {
            let x = Channel::run(ChannelParams { snr_db: Some(20.0), signal_power: power, clock_ppm: ppm, seed: 5, ..Default::default() }, &sig);
            let at = |i: usize| tl[0].start as f64 + (tl[i].start - tl[0].start) as f64 * (1.0 - ppm * 1e-6) - tl[0].start as f64 * ppm * 1e-6;
            let mut dec = SegmentDecoder::new(modem.clone(), block.clone(), 0, at(2).round() as i64, 1, 0, 0.0, None, None);
            let apart = (tl[1].start - tl[0].start) as f64;
            assert_eq!(apart, dec.block_samples as f64);
            dec.blk = 2;
            dec.seen = vec![(0, at(0)), (1, at(0) + apart * (1.0 + 126e-6))];
            let mut st = RxState::default();
            // (blk 2 of a segment that has 3)
            dec.n_blocks = 3;
            dec.step(&x, &mut st);
            let used = dec.done[0].ratio.map_or(0.0, |r| (r - 1.0) * 1e6);
            assert!((used + ppm).abs() < 1.0, "a clock of {ppm} ppm: {used} ppm taken");
            // and as clear as with the clock that is true
            let snr = |r| modem.demodulate(&x, at(2).round() as i64, block.block_bytes(), 0.0, r, None).unwrap().snr_db.unwrap();
            let (shown, best) = (dec.done[0].demod.snr_db.unwrap(), snr((ppm != 0.0).then_some(1.0 - ppm * 1e-6)));
            assert!(shown > best - 0.2, "{ppm} ppm: {shown} dB, {best} with the true clock");
            assert!(snr(if ppm == 0.0 { Some(1.0 + 126e-6) } else { None }) < best - 3.0, "the wrong one costs nothing here");
        }
    }
}
