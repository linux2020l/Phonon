//! The PC's file dialogs (Windows: the system's own Explorer dialogs through rfd /
//! IFileDialog; the Kotlin side falls back to Java's when this returns "unsupported").
//! Each returns the chosen path, "" when cancelled, or an Err elsewhere.

#[cfg(windows)]
mod imp {
    use rfd::FileDialog;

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
        let d = with_filter(FileDialog::new().set_title(title), kind);
        Ok(d.pick_file().map(|p| p.display().to_string()).unwrap_or_default())
    }

    /// Several files (the transmit queue): their paths one per line, "" = cancelled.
    pub fn open_many(title: &str, kind: &str) -> Result<String, String> {
        let d = with_filter(FileDialog::new().set_title(title), kind);
        Ok(d.pick_files().map(|v| v.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n"))
            .unwrap_or_default())
    }

    pub fn save(title: &str, name: &str) -> Result<String, String> {
        let d = FileDialog::new().set_title(title).set_file_name(name);
        Ok(d.save_file().map(|p| p.display().to_string()).unwrap_or_default())
    }

    pub fn folder(title: &str, start: &str) -> Result<String, String> {
        let mut d = FileDialog::new().set_title(title);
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
