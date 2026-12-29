//! Python module `phonon_core`: thin wrappers around phonon-core for the Python CLI, the
//! lab (sweeps, experiments) and the tests (DECISIONS I4: Python only on the core).
//! Build into the venv (from core/):  maturin develop --release -m phonon-py/Cargo.toml
//!
//! PyO3 notes: `#[pyfunction]` makes a Rust function callable from Python; `&[u8]`
//! arguments accept Python `bytes`; a returned `Vec<u8>` is wrapped as `bytes` with
//! `PyBytes`; `PyResult<T>` = a T or a Python exception.

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyBytes;

// The library under a short alias: its module names (interleave, ...) would collide with
// the Python function names below, and `phonon_core` is also this module's name.
use ::phonon_core as ic;

#[pyfunction]
fn build_packet<'py>(py: Python<'py>, codec: u8, image_id: u16, obj: u8, obj_len: u32,
                     esi: u32, data: &[u8]) -> PyResult<Bound<'py, PyBytes>> {
    ic::packet::build_packet(codec, image_id, obj, obj_len, esi, data)
        .map(|p| PyBytes::new(py, &p))
        .map_err(|e| PyValueError::new_err(format!("{e:?}")))
}

#[pyfunction]
fn fountain_coefficients(image_id: u16, esi: u16, k: usize) -> Vec<u16> {
    // (u16: a Vec<u8> would come to Python as bytes)
    ic::fountain::coefficients(image_id, esi, k).into_iter().map(u16::from).collect()
}

/// Encoded symbol `esi` of a payload cut into symbols of `symbol_size` bytes.
#[pyfunction]
fn fountain_symbol<'py>(py: Python<'py>, payload: &[u8], symbol_size: usize, image_id: u16, esi: u16) -> Bound<'py, PyBytes> {
    PyBytes::new(py, &ic::fountain::encode_symbol(&ic::fountain::split_source(payload, symbol_size.max(1)), image_id, esi))
}

/// LDPC: the edges (check, variable) of H, for comparing with ldpc.parity_check_edges.
#[pyfunction]
#[pyo3(signature = (fec, full=false))]
fn ldpc_edges(fec: &str, full: bool) -> PyResult<(Vec<u32>, Vec<u32>)> {
    let c = if full { &ldpc_full(fec)?.code } else { ldpc_code(fec)? };
    Ok((c.chk.clone(), c.var.clone()))
}

/// A 5G NR code with its whole base graph (redundancy versions, PROTOCOL 7.2).
fn ldpc_full(fec: &str) -> PyResult<&'static ic::ldpc::FullCode> {
    ic::ldpc::full_of(fec).ok_or_else(|| PyValueError::new_err(format!("{fec:?} has no redundancy versions")))
}

/// A code by FEC name (ldpc::NAMES: the 5G NR codes, and the regular ones as "-reg"), or
/// "short192", the short M-FSK block's code (no FEC id, PROTOCOL 7.2).
fn ldpc_code(fec: &str) -> PyResult<&'static ic::ldpc::Code> {
    if fec == "short192" {
        return Ok(ic::ldpc::short_code());
    }
    ic::ldpc::code_of(fec).ok_or_else(|| PyValueError::new_err(format!("no LDPC code {fec:?}")))
}

/// The bytes a codeword sends (255; short192: 72); rv 1..3: that redundancy version (5G NR
/// codes only).
#[pyfunction]
#[pyo3(signature = (message, fec, rv=0))]
fn ldpc_encode<'py>(py: Python<'py>, message: &[u8], fec: &str, rv: usize) -> PyResult<Bound<'py, PyBytes>> {
    let c = ldpc_code(fec)?;
    if rv > 3 {
        return Err(PyValueError::new_err(format!("redundancy version {rv} (0..3)")));
    }
    let cw = if rv == 0 { c.encode(message) } else { ldpc_full(fec)?.encode_rv(message, rv) };
    cw.map(|cw| PyBytes::new(py, &cw))
        .ok_or_else(|| PyValueError::new_err(format!("message must be {} bytes", c.k / 8)))
}

/// LDPC soft decoding for experiments (the core's decoder): n x 2040 LLRs (positive = bit
/// 0), codeword after codeword -> per codeword its message, or None if it did not decode.
/// One thread: the callers run their own processes.
#[pyfunction]
fn ldpc_decode<'py>(py: Python<'py>, llr: Vec<f64>, fec: &str) -> PyResult<Vec<Option<Bound<'py, PyBytes>>>> {
    let c = ldpc_code(fec)?;
    if llr.len() % ic::ldpc::N != 0 {
        return Err(PyValueError::new_err(format!("{} LLRs: not a multiple of {}", llr.len(), ic::ldpc::N)));
    }
    Ok(c.decode_many(&llr, 1).into_iter().map(|(m, _)| m.map(|m| PyBytes::new(py, &m))).collect())
}

/// OFDM transmitter by modem name: samples of one block. papr_reduction=False: without
/// PAPR reduction (as the test vectors), else the modem's default.
#[pyfunction]
#[pyo3(signature = (name, data, papr_reduction=true))]
fn ofdm_modulate_block(name: &str, data: &[u8], papr_reduction: bool) -> PyResult<Vec<f64>> {
    let unknown = || PyValueError::new_err(format!("unknown OFDM modem {name:?}"));
    let mut m = ic::ofdm::OfdmModem::by_name(name).ok_or_else(unknown)?;
    if !papr_reduction {
        m.papr_db = None;
    }
    Ok(m.modulate_block(data))
}

/// The segment header's 32 bytes on air (header.encode), from its fields; layout =
/// (mode, width, height, cols, rows).
#[pyfunction]
#[pyo3(signature = (modem, fec, depth, n_blocks, first_block, image_id, layout, total_blocks,
                    postamble=false, round=0, rv=0, codec=1, first=0, rest=0, link=None))]
