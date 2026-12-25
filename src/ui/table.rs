//! The card table: what the game looks like, and how it is painted.

use super::look::*;
use crate::cards::Card;
use crate::config::chips;
use crate::engine::Act;
use crate::events::{Event, Shown, Turn};
use crate::screen::SEATS;
use crate::tracker::ME;
use crate::words;
use opentui::prelude::*;

/// One hand that is over, or the one that is being played.
#[derive(Clone, Debug, Default)]
pub struct Row {
    pub hand: u32,
    pub hole: Vec<Card>,
    pub board: Vec<Card>,
    pub moves: Vec<String>,
    pub change: Option<i64>,
}

/// Everything that is known about the game, put together from the player's events.
#[derive(Clone, Debug, Default)]
pub struct Game {
    pub stakes: String,
    pub hands: u32,
    pub names: Vec<String>,
    pub shown: Shown,
    pub rows: Vec<Row>,
    pub first_stack: Option<i64>,
    pub turn: Option<Turn>,
    /// From my turn to the touch, in milliseconds.
    pub speeds: Vec<u64>,
    pub status: String,
    pub notes: Vec<String>,
    pub filming: bool,
}

impl Game {
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::HandStart { hand, stack, names } => {
                self.names.clone_from(names);
                self.first_stack.get_or_insert(*stack);
                self.shown = Shown { stack: *stack, ..Shown::default() };
                self.turn = None;
                self.status.clear();
                self.rows.push(Row { hand: *hand, ..Row::default() });
            }
            Event::Cards { hole, board } => {
                if let Some(row) = self.rows.last_mut() {
                    (row.hole, row.board) = (hole.clone(), board.clone());
                }
            }
            Event::Acted(turn) => {
                if let Some(row) = self.rows.last_mut() {
                    row.moves.push(words::did(turn));
                }
                self.speeds.push(turn.turn_to_touch_ms);
                self.turn = Some(turn.clone());
            }
            Event::Table(shown) => self.shown = (**shown).clone(),
            Event::HandEnd { start, end, .. } => {
                if let Some(row) = self.rows.last_mut() {
                    row.change = Some(end - start);
                }
                self.shown = Shown { stack: *end, ..Shown::default() };
                self.filming = false;
            }
            Event::Note { text } => self.notes.push(text.clone()),
            Event::Status { text } => self.status.clone_from(text),
            Event::Recording { .. } => self.filming = true,
            Event::Lost { .. } => {}
        }
    }

    pub fn change(&self) -> i64 {
        self.rows.iter().filter_map(|r| r.change).sum()
    }

    /// The middle one of all speeds.
    pub fn speed(&self) -> Option<u64> {
        let mut all = self.speeds.clone();
        all.sort_unstable();
        all.get(all.len() / 2).copied()
    }
}

fn centered(p: &mut Painter<'_>, x: i32, width: i32, y: i32, text: &str, style: Style) {
    let shown: String = text.chars().take(width.max(0) as usize).collect();
    let used = p.text_width(&shown) as i32;
    p.text(x + (width - used) / 2, y, &shown, style);
}

/// How a playing card is drawn: with all its corners, or as a small tile.
#[derive(Clone, Copy, PartialEq)]
pub enum Size {
    Big,
    Small,
}

impl Size {
    pub fn cells(self) -> (i32, i32) {
        if self == Self::Big { (7, 5) } else { (5, 3) }
    }
}

pub fn paint_card(p: &mut Painter<'_>, x: i32, y: i32, card: Option<Card>, size: Size) {
    let (w, h) = size.cells();
    let Some(card) = card else {
        p.fill(x, y, w as u32, h as u32, BACK);
        for row in 0..h {
            p.text(x, y + row, &"░".repeat(w as usize), Style::new().fg(BACK_LINES).bg(BACK));
        }
        return;
    };
    let red = matches!(card[1], b'h' | b'd');
    let ink = Style::new().fg(if red { RED_SUIT } else { BLACK_SUIT }).bg(PAPER).bold();
    let text = words::card(card);
    let suit: String = text.chars().last().into_iter().collect();
    let rank = text.trim_end_matches(suit.as_str());
    p.fill(x, y, w as u32, h as u32, PAPER);
    p.text(x + 1, y, rank, ink);
    if size == Size::Big {
        p.text(x + 3, y + 2, &suit, ink);
        p.text(x + w - 1 - rank.len() as i32, y + h - 1, rank, ink);
    } else {
        p.text(x + w - 2, y + h - 1, &suit, ink);
    }
}

