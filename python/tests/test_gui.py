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


@pytest.fixture(scope="module", autouse=True)
def _own_settings(tmp_path_factory):
    """Remembered devices go to a temporary file, never the user's settings."""
    from imgsound_gui import devices
    saved = {k: os.environ.get(k) for k in (devices.SETTINGS_ENV, "IMGSOUND_HOME")}
    os.environ[devices.SETTINGS_ENV] = str(tmp_path_factory.mktemp("settings") / "gui.ini")
    os.environ["IMGSOUND_HOME"] = str(tmp_path_factory.mktemp("home"))   # signing keys
    yield
    for k, v in saved.items():
        if v is None:
            os.environ.pop(k, None)
        else:
            os.environ[k] = v


@pytest.fixture(scope="module")
def app():
    return QApplication.instance() or QApplication([])


@pytest.fixture(autouse=True)
def _clean_up_widgets(app):
    """After each test: let its background jobs finish, then collect its widgets
    HERE, in the GUI thread. Otherwise Python's garbage collector may run inside
    a later test's worker thread (it runs wherever memory is allocated) and
    delete a Qt widget there, and Qt aborts the whole process (seen on 3.12)."""
    yield
    import gc
    import threading
    from imgsound_gui.workers import JOB_THREAD
    end = time.time() + 120
    while any(t.name == JOB_THREAD for t in threading.enumerate()) and time.time() < end:
        app.processEvents()
        time.sleep(0.02)
    app.processEvents()
    gc.collect()


def _wait_for_signal(app, tab, seconds=60):
    """Press "Build signal" and wait for the background build."""
    tab.build()
    end = time.time() + seconds
    while tab.signal is None and time.time() < end:
        app.processEvents()
        time.sleep(0.02)
    assert tab.signal is not None, "the signal was not built"


def test_transmit_tab_builds_the_test_card(app):
    from imgsound_gui.tx_tab import TxTab
    tab = TxTab()
    tab.select_modem("room-16qam")
    _wait_for_signal(app, tab)
    p = tab.built_params
    assert p.modem == "room-16qam" and p.fec == "ldpc23"            # auto FEC by modem
    assert abs(len(tab.signal) / p.sample_rate
               - pipeline.airtime_objects(tab.objects, tab.layout_info, p)) < 0.05
    rows = tab.packet_map._rows
    assert len(rows) == 1 and rows[0][3] == sum(len(b.packets) for b in tab.timeline)


def test_settings_change_waits_for_build(app):
    """Changing a setting does not rebuild: the signal is outdated and the main
    button asks for "Build signal"; pressing it builds, then it transmits."""
    from imgsound_gui.tx_tab import TxTab
    tab = TxTab()
    assert tab.signal is None and tab.play_btn.text() == "Build signal"
    _wait_for_signal(app, tab)
    assert tab.play_btn.text() == "Transmit"
    tab.quality.setValue(37)
    tab.quality.setValue(38)
    end = time.time() + 1.0
    while time.time() < end:
        app.processEvents()
        time.sleep(0.02)
    assert tab.signal is None and tab.play_btn.text() == "Build signal"
    assert not tab.more_btn.isEnabled() and not tab.save_btn.isEnabled()
    tab._play()                                    # first press builds
    end = time.time() + 60
    while tab.signal is None and time.time() < end:
        app.processEvents()
        time.sleep(0.02)
    assert tab.signal is not None and tab.play_btn.text() == "Transmit"


def test_modems_listed_fastest_first(app):
    from imgsound_gui.tx_tab import RANK_BYTES, TxTab
    tab = TxTab()
    from imgsound import analog
    names = [tab.modem.itemData(i) for i in range(tab.modem.count())]
    assert tuple(names[-len(analog.ANALOG_MODEMS):]) == analog.ANALOG_MODEMS   # analog last
    names = names[: -len(analog.ANALOG_MODEMS)]
    times = [pipeline.ProtocolParams(modem=m).airtime_s(RANK_BYTES) for m in names]
    assert times == sorted(times) and names[-1] == "fsk4"


