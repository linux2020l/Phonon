//! fec-lab: how far is each candidate LDPC code from the limit, with which decoder, at
//! what CPU cost (DESIGN E39, step 1 of "a stronger error-correcting code").
//!
//! Every code is reduced to the same thing: a parity-check matrix H (a list of checks,
//! each a list of codeword bits) plus, per codeword bit, what the receiver gets for it:
//!   Tx        sent over the channel;
//!   Punctured part of the code but never sent (5G NR's first 2Z bits, AR4JA's last M,
//!             5G parity beyond the transmitted length): the decoder starts it at LLR 0;
//!   Known     a filler bit (5G NR shortening): known to be 0, LLR +BIG.
//! The rate is the message bits K over the SENT bits, as on air.
//!
//! Why the all-zero codeword: the codes are linear and the channels (BPSK + AWGN,
//! Rayleigh fading with known gain, erasures) and the decoders are symmetric, so the
//! error rate does not depend on which codeword is sent. Sending zeros needs no encoder
//! for the standard codes. Our own code is ALSO run through phonon-core's real encoder
//! and SIMD decoder with random messages ("core"): it must agree with "nms" on our code,
//! which checks this shortcut and the generic decoder at once.
//!
//! Decoders (all stop as soon as every check holds):
//!   nms    layered normalized min-sum, factor 0.8, f32: phonon-core's algorithm,
//!          written again here for any H (one codeword at a time, no SIMD);
//!   bp     layered sum-product (exact belief propagation, f64): ldpc-toolbox HLPhif64;
//!   core   phonon-core's own decoder (our code only), random messages.
//! The iteration cap is part of the decoder name: nms50, bp50, bp200, core50.
//!
//! The result per (code, channel, decoder): the Es/N0 where the codeword error rate
//! (FER) crosses 1e-2, found on a 0.25 dB grid and interpolated on log FER, and its gap
//! to the channel's capacity limit for that rate (BPSK input). The gap is the fair
//! number across codes of slightly different rates.
//!
//!     cargo run --release -- quick            (~2 min: fewer frames, AWGN only)
//!     cargo run --release -- full             (~25-30 min on 16 threads: 3 channels)
//!     cargo run --release -- factors          (min-sum factor sweep, AWGN + Rayleigh)
//!     cargo run --release -- core             (phonon-core's 5G NR codes: = E39's nr5g?)
//!     cargo run --release -- long             (5G NR at 8160 bits, DVB-S2 short 16200)
//!     cargo run --release -- full wifi        (only the codes whose name has "wifi")
//!     cargo run --release -- check            (H dimensions; Wi-Fi H vs its encoder)
//!     cargo run --release -- harq             (repeats: chase vs IR-HARQ redundancy versions)
//!     cargo run --release -- short            (short 5G NR codewords for short texts, ROADMAP)
//!     cargo run --release -- export K N OUT   (a 5G NR code's H as JSON, for Python experiments)

use std::time::Instant;

use ldpc_toolbox::codes::dvbs2;
use ldpc_toolbox::codes::ccsds::{AR4JACode, AR4JAInfoSize, AR4JARate};
use ldpc_toolbox::codes::nr5g::{BaseGraph, LiftingSize};
use ldpc_toolbox::decoder::factory::{DecoderFactory, DecoderImplementation};
use ldpc_toolbox::decoder::LdpcDecoder;
use ldpc_toolbox::sparse::SparseMatrix;
use phonon_core::channel::Rng;
use phonon_core::ldpc;

/// The LLR of a known (filler) bit: large, but finite so that no decoder meets inf - inf.
const BIG: f64 = 50.0;
/// The LLR of a bit the receiver knows nothing about (punctured, erased). Not 0: with
/// the all-zero codeword a decoder that reads 0 as "bit 0" would guess every such bit
/// right for free. A tiny value of random sign is an honest coin flip that changes no
/// message of any size.
const UNKNOWN: f64 = 1e-6;
/// The FER the threshold is read at.
const TARGET_FER: f64 = 1e-2;

#[derive(Clone, Copy, PartialEq)]
enum Bit {
    Tx,
    Punctured,
    Known,
}

struct LabCode {
    name: String,
    /// message bits
    k: usize,
    /// checks: the codeword bits of each one
    checks: Vec<Vec<u32>>,
    bits: Vec<Bit>,
    /// sent bits (the Tx ones)
    n_tx: usize,
    /// phonon-core's code (its FEC name), for the "core" decoder
    ours: Option<&'static str>,
    /// column blocks of a quasi-cyclic code (5G NR), else 0
    col_blocks: usize,
}

impl LabCode {
    fn new(name: &str, k: usize, checks: Vec<Vec<u32>>, bits: Vec<Bit>, ours: Option<&'static str>) -> LabCode {
        let n_tx = bits.iter().filter(|&&b| b == Bit::Tx).count();
        LabCode { name: name.into(), k, checks, bits, n_tx, ours, col_blocks: 0 }
    }
    fn n(&self) -> usize {
        self.bits.len()
    }
    fn rate(&self) -> f64 {
        self.k as f64 / self.n_tx as f64
    }
    fn edges(&self) -> usize {
        self.checks.iter().map(Vec::len).sum()
    }
    fn sparse(&self) -> SparseMatrix {
        let mut h = SparseMatrix::new(self.checks.len(), self.n());
        for (c, vars) in self.checks.iter().enumerate() {
            for &v in vars {
                h.insert(c, v as usize);
            }
        }
        h
    }
}

fn checks_of(h: &SparseMatrix) -> Vec<Vec<u32>> {
    (0..h.num_rows()).map(|r| h.iter_row(r).map(|&c| c as u32).collect()).collect()
}

// ---------------------------------------------------------------- the candidates

/// Ours: the regular codes (received only since DECISIONS D1 took 5G NR), N = 2040,
/// all bits sent.
fn ours(k: usize) -> LabCode {
    let fec = ldpc::NAMES[3..].iter().copied().find(|&f| ldpc::k_of(f) == Some(k)).expect("one of our K");
    let code = ldpc::code_of(fec).unwrap();
    let m = ldpc::N - k;
    let mut checks = vec![Vec::new(); m];
    for (&c, &v) in code.chk.iter().zip(&code.var) {
        checks[c as usize].push(v);
    }
    LabCode::new(&format!("ours-{k}"), k, checks, vec![Bit::Tx; ldpc::N], Some(fec))
}

/// phonon-core's 5G NR code `fec` (ldpc_nr.rs) as the core builds it: its H, its sent
/// columns; fillers known, the rest punctured.
/// The core's 5G NR codes: the packet codes and the short block's.
fn core_tables() -> Vec<&'static phonon_core::ldpc_nr::NrCode> {
    phonon_core::ldpc_nr::CODES.into_iter().chain([&phonon_core::ldpc_nr::SHORT192]).collect()
}