/// The table with its bots, the board, and my cards.
pub struct Felt(pub Game);

impl Felt {
    fn bot(&self, p: &mut Painter<'_>, seat: usize, x: i32, width: i32, y: i32) {
        let shown = &self.0.shown;
        let out = shown.bots.folded.has(seat);
        let acting = shown.turn == Some(seat);
        let name = self.0.names.get(seat).map_or("·", |n| n.as_str());
        let bright = if out { FELT_DIM } else { CHALK };
        let head = Style::new().fg(if acting { AMBER } else { bright }).bold();
        let dealer = if shown.button == Some(seat) { " ●" } else { "" };
        let mark = if acting { "▸ " } else { "" };
        centered(p, x, width, y, &format!("{mark}{name}{dealer}"), head);
        centered(p, x, width, y + 1, &chips(shown.bots.stacks[seat]), Style::new().fg(FELT_TEXT));
        let bet = shown.bots.bets[seat];
        if out {
            centered(p, x, width, y + 2, "folded", Style::new().fg(FELT_DIM));
        } else if bet > 0 {
            centered(p, x, width, y + 2, &format!("◉ {}", chips(bet)), Style::new().fg(AMBER));
        }
    }
}

impl Component for Felt {
    fn paint(&self, p: &mut Painter<'_>) {
        let (w, h) = (p.width() as i32, p.height() as i32);
        p.fill(0, 0, w as u32, h as u32, FELT);
        let game = &self.0;
        let Some(row) = game.rows.last() else {
            centered(p, 0, w, h / 2 - 1, "♠  ♥  ♣  ♦", Style::new().fg(FELT_DIM));
            return centered(p, 0, w, h / 2 + 1, &game.status, Style::new().fg(CHALK));
        };
        let size = if h >= 15 { Size::Big } else { Size::Small };
        let (cw, ch) = size.cells();
        // The bots above, the board in the middle, my cards below, and air around them if there is room.
        let spare = (h - 3 - 2 * ch).max(0);
        let (top, bottom) = (i32::from(spare > 3), i32::from(spare > 2));
        let board_y = top + 3 + (spare - top - bottom) / 2;
        let place = w / SEATS as i32;
        (0..SEATS).for_each(|seat| self.bot(p, seat, place * seat as i32 + (w % SEATS as i32) / 2, place, top));
        let total = 5 * cw + 4;
        let left = (w - total) / 2;
        for k in 0..5 {
            let x = left + k as i32 * (cw + 1);
            match row.board.get(k) {
                Some(card) => paint_card(p, x, board_y, Some(*card), size),
                None => p.fill(x, board_y, cw as u32, ch as u32, FELT_DARK),
            }
        }
        let pot = game.shown.bots.pot + game.shown.bots.bets.iter().sum::<i64>() + game.shown.put;
        if pot > 0 && left > 12 {
            centered(p, 0, left, board_y + ch / 2 - 1, "POT", Style::new().fg(FELT_TEXT));
            centered(p, 0, left, board_y + ch / 2, &chips(pot), Style::new().fg(CHALK).bold());
        }

        let mine_y = h - ch - bottom;
        let mine_x = (w - 2 * cw - 1) / 2;
        for k in 0..2 {
            paint_card(p, mine_x + k * (cw + 1), mine_y, row.hole.get(k as usize).copied(), size);
        }
        let shown = &game.shown;
        let (state, color) = match (shown.folded, shown.turn) {
            _ if row.change.is_some() => ("hand over", FELT_TEXT),
            (true, _) => ("folded", FELT_DIM),
            (_, Some(ME)) => ("to act", AMBER),
            _ => ("waiting", FELT_TEXT),
        };
        let dealer = if shown.button == Some(ME) { "Pilot ●" } else { "Pilot" };
        centered(p, 0, mine_x, mine_y + ch / 2 - 1, dealer, Style::new().fg(CHALK).bold());
        centered(p, 0, mine_x, mine_y + ch / 2, &chips(shown.stack), Style::new().fg(FELT_TEXT));
        let right = mine_x + 2 * cw + 1;
        centered(p, right, w - right, mine_y + ch / 2 - 1, state, Style::new().fg(color));
        if let Some(last) = row.moves.last() {
            centered(p, right, w - right, mine_y + ch / 2, last, Style::new().fg(CHALK).bold());
        }
    }
}

