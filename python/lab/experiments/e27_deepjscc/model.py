"""E27: DeepJSCC encoder / decoder (after Bourtsoulatze, Kurka, Gunduz 2019), fully
convolutional, so one model takes any picture size (a multiple of 16).

  encoder  picture (3, H, W) -> 4 stride-2 stages -> C channels at (H/16, W/16) -> C/2
           complex values per 16x16 patch -> mean power 1 -> a fixed permutation that
           spreads neighbouring patches over the OFDM grid (time and frequency: a fade or
           a dead carrier hits scattered pieces, not a whole region).
           It does not know the SNR (no return channel).
  decoder  the received values (re, im) + their reliability (|H|^2 / noise per value, in
           dB / 10, from the receiver's pilots) back on the latent grid -> 4 upsampling
           stages -> picture. It learns to trust each value by its reliability, the
           analog counterpart of our soft-bit weights (E7).

Bandwidth: C/2 complex values per 768 picture values (16 x 16 x 3): ratio C / 1536.
"""
from __future__ import annotations

import numpy as np
import torch
import torch.nn as nn


class ResBlock(nn.Module):
    def __init__(self, c):
        super().__init__()
        self.f = nn.Sequential(nn.Conv2d(c, c, 3, padding=1), nn.PReLU(c),
                               nn.Conv2d(c, c, 3, padding=1))
        self.act = nn.PReLU(c)

    def forward(self, x):
        return self.act(x + self.f(x))


def down(ci, co):
    return nn.Sequential(nn.Conv2d(ci, co, 5, stride=2, padding=2), nn.PReLU(co), ResBlock(co))


def up(ci, co):
    # 3x3 conv to 4 x co channels + pixel shuffle: no checkerboard of transposed convs
    return nn.Sequential(nn.Conv2d(ci, 4 * co, 3, padding=1), nn.PixelShuffle(2),
                         nn.PReLU(co), ResBlock(co))


