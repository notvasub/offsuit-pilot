"""Puts a recorded run next to what the bot was thinking, as one video.

    python tools/make_video.py RUN.jsonl PHONE.mp4 OUT.mp4 --hands 1 --speed 1 [--gif OUT.gif]

RUN.jsonl is the log of `offsuit-pilot play --record PHONE.mp4`. Needs ffmpeg and a Mac's fonts. The phone's status bar
is cut off, because it shows things like the time and the app that was open before.
"""

import argparse
import json
import subprocess
import tempfile
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

W, H = 1920, 1080
BACK, INK, SOFT, LINE, RED, GREEN = "#0b0f0d", "#f4f6f3", "#8b958e", "#1f2823", "#ff5a4f", "#5fe08a"
SUITS = {"s": "♠", "h": "♥", "d": "♦", "c": "♣"}
STREETS = {0: "Before the flop", 3: "Flop", 4: "Turn", 5: "River"}
PHONE_TOP = 170  # pixels of the recording that are cut off
PHONE_H = 980
PHONE_W = round(PHONE_H * 1206 / (2622 - PHONE_TOP) / 2) * 2
PHONE_X, PHONE_Y = 170, 50
LEFT = 860


def font(size, weight="Regular"):
    f = ImageFont.truetype("/System/Library/Fonts/SFNS.ttf", size)
    f.set_variation_by_name(weight)
    return f


def symbols(size):
    return ImageFont.truetype("/System/Library/Fonts/Menlo.ttc", size)


def draw_card(d, x, y, name, scale=1.0):
    w, h = round(92 * scale), round(124 * scale)
    d.rounded_rectangle((x, y, x + w, y + h), round(14 * scale), fill="#ffffff")
    colour = "#e5392f" if name[1] in "hd" else "#111111"
    d.text(
        (x + w / 2, y + h * 0.33),
        name[0].replace("T", "10"),
        font=font(round(50 * scale), "Bold"),
        fill=colour,
        anchor="mm",
    )
    d.text((x + w / 2, y + h * 0.74), SUITS[name[1]], font=symbols(round(46 * scale)), fill=colour, anchor="mm")
    return x + w + round(12 * scale)


def move(e):
    return {"raise": f"Raise to {e['to']}", "call": f"Call {e['price']}"}.get(e["did"], e["did"].capitalize())


def panel(state) -> Image.Image:
    im = Image.new("RGB", (W, H), BACK)
    d = ImageDraw.Draw(im)
    d.text((LEFT, 78), "Offsuit Pilot", font=font(52, "Bold"), fill=INK)
    d.text((LEFT, 148), "A poker AI playing on a real iPhone, over a USB cable", font=font(30), fill=SOFT)
    d.line((LEFT, 212, W - 120, 212), fill=LINE, width=2)
    if state["hole"]:
        x = LEFT
        for name in state["hole"]:
            x = draw_card(d, x, 248, name)
        x += 40
        for name in state["board"]:
            x = draw_card(d, x, 248, name)
    else:
        d.text((LEFT, 290), "Waiting for the cards", font=font(34), fill=SOFT)
    e = state["move"]
    if e:
        d.text((LEFT, 416), STREETS[len(e["board"])], font=font(30), fill=SOFT)
        d.text((LEFT, 452), move(e), font=font(88, "Bold"), fill=INK)
        y = 580
        for name, share in sorted(e["odds"].items(), key=lambda o: -o[1])[:4]:
            d.text((LEFT, y + 20), name.capitalize(), font=font(32, "Medium"), fill=INK, anchor="lm")
            d.rounded_rectangle((LEFT + 190, y + 4, LEFT + 790, y + 36), 8, fill=LINE)
            d.rounded_rectangle((LEFT + 190, y + 4, LEFT + 190 + max(16, 600 * share), y + 36), 8, fill=GREEN)
            d.text((LEFT + 815, y + 20), f"{share:.0%}", font=font(32, "Medium"), fill=INK, anchor="lm")
            y += 52
        how = "Solved live on this Mac" if e["by"] == "search" else "From its trained strategy"
        how += ", ready before the turn came" if e["ahead"] else f", in {e['model_ms']} ms"
        d.text((LEFT, 806), how, font=font(30), fill=SOFT)
        d.text(
            (LEFT, 848),
            f"{e['turn_to_touch_ms'] / 1000:.2f} s from its turn to the first touch",
            font=font(30),
            fill=SOFT,
        )
    if state["result"] is not None:
        won = state["result"]
        text = f"Won {won} chips" if won > 0 else f"Lost {-won} chips" if won < 0 else "Even"
        d.text((LEFT, 930), text, font=font(56, "Bold"), fill=GREEN if won > 0 else RED if won < 0 else INK)
    return im


