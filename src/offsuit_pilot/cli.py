"""The command line: setup, doctor, play and uninstall. With no command it opens a small menu."""

import argparse
import asyncio
import contextlib
import logging
import os
import shutil
import sys
import time
from pathlib import Path

from rich.console import Console
from rich.progress import BarColumn, DownloadColumn, Progress, TextColumn, TimeRemainingColumn, TransferSpeedColumn
from rich.prompt import Confirm, IntPrompt, Prompt

from offsuit_pilot import __version__, control, engine
from offsuit_pilot.config import HOME, Problem, load, save

console = Console(highlight=False)
LAUNCHER = Path.home() / "Applications" / "Offsuit Pilot.command"


def good(text: str) -> None:
    console.print(f"[green]✓[/] {text}")


# ---------------------------------------------------------------- setup


def setup(options) -> None:
    console.print("[bold]Setting up Offsuit Pilot[/]\n")
    install_engine(options)
    if not options.skip_phone:
        console.print("\n[bold]Your iPhone[/]")
        console.print(
            "Connect it with a USB cable and unlock it. This will trust this computer if it is not trusted yet, and load\n"
            "Apple's developer image, the same one that Xcode loads. No app or profile is installed."
        )
        if options.yes or Confirm.ask("Go on?", default=True):
            from offsuit_pilot import phone

            asyncio.run(phone.prepare(good, pair=True))
            save(phone_ready=True)
        else:
            console.print("Skipped. Run setup again when the phone is there.")
    if sys.platform == "darwin":
        write_launcher()
    console.print("\n[bold green]Done.[/] Open Offsuit on the phone and run: [bold]offsuit-pilot play[/]")


def install_engine(options) -> None:
    if bool(options.model) != bool(options.tables):
        raise Problem("Give --model and --tables together.")
    if options.model:
        model, tables = Path(options.model).expanduser().resolve(), Path(options.tables).expanduser().resolve()
        if model.name != engine.MODEL or not model.is_file() or not (tables / "river.u16").is_file():
            raise Problem(f"--model must be the file {engine.MODEL}, and --tables the folder buckets-200.")
        save(model=str(model), tables=str(tables))
    gone = engine.missing()
    if not gone:
        good("Poker engine installed")
        return
    HOME.mkdir(parents=True, exist_ok=True)
    if "poker model" in gone:
        got = sum(f.stat().st_size for f in (HOME / "models").glob("*")) if (HOME / "models").exists() else 0
        if shutil.disk_usage(HOME).free + got < engine.SPACE_NEEDED:
            raise Problem(f"About {engine.SPACE_NEEDED / 1e9:.0f} GB of free disk space is needed.")
        console.print(f"The poker model is a 28 GB download, kept in {HOME}. It goes on where it was if interrupted.")
        if not options.yes and not Confirm.ask("Download it now?", default=True):
            raise Problem("Nothing was downloaded.")
    columns = (
        TextColumn("{task.description}"),
        BarColumn(),
        DownloadColumn(),
        TransferSpeedColumn(),
        TimeRemainingColumn(),
    )
    with Progress(*columns, console=console) as bars:

        def progress(title):
            task = bars.add_task(title, total=None)
            return lambda done, total: bars.update(task, completed=done, total=total)

        if "engine" in gone:
            building = bars.add_task("Building the engine (a few minutes)", total=None)
            engine.install_server(HOME / "build.log")
            bars.update(building, completed=1, total=1)
        if "card tables" in gone:
            engine.install_tables(progress)
        if "poker model" in gone:
            engine.install_model(progress)
    good("Poker engine installed")


def write_launcher() -> None:
    """A file to double-click in ~/Applications."""
    program = shutil.which("offsuit-pilot") or os.path.abspath(sys.argv[0])
    LAUNCHER.parent.mkdir(exist_ok=True)
    LAUNCHER.write_text(f'#!/bin/sh\nclear\n"{program}"\necho\nread -r -p "Press Return to close." _\n')
    LAUNCHER.chmod(0o755)
    good(f"Launcher made: {LAUNCHER} (double-click it to play)")


