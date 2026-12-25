"""What must never happen, checked with a pretend phone: real people, higher stakes, or spending credits and chips."""

import asyncio

import pytest

from offsuit_pilot import lobby
from offsuit_pilot.config import Problem
from offsuit_pilot.phone import NEVER, Phone


class PretendPhone:
    """Shows a list of labels, and changes them when something is pressed or dragged."""

    def __init__(self, screens, start, lowest=True):
        self.screens, self.now, self.lowest, self.pressed = screens, start, lowest, []

    async def read(self):
        return [(label, box, label) for label, box in self.screens[self.now]], 1.0

    async def press(self, element):
        self.pressed.append(element)
        if element.startswith("AI Arena"):
            self.now = "sheet"
        elif element == "Start game":
            self.now = "table"

    async def drag(self, *a):
        if self.lowest:
            self.now = "low"


BOX = [0, 0, 362, 60]
SCREENS = {
    "home": [("Cash Games\nPlay against real opponents", BOX), ("AI Arena\nPlay against AI opponents", BOX)],
    "sheet": [("500/1K stakes", BOX), ("Buy-in: 20K / 100K", BOX), ("Start game", BOX)],
    "low": [("1/2 stakes", BOX), ("Buy-in: 40 / 200", BOX), ("Start game", BOX)],
    "table": [],
}


@pytest.fixture(autouse=True)
def no_waiting(monkeypatch):
    real = asyncio.sleep
    monkeypatch.setattr(asyncio, "sleep", lambda seconds: real(0))


def find(phone, answer=True):
    asyncio.run(lobby.find_seat(phone, lambda: answer, lambda text: None))


def test_it_sits_down_at_the_lowest_stakes():
    phone = PretendPhone(SCREENS, "home")
    find(phone)
    assert phone.pressed == ["AI Arena\nPlay against AI opponents", "Start game"]


def test_it_does_not_sit_down_without_a_yes():
    phone = PretendPhone(SCREENS, "home")
    with pytest.raises(Problem):
        find(phone, answer=False)
    assert "Start game" not in phone.pressed


def test_it_does_not_sit_down_at_higher_stakes():
    phone = PretendPhone(SCREENS, "home", lowest=False)
    with pytest.raises(Problem):
        find(phone)
    assert "Start game" not in phone.pressed


def test_a_sheet_it_did_not_open_is_not_used():
    phone = PretendPhone(SCREENS, "low")  # could just as well belong to Cash Games
    with pytest.raises(Problem):
        find(phone)
    assert phone.pressed == []


def test_controls_that_spend_something_cannot_be_pressed():
    phone = Phone(rsd=None)

    class Live:
        async def tree(self):
            labels = ["Offsuit", "Skip hand", "Buy 100K", "Cash Games\nPlay against real opponents", "Next hand"]
            return [{"values": {3: t}, "element": t} for t in labels], {"total": 1}

        async def press(self, element):
            return element

    phone.live = Live()
    asyncio.run(phone.read())
    assert len(phone.barred) == 3 and all(label.lower().startswith(NEVER) for label in phone.barred)
    for label in phone.barred:
        with pytest.raises(RuntimeError):
            asyncio.run(phone.press(label))
    asyncio.run(phone.press("Next hand"))


def test_nothing_is_read_from_another_app():
    phone = Phone(rsd=None)

    class Live:
        async def tree(self):
            return [{"values": {3: "Messages"}, "element": 0}, {"values": {3: "private"}, "element": 1}], {"total": 1}

    phone.live = Live()
    with pytest.raises(Problem):
        asyncio.run(phone.read())


def test_it_does_not_use_a_sheet_that_was_open_already():
    phone = PretendPhone(SCREENS, "low")
    with pytest.raises(Problem):
        find(phone)
    assert not phone.pressed


def test_the_question_comes_before_the_sheet_opens():
    phone = PretendPhone(SCREENS, "home")
    asyncio.run(lobby.find_seat(phone, lambda: phone.pressed == [], lambda text: None))
    assert phone.pressed[-1] == "Start game"
