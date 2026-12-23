//! Chase combining and incremental redundancy (DECISIONS D5): the soft bits of a codeword
//! that failed are kept, and when the same picture is sent again its copy of the codeword
//! is decoded with the kept soft bits added.
//!
//! Why it works: the transmitter is deterministic, so one (picture, round, modem, FEC,
//! depth, block, codeword) is the same message in every transmission: the same 2040 bits
//! when the redundancy version (header rv, PROTOCOL 7.2) is the same, other bits of the
//! same 5G NR codeword when it differs. Two noisy copies of the same bits summed are one
//! copy with twice the signal energy: +3 dB at the threshold in theory, +2.5..2.9 dB
//! measured for two copies and +3.9..4.4 dB for three (loss_budget chase, AWGN, narrow
//! bpsk..64qam); another version adds new parity as well (fec-lab harq: +0.8..2.7 dB more
//! than the same bits twice). Taking only the codewords that decoded in some copy (what
//! the receiver did before) gained 0.2..0.3 dB.
//!
//! Kept per codeword: one slot of N soft bits per redundancy version received (the same
//! version's copies summed in its slot), in that version's air order; decoding puts every
//! slot at its positions of the circular buffer (rx::add_air). An RV0-only codeword keeps
//! 2 kB, as before IR; the key has no rv, so every version of a codeword meets.
//!
//! Three rules, each from a measurement or a trap:
//! - Weight by SNR, not by volume. The right weight of a max-log soft bit is SNR / |H|^2. The
//!   demodulator scales a block's soft bits to its median |H|^2 (ofdm_rx), the power it was
//!   RECEIVED with, so the kept value is soft bits x SNR (linear) / median |H|^2 (`weight`).
//!   Without the SNR a copy 6 dB weaker made two copies 1.3 dB WORSE than one; with the
//!   demodulator's SNR estimate it gained 0.67 dB (the true SNR: 0.75). Without the division
//!   (until RX-54) the louder copy counted by its volume once more: the same transmission
//!   repeated 10 dB louder or quieter at the same SNR gave nothing (DECISIONS B26).
//! - Only earlier transmissions. The second pass, the retries and the stream receiver's
//!   post-processing read the same audio again: the same noise, which summed would look
//!   like signal. A transmission's soft bits go into `now` and are used only from the
//!   next transmission on (`next_transmission`, called by RxMemory when the same picture
//!   starts again).
//! - Bounded memory (RULES 1). A slot is 2040 int8 values and one scale (int8 cost
//!   <= 0.04 dB in loss_budget); at most MAX_CODEWORDS slots in all pictures together
//!   (RxMemory drops the oldest picture's first) and per picture.
//!
//! A wrong key cannot make wrong data: a sum of two different codewords fails to decode
//! or gives a packet whose CRC fails (RxState::codeword_usable).

use std::collections::BTreeMap;
use std::sync::Arc;

use rustfft::num_complex::Complex64;

use crate::ldpc;

/// The memory for kept soft bits, all pictures together: 16 MB.
pub const MAX_BYTES: usize = 16 << 20;
/// ... in slots (one = ldpc::N int8 values: one redundancy version of one codeword).
pub const MAX_CODEWORDS: usize = MAX_BYTES / ldpc::N;
/// Redundancy versions (PROTOCOL 7.2).
const RVS: usize = 4;

/// One codeword of one transmission's part (the image id is the RxState's own).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    pub modem: String,
    pub fec: &'static str,
    pub depth: usize,
    pub round: u8,
    pub block: i64,
    pub codeword: usize,
}

/// Soft bits as int8 with one scale: value = q * scale.
#[derive(Debug, Clone)]
struct Soft {
    scale: f64,
    q: Vec<i8>,
}

impl Soft {
    /// Clipped at 8 rms (a soft bit beyond it is sure either way), 255 levels.
    fn of(x: &[f64]) -> Soft {
        let rms = (x.iter().map(|v| v * v).sum::<f64>() / x.len().max(1) as f64).sqrt();
        let scale = (8.0 * rms / 127.0).max(1e-300);
        Soft { scale, q: x.iter().map(|v| (v / scale).round().clamp(-127.0, 127.0) as i8).collect() }
    }

    fn add_to(&self, out: &mut [f64]) {
        for (o, &q) in out.iter_mut().zip(&self.q) {
            *o += q as f64 * self.scale;
        }
    }
}

/// One codeword's soft bits, a slot per redundancy version.
type Slots = [Option<Soft>; RVS];

fn n_slots(s: &Slots) -> usize {
    s.iter().flatten().count()
}

