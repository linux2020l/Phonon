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

/// OFDM transmitter by modem name: samples of one block. papr_reduction=False: without
/// PAPR reduction (as the test vectors; a "profile-modulation" name only), else the
/// modem's default.
#[pyfunction]
#[pyo3(signature = (name, data, papr_reduction=true))]
fn ofdm_modulate_block(name: &str, data: &[u8], papr_reduction: bool) -> PyResult<Vec<f64>> {
    let unknown = || PyValueError::new_err(format!("unknown OFDM modem {name:?}"));
    let m = if papr_reduction {
        ic::ofdm::OfdmModem::by_name(name).ok_or_else(unknown)?
    } else {
        let (p, md) = name.split_once('-').ok_or_else(unknown)?;
        ic::ofdm::OfdmModem::new(ic::ofdm::profile(p).ok_or_else(unknown)?,
                                 ic::ofdm::modulation(md).ok_or_else(unknown)?, None, None)
    };
    Ok(m.modulate_block(data))
}

/// The segment header's 40 bytes on air (header.encode), from its fields; layout =
/// (mode, width, height, cols, rows).
#[pyfunction]
#[pyo3(signature = (modem, fec, rs_parity, depth, n_blocks, first_block, image_id, layout, total_blocks,
                    postamble=false, round=0))]
#[allow(clippy::too_many_arguments)]
fn header_encode<'py>(py: Python<'py>, modem: &str, fec: &str, rs_parity: u8, depth: u8, n_blocks: u8,
                      first_block: u16, image_id: u16, layout: (u8, u16, u16, u8, u8), total_blocks: u16,
                      postamble: bool, round: u8) -> PyResult<Bound<'py, PyBytes>> {
    let (mode, width, height, cols, rows) = layout;
    let h = ic::header::Header { modem: modem.into(), fec: fec.into(), rs_parity, depth, n_blocks, first_block,
                                 image_id, layout: ic::header::Layout { mode, width, height, cols, rows },
                                 total_blocks, postamble, round };
    ic::header::encode(&h).map(|b| PyBytes::new(py, &b)).map_err(PyValueError::new_err)
}

