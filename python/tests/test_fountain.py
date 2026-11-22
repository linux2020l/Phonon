"""Tests for the fountain code (systematic random linear code over GF(2))."""

import numpy as np
import pytest

from imgsound import fountain


def make_source(k, size=50, seed=0):
    return np.random.default_rng(seed).integers(0, 256, (k, size), dtype=np.uint8)


def test_fmix32_reference_value():
    """MurmurHash3 fmix32(1) = 0x514E28B7 (well-known value)."""
    assert fountain.fmix32(1) == 0x514E28B7


def test_coefficients_test_vector():
    """Locks the specification. A port to C / Rust / Kotlin must reproduce this
    exactly, or its repair symbols will not decode on this receiver (and back)."""
    c = fountain.coefficients(image_id=0x1234, esi=40, k=20)
    # Computed both by the library and by an independent re-implementation of
    # the specification in the coefficients() docstring.
    assert "".join("1" if b else "0" for b in c) == "00011111101110111100"


def test_repair_symbols_are_linearly_independent():
    """Regression test for the xorshift pitfall: K repair rows alone must have
    (nearly) full rank over GF(2), i.e. decode with only a few extra symbols."""
    k = 40
    src = make_source(k)
    dec = fountain.Decoder(k, 50, image_id=0x0101)
    for esi in range(k, 2 * k + 8):
        dec.add(esi, fountain.encode_symbol(src, 0x0101, esi))
    assert dec.solve()[1].all()


def test_systematic_part_is_the_source():
    src = make_source(10)
    for esi in range(10):
        assert fountain.encode_symbol(src, 1, esi) == src[esi].tobytes()


def test_decode_from_source_only():
    src = make_source(8)
    dec = fountain.Decoder(8, 50, image_id=3)
    for esi in range(8):
        dec.add(esi, fountain.encode_symbol(src, 3, esi))
    out, known = dec.solve()
    assert known.all() and np.array_equal(out, src)


def test_decode_from_repair_only():
    """Not a single source symbol received: K + 10 repair symbols suffice."""
    k = 20
    src = make_source(k)
    dec = fountain.Decoder(k, 50, image_id=9)
    for esi in range(k, 2 * k + 10):
        dec.add(esi, fountain.encode_symbol(src, 9, esi))
    out, known = dec.solve()
    assert known.all() and np.array_equal(out, src)


def test_any_k_plus_few_symbols_decode_almost_always():
    """Random subsets of K+6 out of 2K symbols: failure should be ~2^-6 or less."""
    k = 25
    src = make_source(k)
    rng = np.random.default_rng(1)
    failures = 0
    for trial in range(200):
        dec = fountain.Decoder(k, 50, image_id=trial)
        all_symbols = [(e, fountain.encode_symbol(src, trial, e)) for e in range(2 * k)]
        for i in rng.choice(2 * k, k + 6, replace=False):
            dec.add(*all_symbols[i])
        out, known = dec.solve()
        if not known.all():
            failures += 1
        else:
            assert np.array_equal(out, src)
    assert failures <= 10  # expected ~3 of 200


def test_partial_recovery_with_too_few_symbols():
    """Fewer than K symbols: the received source symbols are still recovered."""
    k = 10
    src = make_source(k)
    dec = fountain.Decoder(k, 50, image_id=2)
    for esi in [0, 1, 2, 5]:
        dec.add(esi, fountain.encode_symbol(src, 2, esi))
    out, known = dec.solve()
    assert list(np.flatnonzero(known)) == [0, 1, 2, 5]
    assert np.array_equal(out[known], src[known])


@pytest.mark.parametrize("k", [1, 2, 33, 64])
def test_edge_sizes(k):
    """K = 1, K just over a 32-bit word, K a whole number of words."""
    src = make_source(k)
    dec = fountain.Decoder(k, 50, image_id=5)
    for esi in range(k, 2 * k + 12):
        dec.add(esi, fountain.encode_symbol(src, 5, esi))
    assert dec.solve()[1].all()
