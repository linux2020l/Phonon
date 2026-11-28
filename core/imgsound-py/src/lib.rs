//! Python module `imgsound_core`: thin wrappers around imgsound-core, so the pytest suite
//! can compare the Rust port with the Python reference (python/tests/test_core.py).
//! Build into the venv (from core/):  maturin develop --release -m imgsound-py/Cargo.toml
//!
//! PyO3 notes: `#[pyfunction]` makes a Rust function callable from Python; `&[u8]`
//! arguments accept Python `bytes`; a returned `Vec<u8>` is wrapped as `bytes` with
//! `PyBytes`; `PyResult<T>` = a T or a Python exception.

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyBytes;

// The library under a short alias: its module names (interleave, ...) would collide with
// the Python function names below, and `imgsound_core` is also this module's name.
use ::imgsound_core as ic;

#[pyfunction]
fn fmix32(h: u32) -> u32 {
    ic::hash::fmix32(h)
}

#[pyfunction]
#[pyo3(signature = (data, start=0))]
fn crc32(data: &[u8], start: u32) -> u32 {
    ic::crc::crc32_update(start, data)
}

#[pyfunction]
fn crc16_ccitt(data: &[u8], init: u16) -> u16 {
    ic::crc::crc16_ccitt(data, init)
}

#[pyfunction]
fn interleave<'py>(py: Python<'py>, codewords: Vec<Vec<u8>>) -> Bound<'py, PyBytes> {
    let refs: Vec<&[u8]> = codewords.iter().map(|c| c.as_slice()).collect();
    PyBytes::new(py, &ic::interleave::interleave(&refs))
}

#[pyfunction]
fn deinterleave<'py>(py: Python<'py>, data: &[u8], depth: usize) -> Vec<Bound<'py, PyBytes>> {
    ic::interleave::deinterleave(data, depth).iter().map(|c| PyBytes::new(py, c)).collect()
}

#[pyfunction]
fn build_packet<'py>(py: Python<'py>, codec: u8, image_id: u16, obj: u8, obj_len: u32,
                     esi: u32, data: &[u8]) -> PyResult<Bound<'py, PyBytes>> {
    ic::packet::build_packet(codec, image_id, obj, obj_len, esi, data)
        .map(|p| PyBytes::new(py, &p))
        .map_err(|e| PyValueError::new_err(format!("{e:?}")))
}

/// (codec, image_id, obj, obj_len, esi, data) or None.
#[pyfunction]
fn parse_packet<'py>(py: Python<'py>, raw: &[u8])
                     -> Option<(u8, u16, u8, u32, u16, Bound<'py, PyBytes>)> {
    ic::packet::parse_packet(raw)
        .map(|p| (p.codec, p.image_id, p.obj, p.obj_len, p.esi, PyBytes::new(py, &p.data)))
}

#[pyfunction]
fn fountain_coefficients(image_id: u16, esi: u16, k: usize) -> Vec<bool> {
    ic::fountain::coefficients(image_id, esi, k)
}

/// Encoded symbol `esi` of `payload` cut into symbols of `symbol_size` bytes.
#[pyfunction]
fn fountain_encode_symbol<'py>(py: Python<'py>, payload: &[u8], symbol_size: usize,
                               image_id: u16, esi: u16) -> Bound<'py, PyBytes> {
    let src = ic::fountain::split_source(payload, symbol_size);
    PyBytes::new(py, &ic::fountain::encode_symbol(&src, image_id, esi))
}

/// fountain.Decoder: add(esi, data), solve() -> (list of bytes, list of bool).
#[pyclass]
struct FountainDecoder {
    inner: ic::fountain::Decoder,
}

#[pymethods]
impl FountainDecoder {
    #[new]
    fn new(k: usize, symbol_size: usize, image_id: u16) -> PyResult<Self> {
        ic::fountain::Decoder::new(k, symbol_size, image_id)
            .map(|inner| FountainDecoder { inner })
            .map_err(|e| PyValueError::new_err(format!("{e:?}")))
    }

    fn add(&mut self, esi: u16, data: &[u8]) {
        self.inner.add(esi, data);
    }

    fn solve<'py>(&self, py: Python<'py>) -> (Vec<Bound<'py, PyBytes>>, Vec<bool>) {
        let (src, known) = self.inner.solve();
        (src.iter().map(|s| PyBytes::new(py, s)).collect(), known)
    }
}

