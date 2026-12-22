//! The session audio's chunks as files (phonon_core::store::ChunkIo; stability plan P5):
//! the apps keep the audio a post-processing may need on disk, not in RAM.
//!
//! One file per chunk (10 s; 960 kB at 16 bits) in a folder the app gives (its temporary
//! folder), named `rx_<process>_<time>_<chunk>.pcm`: raw samples in the store's format.
//! Forgetting old audio = deleting whole files. Files of an app that died while listening
//! are deleted the next time a store opens (untouched for 10 minutes: a live one is
//! written every few hundred ms).

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use phonon_core::store::ChunkIo;

pub struct FileChunks {
    dir: PathBuf,
    prefix: String,
}

impl FileChunks {
    pub fn new(dir: &Path) -> Result<FileChunks, String> {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        remove_stale(dir);
        let t = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        Ok(FileChunks { dir: dir.to_path_buf(), prefix: format!("rx_{}_{t}", std::process::id()) })
    }

    fn path(&self, id: u64) -> PathBuf {
        self.dir.join(format!("{}_{id}.pcm", self.prefix))
    }
}

/// Chunk files nobody has written for 10 minutes: left by an app that died. Not this
/// process's own: a long listening's first chunks are still needed, and opening a recording
/// beside it makes a store too.
fn remove_stale(dir: &Path) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let old = e.metadata().and_then(|m| m.modified()).ok()
            .and_then(|t| t.elapsed().ok()).is_some_and(|age| age > Duration::from_secs(600));
        let own = name.starts_with(&format!("rx_{}_", std::process::id()));
        if name.starts_with("rx_") && name.ends_with(".pcm") && old && !own {
            let _ = fs::remove_file(e.path());
        }
    }
}

impl ChunkIo for FileChunks {
    fn append(&mut self, id: u64, bytes: &[u8]) -> Result<(), String> {
        let p = self.path(id);
        let mut f = OpenOptions::new().create(true).append(true).open(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        f.write_all(bytes).map_err(|e| format!("{}: {e}", p.display()))
    }

    fn read(&mut self, id: u64, offset: usize, len: usize) -> Result<Vec<u8>, String> {
        let p = self.path(id);
        let mut f = File::open(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        f.seek(SeekFrom::Start(offset as u64)).map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; len];
        f.read_exact(&mut buf).map_err(|e| format!("{}: {e}", p.display()))?;
        Ok(buf)
    }

    fn remove(&mut self, id: u64) {
        let _ = fs::remove_file(self.path(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use phonon_core::store::{AudioStore, SampleFormat, CHUNK_S};

    #[test]
    fn only_a_dead_apps_old_chunks_are_swept() {
        let dir = std::env::temp_dir().join(format!("phonon_sweep_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let old = SystemTime::now() - Duration::from_secs(3600);
        let own = format!("rx_{}_1_0.pcm", std::process::id());
        for (name, age) in [(own.as_str(), true), ("rx_1_1_0.pcm", true), ("rx_1_2_0.pcm", false), ("mine.pcm", true)] {
            let f = File::create(dir.join(name)).unwrap();
            if age {
                f.set_modified(old).unwrap();
            }
        }
        FileChunks::new(&dir).unwrap();
        let left = |n: &str| dir.join(n).exists();
        assert!(left(&own) && left("rx_1_2_0.pcm") && left("mine.pcm") && !left("rx_1_1_0.pcm"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_store_reads_back_its_audio_and_leaves_no_files() {
        let dir = std::env::temp_dir().join(format!("phonon_spool_test_{}", std::process::id()));
        let n = CHUNK_S * 48000 * 2 + 12345; // a bit over two chunks
        let x: Vec<f64> = (0..n).map(|i| ((i * 7) % 65536) as f64 / 32768.0 - 1.0).collect();
        {
            let mut s = AudioStore::new(SampleFormat::I16, Box::new(FileChunks::new(&dir).unwrap()));
            for piece in x.chunks(4800) {
                s.append(piece);
            }
            assert!(s.broken().is_none());
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);
            assert_eq!(s.read(1000, n).unwrap(), x[1000..]);
            s.discard_before((CHUNK_S * 48000 + 1) as u64);
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        } // dropped: its files go
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        let _ = fs::remove_dir(&dir);
    }
}
