"""Labels as the phone really gave them, with their places on the screen."""

from offsuit_pilot.screen import amount, view

BOTS = [
    ("Akash", [31, 210, 33, 11]), ("James", [107, 210, 34, 11]), ("Leo", [191, 210, 19, 11]),
    ("Emir", [266, 210, 23, 11]), ("Ruby", [341, 210, 27, 11]),
    ("612", [35, 223, 24, 18]), ("41", [116, 223, 16, 18]), ("333", [187, 223, 27, 18]),
    ("183", [266, 223, 24, 18]), ("279", [342, 223, 25, 18]),
]  # fmt: skip
ME = [("High Card\n189", [223, 676, 157, 142]), ("", [221, 674, 161, 146])]


def seen(*more):
    return view([(label, box, label) for label, box in [*BOTS, *more, *ME]])


def test_between_hands():
    v = seen(("Pair", [30, 486, 22, 16]), ("0", [367, 480, 15, 28]), ("Next hand", [20, 604, 362, 50]))
    assert v.next_hand and not v.mine and v.full
    assert v.stacks == {0: 612, 1: 41, 2: 333, 3: 183, 4: 279} and v.stack == 189 and v.pot == 0


def test_my_turn():
    v = seen(
        ("Call 4", [20, 604, 148, 50]), ("Raise 10", [176, 604, 148, 50]), ("6", [274, 261, 8, 14]),
        ("Fold", [36, 160, 26, 14]), ("13", [360, 480, 22, 28]),
    )  # fmt: skip
    assert v.mine and v.price == 4 and v.raise_button[0] == "Raise 10" and not v.next_hand
    assert v.bets == {3: 6} and v.folded == {0} and v.pot == 13


def test_amounts():
    assert [amount(t) for t in ("Call 1.5K", "4M", "22,330", "Check", "")] == [1500, 4_000_000, 22_330, 0, 0]


def test_seats_go_by_place_and_not_by_the_order_of_the_labels():
    v = view([(label, box, label) for label, box in reversed([*BOTS, *ME])])
    assert v.names == ["Akash", "James", "Leo", "Emir", "Ruby"] and v.stacks[0] == 612 and v.stacks[4] == 279


def test_a_call_for_everything_costs_the_whole_stack():
    v = seen(("All In", [20, 604, 362, 50]))
    assert v.mine and v.price == v.stack == 189
