//! The command line. Without a command it opens the interface.

use clap::{Args, Parser, Subcommand};
use offsuit_pilot::config::{SETTINGS, Settings};
use offsuit_pilot::events::{Log, Tell};
use offsuit_pilot::front::{ASKING, Terminal};
use offsuit_pilot::problem::{Res, problem};
use offsuit_pilot::session::{self, Stop};
use offsuit_pilot::ui::{self, Leave};
use offsuit_pilot::{improve, plain, setup, words};
use std::io::IsTerminal;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use tokio::runtime::Runtime;

/// A poker AI that plays on your iPhone over a USB cable, against Offsuit's bots, with play chips.
///
/// Without a command it opens the interface.
#[derive(Parser)]
#[command(version, name = "offsuit-pilot")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Play hands at Offsuit's bot table
    Play(Play),
    /// Install the poker model and get the iPhone ready
    Setup(Setup),
    /// Check the model, Jev and the phone
    Doctor,
    /// Show the settings, or change one of them
    Settings {
        name: Option<String>,
        /// The new value. Give "" to go back to the normal one
        value: Option<String>,
    },
    /// Change this program with Claude Code. The result is only installed if it passes every test
    Improve {
        /// What should change, in your own words
        #[arg(required = true)]
        request: Vec<String>,
        /// Work on this copy of the source, on the branch it is on
        #[arg(long, value_name = "FOLDER")]
        source: Option<PathBuf>,
    },
    /// Go back to the version from before the last improvement
    Rollback,
    /// Delete everything the setup made
    Uninstall {
        /// Answer yes to every question
        #[arg(short, long)]
        yes: bool,
    },
}

/// The options change the settings for this game only.
#[derive(Args)]
struct Play {
    /// How many hands, from 1 to 500
    #[arg(short = 'n', long)]
    hands: Option<String>,
    /// The blinds: 1/2, 5/10, 50/100, 500/1K, 2K/4K, 5K/10K, 25K/50K or 100K/200K
    #[arg(short, long)]
    stakes: Option<String>,
    /// Let the Jev model pick each control as well
    #[arg(long, conflicts_with = "no_jev")]
    jev: bool,
    /// Play without Jev
    #[arg(long)]
    no_jev: bool,
    /// Which Sharingan plays: small, sharingan-1, medium, paper, sharingan-2, or a .plcp file
    #[arg(long)]
    model: Option<String>,
    /// Also save a video of the phone's screen for each hand
    #[arg(long, value_name = "FOLDER")]
    record: Option<String>,
    /// Change any other setting, for example --set think-ms=2000
    #[arg(long = "set", value_name = "NAME=VALUE")]
    others: Vec<String>,
    /// Do not ask before play chips are used for a buy-in
    #[arg(short, long)]
    yes: bool,
    /// Plain lines of text instead of the interface
    #[arg(long)]
    plain: bool,
}

#[derive(Args)]
struct Setup {
    /// Which Sharingan to install, or your own .plcp file
    #[arg(long)]
    model: Option<String>,
    /// Your own copy of the folder buckets-200
    #[arg(long, value_name = "FOLDER")]
    tables: Option<String>,
    /// The bet sizes that your own .plcp file was trained with: local, medium or paper
    #[arg(long)]
    sizing: Option<String>,
    /// Only install the poker model
    #[arg(long)]
    skip_phone: bool,
    /// Answer yes to every question
    #[arg(short, long)]
    yes: bool,
}

fn change(settings: &mut Settings, name: &str, value: Option<&String>) -> Res<()> {
    value.map_or(Ok(()), |v| settings.set(name, v))
}

fn with_options(mut s: Settings, play: &Play) -> Res<Settings> {
    change(&mut s, "hands", play.hands.as_ref())?;
    change(&mut s, "stakes", play.stakes.as_ref())?;
    change(&mut s, "model", play.model.as_ref())?;
    change(&mut s, "record", play.record.as_ref())?;
    for other in &play.others {
        let (name, value) = other.split_once('=').ok_or_else(|| problem("Write it like this: --set think-ms=2000"))?;
        s.set(name, value)?;
    }
    s.jev = (s.jev || play.jev) && !play.no_jev;
    s.ask_first = s.ask_first && !play.yes;
    Ok(s)
}