/// The on-air tables a second implementation checks against (tests/test_spec.py):
/// modem_ids (None = retired), fec_ids, header_version, ldpc_n, ldpc_codes {name: k},
/// uneven {name: (profile, modulation, low modulation, below Hz)}.
#[pyfunction]
fn protocol_tables(py: Python<'_>) -> PyResult<Bound<'_, pyo3::types::PyDict>> {
    let d = pyo3::types::PyDict::new(py);
    d.set_item("modem_ids", ic::header::MODEM_IDS.to_vec())?;
    d.set_item("fec_ids", ic::header::FEC_IDS.to_vec())?;
    d.set_item("header_version", ic::header::VERSION)?;
    d.set_item("ldpc_n", ic::ldpc::N)?;
    let codes = pyo3::types::PyDict::new(py);
    for name in ic::header::FEC_IDS {
        if let Some(k) = ic::ldpc::k_of(name) {
            codes.set_item(name, k)?;
        }
    }
    d.set_item("ldpc_codes", codes)?;
    let uneven = pyo3::types::PyDict::new(py);
    for name in ic::header::MODEM_IDS.iter().flatten() {
        if let Some(u) = ic::ofdm::uneven(name) {
            uneven.set_item(name, u)?;
        }
    }
    d.set_item("uneven", uneven)?;
    Ok(d)
}

/// What the apps' modem table and the lab tools need to know of a modem, from the core
/// (DECISIONS I4: the Python twin that answered this is gone): {"analog", "band"} for
/// every modem; for a digital one also "bit_rate" (data bits per second, pilots and
/// prefix excluded), "fec", "depth", "repair" (the defaults), "fast_header" (a fast or
/// air header, not the robust one) and "airtime_s" (one object of `payload` bytes).
#[pyfunction]
#[pyo3(signature = (name, payload=4000))]
fn modem_facts<'py>(py: Python<'py>, name: &str, payload: usize) -> PyResult<Bound<'py, pyo3::types::PyDict>> {
    let d = pyo3::types::PyDict::new(py);
    let base = ic::header::split_band(name).map(|(b, _)| b.to_string()).unwrap_or_else(|_| name.to_string());
    d.set_item("analog", ic::analog::is_analog(name) || ic::jscc::is_neural(name))?;
    d.set_item("band", ic::header::supports_band(&base))?;
    if ic::analog::is_analog(name) || ic::jscc::is_neural(name) {
        return Ok(d);
    }
    let p = ic::tx::TxParams::new(name, None, 0, None, None)
        .ok_or_else(|| PyValueError::new_err(format!("unknown modem {name:?}")))?;
    let bit_rate = match ic::segment::RxModem::by_name(name) {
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
    d.set_item("fast_header", p.header_kind() != ic::header::Kind::Robust)?;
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

/// filedata.unwrap in Rust: (name, data, text, ok, voice, image, sealed, signature) with
/// signature = (callsign, public key, valid, time) or None; ValueError
/// "need" / "wrong" / "bad: <why>".
#[pyfunction]
#[pyo3(signature = (wrapped, passphrase=None))]
#[allow(clippy::type_complexity)]
fn file_unwrap<'py>(py: Python<'py>, wrapped: &[u8], passphrase: Option<&str>)
                    -> PyResult<(String, Bound<'py, PyBytes>, bool, bool, bool, bool, bool,
                                 Option<(String, Bound<'py, PyBytes>, bool, u32)>)> {
    use ic::filedata::OpenError;
    let f = ic::filedata::unwrap(wrapped, passphrase).map_err(|e| PyValueError::new_err(match e {
        OpenError::NeedPassphrase => "need".to_string(),
        OpenError::WrongPassphrase => "wrong".to_string(),
        OpenError::Bad(b) => format!("bad: {b}"),
    }))?;
    let sig = f.signature.map(|s| (s.callsign, PyBytes::new(py, &s.public_key), s.valid, s.time));
    Ok((f.name, PyBytes::new(py, &f.data), f.text, f.crc_ok, f.voice, f.image, f.sealed, sig))
}

/// filedata.peek in Rust.
#[pyfunction]
fn file_peek(first_object: &[u8]) -> Option<(String, u32, bool)> {
    ic::filedata::peek(first_object)
}

fn signer_of(callsign: &str, seed: &[u8]) -> PyResult<ic::signing::Signer> {
    let seed: [u8; 32] = seed.try_into().map_err(|_| PyValueError::new_err("seed: 32 bytes"))?;
    ic::signing::Signer::from_seed(callsign, &seed).map_err(PyValueError::new_err)
}

/// filedata.encode (check_limit=False) in Rust; signer = (callsign, seed, when).
#[pyfunction]
#[pyo3(signature = (data, name, symbol_size, text=false, voice=false, image=false, passphrase=None, signer=None))]
#[allow(clippy::too_many_arguments)]
fn file_encode<'py>(py: Python<'py>, data: &[u8], name: &str, symbol_size: usize, text: bool, voice: bool, image: bool,
                    passphrase: Option<&str>, signer: Option<(String, Vec<u8>, u32)>) -> PyResult<Vec<Bound<'py, PyBytes>>> {
    let s = match &signer {
        Some((call, seed, when)) => Some((signer_of(call, seed)?, *when)),
        None => None,
    };
    let seal = ic::filedata::Seal { passphrase, signer: s.as_ref().map(|(s, w)| (s, *w)) };
    let objs = ic::filedata::encode(data, name, symbol_size, text, voice, image, &seal)
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
    Ok(objs.iter().map(|o| PyBytes::new(py, o)).collect())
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

