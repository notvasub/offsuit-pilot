"""Getting to a seat at Offsuit's bot table. It only ever sits at the lowest stakes, with play chips."""

import asyncio
import time

from offsuit_pilot.config import Problem
from offsuit_pilot.phone import Phone
from offsuit_pilot.screen import view

STAKES, BUY_IN = "1/2 stakes", "Buy-in: 40 / 200"
SLIDER_Y = 712


async def find_seat(phone: Phone, agree, say) -> None:
    """From wherever Offsuit is to a bot table. `agree` is asked before any play chips are used for a buy-in.

    A table that is already open is only accepted at "Next hand", a button that only the bot table has. So the player
    can never end up acting at a table with real people.
    """
    start, told, agreed, opened = time.monotonic(), False, False, float("-inf")
    while time.monotonic() - start < 120:
        boxes, _ = await phone.read()
        v = view(boxes)
        if v.next_hand:
            if v.stack <= 0:
                raise Problem("You have no chips left at this table. Leave it in Offsuit, then run this again.")
            return
        arena = next((e for label, _, e in boxes if label.startswith("AI Arena")), None)
        begin = next((e for label, _, e in boxes if label == "Start game"), None)
        if begin and time.monotonic() - opened > 4:  # it could be the sheet for games with real people
            raise Problem("Close the open game sheet in Offsuit first. I only use one that I opened through AI Arena.")
        if begin:
            await lowest_stakes(phone)
            boxes, _ = await phone.read()  # looked at again: this is what gets pressed
            labels = [label for label, _, _ in boxes]
            begin = next((e for label, _, e in boxes if label == "Start game"), None)
            if STAKES not in labels or BUY_IN not in labels or not begin:
                raise Problem("The stakes changed, so I did not sit down.")
            await phone.press(begin)
            return
        if arena:
            # Asked before the sheet opens, so that nobody has time to switch to another sheet in between.
            if not agreed and not agree():
                raise Problem("Nothing was started.")
            if not agreed:
                agreed, start = True, time.monotonic()
                continue  # look at the screen again: the answer may have taken a while
            await phone.press(arena)
            opened = time.monotonic()
            await asyncio.sleep(1.2)
            continue
        if not told:
            say("Waiting for Offsuit's home screen, or for a bot table that shows Next hand")
            told = True
        await asyncio.sleep(0.5)
    raise Problem("I could not find the way to the bot table. Open Offsuit's home screen and run this again.")


async def lowest_stakes(phone: Phone) -> None:
    """Drags the stakes slider all the way to the left. Offsuit sets it higher again after every restart."""
    for start in (201, 60, 130, 300, 360):
        labels = [label for label, _, _ in (await phone.read())[0]]
        if STAKES in labels and BUY_IN in labels:
            return
        await phone.drag(start, SLIDER_Y, 24, SLIDER_Y)
        await asyncio.sleep(0.9)
    labels = [label for label, _, _ in (await phone.read())[0]]
    if STAKES not in labels or BUY_IN not in labels:
        raise Problem("I could not set the stakes to 1/2. Set them in Offsuit and run this again.")
