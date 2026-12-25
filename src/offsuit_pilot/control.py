"""Choosing which control to touch for a decision that has already been made.

The rules here always know the right control. With an OpenCode Go key, the small Jev model picks one as well, from the
same list. Its pick is timed and compared, and a wrong one is reported but never touched.
"""

import http.client
import json
import os
import threading
import time
import urllib.parse

GATE = "https://opencode.ai/inference/go"
JEV = "jev-1.16"
_here = threading.local()


def key() -> str | None:
    return os.environ.get("OPENCODE_API_KEY")


def goal(act: str, to=None) -> str:
    return {"fold": "Fold this hand", "check": "Check", "call": "Call the bet"}.get(
        act
    ) or f"Raise to {to} chips in total"


def controls(price: int, least: int | str, raising: bool) -> dict:
    """The table's controls when it is my turn."""
    return {
        "1": f"Button: Call {price}" if price else "Button: Check",
        "2": f"Button: {'Raise to' if raising else 'Bet'} {least} exactly",
        "3": f"Button: open the bet size menu, to raise or bet any amount other than {least}",
        "4": "Your two cards: swipe up to fold",
        "5": "Your picture: shows the odds",
    }


def sizes(shown: int, to: int) -> dict:
    """The controls of the open bet size menu."""
    return {
        "1": f"Button: confirm the amount shown now, {shown}",
        "2": f"Slider: drag until it shows {to}",
        "3": "Button: set the amount to half the pot",
        "4": "Button: set the amount to the whole pot",
        "5": "Button: close the bet size menu",
    }


def jev(want: str, listed: dict) -> tuple[str, int]:
    """Jev's pick, and the milliseconds it took."""
    question = "Which listed control should be touched next to reach the goal exactly?"
    body = {
        "model": JEV,
        "state": {"goal": want, "app": "Offsuit poker", "screen": list(listed.values())},
        "questions": {"target": {"type": "choice", "instructions": question, "criteria": listed}},
    }
    start = time.perf_counter()
    reply = post(GATE + "/systemone/v1/systemone", body)
    return reply["answers"]["target"]["choice"], round((time.perf_counter() - start) * 1000)


def post(url: str, body: dict) -> dict:
    """Keeps one connection open per thread, which saves the handshake on every question."""
    where = urllib.parse.urlsplit(url)
    head = {"Authorization": f"Bearer {key()}", "Content-Type": "application/json", "User-Agent": "offsuit-pilot"}
    for again in (True, False):
        link = getattr(_here, "link", None) or http.client.HTTPSConnection(where.netloc, timeout=20)
        _here.link = link
        try:
            link.request("POST", where.path, json.dumps(body), head)
            reply = link.getresponse()
            raw = reply.read()
            break
        except (OSError, http.client.HTTPException):
            _here.link = None
            if not again:
                raise
    if reply.status != 200:
        raise RuntimeError(f"Jev answered with an error ({reply.status})")
    return json.loads(raw)
