//! The PC window's title bar in the app's theme. Windows draws the title bar itself (not
//! Compose), white by default even in a dark app: DWM attributes make it dark (Windows 10
//! 1809+) and give it the app's own colours (Windows 11). Every visible top-level window of
//! this process gets them; returns how many (0 = the window is not there yet, try again).
//! Elsewhere (Android, other systems) it does nothing.

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    type Hwnd = *mut c_void;

    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(cb: extern "system" fn(Hwnd, isize) -> i32, lp: isize) -> i32;
        fn GetWindowThreadProcessId(h: Hwnd, pid: *mut u32) -> u32;
        fn IsWindowVisible(h: Hwnd) -> i32;
    }
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(h: Hwnd, attr: u32, value: *const c_void, size: u32) -> i32;
    }

    const USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const CAPTION_COLOR: u32 = 35;
    const TEXT_COLOR: u32 = 36;

    struct Want { pid: u32, dark: i32, caption: u32, text: u32, n: usize }

    extern "system" fn each(h: Hwnd, lp: isize) -> i32 {
        // SAFETY: lp is the &mut Want passed to EnumWindows below, alive for the whole call
        let w = unsafe { &mut *(lp as *mut Want) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(h, &mut pid) };
        if pid == w.pid && unsafe { IsWindowVisible(h) } != 0 {
            unsafe {
                DwmSetWindowAttribute(h, USE_IMMERSIVE_DARK_MODE, &w.dark as *const i32 as *const c_void, 4);
                // ignored before Windows 11 (the dark mode above still applies)
                DwmSetWindowAttribute(h, CAPTION_COLOR, &w.caption as *const u32 as *const c_void, 4);
                DwmSetWindowAttribute(h, TEXT_COLOR, &w.text as *const u32 as *const c_void, 4);
            }
            w.n += 1;
        }
        1 // go on
    }

    /// 0xRRGGBB -> COLORREF (0x00BBGGRR)
    fn colorref(rgb: u32) -> u32 { ((rgb & 0xFF) << 16) | (rgb & 0xFF00) | ((rgb >> 16) & 0xFF) }

    extern "system" fn first(h: Hwnd, lp: isize) -> i32 {
        // SAFETY: lp is the &mut Hwnd passed to EnumWindows below, alive for the whole call
        let found = unsafe { &mut *(lp as *mut Hwnd) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(h, &mut pid) };
        if pid != std::process::id() || unsafe { IsWindowVisible(h) } == 0 { return 1; }
        *found = h;
        0 // enough
    }

    pub fn front() -> Option<std::num::NonZeroIsize> {
        let mut h: Hwnd = std::ptr::null_mut();
        // (from the topmost down: the one the user has just clicked, or ours under another program's)
        unsafe { EnumWindows(first, &mut h as *mut Hwnd as isize) };
        std::num::NonZeroIsize::new(h as isize)
    }

    pub fn set(dark: bool, caption: u32, text: u32) -> usize {
        let mut w = Want { pid: std::process::id(), dark: dark as i32, caption: colorref(caption), text: colorref(text), n: 0 };
        unsafe { EnumWindows(each, &mut w as *mut Want as isize) };
        w.n
    }
}

/// This process's topmost visible window (HWND).
#[cfg(windows)]
pub fn front() -> Option<std::num::NonZeroIsize> {
    imp::front()
}

/// Paint this process's windows' title bars; returns how many windows got it.
pub fn set_caption(dark: bool, caption_rgb: u32, text_rgb: u32) -> usize {
    #[cfg(windows)]
    { imp::set(dark, caption_rgb, text_rgb) }
    #[cfg(not(windows))]
    { let _ = (dark, caption_rgb, text_rgb); 0 }
}