/// rx_status in Rust: events = [("preamble", has_header, postamble) | ("block", block, ok,
/// n, snr, modem, fec) | ("picture",) | ("done", ok or None)]; the lamps after each, as
/// dicts like RxStatus.lamps(peak_db, pilot).
#[pyfunction]
fn rx_status_run<'py>(py: Python<'py>, events: Vec<Bound<'py, pyo3::types::PyTuple>>, peak_db: Option<f64>, pilot: bool)
                      -> PyResult<Vec<Bound<'py, pyo3::types::PyDict>>> {
    use ic::rx::Event;
    let mut st = ic::rx_status::RxStatus::default();
    let mut out = vec![];
    for e in events {
        let kind: String = e.get_item(0)?.extract()?;
        match kind.as_str() {
            "preamble" => {
                let (has, post): (bool, bool) = (e.get_item(1)?.extract()?, e.get_item(2)?.extract()?);
                let layout = match e.len() > 3 { true => lay(e.get_item(3)?.extract()?), false => Default::default() };
                let header = has.then(|| ic::header::Header { postamble: post, layout, ..test_header() });
                st.event(&Event::Preamble { start: 0, score: 1.0, freq_offset_hz: 0.0, header, newer: None,
                                            fast_header: None });
            }
            "block" => st.event(&Event::Block { block: e.get_item(1)?.extract()?, ok: e.get_item(2)?.extract()?,
                n: e.get_item(3)?.extract()?, snr_db: e.get_item(4)?.extract()?, modem: e.get_item(5)?.extract()?,
                fec: e.get_item(6)?.extract()? }),
            "picture" => st.event(&Event::Packet { obj: 0, esi: 0, k: 1, block: 0 }),
            "layout" => st.event(&Event::Layout(lay(e.get_item(1)?.extract()?))),
            "packet" => st.event(&Event::Packet { obj: e.get_item(1)?.extract()?, esi: e.get_item(2)?.extract()?,
                                                  k: e.get_item(3)?.extract()?, block: 0 }),
            "object" => st.event(&Event::Object { obj: e.get_item(1)?.extract()?, data: vec![] }),
            "partial" => st.event(&Event::Partial { obj: e.get_item(1)?.extract()?, data: e.get_item(2)?.extract()?,
                                                    length: 0 }),
            "done" => st.done(e.get_item(1)?.extract()?, None),
            _ => return Err(PyValueError::new_err(kind)),
        }
        let l = st.lamps(peak_db, pilot);
        let d = pyo3::types::PyDict::new(py);
        for (k, v) in [("input", l.input), ("pilot", l.pilot), ("preamble", l.preamble), ("header", l.header),
                       ("data", l.data), ("picture", l.picture)] {
            d.set_item(k, v)?;
        }
        d.set_item("snr_db", l.snr_db)?;
        d.set_item("need_db", l.need_db)?;
        d.set_item("modem", l.modem)?;
        d.set_item("text", l.text)?;
        d.set_item("progress", l.progress)?;
        out.push(d);
    }
    Ok(out)
}

/// (mode, width, height, cols, rows) -> Layout
fn lay(t: (u8, u16, u16, u8, u8)) -> ic::header::Layout {
    ic::header::Layout { mode: t.0, width: t.1, height: t.2, cols: t.3, rows: t.4 }
}

/// Any decodable header (rx_status only looks at postamble and layout).
fn test_header() -> ic::header::Header {
    ic::header::Header {
        modem: "air-16qam".into(), fec: "ldpc23".into(), rs_parity: 0, depth: 1, n_blocks: 1, first_block: 0,
        image_id: 0, layout: Default::default(), total_blocks: 1, postamble: false, round: 0,
    }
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
            Event::Block { block, ok, n, snr_db, modem, fec } => ("block", block, ok, n, snr_db, modem, fec).into_pyobject(py).unwrap().into_any(),
            Event::CodewordFailed { block, index } => ("codeword_failed", block, index).into_pyobject(py).unwrap().into_any(),
            Event::Preamble { start, score, freq_offset_hz, header, newer, fast_header } => {
                let h = header.map(|h| PyBytes::new(py, &ic::header::encode(&h).unwrap()));
                ("preamble", start, score, freq_offset_hz, h, newer, fast_header).into_pyobject(py).unwrap().into_any()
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
        // (keep_raw: the test compares the demodulated bytes with the reference)
        let mut st = ic::rx::RxState { listening: true, keep_raw: true, ..Default::default() };
        let mut dec = ic::segment::SegmentDecoder::new(std::sync::Arc::new(m), p, image_id, start, n_blocks, first_block, df,
                                                       clock_ratio, clock_guess);
        dec.names = (modem.to_string(), fec.to_string());
        dec.step(&samples, &mut st);
        dec.finish(&samples, &mut st);
        st
    });
    let raw = st.raw_blocks.iter().map(|(&b, d)| (b, PyBytes::new(py, d))).collect();
    Ok((events_py(py, st.events), st.total, st.failed, st.corrected, st.max_drift, raw))
}

