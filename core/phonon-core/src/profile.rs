//! Stage timers of the receiver (stability plan B0: where does the time go, before any
//! speed work). Off unless the environment has PHONON_PROFILE=1; off, a timer is one
//! check of a flag read once, and nothing is measured.
//!
//! Every stage adds the wall time of each of its calls, on whatever thread it runs (the
//! second pass and the post-processing have their own threads, the LDPC decoder splits a
//! block over all cores), so the sums are CPU-like time, not elapsed time. Stages nest:
//! a container (a band's feed, the second pass, the post-processing, the clock search,
//! a retry) includes the leaf stages called inside it (demodulation, LDPC, echo, ...).
//! LDPC codewords are also counted one by one: decoded or not, iterations, time.
//!
//! Nothing here changes what the receiver does.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

#[derive(Clone, Copy, Debug)]
pub enum Stage {
    // containers
    FeedAudible,
    FeedUltra,
    SecondPass,
    Post,
    ClockSearch,
    Retry,
    Analog,
    /// the M-FSK listener (stream_mfsk.rs: its Costas search and its decodes)
    FeedMfsk,
    // leaves
    Front,
    Search,
    Header,
    Demod,
    Ldpc,
    Echo,
    Fountain,
    // the M-FSK decode of one candidate (mfsk.rs try_frame), inside FeedMfsk
    MfskRefine,
    MfskTrack,
    MfskSoft,
    MfskLdpc,
    MfskEcho,
}

const N: usize = 20;
pub const NAMES: [&str; N] = ["feed audible band", "feed ultra band", "second pass (thread)", "post-processing (thread)",
                              "clock search", "retry", "analog picture", "feed M-FSK (search + decodes)", "front end (dewarp / shift down)",
                              "preamble search", "header", "demodulation (FFT, equaliser, demap)",
                              "LDPC (per block, wall)", "echo canceller", "fountain (add + solve)",
                              "M-FSK refine (Costas arrays)", "M-FSK Doppler tracker", "M-FSK soft bits",
                              "M-FSK LDPC", "M-FSK sequence estimator"];
pub const CONTAINERS: usize = 8;

#[allow(clippy::declare_interior_mutable_const)]
const ZERO: AtomicU64 = AtomicU64::new(0);
static NS: [AtomicU64; N] = [ZERO; N];
static CALLS: [AtomicU64; N] = [ZERO; N];
/// LDPC codewords: [decoded, failed] x [count, iterations, ns]
static CW: [[AtomicU64; 3]; 2] = [[ZERO; 3], [ZERO; 3]];

pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("PHONON_PROFILE").is_ok_and(|v| v != "0" && !v.is_empty()))
}

/// Times its stage until dropped.
pub struct Span(Option<(Stage, Instant)>);

pub fn span(s: Stage) -> Span {
    Span(on().then(|| (s, Instant::now())))
}

