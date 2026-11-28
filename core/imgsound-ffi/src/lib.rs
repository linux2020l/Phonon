//! A plain C interface to the core: what `python/imgsound/native.py` calls through
//! ctypes. ctypes needs no Python headers and no build per Python version, so the same
//! library works in the PC venvs and in Chaquopy's Python on the phone (CORE.md 11, 2b).
//!
//! Rules of this file (the only place with `unsafe` in the core, CORE.md 11):
//! - every function is `extern "C"` with `#[no_mangle]`, so its name in the library is
//!   exactly the Rust name and it uses the C calling convention;
//! - pointers come from Python (numpy arrays); each function checks them for null and
//!   turns them into slices of the stated length, then calls safe Rust;
//! - a panic must not cross into C (that is undefined behaviour): `catch_unwind` turns it
//!   into an error code;
//! - return 0 = OK, negative = error (see the constants).

use std::panic::{catch_unwind, AssertUnwindSafe};

use std::collections::HashMap;
use std::ffi::{c_char, CStr};
use std::sync::{Arc, Mutex, OnceLock};

use imgsound_core::ofdm::{self, OfdmModem};
use imgsound_core::ofdm_rx::DemodError;
use imgsound_core::{demap, doppler, ldpc, resample, sync};
use rustfft::num_complex::Complex64;

/// Version of THIS interface: native.py refuses a library with another one.
pub const ABI_VERSION: u32 = 5;

pub const OK: i32 = 0;
pub const ERR_NULL: i32 = -1;
pub const ERR_ARG: i32 = -2;
pub const ERR_PANIC: i32 = -3;
pub const ERR_SHORT: i32 = -4;   // the audio ends before the block does

#[no_mangle]
pub extern "C" fn phonon_abi_version() -> u32 {
    ABI_VERSION
}

/// LDPC soft decoding of `n` codewords (ldpc.decode). Arguments:
/// - `k`: message bits (1784, 1360, 1016);
/// - `llr`: n x 2040 doubles, codeword after codeword (positive = bit 0);
/// - `out_msg`: n x k/8 bytes, the decoded messages (left as they are for a failure);
/// - `out_iters`: n counts, iterations used (50 for a failure);
/// - `out_ok`: n flags, 1 = decoded, 0 = failed;
/// - `threads`: 0 = all CPU cores.
///
/// # Safety
/// The pointers must point to arrays of the sizes above (native.py allocates them).
#[no_mangle]
pub unsafe extern "C" fn phonon_ldpc_decode(k: u32, llr: *const f64, n: usize, out_msg: *mut u8,
                                            out_iters: *mut u32, out_ok: *mut u8,
                                            threads: u32) -> i32 {
    if llr.is_null() || out_msg.is_null() || out_iters.is_null() || out_ok.is_null() {
        return ERR_NULL;
    }
    let Some(code) = ldpc::code(k as usize) else { return ERR_ARG };
    let mb = code.message_bytes();
    // SAFETY: the caller promises these sizes (see above).
    let llr = std::slice::from_raw_parts(llr, n * ldpc::N);
    let out_msg = std::slice::from_raw_parts_mut(out_msg, n * mb);
    let out_iters = std::slice::from_raw_parts_mut(out_iters, n);
    let out_ok = std::slice::from_raw_parts_mut(out_ok, n);
    // AssertUnwindSafe: after a panic the outputs are simply not used (an error is returned).
    let result = catch_unwind(AssertUnwindSafe(move || {
        for (i, (msg, it)) in code.decode_many(llr, threads as usize).into_iter().enumerate() {
            out_iters[i] = it;
            out_ok[i] = msg.is_some() as u8;
            if let Some(m) = msg {
                out_msg[i * mb..(i + 1) * mb].copy_from_slice(&m);
            }
        }
    }));
    if result.is_err() {
        return ERR_PANIC;
    }
    OK
}

