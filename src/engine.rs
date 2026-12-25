//! Sharingan, the poker model, running inside this program.

use crate::cards::{Card, name};
use crate::config::Settings;
use crate::install::Files;
use crate::problem::{Problem, Res, problem};
use crate::tracker::{Hand, ME, Move};
use serde::Serialize;
use sharingan_serve::api::{ActRequest, ActionIn, Options, PlayerIn};
use sharingan_serve::config::Config;
use sharingan_serve::decide::Core;
use std::time::Instant;

/// Where a decision came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum By {
    /// Looked up in the trained strategy.
    Table,
    /// Solved live.
    Search,
    /// The model's own simple rule, because the hand left everything that it knows.
    Rule,
    /// Check or fold, because the betting could not be followed.
    Safe,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Act {
    Fold,
    Check,
    Call,
    Raise,
    #[serde(rename = "all_in")]
    AllIn,
}

fn act(kind: &str) -> Option<Act> {
    Some(match kind {
        "fold" => Act::Fold,
        "check" => Act::Check,
        "call" => Act::Call,
        "raise" | "bet" => Act::Raise,
        "all_in" => Act::AllIn,
        _ => return None,
    })
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Chance {
    pub act: Act,
    pub to: Option<i64>,
    pub p: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Decision {
    pub by: By,
    pub act: Act,
    /// The total bet, for a raise.
    pub to: Option<i64>,
    pub why: Option<String>,
    pub odds: Vec<Chance>,
    pub ms: u64,
}

/// One situation at the table, from my side.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub hand: Hand,
    pub hole: [Card; 2],
    pub board: Vec<Card>,
    /// Everyone's stack at the start of the hand.
    pub starts: [i64; 6],
}

impl Question {
    /// The same situation always has the same number, and so gets the same random draw. That is why an answer that was
    /// prepared ahead is the final one.
    pub fn seed(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        (&self.hole, &self.board, &self.hand.hist, self.starts, self.hand.button).hash(&mut h);
        h.finish()
    }

    pub fn request(&self) -> ActRequest {
        let hand = &self.hand;
        let action = |(seat, what): &(usize, Move)| {
            let (kind, to) = match what {
                Move::Fold => ("fold", None),
                Move::Check => ("check", None),
                Move::Call => ("call", None),
                Move::Raise(to) if *to >= self.starts[*seat] => ("all_in", None),
                Move::Raise(to) => ("raise", Some(*to)),
            };
            ActionIn { street: None, seat: *seat as i64, kind: kind.into(), to }
        };
        ActRequest {
            hand_id: None,
            small_blind: hand.blinds.small,
            big_blind: hand.blinds.big,
            button_seat: hand.button as i64,
            hero_seat: ME as i64,
            hole_cards: self.hole.iter().map(|c| name(*c)).collect(),
            board: self.board.iter().map(|c| name(*c)).collect(),
            players: (hand.seats.iter())
                .map(|s| PlayerIn { seat: s as i64, stack_start: self.starts[s], in_hand: true })
                .collect(),
            history: hand.hist.iter().map(action).collect(),
            options: Options { seed: Some(self.seed()), ..Options::default() },
        }
    }
}

/// Answers questions. The tests use a pretend one.
pub trait Brain: Send + Sync + 'static {
    /// Blocks while it thinks.
    fn decide(&self, question: &Question) -> Res<Decision>;
}

pub struct Engine(Core);

impl Engine {
    /// Opens the model. That takes a moment: the file is mapped into memory and not read as a whole.
    pub fn open(settings: &Settings) -> Res<Self> {
        let files = Files::new(settings)?;
        let missing = files.missing();
        if !missing.is_empty() {
            return Err(Problem(format!("Not installed yet: {}. Run: offsuit-pilot setup", missing.join(", "))));
        }
        let args = [
            ("--blueprint", files.model.display().to_string()),
            ("--buckets", files.tables.display().to_string()),
            ("--sizing", files.sizing),
            ("--budget-ms", settings.think_ms.to_string()),
            ("--search-threads", settings.threads.to_string()),
            // One more than the player asks ahead at a time, so that the turn that counts never waits.
            ("--search-concurrency", (AHEAD + 1).to_string()),
            ("--model-id", "sharingan".into()),
        ];
        let mut all: Vec<String> = args.into_iter().flat_map(|(k, v)| [k.to_string(), v]).collect();
        all.push("--no-auth".into());
        let failed = |e: String| Problem(format!("The poker engine did not start: {e}"));
        sharingan_serve::log::set_enabled(false);
        let config = Config::parse(&|_| None, &all).map_err(failed)?;
        let core = std::panic::catch_unwind(|| Core::new(&config))
            .map_err(|_| problem("The poker engine did not start: the model file cannot be used."))?;
        Ok(Self(core.map_err(failed)?))
    }
}

/// How many questions are asked ahead at the same time.
pub const AHEAD: usize = 2;

impl Brain for Engine {
    fn decide(&self, question: &Question) -> Res<Decision> {
        let start = Instant::now();
        let request = question.request();
        let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.0.decide(&request, String::new())));
        let ms = start.elapsed().as_millis() as u64;
        let reply = match answer {
            Ok(Ok(reply)) => reply,
            Ok(Err(e)) => return Ok(unknown(format!("{e:?}"), ms)),
            Err(_) => return Ok(unknown("the engine stopped while thinking".into(), ms)),
        };
        let listed = reply.probs.unwrap_or_default();
        let by = match reply.source {
            "search" => By::Search,
            _ if listed.len() > 1 => By::Table, // the model lists every option, its simple rule only one
            _ => By::Rule,
        };
        let Some(act_now) = act(reply.action.kind) else {
            return Ok(unknown(format!("an unknown move: {}", reply.action.kind), ms));
        };
        let odds =
            listed.iter().filter(|o| o.p >= 0.01).filter_map(|o| Some(Chance { act: act(o.kind)?, to: o.to, p: o.p }));
        Ok(Decision { by, act: act_now, to: reply.action.to, why: reply.fallback_reason, odds: odds.collect(), ms })
    }
}

fn unknown(why: String, ms: u64) -> Decision {
    Decision { by: By::Rule, act: Act::Fold, to: None, why: Some(why), odds: vec![], ms }
}