fn main() {
    if let Err(problem) = run(Cli::parse().command) {
        eprintln!("✗ {problem}");
        std::process::exit(1);
    }
}

fn run(command: Option<Command>) -> Res<()> {
    let settings = match &command {
        // These have to work even if the settings are damaged.
        Some(Command::Uninstall { yes }) => return setup::uninstall(&Terminal::new(*yes)),
        Some(Command::Rollback) => return improve::rollback(&Terminal::new(false)),
        _ => Settings::load()?,
    };
    let terminal = std::io::stdout().is_terminal() && std::io::stdin().is_terminal();
    let work = Runtime::new()?;
    match command {
        None if terminal => leave(ui::run(settings, false, work.handle().clone())?),
        None => Err(problem("The interface needs a terminal. `offsuit-pilot --help` shows the commands.")),
        Some(Command::Play(play)) => {
            let settings = with_options(settings, &play)?;
            if terminal && !play.plain {
                return leave(ui::run(settings, true, work.handle().clone())?);
            }
            work.block_on(play_plainly(settings))
        }
        Some(Command::Setup(setup)) => {
            let mut settings = settings;
            change(&mut settings, "model", setup.model.as_ref())?;
            change(&mut settings, "tables", setup.tables.as_ref())?;
            change(&mut settings, "sizing", setup.sizing.as_ref())?;
            work.block_on(setup::run(settings, setup.skip_phone, &Terminal::new(setup.yes)))?;
            println!("\nReady. Open Offsuit on the iPhone and run: offsuit-pilot");
            Ok(())
        }
        Some(Command::Doctor) => work.block_on(setup::check(settings, &Terminal::new(false))),
        Some(Command::Settings { name, value }) => show_settings(settings, name, value),
        Some(Command::Improve { request, source }) => {
            improve::improve(&request.join(" "), source.as_deref(), &Terminal::new(false))
        }
        Some(Command::Rollback | Command::Uninstall { .. }) => Ok(()),
    }
}

fn leave(how: Leave) -> Res<()> {
    match how {
        Leave::Quit => Ok(()),
        Leave::Improve(request) => improve::improve(&request, None, &Terminal::new(false)),
    }
}

fn show_settings(mut settings: Settings, name: Option<String>, value: Option<String>) -> Res<()> {
    let Some(name) = name else {
        for one in &SETTINGS {
            println!("{:<13} {:<12} {}", one.name, settings.get(one.name).unwrap_or_default(), one.help);
        }
        println!("\nThey are kept in {}", Settings::path().display());
        return Ok(());
    };
    if let Some(value) = value {
        settings.set(&name, &value)?;
        settings.save()?;
    }
    let now = settings.get(&name);
    println!("{}", now.ok_or_else(|| problem(format!("There is no setting called {name}.")))?);
    Ok(())
}

async fn play_plainly(settings: Settings) -> Res<()> {
    let (send, mut events) = tokio::sync::mpsc::unbounded_channel();
    let stop = Stop::default();
    let now = stop.now.clone();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            if ASKING.load(Ordering::Relaxed) {
                println!();
                std::process::exit(130); // nothing has started yet, and the question would wait for ever
            }
            now.send_replace(true);
        }
    });
    let mut log = Log::new(&session::log_folder())?;
    let show = async {
        while let Some(event) = events.recv().await {
            log.write(&event);
            if let Some(line) = plain::line(&event) {
                println!("{line}");
            }
        }
    };
    let front = Terminal::new(false);
    let (hands, ()) = tokio::join!(session::play(settings, Tell(send), &front, stop), show);
    let hands = hands?;
    let change = hands.last().map_or(0, |h| h.end) - hands.first().map_or(0, |h| h.start);
    let count = words::plural(hands.len(), "hand");
    println!("\n{count} played, {} chips. Your seat is still there.", words::change(change));
    println!("Log: {}", log.path.display());
    Ok(())
}