# ---------------------------------------------------------------- the other commands


def doctor(options) -> None:
    gone = engine.missing()
    if gone:
        console.print(f"[red]✗[/] Not installed: {', '.join(gone)}. Run: offsuit-pilot setup")
    else:
        with engine.Engine() as e:
            aces = e.decide(example())
            if aces["by"] is None:
                raise Problem(f"The poker engine gave no real answer: {aces['why']}")
            good(f"Poker engine works (with two aces it says: {max(aces['odds'], key=aces['odds'].get)})")
    good("Jev key found") if control.key() else console.print("[dim]- No OPENCODE_API_KEY: playing without Jev[/]")
    from offsuit_pilot import cards, phone

    async def check():
        await phone.prepare(good, pair=False)
        async with phone.tunnel() as rsd, phone.Phone(rsd) as p:
            await p.launch()
            await asyncio.sleep(1)
            boxes, ms = await p.read()
            if not any(label for label, _, _ in boxes):
                raise Problem(phone.NO_LABELS)
            good(f"Offsuit's labels can be read ({len(boxes)} of them in {ms:.0f} ms)")
            try:
                cards.table(await p.look())
            except ValueError as error:
                raise Problem(f"This iPhone's {error}. Only that size is supported for now.") from None
            good("Screenshots work and the screen size is supported")

    asyncio.run(check())
    if gone:
        raise SystemExit(1)


def example() -> dict:
    return {
        "small_blind": 1, "big_blind": 2, "button_seat": 2, "hero_seat": 5, "hole_cards": ["Ah", "As"], "board": [],
        "players": [{"seat": s, "stack_start": 200} for s in range(6)], "history": [], "options": {"seed": 1},
    }  # fmt: skip


def play(options) -> None:
    use_jev = options.jev
    if use_jev and not control.key():
        raise Problem("--jev needs an OpenCode Go key in the environment variable OPENCODE_API_KEY.")
    folder = Path(options.record).expanduser() if options.record else None
    if folder and folder.exists() and (not folder.is_dir() or any(folder.iterdir())):
        raise Problem(f"{folder} exists already. Name a new folder for the videos.")
    from offsuit_pilot import cards, lobby, phone
    from offsuit_pilot.display import Display
    from offsuit_pilot.player import Player

    def agree() -> bool:
        question = "Sit down at Offsuit's bot table? Stakes 1/2, buy-in 200 play chips"
        return options.yes or Confirm.ask(question, default=True)

    run = HOME / "runs" / time.strftime("%Y-%m-%d_%H.%M.%S.jsonl")

    async def go():
        await phone.prepare(lambda text: None, pair=False)
        async with phone.tunnel() as rsd, phone.Phone(rsd) as p:
            await p.launch()
            await asyncio.sleep(0.5)
            try:
                cards.table(await p.look())
            except ValueError as error:
                raise Problem(f"This iPhone's {error}. Only that size is supported for now.") from None
            await lobby.find_seat(p, agree, console.print)
            with Display(console, run) as display:
                if folder:
                    folder.mkdir(parents=True, exist_ok=True)
                filming = phone.Recorder(rsd, folder, display.tell) if folder else contextlib.nullcontext()
                async with filming as film:
                    return await Player(p, poker, display.tell, use_jev, film).play(options.hands)

    with engine.Engine() as poker:
        hands = asyncio.run(go())
    change = hands[-1]["end"] - hands[0]["start"]
    console.print(f"\n{len(hands)} hands played, [bold]{change:+}[/] chips. Your seat is still there.")
    console.print(f"[dim]Log: {run}[/]")
    if options.record:
        console.print(f"[dim]Videos: {folder}[/]")


