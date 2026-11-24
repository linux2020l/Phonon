"""Image Over Sound desktop app (the PC as a second station; see imgsound_gui/).

    python desktop.py

Needs PySide6 and sounddevice in the venv (pip install PySide6 sounddevice).
"""

import sys

from PySide6.QtWidgets import QApplication

from imgsound_gui.main_window import MainWindow


def main() -> int:
    app = QApplication(sys.argv)
    window = MainWindow()
    window.show()
    return app.exec()


if __name__ == "__main__":
    sys.exit(main())
