<h1 align="center">Offsuit Pilot</h1>

<p align="center">
  <b>A poker AI that plays on a real iPhone, over a USB cable.</b><br>
  No jailbreak. No app or profile on the phone. No language model making the poker decisions.
</p>

<p align="center">
  <a href="https://github.com/notvasub/offsuit-pilot/actions/workflows/test.yml"><img alt="Tests" src="https://github.com/notvasub/offsuit-pilot/actions/workflows/test.yml/badge.svg"></a>
  <a href="https://github.com/notvasub/offsuit-pilot/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/notvasub/offsuit-pilot"></a>
  <a href="LICENSE"><img alt="License: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue"></a>
  <img alt="Written in Rust" src="https://img.shields.io/badge/written%20in-Rust-b7410e">
  <img alt="iOS 27 or later" src="https://img.shields.io/badge/iOS-27%2B-black">
</p>

<p align="center">
  <img alt="The phone on the left plays ace-queen by itself: it calls twice, then folds to a bet on the flop. On the right are the odds the AI gave each move." src="docs/media/demo.gif" width="860">
  <br><sub>Filmed with version 0.1. The phone's side looks the same now, only quicker.</sub>
</p>

Offsuit Pilot reads the table of the poker app [Offsuit](https://apps.apple.com/app/id6446099491), asks a self-taught poker model what to do, and touches the screen like a finger would. It plays the app's own bots, with play chips.

- **Quick.** It reads the whole screen in under 20 milliseconds. Before the flop it usually touches the screen 0.02 to 0.3 seconds after its turn comes.
- **A real poker model.** [Sharingan](https://github.com/markokraemer/poker-sharingan) learned by playing against itself. On the turn and river it solves the hand live, on your Mac.
- **Yours to set.** Any of Offsuit's eight stakes, five models or your own, thinking time, videos and more.
- **Shows its thinking.** The table, the odds of every move and the timing, live in your terminal.
- **Changes itself, safely.** Tell `offsuit-pilot improve` what you want. Claude Code writes it, and it is only installed if it passes every test.
- **Careful.** It never presses "Skip hand" or a buy button, never joins a table with real people, and asks before it buys in.

<p align="center">
  <img alt="The table with its bots, the board, the pilot's cards, the odds of the last decision and the hands so far" src="docs/media/game.svg" width="820">
  <br><sub>The interface, with a made-up hand</sub>
</p>

## Get started

You need:

| | |
| --- | --- |
| **A Mac** | With Apple silicon and about 31 GB of free disk space. Tested on macOS 26 with 24 GB of memory. |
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

This installs the program and downloads the poker model. **The model is 28 GB**, so leave it running. If it is interrupted, run `offsuit-pilot setup` and it goes on from there.

Tap **Trust** on the phone if it asks.

### 3. Play

```bash
offsuit-pilot
```

Choose **Play**. It opens Offsuit, goes to **AI Arena**, sets your stakes, and asks before it sits down. You can also double-click **Offsuit Pilot** in the Applications folder of your home folder.

## Make it yours

Open **Settings** in the interface, or use the command line. These are the most useful ones:

| Setting | What it does | Normally |
| --- | --- | --- |
| `stakes` | 1/2, 5/10, 50/100, 500/1K, 2K/4K, 5K/10K, 25K/50K or 100K/200K | 1/2 |
| `hands` | How many hands to play | 10 |
| `jev` | Has the small Jev model pick every control as well | on |
| `jev-wait-ms` | How long to wait for a pick of Jev's that is not ready yet. 0 never waits | 3000 |
| `think-ms` | The longest that Sharingan may think about one move | 5000 |
| `model` | `small`, `sharingan-1`, `medium`, `paper`, `sharingan-2`, or a `.plcp` file of your own | small |
| `record` | A folder for videos of every hand, made by the phone itself | off |

```bash
offsuit-pilot settings                     # shows all of them
offsuit-pilot settings stakes 5/10         # changes one for good
offsuit-pilot play --stakes 50/100 -n 25   # changes them for one game
```

<p align="center">
  <img alt="The settings page: a list of all settings, changed with the arrow keys" src="docs/media/settings.svg" width="700">
</p>

**Jev** is on by default and needs an [OpenCode Go](https://opencode.ai) key. If you are signed in to OpenCode, it is found by itself; otherwise set `OPENCODE_API_KEY`. Without a key everything works, only without Jev.

**The bigger models** are downloads of 125 to 187 GB. Only `small` has been tried in this program.

## Have it changed for you

```bash
offsuit-pilot improve "show how often I win when I see a flop"
```

1. It makes a copy of the source on a branch of its own.
2. [Claude Code](https://claude.com/claude-code) opens there with your request, and with instructions on how the program works and what must never change.
3. When you leave Claude, the new version is built and has to pass every test. The safety tests are the ones from the version you already have, so a change cannot quietly weaken them.
4. Only then does it ask whether to replace your version. `offsuit-pilot rollback` brings the old one back.

<p align="center">
  <img alt="The improve page, with a field for what should change" src="docs/media/improve.svg" width="700">
</p>

If others could use it too, open a pull request from that branch. You need Claude Code, [Rust](https://rustup.rs) and Git for this.

## Commands

| Command | What it does |
| --- | --- |
| `offsuit-pilot` | Opens the interface |
| `offsuit-pilot play` | Starts a game at once. `--plain` prints lines of text instead of the interface |
| `offsuit-pilot setup` | Installs the model and gets the iPhone ready. `--model FILE --sizing local --tables FOLDER` uses copies you already have |
| `offsuit-pilot doctor` | Checks the model, Jev and the phone |
| `offsuit-pilot settings` | Shows or changes the settings |
| `offsuit-pilot improve` | Has Claude Code change the program |
| `offsuit-pilot rollback` | Goes back to the version before the last improvement |
| `offsuit-pilot uninstall` | Deletes everything the setup made |

`offsuit-pilot play --help` lists the options for one game.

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

There are three ideas behind the speed:

1. **Ask the phone for exactly what is needed.** Tools usually wait 1 to 2.5 seconds for the phone to push a whole screen. This keeps one connection open and asks for the elements itself, many in one go.
2. **Think while the others act.** The likely ways that the turn can come round are sent to the model early, and the touches that would follow to Jev. So the answers are usually there first.
3. **One program.** The link to the phone, the poker model and the interface are a single Rust program, with nothing to start and no servers to talk to in between.

### Measured

On an iPhone 16 Pro with iOS 27.0.1 and a Mac with 24 GB of memory. "Time to touch" runs from the first reading that shows the pilot's buttons, that reading included, to the start of the first touch.

| What | Version 0.1, Python | Now, Rust |
| --- | --- | --- |
| Reading the labels of Offsuit's home screen | 55 ms | **13 to 19 ms** |
| Connecting to the phone | not measured | 0.09 s |
| Time to touch, folds and calls before the flop | 0.14 s (28 turns, without Jev) | **0.08 s** (14 turns, with Jev), from 0.02 to 0.31 s |
| Time to touch after the flop, or for a raise | 0.07 to 1.7 s (9 turns) | not measured at a real table yet |

These are middle values of small samples, not a benchmark. The reading times are the middle values of several rounds of 100 readings. What is left of the time to touch is mostly the app: it shows the buttons before it shows what the last bot did.

[More about each part](docs/how-it-works.md)

## Is it any good?

It plays a careful, sensible game, but **nobody has measured how well it does against Offsuit's bots**. A few dozen hands say almost nothing: luck is far bigger than skill over so few.

What is known is about the model. Sharingan follows the method of Pluribus, the first AI to beat professionals at six-player no-limit hold'em. The normal setting uses its smallest version, which knows fewer bet sizes. Its author describes the models as research baselines with known weaknesses.

It folds a lot. At a table for six that is normal: when everyone before it has folded, it plays 17% of its hands from the first seat and 44% from the dealer's seat (600 random hands each).

## Other iPhones

The places of the cards and buttons are only known for screens of **402 x 874 points: iPhone 16 Pro, iPhone 17 and iPhone 17 Pro**. It has only been tested on an iPhone 16 Pro with iOS 27.0.1.

On any other size it stops before touching anything. Adding one is the [most wanted contribution](CONTRIBUTING.md#most-wanted-other-screen-sizes).

## Is it safe?

- **For your phone:** nothing is installed on it as an app or profile. It does need Developer Mode, and it loads Apple's developer image, the one Xcode uses, which may stay there after a restart. To load it, Apple's signing server is sent an identifier of the phone. Developer Mode lowers some of the phone's protection, so [undo both](docs/troubleshooting.md#leaving-the-phone-as-it-was) when you no longer use this.
- **For your privacy:** it touches nothing in other apps, stops when one stays in front, and deletes the video of a hand in which it saw one. Videos show the whole screen, so look for notifications before you share one. Everything stays on your Mac, except for what Jev gets: the names and amounts on the poker controls go to OpenCode. Turn that off with `offsuit-pilot settings jev off`.
- **For your chips:** it sits down at the stakes you chose, with 20 to 100 big blinds of play chips, and only after you agree. It checks first that you have enough. If a table is open already, it asks whether that is the right one, and stops if the blinds are others.

**Do not use it against people.** Bots at tables with real players or real money are cheating, and usually against the law or the rules. This one only plays the app's own bots, and changes to that will not be merged. Offsuit's own terms apply too.

## Something does not work?

Run `offsuit-pilot doctor`, then look at [Troubleshooting](docs/troubleshooting.md). If that does not help, [open an issue](https://github.com/notvasub/offsuit-pilot/issues/new/choose), or let `offsuit-pilot improve` have a go at it.

## Thanks

- [Sharingan](https://github.com/markokraemer/poker-sharingan) by Marko Kraemer: the poker model and its engine. All the poker skill here is theirs.
- [idevice](https://github.com/jkcoxson/idevice) by Jackson Coxson: the connection to the iPhone
- [OpenTUI](https://opentui.com): the interface in the terminal
- [pymobiledevice3](https://github.com/doronz88/pymobiledevice3) by doronz88, which version 0.1 was built on, and [AXe](https://github.com/cameroncooke/AXe) by Cameron Cooke: notes on Apple's accessibility protocol

This project is not connected to Offsuit, Apple or the makers of Sharingan.

## License

[GPL-3.0-or-later](LICENSE). The parts it is built with keep their own licences: see [NOTICE](NOTICE).