fn core_code(fec: &str) -> &'static ldpc::Code {
    ldpc::code_of(fec).unwrap_or_else(ldpc::short_code)
}

fn core_nr(fec: &'static str) -> LabCode {
    let c = core_code(fec);
    let t = core_tables().into_iter().find(|t| t.fec == fec).unwrap();
    let mut checks = vec![Vec::new(); *c.chk.iter().max().unwrap() as usize + 1];
    for (&ch, &v) in c.chk.iter().zip(&c.var) {
        checks[ch as usize].push(v);
    }
    let mut bits = vec![Bit::Punctured; c.n];
    for b in bits.iter_mut().take(t.kb * t.z).skip(c.k) {
        *b = Bit::Known;
    }
    for &col in &c.sent {
        bits[col as usize] = Bit::Tx;
    }
    let mut lc = LabCode::new(&format!("core-{fec}"), c.k, checks, bits, Some(fec));
    lc.col_blocks = t.col_blocks;
    lc
}

/// IEEE 802.11n, N = 1944 (Z = 81), all bits sent. Tables from the `syndrome` crate.
fn wifi(num: usize, den: usize) -> LabCode {
    let m = syndrome::wifi_ldpc_tables::wifi_ldpc_matrix(81, num, den).expect("an 802.11n table");
    let z = m.z;
    let mut checks = vec![Vec::new(); m.row_blocks * z];
    for &(row, col, shift) in m.entries {
        // a circulant block: check row*z + r holds bit col*z + (r + shift) % z
        for r in 0..z {
            checks[row as usize * z + r].push((col as usize * z + (r + shift as usize) % z) as u32);
        }
    }
    let n = m.col_blocks * z;
    LabCode::new(&format!("wifi1944-{num}/{den}"), n * num / den, checks, vec![Bit::Tx; n], None)
}

/// 5G NR (TS 38.212) with its own rate matching, sending exactly `n_tx` bits for K
/// message bits: base graph by the standard's rule, the smallest lifting size Z with
/// Kb * Z >= K, fillers (Known) after the message, the first 2Z columns punctured,
/// then n_tx bits in column order from 2Z on (redundancy version 0), skipping the
/// fillers. Parity columns past the last sent bit are dropped with their checks (each
/// extension check owns exactly one degree-1 parity column), the rest are Punctured.
fn nr5g(k: usize, n_tx: usize) -> LabCode {
    let (bg, kb, name, z, ls) = nr5g_lifting(k, n_tx);
    let h = bg.h(ls);
    let full: Vec<Vec<u32>> = checks_of(&h);
    let info = kb * z;
    let mut bits = vec![Bit::Punctured; h.num_cols()];
    for b in bits.iter_mut().take(info).skip(k) {
        *b = Bit::Known;
    }
    let mut sent = 0;
    let mut last = 0;
    for (col, b) in bits.iter_mut().enumerate().skip(2 * z) {
        if sent == n_tx {
            break;
        }
        if *b == Bit::Punctured {
            *b = Bit::Tx;
            sent += 1;
            last = col;
        }
    }
    assert_eq!(sent, n_tx, "the 5G NR mother code is long enough");
    // keep whole column blocks up to the last sent bit, at least the core (Kb + 4 blocks)
    let col_blocks = (last / z + 1).max(kb + 4);
    let n = col_blocks * z;
    let row_blocks = col_blocks - kb;
    bits.truncate(n);
    let checks: Vec<Vec<u32>> = full.into_iter().take(row_blocks * z)
        .map(|vars| { assert!(vars.iter().all(|&v| (v as usize) < n)); vars })
        .collect();
    let mut c = LabCode::new(&format!("nr5g-{name}-Z{z}-{k}"), k, checks, bits, None);
    c.col_blocks = col_blocks;
    c
}

/// 38.212 7.2.2 base graph and the smallest lifting size Z with Kb * Z >= K, for K
/// message bits sent as n_tx bits (no CRC here: our packets carry their own). On BG2 the
/// code always has 10 information column blocks, but 38.212 5.3.2 picks Z with a smaller
/// Kb for short K (6 for K <= 192, 8 up to 560, 9 up to 640): the rest are fillers. Our
/// packet codes (K >= 1016) are not affected.
fn nr5g_lifting(k: usize, n_tx: usize) -> (BaseGraph, usize, &'static str, usize, LiftingSize) {
    let rate = k as f64 / n_tx as f64;
    let bg2 = k <= 292 || (k <= 3824 && rate <= 0.67) || rate <= 0.25;
    let (bg, kb, name) = if bg2 { (BaseGraph::BG2, 10, "BG2") } else { (BaseGraph::BG1, 22, "BG1") };
    let sizes = [
        (2, LiftingSize::Z2), (3, LiftingSize::Z3), (4, LiftingSize::Z4), (5, LiftingSize::Z5),
        (6, LiftingSize::Z6), (7, LiftingSize::Z7), (8, LiftingSize::Z8), (9, LiftingSize::Z9),
        (10, LiftingSize::Z10), (11, LiftingSize::Z11), (12, LiftingSize::Z12), (13, LiftingSize::Z13),
        (14, LiftingSize::Z14), (15, LiftingSize::Z15), (16, LiftingSize::Z16), (18, LiftingSize::Z18),
        (20, LiftingSize::Z20), (22, LiftingSize::Z22), (24, LiftingSize::Z24), (26, LiftingSize::Z26),
        (28, LiftingSize::Z28), (30, LiftingSize::Z30), (32, LiftingSize::Z32), (36, LiftingSize::Z36),
        (40, LiftingSize::Z40), (44, LiftingSize::Z44), (48, LiftingSize::Z48), (52, LiftingSize::Z52),
        (56, LiftingSize::Z56), (60, LiftingSize::Z60), (64, LiftingSize::Z64), (72, LiftingSize::Z72),
        (80, LiftingSize::Z80), (88, LiftingSize::Z88), (96, LiftingSize::Z96), (104, LiftingSize::Z104),
        (112, LiftingSize::Z112), (120, LiftingSize::Z120), (128, LiftingSize::Z128), (144, LiftingSize::Z144),
        (160, LiftingSize::Z160), (176, LiftingSize::Z176), (192, LiftingSize::Z192), (208, LiftingSize::Z208),
        (224, LiftingSize::Z224), (240, LiftingSize::Z240), (256, LiftingSize::Z256), (288, LiftingSize::Z288),
        (320, LiftingSize::Z320), (352, LiftingSize::Z352), (384, LiftingSize::Z384),
    ];
    let kb_z = match (bg2, k) {
        (true, k) if k <= 192 => 6,
        (true, k) if k <= 560 => 8,
        (true, k) if k <= 640 => 9,
        _ => kb,
    };
    let &(z, ls) = sizes.iter().find(|(z, _)| kb_z * z >= k).expect("K fits one 5G NR block");
    (bg, kb, name, z, ls)
}

