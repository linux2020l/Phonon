"""The main window: one tab per task. Receive and Channel come in the next steps."""

from PySide6.QtCore import Qt
from PySide6.QtWidgets import QLabel, QMainWindow, QTabWidget

from .rx_tab import RxTab
from .tx_tab import TxTab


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
        self.rx = RxTab()
        self.tabs.addTab(self.rx, "Receive")
        # Not built yet: a page that says what is coming.
        for name, text in (("Channel", CHANNEL_SOON),):
            page = QLabel(text, alignment=Qt.AlignTop | Qt.AlignLeft, wordWrap=True)
            page.setMargin(24)
            self.tabs.addTab(page, name)
        self.setCentralWidget(self.tabs)

    def closeEvent(self, event):
        self.tx.shutdown()        # stop the sound before the window goes away
        self.rx.shutdown()
        super().closeEvent(event)
