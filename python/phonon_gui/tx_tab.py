"""The "Transmit" tab: picture -> every protocol setting -> signal -> sound card / WAV.

Flow: a change of the picture or a setting only marks the signal as outdated;
the main button then reads "Build signal" (rebuilding on every change made
typing a number rebuild for every digit; 2026-11-25). Pressing it encodes the
picture and builds the whole signal in a background thread (workers.Job); the
button then reads "Transmit". The result - the signal plus its block timeline
(pipeline.BlockOnAir) - gives the exact airtime and the packet map, and is what
"Transmit" plays and "Save WAV" writes. While playing, a timer reads the player's sample position and colours
the packets that are sent / on air.
"""

import io
from pathlib import Path

import numpy as np

from PySide6.QtCore import Qt, QTimer
from PySide6.QtGui import QPixmap
from PySide6.QtWidgets import (QCheckBox, QLineEdit, QComboBox, QDoubleSpinBox, QFileDialog, QFormLayout,
                               QGridLayout, QGroupBox, QHBoxLayout, QLabel, QMessageBox,
                               QPlainTextEdit, QProgressBar, QPushButton, QScrollArea, QSlider,
                               QSpinBox,
                               QVBoxLayout, QWidget)

from phonon import analog, audio_io, crypto, filedata, signing, image_codec, ldpc, packets, pipeline, voice
from phonon.image_codec import LAYOUT_PREVIEW
from phonon import modem as modem_mod
from phonon.modem import MODEMS, get_modem

from .audio import Player, Recorder
from .packet_map import PacketMap
from .devices import DeviceChoice
from .workers import Job

PREVIEW_W, PREVIEW_H = 320, 240
TICK_MS = 50
SAMPLE_CARD = Path(__file__).resolve().parents[2] / "samples" / "test_card.png"
# Size limits offered: 144p ... 4320p (8K) (image_codec.SIZE_PRESETS: long x short side,
# turned for portrait pictures by fit_box). None = the picture's own size (up to what the
# header carries, image_codec.limit_box).
SIZE_PRESETS = ([(box, image_codec.size_label(n) + (" (default)" if n == image_codec.DEFAULT_SIZE else ""))
                 for n, box in image_codec.SIZE_PRESETS.items()]
                + [(None, "original size"), ("custom", "custom")])
FEC_CHOICES = [(None, "auto (by modem)"), ("ldpc", "LDPC 7/8"), ("ldpc23", "LDPC 2/3"),
               ("ldpc12", "LDPC 1/2"), ("rs", "Reed-Solomon")]


# Band row: "own" = the modem's own band, "LO-HI" = that band, "custom" = the two
# boxes. Strings, not tuples: Qt stores item data as QVariant, findData cannot
# match a Python tuple.
BAND_CHOICES = [("own", "modem's own band"), ("1000-2000", "1000-2000 Hz (narrow radio filter)"),
                ("300-2700", "300-2700 Hz (SSB / voice channel)"), ("custom", "custom...")]


def _preset_band(value: str) -> tuple[int, int] | None:
    """A preset's band; None for "own" and "custom"."""
    return None if value in ("own", "custom") else modem_mod.split_band("x@" + value)[1]
RANK_BYTES = 4000  # picture size the modem list is ranked by (~ the test card)


def modem_choices() -> list[tuple[str, str]]:
    """(modem, label) fastest first: ranked by the airtime of a RANK_BYTES picture
    with the modem's default code and header (what "auto" sends), not by the
    raw rate alone (16QAM with rate 2/3 vs QPSK with rate 1/2, fast vs robust
    header). The label shows both."""
    ranked = sorted((pipeline.ProtocolParams(modem=m).airtime_s(RANK_BYTES), m) for m in MODEMS)
    return [(m, f"{m}   ({get_modem(m).bit_rate / 1000:.1f} kbit/s raw, "
                f"~{t:.0f} s per {RANK_BYTES // 1000} kB)") for t, m in ranked] + [
        (m, f"{m}   (ANALOG, experimental: picture quality = 'WebP quality' % of detail)")
        for m in analog.ANALOG_MODEMS]


# What the Transmit tab sends (a file / text message: phonon.filedata).
CONTENT_CHOICES = [("picture", "Picture"), ("file", "File (any type)"), ("text", "Text message"),
                   ("voice", "Voice message")]


def object_label(layout, obj: int) -> str:
    """'preview', 'picture', 'tile r,c', 'file' or 'part n' for an object number."""
    if filedata.is_file(layout):
        return "file" if layout.n_objects == 1 else f"part {obj + 1}"
    if layout.mode == LAYOUT_PREVIEW:
        if obj == 0:
            return "preview"
        obj -= 1
    if layout.n_tiles == 1:
        return "picture"
    return f"tile {obj // layout.cols + 1},{obj % layout.cols + 1}"


def _file_note(data: bytes, name: str, text: bool, objects: list[bytes], params,
               voice_s: float | None = None) -> str:
    """What the Transmit tab says about a file / message (HTML): sizes, limits."""
    on_air = sum(len(o) for o in objects)
    warn, hard = filedata.limits(params.modem)
    what = ("Text message" if text else f"Voice message, {voice_s:.1f} s" if voice_s is not None
            else f"<b>{filedata.safe_name(name)}</b>")
    note = (f"{what}: {filedata.describe_size(len(data))}, on air "
            f"{filedata.describe_size(on_air)}"
            f"{' (zlib)' if on_air < len(data) else ''}, {len(objects)} part(s)")
    if on_air > hard:
        note += (f"<br><b style='color:#c00'>Too large for {params.modem}: at most "
                 f"{filedata.describe_size(hard)}</b>")
    elif on_air > warn:
        note += (f"<br><b style='color:#c60'>Large for {params.modem} (over "
                 f"{filedata.describe_size(warn)}): long airtime</b>")
    return note


