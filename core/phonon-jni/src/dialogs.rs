//! The PC's file dialogs (Windows: the system's own Explorer dialogs through rfd /
//! IFileDialog; the Kotlin side falls back to Java's when this returns "unsupported").
//! Each returns the chosen path, "" when cancelled, or an Err elsewhere.

#[cfg(windows)]
mod imp {
    use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle};
    use rfd::FileDialog;

    /// The app's window: a dialog that belongs to none can lose its place to it the moment it opens (run 60: it showed for a
    /// part of a second and was gone).
    struct Owner(std::num::NonZeroIsize);

    impl HasWindowHandle for Owner {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            // SAFETY: the app's window, alive while its dialog is open (the dialog is modal to it); Windows refuses a dead handle
            Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(self.0))) })
        }
    }

    impl HasDisplayHandle for Owner {
        fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> { Ok(DisplayHandle::windows()) }
    }

    fn dialog(title: &str) -> FileDialog {
        let d = FileDialog::new().set_title(title);
        match crate::window::front() { Some(h) => d.set_parent(&Owner(h)), None => d }
    }

    fn with_filter(d: FileDialog, kind: &str) -> FileDialog {
        match kind {
            "image" => d.add_filter("Pictures", &["jpg", "jpeg", "png", "webp", "heic", "heif", "bmp", "gif", "tif", "tiff"])
                        .add_filter("All files", &["*"]),
            "audio" => d.add_filter("Audio", &["wav", "m4a", "mp3", "ogg", "opus", "flac", "aac"])
                        .add_filter("All files", &["*"]),
            _ => d,
        }
    }

    pub fn open(title: &str, kind: &str) -> Result<String, String> {
        let d = with_filter(dialog(title), kind);
        Ok(d.pick_file().map(|p| p.display().to_string()).unwrap_or_default())
    }

    /// Several files (the transmit queue): their paths one per line, "" = cancelled.
    pub fn open_many(title: &str, kind: &str) -> Result<String, String> {
        let d = with_filter(dialog(title), kind);
        Ok(d.pick_files().map(|v| v.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n"))
            .unwrap_or_default())
    }

    pub fn save(title: &str, name: &str) -> Result<String, String> {
        let d = dialog(title).set_file_name(name);
        Ok(d.save_file().map(|p| p.display().to_string()).unwrap_or_default())
    }

    pub fn folder(title: &str, start: &str) -> Result<String, String> {
        let mut d = dialog(title);
        if !start.is_empty() {
            d = d.set_directory(start);
        }
        Ok(d.pick_folder().map(|p| p.display().to_string()).unwrap_or_default())
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn open(_: &str, _: &str) -> Result<String, String> { Err("unsupported".into()) }
    pub fn open_many(_: &str, _: &str) -> Result<String, String> { Err("unsupported".into()) }
    pub fn save(_: &str, _: &str) -> Result<String, String> { Err("unsupported".into()) }
    pub fn folder(_: &str, _: &str) -> Result<String, String> { Err("unsupported".into()) }
}

pub use imp::{folder, open, open_many, save};