#[allow(clippy::too_many_arguments)]
fn header_encode<'py>(py: Python<'py>, modem: &str, fec: &str, depth: u8, n_blocks: u8,
                      first_block: u16, image_id: u16, layout: (u8, u16, u16, u8, u8), total_blocks: u16,
                      postamble: bool, round: u8, rv: u8, codec: u8, first: u32, rest: u32, link: Option<u16>) -> PyResult<Bound<'py, PyBytes>> {
    let (mode, width, height, cols, rows) = layout;
    let h = ic::header::Header { link, modem: modem.into(), fec: fec.into(), depth, n_blocks, first_block,
                                 image_id, layout: ic::header::Layout { mode, width, height, cols, rows },
                                 total_blocks, postamble, round, rv, carried: ic::header::Carried { codec, first, rest } };
    ic::header::encode(&h).map(|b| PyBytes::new(py, &b)).map_err(PyValueError::new_err)
}

/// The on-air tables a second implementation checks against (tests/test_spec.py):
/// modem_ids (None = retired), fec_ids (None = retired), header_version, ldpc_n, ldpc_codes {name: k},
/// uneven {name: (profile, main modulation, [(from Hz, modulation), ...])}.
#[pyfunction]
fn protocol_tables(py: Python<'_>) -> PyResult<Bound<'_, pyo3::types::PyDict>> {
    let d = pyo3::types::PyDict::new(py);
    d.set_item("modem_ids", ic::header::MODEM_IDS.to_vec())?;
    d.set_item("fec_ids", ic::header::FEC_IDS.to_vec())?;
    d.set_item("header_version", ic::header::VERSION)?;
    d.set_item("ldpc_n", ic::ldpc::N)?;
    let codes = pyo3::types::PyDict::new(py);
    for name in ic::header::FEC_IDS.iter().flatten() {
        if let Some(k) = ic::ldpc::k_of(name) {
            codes.set_item(name, k)?;
        }
    }
    d.set_item("ldpc_codes", codes)?;
    let uneven = pyo3::types::PyDict::new(py);
    for name in ic::header::MODEM_IDS.iter().flatten() {
        if let Some((profile, main, loading)) = ic::ofdm::uneven(name) {
            uneven.set_item(name, (profile, main, loading.to_vec()))?;
        }
    }
    d.set_item("uneven", uneven)?;
    Ok(d)
}

/// What the apps' modem table and the lab tools need to know of a modem, from the core:
/// {"analog"} for
/// every modem; for a digital one also "bit_rate" (data bits per second, pilots and
/// prefix excluded), "fec", "depth", "repair" (the defaults), "header" (the header
/// kind: "robust", "fast", "air" or "ultra") and "airtime_s" (one object of `payload` bytes).
#[pyfunction]
#[pyo3(signature = (name, payload=4000))]
fn modem_facts<'py>(py: Python<'py>, name: &str, payload: usize) -> PyResult<Bound<'py, pyo3::types::PyDict>> {
    let d = pyo3::types::PyDict::new(py);
    d.set_item("analog", ic::analog::is_analog(name) || ic::jscc::is_neural(name))?;
    if ic::analog::is_analog(name) || ic::jscc::is_neural(name) {
        return Ok(d);
    }
    let p = ic::tx::TxParams::new(name, None, None, None)
        .ok_or_else(|| PyValueError::new_err(format!("unknown modem {name:?}")))?;
    // an M-FSK modem (mfsk.rs) is no RxModem: SF bits per symbol of M / 2000 Hz seconds
    // (the room block: SF - 2 bits a symbol, PROTOCOL 19.7)
    let mfsk_rate = ic::mfsk::sf_of(name).map(|sf| {
        let b = ic::mfsk::block_of(name);
        if b == ic::mfsk::Block::Slow {
            return b.coded_bits() as f64 * ic::mfsk::SR / ic::mfsk::block_samples(sf, b) as f64;
        }
        ic::mfsk::bits_per_symbol(sf, b) as f64 * ic::mfsk::BAND_HZ / ic::mfsk::tones(sf) as f64
    });
    let bit_rate = match ic::segment::RxModem::by_name(name) {
        _ if mfsk_rate.is_some() => mfsk_rate.unwrap_or_default(),
        Some(ic::segment::RxModem::Ofdm(m)) => {
            let rows = &m.row_bits;
            rows.iter().sum::<usize>() as f64 / rows.len() as f64 * ic::ofdm::SAMPLE_RATE / m.profile.symbol() as f64
        }
        Some(ic::segment::RxModem::Fsk(f)) => f.baud * 2.0,
        None => return Err(PyValueError::new_err(format!("unknown modem {name:?}"))),
    };
    let raw = ic::header::Layout { mode: ic::picture::LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
    let obj = vec![0u8; payload];
    let airtime = ic::tx::airtime_objects(&[&obj], &raw, &p, 0, 0.0).map_err(|e| PyValueError::new_err(e.to_string()))?;
    d.set_item("bit_rate", bit_rate)?;
    d.set_item("fec", p.fec.clone())?;
    d.set_item("depth", p.depth)?;
    d.set_item("repair", p.repair_fraction)?;
    // the header kind its segments carry (PROTOCOL 5.2): "robust", "fast", "air" or "ultra"; an
    // M-FSK block carries header C (PROTOCOL 19.3) instead
    d.set_item("header", match p.header_kind() {
        _ if mfsk_rate.is_some() => "C",
        ic::header::Kind::Robust => "robust",
        ic::header::Kind::Fast => "fast",
        ic::header::Kind::Air => "air",
        ic::header::Kind::Ultra => "ultra",
        ic::header::Kind::Short => "short",
    })?;
    d.set_item("airtime_s", airtime)?;
    Ok(d)
}

/// An OFDM modem's grid (E27's training channel builds the same grid in PyTorch):
/// fft_size, cp, backoff, symbol, pilot_spacing (a carrier j of symbol s is a pilot when
/// (j + s) % pilot_spacing == 0; its value: PROTOCOL 6.3), carriers (FFT bins), bpc of
/// the main modulation; and the transmitter's level constants output_rms, clip,
/// papr_iterations.
#[pyfunction]
fn ofdm_layout<'py>(py: Python<'py>, name: &str) -> PyResult<Bound<'py, pyo3::types::PyDict>> {
    let m = ic::ofdm::OfdmModem::by_name(name)
        .ok_or_else(|| PyValueError::new_err(format!("unknown OFDM modem {name:?}")))?;
    let d = pyo3::types::PyDict::new(py);
    d.set_item("fft_size", m.profile.fft_size)?;
    d.set_item("cp", m.profile.cp)?;
    d.set_item("backoff", m.profile.backoff)?;
    d.set_item("symbol", m.profile.symbol())?;
    d.set_item("pilot_spacing", m.profile.pilot_spacing)?;
    d.set_item("carriers", m.carriers.clone())?;
    d.set_item("bpc", m.classes[0].bpc)?;
    d.set_item("output_rms", ic::ofdm::OUTPUT_RMS)?;
    d.set_item("clip", ic::ofdm::CLIP)?;
    d.set_item("papr_iterations", ic::ofdm::PAPR_ITERATIONS)?;
    Ok(d)
}

