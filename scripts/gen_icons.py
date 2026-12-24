#!/usr/bin/env python3
"""Generate the Toolbox app icon set from code (no design tools needed).

Usage: python3 scripts/gen_icons.py
Requires Pillow. Writes PNG/ICO/ICNS files into src-tauri/icons/.
"""

from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "src-tauri" / "icons"
OUT.mkdir(parents=True, exist_ok=True)

S = 1024
AMBER = (245, 165, 36, 255)
AMBER_LIGHT = (255, 192, 77, 255)
AMBER_DARK = (194, 125, 14, 255)
INK = (26, 29, 43, 255)

img = Image.new("RGBA", (S, S), (0, 0, 0, 0))

# Rounded-square background with a soft vertical gradient.
mask = Image.new("L", (S, S), 0)
ImageDraw.Draw(mask).rounded_rectangle([48, 48, S - 48, S - 48], radius=224, fill=255)
grad = Image.new("RGBA", (S, S))
gd = ImageDraw.Draw(grad)
top, bottom = (0x2D, 0x33, 0x4D), (0x12, 0x15, 0x21)
for y in range(S):
    t = y / (S - 1)
    gd.line(
        [(0, y), (S, y)],
        fill=tuple(int(top[i] + (bottom[i] - top[i]) * t) for i in range(3)) + (255,),
    )
img.paste(grad, (0, 0), mask)

d = ImageDraw.Draw(img)
# Handle
d.rounded_rectangle([356, 238, 668, 520], radius=78, outline=AMBER, width=46)
# Body
d.rounded_rectangle([196, 424, 828, 812], radius=68, fill=AMBER)
# Lid highlight
d.rounded_rectangle([196, 424, 828, 540], radius=68, fill=AMBER_LIGHT)
d.rectangle([196, 500, 828, 540], fill=AMBER_LIGHT)
# Seam
d.rectangle([196, 534, 828, 552], fill=AMBER_DARK)
# Latch
d.rounded_rectangle([458, 502, 566, 590], radius=20, fill=INK)
d.rounded_rectangle([484, 528, 540, 560], radius=10, fill=AMBER)
# Little screw dots on the body corners
for cx, cy in [(268, 706), (756, 706)]:
    d.ellipse([cx - 22, cy - 22, cx + 22, cy + 22], fill=AMBER_DARK)

img.save(OUT / "icon-source.png")


def save_png(size: int, name: str) -> None:
    img.resize((size, size), Image.LANCZOS).save(OUT / name)


save_png(512, "icon.png")
save_png(32, "32x32.png")
save_png(128, "128x128.png")
save_png(256, "128x128@2x.png")
save_png(64, "64x64.png")

# Windows .ico with the usual sizes
ico_sizes = [16, 24, 32, 48, 64, 128, 256]
frames = [img.resize((s, s), Image.LANCZOS) for s in ico_sizes]
frames[-1].save(
    OUT / "icon.ico",
    format="ICO",
    sizes=[(s, s) for s in ico_sizes],
    append_images=frames[:-1],
)

# macOS .icns (Pillow can write ICNS on all platforms)
try:
    icns_frames = [
        img.resize((s, s), Image.LANCZOS) for s in (16, 32, 64, 128, 256, 512, 1024)
    ]
    icns_frames[-1].save(
        OUT / "icon.icns", format="ICNS", append_images=icns_frames[:-1]
    )
except Exception as exc:  # pragma: no cover - optional format
    print(
        f"note: could not write icon.icns ({exc}); regenerate on macOS with `cargo tauri icon`"
    )

print("icons written to", OUT)