/// The receivers and the memory they share are each behind their own lock (the core's
/// `Locked`, DECISIONS I1): a receiver decoding never makes another wait. The desktop GUI
/// makes a receiver in one thread and feeds it in another, so the Python methods take
/// &self and lock inside. A lock is taken without the GIL (inside py.detach) and Python
/// objects are made after it is released, so a thread waiting for a lock never holds what
/// the lock holder needs.
use ic::rx::Locked;

/// pipeline.RxMemory in Rust (for receive(memory=...) and StreamReceiver(memory=...)).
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
#[pyo3(signature = (data, use_erasures=true, listening=true, memory=None, band=None))]
#[allow(clippy::type_complexity)]
fn receive_bytes<'py>(py: Python<'py>, data: &[u8], use_erasures: bool, listening: bool,
                      memory: Option<PyRef<'py, RxMemory>>, band: Option<&str>)
                      -> PyResult<(Option<Bound<'py, pyo3::types::PyDict>>, Option<String>, Vec<Bound<'py, pyo3::types::PyTuple>>)> {
    receive(py, f64s(data), use_erasures, listening, memory, band)
}

/// pipeline.receive in Rust: (result dict or None, error text or None, events).
#[pyfunction]
#[pyo3(signature = (samples, use_erasures=true, listening=true, memory=None, band=None))]
#[allow(clippy::type_complexity)]
fn receive<'py>(py: Python<'py>, samples: Vec<f64>, use_erasures: bool, listening: bool,
                memory: Option<PyRef<'py, RxMemory>>, band: Option<&str>)
                -> PyResult<(Option<Bound<'py, pyo3::types::PyDict>>, Option<String>, Vec<Bound<'py, pyo3::types::PyTuple>>)> {
    let mem = memory.as_ref().map(|m| &m.inner);
    let band = band.map(|b| b.to_string());
    let out = py.detach(|| {
        // (the memory stays locked for the whole batch pass: it works on its states)
        let mut guard = mem.map(|m| m.lock());
        let mem = guard.as_deref_mut();
        let out = match band.as_deref() {
            None => ic::receiver::receive(&samples, use_erasures, listening, mem),
            Some("audible") => ic::receiver::receive_band(&samples, use_erasures, listening, mem, false),
            Some(_) => ic::receiver::receive_band(&samples, use_erasures, listening, mem, true),
        };
        out
    });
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

/// transmit_objects with the signal as little-endian f64 bytes (a numpy buffer, no Python list).
#[pyfunction]
#[pyo3(signature = (objects, layout, codec, modem, fec=None, rs_parity=32, depth=None, repair=None,
                    robust_preview=true, sequential=true, postamble=None, lead_in_s=0.0,
                    fm_emphasis_comp=false, more=0, more_fraction=0.3))]
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn transmit_objects_bytes<'py>(py: Python<'py>, objects: Vec<Vec<u8>>, layout: (u8, u16, u16, u8, u8), codec: u8,
                               modem: &str, fec: Option<&str>, rs_parity: u8, depth: Option<usize>, repair: Option<f64>,
                               robust_preview: bool, sequential: bool, postamble: Option<bool>, lead_in_s: f64,
                               fm_emphasis_comp: bool, more: usize, more_fraction: f64)
                               -> PyResult<(Bound<'py, PyBytes>, Vec<(usize, usize, usize, usize, String, Vec<(usize, usize)>, Vec<(usize, usize)>)>)> {
    let (sig, tl) = transmit_objects(py, objects, layout, codec, modem, fec, rs_parity, depth, repair, robust_preview,
                                     sequential, postamble, lead_in_s, fm_emphasis_comp, more, more_fraction)?;
    let bytes: Vec<u8> = sig.iter().flat_map(|v| v.to_le_bytes()).collect();
    Ok((PyBytes::new(py, &bytes), tl))
}

