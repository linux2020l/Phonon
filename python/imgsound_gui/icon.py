"""The app icon files (icon.ico, icon.png), drawn by docs/design/icon/make_icons.py together
with the Android icons, from the same geometry: an oscilloscope screen with a 16QAM
constellation and a raised-cosine pulse; 16-32 px use the small 4-dot style.

    python docs/design/icon/make_icons.py     (from the repo root) -> regenerates them
"""

from pathlib import Path

HERE = Path(__file__).resolve().parent
ICO, PNG = HERE / "icon.ico", HERE / "icon.png"