/// The axes of `n` points: I (always) and Q (`im` null = BPSK, one axis), as slices.
unsafe fn axes<'a>(re: *const f64, im: *const f64, n: usize) -> Vec<&'a [f64]> {
    let mut a = vec![std::slice::from_raw_parts(re, n)];
    if !im.is_null() {
        a.push(std::slice::from_raw_parts(im, n));
    }
    a
}

/// Soft QAM / PAM demapping (modem_ofdm._soft_demap_cfg): `re` / `im` = the n points'
/// axis values already divided by the scale (`im` null for BPSK), `w` = n weights,
/// `levels` / `gray` = the PAM table (n_levels levels, n_levels x nbits bits),
/// `out` = n x axes x nbits LLRs.
///
/// # Safety
/// Pointers to arrays of the sizes above.
#[no_mangle]
pub unsafe extern "C" fn phonon_soft_demap(re: *const f64, im: *const f64, w: *const f64, n: usize,
                                           levels: *const f64, n_levels: usize, gray: *const u8,
                                           nbits: usize, out: *mut f64) -> i32 {
    if re.is_null() || w.is_null() || levels.is_null() || gray.is_null() || out.is_null() {
        return ERR_NULL;
    }
    let ax = axes(re, im, n);
    let pam = demap::Pam { levels: std::slice::from_raw_parts(levels, n_levels),
                           gray: std::slice::from_raw_parts(gray, n_levels * nbits), nbits };
    let w = std::slice::from_raw_parts(w, n);
    let out = std::slice::from_raw_parts_mut(out, n * ax.len() * nbits);
    match catch_unwind(AssertUnwindSafe(|| demap::soft_demap(&ax, w, &pam, out))) {
        Ok(()) => OK,
        Err(_) => ERR_PANIC,
    }
}

/// Hard decisions (modem_ofdm._demap_cfg), arguments as phonon_soft_demap without `w`;
/// `out` = n x axes x nbits bits (0 / 1).
///
/// # Safety
/// Pointers to arrays of the sizes above.
#[no_mangle]
pub unsafe extern "C" fn phonon_hard_demap(re: *const f64, im: *const f64, n: usize,
                                           levels: *const f64, n_levels: usize, gray: *const u8,
                                           nbits: usize, out: *mut u8) -> i32 {
    if re.is_null() || levels.is_null() || gray.is_null() || out.is_null() {
        return ERR_NULL;
    }
    let ax = axes(re, im, n);
    let pam = demap::Pam { levels: std::slice::from_raw_parts(levels, n_levels),
                           gray: std::slice::from_raw_parts(gray, n_levels * nbits), nbits };
    let out = std::slice::from_raw_parts_mut(out, n * ax.len() * nbits);
    match catch_unwind(AssertUnwindSafe(|| demap::hard_demap(&ax, &pam, out))) {
        Ok(()) => OK,
        Err(_) => ERR_PANIC,
    }
}

/// Windowed-sinc reading at fractional positions (doppler.read_sinc): `x` = n_x samples,
/// `pos` = n positions, `win` = 32 window values, `out` = n values.
///
/// # Safety
/// Pointers to arrays of the sizes above.
#[no_mangle]
pub unsafe extern "C" fn phonon_read_sinc(x: *const f64, n_x: usize, pos: *const f64, n: usize,
                                          win: *const f64, out: *mut f64) -> i32 {
    if x.is_null() || pos.is_null() || win.is_null() || out.is_null() {
        return ERR_NULL;
    }
    let x = std::slice::from_raw_parts(x, n_x);
    let pos = std::slice::from_raw_parts(pos, n);
    let win: &[f64; 32] = &*(win as *const [f64; 32]);
    let out = std::slice::from_raw_parts_mut(out, n);
    match catch_unwind(AssertUnwindSafe(|| resample::read_sinc(x, pos, win, out))) {
        Ok(()) => OK,
        Err(_) => ERR_PANIC,
    }
}