/// For measurements (sweep.py, DECISIONS I4): one raw payload (a single object, raw
/// layout, the WebP codec) sent with these settings. Returns (the signal as little-endian
/// f64 bytes, the bytes of every block as they go into the modem, info) with info =
/// {label, airtime_s, bit_rate (data bits per second inside the blocks: block bytes x 8 /
/// block time, without preambles and headers), fec, rs_parity, depth, repair}, the
/// defaults by modem filled in. fm_emphasis_comp: the transmitter's FM pre-emphasis
/// compensation. ValueError on an unknown modem or a refusal.
#[pyfunction]
#[pyo3(signature = (payload, modem, fec=None, rs_parity=32, depth=None, repair=None, fm_emphasis_comp=false))]
#[allow(clippy::type_complexity)]
fn transmit_measured<'py>(py: Python<'py>, payload: &[u8], modem: &str, fec: Option<&str>, rs_parity: u8,
                          depth: Option<usize>, repair: Option<f64>, fm_emphasis_comp: bool)
                          -> PyResult<(Bound<'py, PyBytes>, Vec<Bound<'py, PyBytes>>, Bound<'py, pyo3::types::PyDict>)> {
    let mut p = ic::tx::TxParams::new(modem, fec, rs_parity, depth, repair)
        .ok_or_else(|| PyValueError::new_err(format!("unknown modem {modem:?}")))?;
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
    info.set_item("rs_parity", if p.fec == "rs" { p.rs_parity } else { 0 })?;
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
#[pyo3(signature = (data, use_erasures=true))]
#[allow(clippy::type_complexity)]
fn receive_measured<'py>(py: Python<'py>, data: &[u8], use_erasures: bool)
                         -> PyResult<(Option<Bound<'py, pyo3::types::PyDict>>, Option<String>, std::collections::BTreeMap<i64, Bound<'py, PyBytes>>)> {
    let samples = f64s(data);
    let (r, raw) = py.detach(|| ic::receiver::receive_measured(&samples, use_erasures));
    let raw = raw.into_iter().map(|(b, d)| (b, PyBytes::new(py, &d))).collect();
    match r {
        Err(e) => Ok((None, Some(e.to_string()), raw)),
        Ok(r) => Ok((Some(result_dict(py, &r)?), None, raw)),
    }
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
    Ok(ic::analog::transmit(e, w, h, image_id).0)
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
    rx.keep_groups = true;
    let mut out = vec![];
    for c in cuts {
        if let Some(p) = rx.step(&samples[..c.min(samples.len())]) {
            out.push((p.groups, PyBytes::new(py, &p.rgb), p.snr_db, rx.finished));
        }
    }
    let state = if rx.lost { "lost" } else if rx.finished { "finished" } else { "more" };
    Ok((out, state.to_string()))
}


/// jscc.transmit in Rust: values (sending order, as re / im) -> the signal.
#[pyfunction]
fn jscc_transmit(modem: &str, re: Vec<f64>, im: Vec<f64>, w: usize, h: usize) -> PyResult<Vec<f64>> {
    let v: Vec<_> = re.iter().zip(&im).map(|(&a, &b)| ic::jscc::Complex64::new(a, b)).collect();
    ic::jscc::transmit(modem, &v, w, h).map(|(x, _)| x).map_err(PyValueError::new_err)
}

static JSCC_SEEN: std::sync::Mutex<Vec<f32>> = std::sync::Mutex::new(Vec::new());
static JSCC_ONE_RUN: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn jscc_capture(_: &str, input: &[f32], _: usize, _: usize) -> Option<Vec<f32>> {
    *JSCC_SEEN.lock().unwrap() = input.to_vec();
    None
}

/// The core's receiver on a recording with a neural picture: the decoder's input it
/// builds (empty: none).
#[pyfunction]
fn jscc_decoder_input(py: Python<'_>, samples: Vec<f64>) -> Vec<f32> {
    py.detach(|| {
        // one at a time: the decoder hook is process-wide
        let _g = JSCC_ONE_RUN.lock().unwrap_or_else(|e| e.into_inner());
        JSCC_SEEN.lock().unwrap().clear();
        ic::jscc::set_decoder(Some(jscc_capture));
        let _ = ic::receiver::receive(&samples, true, false, None);
        ic::jscc::set_decoder(None);
        std::mem::take(&mut *JSCC_SEEN.lock().unwrap())
    })
}


