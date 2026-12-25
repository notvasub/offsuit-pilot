"""Plays hands: follows the table, asks the poker model, and carries out its decision.

While the bots are still acting, the likely ways that my turn can come are already sent to the model. So most decisions
are ready before the buttons appear, and the time that is left is reading the screen and touching it.
"""

import asyncio
import collections
import json
import time
import zlib
from concurrent.futures import ThreadPoolExecutor

from offsuit_pilot import cards, control
from offsuit_pilot.config import Problem
from offsuit_pilot.engine import Engine
from offsuit_pilot.phone import Phone
from offsuit_pilot.screen import View, amount, bet_menu, bet_menu_button, view
from offsuit_pilot.tracker import ME, Hand, Lost, deal

BOARD_CARDS = (0, 3, 4, 5)  # by street
STUCK = 90  # seconds without progress before giving up
COUNTING = 0.3  # seconds that the pot must stay the same: Offsuit counts it up chip by chip
DOUBT = 0.7  # seconds that the table may contradict the notes, for example while a label is missing


class Player:
    def __init__(self, phone: Phone, engine: Engine, tell, use_jev: bool = False, film=None):
        """tell(kind, **facts) hears about everything that happens; the display and the log are built on it."""
        self.phone, self.engine, self.tell, self.use_jev, self.film = phone, engine, tell, use_jev, film
        self.pool = ThreadPoolExecutor(12)
        self.answers, self.picks = {}, {}
        self.hand, self.hole, self.board, self.blinds, self.last = None, None, [], None, View()
        self.pot, self.doubt, self.readings = (0, 0.0), None, collections.deque(maxlen=20)

    # ------------------------------------------------------------ asking ahead

    def once(self, cache, key, work):
        if key not in cache:
            cache[key] = self.pool.submit(work)
        return cache[key]

    def ask(self, hand: Hand, stacks: dict):
        # The same situation always gets the same random draw, so an answer prepared ahead is the final one.
        seed = zlib.crc32(json.dumps([self.hole, self.board, hand.hist]).encode())
        question = hand.request(self.hole, self.board, stacks, seed)
        return self.once(self.answers, json.dumps(question), lambda: self.engine.decide(question))

    def pick(self, want: str, listed: dict):
        return self.once(self.picks, want + json.dumps(listed), lambda: control.jev(want, listed))

    def look_ahead(self) -> None:
        """Asks about the situations that are likely when my turn comes."""
        hand, v = self.hand, self.last
        if not hand or not self.hole or len(self.board) != BOARD_CARDS[hand.street]:
            return
        for future in hand.futures():
            calls = {s: future.put[s] - hand.put[s] for s in hand.seats}  # still in the stacks that are shown now
            answer = self.ask(future, {**{s: v.stacks[s] - calls[s] for s in hand.seats if s != ME}, ME: v.stack})
            if self.use_jev and not hasattr(answer, "followed"):
                answer.followed = True
                answer.add_done_callback(lambda a, price=future.price(): self.pick_ahead(a, price))

    def pick_ahead(self, answer, price) -> None:
        if not answer.exception() and answer.result()["act"] in ("fold", "check", "call"):
            self.pick(control.goal(answer.result()["act"]), control.controls(price, "the minimum", True))

    # ------------------------------------------------------------ cards

    @property
    def cards_due(self) -> bool:
        hand = self.hand
        if not hand or hand.over or not hand.settled or ME not in hand.live:
            return False
        return self.hole is None or len(self.board) < BOARD_CARDS[hand.street]

    async def watch_cards(self) -> None:
        """Takes a screenshot only when new cards are due."""
        while True:
            hand = self.hand
            if not self.cards_due:
                await asyncio.sleep(0.01)
                continue
            seen = await self.read_cards()
            if self.hand is not hand:
                continue
            if not seen or len(seen[1]) != BOARD_CARDS[hand.street] or (self.hole and seen[0] != self.hole):
                await asyncio.sleep(0.03)
                continue
            self.hole, self.board = seen
            self.tell("cards", hole=self.hole, board=self.board)
            self.look_ahead()

    async def read_cards(self):
        """My cards and the board, or None while any of them cannot be read."""
        picture = await self.phone.look()
        hole, board = await asyncio.to_thread(cards.table, picture)
        everything = hole + board
        if None in everything or "?" in "".join(everything) or len(set(everything)) != len(everything):
            return None
        return hole, board

    # ------------------------------------------------------------ playing

    async def play(self, hands: int) -> list[dict]:
        """Plays from a table that shows "Next hand", or from one that has just been opened."""
        log, watcher = [], asyncio.create_task(self.watch_cards())
        try:
            while True:
                v = await self.wait_for_next_hand(first=not log)
                if log:
                    await asyncio.sleep(0.4)  # the chips are still being counted
                    v = view((await self.phone.read())[0])
                    log[-1]["end"] = v.stack
                    self.tell("hand_end", **{k: log[-1][k] for k in ("hand", "start", "end")})
                    if self.film:
                        await asyncio.sleep(1.5)  # so that the end can be seen
                        await self.film.stop()
                if len(log) == hands or (log and v.stack <= 0):
                    return log
                stack = v.stack
                if self.film:
                    await self.film.start(len(log) + 1)
                if v.next_hand:
                    await self.phone.press(v.next_hand)
                # Bots without chips sit out the next hand, although new chips appear next to their names during it.
                v = await self.new_deal({seat for seat, chips in v.stacks.items() if not chips})
                log.append({"hand": len(log) + 1, "start": stack, "turns": []})
                self.tell("hand_start", hand=len(log), stack=log[-1]["start"], names=v.names)
                await self.play_hand(log[-1], watcher)
        finally:
            watcher.cancel()
            self.pool.shutdown(wait=False, cancel_futures=True)

    async def wait_for_next_hand(self, first: bool) -> View:
        start = time.monotonic()
        while time.monotonic() - start < STUCK:
            boxes, _ = await self.phone.read()
            v = view(boxes)
            if v.next_hand or (first and v.full and v.bets):
                return v
        raise Problem("The table has not moved for a while, so I stopped. Nothing is running any more.")

    async def new_deal(self, broke: set) -> View:
        """Waits for the blinds and starts following the hand."""
        self.hand, self.hole, self.board = None, None, []
        self.answers.clear()
        self.readings.clear()
        self.pot, self.doubt = (0, 0.0), None
        start = time.monotonic()
        while time.monotonic() - start < STUCK:
            v = view((await self.phone.read())[0])
            if v.bets and v.full:
                break
        else:
            raise Problem("No cards were dealt, so I stopped.")
        self.last = v
        broke -= set(v.bets)
        try:
            self.hand = Hand(v.bets, set(range(6)) - broke)
        except Lost:  # a blind's label can be missing for a moment; the blinds move one seat every hand
            self.hand = None if broke else deal(self.blinds, v.bets)
        if broke:  # who gets the next blinds is not certain then
            self.blinds = None
        elif self.hand:
            self.blinds = self.hand.order[:2]
        elif self.blinds:
            self.blinds = [(seat + 1) % 6 for seat in self.blinds]
        return v

    async def play_hand(self, log: dict, watcher) -> None:
        since, moved, before, missed = None, time.monotonic(), None, 0
        while time.monotonic() - moved < STUCK:
            if watcher.done():
                watcher.result()
            boxes, read_ms = await self.phone.read()
            now, v = time.perf_counter(), view(boxes)
            if v.next_hand:
                return
            if not v.full:
                continue
            if (v.bets, v.stacks, v.pot) != before:
                before, moved = (v.bets, v.stacks, v.pot), time.monotonic()
            self.last = v
            self.follow(v, log)
            if not v.mine:
                since = None
                continue
            since = since or now
            decision, ahead = await self.decide(v, now - since, log)
            if not decision:
                continue
            hand = self.hand
            did, to, touched, picks = await self.carry_out(decision, v, boxes)
            if not await self.landed(v):
                missed += 1
                if missed > 1:
                    raise Problem("Offsuit does not react to my touches, so I stopped. It is your turn.")
                since = None
                continue
            missed = 0
            if hand:
                self.apply(hand, did, to, v)
            facts = {
                "hole": self.hole, "board": self.board, "price": v.price, "pot": v.pot + sum(v.bets.values()), "by": decision["by"],
                "wanted": decision["act"], "did": did, "to": to, "odds": decision["odds"], "model_ms": decision["ms"], "ahead": ahead,
                "turn_to_touch_ms": round((touched - since) * 1000 + read_ms), "jev": picks,
            }  # fmt: skip
            log["turns"].append(facts)
            self.tell("acted", **facts)
            since, moved = None, time.monotonic()
        raise Problem("The table has not moved for a while, so I stopped. Nothing is running any more.")

    async def landed(self, before: View) -> bool:
        """Whether Offsuit took my move: my buttons go away, or the chips change."""
        start = time.monotonic()
        while time.monotonic() - start < 2.5:
            boxes, _ = await self.phone.read()
            v = view(boxes)
            changed = (v.price, v.stack, v.pot) != (before.price, before.stack, before.pot)
            if v.next_hand or (v.full and not bet_menu(boxes) and (not v.mine or changed)):
                return True
        return False

    def follow(self, v: View, log: dict) -> None:
        hand, now = self.hand, time.monotonic()
        if v.pot != self.pot[0]:
            self.pot = v.pot, now
        reading = [v.bets, v.stacks, sorted(v.folded), v.pot, v.mine]
        if not self.readings or self.readings[-1] != reading:
            self.readings.append(reading)
        if not hand or ME not in hand.live or (not v.bets and now - self.pot[1] < COUNTING):
            return
        before = len(hand.hist)
        try:
            hand.copy().see(v.bets, v.stacks, v.folded, v.pot, v.mine)  # on a copy, because it can fail halfway
        except Lost as error:
            self.doubt = self.doubt or now
            if now - self.doubt > DOUBT:
                self.lose_track(str(error), log)
            return
        self.doubt = None
        hand.see(v.bets, v.stacks, v.folded, v.pot, v.mine)
        if len(hand.hist) != before:
            self.look_ahead()

    def lose_track(self, why: str, log: dict) -> None:
        moves = self.hand.hist
        self.hand, log["lost"] = None, why
        self.tell("lost", why=why, moves=moves, readings=list(self.readings))
        self.tell("note", text=f"I lost track of the betting in this hand ({why}), so I will only check or fold.")

    def apply(self, hand: Hand, did: str, to, v: View) -> None:
        if (did == "raise" and to >= v.stack + hand.put[ME]) or (did == "call" and v.price >= v.stack):
            hand.allin.add(ME)
        if did == "raise":
            hand.apply(ME, did, to)
        elif did == "call":
            hand.apply(ME, did, hand.put[ME] + v.price)
        else:
            hand.apply(ME, did)

    async def decide(self, v: View, waited: float, log: dict):
        """Returns (decision, whether it was ready before my turn). A decision of None means: read the table again."""
        hand = self.hand
        if hand and hand.turn == ME and hand.settled and self.hole and len(self.board) == BOARD_CARDS[hand.street]:
            if "Check" not in v.buttons and min(hand.price(), v.stack) != v.price:
                if waited > 0.5:
                    self.lose_track("the price to call is not what it should be", log)
                return None, False
            answer = self.ask(hand, {**v.stacks, ME: v.stack})
            ready = answer.done()
            decision = dict(await asyncio.wrap_future(answer))
            if decision["by"] is None:
                # The model's own simple rule answered. It thinks opponents hold random cards, so it raises too much.
                decision["by"] = "rule"
                if decision["act"] in ("raise", "all_in"):
                    decision["act"] = "call"
        elif hand and waited < 3:
            return None, False  # the cards or the bots' last moves are still coming in
        else:
            if hand:
                self.lose_track("the table and my notes do not agree", log)
            decision, ready = {"by": "safe", "act": "fold", "to": None, "odds": {}, "ms": 0}, False
        act = decision["act"]
        if act == "all_in":
            act, decision["to"] = "raise", v.stack + (hand.put[ME] if hand else 0)
        if act not in ("fold", "check", "call", "raise") or (act == "raise" and not decision["to"]):
            act = "fold"
        if act in ("fold", "call") and "Check" in v.buttons:
            act = "check"
        if act == "check" and "Check" not in v.buttons:
            act = "call" if decision["by"] in ("table", "search") else "fold"
        if act == "raise" and not v.raise_button:
            act = "check" if "Check" in v.buttons else "call"
        return {**decision, "act": act}, ready

    # ------------------------------------------------------------ touching

    async def carry_out(self, decision: dict, v: View, boxes):
        """Touches the controls. Returns (what was done, chips, when the first touch started, Jev's picks)."""
        act, picks = decision["act"], []

        async def compare(want, listed, right):
            """Jev's pick next to the right one. Jev is only waited for if it was asked for, and never obeyed blindly."""
            if not self.use_jev:
                return
            start = time.perf_counter()
            try:
                choice, ms = await asyncio.wait_for(asyncio.wrap_future(self.pick(want, listed)), 3)
            except Exception as error:
                self.tell("note", text=f"No answer from Jev ({type(error).__name__}); going on without it.")
                return
            waited = round((time.perf_counter() - start) * 1000)
            picks.append({"pick": choice, "ok": choice == right, "ms": ms, "waited_ms": waited})

        if act != "raise":
            await compare(
                control.goal(act), control.controls(v.price, "the minimum", True), "4" if act == "fold" else "1"
            )
            touched = time.perf_counter()
            if act == "fold":
                await self.phone.fold()
            else:
                button = v.buttons.get("Check" if act == "check" else "Call") or v.buttons.get("All")
                await self.phone.press(button[1])
            return act, None, touched, picks

        hand = self.hand
        most = v.stack + hand.put[ME]
        least = min(max(2, hand.cur + hand.jump), most)
        to = max(int(decision["to"]), least)
        if to >= most:
            to = most
        else:  # the slider moves one big blind at a time
            to = least if to - least <= 1 else min(least + 2 * round((to - least) / 2), most)
        shown = amount(v.raise_button[0])  # the button keeps the last amount, so it need not be the least
        want, quick = control.goal("raise", to), to == shown
        await compare(want, control.controls(v.price, shown, hand.cur > 0), "2" if quick else "3")
        touched = time.perf_counter()
        if quick:
            await self.phone.press(v.raise_button[1])
            return "raise", to, touched, picks
        await self.phone.press(bet_menu_button(boxes))
        menu, low, high = await self.menu(), least, max(most, least + 1)
        aim = 136 + 184 * (to - low) / (high - low)
        if menu.shown != to:
            await compare(want, control.sizes(menu.shown, to), "2")
        for _ in range(5):
            if menu.shown == to:
                break
            await self.phone.slide(menu.knob_x, min(max(aim, 110), 330), 574)
            await asyncio.sleep(0.08)
            menu = await self.menu()
            aim += 184 * (to - menu.shown) / (high - low)
        if abs(menu.shown - to) > max(2, to * 0.03):
            raise Problem(f"The bet slider shows {menu.shown} instead of {to}. I did not confirm it; it is your turn.")
        # The slider moves two chips at a time, so what it shows can be a step away from what was wanted.
        await compare(control.goal("raise", menu.shown), control.sizes(menu.shown, menu.shown), "1")
        await self.phone.press(menu.confirm)
        return "raise", menu.shown, touched, picks

    async def menu(self):
        start = time.monotonic()
        while time.monotonic() - start < 4:  # longer than it takes to notice that the labels are gone
            if found := bet_menu((await self.phone.read())[0]):
                return found
        raise Problem("The bet size menu did not open. I did not bet; it is your turn.")