/// CCSDS AR4JA (131.0-B), K = 1024: the last M columns are punctured.
fn ar4ja(rate: AR4JARate) -> LabCode {
    let code = AR4JACode::new(rate, AR4JAInfoSize::K1024);
    let h = code.h();
    let m = match rate {
        AR4JARate::R1_2 => 512,
        AR4JARate::R2_3 => 256,
        AR4JARate::R4_5 => 128,
    };
    let n = h.num_cols();
    let mut bits = vec![Bit::Tx; n];
    for b in bits.iter_mut().skip(n - m) {
        *b = Bit::Punctured;
    }
    let tag = match rate {
        AR4JARate::R1_2 => "1/2",
        AR4JARate::R2_3 => "2/3",
        AR4JARate::R4_5 => "4/5",
    };
    LabCode::new(&format!("ar4ja-1024-{tag}"), 1024, checks_of(&h), bits, None)
}

/// DVB-S2 short FECFRAME (EN 302 307, N = 16200), the LDPC alone (no BCH), all sent.
/// Its H is full rank (the parity part is an accumulator), so K = N - checks.
fn dvbs2_short(code: dvbs2::Code, tag: &str) -> LabCode {
    let h = code.h();
    let n = h.num_cols();
    LabCode::new(&format!("dvbs2-16200-{tag}"), n - h.num_rows(), checks_of(&h), vec![Bit::Tx; n], None)
}

/// Long codes (`long` mode): is a longer codeword worth carrying several packets in one?
/// 5G NR at 4 of our codewords (4 packets per codeword, 8160 bits) and DVB-S2 short.
fn long_candidates() -> Vec<LabCode> {
    vec![
        nr5g(4 * 1016, 4 * ldpc::N), dvbs2_short(dvbs2::Code::R1_2short, "4/9"),
        nr5g(4 * 1360, 4 * ldpc::N), dvbs2_short(dvbs2::Code::R2_3short, "2/3"),
        nr5g(4 * 1784, 4 * ldpc::N), dvbs2_short(dvbs2::Code::R8_9short, "8/9"),
    ]
}

/// Short codes (`short` mode): what a short text would lose by a codeword shorter than our
/// 2040 bits (ROADMAP "Short texts"). Our ldpc12 first as the reference, then rate 1/2 down
/// to 64 message bits, and two at rate 1/3 (a short code may want a lower rate).
fn short_candidates() -> Vec<LabCode> {
    let mut v = vec![nr5g(1016, ldpc::N)];
    for k in [400, 256, 200, 160, 128, 96, 64] {
        v.push(nr5g(k, 2 * k));
    }
    v.push(nr5g(128, 384));
    v.push(nr5g(96, 288));
    v
}

/// Writes nr5g(k, n_tx) as JSON for the Python experiments (E63): the bits' kinds in
/// column order ("T" sent, "P" punctured, "K" a known 0 filler; the message is columns
/// 0 .. k-1, the sent bits are the "T" columns in order) and every check's columns.
fn export(k: usize, n_tx: usize, out: &str) {
    let c = nr5g(k, n_tx);
    let kinds: String = c.bits.iter().map(|b| match b { Bit::Tx => 'T', Bit::Punctured => 'P', Bit::Known => 'K' }).collect();
    let checks: Vec<String> = c.checks.iter()
        .map(|v| format!("[{}]", v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","))).collect();
    let json = format!("{{\"name\":\"{}\",\"k\":{},\"n_tx\":{},\"kinds\":\"{}\",\"checks\":[{}]}}\n",
                       c.name, c.k, c.n_tx, kinds, checks.join(","));
    std::fs::write(out, json).unwrap();
    eprintln!("{}: k {} n_tx {} columns {} checks {} -> {out}", c.name, c.k, c.n_tx, c.n(), c.checks.len());
}

/// Prints the 5G NR tables of phonon-core's src/ldpc_nr.rs (the codes of DECISIONS D1):
/// per code the circulant blocks (row block, column block, shift = V mod Z) of the
/// trimmed H, read back from ldpc-toolbox's expanded H (row r * Z holds the shift).
fn gen_table() {
    // the WHOLE base graph (every row and column block): the core keeps it for the
    // redundancy versions (DECISIONS D5, IR-HARQ) and takes the RV0 decoder's part from it
    // (fec, K, bits sent): the packet codes, and the short M-FSK block's code (K 192 at
    // rate 1/3, ROADMAP "Short texts" (b), DESIGN E63)
    for (fec, k, n_tx) in [("ldpc", 1784, ldpc::N), ("ldpc23", 1360, ldpc::N), ("ldpc12", 1016, ldpc::N),
                           ("short192", 192, 576)] {
        let (bg, kb, name, z, ls) = nr5g_lifting(k, n_tx);
        let h = bg.h(ls);
        let checks = checks_of(&h);
        let mut entries = Vec::new();
        for rb in 0..checks.len() / z {
            let mut cols: Vec<u32> = checks[rb * z].clone();
            cols.sort_unstable();
            for col in cols {
                entries.push((rb, col as usize / z, col as usize % z));
            }
        }
        let rv0 = nr5g(k, n_tx);
        println!("// {fec}: nr5g-{name}-Z{z}-{k}, Z {z}, K {k}, n_tx {n_tx}, {} x {} blocks, {} circulants; \
                  RV0 {} x {} blocks",
                 checks.len() / z, h.num_cols() / z, entries.len(), rv0.col_blocks - kb, rv0.col_blocks);
        let body: Vec<String> = entries.iter().map(|(r, cb, s)| format!("({r}, {cb}, {s})")).collect();
        for line in body.chunks(10) {
            println!("        {},", line.join(", "));
        }
    }
}

fn candidates() -> Vec<LabCode> {
    vec![
        ours(1016), wifi(1, 2), nr5g(1016, ldpc::N), ar4ja(AR4JARate::R1_2),
        ours(1360), wifi(2, 3), nr5g(1360, ldpc::N), ar4ja(AR4JARate::R2_3),
        ours(1784), wifi(5, 6), nr5g(1784, ldpc::N), ar4ja(AR4JARate::R4_5),
    ]
}

// ---------------------------------------------------------------- checks of the tables

