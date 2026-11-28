"""Image Over Sound desktop app (the PC as a second station; see imgsound_gui/).

    python desktop.py            (or the shortcut made by make_shortcut.py)

Needs PySide6 and sounddevice in the venv (pip install PySide6 sounddevice).

The shortcut starts it with pythonw.exe, which has no console: an error would
vanish without a trace. So every uncaught error is shown in a message box and
appended to out/desktop_errors.log.
"""

import sys
import traceback
from datetime import datetime
from pathlib import Path

from PySide6.QtGui import QIcon
from PySide6.QtWidgets import QApplication, QMessageBox

from imgsound_gui.icon import ICO
from imgsound_gui.main_window import MainWindow

ERROR_LOG = Path(__file__).resolve().parent.parent / "out" / "desktop_errors.log"


def _show_error(kind, value, tb) -> None:
    text = "".join(traceback.format_exception(kind, value, tb))
    try:
        ERROR_LOG.parent.mkdir(parents=True, exist_ok=True)
        with ERROR_LOG.open("a", encoding="utf-8") as f:
            f.write(f"--- {datetime.now():%Y-%m-%d %H:%M:%S}\n{text}\n")
    except OSError:
        pass
    if QApplication.instance() is not None:
        QMessageBox.critical(None, "Image Over Sound: error",
                             f"{value}\n\n(details in {ERROR_LOG})")


def main() -> int:
    sys.excepthook = _show_error
    if sys.platform == "win32":
        # Own taskbar identity: otherwise Windows groups the window under
        # python(w).exe and shows Python's icon instead of ours.
        import ctypes
        ctypes.windll.shell32.SetCurrentProcessExplicitAppUserModelID("Reyni.ImageOverSound")
    # The protocol on the Rust core when it is built (imgsound/rust_core.py); the
    # Python reference otherwise, or with IMGSOUND_CORE=0.
    from imgsound import rust_core
    rust_core.enable()
    app = QApplication(sys.argv)
    app.setWindowIcon(QIcon(str(ICO)))
    window = MainWindow()
    window.show()
    return app.exec()


if __name__ == "__main__":
    sys.exit(main())
