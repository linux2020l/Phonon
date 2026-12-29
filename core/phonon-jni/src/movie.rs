//! A video file read by Windows itself (Media Foundation: mp4, mov, wmv, mkv, whatever codecs this Windows has), its frames
//! small and in order, for the video sent by sound (DECISIONS E15). Android reads them with its own classes.
//!
//! open(path) -> {"width", "height", "seconds"} (as shown: turned); frame(t, w, h) -> RGB of the frame shown at `t` seconds,
//! t never going back (empty: the end); close(). One at a time.

#[cfg(windows)]
mod imp {
    use std::sync::Mutex;
    use windows::core::HSTRING;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    const STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    /// A side longer than this is not a picture we can hold.
    const MAX_SIDE: usize = 8192;

    /// How the decoded pictures lie in memory.
    #[derive(Clone, Copy)]
    struct Form {
        w: usize,
        h: usize,
        /// the shown part's corner
        x0: usize,
        y0: usize,
        /// quarter turns still to make, counter-clockwise as Media Foundation counts them
        turn: u32,
        stride: isize,
    }

    struct Movie {
        reader: IMFSourceReader,
        form: Form,
        now: Option<IMFSample>,
        /// the frame after it, and its time
        ahead: Option<(f64, IMFSample)>,
        end: bool,
    }

    // SAFETY: made and used in the multi-threaded apartment only (init), where any thread may call them
    unsafe impl Send for Movie {}

    static MOVIE: Mutex<Option<Movie>> = Mutex::new(None);

    fn text(e: windows::core::Error) -> String {
        format!("Windows cannot read this video: {}", e.message())
    }