/// OFDM receiver by modem name: the n_bytes of one block starting at `start` (hard
/// decisions), or None when the audio is too short. For the ideal-channel BER against
/// theory (CLAUDE.md: the implementation loss must stay small).
#[pyfunction]
fn ofdm_demodulate_block<'py>(py: Python<'py>, name: &str, samples: Vec<f64>, start: usize, n_bytes: usize)
                              -> PyResult<Option<Bound<'py, PyBytes>>> {
    let m = ic::ofdm::OfdmModem::by_name(name)
        .ok_or_else(|| PyValueError::new_err(format!("unknown OFDM modem {name:?}")))?;
    Ok(m.demodulate_block(&samples, start, n_bytes, 0.0, None, None).ok().map(|r| PyBytes::new(py, &r.data)))
}

fn fsk_params(header: bool) -> ic::signals::FskParams {
    if header { ic::signals::FskParams::header() } else { ic::signals::FskParams::data() }
}

#[pyfunction]
fn fsk_modulate(data: &[u8], header: bool) -> Vec<f64> {
    if header {
        return ic::signals::fsk_modulate(data, &fsk_params(true));
    }
    // a data block as on air: scrambled
    ic::signals::fsk_modulate_blocks(&[data.to_vec()], &fsk_params(false))
}

/// (data, quality, timing offset, llr) or None (audio too short), as FskModem.demodulate_block.
#[pyfunction]
fn fsk_demodulate_block<'py>(py: Python<'py>, samples: Vec<f64>, start: usize, n_bytes: usize,
                             header: bool, freq_offset_hz: f64)
                             -> Option<(Bound<'py, PyBytes>, Vec<f64>, f64, Vec<f64>)> {
    let demodulate = if header { ic::signals::fsk_demodulate_block } else { ic::signals::fsk_demodulate_data };
    demodulate(&samples, start, n_bytes, &fsk_params(header), freq_offset_hz)
        .map(|(d, q, t, l)| (PyBytes::new(py, &d), q, t, l))
}

#[pyfunction]
fn preamble(fast_header: bool) -> Vec<f64> {
    ic::signals::preamble(fast_header)
}

/// The extreme modems' start mark (PROTOCOL 4.1).
#[pyfunction]
fn start_mark() -> Vec<f64> {
    ic::signals::start_mark()
}

/// [(start, score, freq_offset_hz, fast_header or None)], as sync.find_all_preambles.
#[pyfunction]
fn find_all_preambles(py: Python<'_>, samples: Vec<f64>, threshold: f64)
                      -> Vec<(usize, f64, f64, Option<bool>)> {
    py.detach(|| ic::sync::find_all_preambles(&samples, threshold))
        .into_iter().map(|r| (r.start, r.score, r.freq_offset_hz, r.fast_header)).collect()
}

fn signer_of(callsign: &str, seed: &[u8]) -> PyResult<ic::signing::Signer> {
    let seed: [u8; 32] = seed.try_into().map_err(|_| PyValueError::new_err("seed: 32 bytes"))?;
    ic::signing::Signer::from_seed(callsign, &seed).map_err(PyValueError::new_err)
}

/// crypto.seal with fixed salt and nonce, in Rust.
#[pyfunction]
fn crypto_seal<'py>(py: Python<'py>, plain: &[u8], passphrase: &str, ops: u8, mem_log2: u8, salt: Vec<u8>, nonce: Vec<u8>)
                    -> PyResult<Bound<'py, PyBytes>> {
    let salt: [u8; 16] = salt.try_into().map_err(|_| PyValueError::new_err("salt: 16 bytes"))?;
    let nonce: [u8; 24] = nonce.try_into().map_err(|_| PyValueError::new_err("nonce: 24 bytes"))?;
    let b = ic::crypto::seal_with(plain, passphrase, ops, mem_log2, &salt, &nonce)
        .map_err(|e| PyValueError::new_err(format!("{e:?}")))?;
    Ok(PyBytes::new(py, &b))
}

/// crypto.open_sealed in Rust: ValueError "wrong" / "<why>".
#[pyfunction]
fn crypto_open<'py>(py: Python<'py>, blob: &[u8], passphrase: &str) -> PyResult<Bound<'py, PyBytes>> {
    match ic::crypto::open(blob, passphrase) {
        Ok(p) => Ok(PyBytes::new(py, &p)),
        Err(ic::crypto::CryptoError::WrongPassphrase) => Err(PyValueError::new_err("wrong")),
        Err(e) => Err(PyValueError::new_err(format!("{e:?}"))),
    }
}

/// signing.sign in Rust (callsign, seed, time).
#[pyfunction]
fn sign_blob<'py>(py: Python<'py>, wrapped: &[u8], callsign: &str, seed: Vec<u8>, when: u32) -> PyResult<Bound<'py, PyBytes>> {
    let s = signer_of(callsign, &seed)?;
    Ok(PyBytes::new(py, &ic::signing::sign(wrapped, &s, when)))
}

/// signing.verify + describe in Rust: (wrapped, callsign, key, valid, time, when,
/// fingerprint, status, text) against the trusted keys file's text.
#[pyfunction]
#[allow(clippy::type_complexity)]
fn verify_blob<'py>(py: Python<'py>, blob: &[u8], trusted: &str)
                    -> PyResult<(Bound<'py, PyBytes>, String, Bound<'py, PyBytes>, bool, u32, String, String, String, String)> {
    let (inner, sig) = ic::signing::verify(blob).map_err(PyValueError::new_err)?;
    let ring = ic::signing::KeyRing::parse(trusted).map_err(PyValueError::new_err)?;
    let (st, text) = ring.describe(&sig);
    Ok((PyBytes::new(py, &inner), sig.callsign.clone(), PyBytes::new(py, &sig.public_key), sig.valid, sig.time,
        sig.when(), sig.fingerprint(), st.to_string(), text))
}