/// LDPC: the edges (check, variable) of H, for comparing with ldpc.parity_check_edges.
#[pyfunction]
fn ldpc_edges(k: usize) -> PyResult<(Vec<u32>, Vec<u32>)> {
    let c = ldpc_code(k)?;
    Ok((c.chk.clone(), c.var.clone()))
}

fn ldpc_code(k: usize) -> PyResult<&'static ic::ldpc::Code> {
    ic::ldpc::code(k).ok_or_else(|| PyValueError::new_err(format!("no LDPC code with k = {k}")))
}

#[pyfunction]
fn ldpc_encode<'py>(py: Python<'py>, message: &[u8], k: usize) -> PyResult<Bound<'py, PyBytes>> {
    let c = ldpc_code(k)?;
    c.encode(message)
        .map(|cw| PyBytes::new(py, &cw))
        .ok_or_else(|| PyValueError::new_err(format!("message must be {} bytes", k / 8)))
}

/// Several codewords at once: llr = flat list of n * 2040 floats. Returns a list of
/// (message bytes or None, iterations), as ldpc.decode on a (n, 2040) array. The
/// codewords are decoded with Python's lock released (py.detach), so other Python
/// threads (the GUI) keep running meanwhile.
#[pyfunction]
fn ldpc_decode<'py>(py: Python<'py>, llr: Vec<f64>, k: usize)
                    -> PyResult<Vec<(Option<Bound<'py, PyBytes>>, u32)>> {
    let c = ldpc_code(k)?;
    if llr.len() % ic::ldpc::N != 0 {
        return Err(PyValueError::new_err("llr length is not a multiple of 2040"));
    }
    let res: Vec<(Option<Vec<u8>>, u32)> = py.detach(|| {
        llr.chunks(ic::ldpc::N).map(|cw| c.decode(cw)).collect()
    });
    Ok(res.into_iter().map(|(m, it)| (m.map(|m| PyBytes::new(py, &m)), it)).collect())
}

#[pyfunction]
fn rs_encode<'py>(py: Python<'py>, message: &[u8], nsym: usize) -> PyResult<Bound<'py, PyBytes>> {
    ic::rs::encode(message, nsym)
        .map(|cw| PyBytes::new(py, &cw))
        .map_err(|e| PyValueError::new_err(format!("{e:?}")))
}

/// (message, corrected bytes) or (None, -1), as fec.decode.
#[pyfunction]
#[pyo3(signature = (codeword, nsym, erasures=None))]
fn rs_decode<'py>(py: Python<'py>, codeword: &[u8], nsym: usize, erasures: Option<Vec<usize>>)
                  -> (Option<Bound<'py, PyBytes>>, i64) {
    match ic::rs::decode(codeword, nsym, erasures.as_deref()) {
        Some((m, n)) => (Some(PyBytes::new(py, &m)), n as i64),
        None => (None, -1),
    }
}

/// OFDM transmitter by modem name (with its default PAPR reduction): samples of one block.
#[pyfunction]
fn ofdm_modulate_block(name: &str, data: &[u8]) -> PyResult<Vec<f64>> {
    let m = ic::ofdm::OfdmModem::by_name(name)
        .ok_or_else(|| PyValueError::new_err(format!("unknown OFDM modem {name:?}")))?;
    Ok(m.modulate_block(data))
}

#[pyfunction]
fn ofdm_samples_for_bytes(name: &str, n_bytes: usize) -> PyResult<usize> {
    let m = ic::ofdm::OfdmModem::by_name(name)
        .ok_or_else(|| PyValueError::new_err(format!("unknown OFDM modem {name:?}")))?;
    Ok(m.samples_for_bytes(n_bytes))
}

fn fsk_params(header: bool) -> ic::signals::FskParams {
    if header { ic::signals::FskParams::header() } else { ic::signals::FskParams::data() }
}

#[pyfunction]
fn fsk_modulate(data: &[u8], header: bool) -> Vec<f64> {
    ic::signals::fsk_modulate(data, &fsk_params(header))
}

/// (data, quality, timing offset, llr) or None (audio too short), as FskModem.demodulate_block.
#[pyfunction]
fn fsk_demodulate_block<'py>(py: Python<'py>, samples: Vec<f64>, start: usize, n_bytes: usize,
                             header: bool, freq_offset_hz: f64)
                             -> Option<(Bound<'py, PyBytes>, Vec<f64>, f64, Vec<f64>)> {
    ic::signals::fsk_demodulate_block(&samples, start, n_bytes, &fsk_params(header), freq_offset_hz)
        .map(|(d, q, t, l)| (PyBytes::new(py, &d), q, t, l))
}