/// Index of the nearest level for each of n values (the first one on a tie, as numpy's
/// argmin of |v - level|): `out` = n indices.
///
/// # Safety
/// Pointers to arrays of the sizes above.
#[no_mangle]
pub unsafe extern "C" fn phonon_nearest_level(v: *const f64, n: usize, levels: *const f64,
                                              n_levels: usize, out: *mut u32) -> i32 {
    if v.is_null() || levels.is_null() || out.is_null() || n_levels == 0 {
        return ERR_NULL;
    }
    let v = std::slice::from_raw_parts(v, n);
    let levels = std::slice::from_raw_parts(levels, n_levels);
    let out = std::slice::from_raw_parts_mut(out, n);
    for (o, &x) in out.iter_mut().zip(v) {
        let mut best = 0;
        let mut best_d = f64::INFINITY;
        for (i, &l) in levels.iter().enumerate() {
            let d = (x - l).abs();
            if d < best_d {
                best = i;
                best_d = d;
            }
        }
        *o = best as u32;
    }
    OK
}

type ModemKey = (String, u64, u64, String, String, u64);

/// OFDM modems built so far (building one plans its FFTs), shared by all calls.
fn modem_cache() -> &'static Mutex<HashMap<ModemKey, Arc<OfdmModem>>> {
    static CACHE: OnceLock<Mutex<HashMap<ModemKey, Arc<OfdmModem>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

unsafe fn cstr(p: *const c_char) -> Option<String> {
    if p.is_null() {
        return None;
    }
    CStr::from_ptr(p).to_str().ok().map(|s| s.to_string())
}

/// The modem for a profile name on a band, a modulation, optionally an edge modulation
/// for carriers below edge_hz (the uneven modems). None if a name is unknown.
fn get_ofdm(profile: &str, lo: f64, hi: f64, modulation: &str, edge: Option<&str>,
            edge_hz: f64) -> Option<Arc<OfdmModem>> {
    let key = (profile.to_string(), lo.to_bits(), hi.to_bits(), modulation.to_string(),
               edge.unwrap_or("").to_string(), edge_hz.to_bits());
    let mut cache = modem_cache().lock().ok()?;
    if let Some(m) = cache.get(&key) {
        return Some(m.clone());
    }
    let prof = ofdm::profile(profile)?.with_band(lo, hi);
    let edge = match edge {
        Some(e) => Some((ofdm::modulation(e)?, edge_hz)),
        None => None,
    };
    // PAPR does not matter to the receiver
    let m = Arc::new(OfdmModem::new(prof, ofdm::modulation(modulation)?, None, edge));
    cache.insert(key, m.clone());
    Some(m)
}

/// Carriers of a modem (for the caller to size its output arrays; -2 = unknown modem).
///
/// # Safety
/// C strings (NUL-terminated) or null for `edge`.
#[no_mangle]
pub unsafe extern "C" fn phonon_ofdm_carriers(profile: *const c_char, lo: f64, hi: f64,
                                              modulation: *const c_char, edge: *const c_char,
                                              edge_hz: f64) -> i64 {
    let (Some(p), Some(m)) = (cstr(profile), cstr(modulation)) else { return ERR_NULL as i64 };
    match get_ofdm(&p, lo, hi, &m, cstr(edge).as_deref(), edge_hz) {
        Some(o) => o.carriers.len() as i64,
        None => ERR_ARG as i64,
    }
}