/// Key file text, line and fingerprint of a seed (Signer.save / line / fingerprint).
#[pyfunction]
fn signer_texts(callsign: &str, seed: Vec<u8>) -> PyResult<(String, String, String)> {
    let s = signer_of(callsign, &seed)?;
    let back = ic::signing::Signer::parse(&s.file_text()).map_err(PyValueError::new_err)?;
    assert_eq!(back.line(), s.line());
    Ok((s.file_text(), s.line(), ic::signing::fingerprint(&s.public_key())))
}

/// rx_status.need_db in Rust.
#[pyfunction]
fn need_db(modem: &str, fec: &str) -> Option<f64> {
    ic::rx_status::need_db(modem, fec)
}

/// image_codec geometry in Rust: (thumbnail size, layout (mode, w, h, cols, rows),
/// tile boxes, preview size, labels of every object) for encode_layers' arguments.
#[pyfunction]
#[pyo3(signature = (image_size, max_size, mode, grid=None))]
#[allow(clippy::type_complexity)]
fn picture_plan(image_size: (u32, u32), max_size: (u32, u32), mode: &str, grid: Option<(u32, u32)>)
                -> PyResult<((u32, u32), (u8, u16, u16, u8, u8), Vec<(u32, u32, u32, u32)>, (u32, u32), Vec<String>)> {
    use ic::picture as pic;
    let (w, h) = pic::thumbnail_size(image_size, max_size);
    let l = pic::plan(mode, w, h, grid).map_err(PyValueError::new_err)?;
    let labels = (0..ic::receiver::n_objects(&l)).map(|o| pic::object_label(Some(&l), o)).collect();
    Ok(((w, h), (l.mode, l.width, l.height, l.cols, l.rows), pic::tile_boxes(&l), pic::preview_size(&l), labels))
}

/// voice.compact_ogg in Rust.
#[pyfunction]
fn compact_ogg<'py>(py: Python<'py>, data: &[u8]) -> Bound<'py, PyBytes> {
    PyBytes::new(py, &ic::ogg::compact_ogg(data))
}

/// The core's events as Python tuples (kind, fields).
fn events_py<'py>(py: Python<'py>, events: Vec<ic::rx::Event>) -> Vec<Bound<'py, pyo3::types::PyTuple>> {
    use ic::rx::Event;
    events.into_iter().map(|e| {
        let t = match e {
            Event::Packet { obj, esi, k, block, .. } => ("packet", obj, esi, k, block).into_pyobject(py).unwrap().into_any(),
            Event::Object { obj, data } => ("object", obj, PyBytes::new(py, &data)).into_pyobject(py).unwrap().into_any(),
            Event::Partial { obj, data, length, .. } => ("partial", obj, PyBytes::new(py, &data), length).into_pyobject(py).unwrap().into_any(),
            Event::Block { block, ok, n, snr_db, modem, fec, .. } => ("block", block, ok, n, snr_db, modem, fec).into_pyobject(py).unwrap().into_any(),
            Event::CodewordFailed { block, index } => ("codeword_failed", block, index).into_pyobject(py).unwrap().into_any(),
            Event::Preamble { start, score, freq_offset_hz, header, newer, fast_header } => {
                // (an M-FSK block's header has no segment-header bytes: its modem is not in
                // MODEM_IDS, PROTOCOL 19.1; None then, as a preamble without a header)
                let h = header.and_then(|h| ic::header::encode(&h).ok()).map(|b| PyBytes::new(py, &b));
                ("preamble", start, score, freq_offset_hz, h, newer, fast_header).into_pyobject(py).unwrap().into_any()
            }
            Event::Layout(l) => ("layout", (l.mode, l.width, l.height, l.cols, l.rows)).into_pyobject(py).unwrap().into_any(),
            Event::AnalogProgress { obj, data } => ("analog_progress", obj, PyBytes::new(py, &data)).into_pyobject(py).unwrap().into_any(),
            Event::Repeat { image_id, .. } => ("repeat", image_id).into_pyobject(py).unwrap().into_any(),
            Event::Hint { modem, start, end, freq_offset_hz, score } =>
                ("hint", modem, start, end, freq_offset_hz, score).into_pyobject(py).unwrap().into_any(),
            // (the two-way link's frame, EXPERIMENT: its text)
            Event::Link { frame, start, snr_db, .. } => ("link", format!("{frame:?}"), start, snr_db).into_pyobject(py).unwrap().into_any(),
            // (display only: its modem, block start, first symbol, symbols here)
            Event::SymbolRows { modem, start, first, picked, .. } =>
                ("symbol_rows", modem, start, first, picked.len()).into_pyobject(py).unwrap().into_any(),
            Event::Memory { image_id, note } => {
                let (packets, known, k) = ic::receiver::note_parts(&note);
                ("memory", image_id, packets, known, k).into_pyobject(py).unwrap().into_any()
            }
        };
        t.cast_into().unwrap()
    }).collect()
}

/// The receivers and the memory they share are each behind their own lock (the core's
/// `Locked`, DECISIONS I1): a receiver decoding never makes another wait. A Python program may
/// make a receiver in one thread and feed it in another, so the methods take &self and
/// lock inside. A lock is taken without the GIL (inside py.detach) and Python
/// objects are made after it is released, so a thread waiting for a lock never holds what
/// the lock holder needs.
use ic::rx::Locked;

/// The memory of unfinished pictures by image_id, shared by receivers (receive(memory=...),
/// StreamReceiver(memory=...)).
#[pyclass]
struct RxMemory {
    inner: Locked<ic::rx::RxMemory>,
}

#[pymethods]
impl RxMemory {
    #[new]
    fn new() -> Self {
        RxMemory { inner: Locked::default() }
    }

