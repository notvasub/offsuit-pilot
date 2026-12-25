//! How the game is put into words. Shared by the interface and the plain output.

use crate::cards::Card;
use crate::config::chips;
use crate::engine::{Act, By, Chance};
use crate::events::Turn;

/// "Td" -> "10♦".
pub fn card(c: Card) -> String {
    let rank = if c[0] == b'T' { "10".to_string() } else { (c[0] as char).to_string() };
    let suit = match c[1] {
        b's' => '♠',
        b'h' => '♥',
        b'd' => '♦',
        _ => '♣',
    };
    format!("{rank}{suit}")
}

pub fn cards(all: &[Card]) -> String {
    all.iter().map(|c| card(*c)).collect::<Vec<_>>().join(" ")
}

pub fn by(by: By) -> &'static str {
    match by {
        By::Table => "Sharingan, trained strategy",
        By::Search => "Sharingan, solved live",
        By::Rule => "simple rule (outside what Sharingan knows)",
        By::Safe => "check or fold (lost track of the betting)",
    }
}

pub fn act(act: Act) -> &'static str {
    match act {
        Act::Fold => "fold",
        Act::Check => "check",
        Act::Call => "call",
        Act::Raise => "raise",
        Act::AllIn => "go all-in",
    }
}

pub fn street(board: &[Card]) -> &'static str {
    match board.len() {
        3 => "Flop",
        4 => "Turn",
        5 => "River",
        _ => "Before the flop",
    }
}

/// A move in poker words: the first chips of a round are a bet, not a raise.
fn say(act: Act, to: Option<i64>, turn: &Turn) -> String {
    let to = chips(to.unwrap_or(0));
    match act {
        Act::Fold => "fold".into(),
        Act::Check => "check".into(),
        // The model counts a call from zero, Offsuit what is missing.
        Act::Call => format!("call {}", chips(turn.price)),
        Act::AllIn => "all-in".into(),
        Act::Raise if !turn.board.is_empty() && turn.price == 0 => format!("bet {to}"),
        Act::Raise => format!("raise to {to}"),
    }
}

pub fn did(turn: &Turn) -> String {
    say(turn.did, turn.to, turn)
}

pub fn option(chance: &Chance, turn: &Turn) -> String {
    say(chance.act, chance.to, turn)
}

/// "+20", "-5" or "0".
pub fn change(n: i64) -> String {
    if n > 0 { format!("+{}", chips(n)) } else { chips(n) }
}

pub fn plural(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

/// What Jev picked during a turn, or nothing if it was not asked.
pub fn jev(turn: &Turn) -> Option<String> {
    let wrong = turn.jev.iter().filter(|p| !p.ok).count();
    let waited: u64 = turn.jev.iter().map(|p| p.waited_ms).sum();
    match turn.jev.len() {
        0 => None,
        n if wrong == 0 => Some(format!("Jev agreed on {}, {waited} ms of waiting", plural(n, "touch"))),
        n => Some(format!("Jev picked {wrong} of {n} touches wrong; they were not used")),
    }
    .map(|t| t.replace("touchs", "touches"))
}