    fn init() {
        // SAFETY: plain start calls; a second one on the same thread changes nothing
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let _ = MFStartup(MF_VERSION, 0);
        }
    }

    fn form(t: &IMFMediaType) -> Result<Form, String> {
        // SAFETY: attributes of a live media type, read into locals of the size said
        unsafe {
            let size = t.GetUINT64(&MF_MT_FRAME_SIZE).map_err(text)?;
            let (cw, ch) = ((size >> 32) as usize, size as u32 as usize);
            let turn = t.GetUINT32(&MF_MT_VIDEO_ROTATION).unwrap_or(0) / 90 % 4;
            let stride = t.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(cw as isize * 4, |s| s as i32 as isize);
            let (mut w, mut h, mut x0, mut y0) = (cw, ch, 0, 0);
            // (1080 rows are coded as 1088: the shown part; MFVideoArea: x, y as (fraction u16, value i16), then a SIZE)
            let mut a = [0u8; 16];
            if t.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut a, None).is_ok() {
                let i16_at = |i: usize| i16::from_le_bytes([a[i], a[i + 1]]).max(0) as usize;
                let i32_at = |i: usize| i32::from_le_bytes(a[i..i + 4].try_into().unwrap()).max(0) as usize;
                let (x, y, aw, ah) = (i16_at(2), i16_at(6), i32_at(8), i32_at(12));
                if aw > 0 && ah > 0 && x + aw <= cw && y + ah <= ch {
                    (w, h, x0, y0) = (aw, ah, x, y);
                }
            }
            if w == 0 || h == 0 || cw > MAX_SIDE || ch > MAX_SIDE || stride.unsigned_abs() < cw * 4 {
                return Err(format!("a video of {cw}x{ch} cannot be read"));
            }
            Ok(Form { w, h, x0, y0, turn, stride })
        }
    }

    pub fn open(path: &str) -> Result<String, String> {
        init();
        // SAFETY: Media Foundation calls on objects made here, all pointers to live locals
        let (m, seconds) = unsafe {
            let mut attr = None;
            MFCreateAttributes(&mut attr, 1).map_err(text)?;
            let attr = attr.ok_or("no attributes")?;
            attr.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).map_err(text)?;
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), &attr).map_err(text)?;
            let want = MFCreateMediaType().map_err(text)?;
            want.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(text)?;
            want.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(text)?;
            reader.SetCurrentMediaType(STREAM, None, &want).map_err(text)?;
            let form = form(&reader.GetCurrentMediaType(STREAM).map_err(text)?)?;
            let length = reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
                .ok().and_then(|v| u64::try_from(&v).ok()).unwrap_or(0);
            (Movie { reader, form, now: None, ahead: None, end: false }, length as f64 / 1e7)
        };
        let (w, h) = if m.form.turn % 2 == 1 { (m.form.h, m.form.w) } else { (m.form.w, m.form.h) };
        *MOVIE.lock().unwrap_or_else(|e| e.into_inner()) = Some(m);
        Ok(serde_json::json!({ "width": w, "height": h, "seconds": seconds }).to_string())
    }

    impl Movie {
        fn read(&mut self) -> Result<Option<(f64, IMFSample)>, String> {
            while !self.end {
                let (mut flags, mut at, mut sample) = (0u32, 0i64, None);
                // SAFETY: the reader lives in self; the pointers are to locals
                unsafe {
                    self.reader.ReadSample(STREAM, 0, None, Some(&mut flags), Some(&mut at), Some(&mut sample)).map_err(text)?;
                    if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                        self.form = form(&self.reader.GetCurrentMediaType(STREAM).map_err(text)?)?;
                    }
                }
                self.end = flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0) as u32 != 0;
                if let Some(s) = sample { return Ok(Some((at as f64 / 1e7, s))); }
            }
            Ok(None)
        }

        fn frame(&mut self, t: f64, w: usize, h: usize) -> Result<Vec<u8>, String> {
            loop {
                if self.ahead.is_none() {
                    self.ahead = self.read()?;
                    if self.ahead.is_none() { self.now = None; return Ok(vec![]); }
                }
                // (the first frame is shown from the start, whatever its time)
                if self.now.is_none() || self.ahead.as_ref().is_some_and(|a| a.0 <= t + 1e-3) {
                    self.now = self.ahead.take().map(|a| a.1);
                } else { break; }
            }
            let s = self.now.as_ref().ok_or("no frame")?;
            let f = self.form;
            // SAFETY: the buffer is locked for as long as its bytes are read; `row` stays inside `len`
            unsafe {
                let b = s.ConvertToContiguousBuffer().map_err(text)?;
                let (mut p, mut len) = (std::ptr::null_mut(), 0u32);
                b.Lock(&mut p, None, Some(&mut len)).map_err(text)?;
                let bytes = std::slice::from_raw_parts(p, len as usize);
                let out = small(bytes, f, w, h);
                let _ = b.Unlock();
                out.ok_or_else(|| "a frame shorter than its size".into())
            }
        }
    }

    /// BGRX as decoded -> RGB of w x h, turned: every pixel the mean of up to 4 x 4 points of its area.
    fn small(b: &[u8], f: Form, w: usize, h: usize) -> Option<Vec<u8>> {
        let pitch = f.stride.unsigned_abs();
        let rows = b.len() / pitch;
        if rows < f.y0 + f.h || pitch < (f.x0 + f.w) * 4 { return None; }
        let (sw, sh) = if f.turn % 2 == 1 { (f.h, f.w) } else { (f.w, f.h) };
        let points = |n: usize, m: usize| (n / m).clamp(1, 4);
        let (px, py) = (points(sw, w), points(sh, h));
        let mut out = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                let mut sum = [0u32; 3];
                for j in 0..py {
                    for i in 0..px {
                        let u = ((x * px + i) * 2 + 1) * sw / (2 * w * px);
                        let v = ((y * py + j) * 2 + 1) * sh / (2 * h * py);
                        // where the shown point (u, v) lies in the stored picture
                        let (c, r) = match f.turn {
                            0 => (u, v),
                            1 => (f.w - 1 - v, u),
                            2 => (f.w - 1 - u, f.h - 1 - v),
                            _ => (v, f.h - 1 - u),
                        };
                        let r = if f.stride < 0 { rows - 1 - (r + f.y0) } else { r + f.y0 };
                        let at = r * pitch + (c + f.x0) * 4;
                        (0..3).for_each(|k| sum[k] += b[at + 2 - k] as u32);
                    }
                }
                let n = (px * py) as u32;
                out.extend(sum.map(|s| ((s + n / 2) / n) as u8));
            }
        }
        Some(out)
    }

    pub fn frame(t: f64, w: usize, h: usize) -> Result<Vec<u8>, String> {
        init();
        if w == 0 || h == 0 || w * h > phonon_core::video::MAX_PIXELS { return Err(format!("a frame of {w}x{h}")); }
        MOVIE.lock().unwrap_or_else(|e| e.into_inner()).as_mut().ok_or("no video is open")?.frame(t, w, h)
    }

    pub fn close() {
        *MOVIE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// A 4 x 2 picture whose top left is red and top right is blue, in every turn and row order.
        #[test]
        fn a_frame_is_turned_as_shown() {
            let px = |r: usize, c: usize| -> [u8; 4] { match (r, c < 2) { (0, true) => [0, 0, 255, 0], (0, false) => [255, 0, 0, 0], _ => [0, 255, 0, 0] } };
            let form = |turn, stride| Form { w: 4, h: 2, x0: 0, y0: 0, turn, stride };
            let down: Vec<u8> = (0..2).flat_map(|r| (0..4).flat_map(move |c| px(r, c))).collect();
            let up: Vec<u8> = (0..2).rev().flat_map(|r| (0..4).flat_map(move |c| px(r, c))).collect();
            let (red, blue, green) = ([255, 0, 0], [0, 0, 255], [0, 255, 0]);
            assert_eq!(small(&down, form(0, 16), 2, 2).unwrap(), [red, blue, green, green].concat());
            assert_eq!(small(&up, form(0, -16), 2, 2).unwrap(), [red, blue, green, green].concat());
            // counter-clockwise a quarter: the right side comes to the top, the top to the left
            assert_eq!(small(&down, form(1, 16), 2, 2).unwrap(), [blue, green, red, green].concat());
            assert_eq!(small(&down, form(2, 16), 2, 2).unwrap(), [green, green, blue, red].concat());
            assert_eq!(small(&down, form(3, 16), 2, 2).unwrap(), [green, red, green, blue].concat());
            assert!(small(&down[..20], form(0, 16), 2, 2).is_none());
        }
    }
}

#[cfg(windows)]
pub use imp::{close, frame, open};

#[cfg(not(windows))]
pub fn open(_: &str) -> Result<String, String> { Err("Android reads videos by itself".into()) }
#[cfg(not(windows))]
pub fn frame(_: f64, _: usize, _: usize) -> Result<Vec<u8>, String> { Err("no video is open".into()) }
#[cfg(not(windows))]
pub fn close() {}
