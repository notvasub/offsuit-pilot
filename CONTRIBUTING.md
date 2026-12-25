# Contributing

```bash
git clone https://github.com/notvasub/offsuit-pilot && cd offsuit-pilot
uv sync
uv run pytest
uv run ruff check . && uv run ruff format --check .
```

The tests need no phone and no model. If you change how the bot touches the phone, play a few hands as well and say so in the pull request.

## Most wanted: other screen sizes

The places of the cards (`cards.py`) and of the labels (`screen.py`, `lobby.py`, and the slider in `player.py`) are only known for 402 x 874 points. To add a size:

1. Take screenshots with known cards, covering all ranks and suits.
2. Move the numbers into a layout for each size, chosen by the size of the screenshot.
3. Add a few screenshots to `tests/fixtures`, named after their cards. Black out the status bar, and leave out screens that show your balance or other people's names.

## What will not be merged

- Playing at tables with real people. That is cheating, and `tests/test_safety.py` is there to keep it out.
- Anything that presses "Skip hand" or a buy button, or that sits down without asking.
- Model files, or anything taken out of the Offsuit app.