    fn packets(&self, py: Python<'_>, image_id: u16) -> usize {
        let inner = &self.inner;
        py.detach(|| inner.lock().packets(image_id))
    }
}

/// A ReceiveResult as a dict with its field names.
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
    // codec 3: which bytes of a partial object are known (its bytes are then the whole object)
    let known = pyo3::types::PyDict::new(py);
    for (o, k) in &r.partial_known {
        known.set_item(o, k.clone())?;
    }
    d.set_item("partial_known", known)?;
    d.set_item("analog_snr_db", r.analog_snr_db)?;
    d.set_item("damaged", r.damaged)?;
    Ok(d)
}

/// stream.StreamReceiver in Rust: feed / flush; events as tuples, "done" as
/// ("done", result dict or None, reason, from the batch pass).
#[pyclass]
struct StreamReceiver {
    inner: Locked<ic::stream::StreamReceiver>,
}

#[pymethods]
impl StreamReceiver {
    /// memory: a RxMemory shared with other receivers (unfinished pictures by image_id).
    #[new]
    #[pyo3(signature = (listening=true, ultra=true, memory=None))]
    fn new(listening: bool, ultra: bool, memory: Option<PyRef<'_, RxMemory>>) -> Self {
        let mem = memory.map(|m| m.inner.clone());
        StreamReceiver { inner: Locked::new(ic::stream::StreamReceiver::new(listening, ultra, mem)) }
    }

    /// Decode these samples (the GIL is released meanwhile).
    fn feed(&self, py: Python<'_>, samples: Vec<f64>) {
        let inner = &self.inner;
        py.detach(|| inner.lock().feed(&samples));
    }

    /// feed with the samples as little-endian f64 bytes (numpy's tobytes: no list).
    fn feed_bytes(&self, py: Python<'_>, data: &[u8]) {
        let samples = f64s(data);
        let inner = &self.inner;
        py.detach(|| inner.lock().feed(&samples));
    }

    fn flush(&self, py: Python<'_>) {
        let inner = &self.inner;
        py.detach(|| inner.lock().flush());
    }

    #[getter]
    fn receiving(&self, py: Python<'_>) -> bool {
        let inner = &self.inner;
        py.detach(|| inner.lock().receiving())
    }

    #[getter]
    fn pilot_locked(&self, py: Python<'_>) -> bool {
        let inner = &self.inner;
        py.detach(|| inner.lock().pilot_locked())
    }

    fn take_events<'py>(&self, py: Python<'py>) -> PyResult<Vec<Bound<'py, pyo3::types::PyTuple>>> {
        let mut out = Vec::new();
        let mut rx = Vec::new();
        let inner = &self.inner;
        let events = py.detach(|| inner.lock().take_events());
        for e in events {
            match e {
                ic::stream::StreamEvent::Rx(ev) => rx.push(ev),
                ic::stream::StreamEvent::Post { .. } => {}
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

/// Little-endian f64 bytes -> samples.
fn f64s(data: &[u8]) -> Vec<f64> {
    data.chunks_exact(8).map(|b| f64::from_le_bytes(b.try_into().unwrap())).collect()
}

/// receive with the samples as little-endian f64 bytes (a numpy buffer, no Python list).
#[pyfunction]
#[pyo3(signature = (data, listening=true, memory=None, band=None))]
#[allow(clippy::type_complexity)]
fn receive_bytes<'py>(py: Python<'py>, data: &[u8], listening: bool,
                      memory: Option<PyRef<'py, RxMemory>>, band: Option<&str>)
                      -> PyResult<(Option<Bound<'py, pyo3::types::PyDict>>, Option<String>, Vec<Bound<'py, pyo3::types::PyTuple>>)> {
    receive(py, f64s(data), listening, memory, band)
}

/// The batch receiver: (result dict or None, error text or None, events).
#[pyfunction]
#[pyo3(signature = (samples, listening=true, memory=None, band=None))]
#[allow(clippy::type_complexity)]
fn receive<'py>(py: Python<'py>, samples: Vec<f64>, listening: bool,
                memory: Option<PyRef<'py, RxMemory>>, band: Option<&str>)
                -> PyResult<(Option<Bound<'py, pyo3::types::PyDict>>, Option<String>, Vec<Bound<'py, pyo3::types::PyTuple>>)> {
    let mem = memory.as_ref().map(|m| &m.inner);
    let band = band.map(|b| b.to_string());
    let out = py.detach(|| {
        // (the memory stays locked for the whole batch pass: it works on its states)
        let mut guard = mem.map(|m| m.lock());
        let mem = guard.as_deref_mut();
        let out = match band.as_deref() {
            None => ic::receiver::receive(&samples, listening, mem),
            Some("audible") => ic::receiver::receive_band(&samples, listening, mem, false),
            Some(_) => ic::receiver::receive_band(&samples, listening, mem, true),
        };
        out
    });
    let events = events_py(py, out.events);
    match out.result {
        Err(e) => Ok((None, Some(e.to_string()), events)),
        Ok(r) => Ok((Some(result_dict(py, &r)?), None, events)),
    }
}

/// The transmitter: (signal, timeline [(start, end, block, segment, modem, packets,
/// n_source)]). ValueError with the core's message on a refusal.
#[pyfunction]
#[pyo3(signature = (objects, layout, codec, modem, fec=None, depth=None, repair=None,
                    robust_preview=true, sequential=true, postamble=None, lead_in_s=0.0,
                    fm_emphasis_comp=false, more=0, more_fraction=0.3, papr_db=None, rv=0))]
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn transmit_objects(py: Python<'_>, objects: Vec<Vec<u8>>, layout: (u8, u16, u16, u8, u8), codec: u8, modem: &str,
                    fec: Option<&str>, depth: Option<usize>, repair: Option<f64>, robust_preview: bool,
                    sequential: bool, postamble: Option<bool>, lead_in_s: f64, fm_emphasis_comp: bool, more: usize,
                    more_fraction: f64, papr_db: Option<f64>, rv: u8)
                    -> PyResult<(Vec<f64>, Vec<(usize, usize, usize, usize, String, Vec<(usize, usize)>, Vec<(usize, usize)>)>)> {
    let mut p = ic::tx::TxParams::new(modem, fec, depth, repair)
        .ok_or_else(|| PyValueError::new_err(format!("unknown modem or FEC: {modem:?}, {fec:?}")))?;
    p.robust_preview = robust_preview;
    p.sequential = sequential;
    p.postamble = postamble;
    p.lead_in_s = lead_in_s;
    p.fm_emphasis_comp = fm_emphasis_comp;
    p.papr_db = papr_db;   // live A/B of the PAPR targets only (TxParams.papr_db)
    p.set_rv(rv).map_err(PyValueError::new_err)?;   // a repeat's redundancy version (PROTOCOL 7.2)
    let l = ic::header::Layout { mode: layout.0, width: layout.1, height: layout.2, cols: layout.3, rows: layout.4 };
    let refs: Vec<&[u8]> = objects.iter().map(|o| o.as_slice()).collect();
    let (sig, tl) = py.detach(|| ic::tx::transmit_objects(&refs, &l, codec, &p, more, more_fraction))
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
    Ok((sig, tl.into_iter().map(|b| (b.start, b.end, b.block, b.segment, b.modem, b.packets, b.n_source)).collect()))
}

