# How it works

One turn, from the screen to the touch:

1. **Read the labels.** The table's names, stacks, bets and buttons come from the iPhone's accessibility service, the one VoiceOver uses.
2. **Read the cards.** Offsuit's cards have no labels, so they are read from a screenshot, and only when new cards are due.
3. **Rebuild the betting.** The screen shows chips, not moves. The tracker works out who did what.
4. **Decide.** Sharingan gets the whole hand and answers with the odds of each move. One is drawn from those odds.
5. **Touch.** Buttons are pressed through accessibility. Folding is a finger swipe, and bet sizes are set by dragging the slider.

## Reading the phone: `ax.rs` and `phone.rs`

Tools usually subscribe to the accessibility service and wait for the phone to push a whole screen, which takes 1 to 2.5 seconds. This one keeps the connection open and sends its own requests: which element is under this point, which app does it belong to, what are its children.

A whole screen would still take one round trip for each level of the tree. So it asks about every element that was there last time in the same go, and then only about the new ones. That brings a reading down to one or two round trips: 13 to 19 ms for Offsuit's home screen, on an iPhone 16 Pro.

The link itself is a private network over the cable, from the [idevice](https://github.com/jkcoxson/idevice) library. Large packets get lost on it, so they are kept under 4 KB.

## Reading the cards: `cards.rs`

The app draws every card in the same place and in the same font. So nothing has to be recognised in general: each rank is compared with a stored shape, and the suit is told by its colour and outline. It needs no text recognition and no model, and takes a few milliseconds on top of the screenshot, which takes the phone about 200.

The price is that the places are only known for one screen size, 402 x 874 points.

## Following the hand: `tracker.rs`

The bots can act faster than the screen can be read, so moves are missed. The tracker knows whose turn it must be, and looks for the moves that lead from one reading to the next. If more than one story fits, it says that it is lost, and the pilot only checks or folds for the rest of that hand.

`tests/tracker.rs` plays 50,000 random hands in a simulator that hides up to 30% of the readings. The rebuilt history has to be right, or be reported as lost.

Two things that Offsuit does are easy to trip over:

- The pot is counted up chip by chip, so it is only believed once it has stopped changing.
- A bot that goes broke sits out the next hand, although new chips appear next to its name while that hand is played.

When it does get lost, the last 20 readings go into the log of the game, so that the reason can be found.

## Deciding: `engine.rs`

[Sharingan](https://github.com/markokraemer/poker-sharingan) by Marko Kraemer is an open reproduction of Pluribus, the first AI to beat professionals at six-player no-limit hold'em. It learned by playing against itself, and it is not a language model. Its engine is linked into this program.

The normal setting uses its smallest published version, `B-local-2e10`:

- **Before the flop and on the flop** the answer comes from the trained strategy, in a few milliseconds before the flop.
- **On the turn and river** it is solved live: the engine estimates which cards each opponent can hold, and works out a strategy for this exact spot.

When a hand leaves what the model knows, the engine falls back to a simple hand-strength rule. That rule treats opponents as if they held random cards, so here it may call, but never raise.

## Being ready early: `player.rs`

While the bots are still acting, the likely ways that the turn can come round are already sent to the model, two at a time. The real question never waits for them. So before the flop, the answer is normally there before the buttons are.

Every situation gets a fixed random draw. An answer that was prepared early is therefore the same one it would have given later.

`tests/player.rs` plays whole games against a pretend Offsuit, at all eight stakes: it finds its cards, presses the buttons, drags the slider, and compares every move with what happened at the table.

## Jev: `control.rs`

Jev is a small and fast model from [OpenCode Go](https://opencode.ai). It also picks the control for every touch, from a numbered list. The program already knows the right control, so the pick is timed and compared, and never acted on when it is wrong.

Each question goes over the internet and takes 0.2 to 1 seconds. So the picks are asked for ahead of time as well, as soon as Sharingan has decided. Before the flop they normally cost no time. It is there to test the idea of letting a fast model steer screens that have no rules written for them.

## The interface: `ui/`

It is built with [OpenTUI](https://opentui.com). The game runs beside it and only sends it news, so drawing never slows down play. `cargo run --example screenshot -- pictures` draws every page as an SVG, without a terminal or a phone.

## Changing itself: `improve.rs`

`offsuit-pilot improve` starts Claude Code with the instructions in [`src/improve.md`](../src/improve.md), in a copy of the source. Claude asks for permission as it always does. Afterwards the program itself, not Claude, runs all tests, adds its own copy of `tests/safety.rs`, builds the new version, and asks before it installs it.
