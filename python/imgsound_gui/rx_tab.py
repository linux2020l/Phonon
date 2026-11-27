"""The "Receive" tab: listen live (microphone / USB input) or open a recording.

Live: the sound card delivers 100 ms blocks in its own thread (audio.Recorder);
they go into a queue, and a worker thread feeds them to a
stream.StreamReceiver, which decodes while the transmission plays and goes on
listening afterwards (one "done" per picture). A recording: pipeline.receive
on the whole file. Both run in a background thread and report what they find
as it happens (their `events`): every preamble with its header, the picture's
layout, every packet, every codeword it could not decode, and every object
(picture / tile / preview) the moment it is complete. The tab shows them live:

    preambles table   where, how clearly, frequency offset, header kind, header
    packet map        one row per object; filled = received (any K of a row
                      are enough); failed codewords are counted per block,
                      since a codeword that does not decode has no readable
                      object / packet number
    picture           rebuilt from whatever objects are complete so far
                      (hybrid: the blurry preview first, then the picture)
"""

import io
import queue
import threading
import time
from pathlib import Path

from PySide6.QtCore import QObject, Qt, QTimer, Signal
from PySide6.QtGui import QPixmap
from PySide6.QtWidgets import (QCheckBox, QLineEdit, QComboBox, QFileDialog, QGroupBox, QHBoxLayout, QHeaderView,
                               QLabel, QMessageBox, QProgressBar, QPushButton, QScrollArea,
                               QTableWidget, QTableWidgetItem, QVBoxLayout, QWidget)

from imgsound import audio_io, crypto, filedata, signing, image_codec, pipeline, rx_status, stream, voice

from .audio import Player, Recorder
from .packet_map import PacketMap
from .sync_status import SyncStatus
from .tx_tab import object_label
from .devices import DeviceChoice
from .workers import Job

PICTURE_W, PICTURE_H = 480, 360
FS = 48000
LIVE_DIR = Path(__file__).resolve().parents[2] / "out" / "live"   # saved live audio
# Received files and text messages are saved here at once (never opened or run;
# names cleaned, never overwriting: filedata.save).
RECEIVED_DIR = Path(__file__).resolve().parents[2] / "out" / "received"


class Listener(QObject):
    """Microphone -> queue -> StreamReceiver, in a worker thread; every event
    arrives in the GUI thread as the `event` signal ((kind, data))."""

    event = Signal(object)

    def __init__(self, memory: pipeline.RxMemory):
        super().__init__()
        self.memory = memory      # unfinished pictures, kept across Listen / Stop
        self.q: queue.Queue = queue.Queue()
        self.recorder = Recorder(self.q.put)        # audio thread: only a queue put
        self._stop = threading.Event()
        self._thread = None
        self.seconds = 0.0                          # audio heard so far
        self.wav = None                             # audio_io.WavWriter while saving

    def start(self, device, save_dir: Path | None = None) -> None:
        """save_dir: also write everything heard to a WAV file there (for
        replaying a live failure later); None = do not save."""
        self._stop.clear()
        self.seconds = 0.0
        self.rx = stream.StreamReceiver(events=lambda kind, **d: self.event.emit((kind, d)),
                                        memory=self.memory)
        self.wav = None
        if save_dir is not None:
            self.wav = audio_io.WavWriter(Path(save_dir) / time.strftime("live_%Y%m%d_%H%M%S.wav"), FS)
        self.recorder.start(device, FS)
        self._thread = threading.Thread(target=self._run, daemon=True)
        self._thread.start()

    def _run(self) -> None:
        while not self._stop.is_set() or not self.q.empty():
            try:
                x = self.q.get(timeout=0.2)
            except queue.Empty:
                continue
            self.seconds += len(x) / FS
            if self.wav is not None:
                self.wav.write(x)       # before decoding: saved even if the decoder fails
            try:
                self.rx.feed(x)
            except Exception as e:      # keep listening; show what went wrong
                self.event.emit(("error", {"message": repr(e)}))
        if self.wav is not None:
            self.wav.close()
        self.rx.flush()                 # finish a picture that was being received
        self.event.emit(("stopped", {}))

    def stop(self) -> None:
        self.recorder.stop()
        self._stop.set()


