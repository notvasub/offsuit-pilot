# Contributing

The quickest way is `offsuit-pilot improve "what you want"`: it copies the source, opens Claude Code in it, and tests the result. Then open a pull request from its branch.

By hand:

```bash
git clone https://github.com/notvasub/offsuit-pilot && cd offsuit-pilot
sh scripts/fetch-opentui.sh   # OpenTUI's native library, about 10 MB
cargo test
cargo clippy --all-targets -- -D warnings && cargo fmt --check
cargo run -- doctor
```

The tests need no phone, no model and no key. If you change how the phone is touched, play a few hands as well and say so in the pull request.

## Where things are

| File | What it does |
| --- | --- |
| `ax.rs`, `bplist.rs` | Apple's accessibility protocol: reads the elements on the screen and presses them |
| `phone.rs`, `prepare.rs`, `recorder.rs` | The link to the phone, its setup, and videos |
| `screen.rs`, `cards.rs` | Turn labels and pictures into numbers and cards |
| `tracker.rs` | Works out who did what |
| `engine.rs`, `control.rs` | Ask Sharingan and Jev |
| `lobby.rs`, `player.rs`, `session.rs` | Find a seat, play, and tie everything together |
| `config.rs` | The settings. A new one is added there and shows up everywhere |
| `ui/`, `plain.rs`, `words.rs` | What you see |
| `improve.rs`, `improve.md` | Lets Claude Code change the program |

[How it works](docs/how-it-works.md) explains the ideas behind them. `tests/common` is a pretend Offsuit with a home screen, stakes, bots and a bet slider: use it to try a change to the playing.

`cargo run --example screenshot -- pictures` draws the interface, and `cargo run --release --example speed` measures how fast a connected phone can be read.

## Most wanted: other screen sizes

The places of the cards (`cards.rs`) and of the labels (`screen.rs`, `lobby.rs`, the stakes in `config.rs`, and the slider in `player.rs`) are only known for 402 x 874 points. To add a size:

1. Take screenshots with known cards, covering all ranks and suits.
2. Move the numbers into a layout for each size, chosen by the size of the screenshot.
3. Add a few screenshots to `tests/fixtures`, named after their cards. Black out the status bar, and leave out screens that show your balance or other people's names.

## What will not be merged

- Playing at tables with real people. That is cheating, and `tests/safety.rs` is there to keep it out.
- Anything that presses "Skip hand" or a buy button, or that sits down without asking.
- Model files, or anything taken out of the Offsuit app.