// --- classic SSTV (sstv.rs) --------------------------------------------------------------

/// The mode table: [(key, name, family, vis, width, height, seconds)].
#[pyfunction]
fn sstv_modes() -> Vec<(String, String, String, u32, usize, usize, f64)> {
    ic::sstv::modes().iter()
        .map(|m| (m.key.into(), m.name.into(), m.family.into(), m.vis, m.width, m.height, m.seconds()))
        .collect()
}

/// RGB bytes at the mode's size -> SSTV audio.
#[pyfunction]
#[pyo3(signature = (rgb, key, sr=48000, vis=true))]
fn sstv_transmit(rgb: &[u8], key: &str, sr: u32, vis: bool) -> PyResult<Vec<f32>> {
    let m = ic::sstv::get_mode(key).ok_or_else(|| PyValueError::new_err(format!("unknown SSTV mode {key}")))?;
    if rgb.len() != m.width * m.height * 3 {
        return Err(PyValueError::new_err("picture size != mode size"));
    }
    Ok(ic::sstv::transmit(rgb, m, sr, vis))
}

/// Every picture: [(key, rgb, start_s, vis, offset_hz, clock_ppm, syncs, rows, snr_db, notes)].
#[pyfunction]
#[allow(clippy::type_complexity)]
fn sstv_receive<'py>(py: Python<'py>, samples: Vec<f64>, sr: u32)
                     -> Vec<(String, Bound<'py, PyBytes>, f64, bool, f64, f64, usize, usize, f64, Vec<String>)> {
    ic::sstv::receive(&samples, sr).into_iter()
        .map(|p| (p.mode.key.to_string(), PyBytes::new(py, &p.image), p.start_s, p.vis, p.offset_hz,
                  p.clock_ppm, p.syncs, p.rows, p.snr_db, p.notes))
        .collect()
}


/// sstv.LiveReceiver in Rust, fed `piece`-sample pieces (then flush): every event as
/// (kind, key, rgb, rows, snr_db, clock_ppm, offset_hz, vis, start_s).
#[pyfunction]
#[pyo3(signature = (samples, piece, detect_without_vis=true))]
#[allow(clippy::type_complexity)]
fn sstv_live<'py>(py: Python<'py>, samples: Vec<f64>, piece: usize, detect_without_vis: bool)
                  -> Vec<(String, String, Bound<'py, PyBytes>, usize, f64, f64, f64, bool, f64)> {
    use ic::sstv::LiveEvent;
    let mut rx = ic::sstv::Live::new(detect_without_vis);
    let mut ev = vec![];
    for c in samples.chunks(piece.max(1)) {
        rx.feed(c);
        ev.extend(rx.take_events());
    }
    rx.flush();
    ev.extend(rx.take_events());
    ev.into_iter().map(|e| {
        let (kind, p) = match e {
            LiveEvent::Start(p) => ("start", p),
            LiveEvent::Progress(p) => ("progress", p),
            LiveEvent::Done(p) => ("done", p),
        };
        (kind.to_string(), p.mode.key.to_string(), PyBytes::new(py, &p.image), p.rows, p.snr_db,
         p.clock_ppm, p.offset_hz, p.vis, p.start_s)
    }).collect()
}

// --- the Android layer (phonon-jni) -----------------------------------------------------

fn app_out(py: Python<'_>, o: phonon_jni::app::Out) -> Py<PyAny> {
    match o {
        phonon_jni::app::Out::Str(s) => s.into_pyobject(py).unwrap().into_any().unbind(),
        phonon_jni::app::Out::Bytes(b) => PyBytes::new(py, &b).into_any().unbind(),
    }
}

fn json_list(args: &str) -> PyResult<Vec<serde_json::Value>> {
    match serde_json::from_str(args).map_err(|e| PyValueError::new_err(e.to_string()))? {
        serde_json::Value::Array(v) => Ok(v),
        v => Ok(vec![v]),
    }
}