def uninstall(options) -> None:
    """Removes everything the setup made. Files given with --model and --tables stay where they are."""
    mine = [HOME / name for name in ("models", "rust", "src", "logs", "runs", "build.log", "config.json", "recording")]
    own = [Path(p) for p in (load().get("model"), load().get("tables")) if p]
    if any(p.is_relative_to(folder.resolve()) for p in own for folder in mine):
        raise Problem(f"Your own copy of the model is inside {HOME}. Move it somewhere else first.")
    if any(p.exists() for p in mine):
        if not options.yes and not Confirm.ask(f"Delete the model, the engine and the logs in {HOME}?", default=False):
            return
        for p in mine:
            shutil.rmtree(p) if p.is_dir() else p.unlink(missing_ok=True)
        if not any(HOME.iterdir()):
            HOME.rmdir()
        good(f"Deleted what the setup put in {HOME}")
    if LAUNCHER.exists():
        LAUNCHER.unlink()
        good(f"Deleted {LAUNCHER}")
    console.print("To remove the program itself: uv tool uninstall offsuit-pilot")


def menu(parser) -> None:
    console.print("[bold]Offsuit Pilot[/]\nA poker AI on your iPhone, against Offsuit's bots, with play chips.\n")
    if engine.missing() or not load().get("phone_ready"):
        if Confirm.ask("It is not set up yet. Set it up now?", default=True):
            command(parser, ["setup"])
        return
    console.print("  1  Play\n  2  Check that everything works\n  3  Set up again\n  4  Quit\n")
    choice = Prompt.ask("What now?", choices=["1", "2", "3", "4"], default="1")
    if choice == "1":
        command(parser, ["play", "--hands", str(IntPrompt.ask("How many hands?", default=10))])
    elif choice != "4":
        command(parser, [{"2": "doctor", "3": "setup"}[choice]])


def command(parser, words) -> None:
    options = parser.parse_args(words)
    options.run(options)


def count(text: str) -> int:
    n = int(text)
    if not 1 <= n <= 500:
        raise argparse.ArgumentTypeError("must be from 1 to 500")
    return n


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="offsuit-pilot", description="A poker AI that plays on a real iPhone over USB."
    )
    parser.add_argument("--version", action="version", version=__version__)
    commands = parser.add_subparsers(title="commands", metavar="")
    p = commands.add_parser("setup", help="install the poker engine and get the iPhone ready")
    p.add_argument("--model", help=f"use this copy of {engine.MODEL} instead of downloading it")
    p.add_argument("--tables", help="use this copy of the folder buckets-200")
    p.add_argument("--skip-phone", action="store_true", help="only install the poker engine")
    p.add_argument("-y", "--yes", action="store_true", help="answer yes to every question")
    p.set_defaults(run=setup)
    p = commands.add_parser("doctor", help="check the engine and the phone")
    p.set_defaults(run=doctor)
    p = commands.add_parser("play", help="play hands at Offsuit's bot table")
    p.add_argument("-n", "--hands", type=count, default=10, help="how many hands (default 10)")
    p.add_argument("--record", metavar="FOLDER", help="also save a video of the phone's screen for each hand")
    p.add_argument("--jev", action="store_true", help="let the Jev model pick each control as well (needs a key)")
    p.add_argument("-y", "--yes", action="store_true", help="do not ask before buying in with play chips")
    p.set_defaults(run=play)
    p = commands.add_parser("uninstall", help="delete everything the setup made")
    p.add_argument("-y", "--yes", action="store_true")
    p.set_defaults(run=uninstall)
    return parser


def main() -> None:
    logging.basicConfig(level=logging.CRITICAL)  # the phone library is talkative, and its messages can name the device
    parser = build_parser()
    options = parser.parse_args()
    try:
        options.run(options) if hasattr(options, "run") else menu(parser)
    except Problem as problem:
        console.print(f"\n[red]✗[/] {problem}")
        raise SystemExit(1) from None
    except KeyboardInterrupt:
        console.print("\nStopped. If it was your turn, the hand is still waiting on the phone.")
        raise SystemExit(130) from None


if __name__ == "__main__":
    main()
