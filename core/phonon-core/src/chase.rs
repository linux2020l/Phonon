//! Chase combining (DECISIONS D5): the soft bits of a codeword that failed are kept, and
//! when the same picture is sent again its copy of the codeword is decoded with the kept
//! soft bits added. Receiver behaviour only: nothing on air changes.
//!
//! Why it works: the transmitter is deterministic, so one (picture, round, modem, FEC,
//! depth, block, codeword) is the same 2040 bits in every transmission. Two noisy copies
//! summed are one copy with twice the signal energy: +3 dB at the threshold in theory,
//! +2.5..2.9 dB measured for two copies and +3.9..4.4 dB for three (loss_budget chase,
//! AWGN, narrow bpsk..64qam). Taking only the codewords that decoded in some copy (what
//! the receiver did before) gained 0.2..0.3 dB.
//!
//! Three rules, each from a measurement or a trap:
//! - Weight by SNR. The demodulator scales each block's soft bits to its own channel
//!   (ofdm_rx: weights relative to the median), so every copy would weigh the same and a
//!   faded copy would add as much noise as a good one adds signal. A copy 6 dB weaker
//!   made two copies 1.3 dB WORSE than one; weighted by the demodulator's SNR estimate
//!   it gained 0.67 dB (the true SNR: 0.75). So the kept value is soft bits x SNR (linear).
//! - Only earlier transmissions. The second pass, the retries and the stream receiver's
//!   post-processing read the same audio again: the same noise, which summed would look
//!   like signal. A transmission's soft bits go into `now` and are used only from the
//!   next transmission on (`next_transmission`, called by RxMemory when the same picture
//!   starts again).
//! - Bounded memory (RULES 1). A kept codeword is 2040 int8 values and one scale (int8
//!   cost <= 0.04 dB in loss_budget); at most MAX_CODEWORDS in all pictures together
//!   (RxMemory drops the oldest picture's first) and per picture.
//!
//! A wrong key cannot make wrong data: a sum of two different codewords fails to decode
//! or gives a packet whose CRC fails (RxState::codeword_usable).

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::ldpc;

/// The memory for kept soft bits, all pictures together: 16 MB.
pub const MAX_BYTES: usize = 16 << 20;
/// ... in codewords (one = ldpc::N int8 values).
pub const MAX_CODEWORDS: usize = MAX_BYTES / ldpc::N;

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

/// The kept soft bits of one picture. Clone is cheap (the maps are shared until one copy
/// changes: the stream receiver's post-processing works on a copy of the state).
#[derive(Debug, Clone, Default)]
pub struct ChaseStore {
    /// summed over the earlier transmissions: what decoding may add
    earlier: Arc<BTreeMap<Key, Soft>>,
    /// this transmission's codewords still lost, weighted: never added in this one
    now: Arc<BTreeMap<Key, Soft>>,
}

impl ChaseStore {
    /// Codewords kept (both maps).
    pub fn len(&self) -> usize {
        self.earlier.len() + self.now.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Anything from an earlier transmission (else decoding has nothing to add).
    pub fn has_earlier(&self) -> bool {
        !self.earlier.is_empty()
    }

    /// Adds the earlier transmissions' sum for `k` to `out` (one codeword, weighted);
    /// false = nothing kept for it.
    pub fn add_earlier(&self, k: &Key, out: &mut [f64]) -> bool {
        match self.earlier.get(k) {
            Some(s) => {
                s.add_to(out);
                true
            }
            None => false,
        }
    }

    pub fn knows_earlier(&self, k: &Key) -> bool {
        self.earlier.contains_key(k)
    }

    /// This transmission's soft bits of a codeword still lost, already weighted (replaces
    /// an earlier record of this transmission: a second pass over the same audio is not a
    /// new copy). Not kept when the picture's store is full, unless the codeword is
    /// already kept from an earlier transmission (its sum improves in place).
    pub fn record(&mut self, k: Key, weighted: &[f64]) {
        let full = self.earlier.len() + self.now.len() >= MAX_CODEWORDS;
        if full && !self.now.contains_key(&k) && !self.earlier.contains_key(&k) {
            return;
        }
        Arc::make_mut(&mut self.now).insert(k, Soft::of(weighted));
    }

    /// The codeword decoded: nothing more to keep for it.
    pub fn decoded(&mut self, k: &Key) {
        if self.earlier.contains_key(k) {
            Arc::make_mut(&mut self.earlier).remove(k);
        }
        if self.now.contains_key(k) {
            Arc::make_mut(&mut self.now).remove(k);
        }
    }

    /// The same picture starts again: this transmission's soft bits join the earlier
    /// ones (summed per codeword, kept as int8 again).
    pub fn next_transmission(&mut self) {
        let now = std::mem::take(&mut self.now);
        if now.is_empty() {
            return;
        }
        let earlier = Arc::make_mut(&mut self.earlier);
        for (k, s) in now.iter() {
            match earlier.get(k) {
                Some(e) => {
                    let mut sum = vec![0.0; s.q.len()];
                    s.add_to(&mut sum);
                    e.add_to(&mut sum);
                    earlier.insert(k.clone(), Soft::of(&sum));
                }
                None if earlier.len() >= MAX_CODEWORDS => {}
                // (moved as it is: quantizing it again would only add error)
                None => {
                    earlier.insert(k.clone(), s.clone());
                }
            }
        }
    }

    /// Forget everything (RxMemory, over the memory bound).
    pub fn clear(&mut self) {
        *self = ChaseStore::default();
    }
}

/// The weight of a block's soft bits: its SNR estimate, linear (module comment). None =
/// no estimate: such a block is neither kept nor combined.
pub fn weight(snr_db: Option<f64>) -> Option<f64> {
    snr_db.filter(|s| s.is_finite()).map(|s| 10f64.powf(s.clamp(-30.0, 60.0) / 10.0))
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

    #[test]
    fn only_earlier_transmissions_are_added() {
        let mut c = ChaseStore::default();
        let x = vec![1.0; ldpc::N];
        c.record(key(1), &x);
        let mut out = vec![0.0; ldpc::N];
        assert!(!c.add_earlier(&key(1), &mut out), "this transmission's own copy must not be added");
        c.record(key(1), &x); // the second pass over the same audio replaces, not adds
        c.next_transmission();
        assert!(c.add_earlier(&key(1), &mut out));
        assert!((out[0] - 1.0).abs() < 0.01, "{}", out[0]);
        // a second transmission sums with the first
        c.record(key(1), &x);
        c.next_transmission();
        let mut out = vec![0.0; ldpc::N];
        c.add_earlier(&key(1), &mut out);
        // (the sum is quantized once: within half a step, 4 / 127 of its rms)
        assert!((out[0] - 2.0).abs() < 2.0 * 4.0 / 127.0 + 0.02, "{}", out[0]);
        c.decoded(&key(1));
        assert!(c.is_empty());
    }

    #[test]
    fn bounded() {
        let mut c = ChaseStore::default();
        let x = vec![1.0; ldpc::N];
        for b in 0..MAX_CODEWORDS as i64 + 10 {
            c.record(key(b), &x);
        }
        assert_eq!(c.len(), MAX_CODEWORDS);
        c.next_transmission();
        assert_eq!(c.len(), MAX_CODEWORDS);
    }

    #[test]
    fn weights() {
        assert_eq!(weight(None), None);
        assert_eq!(weight(Some(f64::NAN)), None);
        assert!((weight(Some(10.0)).unwrap() - 10.0).abs() < 1e-9);
    }
}