def test_custom_band_from_tab_to_tab(app, tmp_path):
    """Band row: presets and custom edges reach the modem name; fsk4 ignores them;
    the receive tab reads the band from the header."""
    from imgsound import audio_io
    from imgsound_gui.rx_tab import RxTab
    from imgsound_gui.tx_tab import TxTab
    tx = TxTab()
    tx.select_modem("narrow-qpsk")
    assert tx.params().modem == "narrow-qpsk" and not tx.band_lo.isEnabled()
    tx.band_preset.setCurrentIndex(tx.band_preset.findData("1000-2000"))
    assert tx.params().modem == "narrow-qpsk@1000-2000"
    tx.set_band((800, 2400))
    assert tx.params().modem == "narrow-qpsk@800-2400" and tx.band_lo.isEnabled()
    tx.band_lo.setValue(50)                 # below the box's minimum: clamped to a valid edge
    assert tx.band_lo.value() == 100
    tx.select_modem("fsk4")                 # fixed tones: no band, the row is disabled
    assert tx.params().modem == "fsk4" and not tx.band_preset.isEnabled()
    tx.select_modem("narrow-qpsk")
    tx.set_band((1000, 2000))
    _wait_for_signal(app, tx)
    assert tx.built_params.modem == "narrow-qpsk@1000-2000"
    wav = tmp_path / "band.wav"
    audio_io.write_wav(wav, tx.signal, 48000, "left")
    rx = RxTab()
    rx.decode_file(wav)
    end = time.time() + 120
    while rx.result is None and time.time() < end:
        app.processEvents()
        time.sleep(0.02)
    assert rx.result is not None and rx.result.ok and rx.result.modem == "narrow-qpsk@1000-2000"


def test_tiles_give_one_row_per_tile(app):
    from imgsound_gui.tx_tab import TxTab
    tab = TxTab()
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


def test_receive_tab_listens_live(app, tmp_path, monkeypatch):
    """Listen: audio blocks as from a sound card (here put into the listener's
    queue directly, no microphone) -> picture complete while 'listening', then
    Stop. The recorder itself is replaced by a no-op. Everything heard is
    saved to a WAV file, which decodes like the live audio did."""
    import numpy as np
    from imgsound import audio_io, channel, pipeline
    from imgsound_gui import rx_tab
    from imgsound_gui.rx_tab import RxTab
    from imgsound_gui.tx_tab import TxTab
    monkeypatch.setattr(rx_tab, "LIVE_DIR", tmp_path)
    tx = TxTab()
    tx.select_modem("room-qpsk")
    tx.signal = None
    _wait_for_signal(app, tx)
    rx = RxTab()
    rx.listener.recorder.start = lambda device, sr: None     # no sound card in tests
    rx.listener.recorder.stop = lambda: None
    rx.listen_btn.setChecked(True)
    x = channel.add_noise(np.concatenate([np.zeros(48000), tx.signal, np.zeros(48000)]),
                          25, 48000, np.random.default_rng(1))
    for i in range(0, len(x), 4800):                       # 100 ms blocks
        rx.listener.q.put(x[i:i + 4800].astype(np.float32))
    end = time.time() + 120
    while rx.result is None and time.time() < end:
        app.processEvents()
        time.sleep(0.02)
    assert rx.result is not None and rx.result.ok
    assert rx.objects and rx.save_btn.isEnabled()
    rx.listen_btn.setChecked(False)
    end = time.time() + 30
    while not rx.listen_btn.isEnabled() and time.time() < end:
        app.processEvents()
        time.sleep(0.02)
    assert rx.listen_btn.isEnabled() and rx.file_label.text().startswith("stopped")
    saved = list(tmp_path.glob("live_*.wav"))
    assert len(saved) == 1 and "audio saved" in rx.file_label.text()
    heard, rate = audio_io.read_wav(saved[0])
    assert rate == 48000 and len(heard) == len(x)
    assert pipeline.receive(heard).ok


class _FakePlayer:
    """Stands in for the sound card: remembers what it was asked to play."""
    def __init__(self):
        self.calls, self.pos, self.loop, self.period, self.active = [], 0, False, 1, False

    def play(self, samples, rate, device=None, speaker="both", level=1.0, loop=False):
        self.calls.append((len(samples), loop))
        self.loop, self.period = loop, len(samples)

    def stop(self):
        pass


