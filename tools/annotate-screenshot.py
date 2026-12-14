#!/usr/bin/env python3
"""Annota uno screenshot con frecce numerate, per la galleria del README.

Tre esempi d'uso:

    # Una freccia bianca nel tema scuro, con badge 1 accanto alla punta.
    python3 tools/annotate-screenshot.py main.png main-annotata.png \
        --theme dark --arrow 40,60,240,150 --badge 1

    # Ritaglia prima di disegnare: le coordinate sono sul ritaglio.
    python3 tools/annotate-screenshot.py shot.png shot-crop.png \
        --theme yellow --crop 100,80,900,500 \
        --arrow 30,30,300,200 --badge 1 --arrow 500,120,620,60 --badge 2

    # Più frecce nella stessa invocazione, senza ritaglio.
    python3 tools/annotate-screenshot.py a.png b.png --theme dark \
        --arrow 10,10,200,200 --badge 1 \
        --arrow 300,50,450,220 --badge 2 \
        --arrow 700,300,820,180 --badge 3
"""

import argparse
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

FONT_PATH = Path("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf")

# (colore freccia, colore bordo, colore numero) per tema.
THEMES = {
    "dark": ((255, 255, 255, 255), (0, 0, 0, 255), (0, 0, 0, 255)),
    "yellow": ((0, 0, 0, 255), (255, 255, 255, 255), (255, 255, 255, 255)),
}

LINE_WIDTH = 3
BORDER_WIDTH = 1
HEAD_LENGTH = 16.0
HEAD_HALF = 7.0
BADGE_RADIUS = 12
BADGE_FONT = 15


def parse_crop(text):
    parts = [int(v) for v in text.split(",")]
    if len(parts) != 4 or parts[2] <= 0 or parts[3] <= 0:
        raise argparse.ArgumentTypeError("crop atteso x,y,w,h con w,h > 0")
    x, y, w, h = parts
    return (x, y, x + w, y + h)


def parse_point(text):
    parts = [float(v) for v in text.split(",")]
    if len(parts) != 4:
        raise argparse.ArgumentTypeError("arrow attesa x1,y1,x2,y2")
    return parts


def unit(dx, dy):
    length = (dx * dx + dy * dy) ** 0.5
    if length == 0:
        return 1.0, 0.0
    return dx / length, dy / length


def draw_arrow(draw, start, end, fill, border):
    (x1, y1), (x2, y2) = start, end
    ux, uy = unit(x2 - x1, y2 - y1)
    px, py = -uy, ux  # normale alla direzione
    base = (x2 - ux * HEAD_LENGTH, y2 - uy * HEAD_LENGTH)
    head = [
        (x2, y2),
        (base[0] + px * HEAD_HALF, base[1] + py * HEAD_HALF),
        (base[0] - px * HEAD_HALF, base[1] - py * HEAD_HALF),
    ]

    # Fusto: bordo più largo sotto, riempimento sopra -> 1 px di contorno.
    draw.line([(x1, y1), base], fill=border, width=LINE_WIDTH + 2 * BORDER_WIDTH)
    draw.line([(x1, y1), base], fill=fill, width=LINE_WIDTH)
    # Punta piena, con bordo sottile.
    draw.polygon(head, fill=fill, outline=border, width=BORDER_WIDTH)
    return (px, py)


def draw_badge(draw, tip, normal, number, fill, border, text_color, font):
    px, py = normal
    cx = tip[0] + px * (BADGE_RADIUS + 4)
    cy = tip[1] + py * (BADGE_RADIUS + 4)
    draw.ellipse(
        [cx - BADGE_RADIUS, cy - BADGE_RADIUS, cx + BADGE_RADIUS, cy + BADGE_RADIUS],
        fill=fill,
        outline=border,
        width=BORDER_WIDTH,
    )
    label = str(number)
    bbox = draw.textbbox((0, 0), label, font=font)
    tw = bbox[2] - bbox[0]
    th = bbox[3] - bbox[1]
    draw.text(
        (cx - tw / 2 - bbox[0], cy - th / 2 - bbox[1]),
        label,
        font=font,
        fill=text_color,
    )


def main(argv=None):
    parser = argparse.ArgumentParser(description="Annota uno screenshot con frecce numerate.")
    parser.add_argument("input", type=Path, help="PNG di ingresso")
    parser.add_argument("output", type=Path, help="PNG di uscita")
    parser.add_argument("--theme", choices=sorted(THEMES), required=True)
    parser.add_argument("--crop", type=parse_crop, default=None, help="x,y,w,h")
    parser.add_argument("--arrow", type=parse_point, action="append", default=[], help="x1,y1,x2,y2")
    parser.add_argument("--badge", type=int, action="append", default=[], help="numero della freccia")
    args = parser.parse_args(argv)

    if len(args.arrow) != len(args.badge):
        parser.error("ogni --arrow vuole il suo --badge")

    fill, border, text_color = THEMES[args.theme]
    image = Image.open(args.input).convert("RGBA")
    if args.crop is not None:
        image = image.crop(args.crop)
    draw = ImageDraw.Draw(image)

    font = ImageFont.load_default()
    if FONT_PATH.exists():
        font = ImageFont.truetype(str(FONT_PATH), BADGE_FONT)

    for coords, number in zip(args.arrow, args.badge):
        x1, y1, x2, y2 = coords
        normal = draw_arrow(draw, (x1, y1), (x2, y2), fill, border)
        draw_badge(draw, (x2, y2), normal, number, fill, border, text_color, font)

    image.save(args.output)
    return 0


if __name__ == "__main__":
    sys.exit(main())
