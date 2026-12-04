"""Every test runs the library's Python reference (pipeline.USE_CORE off), whatever ran
before it: these tests check the Python modules and their internals (until DECISIONS I4
removes them); tests on the core call phonon_core directly."""
import pytest

from phonon import pipeline


@pytest.fixture(autouse=True)
def _python_reference():
    pipeline.USE_CORE = False
    yield
    pipeline.USE_CORE = False
