//! AV1 pictures: decoding through dav1d (DECISIONS E8).
//!
//! dav1d is the reference-quality AV1 decoder of VideoLAN (C, BSD-2), built with Phonon's
//! keep-partial patch (core/third_party/dav1d): a damaged stream still gives the rows
//! decoded before the damage, which the receive screen shows (the rest is masked by the
//! caller). Rust's port rav1d was rejected: it aborts the whole process on some damaged
//! streams (a panic inside an `extern "C"` function cannot be caught).
//!
//! The C layer (phonon_dav1d.c) gives three plain functions; this module wraps them in a
//! safe API: [`decode`] returns the picture's planes or `None`.

use std::ffi::c_int;

#[repr(C)]
struct PhononAv1 {
    _private: [u8; 0],
}

extern "C" {
    fn phonon_av1_decode(data: *const u8, len: usize, keep_partial: c_int, max_pixels: u32,
                         out: *mut *mut PhononAv1, w: *mut c_int, h: *mut c_int, layout: *mut c_int) -> c_int;
    fn phonon_av1_plane_size(p: *const PhononAv1, plane: c_int, pw: *mut c_int, ph: *mut c_int) -> usize;
    fn phonon_av1_plane(p: *const PhononAv1, plane: c_int, dst: *mut u8, cap: usize) -> c_int;
    fn phonon_av1_free(p: *mut PhononAv1);
    fn phonon_av1_open(max_pixels: u32) -> *mut Dav1dContext;
    fn phonon_av1_close(c: *mut Dav1dContext);
    fn phonon_av1_push(c: *mut Dav1dContext, data: *const u8, len: usize, out: *mut *mut PhononAv1,
                       w: *mut c_int, h: *mut c_int, layout: *mut c_int) -> c_int;
}

#[repr(C)]
struct Dav1dContext {
    _private: [u8; 0],
}

/// A decoder that keeps its state from frame to frame (video.rs).
pub struct Decoder(*mut Dav1dContext);

// SAFETY: one thread, no thread-local state: it may move with its owner, and `push` takes it exclusively
unsafe impl Send for Decoder {}

impl Decoder {
    pub fn new(max_pixels: usize) -> Option<Decoder> {
        // SAFETY: no pointer goes in; a null one coming back is not kept
        let c = unsafe { phonon_av1_open(u32::try_from(max_pixels).unwrap_or(u32::MAX)) };
        (!c.is_null()).then_some(Decoder(c))
    }

    /// The next frame's bytes (a temporal unit) and its picture.
    pub fn push(&mut self, obu: &[u8]) -> Option<Planes> {
        let (mut p, mut w, mut h, mut layout) = (std::ptr::null_mut(), 0, 0, 0);
        // SAFETY: self.0 is open; the other pointers are valid for the call, and dav1d copies the input
        let r = unsafe { phonon_av1_push(self.0, obu.as_ptr(), obu.len(), &mut p, &mut w, &mut h, &mut layout) };
        if r != 0 || p.is_null() { None } else { planes(Guard(p), w, h, layout) }
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: opened in new, closed only here; every picture was copied and freed in push
        unsafe { phonon_av1_close(self.0) }
    }
}

/// How the colour planes are sampled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// grey only (no U, V)
    I400,
    /// U, V at half width and half height
    I420,
    /// U, V at half width
    I422,
    /// U, V at full size
    I444,
}

/// A decoded picture: 8-bit planes stored row after row (no padding).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planes {
    pub width: usize,
    pub height: usize,
    pub layout: Layout,
    pub y: Vec<u8>,
    /// empty for [`Layout::I400`]
    pub u: Vec<u8>,
    pub v: Vec<u8>,
}

/// Frees the C picture however the function is left.
struct Guard(*mut PhononAv1);

impl Drop for Guard {
    fn drop(&mut self) {
        // SAFETY: the pointer came from phonon_av1_decode and is freed only here
        unsafe { phonon_av1_free(self.0) }
    }
}

/// Decodes one AV1 still picture (raw OBUs, as sent in Phonon). `max_pixels` caps the size
/// the stream may claim (the caller knows the expected size from the header). With
/// `keep_partial` a damaged stream gives the rows decoded before the damage and undefined
/// rows below (the caller finds and masks them: two decodes with different fillers agree
/// only where the data was known). `None`: no picture (refused, too large, not 8-bit).
pub fn decode(obu: &[u8], keep_partial: bool, max_pixels: usize) -> Option<Planes> {
    let cap = u32::try_from(max_pixels).unwrap_or(u32::MAX);
    let (mut p, mut w, mut h, mut layout) = (std::ptr::null_mut(), 0, 0, 0);
    // SAFETY: the pointers are valid for the call; dav1d copies the input
    let r = unsafe { phonon_av1_decode(obu.as_ptr(), obu.len(), keep_partial as c_int, cap,
                                       &mut p, &mut w, &mut h, &mut layout) };
    if r != 0 || p.is_null() {
        return None;
    }
    planes(Guard(p), w, h, layout)
}

/// The picture's planes, copied out of dav1d's.
fn planes(guard: Guard, w: c_int, h: c_int, layout: c_int) -> Option<Planes> {
    let layout = match layout {
        0 => Layout::I400,
        1 => Layout::I420,
        2 => Layout::I422,
        3 => Layout::I444,
        _ => return None,
    };
    let plane = |i: c_int| -> Option<Vec<u8>> {
        let (mut pw, mut ph) = (0, 0);
        // SAFETY: guard.0 is a live picture
        let n = unsafe { phonon_av1_plane_size(guard.0, i, &mut pw, &mut ph) };
        if n == 0 {
            return Some(Vec::new());
        }
        let mut v = vec![0u8; n];
        // SAFETY: v has n bytes, the size the C side checks against
        (unsafe { phonon_av1_plane(guard.0, i, v.as_mut_ptr(), v.len()) } == 0).then_some(v)
    };
    Some(Planes { width: w as usize, height: h as usize, layout, y: plane(0)?, u: plane(1)?, v: plane(2)? })
}

impl Planes {
    /// RGB (8 bits each, row after row) by the BT.601 matrix in full range, as Phonon's
    /// AV1 pictures are sent; chroma of 4:2:0 / 4:2:2 is taken from the nearest sample.
    pub fn to_rgb(&self) -> Vec<u8> {
        let (w, h) = (self.width, self.height);
        let mut out = Vec::with_capacity(w * h * 3);
        let cw = if self.layout == Layout::I444 { w } else { w.div_ceil(2) };
        for r in 0..h {
            let cr = if self.layout == Layout::I420 { r / 2 } else { r };
            for c in 0..w {
                let y = self.y[r * w + c] as f32;
                let (cb, crv) = if self.layout == Layout::I400 {
                    (0.0, 0.0)
                } else {
                    let cc = if self.layout == Layout::I444 { c } else { c / 2 };
                    (self.u[cr * cw + cc] as f32 - 128.0, self.v[cr * cw + cc] as f32 - 128.0)
                };
                for x in [y + 1.402 * crv, y - 0.344_136 * cb - 0.714_136 * crv, y + 1.772 * cb] {
                    out.push(x.round().clamp(0.0, 255.0) as u8);
                }
            }
        }
        out
    }
}
