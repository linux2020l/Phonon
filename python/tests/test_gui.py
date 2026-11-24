"""Smoke test of the desktop GUI without a screen or a sound card (Qt 'offscreen').

Checks that the Transmit tab builds the signal for the test card in the
background, and that its numbers and packet map agree with the pipeline."""

import os
import time

import pytest

pytest.importorskip("PySide6")
os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

from PySide6.QtWidgets import QApplication  # noqa: E402

from imgsound import pipeline  # noqa: E402


@pytest.fixture(scope="module")
def app():
    return QApplication.instance() or QApplication([])


def _wait_for_signal(app, tab, seconds=60):
    end = time.time() + seconds
    while tab.signal is None and time.time() < end:
        app.processEvents()
        time.sleep(0.02)
    assert tab.signal is not None, "the signal was not built"


def test_transmit_tab_builds_the_test_card(app):
    from imgsound_gui.tx_tab import TxTab
    tab = TxTab()
    tab.select_modem("room-16qam")
    tab.rebuild_timer.setInterval(0)
    _wait_for_signal(app, tab)
    p = tab.built_params
    assert p.modem == "room-16qam" and p.fec == "ldpc23"            # auto FEC by modem
    assert abs(len(tab.signal) / p.sample_rate
               - pipeline.airtime_objects(tab.objects, tab.layout_info, p)) < 0.05
    rows = tab.packet_map._rows
    assert len(rows) == 1 and rows[0][3] == sum(len(b.packets) for b in tab.timeline)


def test_modems_listed_fastest_first(app):
    from imgsound_gui.tx_tab import RANK_BYTES, TxTab
    tab = TxTab()
    names = [tab.modem.itemData(i) for i in range(tab.modem.count())]
    times = [pipeline.ProtocolParams(modem=m).airtime_s(RANK_BYTES) for m in names]
    assert times == sorted(times) and names[-1] == "fsk4"


def test_tiles_give_one_row_per_tile(app):
    from imgsound_gui.tx_tab import TxTab
    tab = TxTab()
    tab.rebuild_timer.setInterval(0)
    tab.mode.setCurrentText("tiles")       # default grid 2 x 2
    tab.signal = None
    _wait_for_signal(app, tab)
    assert [r[1] for r in tab.packet_map._rows] == ["tile 1,1", "tile 1,2", "tile 2,1", "tile 2,2"]


def test_receive_tab_decodes_a_recording(app, tmp_path):
    """Transmit tab -> WAV -> Receive tab: picture complete, table and map filled."""
    from imgsound import audio_io
    from imgsound_gui.rx_tab import RxTab
    from imgsound_gui.tx_tab import TxTab
    tx = TxTab()
    tx.rebuild_timer.setInterval(0)
    tx.mode.setCurrentText("tiles")
    tx.signal = None
    _wait_for_signal(app, tx)
    wav = tmp_path / "tx.wav"
    audio_io.write_wav(wav, tx.signal, 48000, "left")
    rx = RxTab()
    rx.decode_file(wav)
    end = time.time() + 120
    while rx.result is None and time.time() < end:
        app.processEvents()
        time.sleep(0.02)
    assert rx.result is not None
    assert len(rx.objects) == 4 and rx.table.rowCount() >= 1
    assert len(rx.packet_map._rows) == 4 and rx.save_btn.isEnabled()
    assert set(rx.objects.values()) == set(tx.objects)