#[pyfunction]
fn preamble(fast_header: bool) -> Vec<f64> {
    ic::signals::preamble(fast_header)
}

/// [(start, score, freq_offset_hz, fast_header or None)], as sync.find_all_preambles.
#[pyfunction]
fn find_all_preambles(py: Python<'_>, samples: Vec<f64>, threshold: f64)
                      -> Vec<(usize, f64, f64, Option<bool>)> {
    py.detach(|| ic::sync::find_all_preambles(&samples, threshold))
        .into_iter().map(|r| (r.start, r.score, r.freq_offset_hz, r.fast_header)).collect()
}

fn kind_of(kind: &str) -> PyResult<ic::header::Kind> {
    Ok(match kind {
        "robust" => ic::header::Kind::Robust,
        "fast" => ic::header::Kind::Fast,
        "air" => ic::header::Kind::Air,
        _ => return Err(PyValueError::new_err(format!("header kind {kind:?}"))),
    })
}

/// The decoded header re-encoded (40 bytes, to compare with header.encode) or None,
/// and the timing offset: header.demodulate in Rust.
#[pyfunction]
fn header_demodulate<'py>(py: Python<'py>, samples: Vec<f64>, start: usize, freq_offset_hz: f64,
                          kind: &str) -> PyResult<(Option<Bound<'py, PyBytes>>, f64)> {
    let k = kind_of(kind)?;
    let (h, t) = ic::header::demodulate(&samples, start, freq_offset_hz, k, &mut vec![]);
    Ok((h.map(|h| PyBytes::new(py, &ic::header::encode(&h).unwrap())), t))
}

/// doppler.dewarp in Rust: (output, dt, dd, active) after the whole recording.
#[pyfunction]
fn dewarp(py: Python<'_>, samples: Vec<f64>, hz: f64, piece: usize) -> (Vec<f64>, bool) {
    py.detach(|| {
        if piece == 0 {
            let d = ic::doppler::dewarp(&samples, hz);
            return (d, true);
        }
        let mut w = ic::doppler::Dewarper::new(hz);
        let mut out = Vec::new();
        for c in samples.chunks(piece) {
            out.extend(w.process(c));
        }
        out.extend(w.flush());
        out.resize(samples.len(), 0.0);
        (out, w.tracker.active)
    })
}

/// filedata.safe_name in Rust.
#[pyfunction]
fn safe_name(name: &str) -> String {
    ic::filedata::safe_name(name)
}

/// filedata.wrap in Rust.
#[pyfunction]
#[pyo3(signature = (data, name, text=false, voice=false, image=false))]
fn file_wrap<'py>(py: Python<'py>, data: &[u8], name: &str, text: bool, voice: bool, image: bool) -> Bound<'py, PyBytes> {
    PyBytes::new(py, &ic::filedata::wrap(data, name, text, voice, image))
}

/// filedata.unwrap in Rust: (name, data, text, ok, voice, image); ValueError if bad.
#[pyfunction]
fn file_unwrap<'py>(py: Python<'py>, wrapped: &[u8]) -> PyResult<(String, Bound<'py, PyBytes>, bool, bool, bool, bool)> {
    let f = ic::filedata::unwrap(wrapped).map_err(|e| PyValueError::new_err(format!("{e:?}")))?;
    Ok((f.name, PyBytes::new(py, &f.data), f.text, f.crc_ok, f.voice, f.image))
}

/// filedata.split in Rust (None: too many objects).
#[pyfunction]
fn file_split<'py>(py: Python<'py>, wrapped: &[u8], symbol_size: usize) -> Option<Vec<Bound<'py, PyBytes>>> {
    ic::filedata::split(wrapped, symbol_size).map(|v| v.iter().map(|o| PyBytes::new(py, o)).collect())
}

/// pipeline's FEC name + rs_parity + depth -> the core's block parameters.
fn block_params(fec: &str, rs_parity: usize, depth: usize, use_erasures: bool) -> PyResult<ic::rx::BlockParams> {
    let fec = match ic::ldpc::k_of(fec) {
        Some(k) => ic::rx::Fec::Ldpc { k },
        None if fec == "rs" => ic::rx::Fec::Rs { parity: rs_parity },
        None => return Err(PyValueError::new_err(format!("unknown FEC {fec:?}"))),
    };
    Ok(ic::rx::BlockParams { fec, depth, use_erasures })
}