/// transmit_objects with the signal as little-endian f64 bytes (a numpy buffer, no Python list).
#[pyfunction]
#[pyo3(signature = (objects, layout, codec, modem, fec=None, depth=None, repair=None,
                    robust_preview=true, sequential=true, postamble=None, lead_in_s=0.0,
                    fm_emphasis_comp=false, more=0, more_fraction=0.3, papr_db=None, rv=0))]
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn transmit_objects_bytes<'py>(py: Python<'py>, objects: Vec<Vec<u8>>, layout: (u8, u16, u16, u8, u8), codec: u8,
                               modem: &str, fec: Option<&str>, depth: Option<usize>, repair: Option<f64>,
                               robust_preview: bool, sequential: bool, postamble: Option<bool>, lead_in_s: f64,
                               fm_emphasis_comp: bool, more: usize, more_fraction: f64, papr_db: Option<f64>, rv: u8)
                               -> PyResult<(Bound<'py, PyBytes>, Vec<(usize, usize, usize, usize, String, Vec<(usize, usize)>, Vec<(usize, usize)>)>)> {
    let (sig, tl) = transmit_objects(py, objects, layout, codec, modem, fec, depth, repair, robust_preview,
                                     sequential, postamble, lead_in_s, fm_emphasis_comp, more, more_fraction, papr_db, rv)?;
    let bytes: Vec<u8> = sig.iter().flat_map(|v| v.to_le_bytes()).collect();
    Ok((PyBytes::new(py, &bytes), tl))
}

/// For measurements (sweep.py, DECISIONS I4): one raw payload (a single object, raw
/// layout, the WebP codec) sent with these settings. Returns (the signal as little-endian
/// f64 bytes, the bytes of every block as they go into the modem, info) with info =
/// {label, airtime_s, bit_rate (data bits per second inside the blocks: block bytes x 8 /
/// block time, without preambles and headers), fec, depth, repair}, the
/// defaults by modem filled in. fm_emphasis_comp: the transmitter's FM pre-emphasis
/// compensation. ValueError on an unknown modem or a refusal.
#[pyfunction]
#[pyo3(signature = (payload, modem, fec=None, depth=None, repair=None, fm_emphasis_comp=false))]
#[allow(clippy::type_complexity)]
fn transmit_measured<'py>(py: Python<'py>, payload: &[u8], modem: &str, fec: Option<&str>,
                          depth: Option<usize>, repair: Option<f64>, fm_emphasis_comp: bool)
                          -> PyResult<(Bound<'py, PyBytes>, Vec<Bound<'py, PyBytes>>, Bound<'py, pyo3::types::PyDict>)> {
    let mut p = ic::tx::TxParams::new(modem, fec, depth, repair)
        .ok_or_else(|| PyValueError::new_err(format!("unknown modem or FEC: {modem:?}, {fec:?}")))?;
    p.fm_emphasis_comp = fm_emphasis_comp;
    let raw = ic::header::Layout { mode: 0, width: 0, height: 0, cols: 1, rows: 1 };
    let codec = ic::packet::CODEC_WEBP;
    let objects: [&[u8]; 1] = [payload];
    let (sig, blocks) = py.detach(|| -> Result<_, ic::tx::TxError> {
        let s = ic::tx_stream::TxStream::new(&objects, &raw, codec, &p, 0, ic::tx::MORE_FRACTION)?;
        let blocks: Vec<Vec<u8>> = (0..s.timeline().len()).map(|b| s.block_bytes(b).expect("in the timeline")).collect();
        let (sig, _) = s.collect()?;
        Ok((sig, blocks))
    }).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let airtime = ic::tx::airtime_objects(&objects, &raw, &p, 0, ic::tx::MORE_FRACTION)
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
    let info = pyo3::types::PyDict::new(py);
    info.set_item("label", p.label())?;
    info.set_item("airtime_s", airtime)?;
    info.set_item("bit_rate", p.block_bytes() as f64 * 8.0 * 48000.0 / p.block_samples() as f64)?;
    info.set_item("fec", &p.fec)?;
    info.set_item("depth", p.depth)?;
    info.set_item("repair", p.repair_fraction)?;
    let bytes: Vec<u8> = sig.iter().flat_map(|v| v.to_le_bytes()).collect();
    Ok((PyBytes::new(py, &bytes), blocks.iter().map(|b| PyBytes::new(py, b)).collect(), info))
}

/// For measurements: receive (both bands, no memory, no events) with the samples as
/// little-endian f64 bytes. Returns (result dict or None, error text or None, {block
/// number: demodulated bytes}); the blocks come ALSO when nothing was decoded, so a
/// failed attempt still has a raw BER (receiver::receive_measured).
#[pyfunction]
#[pyo3(signature = (data))]
#[allow(clippy::type_complexity)]
fn receive_measured<'py>(py: Python<'py>, data: &[u8])
                         -> PyResult<(Option<Bound<'py, pyo3::types::PyDict>>, Option<String>, std::collections::BTreeMap<i64, Bound<'py, PyBytes>>)> {
    let samples = f64s(data);
    let (r, raw) = py.detach(|| ic::receiver::receive_measured(&samples));
    let raw = raw.into_iter().map(|(b, d)| (b, PyBytes::new(py, &d))).collect();
    match r {
        Err(e) => Ok((None, Some(e.to_string()), raw)),
        Ok(r) => Ok((Some(result_dict(py, &r)?), None, raw)),
    }
}