/// phonon-jni app::call: (name, JSON array of arguments, byte arguments) -> str | bytes.
#[pyfunction]
#[pyo3(signature = (name, args="[]", blobs=vec![]))]
fn app_call(py: Python<'_>, name: &str, args: &str, blobs: Vec<Vec<u8>>) -> PyResult<Py<PyAny>> {
    let a = json_list(args)?;
    let o = phonon_jni::app::call(name, &phonon_jni::app::Args(&a), &blobs).map_err(PyValueError::new_err)?;
    Ok(app_out(py, o))
}

#[pyfunction]
fn rx_new() -> i64 {
    phonon_jni::rxapp::new_receiver()
}

#[pyfunction]
fn rx_free(h: i64) {
    phonon_jni::rxapp::free(h)
}

fn rx_events(h: i64) -> PyResult<Vec<(String, String)>> {
    let mut out = vec![];
    while let Some(e) = phonon_jni::rxapp::next_event(h).map_err(PyValueError::new_err)? {
        out.push(e);
    }
    Ok(out)
}

/// Feed 16-bit PCM; the events as (kind, json).
#[pyfunction]
fn rx_feed(h: i64, pcm: &[u8]) -> PyResult<Vec<(String, String)>> {
    phonon_jni::rxapp::feed(h, &phonon_jni::rxapp::pcm16(pcm)).map_err(PyValueError::new_err)?;
    rx_events(h)
}

/// A whole WAV file, as rxFeedWav reads it (P6: piece by piece, file mode); the events.
#[pyfunction]
fn rx_feed_wav(h: i64, wav: &[u8]) -> PyResult<Vec<(String, String)>> {
    let mut out = vec![];
    phonon_jni::rxapp::feed_wav(h, wav, &mut || {
        out.extend(rx_events(h).map_err(|e| e.to_string())?);
        Ok(())
    }).map_err(PyValueError::new_err)?;
    Ok(out)
}

/// The next bytes of a WAV file (any size, from its first byte on), fed in file mode as the
/// apps read a file (rxapp::wav_chunk): decode.py reads a recording 64 kB at a time, so it
/// is never whole in memory. The events.
#[pyfunction]
fn rx_wav_chunk(h: i64, bytes: &[u8]) -> PyResult<Vec<(String, String)>> {
    let mut out = vec![];
    phonon_jni::rxapp::wav_chunk(h, bytes, &mut || {
        out.extend(rx_events(h).map_err(|e| e.to_string())?);
        Ok(())
    }).map_err(PyValueError::new_err)?;
    Ok(out)
}

/// The end of the WAV file given to rx_wav_chunk (then flush); the events.
#[pyfunction]
fn rx_wav_end(h: i64) -> PyResult<Vec<(String, String)>> {
    let mut out = vec![];
    phonon_jni::rxapp::wav_end(h, &mut || {
        out.extend(rx_events(h).map_err(|e| e.to_string())?);
        Ok(())
    }).map_err(PyValueError::new_err)?;
    Ok(out)
}

#[pyfunction]
fn rx_flush(h: i64) -> PyResult<Vec<(String, String)>> {
    phonon_jni::rxapp::flush(h).map_err(PyValueError::new_err)?;
    rx_events(h)
}

#[pyfunction]
#[pyo3(signature = (h, name, args="[]"))]
fn rx_call(py: Python<'_>, h: i64, name: &str, args: &str) -> PyResult<Py<PyAny>> {
    let a = json_list(args)?;
    let o = phonon_jni::rxapp::call(h, name, &phonon_jni::app::Args(&a)).map_err(PyValueError::new_err)?;
    Ok(app_out(py, o))
}

/// audio_io.read_wav + resample in Rust: (samples, rate) and the samples at rate_out.
#[pyfunction]
fn wav_read_resample(data: &[u8], rate_out: u32) -> PyResult<(Vec<f64>, u32, Vec<f64>)> {
    let (x, r) = ic::wav::read(data).map_err(PyValueError::new_err)?;
    let y = ic::wav::resample(&x, r, rate_out);
    Ok((x, r, y))
}

