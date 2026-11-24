"""The app icon, drawn in code (so it can be regenerated and changed in one place):
a picture (frame, mountains, sun) sending sound waves.

    python -m imgsound_gui.icon      -> imgsound_gui/icon.ico and icon.png
"""

from pathlib import Path

from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
ICO, PNG = HERE / "icon.ico", HERE / "icon.png"
SIZE = 256


def draw(size: int = SIZE) -> Image.Image:
    s = size / 256                      # everything below is drawn on a 256 grid
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle([8 * s, 8 * s, 248 * s, 248 * s], radius=44 * s, fill="#1d3557")
    # the picture
    d.rounded_rectangle([30 * s, 62 * s, 150 * s, 182 * s], radius=10 * s, fill="#f1faee")
    d.rectangle([40 * s, 72 * s, 140 * s, 172 * s], fill="#a8dadc")
    d.polygon([(40 * s, 172 * s), (78 * s, 112 * s), (104 * s, 146 * s), (118 * s, 128 * s),
               (140 * s, 160 * s), (140 * s, 172 * s)], fill="#2a9d8f")
    d.ellipse([110 * s, 80 * s, 130 * s, 100 * s], fill="#f4a261")
    # the sound waves
    for i, r in enumerate((34, 58, 82)):
        box = [150 * s - r * s, 122 * s - r * s, 150 * s + r * s, 122 * s + r * s]
        d.arc(box, start=-50, end=50, fill="#f4a261", width=max(1, int(12 * s)))
    return img


def main() -> None:
    img = draw()
    img.save(PNG)
    img.save(ICO, sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
    print(f"Written: {ICO} and {PNG}")


if __name__ == "__main__":
    main()
