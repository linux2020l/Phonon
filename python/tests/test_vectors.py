"""The Python library still produces the test vectors of PROTOCOL.md 17 as the core made
them (core/phonon-core/tests/vectors.json). A failure here after a deliberate format
change in the core means the Python transmitter was not changed with it (it is being
retired: DECISIONS I4); after any other change, it is a bug."""
import json
from pathlib import Path

import pytest

import make_vectors

FILE = Path(__file__).resolve().parents[2] / "core" / "phonon-core" / "tests" / "vectors.json"
STORED = json.loads(FILE.read_text(encoding="utf-8"))
NOW = make_vectors.vectors()


@pytest.mark.parametrize("name", sorted(STORED))
def test_vector(name):
    assert NOW[name] == STORED[name], name


def test_no_vector_missing():
    assert sorted(NOW) == sorted(STORED)