class RxTab(QWidget):
    def __init__(self, parent=None):
        super().__init__(parent)
        self.layout_info = None
        self.objects: dict[int, bytes] = {}     # complete objects so far
        self.rows: dict[int, list] = {}         # obj -> [k, highest esi + 1]
        self.received: dict = {}                # (obj, esi) -> "sent" (= received)
        self.failed_blocks: dict[int, int] = {}
        self.n_packets = 0                      # codewords decoded (repeats included)
        self.partial: dict = {}                 # obj -> (first bytes, length), parts not complete
        self._composed = None
        self.result = None
        self.file = None                         # filedata.FileData once a file is complete
        self.saved_path: Path | None = None      # where it was saved
        self.rx_status = rx_status.RxStatus()    # the lamps + SNR bar (sync_status)
        self._build_ui()

    def _build_ui(self) -> None:
        self.open_btn = QPushButton("Open recording...")
        self.open_btn.clicked.connect(self._choose_file)
        self.listen_btn = QPushButton("Listen")
        self.listen_btn.setCheckable(True)
        self.listen_btn.toggled.connect(self._listen_toggled)
        # Remembered between runs; Refresh finds a USB adapter plugged in later.
        self.input = DeviceChoice("input", busy=lambda: self.listen_btn.isChecked())
        self.level = QProgressBar(minimum=-60, maximum=0, value=-60, textVisible=False)
        self.level.setMaximumWidth(160)
        self.level.setToolTip("input peak level, -60 ... 0 dBFS")
        self.save_btn = QPushButton("Save picture...", enabled=False)
        self.save_btn.clicked.connect(self._save_picture)
        # A received voice message (filedata FLAG_VOICE): play it on the default output.
        self.voice_btn = QPushButton("Play voice message", visible=False)
        self.voice_btn.clicked.connect(self._play_voice)
        self.voice_player = Player()
        self.save_audio = QCheckBox("Save audio", checked=True)
        self.save_audio.setToolTip(f"while listening, write everything heard to {LIVE_DIR}\\live_*.wav")
        self.file_label = QLabel("not listening")
        top = QHBoxLayout()
        top.addWidget(self.listen_btn)
        top.addWidget(QLabel("Input"))
        top.addLayout(self.input.row, 1)
        top.addWidget(self.level)
        top.addWidget(self.save_audio)
        for w in (self.open_btn, self.save_btn, self.voice_btn):
            top.addWidget(w)
        top.addWidget(self.file_label, 2)
        # An encrypted file / picture (crypto.py): shown once its passphrase opens it.
        # The received objects stay, so a wrong passphrase can simply be retried.
        self.pass_edit = QLineEdit(echoMode=QLineEdit.Password, placeholderText="passphrase")
        self.pass_edit.returnPressed.connect(self._open_sealed)
        self.pass_btn = QPushButton("Open")
        self.pass_btn.clicked.connect(self._open_sealed)
        self.pass_box = QGroupBox("Encrypted", visible=False)
        pass_row = QHBoxLayout(self.pass_box)
        pass_row.addWidget(self.pass_edit, 1)
        pass_row.addWidget(self.pass_btn)
        # Pictures heard only partly (live or from files), by image_id: the next
        # transmission of the same picture completes them (pipeline.RxMemory).
        self.memory = pipeline.RxMemory()
        self.listener = Listener(self.memory)
        self.listener.event.connect(self._on_event)
        self.meter = QTimer(self, interval=100)
        self.meter.timeout.connect(self._show_level)

        self.picture = QLabel("the picture appears here as its parts arrive",
                              alignment=Qt.AlignCenter, wordWrap=True)
        self.picture.setFixedSize(PICTURE_W, PICTURE_H)
        self.picture.setStyleSheet("border: 1px solid palette(mid); background: palette(base);")
        self.summary = QLabel(wordWrap=True)
        self.summary.setMaximumWidth(PICTURE_W)
        self.summary.setTextInteractionFlags(Qt.TextSelectableByMouse)
        pic_box = QGroupBox("Picture")
        pv = QVBoxLayout(pic_box)
        pv.addWidget(self.picture)
        pv.addWidget(self.summary)
        pv.addStretch()

        self.table = QTableWidget(0, 6)
        self.table.setHorizontalHeaderLabels(["time, s", "score", "offset, Hz", "blip",
                                              "header", "segment"])
        self.table.horizontalHeader().setSectionResizeMode(QHeaderView.ResizeToContents)
        self.table.horizontalHeader().setStretchLastSection(True)
        self.table.verticalHeader().setVisible(False)
        self.counters = QLabel()
        status_box = QGroupBox("Preambles and headers found")
        sv = QVBoxLayout(status_box)
        sv.addWidget(self.table)
        sv.addWidget(self.counters)

        middle = QHBoxLayout()
        middle.addWidget(pic_box, 0)
        middle.addWidget(status_box, 1)

        self.packet_map = PacketMap()
        scroll = QScrollArea(widgetResizable=True)
        scroll.setWidget(self.packet_map)
        map_box = QGroupBox("Packets received")   # a long title would set the window's width
        mv = QVBoxLayout(map_box)
        mv.addWidget(QLabel("colour: received, lighter: repair packets; any K of a row "
                            "complete it", wordWrap=True))
        mv.addWidget(scroll)

        main = QVBoxLayout(self)
        main.addLayout(top)
        self.sync = SyncStatus()
        main.addWidget(self.sync)
        main.addWidget(self.pass_box)
        # Who signed it (signing.py): green trusted, amber unknown key, red otherwise.
        self.sig_label = QLabel(visible=False, wordWrap=True)
        self.sig_label.setTextInteractionFlags(Qt.TextSelectableByMouse)
        self.trust_btn = QPushButton("Trust this key", visible=False)
        self.trust_btn.clicked.connect(self._trust_signer)
        sig_row = QHBoxLayout()
        sig_row.addWidget(self.sig_label, 1)
        sig_row.addWidget(self.trust_btn)
        main.addLayout(sig_row)
        main.addLayout(middle, 0)
        main.addWidget(map_box, 1)

    # --- decoding a recording ------------------------------------------------------
    def _choose_file(self) -> None:
        path, _ = QFileDialog.getOpenFileName(
            self, "Recording", "", "Audio (*.wav *.m4a *.mp3 *.ogg *.aac *.flac);;All files (*)")
        if path:
            self.decode_file(Path(path))

    # --- listening ---------------------------------------------------------------------
    def _listen_toggled(self, on: bool) -> None:
        if on:
            self._reset()
            self.picture.setText("listening: the picture appears here as its parts arrive")
            try:
                self.listener.start(self.input.currentData(),
                                    LIVE_DIR if self.save_audio.isChecked() else None)
            except Exception as e:
                QMessageBox.warning(self, "Audio input", f"Cannot record from this device:\n{e}")
                self.listen_btn.setChecked(False)
                return
            self.listen_btn.setText("Stop listening")
            self.open_btn.setEnabled(False)
            self.input.setEnabled(False)
            self.save_audio.setEnabled(False)
            self.meter.start()
            self.file_label.setText("listening...")
        else:
            self.listener.stop()          # the worker finishes, then sends "stopped"
            self.listen_btn.setText("Listen")
            self.listen_btn.setEnabled(False)

    def _show_status(self) -> None:
        """The lamps + SNR bar: live with the input level and the pilot, else without."""
        live = self.listen_btn.isChecked() and getattr(self.listener, "rx", None) is not None
        self.sync.show_state(self.rx_status.lamps(
            self.listener.recorder.level_db if live else None,
            live and self.listener.rx.pilot_locked))

    def _show_level(self) -> None:
        self.level.setValue(int(max(-60, min(0, self.listener.recorder.level_db))))
        self._show_status()
        if self.listener.rx.receiving:
            self.file_label.setText(f"receiving... ({self.listener.seconds:.0f} s heard)")
        elif self.file_label.text().startswith(("listening", "receiving")):
            self.file_label.setText(f"listening... ({self.listener.seconds:.0f} s heard)")

    def _open_sealed(self) -> None:
        if self.layout_info is not None and filedata.is_file(self.layout_info):
            self._show_file()

    def _show_signature(self) -> None:
        sig = self.file.signature if self.file is not None else None
        if sig is None:
            self.sig_label.setVisible(False)
            self.trust_btn.setVisible(False)
            return
        status, text = signing.describe(sig)
        colour = {"trusted": "#080", "unknown": "#b60"}.get(status, "#c00")
        self.sig_label.setText(f"<b style='color:{colour}'>{text}</b>")
        self.sig_label.setVisible(True)
        self.trust_btn.setVisible(status == "unknown")

    def _trust_signer(self) -> None:
        sig = self.file.signature if self.file is not None else None
        if sig is not None and sig.valid:
            signing.KeyRing().trust(f"{sig.callsign} {signing.key_text(sig.public_key)}")
            self._show_signature()

    def _clear_file(self) -> None:
        self.file, self.saved_path = None, None
        self.pass_box.setVisible(False)
        self.sig_label.setVisible(False)
        self.trust_btn.setVisible(False)
        self.picture.setAlignment(Qt.AlignCenter)
        self.picture.setTextFormat(Qt.AutoText)
        self.picture.setTextInteractionFlags(Qt.NoTextInteraction)
        self.save_btn.setText("Save picture...")
        self.voice_btn.setVisible(False)

    def _play_voice(self) -> None:
        if self.file is not None and self.file.voice:
            self.voice_player.play(voice.decode(self.file.data, 48000), 48000)

    def _reset(self) -> None:
        self._clear_file()
        self.layout_info, self.objects, self.rows, self.received = None, {}, {}, {}
        self.partial = {}
        self.failed_blocks, self.result = {}, None
        self.n_packets = 0
        self.rx_status.reset()
        self._show_status()
        self.table.setRowCount(0)
        self.packet_map.set_rows([])
        self.picture.clear()
        self.picture.setText("decoding...")
        self.summary.setText("")
        self.save_btn.setEnabled(False)
        self._update_counters()

    def decode_file(self, path: Path) -> None:
        self._reset()
        self.file_label.setText(f"{path.name}: loading...")
        self.open_btn.setEnabled(False)
        self._t0 = time.time()

        def work():
            x, rate = audio_io.load_recording(path, FS)
            job.report(("loaded", {"seconds": len(x) / FS, "rate": rate}))
            return pipeline.receive(x, events=lambda kind, **d: job.report((kind, d)),
                                    memory=self.memory)

        job = Job(work)
        job.progress.connect(self._on_event)
        job.done.connect(self._on_done)
        job.failed.connect(self._on_failed)
        self._job = job
        job.start()

    # --- events (arrive in the GUI thread) -------------------------------------------
    def _on_event(self, item) -> None:
        kind, d = item
        self.rx_status.event(kind, **d)    # ignores what it does not know
        self._show_status()
        if kind == "layout" and self.listen_btn.isChecked() and (self.objects or self.partial or self.received):
            self._new_picture()           # live: the next picture starts
        if kind == "done":
            self._live_done(d["result"], d.get("reason", ""))
            return
        if kind == "stopped":
            self.meter.stop()
            self.level.setValue(-60)
            self.listen_btn.setEnabled(True)
            self.open_btn.setEnabled(True)
            self.input.setEnabled(True)
            self.save_audio.setEnabled(True)
            saved = (f"; audio saved: {self.listener.wav.path.name}"
                     if self.listener.wav is not None else "")
            self.file_label.setText(f"stopped after {self.listener.seconds:.0f} s{saved}")
            self.file_label.setToolTip(str(self.listener.wav.path) if self.listener.wav else "")
            return
        if kind == "error":
            self.summary.setText(f"<b>Receiver error:</b> {d['message']}")
            return
        if kind == "loaded":
            self.file_label.setText(f"{self.file_label.text().split(':')[0]}: "
                                    f"{d['seconds']:.1f} s, recorded at {d['rate']} Hz; decoding...")
        elif kind == "preamble":
            self._add_preamble(d["sync"], d["header"], d.get("newer"))
        elif kind == "layout":
            self.layout_info = d["layout"]
        elif kind == "packet":
            row = self.rows.setdefault(d["obj"], [d["k"], 0])
            row[1] = max(row[1], d["esi"] + 1)
            self.received[(d["obj"], d["esi"])] = "sent"
            self.n_packets += 1
            self._refresh_map()
        elif kind == "codeword_failed":
            self.failed_blocks[d["block"]] = self.failed_blocks.get(d["block"], 0) + 1
            self._update_counters()
        elif kind == "memory":                # packets kept from earlier transmissions
            for o, esi in d["known"]:
                row = self.rows.setdefault(o, [d["k"][o], 0])
                row[1] = max(row[1], esi + 1)
                self.received[(o, esi)] = "sent"
            self._refresh_map()
        elif kind == "partial":               # the top of a part, while it arrives
            if d["obj"] not in self.objects:
                self.partial[d["obj"]] = (d["data"], d["length"])
                self._show_picture()
        elif kind == "object":
            self.objects[d["obj"]] = d["data"]
            self._show_picture()
            self._update_counters()
        elif kind == "analog_progress":       # an analog picture growing (not complete yet)
            self.objects[d["obj"]] = d["data"]
            self._show_picture()

    def _add_preamble(self, s, h, newer=None) -> None:
        r = self.table.rowCount()
        self.table.insertRow(r)
        blip = {True: "down (fast header)", False: "up (robust header)", None: "unclear"}[s.fast_header]
        if h is None:
            header = (f"NEWER protocol (header v{newer}): update the program" if newer
                      else "not decoded")
            seg = ""
        else:
            header = f"{h.modem}, {h.fec}, depth {h.depth}"
            seg = pipeline.segment_label(h)
        for c, text in enumerate((f"{s.start / FS:.2f}", f"{s.score:.2f}",
                                  f"{s.freq_offset_hz:+.2f}", blip, header, seg)):
            self.table.setItem(r, c, QTableWidgetItem(text))

    def _refresh_map(self) -> None:
        lay = self.layout_info
        rows = [(o, object_label(lay, o) if lay else f"object {o}", k, n)
                for o, (k, n) in sorted(self.rows.items())]
        if rows != self.packet_map._rows:     # a new object or a longer row
            self.packet_map.set_rows(rows)
        self.packet_map.set_state(dict(self.received))
        self._update_counters()

    def _update_counters(self) -> None:
        got = self.n_packets
        bad = sum(self.failed_blocks.values())
        parts = ", ".join(f"{object_label(self.layout_info, o) if self.layout_info else o}: "
                          f"{sum(1 for (ob, _) in self.received if ob == o)}/{k}"
                          + (" complete" if o in self.objects else "")
                          for o, (k, _) in sorted(self.rows.items()))
        blocks = (", lost in blocks " + ", ".join(f"{b} ({n})" for b, n in sorted(self.failed_blocks.items()))
                  if self.failed_blocks else "")
        repeats = f" ({got - len(self.received)} repeats)" if got > len(self.received) else ""
        self.counters.setText(f"codewords: {got} decoded{repeats}, {bad} lost{blocks}<br>"
                              f"packets received / needed: {parts or '-'}")

    def _show_file(self) -> None:
        """A file / text message: what is known so far; complete -> saved at once."""
        lay = self.layout_info
        sealed = filedata.is_sealed(self.objects.get(0))
        try:
            f = (filedata.decode(lay, self.objects, self.pass_edit.text() or None)
                 if len(self.objects) == lay.n_objects else None)
        except (crypto.NeedPassphrase, crypto.WrongPassphrase) as e:
            if self.file is not None:
                return                            # opened already (passphrase edited since)
            self.picture.setPixmap(QPixmap())
            wrong = isinstance(e, crypto.WrongPassphrase)
            self.picture.setText("<b>Encrypted</b>: received complete. "
                                 + ("<b style='color:#c00'>Wrong passphrase</b> (or the data was "
                                    "changed): try again." if wrong else
                                    "Enter the passphrase and press Open."))
            self.pass_box.setVisible(True)
            self.pass_edit.setFocus()
            return
        except filedata.BadFile as e:               # damaged, hostile or a newer format
            self.picture.setPixmap(QPixmap())
            self.picture.setText(f"<b>Received, but it cannot be opened:</b> {e}")
            return
        if f is not None and self.file is not None and self.file.data == f.data:
            return                                # shown and saved already
        self.picture.setPixmap(QPixmap())
        if f is None:
            info = filedata.peek(self.objects[0]) if 0 in self.objects else None
            what = (f"{'text message' if info[2] else info[0]}, {filedata.describe_size(info[1])}"
                    if info else "an encrypted file" if sealed else "a file")
            self.picture.setText(f"receiving {what}: {len(self.objects)} of {lay.n_objects} "
                                 "part(s) complete")
            return
        self.file = f
        self.pass_box.setVisible(False)
        self._show_signature()
        self.saved_path = filedata.save(RECEIVED_DIR, f)
        state = "" if f.crc_ok else "<br><b style='color:#c00'>CRC MISMATCH: damaged</b>"
        if f.image:
            # An encrypted / signed picture (filedata FLAG_IMAGE): shown like a picture.
            from PIL import Image
            self._image = Image.open(io.BytesIO(f.data))
            buf = io.BytesIO()
            self._image.save(buf, "PNG")
            pix = QPixmap()
            pix.loadFromData(buf.getvalue())
            self.picture.setPixmap(pix.scaled(PICTURE_W - 2, PICTURE_H - 2, Qt.KeepAspectRatio,
                                              Qt.SmoothTransformation))
            self.save_btn.setText("Save picture...")
            self.save_btn.setEnabled(True)
            return
        if f.text:
            self.picture.setAlignment(Qt.AlignLeft | Qt.AlignTop)
            self.picture.setTextFormat(Qt.PlainText)
            self.picture.setText(f.message)       # plain text, shown as it is
            self.picture.setTextInteractionFlags(Qt.TextSelectableByMouse)   # copy it
        else:
            self.picture.setTextFormat(Qt.RichText)
            what = "Voice message: " if f.voice else ""
            self.picture.setText(f"{what}<b>{f.name}</b><br>{filedata.describe_size(len(f.data))}"
                                 f"{state}<br>saved to {self.saved_path}")
        self.save_btn.setText("Save file as...")
        self.save_btn.setEnabled(True)
        self.voice_btn.setVisible(f.voice)

    def _show_picture(self) -> None:
        if self.layout_info is None:
            return
        if filedata.is_file(self.layout_info):
            self._show_file()
            return
        composed = image_codec.compose(self.layout_info, self.objects, self.partial)
        if composed is None:
            return
        self._composed = composed
        self._image = composed.image
        buf = io.BytesIO()
        composed.image.save(buf, "PNG")
        pix = QPixmap()
        pix.loadFromData(buf.getvalue())
        self.picture.setPixmap(pix.scaled(PICTURE_W - 2, PICTURE_H - 2, Qt.KeepAspectRatio,
                                          Qt.SmoothTransformation))
        self.save_btn.setEnabled(True)

    def _new_picture(self) -> None:
        """Clear map and picture for the next transmission (the table stays)."""
        self._clear_file()
        self.layout_info, self.objects, self.rows, self.received = None, {}, {}, {}
        self.partial = {}
        self.failed_blocks, self.n_packets = {}, 0
        self.packet_map.set_rows([])
        self.picture.clear()
        self.summary.setText("")

    def _live_done(self, r, reason: str) -> None:
        if r is None:
            self.summary.setText(f"<b>Transmission lost:</b> {reason}; listening again")
            return
        self.result = r
        self._show_result(r)
        self.summary.setText(self.summary.text() + "<br>listening for the next picture...")

    # --- end ----------------------------------------------------------------------
    def _on_done(self, r) -> None:
        self.open_btn.setEnabled(True)
        self.result = r
        self.rx_status.event("done", result=r)     # a file: no "done" event of its own
        self._show_status()
        secs = time.time() - self._t0
        name = self.file_label.text().split(":")[0]
        self.file_label.setText(f"{name}: decoded in {secs:.1f} s")
        self._show_result(r)

    def _show_result(self, r) -> None:
        objects = {o: d for o, d in r.objects.items() if d is not None}
        is_file = filedata.is_file(r.layout)
        self.partial = {} if is_file else {o: p for o, p in r.partial.items() if o not in objects}
        self._composed = None
        if is_file:
            self.layout_info = r.layout
        if objects or self.partial:
            self.objects.update(objects)
            self._show_picture()
        n = r.layout.n_objects
        done = ("message" if self.file and self.file.text else "file") if is_file else "picture"
        state = f"<b>{done} complete</b>" if len(objects) == n else f"<b>{len(objects)} of {n} parts</b>"
        if self._composed is not None and self._composed.partial:
            state += (f" + the top of a part received only partly "
                      f"({self._composed.coverage:.0%} of the picture exact)")
        self.summary.setText(
            f"{state}; {r.modem}, {r.fec}, depth {r.interleave_depth}<br>"
            f"{r.syncs_found} preambles, {r.headers_ok} headers, codewords "
            f"{r.codewords_total - r.codewords_failed}/{r.codewords_total}, "
            f"frequency offset {r.freq_offset_hz:+.2f} Hz"
            + (f"<br>analog picture, carrier SNR {r.analog_snr_db:.1f} dB" if r.analog_snr_db is not None else "")
            + (f"<br>{r.earlier_packets} packets kept from an earlier transmission"
               if r.earlier_packets else "")
            + ("" if len(objects) == n else
               "<br><i>Kept: the next transmission of this picture (sent again, "
               "Send more, a beacon) adds what is missing.</i>"))

    def _on_failed(self, msg: str) -> None:
        self.open_btn.setEnabled(True)
        self.rx_status.event("done", result=None)
        self._show_status()
        name = self.file_label.text().split(":")[0]
        self.file_label.setText(f"{name}: nothing decoded")
        self.picture.setText("no picture")
        self.summary.setText(f"<b>Nothing received:</b> {msg.splitlines()[0]}")

    def shutdown(self) -> None:
        self.listener.stop()
        self.voice_player.stop()

    def _save_picture(self) -> None:
        if self.file is not None:                 # a received file: save a copy where wanted
            path, _ = QFileDialog.getSaveFileName(self, "Save file", self.file.name, "Any file (*)")
            if path:
                try:
                    Path(path).write_bytes(self.file.data)
                except OSError as e:
                    QMessageBox.warning(self, "Save file", str(e))
            return
        path, _ = QFileDialog.getSaveFileName(self, "Save picture", "received.png", "PNG (*.png)")
        if path:
            try:
                self._image.save(path)
            except OSError as e:
                QMessageBox.warning(self, "Save picture", str(e))