/// OFDM demodulation of one block (OfdmModem.demodulate_block). The modem as for
/// phonon_ofdm_carriers; `clock_ratio` NaN = None; `prior_*` null = no channel prior
/// (else nc values each). Outputs: data / quality (n_bytes), llr (8 n_bytes), channel
/// re / im and looks (nc each), scalars = [timing_offset, residual_hz, snr_db (NaN = None)].
///
/// # Safety
/// Pointers to arrays of the sizes above.
#[no_mangle]
pub unsafe extern "C" fn phonon_ofdm_demodulate(
    profile: *const c_char, lo: f64, hi: f64, modulation: *const c_char, edge: *const c_char,
    edge_hz: f64, samples: *const f64, n_samples: usize, start: usize, n_bytes: usize,
    freq_offset_hz: f64, clock_ratio: f64, prior_re: *const f64, prior_im: *const f64,
    prior_looks: *const f64, out_data: *mut u8, out_quality: *mut f64, out_llr: *mut f64,
    out_ch_re: *mut f64, out_ch_im: *mut f64, out_looks: *mut f64, out_scalars: *mut f64) -> i32 {
    let (Some(p), Some(m)) = (cstr(profile), cstr(modulation)) else { return ERR_NULL };
    if samples.is_null() || out_data.is_null() || out_quality.is_null() || out_llr.is_null()
        || out_ch_re.is_null() || out_ch_im.is_null() || out_looks.is_null() || out_scalars.is_null() {
        return ERR_NULL;
    }
    let Some(modem) = get_ofdm(&p, lo, hi, &m, cstr(edge).as_deref(), edge_hz) else { return ERR_ARG };
    let nc = modem.carriers.len();
    let samples = std::slice::from_raw_parts(samples, n_samples);
    let prior: Option<(Vec<Complex64>, Vec<f64>)> =
        if prior_re.is_null() || prior_im.is_null() || prior_looks.is_null() {
            None
        } else {
            let re = std::slice::from_raw_parts(prior_re, nc);
            let im = std::slice::from_raw_parts(prior_im, nc);
            Some((re.iter().zip(im).map(|(&a, &b)| Complex64::new(a, b)).collect(),
                  std::slice::from_raw_parts(prior_looks, nc).to_vec()))
        };
    let ratio = if clock_ratio.is_nan() { None } else { Some(clock_ratio) };
    let result = catch_unwind(AssertUnwindSafe(|| {
        modem.demodulate_block(samples, start, n_bytes, freq_offset_hz, ratio,
                               prior.as_ref().map(|(h, l)| (h.as_slice(), l.as_slice())))
    }));
    let r = match result {
        Err(_) => return ERR_PANIC,
        Ok(Err(DemodError::TooShort)) => return ERR_SHORT,
        Ok(Ok(r)) => r,
    };
    std::slice::from_raw_parts_mut(out_data, n_bytes).copy_from_slice(&r.data);
    std::slice::from_raw_parts_mut(out_quality, n_bytes).copy_from_slice(&r.quality);
    std::slice::from_raw_parts_mut(out_llr, 8 * n_bytes).copy_from_slice(&r.llr);
    let (cr, ci) = (std::slice::from_raw_parts_mut(out_ch_re, nc), std::slice::from_raw_parts_mut(out_ch_im, nc));
    for (j, c) in r.channel.iter().enumerate() {
        cr[j] = c.re;
        ci[j] = c.im;
    }
    std::slice::from_raw_parts_mut(out_looks, nc).copy_from_slice(&r.channel_looks);
    let sc = std::slice::from_raw_parts_mut(out_scalars, 3);
    sc[0] = r.timing_offset;
    sc[1] = r.residual_hz;
    sc[2] = r.snr_db.unwrap_or(f64::NAN);
    OK
}

/// Every preamble in `samples` (sync.find_all_preambles at 48 kHz). Writes up to `cap`
/// results: start (sample index), score, frequency offset (Hz), header kind (1 = fast /
/// air, 0 = robust, -1 = blip not clear). Returns how many were FOUND (may be > cap: the
/// caller then calls again with bigger arrays), or a negative error.
///
/// # Safety
/// `samples` = n doubles; each output array has room for `cap` values.
#[no_mangle]
pub unsafe extern "C" fn phonon_find_preambles(samples: *const f64, n: usize, threshold: f64,
                                               out_start: *mut u64, out_score: *mut f64,
                                               out_df: *mut f64, out_kind: *mut i8,
                                               cap: usize) -> i64 {
    if samples.is_null() || out_start.is_null() || out_score.is_null() || out_df.is_null()
        || out_kind.is_null() {
        return ERR_NULL as i64;
    }
    let samples = std::slice::from_raw_parts(samples, n);
    let Ok(found) = catch_unwind(|| sync::find_all_preambles(samples, threshold)) else {
        return ERR_PANIC as i64;
    };
    let m = found.len().min(cap);
    let (st, sc) = (std::slice::from_raw_parts_mut(out_start, m), std::slice::from_raw_parts_mut(out_score, m));
    let (df, kd) = (std::slice::from_raw_parts_mut(out_df, m), std::slice::from_raw_parts_mut(out_kind, m));
    for (i, r) in found.iter().take(m).enumerate() {
        st[i] = r.start as u64;
        sc[i] = r.score;
        df[i] = r.freq_offset_hz;
        kd[i] = match r.fast_header { Some(true) => 1, Some(false) => 0, None => -1 };
    }
    found.len() as i64
}

