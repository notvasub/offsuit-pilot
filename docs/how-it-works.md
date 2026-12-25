# How it works

One turn, from the screen to the touch:

1. **Read the labels.** The table's names, stacks, bets and buttons come from the iPhone's accessibility service, the one VoiceOver uses.
2. **Read the cards.** Offsuit's cards have no labels, so they are read from a screenshot, and only when new cards are due.
3. **Rebuild the betting.** The screen shows chips, not moves. The tracker works out who did what.
4. **Decide.** Sharingan gets the whole hand and answers with the odds of each move. One is drawn from those odds.
5. **Touch.** Buttons are pressed through accessibility. Folding is a finger swipe, and bet sizes are set by dragging the slider.

## Reading the phone: `axlive.py`

Tools usually subscribe to the accessibility service and wait for the phone to push a whole screen, which takes 1 to 2.5 seconds. This one keeps the connection open and sends its own requests: which element is under this point, which app does it belong to, what are its children. All requests for one level of the tree go out together, so a screen takes a few round trips instead of one per element.

On an iPhone 16 Pro with iOS 27.0.1 a whole Settings page took 69 to 97 ms (the middle value for each of ten pages, 25 reads each).

## Reading the cards: `cards.py`

The app draws every card in the same place and in the same font. So nothing has to be recognised in general: each rank is compared with a stored shape, and the suit is told by its colour and outline. It needs no text recognition and no model.

The price is that the places are only known for one screen size, 402 x 874 points.

## Following the hand: `tracker.py`

The bots can act faster than the screen can be read, so moves are missed. The tracker knows whose turn it must be, and looks for the moves that lead from one reading to the next. If more than one story fits, it says that it is lost, and the bot only checks or folds for the rest of that hand.

`tests/test_tracker.py` plays 12,000 random hands in a simulator that hides up to 30% of the readings. The rebuilt history has to be right, or be reported as lost.

Two things that Offsuit does are easy to trip over:

- The pot is counted up chip by chip, so it is only believed once it has stopped changing.
- A bot that goes broke sits out the next hand, although new chips appear next to its name while that hand is played.

When it does get lost, the last 20 readings go into the log of the run, so that the reason can be found.

## Deciding: `engine.py`

[Sharingan](https://github.com/markokraemer/poker-sharingan) by Marko Kraemer is an open reproduction of Pluribus, the first AI to beat professionals at six-player no-limit hold'em. It learned by playing against itself, and it is not a language model.

This project uses its smallest published version, `B-local-2e10`:

- **Before the flop and on the flop** the answer comes from the trained strategy, in a few milliseconds before the flop.
- **On the turn and river** it is solved live: the server estimates which cards each opponent can hold, and works out a strategy for this exact spot.

When a hand leaves what the model knows, its server falls back to a simple hand-strength rule. That rule treats opponents as if they held random cards, so here it may call, but never raise.

## Being ready early: `player.py`

While the bots are still acting, the likely ways that the turn can come round are already sent to the model. So before the flop, the answer is normally there before the buttons are.

Every situation gets a fixed random draw. An answer that was prepared early is therefore the same one it would have given later.

## Jev, optional: `control.py`

With `--jev`, a small and fast model from [OpenCode Go](https://opencode.ai) also picks the control for every touch, from a numbered list. The bot already knows the right control, so the pick is timed and compared, and never acted on when it is wrong. It costs time, because each question goes over the internet. It is there to test the idea of letting a fast model steer screens that have no rules written for them.
