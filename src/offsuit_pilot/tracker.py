"""Rebuilds the betting history of a hand, move by move.

The poker model needs to know everything that has happened, but the screen only shows the chips in front of each player
right now, and the bots often act faster than it can be read. So this follows whose turn it must be, and works out the
moves that lead from one reading to the next. When more than one story fits, it says so (Lost) instead of guessing.

Seats 0 to 4 are the bots, from left to right, and 5 is me. Play goes round in that order.
"""

import collections
import copy
import itertools

ME = 5


class Lost(Exception):
    """The readings do not fit together."""


def deal(last_blinds, bets):
    """A new hand, worked out from the last hand's blinds, for when a blind's label is missing. None if it cannot be."""
    if not last_blinds:
        return None
    small, big = ((seat + 1) % 6 for seat in last_blinds)
    if bets.get(small, 1) < 1 or bets.get(big, 2) < 2 or any(v == 1 and s != small for s, v in bets.items()):
        return None
    return Hand({s: v for s, v in ((small, 1), (big, 2)) if s != ME})


class Hand:
    def __init__(self, bets, seats=range(6)):
        """bets: the first bets shown, by bot seat. The seats holding 1 and 2 are the blinds; a missing one is me."""
        seats = sorted(seats)
        if len(seats) < 3:
            raise Lost("fewer than three players")
        small = next((s for s, v in bets.items() if v == 1), None)
        big = next((s for s, v in bets.items() if v == 2), None)
        if small is None and big is None:
            raise Lost("no blinds seen")
        after = lambda s, k: seats[(seats.index(s) + k) % len(seats)]
        if small is None:
            small = after(big, -1)
        if big is None:
            big = after(small, 1)
        if after(small, 1) != big or (small not in bets and small != ME) or (big not in bets and big != ME):
            raise Lost(f"blinds do not fit: {bets}")
        self.order = [after(small, k) for k in range(len(seats))]
        self.button = self.order[-1]
        self.seats = seats
        self.live, self.allin, self.hist, self.total = set(seats), set(), [], {s: 0 for s in seats}
        self.put = {s: 0 for s in seats}
        self.put[small], self.put[big] = 1, 2
        self.cur, self.jump = 2, 2  # the bet to match, and the smallest allowed raise step
        self.street, self.paid, self.settled = 0, 0, True
        self.queue = self.order[2:] + self.order[:2]
        self.began = {s: collections.Counter() for s in seats}  # stack before the blinds, by how often it was read

    @property
    def over(self):
        return len(self.live) < 2

    @property
    def turn(self):
        return self.queue[0] if self.queue else None

    def copy(self):
        return copy.deepcopy(self)

    def apply(self, seat, kind, to=None):
        if self.turn != seat:
            raise Lost(f"seat {seat} acted, expected {self.turn}")
        self.queue.pop(0)
        if kind == "fold":
            self.live.discard(seat)
        elif kind == "call":
            self.put[seat] = self.cur if to is None else to
        elif kind == "raise":
            self.jump = max(self.jump, to - self.cur)
            self.cur = self.put[seat] = to
            k = self.order.index(seat)
            self.queue = [s for s in self.order[k + 1 :] + self.order[:k] if s in self.live and s not in self.allin]
        self.hist.append([seat, kind] + ([to] if kind == "raise" else []))
        self.advance()

    def advance(self):
        self.queue = [s for s in self.queue if s in self.live and s not in self.allin]
        if self.over:
            self.queue = []
            return
        can = [s for s in self.live if s not in self.allin]
        if len(can) == 1 and self.put[can[0]] >= self.cur:
            self.queue = []
        if not self.queue and self.street < 3:
            self.settled = not any(self.put.values())
            self.paid += sum(self.put.values())
            for s in self.seats:
                self.total[s] += self.put[s]
                self.put[s] = 0
            self.cur, self.jump, self.street = 0, 2, self.street + 1
            self.queue = [s for s in self.order if s in self.live and s not in self.allin] if len(can) > 1 else []

    def see(self, bets, stacks, folded, pot, mine):
        """One reading: bets and stacks by bot seat, seats with a Fold label, the pot label, and whether my buttons are up."""
        self.steps(bets, stacks, folded, pot, mine)
        if self.settled and not self.over:
            for s, v in stacks.items():
                if s in self.began and bets.get(s, 0) == self.put[s]:
                    self.began[s][v + self.put[s] + self.total[s]] += 1

    def steps(self, bets, stacks, folded, pot, mine):
        for _ in range(40):
            if self.over:
                return
            if not self.settled:
                if any(bets.values()) and pot < self.paid:
                    return  # last round's chips are still in front of the players
                self.settled = True
            p = self.turn
            if p is None or p == ME:
                return
            shown = bets.get(p, 0)
            if not any(bets.values()) and pot > self.paid and any(self.put.values()):
                self.collected(pot, stacks, folded)
                continue
            if shown > self.put[p]:
                broke = stacks.get(p) == 0
                if broke:
                    self.allin.add(p)
                self.apply(p, "raise" if shown > self.cur else "call", shown)
                continue
            later = [s for s in self.queue[1:] if s != ME and (bets.get(s, 0) > self.put[s] or s in folded)]
            if p in folded or later or mine:
                self.apply(p, "fold" if self.cur > self.put[p] or p in folded else "check")
                continue
            return

    def collected(self, pot, stacks, folded):
        """The chips went to the pot before the last answers were seen: find the folds and calls that add up."""
        extra = pot - self.paid - sum(self.put.values())
        left = list(self.queue)
        if ME in left:
            raise Lost("round ended before my turn")
        # What each of them had behind before answering, and so what a call costs them.
        base = {s: self.start(s) - self.total[s] - self.put[s] for s in left if self.began[s]}
        cost = {s: min(self.cur - self.put[s], base.get(s, self.cur)) for s in left}
        fits = []
        for how in itertools.product((0, 1), repeat=len(left)):
            moves = dict(zip(left, how))
            if any(c and (not cost[s] or s in folded) for s, c in moves.items()):
                continue
            if sum(cost[s] for s, c in moves.items() if c) == extra:
                fits.append(moves)
        if len(fits) > 1:  # the callers' stacks went down, and the others' did not
            fits = [
                moves
                for moves in fits
                if all(s in base and s in stacks and (stacks[s] < base[s]) == bool(c) for s, c in moves.items())
            ]
        if len(fits) != 1:
            raise Lost(f"{len(fits)} ways to explain the pot")
        for s, c in fits[0].items():
            if c and stacks.get(s) == 0:
                self.allin.add(s)
            if c:
                self.apply(s, "call", self.put[s] + cost[s])
            else:
                self.apply(s, "check" if self.cur == self.put[s] else "fold")

    def start(self, seat):
        """The stack this seat began the hand with: the value that was read most often."""
        return self.began[seat].most_common(1)[0][0]

    def price(self):
        return self.cur - self.put[ME]

    def request(self, hole, board, stacks, seed):
        """The question for the poker model. stacks: the chips everyone has behind now."""
        have = {
            s: self.start(s) if self.began[s] else max(stacks.get(s, 0) + self.total[s] + self.put[s], 1)
            for s in self.seats
        }
        history = []
        for seat, kind, *to in self.hist:
            if kind == "raise" and to[0] >= have[seat]:
                history.append({"seat": seat, "type": "all_in"})
            else:
                history.append({"seat": seat, "type": kind, **({"to": to[0]} if to else {})})
        return {
            "small_blind": 1,
            "big_blind": 2,
            "button_seat": self.button,
            "hero_seat": ME,
            "hole_cards": hole,
            "board": board,
            "players": [{"seat": s, "stack_start": have[s]} for s in self.seats],
            "history": history,
            "options": {"seed": seed},
        }

    def futures(self, most=8):
        """Likely ways the turn reaches me, when the bots before me fold, check or call. Most folds first."""
        if self.over or not self.settled or ME not in self.queue:
            return []
        before = self.queue[: self.queue.index(ME)]
        out = []
        for how in sorted(itertools.product((0, 1), repeat=len(before)), key=sum)[:most]:
            h = self.copy()
            try:
                for s, c in zip(before, how):
                    if h.turn != s:
                        raise Lost("order")
                    h.apply(s, "check" if h.cur == h.put[s] else "call" if c else "fold")
                if h.turn == ME and h.street == self.street and h.hist not in [x.hist for x in out]:
                    out.append(h)
            except Lost:
                pass
        return out
