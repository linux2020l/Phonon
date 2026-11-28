"""Every test runs the library's Python reference (pipeline.USE_CORE off), whatever ran
before it: the tests check the reference and its internals. test_rust_core.py switches
the Rust core on itself (imgsound/rust_core.py)."""
import pytest

from imgsound import pipeline


@pytest.fixture(autouse=True)
def _python_reference():
    pipeline.USE_CORE = False
    yield
    pipeline.USE_CORE = False