/// Rank of H over GF(2) (Gaussian elimination on bit-packed rows).
fn gf2_rank(code: &LabCode) -> usize {
    let words = code.n().div_ceil(64);
    let mut rows: Vec<Vec<u64>> = code.checks.iter().map(|vars| {
        let mut r = vec![0u64; words];
        for &v in vars {
            r[v as usize / 64] ^= 1 << (v % 64);
        }
        r
    }).collect();
    let mut rank = 0;
    for col in 0..code.n() {
        let (w, bit) = (col / 64, 1u64 << (col % 64));
        let Some(p) = (rank..rows.len()).find(|&i| rows[i][w] & bit != 0) else { continue };
        rows.swap(rank, p);
        let pivot = rows[rank].clone();
        for (i, row) in rows.iter_mut().enumerate() {
            if i != rank && row[w] & bit != 0 {
                row.iter_mut().zip(&pivot).for_each(|(a, b)| *a ^= b);
            }
        }
        rank += 1;
    }
    rank
}

fn check() {
    println!("{:<26} {:>5} {:>5} {:>6} {:>6} {:>6} {:>7}  dimension = n - rank(H) must equal K + fillers",
             "code", "K", "n_tx", "n", "checks", "rank", "edges");
    for c in candidates().into_iter().chain(long_candidates()) {
        let rank = gf2_rank(&c);
        let known = c.bits.iter().filter(|&&b| b == Bit::Known).count();
        let ok = c.n() - rank == c.k + known;
        println!("{:<26} {:>5} {:>5} {:>6} {:>6} {:>6} {:>7}  {}",
                 c.name, c.k, c.n_tx, c.n(), c.checks.len(), rank, c.edges(),
                 if ok { "ok" } else { "MISMATCH" });
    }
    // phonon-core's 5G NR codes (ldpc_nr.rs) against two independent 38.212 sources
    for t in core_tables() {
        let core = core_nr(t.fec);
        // 1. the H the core builds = ldpc-toolbox's H, rate-matched by nr5g() here
        let lab = nr5g(t.k, t.n_tx);
        let sorted = |c: &LabCode| { let mut v = c.checks.clone(); v.iter_mut().for_each(|r| r.sort_unstable()); v };
        let same_h = sorted(&core) == sorted(&lab);
        let same_bits = core.bits.iter().zip(&lab.bits).all(|(a, b)| a == b) && core.n() == lab.n();
        // 2. every circulant = syndrome's 38.212 table: V of the set of Z, mod Z
        let set = [[2, 4, 8, 16, 32, 64, 128, 256], [3, 6, 12, 24, 48, 96, 192, 384], [5, 10, 20, 40, 80, 160, 320, 0],
                   [7, 14, 28, 56, 112, 224, 0, 0], [9, 18, 36, 72, 144, 288, 0, 0], [11, 22, 44, 88, 176, 352, 0, 0],
                   [13, 26, 52, 104, 208, 0, 0, 0], [15, 30, 60, 120, 240, 0, 0, 0]]
            .iter().position(|zs| zs.contains(&t.z)).unwrap();
        let table: Vec<(u8, u8, [i16; 8])> = if t.base_graph == 1 {
            syndrome::bg_tables::BG1_ENTRIES.to_vec()
        } else {
            syndrome::bg_tables::BG2_ENTRIES.to_vec()
        };
        // (the core keeps the whole base graph: the redundancy versions, DECISIONS D5)
        let mut theirs: Vec<(u8, u8, u16)> = table.iter()
            .map(|&(r, c, v)| (r, c, (v[set] as usize % t.z) as u16)).collect();
        theirs.sort_unstable();
        let mut ours: Vec<(u8, u8, u16)> = t.circulants.to_vec();
        ours.sort_unstable();
        // 3. the core's full codewords satisfy ldpc-toolbox's H
        let c = core_code(t.fec);
        let mut rng = Rng::new(11);
        let mut bad = 0;
        for _ in 0..20 {
            let msg: Vec<u8> = (0..c.k / 8).map(|_| rng.next_u64() as u8).collect();
            let x = c.encode_full(&msg).unwrap();
            bad += lab.checks.iter().filter(|vars| vars.iter().fold(0, |p, &v| p ^ x[v as usize]) != 0).count();
        }
        // 4. the whole graph (FullCode): H = ldpc-toolbox's whole H, its codewords satisfy
        //    it, its redundancy versions = fec-lab's Harq (38.212 5.4.2.1)
        // (the short block's code has no redundancy versions: parts 1-3 only)
        let Some(f) = ldpc::full_of(t.fec) else {
            println!("core {}: H = ldpc-toolbox {same_h}, sent/punctured/fillers = fec-lab {same_bits}, \
                      circulants = syndrome {} ({} of {}), unsatisfied ldpc-toolbox checks over 20 codewords: {bad}",
                     t.fec, ours == theirs, ours.len(), theirs.len());
            continue;
        };
        let hq = Harq::new(t.k, ldpc::N, f.code.factor);
        let mut fc = vec![Vec::new(); *f.code.chk.iter().max().unwrap() as usize + 1];
        for (&ch, &v) in f.code.chk.iter().zip(&f.code.var) {
            fc[ch as usize].push(v);
        }
        fc.iter_mut().for_each(|r| r.sort_unstable());
        let mut lc = hq.code.checks.clone();
        lc.iter_mut().for_each(|r| r.sort_unstable());
        let same_full = fc == lc;
        let mut bad_full = 0;
        for _ in 0..20 {
            let msg: Vec<u8> = (0..c.k / 8).map(|_| rng.next_u64() as u8).collect();
            let x = f.encode_full(&msg).unwrap();
            bad_full += hq.code.checks.iter().filter(|vars| vars.iter().fold(0, |p, &v| p ^ x[v as usize]) != 0).count();
        }
        let same_rv = (0..4).all(|rv| {
            f.rv_pos[rv].iter().map(|&p| f.code.sent[p as usize]).collect::<Vec<u32>>() == hq.rv_cols[rv]
        });
        println!("core {}: H = ldpc-toolbox {same_h}, sent/punctured/fillers = fec-lab {same_bits}, \
                  circulants = syndrome {} ({} of {}), unsatisfied ldpc-toolbox checks over 20 codewords: {bad}; \
                  whole H = ldpc-toolbox {same_full}, unsatisfied {bad_full}, RV0-3 = fec-lab {same_rv}",
                 t.fec, ours == theirs, ours.len(), theirs.len());
    }
    // Wi-Fi: our expansion of the table must accept the crate's own encoder's codewords
    for (num, den) in [(1, 2), (2, 3), (5, 6)] {
        let c = wifi(num, den);
        let enc = syndrome::wifi_ldpc_tables::wifi_ldpc_encoder(81, num, den).unwrap();
        let mut rng = Rng::new(7);
        let mut bad = 0;
        for _ in 0..20 {
            let msg: Vec<u8> = (0..c.k).map(|_| (rng.next_u64() & 1) as u8).collect();
            let mut cw = vec![0u8; c.n()];
            enc.encode(&msg, &mut cw).unwrap();
            bad += c.checks.iter().filter(|vars| vars.iter().fold(0, |p, &v| p ^ cw[v as usize]) != 0).count();
        }
        println!("{}: unsatisfied checks over 20 random codewords of the crate's encoder: {bad}", c.name);
    }
}

