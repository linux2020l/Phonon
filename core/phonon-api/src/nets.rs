//! The neural modems' networks (DeepJSCC, DESIGN E27): ONNX files exported by
//! python/lab/experiments/e27_deepjscc/export_onnx.py, run on the CPU with tract (MIT /
//! Apache-2.0, pure Rust: the same code on Android and the PC).
//!
//!   encoder: img (1, 3, H, W) in 0..1 -> lat (1, C, H/16, W/16)
//!   decoder: lat (1, C + C/2, H/16, W/16) -> img (1, 3, H, W) in 0..1
//!
//! The shells hand the model files over once ([`load`]); a network is parsed once and
//! made runnable per picture size (an optimized plan per size; only the last one is kept:
//! each holds hundreds of MB once run, stability plan C2a).
//!
//! The process's networks, not a station's (lib.rs): the core reaches the decoder through
//! its process-wide hook (phonon_core::jscc::set_decoder), which [`load`] sets.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tract_onnx::prelude::*;

type Plan = Arc<TypedRunnableModel>;

struct Net {
    model: InferenceModel,
    plans: Vec<((usize, usize), Plan)>, // by input (h, w), newest last
}

static NETS: Mutex<Option<HashMap<String, Net>>> = Mutex::new(None);

/// One network run at a time (stability plan E4c): a 480p decoder alone peaks at ~500 MB
/// on a PC; the transmitter's preview and the receiver's decoder used to run at once (1 GB
/// on a phone). The other waits (each runs on a thread of its own: no UI waits).
static ONE_RUN: Mutex<()> = Mutex::new(());

/// Load (or replace) a network from ONNX bytes under a name ("c16_enc", "h16_dec", ...).
/// The core's decoder hook is set to [`decode`] (it finds no decoder until one is loaded).
pub fn load(name: &str, onnx: &[u8]) -> crate::Result<()> {
    let model = tract_onnx::onnx().model_for_read(&mut std::io::Cursor::new(onnx))
        .map_err(|e| crate::invalid(format!("{name}: {e}")))?;
    NETS.lock().unwrap().get_or_insert_with(HashMap::new).insert(name.to_string(), Net { model, plans: vec![] });
    phonon_core::jscc::set_decoder(Some(decode));
    Ok(())
}

pub fn loaded(name: &str) -> bool {
    NETS.lock().unwrap().as_ref().is_some_and(|m| m.contains_key(name))
}

fn plan(name: &str, shape: [usize; 4]) -> Result<Plan, String> {
    let mut g = NETS.lock().unwrap();
    let net = g.as_mut().and_then(|m| m.get_mut(name)).ok_or_else(|| format!("network {name} not loaded"))?;
    let key = (shape[2], shape[3]);
    if let Some((_, p)) = net.plans.iter().find(|(k, _)| *k == key) {
        return Ok(p.clone());
    }
    let p = net.model.clone()
        .with_input_fact(0, f32::fact(shape).into()).map_err(|e| e.to_string())?
        .into_optimized().map_err(|e| format!("{name}: {e}"))?
        .into_runnable().map_err(|e| e.to_string())?;
    net.plans.push((key, p.clone()));
    if net.plans.len() > 1 {
        net.plans.remove(0);
    }
    Ok(p)
}

/// Run a network on one input tensor (NCHW, f32): the output's (shape, values).
pub fn run(name: &str, shape: [usize; 4], input: Vec<f32>) -> Result<(Vec<usize>, Vec<f32>), String> {
    let p = plan(name, shape)?;
    let t = tract_ndarray::Array4::from_shape_vec(shape, input).map_err(|e| e.to_string())?;
    let _one = ONE_RUN.lock().unwrap_or_else(|e| e.into_inner());
    let out = p.run(tvec!(Tensor::from(t).into())).map_err(|e| format!("{name}: {e}"))?;
    let o = out[0].to_plain_array_view::<f32>().map_err(|e| e.to_string())?;
    Ok((o.shape().to_vec(), o.iter().copied().collect()))
}

/// The network family of a neural modem: "air-jscc-h16-ml" -> "h16".
pub fn net_of(modem: &str) -> String {
    phonon_core::modems::of(modem).map_or(modem, |m| m.modulation).to_string()
}

/// The core's decoder hook (jscc::set_decoder): None while the decoder is not loaded.
pub fn decode(modem: &str, input: &[f32], h: usize, w: usize) -> Option<Vec<f32>> {
    let name = format!("{}_dec", net_of(modem));
    if !loaded(&name) {
        return None;
    }
    let c = ic_channels(modem);
    run(&name, [1, c + c / 2, h, w], input.to_vec()).ok().map(|(_, v)| v)
}

fn ic_channels(modem: &str) -> usize {
    phonon_core::jscc::channels(modem).unwrap_or(16)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f32s(p: &std::path::Path) -> Vec<f32> {
        std::fs::read(p).unwrap().chunks(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
    }

    /// tract == onnxruntime on the exported models (PHONON_JREF = a folder of reference
    /// tensors written with onnxruntime; skipped without it).
    #[test]
    fn tract_matches_onnxruntime() {
        let Ok(dir) = std::env::var("PHONON_JREF") else { return };
        let d = std::path::Path::new(&dir);
        let models = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/models");
        for name in ["c16", "h16"] {
            for part in ["enc", "dec"] {
                load(&format!("{name}_{part}"), &std::fs::read(models.join(format!("jscc_{name}_{part}.onnx"))).unwrap()).unwrap();
            }
            let t0 = std::time::Instant::now();
            let (s, e) = run(&format!("{name}_enc"), [1, 3, 192, 256], f32s(&d.join("img.f32"))).unwrap();
            let want = f32s(&d.join(format!("enc_{name}.f32")));
            let scale = want.iter().fold(0f32, |m, v| m.max(v.abs()));
            let de = e.iter().zip(&want).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
            let t1 = t0.elapsed();
            let (s2, o) = run(&format!("{name}_dec"), [1, 24, 12, 16], f32s(&d.join(format!("lat_{name}.f32")))).unwrap();
            let want = f32s(&d.join(format!("dec_{name}.f32")));
            let dd = o.iter().zip(&want).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
            println!("{name}: enc {s:?} max diff {de:.4} of {scale:.0} ({t1:?}), dec {s2:?} max diff {:.3}/255 ({:?})",
                     dd * 255.0, t0.elapsed() - t1);
            assert!(de < 1e-3 * scale && dd * 255.0 < 1.0, "enc diff {de} of {scale}");
        }
    }
}