class Encoder(nn.Module):
    def __init__(self, c: int, width: int = 160):
        super().__init__()
        self.net = nn.Sequential(down(3, width // 2), down(width // 2, width), down(width, width),
                                 down(width, width), ResBlock(width), nn.Conv2d(width, c, 3, padding=1))

    def forward(self, img):
        return self.net(img * 2 - 1)


class Decoder(nn.Module):
    def __init__(self, c: int, width: int = 160):
        super().__init__()
        self.net = nn.Sequential(nn.Conv2d(c + c // 2, width, 3, padding=1), nn.PReLU(width),
                                 ResBlock(width), ResBlock(width),
                                 up(width, width), up(width, width), up(width, width // 2),
                                 up(width // 2, width // 2), nn.Conv2d(width // 2, 3, 3, padding=1))

    def forward(self, lat):
        return torch.sigmoid(self.net(lat))


class WindowBlock(nn.Module):
    """A Swin-style transformer block on a feature map: self-attention inside 8 x 8 windows
    (each place sees its whole window, not only its 3 x 3 neighbours), every second block
    with the windows shifted by half (so neighbouring windows talk), then an MLP. Position:
    a depthwise 3 x 3 convolution before it (a 'conditional position encoding', simpler
    than Swin's relative position table). Padded places are masked out of the attention."""

    def __init__(self, c: int, heads: int = 8, win: int = 8, shift: bool = False):
        super().__init__()
        self.win, self.shift = win, shift
        self.pos = nn.Conv2d(c, c, 3, padding=1, groups=c)
        self.n1, self.n2 = nn.LayerNorm(c), nn.LayerNorm(c)
        self.att = nn.MultiheadAttention(c, heads, batch_first=True)
        self.mlp = nn.Sequential(nn.Linear(c, 4 * c), nn.GELU(), nn.Linear(4 * c, c))

    def forward(self, x):
        x = x + self.pos(x)
        B, C, H, W = x.shape
        w = self.win
        s = w // 2 if self.shift else 0
        # pad so the (shifted) windows tile the map; padded places are masked
        pt, pl = s, s
        # (w - n % w) % w = (-n) % w without a negative operand (runtimes differ on the sign
        # of a remainder of a negative number; tract and ONNX Mod disagree there)
        pb, pr = (w - (H + s) % w) % w, (w - (W + s) % w) % w
        xp = nn.functional.pad(x, (pl, pr, pt, pb))
        valid = nn.functional.pad(torch.ones(1, 1, H, W, device=x.device), (pl, pr, pt, pb))
        Hp, Wp = xp.shape[2], xp.shape[3]
        nh, nw = Hp // w, Wp // w

        def windows(t):                      # (B, C, Hp, Wp) -> (B * nh * nw, w * w, C)
            return (t.reshape(t.shape[0], t.shape[1], nh, w, nw, w).permute(0, 2, 4, 3, 5, 1)
                    .reshape(-1, w * w, t.shape[1]))

        tok = windows(xp)
        pad_mask = (windows(valid) == 0)[..., 0].repeat(B, 1)          # True = ignore
        # all-pad windows: none masked (no NaN); the same as pad_mask[pad_mask.all(1)] = False,
        # written without indexing so that it exports to ONNX without NonZero / ScatterND
        pad_mask = pad_mask & ~pad_mask.all(dim=1, keepdim=True)
        h = self.n1(tok)
        tok = tok + self.att(h, h, h, key_padding_mask=pad_mask, need_weights=False)[0]
        tok = tok + self.mlp(self.n2(tok))
        out = (tok.reshape(B, nh, nw, w, w, C).permute(0, 5, 1, 3, 2, 4).reshape(B, C, Hp, Wp))
        return out[:, :, pt:pt + H, pl:pl + W]


def stage(c: int, n: int) -> nn.Sequential:
    return nn.Sequential(*[WindowBlock(c, shift=i % 2 == 1) for i in range(n)])


class HybridEncoder(nn.Module):
    """Convolutions at 1/2 and 1/4 (edges, fine detail), windowed attention at 1/8 and 1/16."""

    def __init__(self, c: int, width: int = 128, deep: int = 256, blocks: int = 4):
        super().__init__()
        self.net = nn.Sequential(down(3, width // 2), down(width // 2, width), down(width, deep),
                                 stage(deep, blocks), down(deep, deep), stage(deep, blocks),
                                 nn.Conv2d(deep, c, 3, padding=1))

    def forward(self, img):
        return self.net(img * 2 - 1)


class HybridDecoder(nn.Module):
    def __init__(self, c: int, width: int = 128, deep: int = 256, blocks: int = 4):
        super().__init__()
        self.net = nn.Sequential(nn.Conv2d(c + c // 2, deep, 3, padding=1), nn.PReLU(deep),
                                 stage(deep, blocks), up(deep, deep), stage(deep, blocks),
                                 up(deep, width), up(width, width // 2), up(width // 2, width // 2),
                                 nn.Conv2d(width // 2, 3, 3, padding=1))

    def forward(self, lat):
        return torch.sigmoid(self.net(lat))


def permutation(n: int, device) -> torch.Tensor:
    """The fixed spreading order of n values (part of the 'format': the same seed on both
    sides)."""
    g = torch.Generator().manual_seed(0xE27 + n)
    return torch.randperm(n, generator=g).to(device)


class DeepJSCC(nn.Module):
    def __init__(self, c: int = 16, width: int = 160, arch: str = "conv", blocks: int = 4):
        super().__init__()
        assert c % 2 == 0
        self.c = c
        if arch == "hybrid":                  # E27 v2 (ROADMAP 23): attention at 1/8 and 1/16
            self.enc, self.dec = HybridEncoder(c, width, 2 * width, blocks), HybridDecoder(c, width, 2 * width, blocks)
        else:                                 # air_c16: convolutions only
            self.enc, self.dec = Encoder(c, width), Decoder(c, width)

    def encode(self, img):
        """(B, 3, H, W) in 0..1 -> (B, n) complex, mean power 1, in sending order."""
        lat = self.enc(img).float()               # the channel works in float32
        B, C, h, w = lat.shape
        z = torch.complex(lat[:, : C // 2], lat[:, C // 2:]).reshape(B, -1)
        z = z / torch.sqrt((z.abs() ** 2).mean(dim=1, keepdim=True) + 1e-9)
        return z[:, permutation(z.shape[1], z.device)], (h, w)

    def decode(self, z, rel, shape):
        """Received values + reliability (linear) in sending order -> picture."""
        h, w = shape
        B, n = z.shape
        inv = torch.argsort(permutation(n, z.device))
        z, rel = z[:, inv], rel[:, inv]
        c2 = self.c // 2
        re = z.real.reshape(B, c2, h, w)
        im = z.imag.reshape(B, c2, h, w)
        r = (10 * torch.log10(rel.clamp(min=1e-3)) / 10).reshape(B, c2, h, w)
        # a value the receiver says is pure noise must not be amplified: limit what it
        # can do by clipping the equalized values (a dead carrier's z can be huge)
        lim = 4.0
        return self.dec(torch.cat([re.clamp(-lim, lim), im.clamp(-lim, lim), r], dim=1))

    def ratio(self) -> float:
        return self.c / 1536


def load_model(path, device: str = "cpu") -> DeepJSCC:
    """A model saved by train.py (out/e27/NAME/model.pt: its arguments + weights), ready
    for inference (eval mode)."""
    ck = torch.load(path, map_location=device)
    a = ck["args"]
    m = DeepJSCC(a["c"], a["width"], a.get("arch", "conv"), a.get("blocks", 4)).to(device)
    m.load_state_dict(ck["model"])
    return m.eval()
