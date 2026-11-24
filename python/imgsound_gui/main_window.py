"""The main window: one tab per task. Receive and Channel come in the next steps."""

from PySide6.QtCore import Qt
from PySide6.QtWidgets import QLabel, QMainWindow, QTabWidget

from .tx_tab import TxTab


RECEIVE_SOON = """<h3>Receive: in progress (next step)</h3>
<ul><li>from a recording (WAV / M4A / MP3), then live from the microphone or a USB input</li>
<li>live status: preambles found (score, frequency offset, header kind), headers decoded
(modem, code, depth), codewords OK / total, packets n of K</li>
<li>the same packet map as Transmit, filled as packets arrive (red: codeword lost)</li>
<li>the picture shown as soon as its parts arrive (hybrid: the preview first)</li></ul>
Until then: <code>python decode.py RECORDING OUT.png</code>"""
CHANNEL_SOON = """<h3>Channel: later</h3>
Play the test signal / analyze a recording of it: SNR per profile, echoes, clock,
which modes to try first (what <code>probe.py</code> and <code>hwtest.py</code> do now)."""


class MainWindow(QMainWindow):
    def __init__(self):
        super().__init__()
        self.setWindowTitle("Image Over Sound")
        self.resize(1280, 860)
        self.tabs = QTabWidget()
        self.tx = TxTab()
        self.tabs.addTab(self.tx, "Transmit")
        # Not built yet: a page that says what is coming (step 2-4 of the plan).
        for name, text in (("Receive", RECEIVE_SOON), ("Channel", CHANNEL_SOON)):
            page = QLabel(text, alignment=Qt.AlignTop | Qt.AlignLeft, wordWrap=True)
            page.setMargin(24)
            self.tabs.addTab(page, name)
        self.setCentralWidget(self.tabs)

    def closeEvent(self, event):
        self.tx.shutdown()        # stop the sound before the window goes away
        super().closeEvent(event)
