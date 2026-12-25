//! Turns the labels on Offsuit's bot table into numbers. Positions are in points on a 402 x 874 screen.

use crate::ax::{Element, Node};
use std::collections::{BTreeMap, BTreeSet};

pub const SEATS: usize = 5;
const FIRST_SEAT_X: f64 = 49.0;
const SEAT_GAP: f64 = 76.0;

/// "Call 1.5K" -> 1500. No number -> 0.
pub fn amount(text: &str) -> i64 {
    let Some(start) = text.find(|c: char| c.is_ascii_digit()) else { return 0 };
    let rest = &text[start..];
    let end = rest.find(|c: char| !(c.is_ascii_digit() || matches!(c, ',' | '.'))).unwrap_or(rest.len());
    let number: f64 = rest[..end].replace(',', "").trim_end_matches('.').parse().unwrap_or(0.0);
    let times = match rest[end..].trim_start().chars().next() {
        Some('K') => 1e3,
        Some('M') => 1e6,
        Some('B') => 1e9,
        _ => 1.0,
    };
    (number * times).round() as i64
}

/// How far the real number can be from the one shown: "1.5K" stands for anything that rounds to it.
pub fn blur(text: &str) -> i64 {
    let Some(at) = text.find(['K', 'M', 'B']) else { return 0 };
    let digits = text[..at].trim_end();
    let decimals = digits.rfind('.').map_or(0, |dot| digits.len() - dot - 1) as i32;
    let unit = match text.as_bytes()[at] {
        b'K' => 1e3,
        b'M' => 1e6,
        _ => 1e9,
    };
    (unit / 10f64.powi(decimals)) as i64
}

pub fn is_amount(text: &str) -> bool {
    let digits = text.strip_suffix(['K', 'M', 'B']).unwrap_or(text);
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit() || matches!(c, ',' | '.'))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub label: String,
    pub element: Element,
}

/// One reading of the table. Seats 0 to 4 are the bots, from left to right.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub check: Option<Button>,
    pub call: Option<Button>,
    pub all_in: Option<Button>,
    pub raise: Option<Button>,
    pub names: Vec<String>,
    pub stacks: BTreeMap<usize, i64>,
    pub bets: BTreeMap<usize, i64>,
    pub folded: BTreeSet<usize>,
    pub pot: i64,
    pub stack: i64,
    pub next_hand: Option<Element>,
}

impl View {
    pub fn full(&self) -> bool {
        self.names.len() == SEATS
    }

    /// Whether it is my turn.
    pub fn mine(&self) -> bool {
        self.check.is_some() || self.call.is_some() || self.all_in.is_some()
    }

    pub fn price(&self) -> i64 {
        match (&self.call, &self.all_in, &self.check) {
            (Some(call), ..) => amount(&call.label),
            (None, Some(_), None) => self.stack,
            _ => 0,
        }
    }
}

fn seat_at(x: f64) -> Option<usize> {
    let seat = ((x - FIRST_SEAT_X) / SEAT_GAP).round();
    let near = (x - FIRST_SEAT_X - SEAT_GAP * seat).abs() < 25.0;
    (near && (0.0..SEATS as f64).contains(&seat)).then_some(seat as usize)
}

fn middle(f: &[i32; 4]) -> f64 {
    f[0] as f64 + f[2] as f64 / 2.0
}

pub fn view(nodes: &[Node]) -> View {
    let mut v = View::default();
    let mut names: BTreeMap<usize, &Node> = BTreeMap::new();
    for n in nodes.iter().filter(|n| !n.label.is_empty() && (205..=215).contains(&n.frame[1])) {
        if let Some(seat) = seat_at(middle(&n.frame)) {
            names.insert(seat, n);
        }
    }
    for (seat, owner) in &names {
        let near = |low: i32, high: i32| {
            let at = middle(&owner.frame);
            nodes
                .iter()
                .find(|n| {
                    !n.label.is_empty()
                        && n.label != owner.label
                        && (middle(&n.frame) - at).abs() < 25.0
                        && (low..=high).contains(&n.frame[1])
                })
                .map_or(0, |n| amount(&n.label))
        };
        v.stacks.insert(*seat, near(218, 230));
        let bet = near(255, 268);
        if bet > 0 {
            v.bets.insert(*seat, bet);
        }
    }
    v.names = names.values().map(|n| n.label.clone()).collect();
    for n in nodes {
        let (label, [x, y, width, height]) = (n.label.as_str(), n.frame);
        let button = || Some(Button { label: label.to_string(), element: n.element });
        if label == "Next hand" && width == 362 {
            v.next_hand = Some(n.element);
        } else if !label.is_empty() && (600..=608).contains(&y) && height == 50 && width > 60 {
            match label.split_whitespace().next().unwrap_or("") {
                "Check" => v.check = button(),
                "Call" => v.call = button(),
                "Raise" | "Bet" => v.raise = button(),
                word if word.starts_with("All") => v.all_in = button(),
                _ => {}
            }
        } else if label == "Fold" && (151..=174).contains(&y) {
            v.folded.extend(seat_at(middle(&n.frame)));
        } else if (470..=490).contains(&y) && is_amount(label) {
            if v.pot == 0 {
                v.pot = amount(label);
            }
        } else if x > 200
            && y > 660
            && let Some((_, stack)) = label.rsplit_once('\n')
        {
            v.stack = amount(stack);
        }
    }
    v
}

/// The open bet size menu.
#[derive(Clone, Debug, PartialEq)]
pub struct BetMenu {
    pub shown: i64,
    pub label: String,
    pub knob_x: f64,
    pub confirm: Element,
}

pub fn bet_menu(nodes: &[Node]) -> Option<BetMenu> {
    let inside = |y: i32, low, high| low < y && y < high;
    let shown = nodes
        .iter()
        .find(|n| !n.label.is_empty() && inside(n.frame[1], 555, 575) && n.frame[0] < 100 && n.frame[2] < 80)?;
    let knob = nodes.iter().find(|n| n.frame[2..] == [48, 48] && inside(n.frame[1], 540, 560))?;
    let confirm = nodes.iter().find(|n| n.frame[2..] == [30, 30] && inside(n.frame[1], 550, 570))?;
    Some(BetMenu {
        shown: amount(&shown.label),
        label: shown.label.clone(),
        knob_x: knob.frame[0] as f64 + 24.0,
        confirm: confirm.element,
    })
}

/// The small button that opens the bet size menu.
pub fn bet_menu_button(nodes: &[Node]) -> Option<Element> {
    nodes.iter().find(|n| n.frame == [332, 604, 50, 50]).map(|n| n.element)
}
