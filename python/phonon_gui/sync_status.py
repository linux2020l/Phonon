"""The receiver's status row (phonon/rx_status.py): six lamps and an SNR bar with the
mark the transmission's modulation needs. Display only; the state lives in RxStatus."""
from PySide6.QtCore import QRectF, Qt
from PySide6.QtGui import QColor, QPainter, QPen
from PySide6.QtWidgets import QHBoxLayout, QLabel, QSizePolicy, QVBoxLayout, QWidget

from phonon import rx_status

COLOURS = {"off": "#9e9e9e", "ok": "#2e7d32", "warn": "#f9a825", "bad": "#c62828"}
TIPS = {"input": "sound coming in (red: clipping, lower the input)",
        "pilot": "Doppler pilot followed (air / ultra modems only)",
        "preamble": "start of a transmission found",
        "header": "its settings read (red: preamble heard, header not)",
        "data": "codewords decoded in the newest block: green >= 90 %, yellow >= 50 %",
        "picture": "green complete, yellow arriving, red lost"}
SNR_MAX = 40.0          # dB at the right end of the bar


class SnrBar(QWidget):
    """0 ... SNR_MAX dB: the newest block's SNR, green above the mark of what the modem
    needs, red below; the mark itself as a line."""

    def __init__(self, parent=None):
        super().__init__(parent)
        self.snr = None
        self.need = None
        self.setMinimumSize(160, 16)
        self.setMaximumWidth(400)
        self.setSizePolicy(QSizePolicy.Expanding, QSizePolicy.Fixed)
        self.setToolTip("SNR per carrier of the newest block (dB); the line: what this "
                        "modulation needs")

    def set(self, snr, need) -> None:
        self.snr, self.need = snr, need
        self.update()

    def paintEvent(self, _event) -> None:
        p = QPainter(self)
        r = QRectF(self.rect()).adjusted(0.5, 0.5, -0.5, -0.5)
        p.setPen(QPen(self.palette().mid().color()))
        p.drawRect(r)
        x_of = lambda db: r.left() + r.width() * min(max(db, 0.0), SNR_MAX) / SNR_MAX
        if self.snr is not None:
            ok = self.need is None or self.snr >= self.need
            fill = QRectF(r.left(), r.top(), x_of(self.snr) - r.left(), r.height())
            p.fillRect(fill, QColor(COLOURS["ok"] if ok else COLOURS["bad"]))
        if self.need is not None:
            p.setPen(QPen(self.palette().text().color(), 2))
            p.drawLine(int(x_of(self.need)), int(r.top()), int(x_of(self.need)), int(r.bottom()))
        p.end()


class SyncStatus(QWidget):
    def __init__(self, parent=None):
        super().__init__(parent)
        self.lamps = {}
        row = QHBoxLayout()
        row.setContentsMargins(0, 0, 0, 0)
        for name in rx_status.RxStatus.LAMPS:
            dot = QLabel()
            dot.setFixedSize(12, 12)
            label = QLabel(name)
            for w in (dot, label):
                w.setToolTip(TIPS[name])
            row.addWidget(dot)
            row.addWidget(label)
            row.addSpacing(8)
            self.lamps[name] = dot
        self.bar = SnrBar()
        row.addWidget(QLabel("SNR"))
        row.addWidget(self.bar, 1)
        row.addStretch(1)
        self.text = QLabel()
        self.text.setTextInteractionFlags(Qt.TextSelectableByMouse)
        # what is arriving and how far ("720p · 960×720 — packets 68 of 134 needed")
        self.progress = QLabel()
        self.progress.setTextInteractionFlags(Qt.TextSelectableByMouse)
        self.progress.setStyleSheet("font-weight: bold;")
        box = QVBoxLayout(self)
        box.setContentsMargins(0, 0, 0, 0)
        box.addLayout(row)
        box.addWidget(self.text)
        box.addWidget(self.progress)
        self.show_state({k: "off" for k in self.lamps} | {"snr_db": None, "need_db": None,
                                                          "text": "", "progress": ""})

    def show_state(self, s: dict) -> None:
        """s: rx_status.RxStatus.lamps()."""
        for name, dot in self.lamps.items():
            dot.setStyleSheet(f"background: {COLOURS[s[name]]}; border-radius: 6px;")
        self.bar.set(s["snr_db"], s["need_db"])
        self.text.setText(s["text"])
        self.progress.setText(s.get("progress", ""))