class TxTab(QWidget):
    def __init__(self, parent=None):
        super().__init__(parent)
        self.image_path: Path | None = None
        self.file_path: Path | None = None
        self.built_codec = packets.CODEC_WEBP
        self.analog_note = ""
        self.layout_info = None          # image_codec.Layout
        self.objects: list[bytes] = []   # encoded picture objects
        self.signal = None               # built signal (float, -1..1) or None if stale
        self.timeline: list = []         # pipeline.BlockOnAir per block
        self.build_id = 0                # newest build request; older results are dropped
        self.player = Player()
        self.playing_signal, self.playing_timeline = None, []
        # The picture follows its settings at once (encoding one picture is quick);
        # the pause makes a burst of changes (typing a number) cost one encode.
        self.preview_id = 0
        self.preview_timer = QTimer(self, singleShot=True, interval=300)
        self.preview_timer.timeout.connect(self._start_preview)

        self._build_ui()
        self.tick = QTimer(self, interval=TICK_MS)
        self.tick.timeout.connect(self._on_tick)
        if SAMPLE_CARD.exists():
            self.load_image(SAMPLE_CARD)

    # --- UI -------------------------------------------------------------------
    def _build_ui(self) -> None:
        # Picture
        self.open_btn = QPushButton("Open picture...")
        self.open_btn.clicked.connect(self._choose_image)
        self.preview = QLabel("no picture", alignment=Qt.AlignCenter)
        self.preview.setFixedSize(PREVIEW_W, PREVIEW_H)   # fixed: the pixmap is scaled to it
        self.preview.setStyleSheet("border: 1px solid palette(mid); background: palette(base);")
        self.image_info = QLabel(wordWrap=True)
        self.image_info.setMaximumWidth(PREVIEW_W)
        self.mode = QComboBox()
        self.mode.addItems(image_codec.MODES)
        self.cols, self.rows = QSpinBox(minimum=1, maximum=8, value=2), QSpinBox(minimum=1, maximum=8, value=2)
        self.quality = QSpinBox(minimum=1, maximum=100, value=image_codec.DEFAULT_QUALITY)
        self.grey = QCheckBox("Greyscale (11-30 % fewer bytes on photos)")
        self.width_, self.height_ = (QSpinBox(minimum=16, maximum=8192, value=image_codec.DEFAULT_MAX_SIZE[0]),
                                     QSpinBox(minimum=16, maximum=8192, value=image_codec.DEFAULT_MAX_SIZE[1]))
        grid = QHBoxLayout()
        grid.addWidget(self.cols)
        grid.addWidget(QLabel("x"))
        grid.addWidget(self.rows)
        self.size_preset = QComboBox()
        for value, text in SIZE_PRESETS:
            self.size_preset.addItem(text, value)
        self.size_preset.setCurrentIndex(self.size_preset.findData(image_codec.DEFAULT_MAX_SIZE))
        self.size_preset.currentIndexChanged.connect(self._preset_changed)
        size = QHBoxLayout()
        size.addWidget(self.width_)
        size.addWidget(QLabel("x"))
        size.addWidget(self.height_)
        self.width_.setEnabled(False)       # editable with the "custom" preset only
        self.height_.setEnabled(False)
        pic_form = QFormLayout()
        pic_form.addRow("Mode", self.mode)
        pic_form.addRow("Tiles (cols x rows)", grid)
        pic_form.addRow("Size limit", self.size_preset)
        pic_form.addRow("  long x short, px", size)
        self.quality_label = QLabel("WebP quality")      # analog: "Detail sent, %"
        pic_form.addRow(self.quality_label, self.quality)
        pic_form.addRow("", self.grey)
        # What to send: a picture, any file, or a text message (filedata.py).
        self.content = QComboBox()
        for value, text in CONTENT_CHOICES:
            self.content.addItem(text, value)
        self.file_btn = QPushButton("Open file...")
        self.file_btn.clicked.connect(self._choose_file)
        self.text_edit = QPlainTextEdit(placeholderText="Message to send (UTF-8, any language)")
        self.text_edit.setMaximumHeight(140)
        self.text_edit.setMaximumWidth(PREVIEW_W)
        # Voice message (voice.py): record from the default microphone or open
        # any audio file; kept as Ogg/Opus bytes, sent as a file with FLAG_VOICE.
        self.voice_data: bytes | None = None
        self.voice_seconds = 0.0
        self._voice_chunks: list = []
        self.voice_recorder = Recorder(self._voice_chunks.append)
        self.voice_rec_btn = QPushButton("Record")
        self.voice_rec_btn.clicked.connect(self._toggle_voice_recording)
        self.voice_open_btn = QPushButton("Open audio file...")
        self.voice_open_btn.clicked.connect(self._choose_voice_file)
        self.voice_play_btn = QPushButton("Play", enabled=False)
        self.voice_play_btn.clicked.connect(self._play_voice)
        self.voice_row = QWidget()
        vr = QHBoxLayout(self.voice_row)
        vr.setContentsMargins(0, 0, 0, 0)
        for b in (self.voice_rec_btn, self.voice_open_btn, self.voice_play_btn):
            vr.addWidget(b)
        self.pic_settings = QWidget()          # the picture's own settings, hidden for files
        pic_form.setContentsMargins(0, 0, 0, 0)
        self.pic_settings.setLayout(pic_form)
        pic_box = QGroupBox("What to send")
        pv = QVBoxLayout(pic_box)
        pv.addWidget(self.content)
        pv.addWidget(self.open_btn)
        pv.addWidget(self.file_btn)
        pv.addWidget(self.text_edit)
        pv.addWidget(self.voice_row)
        pv.addWidget(self.preview)
        pv.addWidget(self.image_info)
        pv.addWidget(self.pic_settings)

        # Protocol
        self.modem = QComboBox()
        for name, text in modem_choices():
            self.modem.addItem(text, name)     # shown text, modem name as the item's data
        self.select_modem(pipeline.DEFAULT_PARAMS.modem)   # narrow-bpsk
        self.modem_info = QLabel(wordWrap=True)
        self.fec = QComboBox()
        for value, text in FEC_CHOICES:
            self.fec.addItem(text, value)
        self.rs_parity = QSpinBox(minimum=0, maximum=128, singleStep=2,
                                  value=pipeline.DEFAULT_PARAMS.rs_parity)
        # 0 = auto: by modem (pipeline.default_depth; 4, or more for air)
        self.depth = QSpinBox(minimum=0, maximum=64, value=0, specialValueText="auto (by modem)")
        # -1 = auto: by modem (pipeline.default_repair: 10 %, air 20 %)
        self.repair = QDoubleSpinBox(minimum=-1, maximum=200, decimals=0, suffix=" %", value=-1,
                                     specialValueText="auto (by modem)")
        self.fm_comp = QCheckBox("FM pre-emphasis compensation")
        # A steady tone before the first preamble (PROTOCOL 3.1): keys a radio's VOX and
        # lets a squelch / CTCSS open, so the preamble is not cut. Off for acoustics.
        self.lead_in = QComboBox()
        for label, s in (("off", 0.0), ("0.5 s", 0.5), ("1 s", 1.0)):
            self.lead_in.addItem(label, s)
        self.lead_in.setToolTip("A 1500 Hz tone before the transmission, for a radio keyed by "
                                "VOX or with a slow squelch / CTCSS. Not for ultra / analog.")
        # Optional encryption (crypto.py, DESIGN 3.9): the whole content, sealed with a
        # passphrase. NOT allowed on amateur bands: off by default, said in red.
        self.encrypt = QCheckBox("Encrypt with a passphrase")
        self.encrypt.setToolTip("Argon2id + XChaCha20-Poly1305: name, type and content hidden. "
                                "NOT allowed on amateur bands. A picture is sent as one WebP "
                                "(no tiles / preview) and shown once complete and opened.")
        self.passphrase = QLineEdit(echoMode=QLineEdit.Password, placeholderText="passphrase",
                                    enabled=False)
        self.crypto_note = QLabel("<span style='color:#c00'>not allowed on amateur bands</span>",
                                  visible=False)
        crypto_row = QHBoxLayout()
        crypto_row.addWidget(self.encrypt)
        crypto_row.addWidget(self.passphrase, 1)
        # Optional signature (signing.py, DESIGN 3.10): legal on amateur bands.
        self.sign = QCheckBox("Sign")
        self.sign.setToolTip("Ed25519 signature with your callsign: the receiver sees who sent "
                             "it and that nothing was changed. Legal on amateur bands.")
        self.key_btn = QPushButton("Make key...")
        self.key_btn.clicked.connect(self._make_key)
        sign_row = QHBoxLayout()
        sign_row.addWidget(self.sign)
        sign_row.addWidget(self.key_btn)
        sign_row.addStretch()
        self._show_key()
        # Custom band (header v5): the OFDM modem on the carriers inside lo..hi.
        # The spin box ranges alone keep every choice valid (modem.band_problem):
        # 100 Hz steps, lo <= 1000 and hi >= 2000 (preamble + header band).
        self.band_preset = QComboBox()
        for value, text in BAND_CHOICES:
            self.band_preset.addItem(text, value)
        lo, hi = modem_mod.SYNC_BAND_HZ
        step = modem_mod.BAND_STEP_HZ
        self.band_lo = QSpinBox(minimum=step, maximum=lo, singleStep=step, value=lo, suffix=" Hz")
        self.band_hi = QSpinBox(minimum=hi, maximum=modem_mod.MAX_BAND_HZ, singleStep=step,
                                value=hi, suffix=" Hz")
        band_row = QHBoxLayout()
        band_row.addWidget(self.band_preset, 1)
        band_row.addWidget(self.band_lo)
        band_row.addWidget(QLabel("to"))
        band_row.addWidget(self.band_hi)
        proto_form = QFormLayout()
        proto_form.addRow("Modem", self.modem)
        proto_form.addRow("Band", band_row)
        proto_form.addRow("", self.modem_info)
        proto_form.addRow("FEC", self.fec)
        proto_form.addRow("RS parity bytes", self.rs_parity)
        proto_form.addRow("Interleaving depth", self.depth)
        proto_form.addRow("Fountain repair", self.repair)
        proto_form.addRow("", self.fm_comp)
        proto_form.addRow("Lead-in tone (VOX)", self.lead_in)
        proto_form.addRow("Encryption", crypto_row)
        proto_form.addRow("Signature", sign_row)
        proto_form.addRow("", self.crypto_note)
        self.plan_info = QLabel(wordWrap=True)
        self.plan_info.setTextInteractionFlags(Qt.TextSelectableByMouse)
        proto_box = QGroupBox("Protocol")
        prv = QVBoxLayout(proto_box)
        prv.addLayout(proto_form)
        prv.addWidget(self.plan_info)
        prv.addStretch()

        # Output
        # Remembered between runs; Refresh finds a USB adapter plugged in later.
        self.device = DeviceChoice("output", busy=lambda: self.player.active)
        self.speaker = QComboBox()
        self.speaker.addItems(audio_io.SPEAKERS)
        self.speaker.setCurrentText("left")
        self.level = QSlider(Qt.Horizontal, minimum=5, maximum=200, value=100)
        self.level_label = QLabel()
        self.level.valueChanged.connect(self._show_level)
        self._show_level()
        lvl = QHBoxLayout()
        lvl.addWidget(self.level)
        lvl.addWidget(self.level_label)
        # One button: "Build signal" while the settings changed since the last
        # build (nothing is rebuilt on every change: typing a number would
        # rebuild for every digit), "Transmit" once the signal is built.
        self.play_btn = QPushButton("Build signal")
        self.stop_btn = QPushButton("Stop", enabled=False)
        self.save_btn = QPushButton("Save WAV...")
        # Send more: new repair packets of the same picture (never sent before);
        # a receiver that heard the first attempt partly completes it with them.
        self.more_btn = QPushButton(f"Send more (+{pipeline.MORE_FRACTION:.0%})")
        self.more_btn.setToolTip("New packets of the same picture, for receivers that missed "
                                 "part of it: they keep what they heard and add these.")
        self.more_btn.clicked.connect(self._send_more)
        self.beacon = QCheckBox("Beacon: repeat until Stop")
        self.beacon.setToolTip("Plays the transmission again and again (1 s pause). Anyone who "
                               "starts listening later gets the picture within ~2 repeats.")
        self.more_round = 0       # "send more" rounds sent for the current signal
        self.play_btn.clicked.connect(self._play)
        self.stop_btn.clicked.connect(self._stop)
        self.save_btn.clicked.connect(self._save)
        buttons = QHBoxLayout()
        for b in (self.play_btn, self.more_btn, self.stop_btn, self.save_btn):
            buttons.addWidget(b)
        self.progress = QProgressBar(maximum=1000, textVisible=False)
        self.time_label = QLabel()
        out_form = QFormLayout()
        out_form.addRow("Device", self.device.row)
        out_form.addRow("Speaker", self.speaker)
        out_form.addRow("Level", lvl)
        out_box = QGroupBox("Output")
        ov = QVBoxLayout(out_box)
        ov.addLayout(out_form)
        ov.addLayout(buttons)
        ov.addWidget(self.beacon)
        ov.addWidget(self.progress)
        ov.addWidget(self.time_label)
        ov.addStretch()

        # Packet map
        self.packet_map = PacketMap()
        scroll = QScrollArea(widgetResizable=True)
        scroll.setWidget(self.packet_map)
        map_box = QGroupBox("Packets")      # a long title would set the window's width
        mv = QVBoxLayout(map_box)
        mv.addWidget(QLabel("grey: not sent yet, colour: sent, orange: on air now; lighter: "
                            "repair packets; hover for details", wordWrap=True))
        mv.addWidget(scroll)

        top = QGridLayout()
        top.addWidget(pic_box, 0, 0)
        top.addWidget(proto_box, 0, 1)
        top.addWidget(out_box, 0, 2)
        top.setColumnStretch(0, 0)   # picture: its natural width
        top.setColumnStretch(1, 3)   # protocol: most of the room (long descriptions)
        top.setColumnStretch(2, 2)
        main = QVBoxLayout(self)
        main.addLayout(top, 0)
        main.addWidget(map_box, 1)      # the map gets all the height left over

        # Every setting that changes the signal re-encodes / rebuilds it.
        self.mode.currentIndexChanged.connect(self._mode_changed)
        for w in (self.mode, self.modem, self.fec):
            w.currentIndexChanged.connect(self._settings_changed)
        for w in (self.cols, self.rows, self.quality, self.width_, self.height_,
                  self.rs_parity, self.depth, self.repair):
            w.valueChanged.connect(self._settings_changed)
        self.fm_comp.toggled.connect(self._settings_changed)
        self.lead_in.currentIndexChanged.connect(self._settings_changed)
        self.encrypt.toggled.connect(self._settings_changed)
        self.sign.toggled.connect(self._settings_changed)
        self.passphrase.textChanged.connect(self._mark_stale)   # no re-encoding per key press
        self.band_preset.currentIndexChanged.connect(self._band_preset_changed)
        for box in (self.band_lo, self.band_hi):
            # editingFinished, not valueChanged: typing "1500" must not rebuild at "1"
            box.editingFinished.connect(self._settings_changed)
        self.grey.toggled.connect(self._settings_changed)
        self.content.currentIndexChanged.connect(self._settings_changed)
        self.text_edit.textChanged.connect(self._settings_changed)
        self._update_enabled()

    def select_modem(self, name: str) -> None:
        self.modem.setCurrentIndex(self.modem.findData(name))

    def set_band(self, band: tuple[int, int] | None) -> None:
        """None = the modem's own band; else a custom lo..hi in Hz."""
        if band is not None:
            for box, v in ((self.band_lo, band[0]), (self.band_hi, band[1])):
                box.blockSignals(True)
                box.setValue(v)
                box.blockSignals(False)
        self.band_preset.setCurrentIndex(self.band_preset.findData("own" if band is None else "custom"))
        self._settings_changed()

    def band(self) -> tuple[int, int] | None:
        """The custom band to send in, None = the modem's own (or one without bands)."""
        value = self.band_preset.currentData()
        if value == "own" or not modem_mod.supports_band(self.modem.currentData() or ""):
            return None
        if value == "custom":
            return self.band_lo.value(), self.band_hi.value()
        return _preset_band(value)

    def _band_preset_changed(self) -> None:
        band = _preset_band(self.band_preset.currentData())
        if band is not None:                    # a fixed band: show it in the boxes
            for box, v in zip((self.band_lo, self.band_hi), band):
                box.blockSignals(True)
                box.setValue(v)
                box.blockSignals(False)
        self._settings_changed()

    def _preset_changed(self) -> None:
        value = self.size_preset.currentData()
        custom = value == "custom"
        self.width_.setEnabled(custom)
        self.height_.setEnabled(custom)
        if not custom:
            w, h = value if value is not None else image_codec.ORIGINAL_SIZE   # "original": the header's limits
            for box, v in ((self.width_, w), (self.height_, h)):
                box.blockSignals(True)
                box.setValue(v)
                box.blockSignals(False)
        self._settings_changed()

    def _mode_changed(self) -> None:
        """Default grid per mode, as encode.py: tiles 2x2, hybrid 1x1 (preview + picture),
        strips 1 x 4 (top down)."""
        mode = self.mode.currentText()
        cols, rows = {"tiles": (2, 2), "strips": (1, 4)}.get(mode, (1, 1))
        for w, n in ((self.cols, cols), (self.rows, rows)):
            w.blockSignals(True)      # one rebuild for the whole change, not three
            w.setValue(n)
            w.blockSignals(False)

    def _show_level(self) -> None:
        # 100 % = the level of a WAV written by encode.py (peak -6 dBFS)
        self.level_label.setText(f"{self.level.value()} %")

    def _update_enabled(self) -> None:
        tiled = self.mode.currentText() != "whole"
        self.cols.setEnabled(tiled)
        self.rows.setEnabled(tiled)
        is_analog = analog.is_analog(self.modem.currentData() or "")
        self.rs_parity.setEnabled(self.fec.currentData() == "rs" and not is_analog)
        for w in (self.fec, self.depth, self.repair):   # analog: no FEC, no packets
            w.setEnabled(not is_analog)
        self.quality_label.setText("Detail sent, % per row segment" if is_analog else "WebP quality")
        takes_band = modem_mod.supports_band(self.modem.currentData() or "")
        self.band_preset.setEnabled(takes_band)
        custom = takes_band and self.band_preset.currentData() == "custom"
        for box in (self.band_lo, self.band_hi):
            box.setEnabled(custom)
        self.band_preset.setToolTip("" if takes_band else
                                    "fsk4 and the analog modems have a fixed band")
        crypt = self.encrypt.isChecked() and not is_analog
        self.encrypt.setEnabled(not is_analog)
        self.passphrase.setEnabled(crypt)
        self.crypto_note.setVisible(crypt)
        one_webp = crypt or (self.sign.isChecked() and self.sign.isEnabled() and not is_analog)
        if one_webp:                               # a sealed / signed picture is one WebP
            for w in (self.cols, self.rows):
                w.setEnabled(False)
        self.mode.setEnabled(not one_webp)
        kind = self.kind()
        self.open_btn.setVisible(kind == "picture")
        self.pic_settings.setVisible(kind == "picture")
        self.file_btn.setVisible(kind == "file")
        self.text_edit.setVisible(kind == "text")
        self.voice_row.setVisible(kind == "voice")
        self.preview.setVisible(kind not in ("text", "voice"))

    def kind(self) -> str:
        """'picture', 'file', 'text' or 'voice'."""
        return self.content.currentData()

    def _has_source(self) -> bool:
        kind = self.kind()
        if kind == "file":
            return self.file_path is not None
        if kind == "text":
            return bool(self.text_edit.toPlainText().strip())
        if kind == "voice":
            return self.voice_data is not None
        return bool(self.image_path)

    def _choose_file(self) -> None:
        path, _ = QFileDialog.getOpenFileName(self, "File to send", str(self.file_path or ""),
                                              "Any file (*)")
        if path:
            self.load_file(Path(path))

    def load_file(self, path: Path) -> None:
        self.file_path = path
        self.content.setCurrentIndex(self.content.findData("file"))
        self._settings_changed()

    def set_text(self, message: str) -> None:
        self.content.setCurrentIndex(self.content.findData("text"))
        self.text_edit.setPlainText(message)

    def _file_source(self) -> tuple[bytes, str, bool, bool]:
        """(content, name, is text, is voice) of the file / message to send."""
        if self.kind() == "text":
            return self.text_edit.toPlainText().encode("utf-8"), filedata.TEXT_NAME, True, False
        if self.kind() == "voice":
            return self.voice_data, self.voice_name, False, True
        return self.file_path.read_bytes(), self.file_path.name, False, False

    # --- voice message --------------------------------------------------------
    def _toggle_voice_recording(self) -> None:
        if self.voice_recorder.active:
            self.voice_recorder.stop()
            self.voice_rec_btn.setText("Record")
            if self._voice_chunks:
                self.set_voice(np.concatenate(self._voice_chunks).astype(np.float64), 48000)
            return
        self._voice_chunks.clear()
        self.content.setCurrentIndex(self.content.findData("voice"))
        self.voice_recorder.start()          # the default input device
        self.voice_rec_btn.setText("Stop recording")
        self.image_info.setText("recording... press Stop recording when done")

    def _choose_voice_file(self) -> None:
        path, _ = QFileDialog.getOpenFileName(self, "Audio to send as a voice message", "",
                                              "Audio (*.wav *.mp3 *.m4a *.ogg *.opus *.flac);;Any (*)")
        if path:
            self.set_voice(audio_io.load_recording(path)[0], 48000)

    def set_voice(self, audio: np.ndarray, rate: int) -> None:
        """Audio -> the voice message to send (Ogg/Opus, voice.encode)."""
        self.voice_data = voice.encode(audio, rate)
        self.voice_seconds = len(audio) / rate
        self.voice_name = filedata.voice_name()
        self.voice_play_btn.setEnabled(True)
        self.content.setCurrentIndex(self.content.findData("voice"))
        self._settings_changed()

    def _play_voice(self) -> None:
        if self.voice_data is not None:
            self.player.play(voice.decode(self.voice_data, 48000), 48000,
                             self.device.currentData(), "both")

    # --- picture and settings ---------------------------------------------------
    def _choose_image(self) -> None:
        path, _ = QFileDialog.getOpenFileName(self, "Picture", str(self.image_path or ""),
                                              "Images (*.png *.jpg *.jpeg *.webp *.bmp *.gif)")
        if path:
            self.load_image(Path(path))

    def load_image(self, path: Path) -> None:
        self.image_path = path
        self._settings_changed()

    def params(self) -> pipeline.ProtocolParams:
        fec = self.fec.currentData()
        return pipeline.ProtocolParams(
            modem=modem_mod.with_band(self.modem.currentData(), self.band()),
            rs_parity=self.rs_parity.value() if fec == "rs" else 0,
            interleave_depth=self.depth.value(),
            repair_fraction=None if self.repair.value() < 0 else self.repair.value() / 100,
            fm_emphasis_comp=self.fm_comp.isChecked(),
            # the lead-in is for radios: not for the ultra / analog modems
            lead_in_s=(0.0 if self.modem.currentData().startswith("ultra-")
                       or self.modem.currentData().endswith("-analog")
                       else self.lead_in.currentData()),
            fec=fec)

    def _settings_changed(self) -> None:
        self._update_enabled()
        p = self.params()
        m = get_modem(p.modem)
        if analog.is_analog(p.modem):
            self.modem_info.setText(f"{m.description}<br>No FEC, no packets: the quality setting is "
                                    "the % of the picture's detail sent (airtime grows with it)")
            self._mark_stale()
            if self._has_source():
                self.preview_timer.start()
            return
        self.modem_info.setText(f"{m.description}<br>FEC by default: {pipeline.default_fec(p.modem)}"
                                + (", fast header" if p.fast_header else ", robust header")
                                + f"; depth by default: {pipeline.default_depth(p.modem, p.fec)}"
                                + f", repair {pipeline.default_repair(p.modem):.0%}"
                                + (f"<br><i>{pipeline.modem_hint(p.modem)}</i>"
                                   if pipeline.modem_hint(p.modem) else ""))
        self._mark_stale()
        if self._has_source():
            self.preview_timer.start()

    def _encode_args(self):
        # encrypted / signed: always one WebP (the preview then shows what is really sent)
        one = self.passphrase_value() is not None or (self.sign.isChecked() and self.sign.isEnabled())
        mode = "whole" if one else self.mode.currentText()
        grid = (self.cols.value(), self.rows.value()) if mode != "whole" else None
        return (self.image_path, mode, (self.width_.value(), self.height_.value()),
                self.quality.value(), grid, self.grey.isChecked())

    def _start_preview(self) -> None:
        """Encode the picture only (no signal) in the background and show it."""
        self.preview_id += 1
        job_id, (path, mode, size, quality, grid, grey) = self.preview_id, self._encode_args()
        modem = self.modem.currentData()
        if self.kind() != "picture":
            params, source, voice_s = self.params(), self._file_source(), self.voice_seconds

            def encode():
                data, name, text, is_voice = source
                layout, objects = filedata.encode(data, name, params, text, check_limit=False,
                                                  voice=is_voice)
                return job_id, layout, objects, _file_note(data, name, text, objects, params,
                                                           voice_s if is_voice else None)

            job = Job(encode)
            job.done.connect(self._preview_done)
            job.failed.connect(self._preview_failed)
            self._preview_job = job
            job.start()
            return

        def encode():
            if analog.is_analog(modem):
                return job_id, *analog.preview(path, size, grey, quality, modem)
            return job_id, *image_codec.encode_layers(path, mode, size, quality, grid, grey=grey), ""

        # Results through METHODS of this widget: Qt then runs them in the GUI
        # thread. A nested function or lambda would run in the worker thread, and
        # touching widgets from there aborts the program (found 2026-11-25).
        job = Job(encode)
        job.done.connect(self._preview_done)
        job.failed.connect(self._preview_failed)
        self._preview_job = job
        job.start()

    def _preview_done(self, result) -> None:
        job_id, layout, objects, note = result
        if job_id == self.preview_id and self.signal is None:   # not replaced meanwhile
            self.layout_info, self.objects, self.analog_note = layout, objects, note
            self._show_preview()

    def _preview_failed(self, msg: str) -> None:
        self.image_info.setText(f"<b>Cannot encode:</b> {msg}")

    def _mark_stale(self) -> None:
        """Settings changed: the built signal no longer matches them."""
        self.build_id += 1                         # a build still running is now outdated
        self.signal = None
        self.play_btn.setText("Build signal")
        self.play_btn.setEnabled(self._has_source() and not self.player.active)
        self.more_btn.setEnabled(False)
        self.save_btn.setEnabled(False)
        if self._has_source():
            self.plan_info.setText("<i>Settings changed: press <b>Build signal</b> "
                                   "(nothing is rebuilt until then).</i>")

    def _show_preview(self) -> None:
        """The picture as the receiver will see it (decoded from what is sent)."""
        lay = self.layout_info
        if filedata.is_file(lay):
            if self.kind() != "picture":           # an encrypted picture keeps its preview
                self.preview.setPixmap(QPixmap())
                self.preview.setText(self.analog_note.split("<br>")[0])
            self.image_info.setText(self.analog_note)
            return
        composed = image_codec.compose(lay, dict(enumerate(self.objects)))
        if composed is not None:
            buf = io.BytesIO()
            composed.image.save(buf, "PNG")
            pix = QPixmap()
            pix.loadFromData(buf.getvalue())
            self.preview.setPixmap(pix.scaled(PREVIEW_W - 2, PREVIEW_H - 2, Qt.KeepAspectRatio,
                                              Qt.SmoothTransformation))
        sizes = ", ".join(f"{object_label(lay, o)} {len(b)} B" for o, b in enumerate(self.objects))
        try:
            from PIL import Image, ImageOps
            with Image.open(self.image_path) as im:
                ow, oh = ImageOps.exif_transpose(im).size
            original = f"original {ow}x{oh} px -> "
        except OSError:
            original = ""
        what = (self.analog_note if getattr(self, "analog_note", "")
                else f"{sum(map(len, self.objects))} bytes ({sizes})")
        self.image_info.setText(f"<b>{self.image_path.name}</b>: {original}"
                                f"<b>sent {lay.width}x{lay.height} px</b>, {what}")

    # --- building the signal (background) ------------------------------------------
    def signer(self) -> "signing.Signer | None":
        """Your key when Sign is on (and the modem is digital), else None."""
        if not self.sign.isChecked() or analog.is_analog(self.modem.currentData() or ""):
            return None
        try:
            return signing.Signer.load()
        except (OSError, ValueError):
            return None

    def _show_key(self) -> None:
        try:
            s = signing.Signer.load()
        except (OSError, ValueError):
            self.sign.setText("Sign (no key yet)")
            self.sign.setEnabled(False)
            self.sign.setChecked(False)
            self.key_btn.setText("Make key...")
            return
        self.sign.setEnabled(True)
        self.sign.setText(f"Sign as {s.callsign}")
        self.key_btn.setText("My key...")
        self.key_btn.setToolTip(f"fingerprint {signing.fingerprint(s.public_key)}")

    def _make_key(self) -> None:
        from PySide6.QtWidgets import QInputDialog, QMessageBox
        try:
            s = signing.Signer.load()
        except (OSError, ValueError):
            s = None
        if s is not None:                   # show it, to share
            box = QMessageBox(QMessageBox.Information, "My signing key",
                              f"Callsign: {s.callsign}\nFingerprint: {signing.fingerprint(s.public_key)}"
                              f"\n\nShare this line (the receiver adds it as a trusted key):\n\n"
                              f"{s.line()}", parent=self)
            box.setTextInteractionFlags(Qt.TextSelectableByMouse)
            box.exec()
            return
        call, ok = QInputDialog.getText(self, "Make a signing key", "Your callsign:")
        if not ok or not call.strip():
            return
        try:
            s = signing.Signer.new(call)
        except ValueError as e:
            QMessageBox.warning(self, "Make a signing key", str(e))
            return
        path = s.save()
        QMessageBox.information(self, "Make a signing key",
                                f"Key made for {s.callsign} ({path}: keep it secret).\n"
                                f"Fingerprint {signing.fingerprint(s.public_key)}")
        self._show_key()
        self.sign.setChecked(True)

    def passphrase_value(self) -> str | None:
        """The passphrase when encryption is on (and possible), else None."""
        on = self.encrypt.isChecked() and not analog.is_analog(self.modem.currentData() or "")
        return self.passphrase.text() if on else None

    def build(self) -> None:
        """Encode the picture and build the signal in the background."""
        if not self._has_source():
            return
        pw = self.passphrase_value()
        if pw == "":
            self.plan_info.setText("<b>Encryption is on:</b> enter a passphrase first.")
            return
        signer = self.signer()
        self.build_id += 1
        job_id, params = self.build_id, self.params()
        path, mode, size, quality, grid, grey = self._encode_args()
        self.play_btn.setEnabled(False)
        self.play_btn.setText("Building...")
        self.plan_info.setText("encoding the picture and building the signal...")

        if self.kind() != "picture":
            source, voice_s = self._file_source(), self.voice_seconds

            def build():
                if analog.is_analog(params.modem):
                    raise ValueError("the analog modems carry pictures only")
                data, name, text, is_voice = source
                layout, objects = filedata.encode(data, name, params, text,   # size limit
                                                  voice=is_voice, passphrase=pw, signer=signer)
                timeline = []
                sig = pipeline.transmit_objects(objects, layout, codec=packets.CODEC_FILE,
                                                params=params, timeline=timeline)
                return (job_id, params, sig, timeline, layout, objects,
                        _file_note(data, name, text, objects, params,
                                   voice_s if is_voice else None))

            job = Job(build)
            job.done.connect(self._build_done)
            job.failed.connect(self._build_failed)
            self._job = job
            job.start()
            return

        def build():
            if analog.is_analog(params.modem):
                sig, layout, pic = analog.transmit(path, size, grey, quality, params)
                note = analog.preview(path, size, grey, quality, params.modem)[2]
                return job_id, params, sig, [], layout, [analog.picture_png(pic)], note
            if pw or signer:
                # Sealed / signed: one WebP, sent as a file (filedata.encode_image).
                _, webp = image_codec.encode_layers(path, "whole", size, quality, None, grey=grey)
                layout, objects = filedata.encode_image(webp[0], params, passphrase=pw,
                                                        signer=signer)
                timeline = []
                sig = pipeline.transmit_objects(objects, layout, codec=packets.CODEC_FILE,
                                                params=params, timeline=timeline)
                what = " + ".join(w for w, on in (("Encrypted", pw), ("signed", signer)) if on)
                note = (f"<b>{what} picture</b>: WebP {len(webp[0])} B, on air "
                        f"{sum(map(len, objects))} B (one WebP sent as a file)")
                return job_id, params, sig, timeline, layout, objects, note
            layout, objects = image_codec.encode_layers(path, mode, size, quality, grid, grey=grey)
            timeline = []
            sig = pipeline.transmit_objects(objects, layout, params=params, timeline=timeline)
            return job_id, params, sig, timeline, layout, objects, ""

        job = Job(build)
        job.done.connect(self._build_done)
        job.failed.connect(self._build_failed)
        self._job = job          # keep a reference, or Python may delete it mid-way
        job.start()

    def _build_failed(self, msg: str) -> None:
        self.plan_info.setText(f"<b>Cannot build:</b> {msg}")
        self.play_btn.setText("Build signal")
        self.play_btn.setEnabled(True)

    def _build_done(self, result) -> None:
        job_id, params, sig, timeline, layout, objects, note = result
        if job_id != self.build_id:
            return               # settings changed meanwhile: this build is outdated
        self.layout_info, self.objects, self.analog_note = layout, objects, note
        self._show_preview()
        self.signal, self.timeline, self.built_params = sig, timeline, params
        is_file = filedata.is_file(layout)
        self.built_codec = packets.CODEC_FILE if is_file else packets.CODEC_WEBP
        note = "" if is_file else note          # a file has packets: the normal plan below
        self.play_btn.setText("Transmit")
        self.play_btn.setEnabled(not self.player.active)
        self.more_btn.setEnabled(not self.player.active and not note)   # no packets in analog
        self.save_btn.setEnabled(True)
        if note:
            self.packet_map.set_rows([])
            self.plan_info.setText(f"<b>Airtime {len(sig) / params.sample_rate:.1f} s</b><br>{note}<br>"
                                   f"{get_modem(params.modem).description}")
            self.time_label.setText(f"0.0 / {len(sig) / params.sample_rate:.1f} s")
            return
        self.more_round = 0
        fs = params.sample_rate
        # Rows of the packet map: K and the number sent, per object
        k_of, n_of = {}, {}
        info = {}
        for b in timeline:
            for obj, esi in b.packets:
                k_of[obj] = b.n_source[obj]
                n_of[obj] = max(n_of.get(obj, 0), esi + 1)
                info[(obj, esi)] = (f"block {b.block}, segment {b.segment}, {b.modem}\n"
                                    f"on air {b.start / fs:.2f}-{b.end / fs:.2f} s")
        rows = [(o, object_label(self.layout_info, o), k_of[o], n_of[o]) for o in sorted(k_of)]
        self.packet_map.set_rows(rows)
        self.packet_map.set_state({}, info)
        n_seg = timeline[-1].segment + 1 if timeline else 0
        k_total, n_total = sum(k_of.values()), sum(n_of.values())
        payload = sum(map(len, self.objects))
        airtime = len(sig) / fs
        # Hybrid: the preview is its own part, sent with a more robust modem.
        part_modems = []
        for b in timeline:
            if not part_modems or part_modems[-1][1] != b.modem:
                part_modems.append((object_label(self.layout_info, b.packets[0][0]), b.modem))
        parts = ("<br>parts: " + ", then ".join(f"{m} ({lbl}...)" for lbl, m in part_modems)
                 if len(part_modems) > 1 else "")
        self.plan_info.setText(
            f"<b>Airtime {airtime:.1f} s</b> ({payload * 8 / airtime:.0f} bit/s of "
            f"{'content' if is_file else 'picture'}){parts}<br>"
            f"{params.label()}<br>"
            f"{n_seg} segment(s), {len(timeline)} blocks, {n_total} packets "
            f"({k_total} source + {n_total - k_total} repair), {params.packet_size} B each "
            f"({ldpc.rate_name(params.ldpc_k) if params.is_ldpc else 'RS'})")
        self.time_label.setText(f"0.0 / {airtime:.1f} s")

    # --- playback ------------------------------------------------------------------
    def _play(self) -> None:
        if self.signal is None:
            self.build()                           # first press: build; the next one transmits
            return
        self._start_playing(self.signal, self.timeline, self.beacon.isChecked())

    def _start_playing(self, signal, timeline, loop: bool) -> None:
        try:
            self.player.play(signal, self.built_params.sample_rate, self.device.currentData(),
                             self.speaker.currentText(), self.level.value() / 100, loop=loop)
        except Exception as e:
            QMessageBox.warning(self, "Audio output", f"Cannot play on this device:\n{e}")
            return
        self.playing_signal, self.playing_timeline = signal, timeline
        self.play_btn.setEnabled(False)
        self.more_btn.setEnabled(False)
        self.stop_btn.setEnabled(True)
        self.tick.start()

    def _send_more(self) -> None:
        """Build "send more" round n+1 in the background, then play it once."""
        if self.signal is None:
            return
        rnd, params = self.more_round + 1, self.built_params
        objects, layout, codec = list(self.objects), self.layout_info, self.built_codec
        self.more_btn.setEnabled(False)
        self.plan_info.setText(self.plan_info.text().split("<br><i>Send more")[0]
                               + f"<br><i>Send more round {rnd}: building...</i>")

        def build():
            return rnd, pipeline.transmit_objects(objects, layout, codec=codec, params=params,
                                                  more=rnd)

        job = Job(build)
        job.done.connect(self._more_done)          # methods: run in the GUI thread
        job.failed.connect(self._more_failed)
        self._more_job = job
        job.start()

    def _more_done(self, result) -> None:
        rnd, sig = result
        self.more_round = rnd
        self.plan_info.setText(self.plan_info.text().split("<br><i>Send more")[0]
                               + f"<br><i>Send more round {rnd}: "
                               f"{len(sig) / self.built_params.sample_rate:.1f} s"
                               f" of new packets ({pipeline.MORE_FRACTION:.0%} of K)</i>")
        self._start_playing(sig, [], False)

    def _more_failed(self, msg: str) -> None:
        self.plan_info.setText(f"<b>Error:</b> {msg}")
        self.more_btn.setEnabled(True)

    def _stop(self) -> None:
        self.player.stop()

    def _on_tick(self) -> None:
        fs = self.built_params.sample_rate
        pos = self.player.pos % max(self.player.period, 1) if self.player.loop else self.player.pos
        state = {}
        for b in self.playing_timeline:
            s = "sent" if b.end <= pos else "on_air" if b.start <= pos else None
            if s is None:
                break            # the timeline is in time order
            for pk in b.packets:
                state[pk] = s
        if self.playing_timeline:
            self.packet_map.set_state(state)
        total = len(self.playing_signal)
        self.progress.setValue(int(1000 * min(pos, total) / total))
        repeat = (f"  (repeat {self.player.pos // self.player.period + 1})"
                  if self.player.loop else "")
        self.time_label.setText(f"{min(pos, total) / fs:.1f} / {total / fs:.1f} s{repeat}")
        if not self.player.active:
            self.tick.stop()
            self.play_btn.setEnabled(self._has_source())
            self.more_btn.setEnabled(self.signal is not None)
            self.stop_btn.setEnabled(False)

    def _save(self) -> None:
        if self.signal is None:
            return
        path, _ = QFileDialog.getSaveFileName(self, "Save WAV", "transmission.wav", "WAV (*.wav)")
        if path:
            # The level slider applies here too, so the file sounds like the playback.
            audio_io.write_wav(path, np.clip(self.signal * self.level.value() / 100, -1, 1),
                               self.built_params.sample_rate, self.speaker.currentText())

    def shutdown(self) -> None:
        self.player.stop()
        self.voice_recorder.stop()
