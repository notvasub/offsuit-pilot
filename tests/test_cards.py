"""Real screenshots. The right answer is in the file name: hole cards, then the board."""

from pathlib import Path

import pytest

from offsuit_pilot import cards

SCREENS = sorted((Path(__file__).parent / "fixtures").glob("*.png"))


@pytest.mark.parametrize("path", SCREENS, ids=lambda p: p.stem)
def test_cards_are_read(path):
    hole, _, board = path.stem.partition("_")
    assert cards.table(path.read_bytes()) == (hole.split("-"), board.split("-") if board else [])


def test_every_rank_has_a_stored_shape():
    assert {name for _, _, name in cards.RANKS} | {"6"} == set("23456789TJQKA")  # a six is an upside-down nine


def test_another_screen_size_is_refused():
    import io

    from PIL import Image

    other = io.BytesIO()
    Image.new("RGB", (1170, 2532)).save(other, "PNG")
    with pytest.raises(ValueError):
        cards.table(other.getvalue())
