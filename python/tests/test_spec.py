"""An INDEPENDENT implementation of the normative parts, written from the text of
docs/PROTOCOL.md (not from the code), compared with the Rust core (the reference
implementation, DECISIONS H1), reached through its Python module `phonon_core`.

This is what RULES.md 6 asks for: a test vector checked by a second implementation.
If one of these fails after a change, either the change broke the format or PROTOCOL.md
no longer describes it: fix one of them, never this file to match the code blindly.
(the review of 2026-11-26, docs/history/review-2026-11-26.md: the first run found PROTOCOL 7.2's construction order ambiguous and
the phase origin of the preamble undocumented.)

Nothing below uses the core for the computation itself, only for the result to compare
with, and nothing imports the Python library `phonon` (DECISIONS I4: the core is checked
here without a second full implementation to keep in step). The core module must be
built (maturin, COMMANDS 1): without it this file fails, it is never skipped."""
import math
import random
import struct
import zlib

import numpy as np
import pytest

import phonon_core as core

M32 = 0xFFFFFFFF
TABLES = core.protocol_tables()                  # the on-air tables the core uses


def fmix32(h):                                   # PROTOCOL 1
    h &= M32
    h ^= h >> 16
    h = (h * 0x85EBCA6B) & M32
    h ^= h >> 13
    h = (h * 0xC2B2AE35) & M32
    h ^= h >> 16
    return h


def crc16(data):                                 # PROTOCOL 1: CRC-16/CCITT-FALSE
    crc = 0xFFFF
    for byte in data:
        crc ^= byte << 8
        for _ in range(8):
            crc = ((crc << 1) ^ 0x1021) & 0xFFFF if crc & 0x8000 else (crc << 1) & 0xFFFF
    return crc


_EXP, _LOG = [0] * 512, [0] * 256
_x = 1
for _i in range(255):                            # GF(2^8), primitive polynomial 0x11D
    _EXP[_i], _LOG[_x] = _x, _i
    _x <<= 1
    if _x & 0x100:
        _x ^= 0x11D
for _i in range(255, 512):
    _EXP[_i] = _EXP[_i - 255]


def _gmul(a, b):
    return 0 if a == 0 or b == 0 else _EXP[_LOG[a] + _LOG[b]]


def rs_parity(msg, nsym):
    """Systematic RS, generator prod (x - alpha^i), i = 0..nsym-1 (alpha 2, fcr 0)."""
    g = [1]                                      # highest degree first
    for i in range(nsym):
        g = [a ^ _gmul(b, _EXP[i]) for a, b in zip(g + [0], [0] + g)]
    rem = list(msg) + [0] * nsym
    for i in range(len(msg)):
        if rem[i]:
            c = rem[i]
            for j in range(1, len(g)):
                rem[i + j] ^= _gmul(g[j], c)
    return bytes(rem[len(msg):])


def test_crc16_check_value():
    assert crc16(b"123456789") == 0x29B1


# --- 7.2 LDPC -------------------------------------------------------------------------

def build_h(k, n=2040):
    m = n - k
    deg = [0] * m
    cvars = [set() for _ in range(m)]
    vchecks = []
    for v in range(n):
        chosen = []
        for e in range(3):
            near = set()
            for c in chosen:
                for u in cvars[c]:
                    near.update(vchecks[u])
            cand = [c for c in range(m) if c not in chosen]
            cand = [c for c in cand if c not in near] or cand        # step 2
            low = min(deg[c] for c in cand)                          # step 3
            cand = [c for c in cand if deg[c] == low]
            best = min(cand, key=lambda c: fmix32((v << 16) | (c << 2) | e))  # step 4
            chosen.append(best)
            deg[best] += 1
        for c in chosen:
            cvars[c].add(v)
        vchecks.append(chosen)
    return {(c, v) for v in range(n) for c in vchecks[v]}


def test_tables_from_spec():
    """The tables of PROTOCOL 5.1 and 7.2 the tests below take their names from."""
    assert TABLES["header_version"] == 2
    # 0: packet RS, retired; 1-3 the regular codes (received only); 4-6 5G NR (DECISIONS D1)
    assert TABLES["fec_ids"] == [None, "ldpc-reg", "ldpc23-reg", "ldpc12-reg", "ldpc", "ldpc23", "ldpc12"]
    assert TABLES["ldpc_n"] == 2040
    assert TABLES["ldpc_codes"] == {"ldpc-reg": 1784, "ldpc23-reg": 1360, "ldpc12-reg": 1016,
                                    "ldpc": 1784, "ldpc23": 1360, "ldpc12": 1016}