/// What the model thought about the last move, as bars.
pub struct Thinking(pub Option<Turn>);

impl Component for Thinking {
    fn paint(&self, p: &mut Painter<'_>) {
        let Some(turn) = &self.0 else {
            return p.text(0, 0, "The first decision will appear here.", Style::new().fg(MUTED));
        };
        let (w, h) = (p.width() as i32, p.height() as i32);
        let owed = if turn.price > 0 { format!(", {} to call", chips(turn.price)) } else { String::new() };
        let street = words::street(&turn.board);
        p.text(0, 0, &format!("{street}: pot {}{owed}", chips(turn.pot)), Style::new().fg(TEXT));
        let mut odds = turn.odds.clone();
        odds.sort_by(|a, b| b.p.total_cmp(&a.p));
        let label = 18.min(w / 3).max(8);
        let bar = (w - label - 6).max(4);
        let lines = (h - 4).max(1) as usize;
        for (k, chance) in odds.iter().take(lines).enumerate() {
            let y = 1 + k as i32;
            let played = chance.act == turn.wanted && (chance.act != Act::Raise || k == 0 || chance.to == turn.to);
            let color = if played { AMBER } else { BAR };
            let name: String = words::option(chance, turn).chars().take(label as usize - 1).collect();
            p.text(0, y, &name, Style::new().fg(if played { TEXT } else { MUTED }));
            p.fill(label, y, bar as u32, 1, TRACK);
            let eighths = (chance.p * f64::from(bar) * 8.0).round() as i32;
            p.fill(label, y, (eighths / 8) as u32, 1, color);
            if eighths % 8 > 0 {
                let part = char::from_u32(0x2590 - (eighths % 8) as u32).unwrap_or('▌');
                p.cell(label + eighths / 8, y, part, Style::new().fg(color).bg(TRACK));
            }
            p.text(label + bar + 1, y, &format!("{:>4.0}%", chance.p * 100.0), Style::new().fg(MUTED));
        }
        let ready = if turn.ahead { "ready before the turn".into() } else { format!("{} ms to decide", turn.model_ms) };
        p.text(0, h - 2, words::by(turn.by), Style::new().fg(MUTED));
        let speed = format!("{ready}, {} ms to the touch", turn.turn_to_touch_ms);
        p.text(0, h - 1, &speed, Style::new().fg(GOOD));
        if let Some(jev) = words::jev(turn) {
            let x = p.text_width(&speed) as i32 + 2;
            if x + p.text_width(&jev) as i32 <= w {
                p.text(x, h - 1, &jev, Style::new().fg(MUTED));
            } else if h > 5 {
                let by = p.text_width(words::by(turn.by)) as i32 + 2;
                if by + p.text_width(&jev) as i32 <= w {
                    p.text(by, h - 2, &jev, Style::new().fg(MUTED));
                }
            }
        }
    }
}

/// The last hands, newest first.
pub struct History(pub Vec<Row>);

impl Component for History {
    fn paint(&self, p: &mut Painter<'_>) {
        let (w, h) = (p.width() as i32, p.height() as usize);
        for (y, row) in self.0.iter().rev().take(h).enumerate() {
            let y = y as i32;
            p.text(0, y, &format!("{:>3}", row.hand), Style::new().fg(MUTED));
            let mut x = 5;
            for card in &row.hole {
                let red = matches!(card[1], b'h' | b'd');
                let text = words::card(*card);
                p.text(x, y, &text, Style::new().fg(if red { RED_TEXT } else { TEXT }));
                x += 4;
            }
            let change = row.change.map(words::change).unwrap_or_default();
            let space = (w - 14 - 1 - p.text_width(&change) as i32).max(0) as usize;
            let moves: String = row.moves.join(", ").chars().take(space).collect();
            p.text(14, y, &moves, Style::new().fg(MUTED));
            let color = match row.change {
                Some(n) if n > 0 => GOOD,
                Some(n) if n < 0 => RED_TEXT,
                _ => MUTED,
            };
            p.text(w - p.text_width(&change) as i32, y, &change, Style::new().fg(color).bold());
        }
    }
}
