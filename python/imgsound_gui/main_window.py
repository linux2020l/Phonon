"""The main window: one tab per task. Receive and Channel come in the next steps."""

from PySide6.QtWidgets import QLabel, QMainWindow, QTabWidget

from .tx_tab import TxTab


class MainWindow(QMainWindow):
    def __init__(self):
        super().__init__()
        self.setWindowTitle("Image Over Sound")
        self.resize(1280, 860)
        self.tabs = QTabWidget()
        self.tx = TxTab()
        self.tabs.addTab(self.tx, "Transmit")
        for name in ("Receive", "Channel"):
            i = self.tabs.addTab(QLabel(f"{name}: next step"), name)
            self.tabs.setTabEnabled(i, False)
        self.setCentralWidget(self.tabs)

    def closeEvent(self, event):
        self.tx.shutdown()        # stop the sound before the window goes away
        super().closeEvent(event)