/// audio_io.write_wav in Rust (bytes).
#[pyfunction]
fn wav_write<'py>(py: Python<'py>, samples: Vec<f64>, rate: u32, speaker: &str) -> Bound<'py, PyBytes> {
    PyBytes::new(py, &ic::wav::write(&samples, rate, speaker))
}

/// pipeline.segment_label / ProtocolParams.label / airtime_for_blocks in Rust.
#[pyfunction]
fn segment_label(header: &[u8]) -> PyResult<String> {
    let mut newer = vec![];
    let h = ic::header::decode(header, None, &mut newer).ok_or_else(|| PyValueError::new_err("bad header"))?;
    Ok(ic::tx::segment_label(&h))
}

#[pyfunction]
#[pyo3(signature = (modem, fec=None, rs_parity=32, depth=None, repair=None, lead_in_s=0.0, n_blocks=1))]
#[allow(clippy::too_many_arguments)]
fn params_label(modem: &str, fec: Option<&str>, rs_parity: u8, depth: Option<usize>, repair: Option<f64>,
                lead_in_s: f64, n_blocks: usize) -> PyResult<(String, f64, usize)> {
    let mut p = ic::tx::TxParams::new(modem, fec, rs_parity, depth, repair)
        .ok_or_else(|| PyValueError::new_err(format!("unknown modem {modem:?}")))?;
    p.lead_in_s = lead_in_s;
    Ok((p.label(), p.airtime_for_blocks(n_blocks, true), p.symbol_size()))
}

// --- the channel probe (probe.rs; ROADMAP 24) ---------------------------------------------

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
    m.add_function(wrap_pyfunction!(header_encode, m)?)?;
    m.add_function(wrap_pyfunction!(protocol_tables, m)?)?;
    m.add_function(wrap_pyfunction!(modem_facts, m)?)?;
    m.add_function(wrap_pyfunction!(ofdm_layout, m)?)?;
    m.add_function(wrap_pyfunction!(ofdm_demodulate_block, m)?)?;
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
    m.add_function(wrap_pyfunction!(wav_read_resample, m)?)?;
    m.add_function(wrap_pyfunction!(wav_write, m)?)?;
    m.add_function(wrap_pyfunction!(segment_label, m)?)?;
    m.add_function(wrap_pyfunction!(params_label, m)?)?;
    m.add_function(wrap_pyfunction!(file_peek, m)?)?;
    m.add_function(wrap_pyfunction!(file_encode, m)?)?;
    m.add_function(wrap_pyfunction!(crypto_seal, m)?)?;
    m.add_function(wrap_pyfunction!(crypto_open, m)?)?;
    m.add_function(wrap_pyfunction!(sign_blob, m)?)?;
    m.add_function(wrap_pyfunction!(verify_blob, m)?)?;
    m.add_function(wrap_pyfunction!(signer_texts, m)?)?;
    m.add_function(wrap_pyfunction!(rx_status_run, m)?)?;
    m.add_function(wrap_pyfunction!(need_db, m)?)?;
    m.add_function(wrap_pyfunction!(picture_plan, m)?)?;
    m.add_function(wrap_pyfunction!(compact_ogg, m)?)?;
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
    m.add_function(wrap_pyfunction!(jscc_transmit, m)?)?;
    m.add_function(wrap_pyfunction!(jscc_decoder_input, m)?)?;
    m.add_function(wrap_pyfunction!(analog_image_to_groups, m)?)?;
    m.add_function(wrap_pyfunction!(analog_picture, m)?)?;
    m.add_function(wrap_pyfunction!(analog_receive, m)?)?;
    m.add_function(wrap_pyfunction!(sstv_modes, m)?)?;
    m.add_function(wrap_pyfunction!(sstv_transmit, m)?)?;
    m.add_function(wrap_pyfunction!(sstv_receive, m)?)?;
    m.add_function(wrap_pyfunction!(sstv_live, m)?)?;
    m.add_function(wrap_pyfunction!(probe_make, m)?)?;
    m.add_function(wrap_pyfunction!(probe_info, m)?)?;
    m.add_function(wrap_pyfunction!(probe_analyze, m)?)?;
    Ok(())
}