// --- the apps' API (phonon-api, DECISIONS I2): the CLI is a shell like the apps -----------

/// This Python process's session (its station, transmitter and receivers), as the apps
/// have theirs in the JNI layer.
fn session() -> &'static phonon_api::json::Session {
    static S: std::sync::OnceLock<phonon_api::json::Session> = std::sync::OnceLock::new();
    S.get_or_init(phonon_api::json::Session::new)
}

fn app_out(py: Python<'_>, o: phonon_api::json::Out) -> Py<PyAny> {
    match o {
        phonon_api::json::Out::Str(s) => s.into_pyobject(py).unwrap().into_any().unbind(),
        phonon_api::json::Out::Bytes(b) => PyBytes::new(py, &b).into_any().unbind(),
    }
}

fn json_list(args: &str) -> PyResult<Vec<serde_json::Value>> {
    phonon_api::json::parse_args(args).map_err(PyValueError::new_err)
}

/// phonon_api::json::Session::call: (name, JSON array of arguments, byte arguments) -> str | bytes.
#[pyfunction]
#[pyo3(signature = (name, args="[]", blobs=vec![]))]
fn app_call(py: Python<'_>, name: &str, args: &str, blobs: Vec<Vec<u8>>) -> PyResult<Py<PyAny>> {
    let a = json_list(args)?;
    let o = session().call(name, &phonon_api::json::Args(&a), &blobs).map_err(PyValueError::new_err)?;
    Ok(app_out(py, o))
}

#[pyfunction]
fn rx_new() -> i64 {
    session().rx_new()
}

#[pyfunction]
fn rx_free(h: i64) {
    session().rx_free(h)
}

fn receiver(h: i64) -> PyResult<phonon_api::Receiver> {
    session().receiver(h).map_err(PyValueError::new_err)
}

/// The waiting events as (kind, json).
fn events(r: &phonon_api::Receiver) -> Vec<(String, String)> {
    std::iter::from_fn(|| r.next_event()).map(|e| (e.kind().to_string(), e.json())).collect()
}

/// Run a file-mode call, collecting the events it delivers.
fn collect(r: &phonon_api::Receiver, f: impl FnOnce(&mut dyn FnMut() -> phonon_api::Result<()>) -> phonon_api::Result<()>)
           -> PyResult<Vec<(String, String)>> {
    let mut out = vec![];
    f(&mut || {
        out.extend(events(r));
        Ok(())
    }).map_err(|e| PyValueError::new_err(e.to_string()))?;
    Ok(out)
}

/// Feed 16-bit PCM; the events as (kind, json).
#[pyfunction]
fn rx_feed(h: i64, pcm: &[u8]) -> PyResult<Vec<(String, String)>> {
    let r = receiver(h)?;
    r.feed(&phonon_api::pcm16(pcm));
    Ok(events(&r))
}

/// A whole WAV file, as rxFeedWav reads it (P6: piece by piece, file mode); the events.
#[pyfunction]
fn rx_feed_wav(h: i64, wav: &[u8]) -> PyResult<Vec<(String, String)>> {
    let r = receiver(h)?;
    collect(&r, |d| r.feed_wav(wav, d))
}

/// The next bytes of a WAV file (any size, from its first byte on), fed in file mode as the
/// apps read a file (Receiver::wav_chunk): decode.py reads a recording 64 kB at a time, so
/// it is never whole in memory. The events.
#[pyfunction]
fn rx_wav_chunk(h: i64, bytes: &[u8]) -> PyResult<Vec<(String, String)>> {
    let r = receiver(h)?;
    collect(&r, |d| r.wav_chunk(bytes, d))
}

/// The end of the WAV file given to rx_wav_chunk (then flush); the events.
#[pyfunction]
fn rx_wav_end(h: i64) -> PyResult<Vec<(String, String)>> {
    let r = receiver(h)?;
    collect(&r, |d| r.wav_end(d))
}

#[pyfunction]
fn rx_flush(h: i64) -> PyResult<Vec<(String, String)>> {
    let r = receiver(h)?;
    r.flush();
    Ok(events(&r))
}

#[pyfunction]
#[pyo3(signature = (h, name, args="[]"))]
fn rx_call(py: Python<'_>, h: i64, name: &str, args: &str) -> PyResult<Py<PyAny>> {
    let a = json_list(args)?;
    let o = session().rx_call(h, name, &phonon_api::json::Args(&a)).map_err(PyValueError::new_err)?;
    Ok(app_out(py, o))
}

// --- the channel probe (probe.rs) ---------------------------------------------------------

#[pyfunction]
fn probe_make() -> Vec<f64> {
    ic::probe::make_probe()
}

/// The probe's fixed numbers for the tools (probe.py, hwtest.py): {"fs", "amplitude",
/// "preamble_a_s" (where preamble A starts in the probe file), "steps_db" (the level
/// steps), "guard_ms" {profile: its cyclic prefix minus the FFT backoff, ms: echoes
/// shorter than this do no harm}}.
#[pyfunction]
fn probe_info(py: Python<'_>) -> PyResult<Bound<'_, pyo3::types::PyDict>> {
    let d = pyo3::types::PyDict::new(py);
    d.set_item("fs", ic::signals::FS)?;
    d.set_item("amplitude", ic::tx::AMPLITUDE)?;
    d.set_item("preamble_a_s", ic::probe::LEAD_S)?;
    d.set_item("steps_db", ic::probe::STEPS_DB.to_vec())?;
    let g = pyo3::types::PyDict::new(py);
    for name in ic::probe::PROFILE_NAMES {
        let p = ic::ofdm::profile(name).expect("profile");
        g.set_item(name, (p.cp - p.backoff) as f64 / ic::signals::FS * 1000.0)?;
    }
    d.set_item("guard_ms", g)?;
    Ok(d)
}

fn band_dict<'py>(py: Python<'py>, b: &ic::probe::BandResult) -> PyResult<Bound<'py, pyo3::types::PyDict>> {
    let d = pyo3::types::PyDict::new(py);
    d.set_item("name", &b.name)?;
    d.set_item("band_hz", b.band_hz)?;
    d.set_item("snr_db", b.snr_db)?;
    d.set_item("sir_db", b.sir_db)?;
    d.set_item("effective_db", b.effective_db)?;
    Ok(d)
}

