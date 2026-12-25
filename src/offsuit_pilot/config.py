"""Where things are kept. Everything the setup downloads lives in one folder, so deleting it removes all of it."""

import json
import os
from pathlib import Path

HOME = Path(os.environ.get("OFFSUIT_PILOT_HOME", Path.home() / ".offsuit-pilot"))
SETTINGS = HOME / "config.json"


class Problem(RuntimeError):
    """Something the user can fix. Shown as plain text, without a traceback."""


def load() -> dict:
    try:
        return json.loads(SETTINGS.read_text())
    except (OSError, ValueError):
        return {}


def save(**changes) -> None:
    HOME.mkdir(parents=True, exist_ok=True)
    SETTINGS.write_text(json.dumps({**load(), **changes}, indent=1) + "\n")
