"""The "Receive" tab (step 2: from a recording; live input comes next).

The receiver (pipeline.receive) runs in a background thread and reports what it
finds as it goes (its `events`): every preamble with its header, the picture's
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
import time
from pathlib import Path

from PySide6.QtCore import Qt
from PySide6.QtGui import QPixmap
from PySide6.QtWidgets import (QFileDialog, QGroupBox, QHBoxLayout, QHeaderView, QLabel,
                               QMessageBox, QPushButton, QScrollArea, QTableWidget,
                               QTableWidgetItem, QVBoxLayout, QWidget)

from imgsound import audio_io, image_codec, pipeline

from .packet_map import PacketMap
from .tx_tab import object_label
from .workers import Job

PICTURE_W, PICTURE_H = 480, 360
FS = 48000


class RxTab(QWidget):
    def __init__(self, parent=None):
        super().__init__(parent)
        self.layout_info = None
        self.objects: dict[int, bytes] = {}     # complete objects so far
        self.rows: dict[int, list] = {}         # obj -> [k, highest esi + 1]
        self.received: dict = {}                # (obj, esi) -> "sent" (= received)
        self.failed_blocks: dict[int, int] = {}
        self.n_packets = 0                      # codewords decoded (repeats included)
        self.result = None
        self._build_ui()

    def _build_ui(self) -> None:
        self.open_btn = QPushButton("Open recording...")
        self.open_btn.clicked.connect(self._choose_file)
        self.listen_btn = QPushButton("Listen (microphone / USB): next step", enabled=False)
        self.save_btn = QPushButton("Save picture...", enabled=False)
        self.save_btn.clicked.connect(self._save_picture)
        self.file_label = QLabel("no recording")
        top = QHBoxLayout()
        for w in (self.open_btn, self.listen_btn, self.save_btn):
            top.addWidget(w)
        top.addWidget(self.file_label, 1)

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
        map_box = QGroupBox("Packets received (colour: received, lighter: repair packets; "
                            "any K of a row complete it)")
        QVBoxLayout(map_box).addWidget(scroll)

        main = QVBoxLayout(self)
        main.addLayout(top)
        main.addLayout(middle, 0)
        main.addWidget(map_box, 1)

    # --- decoding a recording ------------------------------------------------------
    def _choose_file(self) -> None:
        path, _ = QFileDialog.getOpenFileName(
            self, "Recording", "", "Audio (*.wav *.m4a *.mp3 *.ogg *.aac *.flac);;All files (*)")
        if path:
            self.decode_file(Path(path))

    def _reset(self) -> None:
        self.layout_info, self.objects, self.rows, self.received = None, {}, {}, {}
        self.failed_blocks, self.result = {}, None
        self.n_packets = 0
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
            return pipeline.receive(x, events=lambda kind, **d: job.report((kind, d)))

        job = Job(work)
        job.progress.connect(self._on_event)
        job.done.connect(self._on_done)
        job.failed.connect(self._on_failed)
        self._job = job
        job.start()

    # --- events (arrive in the GUI thread) -------------------------------------------
    def _on_event(self, item) -> None:
        kind, d = item
        if kind == "loaded":
            self.file_label.setText(f"{self.file_label.text().split(':')[0]}: "
                                    f"{d['seconds']:.1f} s, recorded at {d['rate']} Hz; decoding...")
        elif kind == "preamble":
            self._add_preamble(d["sync"], d["header"])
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
        elif kind == "object":
            self.objects[d["obj"]] = d["data"]
            self._show_picture()
            self._update_counters()

    def _add_preamble(self, s, h) -> None:
        r = self.table.rowCount()
        self.table.insertRow(r)
        blip = {True: "down (fast header)", False: "up (robust header)", None: "unclear"}[s.fast_header]
        if h is None:
            header = "not decoded"
            seg = ""
        else:
            header = f"{h.modem}, {h.fec}, depth {h.depth}"
            seg = f"blocks {h.first_block}-{h.first_block + h.n_blocks - 1}"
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

    def _show_picture(self) -> None:
        if self.layout_info is None:
            return
        composed = image_codec.compose(self.layout_info, self.objects)
        if composed is None:
            return
        self._image = composed.image
        buf = io.BytesIO()
        composed.image.save(buf, "PNG")
        pix = QPixmap()
        pix.loadFromData(buf.getvalue())
        self.picture.setPixmap(pix.scaled(PICTURE_W - 2, PICTURE_H - 2, Qt.KeepAspectRatio,
                                          Qt.SmoothTransformation))
        self.save_btn.setEnabled(True)

    # --- end ----------------------------------------------------------------------
    def _on_done(self, r) -> None:
        self.open_btn.setEnabled(True)
        self.result = r
        secs = time.time() - self._t0
        name = self.file_label.text().split(":")[0]
        self.file_label.setText(f"{name}: decoded in {secs:.1f} s")
        objects = {o: d for o, d in r.objects.items() if d is not None}
        if objects:
            self.objects.update(objects)
            self._show_picture()
        n = r.layout.n_objects
        state = "<b>picture complete</b>" if len(objects) == n else f"<b>{len(objects)} of {n} parts</b>"
        self.summary.setText(
            f"{state}; {r.modem}, {r.fec}, depth {r.interleave_depth}<br>"
            f"{r.syncs_found} preambles, {r.headers_ok} headers, codewords "
            f"{r.codewords_total - r.codewords_failed}/{r.codewords_total}, "
            f"frequency offset {r.freq_offset_hz:+.2f} Hz")

    def _on_failed(self, msg: str) -> None:
        self.open_btn.setEnabled(True)
        name = self.file_label.text().split(":")[0]
        self.file_label.setText(f"{name}: nothing decoded")
        self.picture.setText("no picture")
        self.summary.setText(f"<b>Nothing received:</b> {msg.splitlines()[0]}")

    def _save_picture(self) -> None:
        path, _ = QFileDialog.getSaveFileName(self, "Save picture", "received.png", "PNG (*.png)")
        if path:
            try:
                self._image.save(path)
            except OSError as e:
                QMessageBox.warning(self, "Save picture", str(e))
