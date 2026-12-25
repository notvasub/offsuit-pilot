"""Reads playing cards from a screenshot of Offsuit's table.

Offsuit's cards have no accessibility labels, but they are always in the same places and always drawn the same way. So
there is no need for text recognition: a rank is compared with stored shapes, and a suit is told by its colour and
outline. The spots were measured on a 1206 x 2622 screen (402 x 874 points).
"""

import io
from pathlib import Path

import numpy as np
from PIL import Image

WIDTH, HEIGHT = 1206, 2622
HOLE = [(65, 2027, 275, 2455), (295, 2027, 598, 2455)]
BOARD = [(round(65.13 + 215.76 * k), 1111, round(268.68 + 215.76 * k), 1404) for k in range(5)]
SHAPE = (24, 32)
CLUB, SPADE = (0.28, 0.41, 0.84, 0.93, 0.98, 1, 0.97), (0.2, 0.32, 0.72, 0.8, 0.9, 0.96, 1)

_stored = np.load(Path(__file__).with_name("glyphs.npz"))
RANKS = [
    (shape, float(ratio), str(rank)) for shape, ratio, rank in zip(*(_stored[k] for k in ("small", "ratio", "rank")))
]


def table(png: bytes) -> tuple[list, list]:
    """My two cards and the board, such as (["As", "Td"], ["2s", "6s", "Kd"]). A card that is not there is None, and a
    rank that cannot be read (for example while the card is still moving) is "?"."""
    image = np.asarray(Image.open(io.BytesIO(png)).convert("RGB"))
    if image.shape[:2] != (HEIGHT, WIDTH):
        raise ValueError(f"screen is {image.shape[1]} x {image.shape[0]}, not {WIDTH} x {HEIGHT}")
    return [card(image, box) for box in HOLE], [c for c in (card(image, box) for box in BOARD) if c]


def card(image, box) -> str | None:
    left, top, right, bottom = box
    area = image[top:bottom, left:right].astype(int)
    light, colour = area.mean(2), area.max(2) - area.min(2)
    if (light > 235).mean() < 0.4:
        return None  # no white card here
    ink = (light < 140) | (colour > 70)
    rows = np.flatnonzero(ink.sum(1) > 1)
    if len(rows) == 0:
        return None
    groups = np.split(rows, np.flatnonzero(np.diff(rows) > 12) + 1)
    groups = [g for g in groups if len(g) > 20 and g[0] > 3 and g[-1] < len(ink) - 4]  # the rest is rounded corners
    if len(groups) != 2:
        return None  # a card back is one long group of stripes
    (rank_ink, _), (suit_ink, suit_area) = (cut(ink, area, g) for g in groups)
    return rank(rank_ink) + suit(suit_ink, suit_area)


def cut(ink, area, rows):
    part = ink[rows[0] : rows[-1] + 1]
    columns = np.flatnonzero(part.sum(0) > 0)
    across = slice(columns[0], columns[-1] + 1)
    return part[:, across], area[rows[0] : rows[-1] + 1, across]


def rank(ink) -> str:
    small = np.asarray(Image.fromarray(ink.astype("uint8") * 255).resize(SHAPE), dtype=float) / 255
    ratio = ink.shape[1] / ink.shape[0]
    distance, best = min((np.abs(small - shape).mean() + abs(ratio - r), name) for shape, r, name in RANKS)
    if distance >= 0.06:
        return "?"
    if best in "69":  # the same shape upside down: the loop, where a row crosses ink twice, sits low in a six
        twice = np.flatnonzero((np.diff(ink.astype(int), axis=1, prepend=0) == 1).sum(1) == 2)
        return "6" if twice.mean() > len(ink) / 2 else "9"
    return best


def suit(ink, area) -> str:
    red, green, blue = area[ink].mean(0)
    width = lambda share: ink[int(len(ink) * share)].sum() / ink.shape[1]
    if blue > red + 40:
        return "d"
    if green > red + 40:
        return "c"
    if red > blue + 60:  # a heart starts wide, a diamond starts with a point
        return "h" if ink[max(1, int(len(ink) * 0.08))].sum() / ink.shape[1] > 0.35 else "d"
    widths = [width(share) for share in (0.05, 0.1, 0.35, 0.4, 0.45, 0.5, 0.6)]
    far = lambda model: sum(abs(a - b) for a, b in zip(widths, model))
    return "c" if far(CLUB) < far(SPADE) else "s"
