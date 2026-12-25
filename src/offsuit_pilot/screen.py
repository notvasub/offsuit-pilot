"""Turns the labels on Offsuit's bot table into numbers. Positions are in points on a 402 x 874 screen."""

import re
from dataclasses import dataclass, field

BUTTONS_Y, NAMES_Y, FOLDS_Y = (600, 608), (205, 215), (151, 174)
STACKS_Y, BETS_Y, POT_Y = (218, 230), (255, 268), (470, 490)
FIRST_SEAT_X, SEAT_GAP, SEATS = 49, 76, 5


def amount(text: str) -> int:
    """ "Call 1.5K" -> 1500. No number -> 0."""
    m = re.search(r"([\d,.]+)\s*([KM]?)", text)
    return round(float(m[1].replace(",", "")) * {"": 1, "K": 1e3, "M": 1e6}[m[2]]) if m else 0


@dataclass
class View:
    """One reading of the table. Seats 0 to 4 are the bots, from left to right."""

    buttons: dict = field(default_factory=dict)  # "Check", "Call", "Raise", "Bet", "All" -> (label, element)
    names: list = field(default_factory=list)
    stacks: dict = field(default_factory=dict)
    bets: dict = field(default_factory=dict)
    folded: set = field(default_factory=set)
    pot: int = 0
    stack: int = 0
    next_hand: object = None

    @property
    def full(self) -> bool:
        return len(self.names) == SEATS

    @property
    def mine(self) -> bool:
        """Whether it is my turn."""
        return any(name in self.buttons for name in ("Check", "Call", "All"))

    @property
    def price(self) -> int:
        if "Call" in self.buttons:
            return amount(self.buttons["Call"][0])
        return self.stack if "All" in self.buttons and "Check" not in self.buttons else 0

    @property
    def raise_button(self):
        return self.buttons.get("Raise") or self.buttons.get("Bet")


def seat_at(x) -> int | None:
    seat = round((x - FIRST_SEAT_X) / SEAT_GAP)
    return seat if 0 <= seat < SEATS and abs(x - FIRST_SEAT_X - SEAT_GAP * seat) < 25 else None


def view(boxes) -> View:
    inside = lambda y, limits: limits[0] <= y <= limits[1]
    middle = lambda f: f[0] + f[2] / 2
    v = View()
    names = {seat_at(middle(f)): (label, f) for label, f, _ in boxes if label and inside(f[1], NAMES_Y)}
    names.pop(None, None)
    v.names = [names[seat][0] for seat in sorted(names)]
    for seat, (name, spot) in names.items():
        near = [(t, f) for t, f, _ in boxes if t and t != name and abs(middle(f) - middle(spot)) < 25]
        v.stacks[seat] = amount(next((t for t, f in near if inside(f[1], STACKS_Y)), ""))
        if bet := amount(next((t for t, f in near if inside(f[1], BETS_Y)), "")):
            v.bets[seat] = bet
    for label, f, element in boxes:
        x, y, width, height = f
        if label == "Next hand" and width == 362:
            v.next_hand = element
        elif label and inside(y, BUTTONS_Y) and height == 50 and width > 60:
            v.buttons["All" if label.startswith("All") else label.split()[0]] = (label, element)
        elif label == "Fold" and inside(y, FOLDS_Y):
            if (seat := seat_at(middle(f))) is not None:
                v.folded.add(seat)
        elif inside(y, POT_Y) and re.fullmatch(r"[\d,.]+[KM]?", label):
            v.pot = v.pot or amount(label)
        elif "\n" in label and x > 200 and y > 660:
            v.stack = amount(label.split("\n")[-1])
    return v


@dataclass
class BetMenu:
    """The open bet size menu."""

    shown: int
    knob_x: int
    confirm: object


def bet_menu(boxes) -> BetMenu | None:
    shown = next((t for t, f, _ in boxes if t and 555 < f[1] < 575 and f[0] < 100 and f[2] < 80), None)
    knob = next((f for _, f, _ in boxes if f[2:] == [48, 48] and 540 < f[1] < 560), None)
    confirm = next((e for _, f, e in boxes if f[2:] == [30, 30] and 550 < f[1] < 570), None)
    return BetMenu(amount(shown), knob[0] + 24, confirm) if shown and knob and confirm else None


def bet_menu_button(boxes):
    """The small button that opens the bet size menu."""
    return next((e for _, f, e in boxes if f == [332, 604, 50, 50]), None)
