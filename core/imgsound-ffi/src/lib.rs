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

use imgsound_core::{demap, ldpc, resample};

/// Version of THIS interface: native.py refuses a library with another one.
pub const ABI_VERSION: u32 = 3;

pub const OK: i32 = 0;
pub const ERR_NULL: i32 = -1;
pub const ERR_ARG: i32 = -2;
pub const ERR_PANIC: i32 = -3;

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