/// The kept soft bits of one picture. Clone is cheap (the maps are shared until one copy
/// changes: the stream receiver's post-processing works on a copy of the state).
#[derive(Debug, Clone, Default)]
pub struct ChaseStore {
    /// summed over the earlier transmissions: what decoding may add
    earlier: Arc<BTreeMap<Key, Slots>>,
    /// this transmission's codewords still lost, weighted: never added in this one
    now: Arc<BTreeMap<Key, Slots>>,
    /// slots in each map (kept up to date: `record` checks the bound per codeword)
    earlier_slots: usize,
    now_slots: usize,
}

impl ChaseStore {
    /// Slots kept (both maps): each ldpc::N int8 values.
    pub fn len(&self) -> usize {
        self.earlier_slots + self.now_slots
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Anything from an earlier transmission (else decoding has nothing to add).
    pub fn has_earlier(&self) -> bool {
        !self.earlier.is_empty()
    }

    /// The earlier transmissions' sums for `k`, one call of `add(rv, soft bits)` per
    /// redundancy version kept (N values in its air order, weighted); returns those
    /// versions as a mask (bit rv), 0 = nothing kept.
    pub fn add_earlier(&self, k: &Key, mut add: impl FnMut(u8, &[f64])) -> u8 {
        let Some(slots) = self.earlier.get(k) else { return 0 };
        let mut mask = 0;
        let mut x = vec![0.0; ldpc::N];
        for (rv, s) in slots.iter().enumerate() {
            if let Some(s) = s {
                x.iter_mut().for_each(|v| *v = 0.0);
                s.add_to(&mut x);
                add(rv as u8, &x);
                mask |= 1 << rv;
            }
        }
        mask
    }

    pub fn knows_earlier(&self, k: &Key) -> bool {
        self.earlier.contains_key(k)
    }

    /// This transmission's soft bits of a codeword still lost (N values of redundancy
    /// version `rv`, in its air order), already weighted. Replaces an earlier record of
    /// this transmission and version: a second pass over the same audio is not a new
    /// copy. Not kept when the picture's store is full, unless the codeword is already
    /// kept (its sum improves in place).
    pub fn record(&mut self, k: Key, rv: u8, weighted: &[f64]) {
        let rv = rv as usize;
        if rv >= RVS {
            return; // (the header refuses rv > 3: never here)
        }
        let full = self.len() >= MAX_CODEWORDS;
        if full && !self.now.contains_key(&k) && !self.earlier.contains_key(&k) {
            return;
        }
        let slots = Arc::make_mut(&mut self.now).entry(k).or_default();
        if slots[rv].is_none() {
            self.now_slots += 1;
        }
        slots[rv] = Some(Soft::of(weighted));
    }

    /// The codeword decoded: nothing more to keep for it.
    pub fn decoded(&mut self, k: &Key) {
        if self.earlier.contains_key(k) {
            let s = Arc::make_mut(&mut self.earlier).remove(k).expect("there");
            self.earlier_slots -= n_slots(&s);
        }
        if self.now.contains_key(k) {
            let s = Arc::make_mut(&mut self.now).remove(k).expect("there");
            self.now_slots -= n_slots(&s);
        }
    }

    /// The same picture starts again: this transmission's soft bits join the earlier
    /// ones (summed per codeword and version, kept as int8 again).
    pub fn next_transmission(&mut self) {
        let now = std::mem::take(&mut self.now);
        self.now_slots = 0;
        if now.is_empty() {
            return;
        }
        let earlier = Arc::make_mut(&mut self.earlier);
        for (k, slots) in now.iter() {
            for (rv, s) in slots.iter().enumerate() {
                let Some(s) = s else { continue };
                match earlier.get_mut(k).and_then(|e| e[rv].as_mut()) {
                    Some(e) => {
                        let mut sum = vec![0.0; s.q.len()];
                        s.add_to(&mut sum);
                        e.add_to(&mut sum);
                        *e = Soft::of(&sum);
                    }
                    None if self.earlier_slots >= MAX_CODEWORDS => {}
                    // (moved as it is: quantizing it again would only add error)
                    None => {
                        earlier.entry(k.clone()).or_default()[rv] = Some(s.clone());
                        self.earlier_slots += 1;
                    }
                }
            }
        }
    }

    /// Forget everything (RxMemory, over the memory bound).
    pub fn clear(&mut self) {
        *self = ChaseStore::default();
    }
}

/// The weight of a block's soft bits: its SNR estimate, linear, by the received power, the
/// median |H|^2 of its carriers (module comment; the median, not the mean: what the soft bits
/// were scaled to). None = no estimate: such a block is neither kept nor combined.
pub fn weight(snr_db: Option<f64>, channel: &[Complex64]) -> Option<f64> {
    let snr = 10f64.powf(snr_db.filter(|s| s.is_finite())?.clamp(-30.0, 60.0) / 10.0);
    // (0 = a carrier without a pilot in this block)
    let mut power: Vec<f64> = channel.iter().map(|c| c.norm_sqr()).filter(|&p| p > 0.0).collect();
    power.sort_by(f64::total_cmp);
    power.get(power.len() / 2).map(|p| snr / p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(block: i64) -> Key {
        Key { modem: "narrow-qpsk".into(), fec: "nr12", depth: 8, round: 0, block, codeword: 3 }
    }

    #[test]
    fn int8_keeps_the_values_within_a_step() {
        let x: Vec<f64> = (0..ldpc::N).map(|i| ((i * 37 % 101) as f64 - 50.0) * 0.1).collect();
        let s = Soft::of(&x);
        let mut y = vec![0.0; x.len()];
        s.add_to(&mut y);
        for (a, b) in x.iter().zip(&y) {
            assert!((a - b).abs() <= s.scale / 2.0 + 1e-12, "{a} {b}");
        }
    }

    /// key(1)'s earlier soft bits, every version added up: (mask, values)
    fn summed(c: &ChaseStore) -> (u8, Vec<f64>) {
        let mut out = vec![0.0; ldpc::N];
        let mask = c.add_earlier(&key(1), |_, v| out.iter_mut().zip(v).for_each(|(o, v)| *o += v));
        (mask, out)
    }

    #[test]
    fn only_earlier_transmissions_are_added() {
        let mut c = ChaseStore::default();
        let x = vec![1.0; ldpc::N];
        c.record(key(1), 0, &x);
        assert_eq!(summed(&c).0, 0, "this transmission's own copy must not be added");
        c.record(key(1), 0, &x); // the second pass over the same audio replaces, not adds
        assert_eq!(c.len(), 1);
        c.next_transmission();
        let (mask, out) = summed(&c);
        assert_eq!(mask, 1);
        assert!((out[0] - 1.0).abs() < 0.01, "{}", out[0]);
        // a second transmission sums with the first
        c.record(key(1), 0, &x);
        c.next_transmission();
        let (_, out) = summed(&c);
        // (the sum is quantized once: within half a step, 4 / 127 of its rms)
        assert!((out[0] - 2.0).abs() < 2.0 * 4.0 / 127.0 + 0.02, "{}", out[0]);
        c.decoded(&key(1));
        assert!(c.is_empty());
    }

    /// Another redundancy version of the same codeword gets its own slot: both come back,
    /// each once, with its version.
    #[test]
    fn versions_kept_apart() {
        let mut c = ChaseStore::default();
        c.record(key(1), 0, &vec![1.0; ldpc::N]);
        c.next_transmission();
        c.record(key(1), 2, &vec![-2.0; ldpc::N]);
        c.next_transmission();
        assert_eq!(c.len(), 2);
        let mut got = vec![];
        let mask = c.add_earlier(&key(1), |rv, v| got.push((rv, v[0])));
        assert_eq!(mask, 0b101);
        assert_eq!(got.len(), 2);
        assert!(got[0].0 == 0 && (got[0].1 - 1.0).abs() < 0.01 && got[1].0 == 2 && (got[1].1 + 2.0).abs() < 0.02, "{got:?}");
        c.decoded(&key(1));
        assert!(c.is_empty());
    }

    #[test]
    fn bounded() {
        let mut c = ChaseStore::default();
        let x = vec![1.0; ldpc::N];
        for b in 0..MAX_CODEWORDS as i64 + 10 {
            c.record(key(b), 0, &x);
        }
        assert_eq!(c.len(), MAX_CODEWORDS);
        c.next_transmission();
        assert_eq!(c.len(), MAX_CODEWORDS);
    }

    #[test]
    fn weights() {
        let h = |a: f64| vec![Complex64::new(0.0, 0.0), Complex64::new(a, 0.0), Complex64::new(0.0, a), Complex64::new(9.0 * a, 0.0)];
        assert_eq!(weight(None, &h(1.0)), None);
        assert_eq!(weight(Some(f64::NAN), &h(1.0)), None);
        assert_eq!(weight(Some(10.0), &[]), None);
        assert!((weight(Some(10.0), &h(1.0)).unwrap() - 10.0).abs() < 1e-9);
        // received 20 dB louder: soft bits 100 times larger, the weight 100 times smaller
        assert!((weight(Some(10.0), &h(10.0)).unwrap() - 0.1).abs() < 1e-9);
    }
}