/// pipeline._fec_decode_block in Rust: [(message or None, corrected)].
#[pyfunction]
#[pyo3(signature = (data, quality, llr, fec, rs_parity, depth, use_erasures=true))]
fn fec_decode_block<'py>(py: Python<'py>, data: &[u8], quality: Vec<f64>, llr: Vec<f64>, fec: &str,
                         rs_parity: usize, depth: usize, use_erasures: bool)
                         -> PyResult<Vec<(Option<Bound<'py, PyBytes>>, i64)>> {
    let p = block_params(fec, rs_parity, depth, use_erasures)?;
    let out = ic::rx::fec_decode_block(data, &quality, &llr, &p, 0);
    Ok(out.into_iter().map(|(m, n)| (m.map(|m| PyBytes::new(py, &m)), n)).collect())
}

/// pipeline._RxState + _add_codeword in Rust, for the comparison tests.
#[pyclass]
struct RxState {
    inner: ic::rx::RxState,
}

#[pymethods]
impl RxState {
    #[new]
    fn new(listening: bool) -> Self {
        RxState { inner: ic::rx::RxState { listening, ..Default::default() } }
    }

    #[pyo3(signature = (message, n_fixed, fec, rs_parity, depth, image_id, block=-1))]
    fn add_codeword(&mut self, message: Option<&[u8]>, n_fixed: i64, fec: &str, rs_parity: usize,
                    depth: usize, image_id: u16, block: i64) -> PyResult<bool> {
        let p = block_params(fec, rs_parity, depth, true)?;
        Ok(self.inner.add_codeword(message, n_fixed, &p, image_id, block))
    }

    /// The events so far as tuples: ("packet", obj, esi, k, block), ("object", obj,
    /// data), ("partial", obj, data, length); cleared.
    fn take_events<'py>(&mut self, py: Python<'py>) -> Vec<Bound<'py, pyo3::types::PyTuple>> {
        events_py(py, std::mem::take(&mut self.inner.events))
    }

    /// (corrected, objects: {obj: (k, received, data or None, prefix or None)}).
    fn summary<'py>(&mut self, py: Python<'py>)
        -> (i64, std::collections::BTreeMap<u8, (usize, usize, Option<Bound<'py, PyBytes>>, Option<Bound<'py, PyBytes>>)>) {
        let mut out = std::collections::BTreeMap::new();
        for (&o, st) in self.inner.objects.iter_mut() {
            st.try_solve();
            if st.solved.is_none() {
                st.solved = Some(st.decoder.solve());
            }
            let data = st.data();
            let prefix = if data.is_none() { st.prefix() } else { None };
            out.insert(o, (st.k(), st.decoder.n_received(), data.map(|d| PyBytes::new(py, &d)),
                           prefix.map(|d| PyBytes::new(py, &d))));
        }
        (self.inner.corrected, out)
    }
}

/// The core's events as Python tuples (as pipeline's emit kinds and fields).
fn events_py<'py>(py: Python<'py>, events: Vec<ic::rx::Event>) -> Vec<Bound<'py, pyo3::types::PyTuple>> {
    use ic::rx::Event;
    events.into_iter().map(|e| {
        let t = match e {
            Event::Packet { obj, esi, k, block } => ("packet", obj, esi, k, block).into_pyobject(py).unwrap().into_any(),
            Event::Object { obj, data } => ("object", obj, PyBytes::new(py, &data)).into_pyobject(py).unwrap().into_any(),
            Event::Partial { obj, data, length } => ("partial", obj, PyBytes::new(py, &data), length).into_pyobject(py).unwrap().into_any(),
            Event::Block { block, ok, n, snr_db } => ("block", block, ok, n, snr_db).into_pyobject(py).unwrap().into_any(),
            Event::CodewordFailed { block, index } => ("codeword_failed", block, index).into_pyobject(py).unwrap().into_any(),
            Event::Preamble { start, score, freq_offset_hz, header, newer } => {
                let h = header.map(|h| PyBytes::new(py, &ic::header::encode(&h).unwrap()));
                ("preamble", start, score, freq_offset_hz, h, newer).into_pyobject(py).unwrap().into_any()
            }
            Event::Layout(l) => ("layout", (l.mode, l.width, l.height, l.cols, l.rows)).into_pyobject(py).unwrap().into_any(),
            Event::AnalogProgress { obj, data } => ("analog_progress", obj, PyBytes::new(py, &data)).into_pyobject(py).unwrap().into_any(),
            Event::Memory { image_id, note } => {
                let (packets, known, k) = ic::receiver::note_parts(&note);
                ("memory", image_id, packets, known, k).into_pyobject(py).unwrap().into_any()
            }
        };
        t.cast_into().unwrap()
    }).collect()
}

