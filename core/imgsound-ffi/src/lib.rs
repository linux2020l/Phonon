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

use imgsound_core::ldpc;

/// Version of THIS interface: native.py refuses a library with another one.
pub const ABI_VERSION: u32 = 1;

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
