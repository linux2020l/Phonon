//! Recording what the PC plays (WASAPI loopback, Windows): a WebSDR in the browser or an SDR
//! program goes straight into the receiver, no virtual cable or "Stereo Mix" needed (the
//! author, 2026-11-29). cpal (Apache-2.0) opens an OUTPUT device for input, which WASAPI
//! turns into a loopback capture of everything mixed into it.
//!
//! loopback_devices() -> JSON [name...] (the outputs); loopback_start(name) starts it;
//! loopback_read() -> PCM16 mono 48 kHz bytes since the last read; loopback_current() -> the
//! output recorded now; loopback_stop(). Converted here: channels averaged, any rate
//! linearly resampled to 48 kHz. WASAPI sends nothing while nothing plays: those gaps are
//! filled with silence by the wall clock, so the receiver's time (and the level meter) keeps
//! going.
//!
//! name "" = Windows' default output, FOLLOWED: once a second the loopback thread asks
//! Windows which output is the default and, when it changed (headphones plugged in, another
//! device chosen) or the one recorded went away, records the new one (ROADMAP 1, bug 1: the
//! author, 2026-12-09: the loopback must not depend on the output device). The switch leaves
//! a gap of ~0.1-0.3 s, filled with silence like any other. A named output that goes away
//! ends the recording with an error instead (the user chose that output on purpose).

#[cfg(windows)]
mod imp {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    const FS: f64 = 48000.0;

    struct Session {
        stop: mpsc::Sender<()>,
        buf: Arc<Mutex<Vec<i16>>>,
        current: Arc<Mutex<String>>,       // the output recorded now ("" = none at the moment)
        lost: Arc<Mutex<Option<String>>>,  // a named output that went away: read() fails with it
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

    /// The output `name`, or Windows' default output now when `name` is "".
    fn pick(host: &cpal::Host, name: &str) -> Result<cpal::Device, String> {
        if name.is_empty() {
            host.default_output_device().ok_or_else(|| "no output device".to_string())
        } else {
            host.output_devices().map_err(|e| e.to_string())?
                .find(|d| d.name().map(|n| n == name).unwrap_or(false))
                .ok_or_else(|| format!("output device not found: {name}"))
        }
    }

    /// Starts recording what `dev` plays into `buf`. `failed` is set when the stream reports
    /// an error (the device unplugged or disabled). Must stay on the thread that made it (a
    /// cpal Stream need not be Send); dropping it stops it.
    fn open(dev: &cpal::Device, buf: &Arc<Mutex<Vec<i16>>>, failed: &Arc<AtomicBool>) -> Result<cpal::Stream, String> {
        let cfg = dev.default_output_config().map_err(|e| e.to_string())?;
        let rate = cfg.sample_rate().0 as f64;
        let ch = cfg.channels() as usize;
        let b = buf.clone();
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
        let f = failed.clone();
        let err = move |e: cpal::StreamError| { eprintln!("loopback: {e}"); f.store(true, Ordering::Relaxed); };
        let sc = cfg.config();
        let stream = match cfg.sample_format() {
            cpal::SampleFormat::F32 => dev.build_input_stream(&sc, move |d: &[f32], _: &cpal::InputCallbackInfo| {
                frames(&mut d.chunks(ch).map(|f| f.iter().sum::<f32>() / ch as f32))
            }, err, None),
            cpal::SampleFormat::I16 => dev.build_input_stream(&sc, move |d: &[i16], _: &cpal::InputCallbackInfo| {
                frames(&mut d.chunks(ch).map(|f| f.iter().map(|&s| s as f32 / 32768.0).sum::<f32>() / ch as f32))
            }, err, None),
            f => return Err(format!("unsupported sample format {f:?}")),
        }.map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(stream)
    }

    /// Starts the loopback of `name` ("" = Windows' default output, followed when it
    /// changes). Returns the name of the output recorded.
    pub fn start(name: &str) -> Result<String, String> {
        stop();
        let follow = name.is_empty();
        let name = name.to_string();
        let buf = Arc::new(Mutex::new(Vec::<i16>::new()));
        let current = Arc::new(Mutex::new(String::new()));
        let lost = Arc::new(Mutex::new(None::<String>));
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<String, String>>();
        let (b, cur, lo) = (buf.clone(), current.clone(), lost.clone());
        // the stream lives on its own thread until stop; this thread also watches the default
        std::thread::Builder::new().name("loopback".into()).spawn(move || {
            let host = cpal::default_host();
            let mut failed = Arc::new(AtomicBool::new(false));
            let first = pick(&host, &name).and_then(|d| {
                let n = d.name().map_err(|e| e.to_string())?;
                open(&d, &b, &failed).map(|s| (s, n))
            });
            let (s, mut now) = match first {
                Ok(x) => x,
                Err(e) => { let _ = ready_tx.send(Err(e)); return; }
            };
            let mut stream = Some(s);
            *cur.lock().unwrap() = now.clone();
            let _ = ready_tx.send(Ok(now.clone()));
            // until stop() (or the sender dropped); every second: is the output still right?
            while let Err(mpsc::RecvTimeoutError::Timeout) = stop_rx.recv_timeout(Duration::from_secs(1)) {
                let gone = failed.load(Ordering::Relaxed);
                if !follow {
                    if gone {
                        *lo.lock().unwrap() = Some(format!("the output \"{now}\" stopped (unplugged or disabled?)"));
                        break;
                    }
                    continue;
                }
                let want = host.default_output_device().and_then(|d| d.name().ok().map(|n| (d, n)));
                match want {
                    Some((d, n)) if gone || stream.is_none() || n != now => {
                        stream = None;                      // the old one stops first
                        failed = Arc::new(AtomicBool::new(false));  // (a fresh flag: the old stream's errors do not count)
                        match open(&d, &b, &failed) {
                            Ok(s) => { eprintln!("loopback: now recording {n}"); stream = Some(s); now = n; }
                            Err(e) => { eprintln!("loopback: cannot record {n}: {e}"); now = String::new(); }
                        }
                        *cur.lock().unwrap() = now.clone();
                    }
                    None if gone && stream.is_some() => {   // no output at all now: wait for one
                        stream = None;
                        now = String::new();
                        *cur.lock().unwrap() = now.clone();
                    }
                    _ => {}
                }
            }
            drop(stream);
        }).map_err(|e| e.to_string())?;
        let now = ready_rx.recv().map_err(|e| e.to_string())??;
        *SESSION.lock().unwrap() = Some(Session { stop: stop_tx, buf, current, lost, start: Instant::now(), out: 0 });
        Ok(now)
    }

    /// The output recorded now ("" = none: not started, or no output to follow at the moment).
    pub fn current() -> String {
        SESSION.lock().unwrap().as_ref().map(|s| s.current.lock().unwrap().clone()).unwrap_or_default()
    }

    pub fn read() -> Result<Vec<u8>, String> {
        let mut g = SESSION.lock().unwrap();
        let s = g.as_mut().ok_or("loopback not started")?;
        if let Some(e) = s.lost.lock().unwrap().clone() { return Err(e); }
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
    pub fn current() -> String { String::new() }
    pub fn stop() {}
}

pub use imp::*;
