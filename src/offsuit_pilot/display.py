"""The live view in the terminal, and the log of a run."""

import json
import time
from pathlib import Path

from rich.console import Console, Group
from rich.live import Live
from rich.panel import Panel
from rich.table import Table
from rich.text import Text

SUITS = {"s": ("♠", "white"), "h": ("♥", "bright_red"), "d": ("♦", "bright_red"), "c": ("♣", "white")}
BY = {
    "table": "Sharingan, trained strategy",
    "search": "Sharingan, solved live",
    "rule": "simple rule (outside what Sharingan knows)",
    "safe": "check or fold (lost track of the betting)",
}
STREETS = {0: "Before the flop", 3: "Flop", 4: "Turn", 5: "River"}


def card(name: str) -> Text:
    symbol, colour = SUITS[name[1]]
    return Text(f" {name[0].replace('T', '10')}{symbol} ", style=f"bold {colour} on grey23")


def cards(names) -> Text:
    return Text(" ").join(card(n) for n in names) if names else Text("·", style="dim")


def move(d: dict) -> str:
    """A decision in poker words: the first chips of a round are a bet, not a raise."""
    if d["did"] == "raise":
        return f"bet {d['to']}" if opens(d) else f"raise to {d['to']}"
    return f"call {d['price']}" if d["did"] == "call" else d["did"]


def option(name: str, d: dict) -> str:
    """One of the moves in the odds, in the same words. The model counts a call from zero, Offsuit what is missing."""
    if name.startswith("call"):
        return f"call {d['price']}"
    return name.replace("raise", "bet") if opens(d) else name


def opens(d: dict) -> bool:
    return bool(d["board"]) and not d["price"]


class Display:
    """Hears everything the player tells, shows it, and writes it to a file with the time of each event."""

    def __init__(self, console: Console, log: Path):
        log.parent.mkdir(parents=True, exist_ok=True)
        self.console, self.log = console, log.open("w")
        self.hand, self.stack, self.first = 0, None, None
        self.hole, self.board, self.now, self.notes, self.past = [], [], None, [], []
        self.live = Live(self.render(), console=console, refresh_per_second=12)

    def __enter__(self):
        self.live.start()
        return self

    def __exit__(self, *a):
        self.live.update(self.render())
        self.live.stop()
        self.log.close()

    def tell(self, kind: str, **facts) -> None:
        self.log.write(json.dumps({"at": time.time(), "kind": kind, **facts}) + "\n")
        self.log.flush()
        getattr(self, "on_" + kind)(**facts)
        self.live.update(self.render())

    def on_recording(self, hand):
        """Only for the log: when the video of this hand began."""

    def on_hand_start(self, hand, stack, names):
        self.hand, self.stack = hand, stack
        self.first = stack if self.first is None else self.first
        self.hole, self.board, self.now, self.notes = [], [], None, []

    def on_cards(self, hole, board):
        self.hole, self.board = hole, board

    def on_acted(self, **facts):
        self.now = facts

    def on_lost(self, **facts):
        """Only for the log: what is needed to find out why."""

    def on_note(self, text):
        self.notes.append(text)

    def on_hand_end(self, hand, start, end):
        self.stack = end
        last = move(self.now) if self.now else "no decision"
        self.past.append((hand, self.hole, self.board, last, end - start))

    def render(self) -> Group:
        change = f" ({self.stack - self.first:+})" if self.stack is not None and self.stack != self.first else ""
        title = f"Hand {self.hand}  ·  {self.stack} chips{change}" if self.hand else "Getting to the table"
        table = Table.grid(padding=(0, 2))
        table.add_row(Text("You", style="dim"), cards(self.hole))
        table.add_row(Text("Board", style="dim"), cards(self.board))
        parts = [table]
        if self.now:
            parts += [Text(), *self.decision(self.now)]
        parts += [Text(note, style="yellow") for note in self.notes]
        out = [Panel(Group(*parts), title=title, title_align="left", border_style="green", padding=(1, 2), width=64)]
        if self.past:
            out.append(self.history())
        return Group(*out)

    def decision(self, d):
        head = Text(f"{STREETS.get(len(d['board']), '')}: ", style="dim")
        head.append(move(d).capitalize(), style="bold green")
        yield head
        for name, share in sorted(d["odds"].items(), key=lambda o: -o[1])[:5]:
            name = option(name, d)
            yield Text(f"  {name:<11} {'█' * round(share * 28):<28} {share:>4.0%}", style="cyan")
        ready = "ready before your turn" if d["ahead"] else f"{d['model_ms']} ms to decide"
        yield Text(f"{BY[d['by']]}, {ready}", style="dim")
        yield Text(f"{d['turn_to_touch_ms']} ms from your turn to the touch", style="dim")

    def history(self) -> Table:
        table = Table(box=None, padding=(0, 2), header_style="dim")
        for name in ("Hand", "Cards", "Board", "Last move", "Chips"):
            table.add_column(name, justify="right" if name == "Chips" else "left")
        for hand, hole, board, last, change in self.past[-8:]:
            style = "green" if change > 0 else "red" if change < 0 else "dim"
            table.add_row(
                str(hand), cards(hole), cards(board), last, Text(f"{change:+}" if change else "0", style=style)
            )
        return table
