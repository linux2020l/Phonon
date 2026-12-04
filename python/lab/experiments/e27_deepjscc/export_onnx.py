"""E27 -> the apps: export a trained DeepJSCC model's encoder and decoder networks to ONNX
(fp16 weights, float32 in and out), for the core (tract, phonon-jni/src/nets.rs).

Only the NETWORKS are exported; what is around them is the protocol and lives in the
core (phonon-core/src/jscc.rs): the encoder's latent (C, H/16, W/16) -> C/2
complex values per place, mean power 1, our own spreading permutation; the decoder's
input = the values back in place, clipped at +-4, and log10 of their reliability.

    encoder: img (1, 3, H, W) in 0..1, H and W multiples of 16 -> lat (1, C, H/16, W/16)
    decoder: lat (1, C + C/2, H/16, W/16) -> img (1, 3, H, W) in 0..1

    $ml = "$env:USERPROFILE\\.venvs\\imgsound-ml\\Scripts\\python.exe"
    & $ml lab/experiments/e27_deepjscc/export_onnx.py air_c16 ../android/models/jscc_c16
    & $ml lab/experiments/e27_deepjscc/export_onnx.py air_h16 ../android/models/jscc_h16
Writes NAME_enc.onnx and NAME_dec.onnx and checks them against PyTorch (onnxruntime).
"""
from __future__ import annotations

import sys
from pathlib import Path

import numpy as np
import onnx
import torch
from onnx import helper, numpy_helper

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from model import load_model         # noqa: E402
from phonon import ROOT              # noqa: E402



def to_fp16_weights(path: Path) -> None:
    """Store the float32 weights as float16 (half the size) with a Cast back to float32
    after each: the arithmetic stays float32 (tract and every runtime run it alike)."""
    m = onnx.load(str(path), load_external_data=True)
    g = m.graph
    new_inits, casts = [], []
    for init in g.initializer:
        a = numpy_helper.to_array(init)
        if a.dtype == np.float32 and a.size > 16:
            h = numpy_helper.from_array(a.astype(np.float16), init.name + "_f16")
            new_inits.append(h)
            casts.append(helper.make_node("Cast", [h.name], [init.name], to=onnx.TensorProto.FLOAT,
                                          name=init.name + "_cast"))
        else:
            new_inits.append(init)
    del g.initializer[:]
    g.initializer.extend(new_inits)
    # no shape hints with the exporter's symbolic expressions ("16*hh", "s85"): tract derives
    # every shape from the input's (it fails on those it cannot unify); plain names for H, W
    del g.value_info[:]
    for o in g.output:
        o.type.tensor_type.ClearField("shape")
    for i in g.input:
        dims = i.type.tensor_type.shape.dim
        dims[2].dim_param, dims[3].dim_param = "h", "w"
    nodes = list(g.node)
    del g.node[:]
    g.node.extend(casts + nodes)
    # the exporter writes Python stack traces into each node (doc_string, metadata_props):
    # they hold this PC's source paths (the user name) and do nothing at run time
    m.doc_string = g.doc_string = ""
    for n in g.node:
        n.doc_string = ""
        del n.metadata_props[:]
    onnx.save(m, str(path))           # one file, no external data


def export(name: str, out: Path) -> None:
    model = load_model(ROOT / "out" / "e27" / name / "model.pt")
    c = model.c
    out.parent.mkdir(parents=True, exist_ok=True)
    H, W = 192, 256
    img = torch.rand(1, 3, H, W)
    lat = torch.randn(1, c + c // 2, H // 16, W // 16)
    hh, ww = torch.export.Dim("hh", min=1, max=512), torch.export.Dim("ww", min=1, max=512)
    for part, net, x in (("enc", model.enc, img),
                         ("dec", model.dec, lat)):
        p = out.with_name(f"{out.name}_{part}.onnx")
        prog = torch.onnx.export(net, (x,), dynamo=True, input_names=["img" if part == "enc" else "lat"],
                                 output_names=["lat" if part == "enc" else "img"],
                                 dynamic_shapes=({2: 16 * hh, 3: 16 * ww} if part == "enc" else {2: hh, 3: ww},),
                                 optimize=True, opset_version=18)
        prog.save(str(p))
        to_fp16_weights(p)
        print(p.name, f"{p.stat().st_size / 1e6:.1f} MB")
    check(model, out)


def check(model, out: Path) -> None:
    import onnxruntime as ort
    rng = np.random.default_rng(1)
    for H, W in ((192, 256), (480, 640)):
        img = rng.random((1, 3, H, W), dtype=np.float32)
        lat = rng.normal(size=(1, model.c + model.c // 2, H // 16, W // 16)).astype(np.float32)
        with torch.no_grad():
            ref_e = model.enc(torch.from_numpy(img)).numpy()
            ref_d = model.dec(torch.from_numpy(lat)).numpy()
        e = ort.InferenceSession(str(out.with_name(out.name + "_enc.onnx"))).run(None, {"img": img})[0]
        d = ort.InferenceSession(str(out.with_name(out.name + "_dec.onnx"))).run(None, {"lat": lat})[0]
        # fp16 weights: small differences; the decoder's picture within ~1/255
        print(f"{W}x{H}: encoder max |diff| {np.abs(e - ref_e).max():.4f} (latent std {ref_e.std():.3f}), "
              f"decoder max |diff| {np.abs(d - ref_d).max() * 255:.2f} / 255")


if __name__ == "__main__":
    export(sys.argv[1], Path(sys.argv[2]))
