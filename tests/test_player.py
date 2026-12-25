"""The player's bookkeeping, fed with readings in the order in which the phone gave them."""

from offsuit_pilot import player
from offsuit_pilot.player import Player
from offsuit_pilot.screen import View
from offsuit_pilot.tracker import ME, Hand

NAMES = ["Akash", "Leo", "Diane", "Neo", "Ruby"]


def test_a_pot_that_is_still_being_counted_is_not_believed(monkeypatch):
    clock, told = [100.0], []
    monkeypatch.setattr(player.time, "monotonic", lambda: clock[0])
    p = Player(None, None, lambda kind, **facts: told.append(kind))
    monkeypatch.setattr(p, "look_ahead", lambda: None)
    stacks = {0: 331, 1: 198, 2: 41, 3: 540, 4: 199}
    p.hand = Hand({0: 2})  # I am the small blind
    p.follow(
        View(names=NAMES, stacks=stacks, bets={0: 2, 1: 2}, folded={2, 3, 4}, buttons={"Call": ("Call 1", None)}), {}
    )
    assert p.hand.turn == ME
    p.hand.apply(ME, "call")
    for pot in (0, 2, 4, 6, 6, 6, 6):  # the big blind checked, which was not seen
        clock[0] += 0.2
        p.follow(View(names=NAMES, stacks=stacks, pot=pot), {})
    assert not told
    assert p.hand.hist[-2:] == [[ME, "call"], [0, "check"]] and p.hand.street == 1 and p.hand.turn == ME


def test_a_lasting_contradiction_is_reported_with_the_readings(monkeypatch):
    clock, told = [100.0], []
    monkeypatch.setattr(player.time, "monotonic", lambda: clock[0])
    p = Player(None, None, lambda kind, **facts: told.append((kind, facts)))
    p.hand = Hand({0: 2})
    for _ in range(8):
        clock[0] += 0.2
        p.follow(View(names=NAMES, stacks={}, pot=6), {})
    assert [kind for kind, _ in told] == ["lost", "note"] and told[0][1]["readings"] and p.hand is None