/// pipeline._decode_segment in Rust on a fresh receiver state: (events, total, failed,
/// corrected, max_drift, raw_blocks {block: bytes}).
#[pyfunction]
#[pyo3(signature = (samples, start, n_blocks, first_block, df, modem, fec, rs_parity, depth, image_id,
                    clock_ratio=None, clock_guess=None))]
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn decode_segment<'py>(py: Python<'py>, samples: Vec<f64>, start: i64, n_blocks: usize, first_block: i64,
                       df: f64, modem: &str, fec: &str, rs_parity: usize, depth: usize, image_id: u16,
                       clock_ratio: Option<f64>, clock_guess: Option<f64>)
                       -> PyResult<(Vec<Bound<'py, pyo3::types::PyTuple>>, usize, usize, i64, f64,
                                    std::collections::BTreeMap<i64, Bound<'py, PyBytes>>)> {
    let p = block_params(fec, rs_parity, depth, true)?;
    let m = ic::segment::RxModem::by_name(modem).ok_or_else(|| PyValueError::new_err(format!("unknown modem {modem:?}")))?;
    let st = py.detach(|| {
        let mut st = ic::rx::RxState { listening: true, ..Default::default() };
        let mut dec = ic::segment::SegmentDecoder::new(std::rc::Rc::new(m), p, image_id, start, n_blocks, first_block, df,
                                                       clock_ratio, clock_guess);
        dec.step(&samples, &mut st);
        dec.finish(&samples, &mut st);
        st
    });
    let raw = st.raw_blocks.iter().map(|(&b, d)| (b, PyBytes::new(py, d))).collect();
    Ok((events_py(py, st.events), st.total, st.failed, st.corrected, st.max_drift, raw))
}

/// pipeline.RxMemory in Rust (for receive(memory=...)). `unsendable`: its states are
/// shared through Rc (one thread only), which PyO3 then checks at run time.
#[pyclass(unsendable)]
struct RxMemory {
    inner: ic::rx::RxMemory,
}

#[pymethods]
impl RxMemory {
    #[new]
    fn new() -> Self {
        RxMemory { inner: Default::default() }
    }

    fn packets(&self, image_id: u16) -> usize {
        self.inner.packets(image_id)
    }
}

/// A ReceiveResult as a dict with pipeline.ReceiveResult's field names.
fn result_dict<'py>(py: Python<'py>, r: &ic::receiver::ReceiveResult) -> PyResult<Bound<'py, pyo3::types::PyDict>> {
            let d = pyo3::types::PyDict::new(py);
    let objs = pyo3::types::PyDict::new(py);
    for (o, v) in &r.objects {
        objs.set_item(o, v.as_ref().map(|b| PyBytes::new(py, b)))?;
    }
    d.set_item("objects", objs)?;
    let l = r.layout;
    d.set_item("layout", (l.mode, l.width, l.height, l.cols, l.rows))?;
    d.set_item("codec", r.codec)?;
    d.set_item("image_id", r.image_id)?;
    d.set_item("payload_len", r.payload_len)?;
    d.set_item("modem", &r.modem)?;
    d.set_item("fec", &r.fec)?;
    d.set_item("rs_parity", r.rs_parity)?;
    d.set_item("interleave_depth", r.interleave_depth)?;
    d.set_item("k", r.k)?;
    d.set_item("symbols_received", r.symbols_received)?;
    d.set_item("source_missing", &r.source_missing)?;
    d.set_item("codewords_total", r.codewords_total)?;
    d.set_item("codewords_failed", r.codewords_failed)?;
    d.set_item("bytes_corrected", r.bytes_corrected)?;
    d.set_item("syncs_found", r.syncs_found)?;
    d.set_item("headers_ok", r.headers_ok)?;
    d.set_item("preamble_start_s", r.preamble_start_s)?;
    d.set_item("preamble_score", r.preamble_score)?;
    d.set_item("freq_offset_hz", r.freq_offset_hz)?;
    d.set_item("timing_drift", r.timing_drift)?;
    let raw = pyo3::types::PyDict::new(py);
    for (b, v) in &r.raw_blocks {
        raw.set_item(b, PyBytes::new(py, v))?;
    }
    d.set_item("raw_blocks", raw)?;
    d.set_item("earlier_packets", r.earlier_packets)?;
    let part = pyo3::types::PyDict::new(py);
    for (o, (b, n)) in &r.partial {
        part.set_item(o, (PyBytes::new(py, b), n))?;
    }
    d.set_item("partial", part)?;
    d.set_item("analog_snr_db", r.analog_snr_db)?;
    Ok(d)
}

