"""Audio device choice for the GUI: a combo box that remembers the device and a
refresh button for one plugged in after the program started (a USB DAC/ADC).

Why: Windows keeps its own default speakers and microphone for everything else,
while this program can use another device (a USB audio adapter or the 3.5 mm
jack to a radio). The choice is remembered by the device's LABEL (name + audio
API), not its index: indices change when a USB device is plugged in or out.
"""

from __future__ import annotations

import os
import weakref
from typing import Callable

from PySide6.QtCore import QSettings
from PySide6.QtWidgets import QComboBox, QHBoxLayout, QPushButton

from . import audio

# Tests point this at a temporary file, so they never touch the user's settings.
SETTINGS_ENV = "IMGSOUND_SETTINGS"


def settings() -> QSettings:
    path = os.environ.get(SETTINGS_ENV)
    return (QSettings(path, QSettings.IniFormat) if path
            else QSettings("ImageOverSound", "desktop"))


def _rescan() -> None:
    """PortAudio lists the devices once, when it starts: restart it to see new ones."""
    sd = audio.sd
    sd._terminate()
    sd._initialize()


_ALL: "weakref.WeakSet[DeviceChoice]" = weakref.WeakSet()


def _any_busy() -> bool:
    """Restarting PortAudio stops EVERY stream: no refresh while any tab plays or
    listens. A tab already deleted (tests) counts as idle."""
    for c in list(_ALL):
        try:
            if c.busy():
                return True
        except RuntimeError:                       # its Qt widgets are gone
            pass
    return False


class DeviceChoice:
    """kind "input" or "output". busy(): True while this device is in use (no
    refresh then, nor while any other choice is busy: restarting PortAudio would
    stop the stream)."""

    def __init__(self, kind: str, busy: Callable[[], bool] = lambda: False):
        self.kind, self.busy = kind, busy
        _ALL.add(self)
        self.key = f"audio/{kind}"
        self.combo = QComboBox()
        self.refresh_btn = QPushButton("Refresh")
        self.refresh_btn.setToolTip("look for audio devices again (one plugged in after the start)")
        self.refresh_btn.clicked.connect(self.refresh)
        self.row = QHBoxLayout()
        self.row.addWidget(self.combo, 1)
        self.row.addWidget(self.refresh_btn)
        self._fill(settings().value(self.key, "", type=str))
        self.combo.currentIndexChanged.connect(self._remember)

    def _devices(self):
        return audio.input_devices() if self.kind == "input" else audio.output_devices()

    def _fill(self, wanted_label: str) -> None:
        self.combo.blockSignals(True)
        self.combo.clear()
        for index, name in self._devices():
            self.combo.addItem(name, index)
        i = self.combo.findText(wanted_label) if wanted_label else -1
        self.combo.setCurrentIndex(max(i, 0))          # not there (unplugged): system default
        self.combo.blockSignals(False)
        self.missing = wanted_label if wanted_label and i < 0 else ""
        if self.missing:
            self.combo.setToolTip(f"remembered device not found: {self.missing} (Refresh after "
                                  "plugging it in)")
        else:
            self.combo.setToolTip("")

    def _remember(self) -> None:
        settings().setValue(self.key, self.combo.currentText())
        self.missing = ""
        self.combo.setToolTip("")

    def refresh(self) -> None:
        if _any_busy():
            self.combo.setToolTip("stop playing / listening first, then Refresh")
            return
        # Indices change on a rescan: every choice (both tabs) is filled again by label.
        live = []
        for c in list(_ALL):
            try:
                live.append((c, c.missing or c.combo.currentText()))
            except RuntimeError:                   # its Qt widgets are gone
                pass
        _rescan()
        for c, wanted in live:
            c._fill(wanted)
        if not self.missing:
            self._remember()

    def setEnabled(self, on: bool) -> None:
        self.combo.setEnabled(on)
        self.refresh_btn.setEnabled(on)

    def currentData(self):
        return self.combo.currentData()
