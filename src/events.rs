//! What the player tells about the game. The display and the log are built on it.

use crate::cards::{Card, name};
use crate::engine::{Act, By, Chance};
use crate::tracker::{Move, Reading};
use serde::{Serialize, Serializer};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc::UnboundedSender;

fn as_names<S: Serializer>(cards: &[Card], s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(cards.iter().map(|c| name(*c)))
}

/// Jev's pick for one touch, next to the right one.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Pick {
    pub pick: usize,
    pub ok: bool,
    pub ms: u64,
    pub waited_ms: u64,
}

/// One decision of mine, and how it went.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Turn {
    #[serde(serialize_with = "as_names")]
    pub hole: Vec<Card>,
    #[serde(serialize_with = "as_names")]
    pub board: Vec<Card>,
    pub price: i64,
    pub pot: i64,
    pub by: By,
    pub wanted: Act,
    pub did: Act,
    /// The total bet after a raise.
    pub to: Option<i64>,
    pub odds: Vec<Chance>,
    pub why: Option<String>,
    pub model_ms: u64,
    /// Whether the decision was ready before my turn.
    pub ahead: bool,
    pub turn_to_touch_ms: u64,
    pub jev: Vec<Pick>,
}

/// What the table shows right now, for drawing it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub bots: Reading,
    pub stack: i64,
    /// Whose turn it is: 0 to 4 for the bots, 5 for me.
    pub turn: Option<usize>,
    /// Chips that I have put in during this round of betting.
    pub put: i64,
    pub button: Option<usize>,
    pub folded: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    HandStart {
        hand: u32,
        stack: i64,
        names: Vec<String>,
    },
    Cards {
        #[serde(serialize_with = "as_names")]
        hole: Vec<Card>,
        #[serde(serialize_with = "as_names")]
        board: Vec<Card>,
    },
    Acted(Turn),
    #[serde(skip)]
    Table(Box<Shown>),
    HandEnd {
        hand: u32,
        start: i64,
        end: i64,
    },
    /// The betting could not be followed any more. Holds what is needed to find out why.
    Lost {
        why: String,
        #[serde(serialize_with = "listed_moves")]
        moves: Vec<(usize, Move)>,
        #[serde(serialize_with = "debugged")]
        readings: Vec<Reading>,
    },
    /// Something the user should know.
    Note {
        text: String,
    },
    /// What the program is doing before the first hand.
    Status {
        text: String,
    },
    Recording {
        hand: u32,
    },
}

fn listed_moves<S: Serializer>(all: &[(usize, Move)], s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(all.iter().map(|m| format!("{} {:?}", m.0, m.1)))
}

fn debugged<S: Serializer>(all: &[Reading], s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(all.iter().map(|r| format!("{r:?}")))
}

/// Where the player's events go. Nobody listening is fine.
#[derive(Clone)]
pub struct Tell(pub UnboundedSender<Event>);

impl Tell {
    pub fn event(&self, event: Event) {
        let _ = self.0.send(event);
    }
    pub fn note(&self, text: impl Into<String>) {
        self.event(Event::Note { text: text.into() });
    }
    pub fn status(&self, text: impl Into<String>) {
        self.event(Event::Status { text: text.into() });
    }
}

/// One line of JSON for each event, with its time.
pub struct Log {
    file: File,
    pub path: PathBuf,
}

impl Log {
    pub fn new(folder: &Path) -> std::io::Result<Self> {
        std::fs::create_dir_all(folder)?;
        let path = folder.join(format!("{}-{}.jsonl", now().as_millis(), std::process::id()));
        Ok(Self { file: File::create_new(&path)?, path })
    }

    pub fn write(&mut self, event: &Event) {
        if matches!(event, Event::Table(_)) {
            return; // several times a second, and no news
        }
        #[derive(Serialize)]
        struct Line<'a> {
            at: f64,
            #[serde(flatten)]
            event: &'a Event,
        }
        if let Ok(line) = serde_json::to_string(&Line { at: now().as_secs_f64(), event }) {
            let _ = writeln!(self.file, "{line}"); // a full disk should not end the game
        }
    }
}

fn now() -> std::time::Duration {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()
}