/// stream.StreamReceiver in Rust: feed / flush; events as tuples, "done" as
/// ("done", result dict or None, reason, from the batch pass).
#[pyclass(unsendable)]
struct StreamReceiver {
    inner: ic::stream::StreamReceiver,
}

#[pymethods]
impl StreamReceiver {
    #[new]
    #[pyo3(signature = (listening=true, ultra=true))]
    fn new(listening: bool, ultra: bool) -> Self {
        StreamReceiver { inner: ic::stream::StreamReceiver::new(listening, ultra, None) }
    }

    fn feed(&mut self, samples: Vec<f64>) {
        self.inner.feed(&samples);
    }

    fn flush(&mut self) {
        self.inner.flush();
    }

    #[getter]
    fn receiving(&self) -> bool {
        self.inner.receiving()
    }

    fn take_events<'py>(&mut self, py: Python<'py>) -> PyResult<Vec<Bound<'py, pyo3::types::PyTuple>>> {
        let mut out = Vec::new();
        let mut rx = Vec::new();
        for e in self.inner.take_events() {
            match e {
                ic::stream::StreamEvent::Rx(ev) => rx.push(ev),
                ic::stream::StreamEvent::Done(d) => {
                    out.extend(events_py(py, std::mem::take(&mut rx)));
                    let r = match &d.result {
                        Some(r) => Some(result_dict(py, r)?),
                        None => None,
                    };
                    out.push(("done", r, d.reason.clone(), d.batch).into_pyobject(py)?.into_any().cast_into().unwrap());
                }
            }
        }
        out.extend(events_py(py, rx));
        Ok(out)
    }
}

/// pipeline.receive in Rust: (result dict or None, error text or None, events).
#[pyfunction]
#[pyo3(signature = (samples, use_erasures=true, listening=true, memory=None, band=None))]
#[allow(clippy::type_complexity)]
fn receive<'py>(py: Python<'py>, samples: Vec<f64>, use_erasures: bool, listening: bool,
                memory: Option<PyRefMut<'py, RxMemory>>, band: Option<&str>)
                -> PyResult<(Option<Bound<'py, pyo3::types::PyDict>>, Option<String>, Vec<Bound<'py, pyo3::types::PyTuple>>)> {
    let mut memory = memory;
    let mem = memory.as_mut().map(|m| &mut m.inner);
    let out = match band {
        None => ic::receiver::receive(&samples, use_erasures, listening, mem),
        Some("audible") => ic::receiver::receive_band(&samples, use_erasures, listening, mem, false),
        Some(_) => ic::receiver::receive_band(&samples, use_erasures, listening, mem, true),
    };
    let events = events_py(py, out.events);
    match out.result {
        Err(e) => Ok((None, Some(e.to_string()), events)),
        Ok(r) => Ok((Some(result_dict(py, &r)?), None, events)),
    }
}