/// A streaming dewarper (doppler.Dewarper) owned by the caller through a pointer.
/// Rust idiom: `Box::into_raw` hands the heap object to C and forgets it; `Box::from_raw`
/// in phonon_dewarper_free takes it back so Rust frees it. `out` keeps the samples the
/// last process / flush produced until the caller copies them (phonon_dewarper_take).
pub struct DewarperHandle {
    d: doppler::Dewarper,
    out: Vec<f64>,
}

/// A new dewarper for a pilot at `hz` (the air pilot's filters). Null on a panic.
#[no_mangle]
pub extern "C" fn phonon_dewarper_new(hz: f64) -> *mut DewarperHandle {
    match catch_unwind(|| doppler::Dewarper::new(hz)) {
        Ok(d) => Box::into_raw(Box::new(DewarperHandle { d, out: vec![] })),
        Err(_) => std::ptr::null_mut(),
    }
}

/// # Safety
/// `h` from phonon_dewarper_new, freed once; null is ignored.
#[no_mangle]
pub unsafe extern "C" fn phonon_dewarper_free(h: *mut DewarperHandle) {
    if !h.is_null() {
        drop(Box::from_raw(h));
    }
}

/// Feed n samples; returns how many output samples are ready (copy them with
/// phonon_dewarper_take before the next call), or a negative error.
///
/// # Safety
/// `h` a live handle, `x` = n doubles.
#[no_mangle]
pub unsafe extern "C" fn phonon_dewarper_process(h: *mut DewarperHandle, x: *const f64, n: usize) -> i64 {
    if h.is_null() || (x.is_null() && n > 0) {
        return ERR_NULL as i64;
    }
    let h = &mut *h;
    let x: &[f64] = if n == 0 { &[] } else { std::slice::from_raw_parts(x, n) };
    match catch_unwind(AssertUnwindSafe(|| h.d.process(x))) {
        Ok(out) => {
            h.out = out;
            h.out.len() as i64
        }
        Err(_) => ERR_PANIC as i64,
    }
}

/// What the filters still hold (Dewarper.flush); then as phonon_dewarper_process.
///
/// # Safety
/// `h` a live handle.
#[no_mangle]
pub unsafe extern "C" fn phonon_dewarper_flush(h: *mut DewarperHandle) -> i64 {
    if h.is_null() {
        return ERR_NULL as i64;
    }
    let h = &mut *h;
    match catch_unwind(AssertUnwindSafe(|| h.d.flush())) {
        Ok(out) => {
            h.out = out;
            h.out.len() as i64
        }
        Err(_) => ERR_PANIC as i64,
    }
}

/// Copy the ready output (its length = the last process / flush result) into `out`.
///
/// # Safety
/// `h` a live handle, `out` room for that many doubles.
#[no_mangle]
pub unsafe extern "C" fn phonon_dewarper_take(h: *mut DewarperHandle, out: *mut f64) -> i32 {
    if h.is_null() || out.is_null() {
        return ERR_NULL;
    }
    let h = &mut *h;
    std::slice::from_raw_parts_mut(out, h.out.len()).copy_from_slice(&h.out);
    h.out.clear();
    OK
}

