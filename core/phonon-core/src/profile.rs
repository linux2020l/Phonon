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
    // leaves
    Front,
    Search,
    Header,
    Demod,
    Ldpc,
    Echo,
    Fountain,
}

const N: usize = 14;
pub const NAMES: [&str; N] = ["feed audible band", "feed ultra band", "second pass (thread)", "post-processing (thread)",
                              "clock search", "retry", "analog picture", "front end (dewarp / shift down)",
                              "preamble search", "header", "demodulation (FFT, equaliser, demap)",
                              "LDPC (per block, wall)", "echo canceller", "fountain (add + solve)"];
pub const CONTAINERS: usize = 7;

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

/// When a codeword's decoding started (None: not profiling).
pub fn codeword_start() -> Option<Instant> {
    on().then(Instant::now)
}

pub fn codeword_end(t: Option<Instant>, decoded: bool, iterations: u32) {
    if let Some(t) = t {
        let c = &CW[usize::from(!decoded)];
        c[0].fetch_add(1, Ordering::Relaxed);
        c[1].fetch_add(iterations as u64, Ordering::Relaxed);
        c[2].fetch_add(t.elapsed().as_nanos() as u64, Ordering::Relaxed);
    }
}

/// Everything measured so far: (name, seconds, calls) per stage, then the codewords
/// [decoded, failed] as (count, iterations, seconds).
pub struct Report {
    pub stages: Vec<(&'static str, f64, u64)>,
    pub codewords: [(u64, u64, f64); 2],
}

pub fn report() -> Report {
    let stages = (0..N).map(|i| (NAMES[i], NS[i].load(Ordering::Relaxed) as f64 / 1e9, CALLS[i].load(Ordering::Relaxed)))
        .collect();
    let cw = |k: usize| (CW[k][0].load(Ordering::Relaxed), CW[k][1].load(Ordering::Relaxed),
                         CW[k][2].load(Ordering::Relaxed) as f64 / 1e9);
    Report { stages, codewords: [cw(0), cw(1)] }
}
