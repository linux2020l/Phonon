//! The audio of a listening session, kept for the post-processing (stability plan P5,
//! 2026-11-30). Not normative.
//!
//! The streaming receiver decodes from a short window of recent audio; when a transmission
//! ends incomplete, the post-processing reads its audio again, window by window. That
//! audio must not live in RAM (an hour = 1.4 GB as f64), so it goes to an [`AudioStore`]:
//! - in the SOURCE's sample format ([`SampleFormat`]: the microphone's 16-bit now, 24-bit
//!   or float from a USB ADC later; the author's decision): lossless, and 4x smaller than
//!   f64 for 16-bit;
//! - in chunks of [`CHUNK_S`] seconds, so the old audio is forgotten a whole chunk at a
//!   time without rewriting anything ([`AudioStore::discard_before`]).
//!
//! The core does no file I/O itself (ARCHITECTURE 2): it defines the store and where its chunks
//! go ([`ChunkIo`]); [`MemoryChunks`] keeps them in memory (tests, short sessions), the
//! apps give files (phonon-jni `spool.rs`).

use std::collections::BTreeMap;

/// Seconds of audio per chunk: 480 000 samples, 960 kB at 16 bits.
pub const CHUNK_S: usize = 10;
const SR: usize = 48000;

/// How the samples are kept: the format the audio came in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleFormat {
    I16,
    I24,
    F32,
}

impl SampleFormat {
    pub fn bytes(self) -> usize {
        match self {
            SampleFormat::I16 => 2,
            SampleFormat::I24 => 3,
            SampleFormat::F32 => 4,
        }
    }

    /// One sample (-1..1, as the receiver uses) as bytes, little-endian. Exact for audio
    /// that came in this format: a 16-bit sample v arrives as v / 32768 and is stored as v.
    pub fn put(self, x: f64, out: &mut Vec<u8>) {
        match self {
            SampleFormat::I16 => {
                let v = (x * 32768.0).round().clamp(-32768.0, 32767.0) as i16;
                out.extend_from_slice(&v.to_le_bytes());
            }
            SampleFormat::I24 => {
                let v = (x * 8388608.0).round().clamp(-8388608.0, 8388607.0) as i32;
                out.extend_from_slice(&v.to_le_bytes()[..3]);
            }
            SampleFormat::F32 => out.extend_from_slice(&(x as f32).to_le_bytes()),
        }
    }

    /// The sample back from its bytes.
    pub fn get(self, b: &[u8]) -> f64 {
        match self {
            SampleFormat::I16 => i16::from_le_bytes([b[0], b[1]]) as f64 / 32768.0,
            // the 3 bytes as the top of an i32: the sign comes along
            SampleFormat::I24 => (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f64 / 8388608.0,
            SampleFormat::F32 => f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
        }
    }
}

/// Where the chunks live: chunk `id` is created by its first write, grows by appends,
/// and is read in parts and removed as a whole.
pub trait ChunkIo {
    fn append(&mut self, id: u64, bytes: &[u8]) -> Result<(), String>;
    fn read(&mut self, id: u64, offset: usize, len: usize) -> Result<Vec<u8>, String>;
    fn remove(&mut self, id: u64);
}

/// Chunks in memory.
#[derive(Default)]
pub struct MemoryChunks(BTreeMap<u64, Vec<u8>>);

impl ChunkIo for MemoryChunks {
    fn append(&mut self, id: u64, bytes: &[u8]) -> Result<(), String> {
        self.0.entry(id).or_default().extend_from_slice(bytes);
        Ok(())
    }

    fn read(&mut self, id: u64, offset: usize, len: usize) -> Result<Vec<u8>, String> {
        let c = self.0.get(&id).ok_or(format!("no chunk {id}"))?;
        c.get(offset..offset + len).map(|s| s.to_vec()).ok_or(format!("chunk {id}: {offset}+{len} beyond its end"))
    }

    fn remove(&mut self, id: u64) {
        self.0.remove(&id);
    }
}

/// The session's audio by absolute sample index (0 = the first sample ever appended).
pub struct AudioStore {
    format: SampleFormat,
    io: Box<dyn ChunkIo + Send>,
    /// the first chunk still kept, and the samples appended so far
    first_chunk: u64,
    end: u64,
    /// where the audio restarted after the last clear(): its chunk holds the samples from
    /// here on only (its bytes begin at this sample, not at the chunk's first)
    restart: u64,
    /// a write that failed (disk full ...): the store stops taking audio, the receiver
    /// goes on without post-processing of what is missing
    broken: Option<String>,
}

impl AudioStore {
    pub fn new(format: SampleFormat, io: Box<dyn ChunkIo + Send>) -> AudioStore {
        AudioStore { format, io, first_chunk: 0, end: 0, restart: 0, broken: None }
    }

    /// In memory (tests).
    pub fn in_memory(format: SampleFormat) -> AudioStore {
        AudioStore::new(format, Box::new(MemoryChunks::default()))
    }

    pub fn format(&self) -> SampleFormat {
        self.format
    }

    fn chunk_len() -> u64 {
        (CHUNK_S * SR) as u64
    }

    /// The first sample still kept.
    pub fn start(&self) -> u64 {
        (self.first_chunk * Self::chunk_len()).max(self.restart).min(self.end)
    }

    /// Where sample i is in its chunk's bytes (in samples).
    fn offset_in_chunk(&self, i: u64) -> u64 {
        let cl = Self::chunk_len();
        let first_of_chunk = if i / cl == self.restart / cl { self.restart } else { i / cl * cl };
        i - first_of_chunk
    }

    /// One past the last sample appended.
    pub fn end(&self) -> u64 {
        self.end
    }

