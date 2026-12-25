"""Draws the terminal view of a recorded run, as it looked when a hand ended.

python tools/make_terminal_picture.py RUN.jsonl OUT.svg --hand 1
"""

import argparse
import json
import tempfile
from pathlib import Path

from rich.console import Console

from offsuit_pilot.display import Display

p = argparse.ArgumentParser()
p.add_argument("run", type=Path)
p.add_argument("out", type=Path)
p.add_argument("--hand", type=int, required=True, help="the hand to show, after the ones before it")
a = p.parse_args()
quiet = Console(file=open("/dev/null", "w"))
display = Display(quiet, Path(tempfile.mkdtemp()) / "log.jsonl")
for line in a.run.read_text().splitlines():
    event = json.loads(line)
    kind = event.pop("kind")
    event.pop("at")
    getattr(display, "on_" + kind)(**event)
    if kind == "hand_end" and event["hand"] == a.hand:
        break
console = Console(record=True, width=72, file=open("/dev/null", "w"))
console.print(display.render())
a.out.write_text(console.export_svg(title="offsuit-pilot play"))
