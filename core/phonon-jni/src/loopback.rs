//! Recording what the PC plays (WASAPI loopback, Windows): a WebSDR in the browser or an SDR
//! program goes straight into the receiver, no virtual cable or "Stereo Mix" needed (the
//! author, 2026-11-29). cpal (Apache-2.0) opens an OUTPUT device for input, which WASAPI
//! turns into a loopback capture of everything mixed into it.
//!
//! loopback_devices() -> JSON [name...] (the outputs); loopback_start(name) starts it
//! ("" = the default output); loopback_read() -> PCM16 mono 48 kHz bytes since the last
//! read; loopback_stop(). Converted here: channels averaged, any rate linearly resampled to
//! 48 kHz. WASAPI sends nothing while nothing plays: those gaps are filled with silence by
//! the wall clock, so the receiver's time (and the level meter) keeps going.

#[cfg(windows)]
mod imp {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    const FS: f64 = 48000.0;

    struct Session {
        stop: mpsc::Sender<()>,
        buf: Arc<Mutex<Vec<i16>>>,
        start: Instant,
        out: u64, // samples handed out so far (sound + filled silence)
    }

    static SESSION: Mutex<Option<Session>> = Mutex::new(None);

    pub fn devices() -> Result<String, String> {
        let host = cpal::default_host();
        let names: Vec<String> = host.output_devices().map_err(|e| e.to_string())?
            .filter_map(|d| d.name().ok()).collect();
        Ok(serde_json::to_string(&names).unwrap())
    }

    /// Linear resampling to 48 kHz, kept across callbacks: `t` = position between the
    /// previous input sample and the next one, `step` = input samples per output sample.
    struct Resampler { step: f64, t: f64, prev: f32 }

    impl Resampler {
        fn push(&mut self, x: f32, out: &mut Vec<i16>) {
            while self.t < 1.0 {
                let y = self.prev + (x - self.prev) * self.t as f32;
                out.push((y.clamp(-1.0, 1.0) * 32767.0) as i16);
                self.t += self.step;
            }
            self.t -= 1.0;
            self.prev = x;
        }
    }

    pub fn start(name: &str) -> Result<String, String> {
        stop();
        let host = cpal::default_host();
        let dev = if name.is_empty() {
            host.default_output_device().ok_or("no output device")?
        } else {
            host.output_devices().map_err(|e| e.to_string())?
                .find(|d| d.name().map(|n| n == name).unwrap_or(false))
                .ok_or_else(|| format!("output device not found: {name}"))?
        };
        let cfg = dev.default_output_config().map_err(|e| e.to_string())?;
        let rate = cfg.sample_rate().0 as f64;
        let ch = cfg.channels() as usize;
        let buf = Arc::new(Mutex::new(Vec::<i16>::new()));
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
        let b = buf.clone();
        // the stream lives on its own thread (a cpal Stream need not be Send) until stop
        std::thread::Builder::new().name("loopback".into()).spawn(move || {
            let mut rs = Resampler { step: rate / FS, t: 0.0, prev: 0.0 };
            let mut frames = move |mono: &mut dyn Iterator<Item = f32>| {
                let mut out = Vec::new();
                for x in mono { rs.push(x, &mut out); }
                if let Ok(mut g) = b.lock() {
                    g.extend_from_slice(&out);
                    let cap = 10 * FS as usize;             // nobody reading: keep 10 s at most
                    if g.len() > cap { let n = g.len() - cap; g.drain(..n); }
                }
            };
            let err = |e: cpal::StreamError| eprintln!("loopback: {e}");
            let sc = cfg.config();
            let stream = match cfg.sample_format() {
                cpal::SampleFormat::F32 => dev.build_input_stream(&sc, move |d: &[f32], _: &cpal::InputCallbackInfo| {
                    frames(&mut d.chunks(ch).map(|f| f.iter().sum::<f32>() / ch as f32))
                }, err, None),
                cpal::SampleFormat::I16 => dev.build_input_stream(&sc, move |d: &[i16], _: &cpal::InputCallbackInfo| {
                    frames(&mut d.chunks(ch).map(|f| f.iter().map(|&s| s as f32 / 32768.0).sum::<f32>() / ch as f32))
                }, err, None),
                f => { let _ = ready_tx.send(Err(format!("unsupported sample format {f:?}"))); return; }
            };
            let stream = match stream {
                Ok(s) => s,
                Err(e) => { let _ = ready_tx.send(Err(e.to_string())); return; }
            };
            if let Err(e) = stream.play() { let _ = ready_tx.send(Err(e.to_string())); return; }
            let _ = ready_tx.send(Ok(()));
            let _ = stop_rx.recv();                         // until stop() (or the sender dropped)
            drop(stream);
        }).map_err(|e| e.to_string())?;
        ready_rx.recv().map_err(|e| e.to_string())??;
        *SESSION.lock().unwrap() = Some(Session { stop: stop_tx, buf, start: Instant::now(), out: 0 });
        Ok(serde_json::json!({"rate": rate, "channels": ch}).to_string())
    }

    pub fn read() -> Result<Vec<u8>, String> {
        let mut g = SESSION.lock().unwrap();
        let s = g.as_mut().ok_or("loopback not started")?;
        let mut pcm: Vec<i16> = std::mem::take(&mut *s.buf.lock().unwrap());
        // silence for the time nothing played (WASAPI sends no packets then), 0.1 s behind
        // the wall clock so that late real packets are not overtaken
        let due = (s.start.elapsed().as_secs_f64() * FS) as u64;
        let have = s.out + pcm.len() as u64;
        if pcm.is_empty() && due > have + (0.2 * FS) as u64 {
            pcm.resize((due - have - (0.1 * FS) as u64) as usize, 0);
        }
        s.out += pcm.len() as u64;
        Ok(pcm.iter().flat_map(|v| v.to_le_bytes()).collect())
    }

    pub fn stop() {
        if let Some(s) = SESSION.lock().unwrap().take() {
            let _ = s.stop.send(());
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn devices() -> Result<String, String> { Ok("[]".into()) }
    pub fn start(_: &str) -> Result<String, String> { Err("unsupported".into()) }
    pub fn read() -> Result<Vec<u8>, String> { Err("unsupported".into()) }
    pub fn stop() {}
}

pub use imp::*;