    /// Why the store stopped taking audio, if it did.
    pub fn broken(&self) -> Option<&str> {
        self.broken.as_deref()
    }

    /// Add samples at the end (split at chunk borders).
    pub fn append(&mut self, x: &[f64]) {
        if self.broken.is_some() {
            self.end += x.len() as u64; // the indices go on; reads of this part fail
            return;
        }
        let cl = Self::chunk_len();
        let mut rest = x;
        let mut bytes = Vec::with_capacity(x.len().min(cl as usize) * self.format.bytes());
        while !rest.is_empty() {
            let id = self.end / cl;
            let room = (cl - self.end % cl) as usize;
            let (now, later) = rest.split_at(room.min(rest.len()));
            bytes.clear();
            for &v in now {
                self.format.put(v, &mut bytes);
            }
            if let Err(e) = self.io.append(id, &bytes) {
                self.broken = Some(e);
                self.end += rest.len() as u64;
                return;
            }
            self.end += now.len() as u64;
            rest = later;
        }
    }

    /// Samples [from, from + n), clipped to what is kept (so it may be shorter or empty).
    pub fn read(&mut self, from: u64, n: usize) -> Result<Vec<f64>, String> {
        let cl = Self::chunk_len();
        let a = from.max(self.start());
        let b = (from + n as u64).min(self.end);
        let mut out = Vec::with_capacity(b.saturating_sub(a) as usize);
        let bw = self.format.bytes();
        let mut i = a;
        while i < b {
            let id = i / cl;
            let off = self.offset_in_chunk(i) as usize;
            let take = ((cl - i % cl).min(b - i)) as usize;
            let bytes = self.io.read(id, off * bw, take * bw)?;
            out.extend(bytes.chunks_exact(bw).map(|s| self.format.get(s)));
            i += take as u64;
        }
        Ok(out)
    }

    /// Forget the samples before `index`: the whole chunks before it (a little more than
    /// asked may stay).
    pub fn discard_before(&mut self, index: u64) {
        let keep_from = index.min(self.end) / Self::chunk_len();
        while self.first_chunk < keep_from {
            self.io.remove(self.first_chunk);
            self.first_chunk += 1;
        }
    }

    /// Forget everything (the end of listening): the indices go on.
    pub fn clear(&mut self) {
        let last = self.end.div_ceil(Self::chunk_len());
        while self.first_chunk < last {
            self.io.remove(self.first_chunk);
            self.first_chunk += 1;
        }
        self.first_chunk = self.end / Self::chunk_len();
        self.restart = self.end;
    }
}

impl Drop for AudioStore {
    /// The chunks are temporary: a file store leaves nothing behind.
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_format_keeps_its_own_samples_exactly() {
        let i16s: Vec<f64> = [-32768i32, -1, 0, 1, 12345, 32767].iter().map(|&v| v as f64 / 32768.0).collect();
        let i24s: Vec<f64> = [-8388608i32, -1, 0, 1, 1234567, 8388607].iter().map(|&v| v as f64 / 8388608.0).collect();
        let f32s: Vec<f64> = [-1.0f32, -1e-7, 0.0, 0.3, 0.999_999].iter().map(|&v| v as f64).collect();
        for (fmt, x) in [(SampleFormat::I16, i16s), (SampleFormat::I24, i24s), (SampleFormat::F32, f32s)] {
            let mut s = AudioStore::in_memory(fmt);
            s.append(&x);
            assert_eq!(s.read(0, x.len()).unwrap(), x, "{fmt:?}");
        }
        // out of range is clipped, not wrapped
        let mut s = AudioStore::in_memory(SampleFormat::I16);
        s.append(&[1.5, -1.5]);
        assert_eq!(s.read(0, 2).unwrap(), vec![32767.0 / 32768.0, -1.0]);
    }

    #[test]
    fn reads_across_chunks_and_forgets_whole_chunks() {
        let cl = CHUNK_S * SR;
        let mut s = AudioStore::in_memory(SampleFormat::I16);
        // 2.5 chunks in uneven pieces, every sample its own index (mod 2^15)
        let x: Vec<f64> = (0..cl * 5 / 2).map(|i| (i % 32768) as f64 / 32768.0).collect();
        for piece in x.chunks(4801) {
            s.append(piece);
        }
        assert_eq!(s.end(), x.len() as u64);
        let r = s.read(cl as u64 - 10, 20).unwrap();
        assert_eq!(r, x[cl - 10..cl + 10]);
        assert_eq!(s.read(x.len() as u64 - 5, 100).unwrap(), x[x.len() - 5..]); // clipped at the end
        s.discard_before(cl as u64 + 5); // chunk 0 goes, chunk 1 stays whole
        assert_eq!(s.start(), cl as u64);
        assert_eq!(s.read(0, cl + 3).unwrap(), x[cl..cl + 3]); // clipped at the start
        s.clear();
        assert_eq!(s.read(0, x.len()).unwrap(), Vec::<f64>::new());
        s.append(&[0.5]); // the indices go on
        assert_eq!(s.read(x.len() as u64, 1).unwrap(), vec![0.5]);
    }

    struct Full;
    impl ChunkIo for Full {
        fn append(&mut self, _: u64, _: &[u8]) -> Result<(), String> {
            Err("disk full".into())
        }
        fn read(&mut self, _: u64, _: usize, _: usize) -> Result<Vec<u8>, String> {
            Err("nothing".into())
        }
        fn remove(&mut self, _: u64) {}
    }

    #[test]
    fn a_failing_store_says_so_and_keeps_counting() {
        let mut s = AudioStore::new(SampleFormat::I16, Box::new(Full));
        s.append(&[0.0; 100]);
        assert_eq!(s.broken(), Some("disk full"));
        assert_eq!(s.end(), 100);
    }
}