/// probe.analyze on the core: the ProbeReport's fields as a dict (ValueError = ProbeError).
#[pyfunction]
fn probe_analyze<'py>(py: Python<'py>, samples: Vec<f64>) -> PyResult<Bound<'py, pyo3::types::PyDict>> {
    let r = ic::probe::analyze(&samples).map_err(PyValueError::new_err)?;
    // the modes worth trying first: (MODEM/FEC, effective SNR of its band, SNR it worked
    // at live, hardware run), fastest first
    let suggest = ic::probe::suggest_modems(&r);
    let d = pyo3::types::PyDict::new(py);
    d.set_item("start", r.start)?;
    d.set_item("clock_ratio", r.clock_ratio)?;
    d.set_item("clock_ppm", r.clock_ppm)?;
    d.set_item("freq_offset_hz", r.freq_offset_hz)?;
    d.set_item("sync_scores", r.sync_scores)?;
    d.set_item("rec_peak_dbfs", r.rec_peak_dbfs)?;
    d.set_item("clipped_samples", r.clipped_samples)?;
    d.set_item("noise_dbfs_3k", r.noise_dbfs_3k)?;
    d.set_item("freqs", r.freqs)?;
    d.set_item("response_db", r.response_db)?;
    d.set_item("noise_psd", r.noise_psd)?;
    d.set_item("snr_density_db", r.snr_density_db)?;
    d.set_item("ir_t_ms", r.ir_t_ms)?;
    d.set_item("ir_db", r.ir_db)?;
    d.set_item("bands", r.bands.iter().map(|b| band_dict(py, b)).collect::<PyResult<Vec<_>>>()?)?;
    d.set_item("sweep_hz", r.sweep_hz)?;
    d.set_item("extra_bands", r.extra_bands.iter().map(|b| band_dict(py, b)).collect::<PyResult<Vec<_>>>()?)?;
    d.set_item("steps_rx_db", r.steps_rx_db)?;
    d.set_item("steps_thd_pct", r.steps_thd_pct)?;
    d.set_item("warnings", r.warnings)?;
    d.set_item("suggest", suggest)?;
    d.set_item("impulse_response", r.impulse_response)?;
    Ok(d)
}

#[pymodule]
fn phonon_core(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(build_packet, m)?)?;
    m.add_function(wrap_pyfunction!(fountain_coefficients, m)?)?;
    m.add_function(wrap_pyfunction!(fountain_symbol, m)?)?;
    m.add_function(wrap_pyfunction!(ldpc_edges, m)?)?;
    m.add_function(wrap_pyfunction!(ldpc_encode, m)?)?;
    m.add_function(wrap_pyfunction!(ldpc_decode, m)?)?;
    m.add_function(wrap_pyfunction!(ofdm_modulate_block, m)?)?;
    m.add_function(wrap_pyfunction!(header_encode, m)?)?;
    m.add_function(wrap_pyfunction!(protocol_tables, m)?)?;
    m.add_function(wrap_pyfunction!(modem_facts, m)?)?;
    m.add_function(wrap_pyfunction!(ofdm_layout, m)?)?;
    m.add_function(wrap_pyfunction!(ofdm_demodulate_block, m)?)?;
    m.add_function(wrap_pyfunction!(fsk_modulate, m)?)?;
    m.add_function(wrap_pyfunction!(fsk_demodulate_block, m)?)?;
    m.add_function(wrap_pyfunction!(preamble, m)?)?;
    m.add_function(wrap_pyfunction!(start_mark, m)?)?;
    m.add_function(wrap_pyfunction!(find_all_preambles, m)?)?;
    m.add_function(wrap_pyfunction!(receive_bytes, m)?)?;
    m.add_function(wrap_pyfunction!(transmit_measured, m)?)?;
    m.add_function(wrap_pyfunction!(receive_measured, m)?)?;
    m.add_function(wrap_pyfunction!(transmit_objects_bytes, m)?)?;
    m.add_function(wrap_pyfunction!(app_call, m)?)?;
    m.add_function(wrap_pyfunction!(rx_new, m)?)?;
    m.add_function(wrap_pyfunction!(rx_free, m)?)?;
    m.add_function(wrap_pyfunction!(rx_feed, m)?)?;
    m.add_function(wrap_pyfunction!(rx_feed_wav, m)?)?;
    m.add_function(wrap_pyfunction!(rx_wav_chunk, m)?)?;
    m.add_function(wrap_pyfunction!(rx_wav_end, m)?)?;
    m.add_function(wrap_pyfunction!(rx_flush, m)?)?;
    m.add_function(wrap_pyfunction!(rx_call, m)?)?;
    m.add_function(wrap_pyfunction!(crypto_seal, m)?)?;
    m.add_function(wrap_pyfunction!(crypto_open, m)?)?;
    m.add_function(wrap_pyfunction!(sign_blob, m)?)?;
    m.add_function(wrap_pyfunction!(verify_blob, m)?)?;
    m.add_function(wrap_pyfunction!(signer_texts, m)?)?;
    m.add_function(wrap_pyfunction!(need_db, m)?)?;
    m.add_function(wrap_pyfunction!(picture_plan, m)?)?;
    m.add_function(wrap_pyfunction!(compact_ogg, m)?)?;
    m.add_class::<RxMemory>()?;
    m.add_function(wrap_pyfunction!(receive, m)?)?;
    m.add_class::<StreamReceiver>()?;
    m.add_function(wrap_pyfunction!(transmit_objects, m)?)?;
    m.add_function(wrap_pyfunction!(probe_make, m)?)?;
    m.add_function(wrap_pyfunction!(probe_info, m)?)?;
    m.add_function(wrap_pyfunction!(probe_analyze, m)?)?;
    Ok(())
}