// ---------------------------------------------------------------- channels and capacity

#[derive(Clone, Copy)]
enum Channel {
    /// BPSK + white noise
    Awgn,
    /// every bit faded by its own Rayleigh gain (mean power 1), known to the receiver:
    /// what an ideal bit interleaver over a fading channel leaves
    Rayleigh,
    /// white noise, and 10 % of the sent bits erased (LLR 0): dropouts spread by the
    /// interleaver
    Erased10,
}

impl Channel {
    fn name(self) -> &'static str {
        match self {
            Channel::Awgn => "awgn",
            Channel::Rayleigh => "rayleigh",
            Channel::Erased10 => "erased10",
        }
    }
}

/// The LLRs of the all-zero codeword (BPSK +1) at `esn0_db`, positive = bit 0.
fn llrs(code: &LabCode, ch: Channel, esn0_db: f64, rng: &mut Rng, out: &mut [f64]) {
    let sigma2 = 1.0 / (2.0 * 10f64.powf(esn0_db / 10.0));
    let sigma = sigma2.sqrt();
    for (l, &b) in out.iter_mut().zip(&code.bits) {
        *l = match b {
            Bit::Known => BIG,
            Bit::Punctured => coin(rng),
            Bit::Tx => match ch {
                Channel::Awgn => 2.0 * (1.0 + sigma * rng.normal()) / sigma2,
                Channel::Rayleigh => {
                    // |h| of a unit-power complex Gaussian gain
                    let (a, b) = (rng.normal(), rng.normal());
                    let g = ((a * a + b * b) / 2.0).sqrt();
                    2.0 * g * (g + sigma * rng.normal()) / sigma2
                }
                Channel::Erased10 => {
                    if rng.uniform() < 0.1 { coin(rng) } else { 2.0 * (1.0 + sigma * rng.normal()) / sigma2 }
                }
            },
        };
    }
}

fn coin(rng: &mut Rng) -> f64 {
    if rng.next_u64() & 1 == 0 { UNKNOWN } else { -UNKNOWN }
}

/// E[log2(1 + e^-L)] for L ~ N(mean, 2 mean) (a consistent BPSK LLR), on a grid.
fn bpsk_loss(mean: f64) -> f64 {
    if mean <= 0.0 {
        return 1.0;
    }
    let sd = (2.0 * mean).sqrt();
    let steps = 4000;
    let (lo, hi) = (mean - 12.0 * sd, mean + 12.0 * sd);
    let dx = (hi - lo) / steps as f64;
    let mut s = 0.0;
    for i in 0..=steps {
        let x = lo + i as f64 * dx;
        let pdf = (-(x - mean) * (x - mean) / (2.0 * sd * sd)).exp() / (sd * (2.0 * std::f64::consts::PI).sqrt());
        // log2(1 + e^-x), without overflow for very negative x
        let f = if x < -30.0 { -x / std::f64::consts::LN_2 } else { (1.0 + (-x).exp()).log2() };
        s += pdf * f * if i == 0 || i == steps { 0.5 } else { 1.0 };
    }
    s * dx
}

/// Capacity (bits per sent bit) of the channel with BPSK input at `esn0_db`.
fn capacity(ch: Channel, esn0_db: f64) -> f64 {
    let snr = 10f64.powf(esn0_db / 10.0);
    // LLR mean for unit gain: 2 / sigma^2 = 4 Es/N0
    match ch {
        Channel::Awgn => 1.0 - bpsk_loss(4.0 * snr),
        Channel::Erased10 => 0.9 * (1.0 - bpsk_loss(4.0 * snr)),
        Channel::Rayleigh => {
            // average over the gain power p = g^2 ~ Exp(1)
            let steps = 400;
            let mut s = 0.0;
            for i in 0..steps {
                let u = (i as f64 + 0.5) / steps as f64;
                let p = -(1.0 - u).ln(); // the u-quantile of Exp(1)
                s += 1.0 - bpsk_loss(4.0 * snr * p);
            }
            s / steps as f64
        }
    }
}

/// The Es/N0 where the capacity equals `rate` (bisection).
fn limit_esn0(ch: Channel, rate: f64) -> f64 {
    let (mut lo, mut hi) = (-20.0, 30.0);
    for _ in 0..60 {
        let mid = 0.5 * (lo + hi);
        if capacity(ch, mid) < rate { lo = mid } else { hi = mid }
    }
    0.5 * (lo + hi)
}

// ---------------------------------------------------------------- decoders

#[derive(Clone, Copy)]
enum Dec {
    /// iterations, normalization factor
    Nms(usize, f32),
    Bp(usize),
    Core,
}

impl Dec {
    fn name(self) -> String {
        match self {
            Dec::Nms(i, f) if f == ldpc::NORMALIZATION => format!("nms{i}"),
            Dec::Nms(i, f) => format!("nms{i}x{f:.2}"),
            Dec::Bp(i) => format!("bp{i}"),
            Dec::Core => format!("core{}", ldpc::MAX_ITERATIONS),
        }
    }
}

/// Layered normalized min-sum on any H: the same update as phonon-core's decoder
/// (src/ldpc.rs `iterate`), one codeword at a time.
struct Nms {
    starts: Vec<usize>,
    var: Vec<u32>,
    factor: f32,
    r: Vec<f32>,
    total: Vec<f32>,
}

impl Nms {
    fn new(code: &LabCode, factor: f32) -> Nms {
        let mut starts = vec![0];
        let mut var = Vec::new();
        for vars in &code.checks {
            var.extend_from_slice(vars);
            starts.push(var.len());
        }
        let edges = var.len();
        Nms { starts, var, factor, r: vec![0.0; edges], total: vec![0.0; code.n()] }
    }

    fn satisfied(&self) -> bool {
        self.starts.windows(2).all(|w| !self.var[w[0]..w[1]].iter().fold(false, |p, &v| p ^ (self.total[v as usize] < 0.0)))
    }