/// pipeline.transmit_objects in Rust: (signal, timeline [(start, end, block, segment,
/// modem, packets, n_source)]). ValueError with the reference's message on a refusal.
#[pyfunction]
#[pyo3(signature = (objects, layout, codec, modem, fec=None, rs_parity=32, depth=None, repair=None,
                    robust_preview=true, sequential=true, postamble=None, lead_in_s=0.0,
                    fm_emphasis_comp=false, more=0, more_fraction=0.3))]
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn transmit_objects(py: Python<'_>, objects: Vec<Vec<u8>>, layout: (u8, u16, u16, u8, u8), codec: u8, modem: &str,
                    fec: Option<&str>, rs_parity: u8, depth: Option<usize>, repair: Option<f64>, robust_preview: bool,
                    sequential: bool, postamble: Option<bool>, lead_in_s: f64, fm_emphasis_comp: bool, more: usize,
                    more_fraction: f64)
                    -> PyResult<(Vec<f64>, Vec<(usize, usize, usize, usize, String, Vec<(usize, usize)>, Vec<(usize, usize)>)>)> {
    let mut p = ic::tx::TxParams::new(modem, fec, rs_parity, depth, repair)
        .ok_or_else(|| PyValueError::new_err(format!("unknown modem {modem:?}")))?;
    p.robust_preview = robust_preview;
    p.sequential = sequential;
    p.postamble = postamble;
    p.lead_in_s = lead_in_s;
    p.fm_emphasis_comp = fm_emphasis_comp;
    let l = ic::header::Layout { mode: layout.0, width: layout.1, height: layout.2, cols: layout.3, rows: layout.4 };
    let refs: Vec<&[u8]> = objects.iter().map(|o| o.as_slice()).collect();
    let (sig, tl) = py.detach(|| ic::tx::transmit_objects(&refs, &l, codec, &p, more, more_fraction))
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
    Ok((sig, tl.into_iter().map(|b| (b.start, b.end, b.block, b.segment, b.modem, b.packets, b.n_source)).collect()))
}

/// pipeline.airtime_objects in Rust.
#[pyfunction]
#[pyo3(signature = (objects, layout, modem, fec=None, rs_parity=32, depth=None, repair=None, postamble=None,
                    lead_in_s=0.0, more=0, more_fraction=0.3))]
#[allow(clippy::too_many_arguments)]
fn airtime_objects(objects: Vec<Vec<u8>>, layout: (u8, u16, u16, u8, u8), modem: &str, fec: Option<&str>, rs_parity: u8,
                   depth: Option<usize>, repair: Option<f64>, postamble: Option<bool>, lead_in_s: f64, more: usize,
                   more_fraction: f64) -> PyResult<f64> {
    let mut p = ic::tx::TxParams::new(modem, fec, rs_parity, depth, repair)
        .ok_or_else(|| PyValueError::new_err(format!("unknown modem {modem:?}")))?;
    p.postamble = postamble;
    p.lead_in_s = lead_in_s;
    let l = ic::header::Layout { mode: layout.0, width: layout.1, height: layout.2, cols: layout.3, rows: layout.4 };
    let refs: Vec<&[u8]> = objects.iter().map(|o| o.as_slice()).collect();
    ic::tx::airtime_objects(&refs, &l, &p, more, more_fraction).map_err(|e| PyValueError::new_err(e.to_string()))
}

/// analog.encode in Rust from row groups: (meta bytes, grid re, grid im, preview groups).
#[pyfunction]
#[allow(clippy::type_complexity)]
fn analog_encode<'py>(py: Python<'py>, groups: Vec<f64>, w: usize, h: usize, grey: bool, quality: u32)
                      -> PyResult<(Bound<'py, PyBytes>, Vec<f64>, Vec<f64>, Vec<f64>)> {
    let e = ic::analog::encode(&groups, w, h, grey, quality).map_err(|e| PyValueError::new_err(e.to_string()))?;
    Ok((PyBytes::new(py, &e.meta.pack()), e.grid.iter().map(|c| c.re).collect(), e.grid.iter().map(|c| c.im).collect(),
        e.preview_groups))
}

/// analog.transmit in Rust from row groups and an image id: the signal.
#[pyfunction]
fn analog_transmit(groups: Vec<f64>, w: usize, h: usize, grey: bool, quality: u32, image_id: u16) -> PyResult<Vec<f64>> {
    let e = ic::analog::encode(&groups, w, h, grey, quality).map_err(|e| PyValueError::new_err(e.to_string()))?;
    Ok(ic::analog::transmit(&e, w, h, image_id).0)
}

/// The row groups of an RGB picture (Rust's colour conversion + PIL-style BOX resize).
#[pyfunction]
fn analog_image_to_groups(rgb: &[u8], w: usize, h: usize, grey: bool) -> Vec<f64> {
    ic::analog::image_to_groups(rgb, w, h, grey)
}

/// RGB bytes from row groups.
#[pyfunction]
fn analog_picture<'py>(py: Python<'py>, groups: Vec<f64>, w: usize, h: usize, grey: bool) -> Bound<'py, PyBytes> {
    PyBytes::new(py, &ic::analog::picture_from_groups(&groups, w, h, grey))
}

