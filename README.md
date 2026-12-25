<h1 align="center">Offsuit Pilot</h1>

<p align="center">
  <b>A poker AI that plays on a real iPhone, over a USB cable.</b><br>
  No jailbreak. No app or profile on the phone. No language model making the poker decisions.
</p>

<p align="center">
  <a href="https://github.com/notvasub/offsuit-pilot/actions/workflows/test.yml"><img alt="Tests" src="https://github.com/notvasub/offsuit-pilot/actions/workflows/test.yml/badge.svg"></a>
  <a href="LICENSE"><img alt="License: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue"></a>
  <img alt="Python 3.11 or later" src="https://img.shields.io/badge/python-3.11%2B-blue">
  <img alt="iOS 27 or later" src="https://img.shields.io/badge/iOS-27%2B-black">
</p>

<p align="center">
  <img alt="The phone on the left plays ace-queen by itself: it calls twice, then folds to a bet on the flop. On the right are the odds the AI gave each move." src="docs/media/demo.gif" width="860">
</p>

Offsuit Pilot reads the table of the poker app [Offsuit](https://apps.apple.com/app/id6446099491), asks a self-taught poker model what to do, and touches the screen like a finger would. It plays the app's own bots, with play chips.

- **Quick.** Before the flop it folds or calls 0.06 to 0.34 seconds after its turn comes. A whole screen is read in about 0.08 seconds.
- **A real poker model.** [Sharingan](https://github.com/markokraemer/poker-sharingan) learned by playing against itself. On the turn and river it solves the hand live, on your Mac.
- **Follows every bet.** It rebuilds the whole betting history from what is on the screen, and says so when it cannot.
- **Shows its thinking.** The terminal shows the odds of every move, and `--record` saves videos made by the phone itself.
- **Careful.** It never presses "Skip hand" or a buy button, never joins a table with real people, and asks before it buys in.

## Get started

You need:

| | |
| --- | --- |
| **A Mac** | With Apple silicon, about 34 GB of free disk space, and Apple's command line tools. Tested on macOS 26 with 24 GB of memory. |
| **An iPhone** | With iOS 27 or later, a screen of 402 x 874 points ([which are those?](#other-iphones)), and a USB cable that carries data |
| **Offsuit** | Installed on the phone and past its welcome screens |

### 1. Turn on Developer Mode

On the iPhone, open **Settings > Privacy & Security > Developer Mode** and turn it on. The phone restarts and asks you to confirm.

If the switch is not there, go on with step 2: the setup makes it appear.

### 2. Install

Connect the phone, unlock it, and run this in Terminal:

```bash
curl -fsSL https://raw.githubusercontent.com/notvasub/offsuit-pilot/main/install.sh | sh
```

This installs the program, builds the poker engine and downloads its model. **The model is 28 GB**, so leave it running. If it is interrupted, run `offsuit-pilot setup` and it goes on from there.

Tap **Trust** on the phone if it asks.

### 3. Play

Double-click **Offsuit Pilot** in the Applications folder of your home folder, or run:

```bash
offsuit-pilot play --hands 10
```

It opens Offsuit, goes to **AI Arena**, sets the lowest stakes, and asks before it sits down.

<p align="center">
  <img alt="The terminal shows the cards, the odds of each move and the results so far" src="docs/media/terminal.svg" width="620">
</p>

## Commands

| Command | What it does |
| --- | --- |
| `offsuit-pilot` | Opens a small menu |
| `offsuit-pilot play -n 20` | Plays 20 hands |
| `offsuit-pilot play --record videos` | Also saves a video of every hand, made by the phone itself, in the folder `videos` |
| `offsuit-pilot play --jev` | Has the small Jev model pick every control as well. Needs an [OpenCode Go](https://opencode.ai) key in `OPENCODE_API_KEY`. |
| `offsuit-pilot doctor` | Checks the engine and the phone |
| `offsuit-pilot setup --model FILE --tables FOLDER` | Uses a copy of the model that you already have |
| `offsuit-pilot uninstall` | Deletes everything the setup made |

Press Ctrl+C to stop at any time.

## How it works

```mermaid
flowchart TB
  A[iPhone] -- labels, over USB --> B[Screen reader]
  A -- screenshot, only for new cards --> C[Card reader]
  B --> D[Betting tracker]
  C --> E
  D -- the whole hand --> E[Sharingan]
  E -- odds of each move --> F[Control]
  F -- press, swipe or drag --> A
```

There are two ideas behind the speed:

1. **Ask the phone for exactly what is needed.** Tools usually wait 1 to 2.5 seconds for the phone to push a whole screen. This keeps one connection open and asks for the elements itself, many at a time.
2. **Think while the others act.** The likely ways that the turn can come round are sent to the model early, so the answer is usually there first.

### Measured

On an iPhone 16 Pro with iOS 27.0.1 and a Mac with 24 GB of memory. "Time to touch" runs from the first reading that shows the bot's buttons, that reading included, to the start of the first touch.

| What | Time | Measured |
| --- | --- | --- |
| Reading a whole screen of labels | 0.07 to 0.10 s | ten Settings pages, 25 reads each, middle value for each page |
| The same, waiting for the phone to send it | 1.2 s | the same pages, once each |
| Time to touch, folds and calls before the flop | **0.14 s**, from 0.06 to 0.34 s | middle value of 28 turns at the bot table |
| Time to touch, checks, calls and folds after the flop | 0.07 to 1.0 s | 5 turns, some of them solved live |
| Time to touch, bets and raises | 0.7 to 1.7 s | 4 turns with `--jev`, including the wait for its answers |

Apart from the bets and raises, everything was played without `--jev`, which adds time. These are small samples from a few sessions, not a benchmark. Turns where it had lost track of the betting are left out.

[More about each part](docs/how-it-works.md)

## Is it any good?

It plays a careful, sensible game, but **nobody has measured how well it does against Offsuit's bots**. A few dozen hands say almost nothing: luck is far bigger than skill over so few.

What is known is about the model. Sharingan follows the method of Pluribus, the first AI to beat professionals at six-player no-limit hold'em. This project uses its smallest version, which knows fewer bet sizes. Its author describes the models as research baselines with known weaknesses.

It folds a lot. At a table for six that is normal: when everyone before it has folded, it plays 17% of its hands from the first seat and 44% from the dealer's seat (600 random hands each).

## Other iPhones

The places of the cards and buttons are only known for screens of **402 x 874 points: iPhone 16 Pro, iPhone 17 and iPhone 17 Pro**. It has only been tested on an iPhone 16 Pro with iOS 27.0.1.

On any other size it stops before touching anything. Adding one is the [most wanted contribution](CONTRIBUTING.md#most-wanted-other-screen-sizes).

## Is it safe?

- **For your phone:** nothing is installed on it as an app or profile. It does need Developer Mode, and it loads Apple's developer image, the one Xcode uses, which may stay there after a restart. To load it, Apple's signing server is sent an identifier of the phone, over a connection that is not encrypted. Developer Mode lowers some of the phone's protection, so [undo both](docs/troubleshooting.md#leaving-the-phone-as-it-was) when you no longer use this.
- **For your privacy:** it stops as soon as another app is in front. Videos made with `--record` show the whole screen, so look for notifications before you share one. Everything stays on your Mac, unless you use `--jev`, which sends the names of the poker controls to OpenCode.
- **For your chips:** it only sits down at the lowest stakes, 1/2, with a buy-in of 200 play chips, and only after you agree.

**Do not use it against people.** Bots at tables with real players or real money are cheating, and usually against the law or the rules. This one only plays the app's own bots, and changes to that will not be merged. Offsuit's own terms apply too.

## Something does not work?

Run `offsuit-pilot doctor`, then look at [Troubleshooting](docs/troubleshooting.md). If that does not help, [open an issue](https://github.com/notvasub/offsuit-pilot/issues/new/choose).

## Thanks

- [Sharingan](https://github.com/markokraemer/poker-sharingan) by Marko Kraemer: the poker model and its server. All the poker skill here is theirs.
- [pymobiledevice3](https://github.com/doronz88/pymobiledevice3) by doronz88: the connection to the iPhone
- [AXe](https://github.com/cameroncooke/AXe) by Cameron Cooke: notes on Apple's accessibility protocol

This project is not connected to Offsuit, Apple or the makers of Sharingan.

## License

[GPL-3.0-or-later](LICENSE), because it builds on pymobiledevice3. Sharingan has its own licence, Apache 2.0, and is downloaded from its author.