/// Pilot state for the display and the receiver: bit 0 = locked (followed right now),
/// bit 1 = active (the gate has opened at least once). Negative = error.
///
/// # Safety
/// `h` a live handle.
#[no_mangle]
pub unsafe extern "C" fn phonon_dewarper_state(h: *const DewarperHandle) -> i32 {
    if h.is_null() {
        return ERR_NULL;
    }
    let t = &(*h).d.tracker;
    (t.locked() as i32) | ((t.active as i32) << 1)
}

/// A pilot tracker alone (doppler.PilotTracker), for ultra.Downconverter, which does its
/// own reading. `ultra` = 1: the ultra loop (pass 55 / stop 145 Hz), 0: the air loop.
/// Null on a panic. Freed with phonon_tracker_free.
#[no_mangle]
pub extern "C" fn phonon_tracker_new(hz: f64, ultra: i32) -> *mut doppler::PilotTracker {
    match catch_unwind(|| doppler::PilotTracker::new(hz, ultra != 0)) {
        Ok(t) => Box::into_raw(Box::new(t)),
        Err(_) => std::ptr::null_mut(),
    }
}

/// # Safety
/// `t` from phonon_tracker_new, freed once; null is ignored.
#[no_mangle]
pub unsafe extern "C" fn phonon_tracker_free(t: *mut doppler::PilotTracker) {
    if !t.is_null() {
        drop(Box::from_raw(t));
    }
}

/// Feed n samples; returns the length of the delay track now (copy it with
/// phonon_tracker_track), or a negative error.
///
/// # Safety
/// `t` a live tracker, `x` = n doubles.
#[no_mangle]
pub unsafe extern "C" fn phonon_tracker_process(t: *mut doppler::PilotTracker, x: *const f64, n: usize) -> i64 {
    if t.is_null() || (x.is_null() && n > 0) {
        return ERR_NULL as i64;
    }
    let t = &mut *t;
    let x: &[f64] = if n == 0 { &[] } else { std::slice::from_raw_parts(x, n) };
    match catch_unwind(AssertUnwindSafe(|| t.process(x))) {
        Ok(()) => t.dt.len() as i64,
        Err(_) => ERR_PANIC as i64,
    }
}

/// Copy the delay track: `out_t` (raw times) and `out_d` (delays), `n` values each,
/// n = the track's length (the last process / forget result).
///
/// # Safety
/// `t` a live tracker, outputs with room for n doubles.
#[no_mangle]
pub unsafe extern "C" fn phonon_tracker_track(t: *const doppler::PilotTracker, out_t: *mut f64,
                                              out_d: *mut f64, n: usize) -> i32 {
    if t.is_null() || out_t.is_null() || out_d.is_null() {
        return ERR_NULL;
    }
    let t = &*t;
    if n != t.dt.len() {
        return ERR_ARG;
    }
    std::slice::from_raw_parts_mut(out_t, n).copy_from_slice(&t.dt);
    std::slice::from_raw_parts_mut(out_d, n).copy_from_slice(&t.dd);
    OK
}

/// PilotTracker.forget_before; returns the track's new length.
///
/// # Safety
/// `t` a live tracker.
#[no_mangle]
pub unsafe extern "C" fn phonon_tracker_forget_before(t: *mut doppler::PilotTracker, before: f64) -> i64 {
    if t.is_null() {
        return ERR_NULL as i64;
    }
    let t = &mut *t;
    t.forget_before(before);
    t.dt.len() as i64
}

/// Bit 0 = locked, bit 1 = active (as phonon_dewarper_state); negative = error.
///
/// # Safety
/// `t` a live tracker.
#[no_mangle]
pub unsafe extern "C" fn phonon_tracker_state(t: *const doppler::PilotTracker) -> i32 {
    if t.is_null() {
        return ERR_NULL;
    }
    let t = &*t;
    (t.locked() as i32) | ((t.active as i32) << 1)
}

/// PilotTracker.latency (input samples).
///
/// # Safety
/// `t` a live tracker.
#[no_mangle]
pub unsafe extern "C" fn phonon_tracker_latency(t: *const doppler::PilotTracker) -> i64 {
    if t.is_null() {
        return ERR_NULL as i64;
    }
    (*t).latency() as i64
}
