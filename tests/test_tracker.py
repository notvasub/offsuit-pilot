"""Plays random hands in a small simulator that shows only what Offsuit shows, sometimes missing readings, and compares
the rebuilt betting history with the real one."""

import collections
import random

import pytest

from offsuit_pilot.tracker import ME, Hand, Lost, deal


def game(rng, missed):
    small = rng.randrange(6)
    order = [(small + k) % 6 for k in range(6)]
    stack = {s: rng.choice([30, 60, 150, 200, 500]) for s in range(6)}
    start = dict(stack)
    put, live, pot, hist, labels = {s: 0 for s in range(6)}, set(range(6)), 0, [], {}
    for seat, blind in ((order[0], 1), (order[1], 2)):
        put[seat] = blind
        stack[seat] -= blind
    cur, turns = 2, 0

    def bots():
        return {s: put[s] for s in range(5) if put[s]}, {s: stack[s] for s in range(5)}

    h = Hand(bots()[0])

    def show(mine=False):
        h.see(*bots(), set(labels), pot, mine)

    for street in range(4):
        queue = [s for s in (order[2:] + order[:2] if street == 0 else order) if s in live and stack[s]]
        if sum(1 for s in live if stack[s]) < 2:
            queue = []
        while queue and len(live) > 1:
            s = queue.pop(0)
            owe = cur - put[s]
            if owe <= 0 and not any(stack[x] for x in live if x != s):
                continue
            if s == ME:
                show(True)
                turns += 1
                assert (h.turn, h.hist, h.price()) == (ME, hist, owe)
                asked = h.request(["Ah", "As"], [], stack, 1)
                assert all(p["stack_start"] == start[p["seat"]] for p in asked["players"])
            x = rng.random()
            if stack[s] > owe and any(stack[o] for o in live if o != s) and x < 0.2:
                to = min(put[s] + stack[s], max(cur + max(2, owe), cur + rng.randrange(2, 40)))
                stack[s] -= to - put[s]
                put[s] = cur = to
                k = order.index(s)
                queue = [o for o in order[k + 1 :] + order[:k] if o in live and stack[o]]
                hist.append([s, "raise", to])
            elif owe <= 0:
                hist.append([s, "check"])
            elif x < 0.6:
                pay = min(owe, stack[s])
                stack[s] -= pay
                put[s] += pay
                hist.append([s, "call"])
            else:
                live.discard(s)
                hist.append([s, "fold"])
                labels[s] = 3
            if s == ME:
                h.apply(ME, "call", put[s]) if hist[-1][1] == "call" else h.apply(ME, *hist[-1][1:])
                if not stack[s]:
                    h.allin.add(ME)
                    h.advance()
            if ME not in live:
                return turns
            labels = {o: n - 1 for o, n in labels.items() if n}
            if rng.random() > missed:
                show()
        if len(live) < 2:
            return turns
        if rng.random() < 0.5:
            show()
        pot += sum(put.values())
        put, cur = {s: 0 for s in range(6)}, 0
        show()
    return turns


@pytest.mark.parametrize("missed", [0, 0.1, 0.3])
def test_history_is_right_or_known_to_be_lost(missed):
    seen = collections.Counter()
    for seed in range(4000):
        try:
            seen["turns"] += game(random.Random(seed), missed)
        except Lost:
            seen["lost"] += 1
    assert seen["turns"] > 5000
    assert seen["lost"] <= 4000 * 0.02


def test_a_missing_blind_is_worked_out_from_the_last_hand():
    for last in range(6):
        small, big = (last + 1) % 6, (last + 2) % 6
        shown = {s: v for s, v in ((small, 1), (big, 2)) if s != ME}
        right = Hand(shown).order
        for hidden in shown:
            for caller in {None, 0, 1, 2, 3, 4} - {small, big}:
                bets = {s: v for s, v in shown.items() if s != hidden}
                if caller is not None:
                    bets[caller] = 2
                assert deal([last, small], bets).order == right


def test_a_table_that_contradicts_the_last_hand_is_not_explained_away():
    assert deal([0, 1], {4: 1, 2: 2}) is None
    assert deal(None, {1: 1, 2: 2}) is None


def test_a_short_all_in_that_was_missed_is_given_to_the_right_player():
    h = Hand({3: 1, 4: 2})  # 5 is me, then 0, 1, 2
    stacks = {0: 200, 1: 200, 2: 200, 3: 13, 4: 198}
    h.see({3: 1, 4: 2}, stacks, set(), 0, True)
    h.apply(ME, "fold")
    stacks[0] = 195
    h.see({0: 5, 3: 1, 4: 2}, stacks, set(), 0, False)
    h.see({0: 5, 2: 15, 3: 1, 4: 2}, stacks | {2: 185}, {1}, 0, False)
    # Seat 3 calls all-in with 13 more, 4 folds and 0 calls 10 more, all between two readings.
    h.see({}, {0: 185, 1: 200, 2: 185, 3: 0, 4: 198}, {1, 4}, 14 + 15 + 15 + 2, False)
    assert h.hist[-3:] == [[3, "call"], [4, "fold"], [0, "call"]]
    assert h.allin == {3} and h.total[3] == 14


def test_asking_ahead_does_not_give_the_callers_extra_chips():
    h = Hand({3: 1, 4: 2})
    stacks = {0: 200, 1: 200, 2: 200, 3: 199, 4: 198}
    h.apply(ME, "raise", 12)
    for future in h.futures():
        now = {s: chips - (future.put[s] - h.put[s]) for s, chips in stacks.items()}
        assert {p["stack_start"] for p in future.request(["Ah", "As"], [], now | {ME: 188}, 1)["players"]} == {200}


def test_bots_without_chips_are_left_out():
    # Seats 1 and 4 went broke: 3 posts the small blind, I post the big one, 0 raises, 2 and 3 fold.
    h = Hand({3: 1}, {0, 2, 3, 5})
    stacks = {0: 194, 1: 200, 2: 199, 3: 540, 4: 200}
    h.see({0: 6, 3: 1}, stacks, {2}, 0, False)
    h.see({0: 6, 3: 1}, stacks, {3}, 0, True)
    assert h.hist == [[0, "raise", 6], [2, "fold"], [3, "fold"]] and h.turn == ME and h.price() == 4
    asked = h.request(["3h", "4d"], [], {**stacks, ME: 198}, 1)
    assert [p["seat"] for p in asked["players"]] == [0, 2, 3, 5] and asked["button_seat"] == 2
