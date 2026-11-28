"""The main window: one tab per task. Receive and Channel come in the next steps."""

from PySide6.QtCore import Qt
from PySide6.QtWidgets import QApplication, QComboBox, QLabel, QMainWindow, QScrollArea, QTabWidget

from .rx_tab import RxTab
from .tx_tab import TxTab


CHANNEL_SOON = """<h3>Channel: later</h3>
Play the test signal / analyze a recording of it: SNR per profile, echoes, clock,
which modes to try first (what <code>probe.py</code> and <code>hwtest.py</code> do now)."""


def _compact_combos(widget, chars: int = 20) -> None:
    """Combo boxes as wide as ~chars characters, not as their longest item (a Windows
    audio device name, a modem with its hint): those made the Transmit tab want
    3500 px. The open list still shows every item in full."""
    for c in widget.findChildren(QComboBox):
        c.setSizeAdjustPolicy(QComboBox.AdjustToMinimumContentsLengthWithIcon)
        c.setMinimumContentsLength(chars)
        # The policy alone did not lower the hint here (PySide6 6.x): an explicit
        # minimum width is what the layouts use instead of it.
        c.setMinimumWidth(c.fontMetrics().averageCharWidth() * chars + 40)
        c.view().setMinimumWidth(c.view().sizeHintForColumn(0) + 24)   # the list: full text


def _scrolled(widget):
    """A tab whose contents scroll when the window is smaller than they want."""
    area = QScrollArea(widgetResizable=True)
    area.setFrameShape(QScrollArea.NoFrame)
    area.setWidget(widget)
    return area


class MainWindow(QMainWindow):
    def __init__(self):
        super().__init__()
        from imgsound import rust_core, versions
        self.setWindowTitle(versions.label(rust_core.label()))    # Phonon v0.2 · TX-5 · RX-10 · Rust core
        self.tabs = QTabWidget()
        self.tx = TxTab()
        self.tabs.addTab(_scrolled(self.tx), "Transmit")
        self.rx = RxTab()
        self.tabs.addTab(_scrolled(self.rx), "Receive")
        for tab in (self.tx, self.rx):
            _compact_combos(tab)
        # Not built yet: a page that says what is coming.
        for name, text in (("Channel", CHANNEL_SOON),):
            page = QLabel(text, alignment=Qt.AlignTop | Qt.AlignLeft, wordWrap=True)
            page.setMargin(24)
            self.tabs.addTab(page, name)
        self.setCentralWidget(self.tabs)
        self._fit_screen()

    def _fit_screen(self) -> None:
        """1440 x 880, or less on a smaller screen (a laptop at 125-150 % scaling has
        ~1280 x 700 logical pixels left): the tabs scroll instead of the window
        running off the screen (it did, 2026-11-26)."""
        screen = self.screen() or QApplication.primaryScreen()
        if screen is None:
            self.resize(1280, 860)
            return
        free = screen.availableGeometry()
        w, h = min(1440, int(free.width() * 0.95)), min(880, int(free.height() * 0.9))
        self.resize(w, h)
        self.move(free.x() + (free.width() - w) // 2, free.y() + (free.height() - h) // 3)

    def closeEvent(self, event):
        self.tx.shutdown()        # stop the sound before the window goes away
        self.rx.shutdown()
        super().closeEvent(event)