    /// (all bits decided 0, iterations)
    fn decode(&mut self, llr: &[f64], max_iter: usize) -> (bool, usize) {
        for (t, &x) in self.total.iter_mut().zip(llr) {
            *t = x as f32;
        }
        self.r.iter_mut().for_each(|r| *r = 0.0);
        let mut it = 0;
        let mut q = Vec::new();
        while !self.satisfied() {
            if it == max_iter {
                return (false, it);
            }
            it += 1;
            for w in self.starts.windows(2) {
                let (vars, rs) = (&self.var[w[0]..w[1]], &mut self.r[w[0]..w[1]]);
                q.clear();
                let (mut neg, mut min1, mut min2, mut at) = (false, f32::INFINITY, f32::INFINITY, 0);
                for (i, (&v, &re)) in vars.iter().zip(rs.iter()).enumerate() {
                    let m = self.total[v as usize] - re;
                    q.push(m);
                    neg ^= m.is_sign_negative();
                    let mag = m.abs();
                    if mag < min1 {
                        min2 = min1;
                        min1 = mag;
                        at = i;
                    } else if mag < min2 {
                        min2 = mag;
                    }
                }
                for (i, (&v, re)) in vars.iter().zip(rs.iter_mut()).enumerate() {
                    let m = q[i];
                    let mag = self.factor * if i == at { min2 } else { min1 };
                    let msg = if neg ^ m.is_sign_negative() { -mag } else { mag };
                    *re = msg;
                    self.total[v as usize] = m + msg;
                }
            }
        }
        (self.total.iter().all(|&t| t >= 0.0), it)
    }
}

/// One thread's decoder for one (code, Dec).
enum Worker {
    Nms(Nms, usize),
    Bp(Box<dyn LdpcDecoder>, usize),
    Core(&'static ldpc::Code),
}

impl Worker {
    fn new(code: &LabCode, dec: Dec) -> Worker {
        match dec {
            Dec::Nms(i, f) => Worker::Nms(Nms::new(code, f), i),
            Dec::Bp(i) => Worker::Bp(DecoderImplementation::HLPhif64.build_decoder(code.sparse()), i),
            Dec::Core => Worker::Core(ldpc::code_of(code.ours.expect("core runs on our codes only")).unwrap()),
        }
    }

    /// One frame at `esn0`: (decoded correctly, iterations)
    fn frame(&mut self, code: &LabCode, ch: Channel, esn0: f64, rng: &mut Rng, buf: &mut [f64]) -> (bool, usize) {
        match self {
            Worker::Nms(d, i) => {
                llrs(code, ch, esn0, rng, buf);
                d.decode(buf, *i)
            }
            Worker::Bp(d, i) => {
                llrs(code, ch, esn0, rng, buf);
                match d.decode(buf, *i) {
                    Ok(o) => (o.codeword.iter().all(|&b| b == 0), o.iterations),
                    Err(o) => (false, o.iterations),
                }
            }
            Worker::Core(c) => {
                // a random message through the real encoder; the LLRs of the zero
                // codeword are flipped where the codeword has a 1 (same noise statistics)
                // (the core takes the N LLRs on air, in air order)
                llrs(code, ch, esn0, rng, buf);
                let mut air: Vec<f64> = c.sent.iter().map(|&col| buf[col as usize]).collect();
                let msg: Vec<u8> = (0..c.k / 8).map(|_| rng.next_u64() as u8).collect();
                let cw = c.encode(&msg).unwrap();
                for (b, l) in air.iter_mut().enumerate() {
                    if (cw[b / 8] >> (7 - b % 8)) & 1 == 1 {
                        *l = -*l;
                    }
                }
                let (out, it) = c.decode(&air);
                (out.as_deref() == Some(&msg[..]), it as usize)
            }
        }
    }
}

// ---------------------------------------------------------------- HARQ (DECISIONS D5)

/// Repeats of one codeword (DECISIONS D5 "Open": IR-HARQ). The 5G NR mother code whole
/// (every row and column of the base graph: rate ~1/5 on BG2, ~1/3 on BG1); a
/// transmission sends n_tx bits of the circular buffer (the columns from 2Z on, fillers
/// skipped) from the start of its redundancy version (38.212 5.4.2.1, N_cb = the whole
/// buffer), wrapping around. Repeats add their LLRs bit by bit, as the receiver's chase
/// store does; a bit no transmission sent is unknown.
struct Harq {
    code: LabCode,
    /// per redundancy version 0..3: the columns it sends, in order
    rv_cols: Vec<Vec<u32>>,
    factor: f32,
}

impl Harq {
    fn new(k: usize, n_tx: usize, factor: f32) -> Harq {
        let (bg, kb, name, z, ls) = nr5g_lifting(k, n_tx);
        let h = bg.h(ls);
        let bg1 = kb == 22;
        let mut bits = vec![Bit::Punctured; h.num_cols()];
        for b in bits.iter_mut().take(kb * z).skip(k) {
            *b = Bit::Known;
        }
        // the circular buffer: columns 2Z .. end, N_cb = 66Z (BG1) / 50Z (BG2)
        let ncb = h.num_cols() - 2 * z;
        assert_eq!(ncb, if bg1 { 66 * z } else { 50 * z }, "the whole base graph");
        let num = if bg1 { [0, 17, 33, 56] } else { [0, 13, 25, 43] };
        let rv_cols = num.iter().map(|&nm| {
            let k0 = nm * z; // floor(nm * N_cb / (66 or 50) Z) * Z with N_cb the whole buffer
            let mut cols = Vec::with_capacity(n_tx);
            let mut j = 0;
            while cols.len() < n_tx {
                let col = 2 * z + (k0 + j) % ncb;
                if bits[col] != Bit::Known {
                    cols.push(col as u32);
                }
                j += 1;
            }
            cols
        }).collect();
        let code = LabCode::new(&format!("nr5g-{name}-Z{z}-{k}-full"), k, checks_of(&h), bits, None);
        Harq { code, rv_cols, factor }
    }

    /// One codeword received once per entry of `rvs` (fresh noise and fading each), the
    /// LLRs summed per bit: decoded right?
    fn frame(&self, rvs: &[usize], ch: Channel, esn0: f64, rng: &mut Rng, buf: &mut [f64], d: &mut Nms) -> bool {
        let sigma2 = 1.0 / (2.0 * 10f64.powf(esn0 / 10.0));
        let sigma = sigma2.sqrt();
        for (l, &b) in buf.iter_mut().zip(&self.code.bits) {
            *l = if b == Bit::Known { BIG } else { 0.0 };
        }
        for &rv in rvs {
            for &c in &self.rv_cols[rv] {
                buf[c as usize] += match ch {
                    Channel::Rayleigh => {
                        let (a, b) = (rng.normal(), rng.normal());
                        let g = ((a * a + b * b) / 2.0).sqrt();
                        2.0 * g * (g + sigma * rng.normal()) / sigma2
                    }
                    _ => 2.0 * (1.0 + sigma * rng.normal()) / sigma2,
                };
            }
        }
        for (l, &b) in buf.iter_mut().zip(&self.code.bits) {
            if b != Bit::Known && *l == 0.0 {
                *l = coin(rng); // never sent
            }
        }
        d.decode(buf, 50).0
    }

