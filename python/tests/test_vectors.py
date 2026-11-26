"""The library still produces the test vectors of PROTOCOL.md 17 (tests/vectors.json,
computed by tests/make_vectors.py from the reference code). A failure here means the
on-air format changed: if on purpose, regenerate the file, update PROTOCOL.md and
DECISIONS.md in the same commit; if not, it is a bug."""
import json
from pathlib import Path

import pytest

import make_vectors

STORED = json.loads(Path(__file__).with_name("vectors.json").read_text(encoding="utf-8"))
NOW = make_vectors.vectors()


@pytest.mark.parametrize("name", sorted(STORED))
def test_vector(name):
    assert NOW[name] == STORED[name], name


def test_no_vector_missing():
    assert sorted(NOW) == sorted(STORED)
