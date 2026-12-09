"""Make the GitHub social preview (docs/design/social_preview.png, 1280x640).

GitHub shows this picture when a link to the repository is shared (Telegram, Reddit, forums).
It is uploaded by hand: repository Settings -> General -> Social preview (no API for it).

Run from the repository root:  python docs/design/make_social_preview.py
Needs Pillow and the Windows Segoe UI fonts.
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[2]
W, H = 1280, 640
BG = (16, 20, 28)          # dark, close to the apps' dark theme
FG = (236, 240, 245)
DIM = (150, 160, 175)
ACCENT = (90, 200, 250)

FONTS = Path("C:/Windows/Fonts")


def font(name: str, size: int) -> ImageFont.FreeTypeFont:
    return ImageFont.truetype(str(FONTS / name), size)


img = Image.new("RGB", (W, H), BG)
d = ImageDraw.Draw(img)

# Left: icon, name, tagline.
icon = Image.open(ROOT / "docs/design/icon/phonon_full.png").convert("RGBA").resize((150, 150))
img.paste(icon, (70, 80), icon)
d.text((240, 95), "Phonon", font=font("segoeuib.ttf", 92), fill=FG)

lines = [
    ("Pictures, files, text and voice", FG),
    ("over sound or analog radio", FG),
]
y = 275
for text, color in lines:
    d.text((70, y), text, font=font("seguisb.ttf", 40), fill=color)
    y += 54

y += 26
for text in ["No internet. No extra hardware.", "Walkie-talkies, FM / SSB, speaker to mic."]:
    d.text((70, y), text, font=font("segoeui.ttf", 30), fill=DIM)
    y += 42

d.text((70, 560), "Android  \u00b7  Windows  \u00b7  free software (Apache-2.0)",
       font=font("segoeui.ttf", 26), fill=ACCENT)

# Right: a phone screenshot of a received picture, with a thin frame.
shot = Image.open(ROOT / "docs/screenshots/phone_received.png").convert("RGB")
sh = 560
shot = shot.resize((round(shot.width * sh / shot.height), sh), Image.LANCZOS)
x0, y0 = W - shot.width - 80, (H - sh) // 2
d.rounded_rectangle((x0 - 6, y0 - 6, x0 + shot.width + 6, y0 + sh + 6), radius=18, fill=(60, 68, 82))
img.paste(shot, (x0, y0))

out = ROOT / "docs/design/social_preview.png"
img.save(out, optimize=True)
print(out, img.size)
