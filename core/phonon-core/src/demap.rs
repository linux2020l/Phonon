//! QAM / PAM demapping (Python: `modem_ofdm._soft_demap_cfg` / `_demap_cfg`).
//!
//! A square QAM point is two PAM values (I and Q), each a level of a Gray-coded table
//! (`levels[i]` carries the bits `gray[i][0..nbits]`, MSB first). The tables come from the
//! caller (data-driven: MODULATIONS in modem_ofdm.py), so every modulation, present or
//! future, goes through the same two functions.
//!
//! Soft bits are max-log LLRs (positive = bit 0): per axis value x and bit j,
//! min over levels with bit j = 1 of (x - level)^2  minus  the same over bit j = 0,
//! times the point's weight. The same float operations as the numpy reference, so the
//! results were identical bit for bit (compared until 2026-12-04, tag python-reference-last).

/// One axis table: the levels and their Gray bits (`gray[i * nbits + j]` = bit j of level i).
pub struct Pam<'a> {
    pub levels: &'a [f64],
    pub gray: &'a [u8],
    pub nbits: usize,
}

/// Min over a SORTED set of levels of fl((x - l)^2), exactly as the brute-force minimum:
/// fl(x - l) never increases with l, so |fl(x - l)| is smallest at one of the two levels
/// around x, and squaring keeps that order. So two candidates instead of all levels, and
/// the same float value as the reference's min over all of them.
fn min_d2(sorted: &[f64], x: f64) -> f64 {
    let i = sorted.partition_point(|&l| l <= x); // first level > x
    let mut best = f64::INFINITY;
    for &l in &sorted[i.saturating_sub(1)..(i + 1).min(sorted.len())] {
        let d = x - l;
        best = best.min(d * d);
    }
    best
}

/// LLRs for `n` points: `axes` = 1 (BPSK: the real part only) or 2 (I and Q) slices of the
/// values, already divided by the constellation's scale. Output order as the reference:
/// point after point, for each point axis I's bits then axis Q's bits.
pub fn soft_demap(axes: &[&[f64]], w: &[f64], pam: &Pam, out: &mut [f64]) {
    let n = w.len();
    let per_point = axes.len() * pam.nbits;
    assert_eq!(out.len(), n * per_point, "output size");
    // For every bit: the levels where it is 1 and where it is 0, sorted.
    let subsets: Vec<(Vec<f64>, Vec<f64>)> = (0..pam.nbits)
        .map(|j| {
            let pick = |b: u8| {
                let mut v: Vec<f64> = pam.levels.iter().enumerate()
                    .filter(|(li, _)| pam.gray[li * pam.nbits + j] == b)
                    .map(|(_, &l)| l)
                    .collect();
                v.sort_by(|a, b| a.total_cmp(b));
                v
            };
            (pick(1), pick(0))
        })
        .collect();
    for i in 0..n {
        for (a, x) in axes.iter().enumerate() {
            let x = x[i];
            for (j, (ones, zeros)) in subsets.iter().enumerate() {
                out[i * per_point + a * pam.nbits + j] = (min_d2(ones, x) - min_d2(zeros, x)) * w[i];
            }
        }
    }
}

/// Hard decisions: the nearest level on each axis -> its Gray bits (the first level on a
/// tie, as numpy's argmin). Same output order as [`soft_demap`].
pub fn hard_demap(axes: &[&[f64]], pam: &Pam, out: &mut [u8]) {
    let n = axes[0].len();
    let per_point = axes.len() * pam.nbits;
    assert_eq!(out.len(), n * per_point, "output size");
    for i in 0..n {
        for (a, x) in axes.iter().enumerate() {
            let x = x[i];
            let mut best = 0;
            let mut best_d = f64::INFINITY;
            for (li, &l) in pam.levels.iter().enumerate() {
                let d = (x - l).abs();
                if d < best_d {
                    best = li;
                    best_d = d;
                }
            }
            for j in 0..pam.nbits {
                out[i * per_point + a * pam.nbits + j] = pam.gray[best * pam.nbits + j];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qpsk_axis() {
        // _PAM2: level +1 = bit 0, -1 = bit 1
        let pam = Pam { levels: &[1.0, -1.0], gray: &[0, 1], nbits: 1 };
        let mut out = [0.0; 2];
        soft_demap(&[&[0.5, -2.0]], &[1.0, 2.0], &pam, &mut out);
        // x = 0.5: (0.5+1)^2 - (0.5-1)^2 = 2.0 (positive = bit 0)
        assert_eq!(out, [2.0, -16.0]);
        let mut hard = [9u8; 2];
        hard_demap(&[&[0.5, -2.0]], &pam, &mut hard);
        assert_eq!(hard, [0, 1]);
    }
}