@pytest.mark.parametrize("name", [n for n in TABLES["ldpc_codes"] if n.endswith("-reg")])
def test_ldpc_from_spec(name):
    k = TABLES["ldpc_codes"][name]
    n = TABLES["ldpc_n"]
    edges = build_h(k)
    chk, var = core.ldpc_edges(name)
    assert edges == set(zip(chk, var))
    # Encoder: pivot = a column not in the span of the columns before it.
    cols = [0] * n
    for c, v in edges:
        cols[v] |= 1 << c
    basis, pivots = {}, []
    for c in range(n):
        v, combo = cols[c], 0
        while v and (v.bit_length() - 1) in basis:
            bv, bc = basis[v.bit_length() - 1]
            v ^= bv
            combo ^= bc
        if v:
            basis[v.bit_length() - 1] = (v, combo ^ (1 << c))
            pivots.append(c)
    assert len(pivots) == n - k                  # full rank
    piv = set(pivots)
    info = [c for c in range(n) if c not in piv]
    rng = random.Random(1)
    for _ in range(5):
        msg = bytes(rng.randrange(256) for _ in range(k // 8))
        x = [0] * n
        for i, pos in enumerate(info):
            x[pos] = (msg[i // 8] >> (7 - i % 8)) & 1
        s = 0
        for c in range(n):
            if x[c]:
                s ^= cols[c]
        combo = 0
        while s:
            bv, bc = basis[s.bit_length() - 1]
            s ^= bv
            combo ^= bc
        for c in pivots:
            x[c] = (combo >> c) & 1
        mine = bytes(sum(x[8 * i + j] << (7 - j) for j in range(8)) for i in range(n // 8))
        assert mine == core.ldpc_encode(msg, name)


# PROTOCOL 7.2: the 5G NR codes' lifting size Z and information column blocks kb
NR = {"ldpc": (88, 22), "ldpc23": (144, 10), "ldpc12": (104, 10)}


@pytest.mark.parametrize("name", list(NR))
def test_ldpc_nr_layout_from_spec(name):
    """The 5G NR bit layout and rate matching of PROTOCOL 7.2, rebuilt here from the
    core's H (its circulant table is checked against two 38.212 sources by fec-lab):
    message in columns 0..K-1, fillers 0, parity solving H x = 0 (elimination over the
    parity columns), 2040 bits sent from column 2Z on with the fillers skipped."""
    k = TABLES["ldpc_codes"][name]
    z, kb = NR[name]
    chk, var = core.ldpc_edges(name)
    n = max(var) + 1
    m = max(chk) + 1
    assert n % z == 0 and m == n - kb * z
    rows = [0] * m
    for c, v in zip(chk, var):
        rows[c] |= 1 << v
    # Gauss-Jordan on the parity columns kb*z .. n-1: each becomes a pivot
    piv_of_row = []
    r = 0
    for col in range(kb * z, n):
        p = next(i for i in range(r, m) if rows[i] >> col & 1)
        rows[r], rows[p] = rows[p], rows[r]
        for i in range(m):
            if i != r and rows[i] >> col & 1:
                rows[i] ^= rows[r]
        piv_of_row.append(col)
        r += 1
    assert r == m
    info_mask = (1 << (kb * z)) - 1
    sent_cols = [c for c in range(2 * z, n) if c < k or c >= kb * z][:2040]
    assert len(sent_cols) == 2040
    rng = random.Random(3)
    for _ in range(3):
        msg = bytes(rng.randrange(256) for _ in range(k // 8))
        x = 0
        for i in range(k):
            x |= ((msg[i // 8] >> (7 - i % 8)) & 1) << i
        for row, col in zip(rows, piv_of_row):
            if bin(row & info_mask & x).count("1") & 1:
                x |= 1 << col
        assert all(bin(rw & x).count("1") % 2 == 0 for rw in rows)
        bits = [x >> c & 1 for c in sent_cols]
        mine = bytes(sum(bits[8 * i + j] << (7 - j) for j in range(8)) for i in range(255))
        assert mine == core.ldpc_encode(msg, name)


@pytest.mark.parametrize("name", list(NR))
def test_ldpc_nr_redundancy_versions_from_spec(name):
    """The redundancy versions of PROTOCOL 7.2 rebuilt from the text on the core's whole
    base graph (BG1 46 x 68 blocks, BG2 42 x 52): the codeword solves every check (the
    columns past RV0's code are the extension parities), the circular buffer is every
    column from 2Z on, and rv sends 2040 bits from k0 on, fillers skipped, wrapping."""
    k = TABLES["ldpc_codes"][name]
    z, kb = NR[name]
    bg1 = kb == 22
    chk, var = core.ldpc_edges(name, full=True)
    n, m = max(var) + 1, max(chk) + 1
    assert (n, m) == ((68 if bg1 else 52) * z, (46 if bg1 else 42) * z)
    rows = [0] * m
    for c, v in zip(chk, var):
        rows[c] |= 1 << v
    # Gauss-Jordan on the parity columns kb*z .. n-1 (H's parity part is square, invertible)
    piv_of_row, r = [], 0
    for col in range(kb * z, n):
        p = next(i for i in range(r, m) if rows[i] >> col & 1)
        rows[r], rows[p] = rows[p], rows[r]
        for i in range(m):
            if i != r and rows[i] >> col & 1:
                rows[i] ^= rows[r]
        piv_of_row.append(col)
        r += 1
    assert r == m
    info_mask = (1 << (kb * z)) - 1
    ncb = n - 2 * z
    k0s = (0, 17, 33, 56) if bg1 else (0, 13, 25, 43)
    rng = random.Random(6)
    msg = bytes(rng.randrange(256) for _ in range(k // 8))
    x = 0
    for i in range(k):
        x |= ((msg[i // 8] >> (7 - i % 8)) & 1) << i
    for row, col in zip(rows, piv_of_row):
        if bin(row & info_mask & x).count("1") & 1:
            x |= 1 << col
    for rv in range(4):
        cols, j = [], 0
        while len(cols) < 2040:
            col = 2 * z + (k0s[rv] * z + j) % ncb
            if not (k <= col < kb * z):
                cols.append(col)
            j += 1
        bits = [x >> c & 1 for c in cols]
        mine = bytes(sum(bits[8 * i + b] << (7 - b) for b in range(8)) for i in range(255))
        assert mine == core.ldpc_encode(msg, name, rv), f"rv {rv}"


# --- 9 fountain, 8 packet, 5.1 header -----------------------------------------------------

def test_fountain_from_spec():
    rng = random.Random(2)
    for _ in range(200):
        # (objects of up to 2048 symbols: bytes; bigger ones: bits)
        image_id, k, esi = rng.randrange(65536), rng.choice([rng.randrange(1, 300), 2048, 2049, rng.randrange(1, 8193)]), rng.randrange(65536)
        if esi < k:
            mine = [int(i == esi) for i in range(k)]
        else:
            each, bits = (4, 8) if k <= 2048 else (32, 1)
            key = (image_id << 16) | esi
            mine = []
            for w in range(math.ceil(k / each)):
                word = fmix32((key + (w + 1) * 0x9E3779B9) & M32)
                mine += [word >> bits * j & (1 << bits) - 1 for j in range(min(each, k - each * w))]
            if not any(mine):
                mine[esi % k] = 1
        assert mine == list(core.fountain_coefficients(image_id, esi, k))


def test_fountain_product_from_spec():
    """Repair symbols made by the product of PROTOCOL 9's text are the core's."""
    def times(a, b):
        p = 0
        for i in range(8):
            p ^= (a << i) * (b >> i & 1)
        for i in range(14, 7, -1):
            p ^= (0x11D << i - 8) * (p >> i & 1)
        return p
    rng = random.Random(9)
    for k, n in [(1, 20), (7, 113), (40, 30), (2049, 2)]:
        message, image_id, esi = rng.randbytes(k * n), rng.randrange(65536), rng.randrange(k, 65536)
        symbol = bytearray(n)
        for j, c in enumerate(core.fountain_coefficients(image_id, esi, k)):
            for i in range(n):
                symbol[i] ^= times(c, message[j * n + i])
        assert bytes(symbol) == core.fountain_symbol(message, n, image_id, esi), f"K {k}"


def test_packet_from_spec():
    rng = random.Random(3)
    for _ in range(30):
        codec, iid, obj = rng.randrange(1, 3), rng.randrange(65536), rng.randrange(256)
        olen, esi = rng.randrange(1 << 24), rng.randrange(65536)
        data = bytes(rng.randrange(256) for _ in range(113))
        body = (bytes([5, codec]) + iid.to_bytes(2, "big") + bytes([obj])
                + olen.to_bytes(3, "big") + esi.to_bytes(2, "big") + data)
        # EXPERIMENT (packet.rs): on air only object, esi, data and that CRC; the rest is in the header
        assert (bytes([obj]) + esi.to_bytes(2, "big") + data + zlib.crc32(body).to_bytes(4, "big")
                == core.build_packet(codec, iid, obj, olen, esi, data))


def test_image_id_from_spec():
    """The number is the CRC of the objects joined (8), however they are cut; what arrives
    under it is given out only when it fits."""
    rng = random.Random(5)
    content = bytes(rng.randrange(256) for _ in range(3000))
    for cut in (3000, 1300):
        cut = math.ceil(3000 / math.ceil(3000 / cut))   # (evenly: the header says only how many objects)
        objects = [content[i:i + cut] for i in range(0, 3000, cut)]
        sig, _ = core.transmit_objects([*objects], (3, len(objects), 0, 1, 1), 2, "air-16qam")
        r, reason, _ = core.receive(sig)
        assert reason is None and not r["damaged"]
        assert r["image_id"] == zlib.crc32(content) & 0xFFFF
        assert b"".join(r["objects"][i] for i in range(len(objects))) == content


def polar_info(fields, link=None):
    """EXPERIMENT (polar.rs): 152 bits with their CRC-24 (0xB2B117, from ones; in a two-way link + 0x5A0000 + its session, by XOR), and how good each of the 256 places is."""
    crc = 0xFFFFFF
    for b in fields:
        top = (crc >> 23) ^ b
        crc = (crc << 1) & 0xFFFFFF ^ (0xB2B117 if top else 0)
    crc ^= 0 if link is None else 0x5A0000 | link
    info = fields + [(crc >> i) & 1 for i in range(23, -1, -1)]
    # Bhattacharyya's bound of place i: its bits from the top, 0 = the worse half, 1 = the better one
    bound = []
    for i in range(256):
        z = 0.5
        for k in range(7, -1, -1):
            z = z * z if i >> k & 1 else 2 * z - z * z
        bound.append(z)
    return info, bound


def polar_transform(u):
    """x = u G, G = [[1, 0], [1, 1]] to the 8th Kronecker power: x[j] = the sum of u[i] with j's bits all in i's."""
    return [sum(u[i] for i in range(256) if i & j == j) & 1 for j in range(256)]


def air_order():
    order, x = list(range(256)), 0x9E3779B9
    for i in range(255, 0, -1):
        x = (x ^ x << 13) & M32
        x ^= x >> 17
        x = (x ^ x << 5) & M32
        k = x % (i + 1)
        order[i], order[k] = order[k], order[i]
    return order


DEPTHS = [1, 2, 3, 4, 5, 6, 7, 8, 10, 12, 14, 16, 24, 32, 48, 64]
EXTREME_DEPTHS = [1, 2, 4, 8, 16, 24, 32, 40, 48, 64, 80, 96, 112, 129, 155, 192]
KINDS = [(0, 1), (1, 1), (2, 1), (3, 2), (4, 3), (4, 4), (5, 3), (5, 4), (0, 2)]     # (layout, codec)


def test_header_from_spec():
    """EXPERIMENT (header.rs): the fields bit by bit, the polar code, the order on air."""
    rng = random.Random(4)
    ids = TABLES["modem_ids"]
    number = {n: i for i, n in enumerate(ids) if n}         # below 64; narrow's other widths from 64 on
    widths = ["@0.9", "@1.5", "@2.7", "@3.6", "@4.2", "@5.1", "@6.0"]
    dense = ["bpsk", "qpsk", "16qam", "64qam", "256qam", "1024qam", "4096qam"]
    number |= {f"narrow-{d}{w}": 64 + 7 * i + j for i, w in enumerate(widths) for j, d in enumerate(dense)}
    names = list(number)
    order = air_order()
    assert sorted(order) == list(range(256))
    for _ in range(40):
        modem, kind = rng.choice(names), rng.randrange(len(KINDS))
        if "analog" in modem or "jscc" in modem:
            kind = 1                                # (an analog body is one picture)
        mode, codec = KINDS[kind]
        width, height = {0: (0, 0), 3: (rng.randrange(1, 256), 0)}.get(mode, (rng.randrange(1, 4097), rng.randrange(1, 4097)))
        cols, rows = rng.randrange(1, 16), rng.randrange(1, 16)
        if mode in (4, 5):                          # (objects | strips: these must fit the rows, 10.1)
            height, cols, rows = height + 480, 1, rng.randrange(1, 5)
        fec, depth = rng.choice(["ldpc", "ldpc23", "ldpc12"]), rng.randrange(16)
        rv = rng.randrange(4)
        n_blocks, at, image_id = rng.randrange(256), rng.randrange(65280), rng.randrange(65536)
        total = rng.choice([0, rng.randrange(at + n_blocks, 65536)])
        post, rnd = rng.random() < 0.5, rng.randrange(8)
        first, rest = (rng.randrange(1 << 13), rng.randrange(1 << 23)) if mode in (2, 5) else (0, rng.randrange(1 << 28))
        link = rng.choice([None, rng.randrange(65536)])
        depths = EXTREME_DEPTHS if modem.startswith("extreme-") else DEPTHS
        coded = core.header_encode(modem, fec, depths[depth], n_blocks, at, image_id, (mode, width, height, cols, rows),
                                   total, post, rnd, rv, codec, first, rest, link)
        fields = [(TABLES["header_version"], 3), (post, 1), (number[modem], 7), (["ldpc", "ldpc23", "ldpc12"].index(fec), 2), (rv, 2), (depth, 4),
                  (n_blocks, 8), (at, 16), (total, 16), (image_id, 16), (kind, 4), (max(width, 1) - 1, 13),
                  (max(height, 1) - 1, 13), (cols, 4), (rows, 4), (rnd, 3),
                  (first if mode in (2, 5) else rest >> 23, 13), (rest & 0x7FFFFF, 23)]
        assert sum(n for _, n in fields) == 152
        info, bound = polar_info([int(v) >> i & 1 for v, n in fields for i in range(n - 1, -1, -1)], link)
        u = [0] * 256
        for place, bit in zip(sorted(sorted(range(256), key=lambda i: bound[i])[:176]), info):
            u[place] = bit
        air = [0] * 256
        for j, bit in enumerate(polar_transform(u)):
            air[order[j]] = bit
        assert bytes(int("".join(map(str, air[i:i + 8])), 2) for i in range(0, 256, 8)) == coded


# --- 5.2 robust header (hopping) and 6.2 fsk4 -----------------------------------------------

@pytest.mark.parametrize("header", [True, False])
def test_fsk_from_spec(header):
    """The whole signal from the text: tone per symbol, continuous phase (inclusive running
    sum, as the preamble), 1 ms raised-cosine fades. Only the header hops."""
    sym, hop = (768, (0.0, 62.5, 125.0, 187.5)) if header else (192, (0.0,))
    data = bytes(random.Random(5).randrange(256) for _ in range(40))
    # a data block is scrambled as an OFDM one (6.3), the header is not
    sent = data if header else bytes(d ^ (fmix32(i + 0xA5A5) & 0xFF) for i, d in enumerate(data))
    bits = "".join(f"{b:08b}" for b in sent)                      # 2 bits per symbol, MSB first
    tones = [1000 + 250 * (0, 1, 3, 2)[int(bits[2 * k: 2 * k + 2], 2)] + hop[k % len(hop)]
             for k in range(len(bits) // 2)]
    mine = _fade(np.sin(2 * np.pi * np.cumsum(np.repeat(tones, sym)) / 48000), 48)
    ref = np.array(core.fsk_modulate(data, header))
    assert len(mine) == len(ref) and np.max(np.abs(mine - ref)) < 1e-9


# --- 6.3 OFDM ---------------------------------------------------------------------------------

PROF = {"narrow": (400, 2600, 1920, 384, None), "room": (800, 8000, 7680, 2160, (6925, 7075)),
        "air": (300, 20000, 7680, 2160, (6925, 7075)), "air80": (300, 20000, 3840, 960, (6925, 7075)), "ultra": (400, 3400, 1920, 768, None),
        "ultra-room": (400, 3400, 7680, 2160, None),
        "room-move": (800, 18000, 3840, 1440, (6925, 7075)), "room-firm": (800, 7000, 3840, 1440, (6925, 7075)),
        "ultra-move": (400, 3400, 1920, 768, None), "extreme": (300, 20000, 7680, 480, (6925, 7075))}
BPC = {"bpsk": 1, "qpsk": 2, "16qam": 4, "64qam": 6, "256qam": 8, "1024qam": 10, "4096qam": 12, "16384qam": 14}
SCALE = {"qpsk": 2, "16qam": 10, "64qam": 42, "256qam": 170, "1024qam": 682, "4096qam": 2730, "16384qam": 10922}


def _spacing(profile, mod):
    """EXPERIMENT (ofdm.rs, data_profile): which cells are pilots, (carrier + symbol) mod this = 0."""
    if profile in ("room-move", "room-firm", "ultra-move"):
        return 2
    if profile == "extreme":
        return 12 if mod == "16384qam" else 16
    return 6 if mod in {"narrow": ("64qam", "256qam", "1024qam", "4096qam"), "room": ("bpsk", "qpsk"),
                        "air": ("bpsk", "qpsk")}.get(profile, ()) else 4


def _carriers(lo, hi, fft, notch, ps):
    sp = 48000 / fft
    bins = [b for b in range(math.ceil(lo / sp), math.floor(hi / sp) + 1)
            if notch is None or not (notch[0] <= b * sp <= notch[1])]
    return bins[: len(bins) // ps * ps]


def _pam(bits):
    big = 1 << len(bits)
    v = int("".join(map(str, bits)), 2)
    i = next(i for i in range(big) if i ^ (i >> 1) == v)    # level i carries i ^ (i >> 1)
    return -(big - 1) + 2 * i


def ofdm_block(profile, mod, data, loading=None):
    """loading: [(Hz, modulation), ...] of an uneven modem (6.3): each from its frequency on."""
    lo, hi, fft, cp, notch = PROF[profile]
    ps = _spacing(profile, mod)
    if profile == "narrow" and ps == 6:
        hi = 2625                                    # (one carrier more, for a multiple of 6)
    car = _carriers(lo, hi, fft, notch, ps)
    n = len(car)
    mods = [[m for hz, m in loading or [(0, mod)] if b * 48000 / fft >= hz][-1] for b in car]
    # data bits of symbol s: every carrier that is not a pilot in s, by its class
    sym_bits = [sum(BPC[mods[j]] for j in range(n) if (j + s) % ps) for s in range(ps)]
    nsym, have = 0, 0
    while have < len(data) * 8:
        have += sym_bits[nsym % ps]
        nsym += 1
    padded = data + bytes(math.ceil(have / 8) - len(data))
    scr = bytes(b ^ (fmix32(i + 0xA5A5) & 0xFF) for i, b in enumerate(padded))
    bits = [(scr[i // 8] >> (7 - i % 8)) & 1 for i in range(have)]
    out, pos = [], 0
    for s in range(nsym):
        X = np.zeros(fft // 2 + 1, complex)
        for j, b in enumerate(car):
            if (j + s) % ps == 0:
                X[b] = 1 - 2 * (fmix32((s << 12) | j) & 1)
                continue
            md = mods[j]
            bpc = BPC[md]
            cell = bits[pos: pos + bpc]
            pos += bpc
            if md == "bpsk":
                X[b] = 1 - 2 * cell[0]
            elif md == "qpsk":                                   # bit 0 -> +1
                X[b] = complex(1 - 2 * cell[0], 1 - 2 * cell[1]) / math.sqrt(2)
            else:
                X[b] = complex(_pam(cell[: bpc // 2]), _pam(cell[bpc // 2:])) / math.sqrt(SCALE[md])
        if not loading and mod == "bpsk":
            # the carrier turn of a BPSK data modem (6.3): pilots and data alike
            for j, b in enumerate(car):
                X[b] *= np.exp(1j * math.pi * j * j / n)
        # x[n] = (2/N) Re sum X_k exp(+j 2 pi k n / N) (numpy irfft), nominal RMS 0.3
        body = np.fft.irfft(X, fft) * 0.3 * fft / math.sqrt(2 * n)
        out.append(body)
    return np.clip(_join(out, cp), -1, 1)


WOLA = 48   # 6.3 Joining: the cross-fade, samples


def _join(bodies, cp):
    """6.3 Joining: each symbol's periodic signal body[(u - cp) mod fft] over its span,
    times the rising / falling raised cosine, summed on the block's time axis."""
    fft, nsym, w, h = len(bodies[0]), len(bodies), WOLA, WOLA // 2
    sym = fft + cp
    y = np.zeros(nsym * sym)
    for s, body in enumerate(bodies):
        u0 = 0 if s == 0 else -h
        u1 = sym if s == nsym - 1 else sym + h
        u = np.arange(u0, u1)
        g = np.ones(len(u))
        k = np.arange(w)
        g[:w] = np.sin(math.pi * (k + 0.5) / (2 * w)) ** 2          # rises over the first w
        g[-w:] = 1 - np.sin(math.pi * (k + 0.5) / (2 * w)) ** 2     # falls over the last w
        y[s * sym + u] += g * body[(u - cp) % fft]
    return y


@pytest.mark.parametrize("profile,mod", [
    ("narrow", "bpsk"), ("narrow", "qpsk"), ("narrow", "16qam"), ("narrow", "64qam"), ("room", "bpsk"), ("room", "qpsk"),
    ("air", "bpsk"), ("air", "qpsk"), ("air", "16qam"), ("air", "64qam"), ("air", "1024qam"),
    ("air80", "1024qam"), ("air80", "4096qam"), ("ultra", "qpsk"), ("ultra", "256qam"),
    ("ultra-room", "bpsk"), ("ultra-room", "qpsk"), ("ultra-room", "64qam"),
    ("room-move", "qpsk"), ("room-firm", "qpsk"), ("ultra-move", "bpsk")])
def test_ofdm_block_from_spec(profile, mod):
    rng = random.Random(5)
    data = bytes(rng.randrange(256) for _ in range(255 * 3))
    ref = np.array(core.ofdm_modulate_block(f"{profile}-{mod}", data, papr_reduction=False))
    mine = ofdm_block(profile, mod, data)
    assert len(mine) == len(ref)
    assert np.max(np.abs(mine - ref)) < 1e-9


def test_interleaving_by_frequency_from_spec():
    """7.3 "By frequency": the stored block of 4 codewords, each in its own quarter of room-move-qpsk's band."""
    import hashlib
    import json
    from pathlib import Path
    stored = json.loads((Path(__file__).resolve().parents[2] / "core/phonon-core/tests/vectors.json").read_text())
    depth, row = 4, 1364
    m = bytes(range(256)) * 4                                        # the vectors' message (17)
    words = [core.ldpc_encode(m[r * 223:(r + 1) * 223], "ldpc") for r in range(depth)]
    plain = bytes(words[i % depth][i // depth] for i in range(255 * depth))
    assert hashlib.sha256(plain).hexdigest() == stored["interleaved_block"]["sha256"]
    parts = next((q for q in (4, 3, 2) if depth % q == 0), 1)
    order = sorted(range(255 * depth), key=lambda b: ((8 * b + 4) % row, b))
    size, per = 255 * depth // parts, depth // parts
    mine = bytearray(255 * depth)
    for q in range(parts):
        for k, b in enumerate(sorted(order[q * size: (q + 1) * size])):
            mine[b] = words[q * per + k % per][k // per]
    assert hashlib.sha256(bytes(mine)).hexdigest() == stored["interleaved_block_by_hz"]["sha256"]


UNEVEN = {
    "air-1024qam-lo64": ("air", "1024qam", [(0, "64qam"), (2700, "1024qam")]),
    "extreme-4096qam": ("extreme", "4096qam", [(0, "256qam"), (600, "1024qam"), (1000, "4096qam"), (14000, "1024qam")]),
    "extreme-16384qam": ("extreme", "16384qam", [(0, "256qam"), (600, "1024qam"), (1000, "4096qam"), (4000, "16384qam"),
                                                  (12000, "4096qam"), (16000, "1024qam")])}


@pytest.mark.parametrize("name", UNEVEN)
def test_uneven_ofdm_block_from_spec(name):
    """The uneven modems (6.3): the modulation by the carrier's frequency; three symbols of an extreme one."""
    assert TABLES["uneven"] == UNEVEN
    rng = random.Random(6)
    data = bytes(rng.randrange(256) for _ in range(255 * (3 if name.startswith("air-") else 45)))
    ref = np.array(core.ofdm_modulate_block(name, data, papr_reduction=False))
    mine = ofdm_block(*UNEVEN[name][:2], data, UNEVEN[name][2])
    assert len(mine) == len(ref) >= (1 if name.startswith("air-") else 3) * 8160
    assert np.max(np.abs(mine - ref)) < 1e-9


def test_explicit_dft_sign():
    """The inverse transform's sign: exp(+j ...) (a conjugated one flips every Q bit)."""
    X = np.zeros(961, complex)
    X[[20, 50]] = [1 + 2j, -0.5j]
    n = np.arange(1920)
    explicit = 2 / 1920 * np.real(np.exp(2j * np.pi * np.outer(n, np.arange(961)) / 1920) @ X)
    assert np.max(np.abs(explicit - np.fft.irfft(X, 1920))) < 1e-12


# --- 4 preamble ---------------------------------------------------------------------------------

def _fade(x, r):
    w = 0.5 - 0.5 * np.cos(np.pi * np.arange(r) / r)
    x[:r] *= w
    x[-r:] *= w[::-1]
    return x


@pytest.mark.parametrize("fast", [False, True])
def test_preamble_from_spec(fast):
    tones = np.repeat([(775, 1010, 1245, 1425, 1595, 1745, 1960)[c]
                       for c in (3, 1, 4, 0, 6, 5, 2)], 2400).astype(float)
    costas = _fade(np.sin(2 * np.pi * np.cumsum(tones) / 48000), 240)   # inclusive sum
    f0, f1 = (2000.0, 800.0) if fast else (800.0, 2000.0)
    t = np.arange(1440) / 48000
    blip = _fade(np.sin(2 * np.pi * (f0 * t + 0.5 * (f1 - f0) / 0.03 * t ** 2)), 96)
    mine = np.concatenate([costas, np.zeros(480), blip])
    ref = np.array(core.preamble(fast))
    assert len(mine) == len(ref) and np.max(np.abs(mine - ref)) < 1e-9


def test_start_mark_from_spec():
    """The extreme modems' start (4.1): 20 ms from 1 to 16 kHz, then at once the header, one symbol of air80-bpsk (5.2)."""
    t = np.arange(960) / 48000
    mine = _fade(np.sin(2 * np.pi * (1000 * t + 0.5 * 15000 / 0.02 * t ** 2)), 96)
    u = np.arange(960) / 480 - 1
    near = np.array([f(2 * np.pi * 7000 * t) * u ** p for p in range(3) for f in (np.cos, np.sin)]).T
    mine = mine - near @ np.linalg.lstsq(near, mine, rcond=None)[0]
    mine /= np.max(np.abs(mine))
    ref = np.array(core.start_mark())
    assert len(ref) == 960 and np.max(np.abs(mine - ref)) < 1e-9


# --- 10.3 black-and-white picture stream (codec 4) ------------------------------------------

# T.88 Table E.1: Qe, next state after the more / the less probable symbol, switch
_QE = [
    (0x5601, 1, 1, 1), (0x3401, 2, 6, 0), (0x1801, 3, 9, 0), (0x0AC1, 4, 12, 0), (0x0521, 5, 29, 0),
    (0x0221, 38, 33, 0), (0x5601, 7, 6, 1), (0x5401, 8, 14, 0), (0x4801, 9, 14, 0), (0x3801, 10, 14, 0),
    (0x3001, 11, 17, 0), (0x2401, 12, 18, 0), (0x1C01, 13, 20, 0), (0x1601, 29, 21, 0), (0x5601, 15, 14, 1),
    (0x5401, 16, 14, 0), (0x5101, 17, 15, 0), (0x4801, 18, 16, 0), (0x3801, 19, 17, 0), (0x3401, 20, 18, 0),
    (0x3001, 21, 19, 0), (0x2801, 22, 19, 0), (0x2401, 23, 20, 0), (0x2201, 24, 21, 0), (0x1C01, 25, 22, 0),
    (0x1801, 26, 23, 0), (0x1601, 27, 24, 0), (0x1401, 28, 25, 0), (0x1201, 29, 26, 0), (0x1101, 30, 27, 0),
    (0x0AC1, 31, 28, 0), (0x09C1, 32, 29, 0), (0x08A1, 33, 30, 0), (0x0521, 34, 31, 0), (0x0441, 35, 32, 0),
    (0x02A1, 36, 33, 0), (0x0221, 37, 34, 0), (0x0141, 38, 35, 0), (0x0111, 39, 36, 0), (0x0085, 40, 37, 0),
    (0x0049, 41, 38, 0), (0x0025, 42, 39, 0), (0x0015, 43, 40, 0), (0x0009, 44, 41, 0), (0x0005, 45, 42, 0),
    (0x0001, 45, 43, 0), (0x5601, 46, 46, 0)]


def _generic_region(rows):
    """T.88 6.2.5 (template 0) with the encoder of Annex E.2, written as arithmetic on one big
    integer: `low` is the whole code string so far, so a carry needs no special case."""
    w, states = len(rows[0]), {}
    low, shifts, a = 0, 0, 0x8000

    def px(x, y):
        return rows[y][x] if 0 <= x < w and y >= 0 else 0

    for y in range(len(rows)):
        for x in range(w):
            cx = tuple([px(x + d, y - 2) for d in range(-2, 3)] + [px(x + d, y - 1) for d in range(-3, 4)]
                       + [px(x + d, y) for d in range(-4, 0)])
            state, mps = states.get(cx, (0, 0))
            qe, nmps, nlps, switch = _QE[state]
            a -= qe
            if rows[y][x] == mps:
                if a & 0x8000:
                    low += qe
                    continue
                a, low = (qe, low) if a < qe else (a, low + qe)
                states[cx] = (nmps, mps)
            else:
                a, low = (a, low + qe) if a < qe else (qe, low)
                states[cx] = (nlps, mps ^ switch)
            while not a & 0x8000:
                a, low, shifts = a << 1, low << 1, shifts + 1
    # FLUSH (E.2.9): as many one bits as fit below the top of the interval
    top = low + a
    low |= 0xFFFF
    if low >= top:
        low -= 0x8000
    # The code string: the interval starts as [0, 0x8000), so its first bit has weight 2^14
    # before any shift. 8 bits per byte, but 7 after an FF (a zero bit in front, E.2.8). The
    # register holds a byte back for 12 shifts (CT = 12), 4 more than its 8 bits; FLUSH ends
    # the byte being filled and sends one more.
    bits, out, at, flushed = [(low >> k) & 1 for k in range(14 + shifts, -1, -1)], [], 0, 0
    while flushed < 2:
        n = 7 if out and out[-1] == 0xFF else 8
        out.append(int("".join(map(str, bits[at:at + n])), 2))
        at += n
        flushed += at + 4 > shifts
    return bytes(out if out[-1] == 0xFF else out + [0xFF]) + b"\xAC"


def test_bilevel_stream_from_spec():
    import hashlib
    import json
    from pathlib import Path
    stored = json.loads((Path(__file__).resolve().parents[2] / "core/phonon-core/tests/vectors.json").read_text())
    w, h, n = 61, 45, 2
    rows = [[int((((x ^ y) % 7 == 0)) != ((x // 8 + y // 8) % 3 == 0)) for x in range(w)] for y in range(h)]
    assert hashlib.sha256(bytes(sum(rows, []))).hexdigest() == stored["bilevel_pixels_61x45"]["sha256"]
    s = 8 * math.ceil(h / (8 * n))
    mine = b"".join(bytes([i, n]) + _generic_region(rows[i * s:(i + 1) * s]) for i in range(n))
    assert hashlib.sha256(mine).hexdigest() == stored["bilevel_stream_61x45_2"]["sha256"]


# --- 19 M-FSK -----------------------------------------------------------------------------------

def test_mfsk_from_spec():
    """PROTOCOL 19 from its text: the description and header C of the vectors' block (block
    14 of the vector header's transmission: last, round 2), the packet behind it with its
    CRC-32 over the whole message, the bit interleaver, Gray labels and Costas frame for
    each SF, and the fsk16 block's audio; compared with the core's stored vectors (the
    LDPC codeword itself is checked by test_ldpc_nr_*)."""
    import hashlib
    import json
    from pathlib import Path
    stored = json.loads((Path(__file__).resolve().parents[2] / "core/phonon-core/tests/vectors.json").read_text())
    sha = lambda b: hashlib.sha256(b).hexdigest()
    # the vector header: layout 2, 320 x 240 in 2 x 3 tiles, 30 blocks
    desc = bytes([2, (2 << 4) | 3]) + (320).to_bytes(2, "big") + (240).to_bytes(2, "big") + (30).to_bytes(2, "big")
    assert sha(desc) == stored["mfsk_description"]["sha256"]
    k = 14 % 4
    head = (14).to_bytes(2, "big") + bytes([0x80 | (2 << 4) | 0]) + desc[2 * k:2 * k + 2]
    data = (bytes(range(256)) * 4)[:108]
    body = (head + bytes([5, 1]) + (0xBEEF).to_bytes(2, "big") + bytes([2]) + (5000).to_bytes(3, "big")
            + (300).to_bytes(2, "big") + data)
    msg = body + zlib.crc32(body).to_bytes(4, "big")
    assert len(msg) == 127 and sha(msg) == stored["mfsk_message"]["sha256"]
    cw = core.ldpc_encode(msg, "ldpc12")
    bit = lambda b: (cw[b // 8] >> (7 - b % 8)) & 1
    perm, x = list(range(2040)), (0xE60 * 2654435761 + 2040) % 2 ** 32
    for i in range(2039, 0, -1):
        x ^= (x << 13) & M32
        x ^= x >> 17
        x ^= (x << 5) & M32
        perm[i], perm[x % (i + 1)] = perm[x % (i + 1)], perm[i]
    costas = ((3, 1, 4, 0, 6, 5, 2), (2, 5, 6, 0, 4, 1, 3), (6, 4, 0, 1, 3, 2, 5), (1, 4, 5, 0, 2, 6, 3))
    for name, sf in (("fsk16", 4), ("fsk64", 6), ("fsk256", 8)):
        m, n = 2 ** sf, -(-2040 // sf)
        tone_of = {s ^ (s >> 1): s for s in range(m)}
        air = [bit(perm[i]) if i < 2040 else 0 for i in range(n * sf)]
        data_syms = [tone_of[int("".join(map(str, air[j * sf:(j + 1) * sf])), 2)] for j in range(n)]
        frame = []
        for a in range(4):
            pat = costas[a]
            frame += [(2 * c + 1) * m // 14 for c in pat] + data_syms[n * a // 4:n * (a + 1) // 4]
        assert sha(b"".join(s.to_bytes(2, "big") for s in frame)) == stored[f"{name}_symbols"]["sha256"], name
        if sf == 4:
            ns = 24 * m
            t = np.arange(ns)
            x16 = np.concatenate([np.cos(2 * np.pi * (1500 + (s - m / 2) * 2000 / m) / 48000 * t) for s in frame])
            x16 = _fade(x16, 48)
            q = np.rint(x16 * 2 ** 24).astype("<i4").tobytes()
            assert len(x16) == stored["fsk16_block"]["len"]
            assert sha(q) == stored["fsk16_block"]["sha256"]


def test_room_mfsk_from_spec():
    """PROTOCOL 19.7 from its text: 19.3's vector message as a room block for room-fsk64 /
    -fsk256 / ultra-room-fsk16: the interleaver of 19.2 over 2040 bits, SF - 2 bits a data symbol as a Gray
    label, its tone in the group of its frame position (p mod 4, a contiguous quarter of the
    M tones), the room block's own arrays, and the room-fsk64 block's audio; compared with
    the core's stored vectors."""
    import hashlib
    import json
    from pathlib import Path
    stored = json.loads((Path(__file__).resolve().parents[2] / "core/phonon-core/tests/vectors.json").read_text())
    sha = lambda b: hashlib.sha256(b).hexdigest()
    desc = bytes([2, (2 << 4) | 3]) + (320).to_bytes(2, "big") + (240).to_bytes(2, "big") + (30).to_bytes(2, "big")
    k = 14 % 4
    head = (14).to_bytes(2, "big") + bytes([0x80 | (2 << 4) | 0]) + desc[2 * k:2 * k + 2]
    data = (bytes(range(256)) * 4)[:108]
    body = (head + bytes([5, 1]) + (0xBEEF).to_bytes(2, "big") + bytes([2]) + (5000).to_bytes(3, "big")
            + (300).to_bytes(2, "big") + data)
    msg = body + zlib.crc32(body).to_bytes(4, "big")
    assert sha(msg) == stored["mfsk_message"]["sha256"]
    cw = core.ldpc_encode(msg, "ldpc12")
    bit = lambda b: (cw[b // 8] >> (7 - b % 8)) & 1
    perm, x = list(range(2040)), (0xE60 * 2654435761 + 2040) % 2 ** 32
    for i in range(2039, 0, -1):
        x ^= (x << 13) & M32
        x ^= x >> 17
        x ^= (x << 5) & M32
        perm[i], perm[x % (i + 1)] = perm[x % (i + 1)], perm[i]
    costas = ((2, 6, 0, 3, 5, 4, 1), (3, 0, 1, 6, 2, 5, 4), (6, 4, 1, 5, 0, 3, 2), (5, 3, 4, 0, 2, 1, 6))
    for name, sf in (("room-fsk64", 6), ("room-fsk256", 8), ("ultra-room-fsk16", 4)):
        m, nb = 2 ** sf, sf - 2
        n = -(-2040 // nb)
        tone_of = {s ^ (s >> 1): s for s in range(2 ** nb)}
        air = [bit(perm[i]) if i < 2040 else 0 for i in range(n * nb)]
        labels = [tone_of[int("".join(map(str, air[j * nb:(j + 1) * nb])), 2)] for j in range(n)]
        frame, j = [], 0
        for a in range(4):
            frame += [(2 * c + 1) * m // 14 for c in costas[a]]
            for _ in range(n * (a + 1) // 4 - n * a // 4):
                p = len(frame)
                frame.append((p % 4) * (m // 4) + labels[j])
                j += 1
        assert len(frame) == n + 28
        assert sha(b"".join(s.to_bytes(2, "big") for s in frame)) == stored[f"{name}_symbols"]["sha256"], name
        if sf == 6:
            t = np.arange(24 * m)
            x64 = np.concatenate([np.cos(2 * np.pi * (1500 + (s - m / 2) * 2000 / m) / 48000 * t) for s in frame])
            x64 = _fade(x64, 48)
            q = np.rint(x64 * 2 ** 24).astype("<i4").tobytes()
            assert len(x64) == stored["room_fsk64_block"]["len"] == 538 * 1536
            assert sha(q) == stored["room_fsk64_block"]["sha256"]


def test_short_mfsk_from_spec():
    """PROTOCOL 19.5 from its text: KOI8-U (Python's own codec, RFC 2319), the compact text
    record in both charsets with the transmitter's choice (UTF-8 if it fits in 21 bytes,
    else KOI8-U), its CRC-16 over bytes 0..22, the short192 codeword's interleaver over
    576 bits, the short block's arrays and frame for each SF, and the fsk16 short block's
    audio; compared with the core's stored vectors."""
    import hashlib
    import json
    from pathlib import Path
    stored = json.loads((Path(__file__).resolve().parents[2] / "core/phonon-core/tests/vectors.json").read_text())
    sha = lambda b: hashlib.sha256(b).hexdigest()
    assert sha(bytes(range(0x80, 0x100)).decode("koi8_u").encode()) == stored["koi8u_upper"]["sha256"]

    def record(text):
        raw, charset = text.encode("utf-8"), 0
        if len(raw) > 21:
            raw, charset = text.encode("koi8_u"), 1
        assert len(raw) <= 21
        body = bytes([(0 << 6) | (charset << 5) | len(raw)]) + raw + bytes(21 - len(raw))
        return body + crc16(body).to_bytes(2, "big"), charset

    rec, cs = record("Привіт, 73!")
    assert cs == 0 and sha(rec) == stored["mfsk_record_utf8"]["sha256"]
    rec, cs = record("Їжак Ґава є: Phonon")
    assert cs == 1 and len(rec) == 24 and sha(rec) == stored["mfsk_record_koi8u"]["sha256"]
    cw = core.ldpc_encode(rec, "short192")
    assert len(cw) == 72
    bit = lambda b: (cw[b // 8] >> (7 - b % 8)) & 1
    perm, x = list(range(576)), (0xE60 * 2654435761 + 576) % 2 ** 32
    for i in range(575, 0, -1):
        x ^= (x << 13) & M32
        x ^= x >> 17
        x ^= (x << 5) & M32
        perm[i], perm[x % (i + 1)] = perm[x % (i + 1)], perm[i]
    costas = ((0, 6, 4, 5, 2, 1, 3), (6, 3, 1, 2, 4, 0, 5), (4, 6, 3, 2, 0, 5, 1), (1, 5, 0, 2, 3, 6, 4))
    for name, sf in (("fsk16", 4), ("fsk64", 6), ("fsk256", 8)):
        m, n = 2 ** sf, -(-576 // sf)
        tone_of = {s ^ (s >> 1): s for s in range(m)}
        air = [bit(perm[i]) if i < 576 else 0 for i in range(n * sf)]
        data_syms = [tone_of[int("".join(map(str, air[j * sf:(j + 1) * sf])), 2)] for j in range(n)]
        frame = []
        for a in range(4):
            frame += [(2 * c + 1) * m // 14 for c in costas[a]] + data_syms[n * a // 4:n * (a + 1) // 4]
        assert sha(b"".join(s.to_bytes(2, "big") for s in frame)) == stored[f"{name}_short_symbols"]["sha256"], name
        if sf == 4:
            t = np.arange(24 * m)
            x16 = np.concatenate([np.cos(2 * np.pi * (1500 + (s - m / 2) * 2000 / m) / 48000 * t) for s in frame])
            x16 = _fade(x16, 48)
            q = np.rint(x16 * 2 ** 24).astype("<i4").tobytes()
            assert len(x16) == stored["fsk16_short_block"]["len"] == 172 * 384
            assert sha(q) == stored["fsk16_short_block"]["sha256"]


# --- 20 The slow OFDM, 21 the two-way link -----------------------------------------------------

def _stored():
    import json
    from pathlib import Path
    return json.loads((Path(__file__).resolve().parents[2] / "core/phonon-core/tests/vectors.json").read_text())


def _sha(b):
    import hashlib
    return hashlib.sha256(b).hexdigest()


def _interleaver(n):
    """19.2's, over n bits."""
    p, x = list(range(n)), (0xE60 * 2654435761 + n) % 2 ** 32
    for i in range(n - 1, 0, -1):
        x ^= (x << 13) & M32
        x ^= x >> 17
        x ^= (x << 5) & M32
        k = x % (i + 1)
        p[i], p[k] = p[k], p[i]
    return p


def _long_message():
    """19.3's vector block: number 14, last, round 2, part 2 of its description."""
    desc = bytes([2, (2 << 4) | 3]) + (320).to_bytes(2, "big") + (240).to_bytes(2, "big") + (30).to_bytes(2, "big")
    body = ((14).to_bytes(2, "big") + bytes([0x80 | 2 << 4]) + desc[4:6] + bytes([5, 1]) + (0xBEEF).to_bytes(2, "big") + bytes([2])
            + (5000).to_bytes(3, "big") + (300).to_bytes(2, "big") + (bytes(range(256)) * 4)[:108])
    return body + zlib.crc32(body).to_bytes(4, "big")


def slow_block(message, q, n_sym, only=None):
    """PROTOCOL 20: one block, no PAPR reduction, an ultrasonic one before its shift."""
    fft, cp = 7680, 960
    bins = range(math.ceil(500 * fft / 48000), math.floor(2500 * fft / 48000) + 1)
    n = len(bins) // 4 * 4
    cw = core.ldpc_encode(message, "ldpc12" if len(message) == 127 else "short192")
    size = 8 * len(cw)
    perm, i, bodies = _interleaver(size), 0, []
    if only is not None:                                    # a receipt: the bits its known zeros leave open
        perm = [b for b in perm if b in only]
        size = len(perm)

    def value(i):
        b = perm[(i + 577 * (i // size)) % size]
        return 1 - 2 * ((cw[b // 8] >> (7 - b % 8) & 1) ^ (fmix32(i + 65536 * q) & 1))
    for s in range(n_sym):
        X = np.zeros(fft // 2 + 1, complex)
        for j in range(n):
            if (s + j) % 4 == 0:
                X[bins[j]] = (1 - 2 * (fmix32(s + 64 * q + 0x5A000) & 1)) * (1 - 2 * (fmix32(j + 0x510) & 1))
            else:
                X[bins[j]] = complex(value(i), value(i + 1)) / math.sqrt(2)
                i += 2
        bodies.append(np.fft.irfft(X, fft) * 0.3 * fft / math.sqrt(2 * n))
    return np.clip(_join(bodies, cp), -1, 1)


def _same_signal(x, vector):
    return len(x) == vector["len"] and _sha(np.rint(x * 2 ** 24).astype("<i4").tobytes()) == vector["sha256"]


def test_slow_ofdm_from_spec():
    stored, msg = _stored(), _long_message()
    assert _sha(msg) == stored["mfsk_message"]["sha256"]
    assert _same_signal(slow_block(msg, 104, 12), stored["room_qpsk_x3_block"])
    assert _same_signal(slow_block(msg, 114, 11), stored["ultra_qpsk_x3_block"])


def test_link_from_spec():
    """LINK.md: a frame of each type, the marks of a session, the receipt in both of the air's blocks."""
    stored, session = _stored(), (0x1234).to_bytes(2, "big")
    two = lambda v: v.to_bytes(2, "big")

    def frame(name, kind, low, rest):
        r = bytes([1 << 6 | kind << 3 | low]) + session + rest + bytes(19 - len(rest))
        r += two(crc16(r))
        assert len(r) == 24 and _sha(r) == stored[f"link_frame_{name}"]["sha256"], name
        return r
    text = lambda s, n: s.encode("koi8_u").ljust(n, bytes(1))
    # (kind 1 and the caller's last, a pause of 0.5 s, a silent link closes after 30 minutes; the answer: 15 minutes)
    frame("call", 0, 2, bytes([1 + 2 + 5 * 2 + 25 * 1]) + text("Оля", 9) + text("Петро", 9))
    frame("answer", 1, 4, bytes([0 << 4 | 5]) + text("Петро", 9) + bytes([2, 1]))
    frame("rings", 7, 0, text("Петро", 9))
    frame("ask", 2, 0, two(0xBEEF) + bytes([12]))
    cells = "".join(str(int(all(not 120 <= p < 150 for p in range(c * 200 // 104, (c + 1) * 200 // 104)))) for c in range(104))
    receipt = frame("receipt", 3, 4 | 1, two(0xBEEF) + two(37) + bytes([120, 2 << 4 | 5]) + int(cells, 2).to_bytes(13, "big"))
    frame("text", 6, 1, bytes([7]) + text("як справи?", 18))
    # three messages in one object: 200, 201, 203
    words = "\x05" + chr(0x30 + (200 >> 6)) + chr(0x30 + (200 & 63)) + "Перше\x05друге\x05\x05a third one"
    assert _sha(words.encode()) == stored["link_texts_object"]["sha256"]

    msg = _long_message()
    marked = msg[:-4] + (int.from_bytes(msg[-4:], "big") ^ 0x5A1234).to_bytes(4, "big")
    assert _sha(marked) == stored["mfsk_message_link"]["sha256"]
    assert _same_signal(slow_block(receipt, 105, 8), stored["room_qpsk_x7_block"])

    # the receipt "all of it is here": 8 bytes, zeros, and of its word only the bits they leave open
    whole = session + two(0xBEEF) + bytes([2 << 4 | 5, 1 << 7])
    whole += two(crc16(whole)) + bytes(16)
    assert _sha(whole) == stored["link_receipt"]["sha256"]
    any_bit = np.bitwise_or.reduce([np.frombuffer(core.ldpc_encode((1 << 191 - k).to_bytes(24, "big"), "short192"), np.uint8) for k in range(64)])
    live = [int(b) for b in np.flatnonzero(np.unpackbits(any_bit))]
    word = np.unpackbits(np.frombuffer(core.ldpc_encode(whole, "short192"), np.uint8))
    sent = [int(word[live[p]]) for p in _interleaver(232)]
    plain = ((1, 4, 0, 5, 6, 3, 2), (4, 3, 6, 1, 2, 0, 5), (2, 3, 1, 5, 4, 6, 0), (6, 0, 3, 5, 4, 1, 2))
    room = ((6, 0, 2, 1, 4, 5, 3), (5, 2, 0, 6, 1, 4, 3), (1, 3, 6, 2, 0, 5, 4), (3, 5, 2, 6, 0, 1, 4))
    for bits, m, arrays, name in ((4, 16, plain, "link_receipt_symbols"), (2, 16, room, "link_receipt_room16_symbols"), (4, 64, room, "link_receipt_room_symbols")):
        tone_of = {s ^ (s >> 1): s for s in range(1 << bits)}
        labels = [tone_of[int("".join(map(str, sent[k:k + bits])), 2)] for k in range(0, 232, bits)]
        tones = []
        for a, array in enumerate(arrays):
            tones += [(2 * c + 1) * m // 14 for c in array]
            for label in labels[len(labels) * a // 4:len(labels) * (a + 1) // 4]:
                tones.append((len(tones) % 4 * (m // 4) if arrays is room else 0) + label)
        assert _sha(b"".join(two(t) for t in tones)) == stored[name]["sha256"], name
    for q, n_sym, name in ((106, 5, "qpsk5"), (107, 4, "qpsk4"), (116, 5, "ultra_qpsk5"), (117, 4, "ultra_qpsk4")):
        assert _same_signal(slow_block(whole, q, n_sym, set(live)), stored[f"link_receipt_{name}_block"]), name

    cw, perm = core.ldpc_encode(receipt, "short192"), _interleaver(576)
    air = [cw[b // 8] >> (7 - b % 8) & 1 for b in perm]
    # the short room block of 64 tones and the one of 16
    for bits, symbols, name in ((4, 172, "link_frame_room_symbols"), (2, 316, "link_frame_room16_symbols")):
        group = 1 << bits
        tone_of = {s ^ (s >> 1): s for s in range(group)}
        labels = [tone_of[int("".join(map(str, air[k:k + bits])), 2)] for k in range(0, 576, bits)]
        quarter, tones = len(labels) // 4, []
        for a, array in enumerate(((2, 1, 6, 4, 5, 0, 3), (0, 1, 5, 3, 6, 2, 4), (2, 3, 0, 6, 5, 1, 4), (5, 0, 4, 2, 1, 3, 6))):
            tones += [(2 * c + 1) * 4 * group // 14 for c in array]
            for label in labels[quarter * a:quarter * (a + 1)]:
                tones.append(len(tones) % 4 * group + label)
        assert len(tones) == symbols and _sha(b"".join(two(t) for t in tones)) == stored[name]["sha256"]