impl Drop for Span {
    fn drop(&mut self) {
        if let Some((s, t)) = self.0 {
            NS[s as usize].fetch_add(t.elapsed().as_nanos() as u64, Ordering::Relaxed);
            CALLS[s as usize].fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// One decoded (or failed) codeword: its iterations and decoding time.
pub fn codeword_ns(decoded: bool, iterations: u32, ns: u64) {
    let c = &CW[usize::from(!decoded)];
    c[0].fetch_add(1, Ordering::Relaxed);
    c[1].fetch_add(iterations as u64, Ordering::Relaxed);
    c[2].fetch_add(ns, Ordering::Relaxed);
}

/// Everything measured so far: (name, seconds, calls) per stage, then the codewords
/// [decoded, failed] as (count, iterations, seconds).
pub struct Report {
    pub stages: Vec<(&'static str, f64, u64)>,
    pub codewords: [(u64, u64, f64); 2],
    /// decoded codewords by the iteration they decoded at (0 ..= 50)
    pub decoded_at: Vec<u64>,
    /// per stop rule: (name, decoded codewords it would have lost, iterations it would
    /// have run in all, iterations run now in all)
    pub rules: Vec<(String, u64, u64, u64)>,
    /// B1a: per code (its number of checks) and iteration T of [`AT`]: the most
    /// unsatisfied checks after T among codewords that decoded LATER than T, and the
    /// failed codewords by their percentage of unsatisfied checks after T (0 ..= 100)
    pub at: Vec<(usize, u32, u64, Vec<u64>)>,
    /// B1a: failed codewords and iterations run in all, per code (checks, failed, iterations)
    pub per_code: Vec<(usize, u64, u64)>,
    /// B1a: decodes of an input decoded before: [decoded, failed] x [count, iterations]
    pub repeats: [[u64; 2]; 2],
}

pub fn report() -> Report {
    let stages = (0..N).map(|i| (NAMES[i], NS[i].load(Ordering::Relaxed) as f64 / 1e9, CALLS[i].load(Ordering::Relaxed)))
        .collect();
    let cw = |k: usize| (CW[k][0].load(Ordering::Relaxed), CW[k][1].load(Ordering::Relaxed),
                         CW[k][2].load(Ordering::Relaxed) as f64 / 1e9);
    let now = RULE_NOW.load(Ordering::Relaxed);
    let rules = rule_names().into_iter().enumerate()
        .map(|(i, n)| (n, RULE_LOST[i].load(Ordering::Relaxed), RULE_ITERS[i].load(Ordering::Relaxed), now))
        .collect();
    let mut at = Vec::new();
    let mut per_code = Vec::new();
    for (c, &checks) in CODE_CHECKS.iter().enumerate() {
        per_code.push((checks, CODE_FAILED[c].load(Ordering::Relaxed), CODE_ITERS[c].load(Ordering::Relaxed)));
        for (t, &it) in AT.iter().enumerate() {
            let hist = AT_FAILED[c][t].iter().map(|h| h.load(Ordering::Relaxed)).collect();
            at.push((checks, it, AT_DECODED_MAX[c][t].load(Ordering::Relaxed), hist));
        }
    }
    Report { stages, codewords: [cw(0), cw(1)], decoded_at: HIST.iter().map(|h| h.load(Ordering::Relaxed)).collect(),
             rules, at, per_code,
             repeats: [0, 1].map(|k| [0, 1].map(|j| REPEAT[k][j].load(Ordering::Relaxed))) }
}

// --- LDPC early-stop candidates (stability plan B1: measured before one is chosen) ------

/// "cap C": at most C iterations. "stall W": stop when the fewest unsatisfied checks
/// seen so far has not fallen for W iterations in a row.
const CAPS: [u32; 6] = [10, 15, 20, 25, 30, 40];
const STALLS: [u32; 7] = [3, 4, 5, 6, 8, 10, 15];
/// "frac T F": stop after iteration T if more than F of the checks are still unsatisfied
const FRACS: [(u32, f64); 12] = [(5, 0.1), (5, 0.2), (5, 0.3), (10, 0.05), (10, 0.1), (10, 0.2), (15, 0.05), (15, 0.1),
                                 (20, 0.03), (20, 0.05), (20, 0.1), (30, 0.03)];
/// "ratio T R": stop after iteration T if more than R x the checks unsatisfied at the start remain
const RATIOS: [(u32, f64); 6] = [(10, 0.5), (10, 0.8), (20, 0.3), (20, 0.5), (30, 0.2), (30, 0.3)];
const RULES: usize = CAPS.len() + STALLS.len() + FRACS.len() + RATIOS.len();
static HIST: [AtomicU64; 51] = [ZERO; 51];
static RULE_LOST: [AtomicU64; RULES] = [ZERO; RULES];
static RULE_ITERS: [AtomicU64; RULES] = [ZERO; RULES];
static RULE_NOW: AtomicU64 = ZERO;

// B1a: thresholds by iteration, per code. The codes by their number of checks (N - K).
const CODE_CHECKS: [usize; 3] = [256, 680, 1024];
/// the iterations a threshold is looked at after
/// (0 = before the first iteration: the hard decisions of the channel LLRs)
const AT: [u32; 12] = [0, 1, 2, 3, 4, 5, 6, 8, 10, 15, 20, 30];
#[allow(clippy::declare_interior_mutable_const)]
const ZERO_101: [AtomicU64; 101] = [ZERO; 101];
#[allow(clippy::declare_interior_mutable_const)]
const ZERO_AT: [AtomicU64; AT.len()] = [ZERO; AT.len()];
#[allow(clippy::declare_interior_mutable_const)]
const ZERO_AT_HIST: [[AtomicU64; 101]; AT.len()] = [ZERO_101; AT.len()];
static AT_DECODED_MAX: [[AtomicU64; AT.len()]; 3] = [ZERO_AT; 3];
static AT_FAILED: [[[AtomicU64; 101]; AT.len()]; 3] = [ZERO_AT_HIST; 3];
static CODE_FAILED: [AtomicU64; 3] = [ZERO; 3];
static CODE_ITERS: [AtomicU64; 3] = [ZERO; 3];
/// inputs seen before (hashes) and the decodes of an input seen before: [decoded, failed]
/// x [count, iterations]
static SEEN: std::sync::Mutex<Option<std::collections::HashSet<u64>>> = std::sync::Mutex::new(None);
static REPEAT: [[AtomicU64; 2]; 2] = [[ZERO; 2], [ZERO; 2]];

/// A hash of the decoder's exact input (B1a: is the very same codeword decoded again?).
pub fn ldpc_input(llr: &[f64]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    llr.iter().for_each(|l| l.to_bits().hash(&mut h));
    h.finish()
}

fn rule_names() -> Vec<String> {
    CAPS.iter().map(|c| format!("cap {c}")).chain(STALLS.iter().map(|w| format!("stall {w}")))
        .chain(FRACS.iter().map(|(t, f)| format!("frac {t} {f}")))
        .chain(RATIOS.iter().map(|(t, r)| format!("ratio {t} {r}"))).collect()
}

/// One codeword's trace: unsatisfied checks before the first iteration and after each
/// (0 last if it decoded, at iteration `decoded`); what each rule would have done.
pub fn ldpc_trace(weights: &[u32], decoded: Option<u32>, checks: usize, input: u64) {
    let ran = decoded.unwrap_or((weights.len() - 1) as u32);
    if let Some(d) = decoded {
        HIST[d as usize].fetch_add(1, Ordering::Relaxed);
    }
    RULE_NOW.fetch_add(ran as u64, Ordering::Relaxed);
    {
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        if !seen.get_or_insert_with(Default::default).insert(input) {
            let k = usize::from(decoded.is_none());
            REPEAT[k][0].fetch_add(1, Ordering::Relaxed);
            REPEAT[k][1].fetch_add(ran as u64, Ordering::Relaxed);
        }
    }
    if let Some(c) = CODE_CHECKS.iter().position(|&m| m == checks) {
        CODE_ITERS[c].fetch_add(ran as u64, Ordering::Relaxed);
        if decoded.is_none() {
            CODE_FAILED[c].fetch_add(1, Ordering::Relaxed);
        }
        for (t, &it) in AT.iter().enumerate() {
            // the weight after iteration `it`: only codewords still running then count
            let Some(&u) = weights.get(it as usize).filter(|&&u| u > 0) else { continue };
            match decoded {
                Some(_) => {
                    AT_DECODED_MAX[c][t].fetch_max(u as u64, Ordering::Relaxed);
                }
                None => {
                    AT_FAILED[c][t][(100 * u as usize / checks).min(100)].fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }
    let mut stops: Vec<u32> = CAPS.to_vec();
    for &w in &STALLS {
        // the iteration the rule stops after (it never stops at a success: that is checked first)
        let (mut best, mut since, mut stop) = (weights[0], 0u32, u32::MAX);
        for (it, &u) in weights.iter().enumerate().skip(1) {
            if u == 0 {
                break;
            }
            if u < best {
                best = u;
                since = 0;
            } else {
                since += 1;
                if since >= w {
                    stop = it as u32;
                    break;
                }
            }
        }
        stops.push(stop);
    }
    // a threshold rule looks at the weight after iteration T (a codeword that decoded by
    // then is never stopped: its trace ends before T)
    let at = |t: u32| weights.get(t as usize).copied();
    for &(t, f) in &FRACS {
        stops.push(if at(t).is_some_and(|u| u as f64 > f * checks as f64) { t } else { u32::MAX });
    }
    for &(t, r) in &RATIOS {
        stops.push(if at(t).is_some_and(|u| u as f64 > r * weights[0] as f64) { t } else { u32::MAX });
    }
    for (i, &s) in stops.iter().enumerate() {
        if decoded.is_some_and(|d| d > s) {
            RULE_LOST[i].fetch_add(1, Ordering::Relaxed);
        }
        RULE_ITERS[i].fetch_add(ran.min(s) as u64, Ordering::Relaxed);
    }
}