def test_send_more_and_beacon_then_receive_from_memory(app, tmp_path):
    """Transmit tab: Beacon plays in a loop, Send more plays a short round of new
    packets. Receive tab: a recording with half the picture is kept, the
    send-more recording then completes it."""
    import numpy as np
    from imgsound import audio_io
    from imgsound_gui.rx_tab import RxTab
    from imgsound_gui.tx_tab import TxTab
    tx = TxTab()
    tx.player = _FakePlayer()
    tx.select_modem("room-qpsk")
    tx.signal = None
    _wait_for_signal(app, tx)
    tx.beacon.setChecked(True)
    tx._play()
    assert tx.player.calls[-1] == (len(tx.signal), True)
    tx._on_tick()                                  # "not active" -> buttons back
    tx.more_btn.click()
    end = time.time() + 60
    while len(tx.player.calls) < 2 and time.time() < end:
        app.processEvents()
        time.sleep(0.02)
    n_more, loop = tx.player.calls[-1]
    assert not loop and n_more < 0.6 * len(tx.signal) and tx.more_round == 1
    more = pipeline.transmit_objects(tx.objects, tx.layout_info, params=tx.built_params, more=1)
    assert len(more) == n_more

    half = np.concatenate([tx.signal[: len(tx.signal) // 2], np.zeros(48000)])
    more2 = pipeline.transmit_objects(tx.objects, tx.layout_info, params=tx.built_params, more=2)
    rx = RxTab()     # half (~55 % of the packets) + 2 rounds of 30 %: enough
    for sig, name in ((half, "half.wav"), (more, "more.wav"), (more2, "more2.wav")):
        audio_io.write_wav(tmp_path / name, sig, 48000)
        rx.result = None
        rx.decode_file(tmp_path / name)
        end = time.time() + 120
        while rx.result is None and time.time() < end:
            app.processEvents()
            time.sleep(0.02)
        if name != "more2.wav":
            assert rx.result is not None and not rx.result.ok
    assert rx.result.ok and rx.result.earlier_packets > 0
    assert "earlier transmission" in rx.summary.text()


def test_preview_follows_picture_settings_without_building(app):
    """The picture preview (and its size) updates on its own; the signal does not."""
    from imgsound_gui.tx_tab import TxTab
    tab = TxTab()
    end = time.time() + 30
    while tab.layout_info is None and time.time() < end:
        app.processEvents()
        time.sleep(0.02)
    assert tab.layout_info is not None and tab.objects and tab.signal is None
    before = len(tab.objects[0])
    tab.quality.setValue(90)
    end = time.time() + 30
    while len(tab.objects[0]) == before and time.time() < end:
        app.processEvents()
        time.sleep(0.02)
    assert len(tab.objects[0]) > before and tab.signal is None
    assert "bytes" in tab.image_info.text()


def test_analog_modem_in_transmit_tab(app, tmp_path):
    """An analog modem: preview without building, build gives a signal (no packet
    map, no Send more), and the receive tab decodes a recording of it."""
    from imgsound import audio_io
    from imgsound_gui.rx_tab import RxTab
    from imgsound_gui.tx_tab import TxTab
    tx = TxTab()
    tx.select_modem("air-scan-analog")
    end = time.time() + 30
    while "analog" not in tx.image_info.text() and time.time() < end:
        app.processEvents()
        time.sleep(0.02)
    assert "analog" in tx.image_info.text() and tx.signal is None
    _wait_for_signal(app, tx)
    assert tx.packet_map._rows == [] and not tx.more_btn.isEnabled()
    wav = tmp_path / "analog.wav"
    audio_io.write_wav(wav, tx.signal, 48000)
    rx = RxTab()
    rx.decode_file(wav)
    end = time.time() + 120
    while rx.result is None and time.time() < end:
        app.processEvents()
        time.sleep(0.02)
    assert rx.result is not None and rx.result.ok and rx.result.modem == "air-scan-analog"
    assert "carrier SNR" in rx.summary.text()


def test_file_and_text_message_from_tab_to_tab(app, tmp_path, monkeypatch):
    """Transmit tab sends a file, then a text message (no picture settings
    shown); the Receive tab decodes each from a WAV, saves it at once under its
    own name (never overwriting) and offers "Save file as"."""
    from imgsound import audio_io, filedata
    from imgsound_gui import rx_tab
    from imgsound_gui.rx_tab import RxTab
    from imgsound_gui.tx_tab import TxTab
    monkeypatch.setattr(rx_tab, "RECEIVED_DIR", tmp_path / "received")
    src = tmp_path / "notes.txt"
    src.write_bytes(b"line of notes\n" * 400)
    tx = TxTab()
    tx.select_modem("air-16qam")
    tx.load_file(src)
    assert tx.kind() == "file" and not tx.pic_settings.isVisibleTo(tx)
    _wait_for_signal(app, tx)
    assert filedata.is_file(tx.layout_info) and "notes.txt" in tx.image_info.text()
    assert tx.more_btn.isEnabled()                       # files have packets: Send more works
    for message in (None, "Привіт, це тест 73"):
        if message is not None:
            tx.set_text(message)
            _wait_for_signal(app, tx)
        wav = tmp_path / "tx.wav"
        audio_io.write_wav(wav, tx.signal, 48000)
        rx = RxTab()
        rx.decode_file(wav)
        end = time.time() + 120
        while rx.result is None and time.time() < end:
            app.processEvents()
            time.sleep(0.02)
        assert rx.result is not None and rx.result.ok and rx.file is not None
        if message is None:
            assert rx.file.data == src.read_bytes() and rx.saved_path.name == "notes.txt"
            assert "file complete" in rx.summary.text()
        else:
            assert rx.file.text and rx.picture.text() == message
            assert rx.saved_path.name == filedata.TEXT_NAME
        assert rx.save_btn.isEnabled() and rx.save_btn.text() == "Save file as..."


def test_voice_message_from_tab_to_tab(app, tmp_path, monkeypatch):
    """Voice message: audio -> Opus on the Transmit tab, received as a voice file
    with its Play button on the Receive tab."""
    import numpy as np
    from imgsound import audio_io
    from imgsound_gui import rx_tab
    from imgsound_gui.rx_tab import RxTab
    from imgsound_gui.tx_tab import TxTab
    monkeypatch.setattr(rx_tab, "RECEIVED_DIR", tmp_path / "received")
    t = np.arange(3 * 48000) / 48000
    speech = 0.3 * np.sin(2 * np.pi * 3 * t) ** 2 * np.sin(2 * np.pi * 220 * t)
    tx = TxTab()
    tx.select_modem("air-16qam")
    tx.set_voice(speech, 48000)
    assert tx.kind() == "voice" and tx.voice_row.isVisibleTo(tx) and tx.voice_data[:4] == b"OggS"
    _wait_for_signal(app, tx)
    wav = tmp_path / "voice.wav"
    audio_io.write_wav(wav, tx.signal, 48000, "left")
    rx = RxTab()
    rx.decode_file(wav)
    end = time.time() + 120
    while rx.file is None and time.time() < end:
        app.processEvents()
        time.sleep(0.02)
    assert rx.file is not None and rx.file.voice and rx.file.data == tx.voice_data
    assert rx.voice_btn.isVisibleTo(rx)


def test_encrypted_picture_and_text_from_tab_to_tab(app, tmp_path, monkeypatch):
    """Encryption on: the Transmit tab seals the picture (one WebP, sent as a
    file) and a text; the Receive tab asks for the passphrase, says so when it
    is wrong, and opens it with the right one without receiving again."""
    from imgsound import audio_io, crypto, filedata
    from imgsound_gui import rx_tab
    from imgsound_gui.rx_tab import RxTab
    from imgsound_gui.tx_tab import TxTab
    monkeypatch.setattr(rx_tab, "RECEIVED_DIR", tmp_path / "received")
    monkeypatch.setattr(crypto.seal, "__kwdefaults__",
                        {**crypto.seal.__kwdefaults__, "ops": 1, "mem_log2": 13})
    tx = TxTab()
    tx.select_modem("air-16qam")
    tx.encrypt.setChecked(True)
    assert tx.passphrase.isEnabled() and not tx.mode.isEnabled()
    tx.build()                                   # no passphrase yet: refused
    assert tx.signal is None and "passphrase" in tx.plan_info.text()
    tx.passphrase.setText("пароль 73")
    for message in (None, "зустріч о 12"):
        if message is not None:
            tx.set_text(message)
        _wait_for_signal(app, tx)
        assert filedata.is_file(tx.layout_info) and filedata.is_sealed(tx.objects[0])
        wav = tmp_path / "tx.wav"
        audio_io.write_wav(wav, tx.signal, 48000)
        rx = RxTab()
        rx.decode_file(wav)
        end = time.time() + 120
        while rx.result is None and time.time() < end:
            app.processEvents()
            time.sleep(0.02)
        assert rx.result is not None and rx.result.ok and rx.file is None
        assert rx.pass_box.isVisibleTo(rx) and "Encrypted" in rx.picture.text()
        rx.pass_edit.setText("wrong")
        rx.pass_btn.click()
        assert rx.file is None and "Wrong passphrase" in rx.picture.text()
        rx.pass_edit.setText("пароль 73")
        rx.pass_btn.click()
        assert rx.file is not None and rx.file.sealed and not rx.pass_box.isVisibleTo(rx)
        if message is None:
            sent = filedata.decode(tx.layout_info, dict(enumerate(tx.objects)), "пароль 73")
            assert rx.file.image and rx.file.data == sent.data        # the WebP, bit-exact
            assert not rx.picture.pixmap().isNull()
        else:
            assert rx.file.text and rx.picture.text() == message


def test_audio_devices_are_remembered(app, monkeypatch):
    """The chosen device is remembered by its label; one not there any more
    (unplugged) falls back to the system default and is found again by Refresh."""
    from imgsound_gui import audio, devices
    from imgsound_gui.devices import DeviceChoice
    plugged = [(None, "System default"), (3, "Speakers [MME]"), (7, "USB Audio [MME]")]
    monkeypatch.setattr(audio, "output_devices", lambda: list(plugged))
    monkeypatch.setattr(devices, "_rescan", lambda: None)
    a = DeviceChoice("output")
    a.combo.setCurrentIndex(a.combo.findText("USB Audio [MME]"))
    assert DeviceChoice("output").currentData() == 7            # remembered
    plugged[:] = plugged[:2]                                     # USB unplugged
    b = DeviceChoice("output")
    assert b.currentData() is None and b.missing == "USB Audio [MME]"
    plugged.append((9, "USB Audio [MME]"))                       # plugged in again, new index
    b.refresh()
    assert b.currentData() == 9 and not b.missing
    busy = DeviceChoice("output", busy=lambda: True)             # something is playing
    plugged.append((10, "Headset [MME]"))
    b.refresh()
    assert b.combo.findText("Headset [MME]") < 0                 # no rescan while busy
    del busy


def test_signed_text_from_tab_to_tab(app, tmp_path, monkeypatch):
    """Sign is off until there is a key; a signed text arrives with "unknown key",
    Trust this key makes it "trusted"."""
    from imgsound import audio_io, signing
    from imgsound_gui import rx_tab
    from imgsound_gui.rx_tab import RxTab
    from imgsound_gui.tx_tab import TxTab
    monkeypatch.setattr(rx_tab, "RECEIVED_DIR", tmp_path / "received")
    monkeypatch.setenv("IMGSOUND_HOME", str(tmp_path / "home"))
    tx = TxTab()
    assert not tx.sign.isEnabled()                       # no key yet
    signing.Signer.new("UR0GUI").save()
    tx._show_key()
    assert tx.sign.isEnabled() and "UR0GUI" in tx.sign.text()
    tx.select_modem("air-16qam")
    tx.sign.setChecked(True)
    tx.set_text("73 de UR0GUI")
    _wait_for_signal(app, tx)
    wav = tmp_path / "tx.wav"
    audio_io.write_wav(wav, tx.signal, 48000)
    rx = RxTab()
    rx.decode_file(wav)
    end = time.time() + 120
    while rx.result is None and time.time() < end:
        app.processEvents()
        time.sleep(0.02)
    assert rx.file is not None and rx.file.message == "73 de UR0GUI"
    assert "not in your list" in rx.sig_label.text() and rx.trust_btn.isVisibleTo(rx)
    rx.trust_btn.click()
    assert "trusted key" in rx.sig_label.text() and not rx.trust_btn.isVisibleTo(rx)