/// analog.Receiver in Rust, fed `pieces` growing prefixes of the recording (the stream)
/// or the whole: [(groups, rgb, snr, finished)] for every picture step() gave, and
/// "lost" / "finished" / "more" at the end.
#[pyfunction]
#[allow(clippy::type_complexity)]
fn analog_receive<'py>(py: Python<'py>, samples: Vec<f64>, data_start: i64, header: &[u8], df: f64, cuts: Vec<usize>)
                       -> PyResult<(Vec<(Vec<f64>, Bound<'py, PyBytes>, f64, bool)>, String)> {
    let mut newer = vec![];
    let h = ic::header::decode(header, None, &mut newer).ok_or_else(|| PyValueError::new_err("bad header"))?;
    let mut rx = ic::analog::Receiver::new(h, data_start, df);
    let mut out = vec![];
    for c in cuts {
        if let Some(p) = rx.step(&samples[..c.min(samples.len())]) {
            out.push((p.groups, PyBytes::new(py, &p.rgb), p.snr_db, rx.finished));
        }
    }
    let state = if rx.lost { "lost" } else if rx.finished { "finished" } else { "more" };
    Ok((out, state.to_string()))
}

#[pymodule]
fn imgsound_core(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(fmix32, m)?)?;
    m.add_function(wrap_pyfunction!(crc32, m)?)?;
    m.add_function(wrap_pyfunction!(crc16_ccitt, m)?)?;
    m.add_function(wrap_pyfunction!(interleave, m)?)?;
    m.add_function(wrap_pyfunction!(deinterleave, m)?)?;
    m.add_function(wrap_pyfunction!(build_packet, m)?)?;
    m.add_function(wrap_pyfunction!(parse_packet, m)?)?;
    m.add_function(wrap_pyfunction!(fountain_coefficients, m)?)?;
    m.add_function(wrap_pyfunction!(fountain_encode_symbol, m)?)?;
    m.add_class::<FountainDecoder>()?;
    m.add_function(wrap_pyfunction!(ldpc_edges, m)?)?;
    m.add_function(wrap_pyfunction!(ldpc_encode, m)?)?;
    m.add_function(wrap_pyfunction!(ldpc_decode, m)?)?;
    m.add_function(wrap_pyfunction!(rs_encode, m)?)?;
    m.add_function(wrap_pyfunction!(rs_decode, m)?)?;
    m.add_function(wrap_pyfunction!(ofdm_modulate_block, m)?)?;
    m.add_function(wrap_pyfunction!(ofdm_samples_for_bytes, m)?)?;
    m.add_function(wrap_pyfunction!(fsk_modulate, m)?)?;
    m.add_function(wrap_pyfunction!(fsk_demodulate_block, m)?)?;
    m.add_function(wrap_pyfunction!(preamble, m)?)?;
    m.add_function(wrap_pyfunction!(find_all_preambles, m)?)?;
    m.add_function(wrap_pyfunction!(header_demodulate, m)?)?;
    m.add_function(wrap_pyfunction!(dewarp, m)?)?;
    m.add_function(wrap_pyfunction!(safe_name, m)?)?;
    m.add_function(wrap_pyfunction!(file_wrap, m)?)?;
    m.add_function(wrap_pyfunction!(file_unwrap, m)?)?;
    m.add_function(wrap_pyfunction!(file_split, m)?)?;
    m.add_function(wrap_pyfunction!(fec_decode_block, m)?)?;
    m.add_class::<RxState>()?;
    m.add_function(wrap_pyfunction!(decode_segment, m)?)?;
    m.add_class::<RxMemory>()?;
    m.add_function(wrap_pyfunction!(receive, m)?)?;
    m.add_class::<StreamReceiver>()?;
    m.add_function(wrap_pyfunction!(transmit_objects, m)?)?;
    m.add_function(wrap_pyfunction!(airtime_objects, m)?)?;
    m.add_function(wrap_pyfunction!(analog_encode, m)?)?;
    m.add_function(wrap_pyfunction!(analog_transmit, m)?)?;
    m.add_function(wrap_pyfunction!(analog_image_to_groups, m)?)?;
    m.add_function(wrap_pyfunction!(analog_picture, m)?)?;
    m.add_function(wrap_pyfunction!(analog_receive, m)?)?;
    Ok(())
}