def states(events, start, end):
    """(second in the recording, what the panel shows) for the time between start and end."""
    now = {"hole": [], "board": [], "move": None, "result": None}
    out = [(start, dict(now))]
    for e in events:
        if not start <= e["t"] <= end:
            continue
        if e["kind"] == "hand_start":
            now = {"hole": [], "board": [], "move": None, "result": None}
        elif e["kind"] == "cards":
            now = {**now, "hole": e["hole"], "board": e["board"]}
        elif e["kind"] == "acted":
            now = {**now, "move": e}
        elif e["kind"] == "hand_end":
            now = {**now, "result": e["end"] - e["start"]}
        out.append((e["t"], dict(now)))
    return out


def main():
    p = argparse.ArgumentParser()
    p.add_argument("run", type=Path)
    p.add_argument("phone", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--hands", type=int, nargs="+", required=True, help="hands that follow each other")
    p.add_argument("--speed", type=float, default=1.0)
    p.add_argument("--gif", type=Path)
    p.add_argument("--tail", type=float, default=2.5, help="seconds to keep after the last hand")
    a = p.parse_args()
    events = [json.loads(line) for line in a.run.read_text().splitlines()]
    zero = next(e["at"] for e in events if e["kind"] == "recording")
    for e in events:
        e["t"] = e["at"] - zero
    start = next(e["t"] for e in events if e["kind"] == "hand_start" and e["hand"] == a.hands[0]) - 0.8
    end = next(e["t"] for e in events if e["kind"] == "hand_end" and e["hand"] == a.hands[-1]) + a.tail
    later = [e["t"] for e in events if e["kind"] == "hand_start" and e["hand"] == a.hands[-1] + 1]
    end = min([end, *[t - 0.9 for t in later]])
    shown = states(events, start, end)
    with tempfile.TemporaryDirectory() as folder:
        folder, lines = Path(folder), []
        for n, (t, state) in enumerate(shown):
            panel(state).save(folder / f"{n}.png")
            until = shown[n + 1][0] if n + 1 < len(shown) else end
            lines += [f"file '{folder / f'{n}.png'}'", f"duration {max(until - t, 0.001):.3f}"]
        lines.append(f"file '{folder / f'{len(shown) - 1}.png'}'")
        (folder / "list.txt").write_text("\n".join(lines))
        mask = Image.new("L", (PHONE_W * 2, PHONE_H * 2), 0)
        ImageDraw.Draw(mask).rounded_rectangle((0, 0, PHONE_W * 2 - 1, PHONE_H * 2 - 1), 96, fill=255)
        mask.resize((PHONE_W, PHONE_H), Image.LANCZOS).save(folder / "mask.png")
        frame = Image.new("RGBA", (W, H), (0, 0, 0, 0))
        box = (PHONE_X - 4, PHONE_Y - 4, PHONE_X + PHONE_W + 3, PHONE_Y + PHONE_H + 3)
        ImageDraw.Draw(frame).rounded_rectangle(box, 52, outline="#3a443e", width=4)
        frame.save(folder / "frame.png")
        graph = (
            f"[0:v]fps=60,format=yuv420p[back];"
            f"[1:v]fps=60,crop=1206:{2622 - PHONE_TOP}:0:{PHONE_TOP},scale={PHONE_W}:{PHONE_H},format=rgba[phone];"
            f"[2:v]format=gray[mask];[phone][mask]alphamerge[cut];"
            f"[back][cut]overlay={PHONE_X}:{PHONE_Y}:shortest=1[both];[both][3:v]overlay,setpts=PTS/{a.speed}[v]"
        )
        ffmpeg = ["ffmpeg", "-v", "error", "-y"]
        inputs = ["-f", "concat", "-safe", "0", "-i", folder / "list.txt"]
        inputs += ["-ss", f"{start:.3f}", "-t", f"{end - start:.3f}", "-i", a.phone]
        inputs += ["-loop", "1", "-i", folder / "mask.png", "-loop", "1", "-i", folder / "frame.png"]
        output = ["-t", f"{(end - start) / a.speed:.3f}", "-c:v", "libx264", "-preset", "medium", "-crf", "19"]
        output += ["-pix_fmt", "yuv420p", "-r", "60", "-movflags", "+faststart", "-map_metadata", "-1", a.out]
        run([*ffmpeg, *inputs, "-filter_complex", graph, "-map", "[v]", *output])
        if a.gif:
            small = "fps=12,scale=960:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=96[p];[b][p]paletteuse=dither=none"
            run([*ffmpeg, "-i", a.out, "-vf", small, a.gif])


def run(command):
    subprocess.run([str(c) for c in command], check=True)


if __name__ == "__main__":
    main()