    fn measure(&self, rvs: &[usize], ch: Channel, esn0: f64, errors: usize, max_frames: usize, seed: u64) -> Point {
        let threads = std::thread::available_parallelism().map_or(1, |t| t.get());
        let batch = 16;
        let done = std::sync::atomic::AtomicUsize::new(0);
        let bad = std::sync::atomic::AtomicUsize::new(0);
        use std::sync::atomic::Ordering::Relaxed;
        let results: Vec<(usize, usize)> = std::thread::scope(|s| {
            let hs: Vec<_> = (0..threads).map(|t| {
                let (done, bad) = (&done, &bad);
                s.spawn(move || {
                    let mut d = Nms::new(&self.code, self.factor);
                    let mut rng = Rng::new(seed.wrapping_mul(1_000_003).wrapping_add(t as u64));
                    let mut buf = vec![0.0; self.code.n()];
                    let (mut n, mut e) = (0, 0);
                    while bad.load(Relaxed) < errors && done.load(Relaxed) < max_frames {
                        for _ in 0..batch {
                            n += 1;
                            if !self.frame(rvs, ch, esn0, &mut rng, &mut buf, &mut d) {
                                e += 1;
                                bad.fetch_add(1, Relaxed);
                            }
                        }
                        done.fetch_add(batch, Relaxed);
                    }
                    (n, e)
                })
            }).collect();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let n: usize = results.iter().map(|r| r.0).sum();
        let e: usize = results.iter().map(|r| r.1).sum();
        Point { esn0, fer: e as f64 / n as f64, iters: 0.0 }
    }
}

/// `harq`: Es/N0 per transmission at FER 1e-2 for each repeat scheme, our three codes,
/// AWGN and Rayleigh; the truncated code's RV0 (what the core decodes today) as the check
/// that the whole graph changes nothing for a single transmission.
fn harq(errors: usize, max_frames: usize) {
    let schemes: [(&str, &[usize]); 10] = [
        ("1 tx rv0", &[0]), ("2 chase 0+0", &[0, 0]), ("2 IR 0+2", &[0, 2]), ("2 IR 0+3", &[0, 3]),
        ("3 chase 0+0+0", &[0, 0, 0]), ("3 IR 0+2+3", &[0, 2, 3]), ("4 IR 0+2+3+1", &[0, 2, 3, 1]),
        ("late rv2 alone", &[2]), ("late rv3 alone", &[3]), ("late rv1 alone", &[1]),
    ];
    println!("fec-lab harq: Es/N0 per transmission (dB, BPSK) at FER {TARGET_FER}; {errors} errors or {max_frames} frames");
    for ch in [Channel::Awgn, Channel::Rayleigh] {
        for (fec, k) in [("ldpc12", 1016), ("ldpc23", 1360), ("ldpc", 1784)] {
            let f = ldpc::code_of(fec).unwrap().factor;
            let hq = Harq::new(k, ldpc::N, f);
            let trunc = nr5g(k, ldpc::N);
            let seed = |x: f64| (x * 100.0).round() as i64 as u64 ^ 0x5eed;
            let (t0, _) = threshold_with(3.0, max_frames, &|x| measure(&trunc, ch, Dec::Nms(50, f), x, errors, max_frames, seed(x)));
            println!("{:<7} {:<9} {:<16} {:>7.2}", fec, ch.name(), "truncated rv0", t0);
            let mut base = f64::NAN;
            for (name, rvs) in schemes {
                let (x, _) = threshold_with(if rvs.len() > 1 { 0.0 } else { 3.0 }, max_frames,
                                            &|x| hq.measure(rvs, ch, x, errors, max_frames, seed(x)));
                if rvs == [0] {
                    base = x;
                }
                println!("{:<7} {:<9} {:<16} {:>7.2}   gain {:>+6.2}", fec, ch.name(), name, x, base - x);
            }
        }
    }
}

// ---------------------------------------------------------------- measurement

struct Point {
    esn0: f64,
    fer: f64,
    iters: f64,
}

/// FER at one point on all threads: until `errors` codeword errors or `max_frames`.
fn measure(code: &LabCode, ch: Channel, dec: Dec, esn0: f64, errors: usize, max_frames: usize, seed: u64) -> Point {
    let threads = std::thread::available_parallelism().map_or(1, |t| t.get());
    let batch = 32; // frames per thread between looks at the shared count
    let done = std::sync::atomic::AtomicUsize::new(0);
    let bad = std::sync::atomic::AtomicUsize::new(0);
    use std::sync::atomic::Ordering::Relaxed;
    let results: Vec<(usize, usize, usize)> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..threads).map(|t| {
            let (done, bad) = (&done, &bad);
            s.spawn(move || {
                let mut w = Worker::new(code, dec);
                let mut rng = Rng::new(seed.wrapping_mul(1_000_003).wrapping_add(t as u64));
                let mut buf = vec![0.0; code.n()];
                let (mut n, mut e, mut its) = (0, 0, 0);
                while bad.load(Relaxed) < errors && done.load(Relaxed) < max_frames {
                    for _ in 0..batch {
                        let (ok, it) = w.frame(code, ch, esn0, &mut rng, &mut buf);
                        n += 1;
                        its += it;
                        if !ok {
                            e += 1;
                            bad.fetch_add(1, Relaxed);
                        }
                    }
                    done.fetch_add(batch, Relaxed);
                }
                (n, e, its)
            })
        }).collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let n: usize = results.iter().map(|r| r.0).sum();
    let e: usize = results.iter().map(|r| r.1).sum();
    let its: usize = results.iter().map(|r| r.2).sum();
    Point { esn0, fer: e as f64 / n as f64, iters: its as f64 / n as f64 }
}

/// Es/N0 at FER = TARGET_FER: walk a 0.25 dB grid from `start` until the FER crosses
/// the target, then interpolate log10(FER) between the two points around it.
fn threshold(code: &LabCode, ch: Channel, dec: Dec, start: f64, errors: usize, max_frames: usize) -> (f64, Point) {
    let seed = |x: f64| (x * 100.0).round() as i64 as u64 ^ 0x5eed;
    threshold_with(start, max_frames, &|x| measure(code, ch, dec, x, errors, max_frames, seed(x)))
}

/// threshold() with any measurement: `meas(esn0)` = the FER there.
fn threshold_with(start: f64, max_frames: usize, meas: &dyn Fn(f64) -> Point) -> (f64, Point) {
    // no code of this length is 8 dB from the limit: past that the FER has a floor
    // (e.g. rate 7/8 with 10 % of the bits erased leaves almost no redundancy)
    let give_up = start + 8.0;
    let step = 0.25;
    let mut a = meas(start);
    let dir = if a.fer > TARGET_FER { 1.0 } else { -1.0 };
    for _ in 0..80 {
        let x = a.esn0 + dir * step;
        if x > give_up {
            break;
        }
        let b = meas(x);
        let crossed = if dir > 0.0 { b.fer <= TARGET_FER } else { b.fer > TARGET_FER };
        if crossed {
            let (hi, lo) = if dir > 0.0 { (&a, &b) } else { (&b, &a) }; // hi = above target
            // FER 0 (no errors seen) is read as half an error, to keep the log finite
            let floor = |p: &Point| p.fer.max(0.5 / max_frames as f64).log10();
            let (fh, fl) = (floor(hi), floor(lo));
            let t = (fh - TARGET_FER.log10()) / (fh - fl);
            let x = hi.esn0 + t * (lo.esn0 - hi.esn0);
            // the iterations reported are those of the grid point nearer the threshold
            let near = if t < 0.5 { hi } else { lo };
            return (x, Point { esn0: near.esn0, fer: near.fer, iters: near.iters });
        }
        a = b;
    }
    (f64::NAN, a)
}

/// Single-thread decode time per codeword at `esn0`, microseconds.
fn time_us(code: &LabCode, ch: Channel, dec: Dec, esn0: f64, frames: usize) -> f64 {
    let mut w = Worker::new(code, dec);
    let mut rng = Rng::new(99);
    let mut buf = vec![0.0; code.n()];
    // the channel's LLRs are drawn outside the timed part
    let mut frames_llr = Vec::with_capacity(frames);
    for _ in 0..frames {
        llrs(code, ch, esn0, &mut rng, &mut buf);
        frames_llr.push(buf.clone());
    }
    let t0 = Instant::now();
    match &mut w {
        Worker::Nms(d, i) => frames_llr.iter().for_each(|l| { d.decode(l, *i); }),
        Worker::Bp(d, i) => frames_llr.iter().for_each(|l| { let _ = d.decode(l, *i); }),
        Worker::Core(c) => frames_llr.iter().for_each(|l| {
            let air: Vec<f64> = c.sent.iter().map(|&col| l[col as usize]).collect();
            c.decode(&air);
        }),
    }
    t0.elapsed().as_secs_f64() * 1e6 / frames as f64
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().map_or("quick", String::as_str);
    if mode == "gen-table" {
        gen_table();
        return;
    }
    if mode == "check" {
        check();
        return;
    }
    if mode == "export" {
        let num = |i: usize| args.get(i).and_then(|a| a.parse::<usize>().ok()).expect("export K N_TX OUT.json");
        export(num(1), num(2), args.get(3).expect("export K N_TX OUT.json"));
        return;
    }
    if mode == "harq" {
        harq(100, 20000);
        return;
    }
    let filter = args.get(1).cloned().unwrap_or_default();
    let quick = mode == "quick";
    // "factors": the min-sum normalization factor sweep (0.8 was tuned on our code)
    let factors = mode == "factors";
    // "core": phonon-core's 5G NR codes, its own decoder and nms50 (= E39's nr5g rows)
    let core_mode = mode == "core";
    // "long": the long codes, nms50 + bp50, AWGN + Rayleigh (DESIGN E39, part 2)
    let long = mode == "long";
    // "short": short codewords for short texts, nms50 + bp50, AWGN
    let short = mode == "short";
    let (errors, max_frames) = if quick { (40, 4000) } else { (100, 40000) };
    let channels: &[Channel] = if short {
        &[Channel::Awgn]
    } else if factors || long || core_mode {
        &[Channel::Awgn, Channel::Rayleigh]
    } else if quick { &[Channel::Awgn] } else { &[Channel::Awgn, Channel::Rayleigh, Channel::Erased10] };
    println!("fec-lab {mode}: Es/N0 (dB, BPSK) at FER {TARGET_FER}; gap = to the BPSK capacity limit for the code's rate; \
              {errors} errors or {max_frames} frames per point; time = one core, at the threshold");
    println!("{:<26} {:>6} {:>5} {:>6} {:<9} {:<7} {:>7} {:>6} {:>6} {:>6} {:>8}",
             "code", "rate", "n_tx", "edges", "channel", "decoder", "Es/N0", "Eb/N0", "gap", "iters", "us/cw");
    let t_all = Instant::now();
    for ch in channels {
        let codes = if long {
            long_candidates()
        } else if short {
            short_candidates()
        } else if core_mode {
            vec![core_nr("ldpc12"), core_nr("ldpc23"), core_nr("ldpc")]
        } else {
            candidates()
        };
        for code in codes.into_iter().filter(|c| c.name.contains(&filter)) {
            let rate = code.rate();
            let limit = limit_esn0(*ch, rate);
            let mut decs = if factors {
                [0.6f32, 0.65, 0.7, 0.75, 0.8, 0.85].iter().map(|&f| Dec::Nms(50, f)).collect()
            } else if long || short {
                vec![Dec::Nms(50, ldpc::NORMALIZATION), Dec::Bp(50)]
            } else if core_mode {
                let f = ldpc::code_of(code.ours.unwrap()).unwrap().factor;
                vec![Dec::Core, Dec::Nms(50, f)]
            } else {
                vec![Dec::Nms(50, ldpc::NORMALIZATION), Dec::Bp(50), Dec::Bp(200)]
            };
            if code.ours.is_some() && !factors && !core_mode {
                decs.insert(0, Dec::Core);
            }
            for dec in decs {
                // start a little above the limit: codes of this length sit 1-3 dB away
                let start = (limit * 4.0 + 2.0).round() / 4.0;
                let (x, near) = threshold(&code, *ch, dec, start, errors, max_frames);
                let frames = if quick { 200 } else if long { 100 } else { 1000 };
                let us = if x.is_nan() { f64::NAN } else { time_us(&code, *ch, dec, x, frames) };
                let ebn0 = x - 10.0 * rate.log10();
                println!("{:<26} {:>6.3} {:>5} {:>6} {:<9} {:<7} {:>7.2} {:>6.2} {:>6.2} {:>6.1} {:>8.0}",
                         code.name, rate, code.n_tx, code.edges(), ch.name(), dec.name(), x, ebn0, x - limit,
                         near.iters, us);
            }
        }
    }
    println!("total {:.0} s", t_all.elapsed().as_secs_f64());
}
