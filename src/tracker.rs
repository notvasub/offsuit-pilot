//! Rebuilds the betting history of a hand, move by move.
//!
//! The poker model needs to know everything that has happened, but the screen only shows the chips in front of each
//! player right now, and the bots often act faster than it can be read. So this follows whose turn it must be, and
//! works out the moves that lead from one reading to the next. When more than one story fits, it says so ([`Lost`])
//! instead of guessing.
//!
//! Seats 0 to 4 are the bots, from left to right, and 5 is me. Play goes round in that order.

use crate::screen::{SEATS, View};
use std::collections::BTreeMap;

pub const ME: usize = 5;
const ALL: usize = 6;

/// The readings do not fit together.
#[derive(Clone, Debug, PartialEq)]
pub struct Lost(pub String);

fn lost<T>(why: impl Into<String>) -> Result<T, Lost> {
    Err(Lost(why.into()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blinds {
    pub small: i64,
    pub big: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Move {
    Fold,
    Check,
    Call,
    Raise(i64),
}

/// A set of seats.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seats(u8);

impl Seats {
    pub fn all() -> Self {
        Self(0b11_1111)
    }
    pub fn has(self, seat: usize) -> bool {
        self.0 >> seat & 1 == 1
    }
    pub fn add(&mut self, seat: usize) {
        self.0 |= 1 << seat;
    }
    pub fn remove(&mut self, seat: usize) {
        self.0 &= !(1 << seat);
    }
    pub fn len(self) -> usize {
        self.0.count_ones() as usize
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
    pub fn iter(self) -> impl Iterator<Item = usize> + Clone {
        (0..ALL).filter(move |s| self.has(*s))
    }
}

impl FromIterator<usize> for Seats {
    fn from_iter<T: IntoIterator<Item = usize>>(seats: T) -> Self {
        let mut out = Self::default();
        seats.into_iter().for_each(|s| out.add(s));
        out
    }
}

/// What one look at the table says about the betting.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reading {
    /// Chips in front of each bot, 0 for none.
    pub bets: [i64; SEATS],
    pub stacks: [i64; SEATS],
    /// Seats that show "Fold".
    pub folded: Seats,
    pub pot: i64,
    /// Whether my buttons are up.
    pub mine: bool,
}

impl From<&View> for Reading {
    fn from(v: &View) -> Self {
        let list = |m: &BTreeMap<usize, i64>| std::array::from_fn(|s| m.get(&s).copied().unwrap_or(0));
        Self {
            bets: list(&v.bets),
            stacks: list(&v.stacks),
            folded: v.folded.iter().copied().collect(),
            pot: v.pot,
            mine: v.mine(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hand {
    pub blinds: Blinds,
    pub order: Vec<usize>,
    pub button: usize,
    pub seats: Seats,
    pub live: Seats,
    pub allin: Seats,
    pub hist: Vec<(usize, Move)>,
    pub total: [i64; ALL],
    pub put: [i64; ALL],
    /// The bet to match, and the smallest allowed raise step.
    pub cur: i64,
    pub jump: i64,
    pub street: usize,
    paid: i64,
    pub settled: bool,
    pub queue: Vec<usize>,
    /// Stacks before the blinds, by how often each value was read.
    began: [Vec<(i64, u32)>; ALL],
}

/// A new hand, worked out from the last hand's blinds, for when a blind's label is missing.
pub fn deal(blinds: Blinds, last: Option<[usize; 2]>, bets: &[i64; SEATS]) -> Option<Hand> {
    let [small, big] = last?.map(|seat| (seat + 1) % ALL);
    let shown = |s: usize| bets.get(s).copied().filter(|v| *v > 0);
    let fits = shown(small).is_none_or(|v| v >= blinds.small)
        && shown(big).is_none_or(|v| v >= blinds.big)
        && (0..SEATS).all(|s| bets[s] != blinds.small || s == small);
    if !fits {
        return None;
    }
    let mut both = [0; SEATS];
    for (s, v) in [(small, blinds.small), (big, blinds.big)] {
        if s != ME {
            both[s] = v;
        }
    }
    Hand::new(blinds, &both, Seats::all()).ok()
}

impl Hand {
    /// The first bets shown, by bot seat. The seats that hold the blinds' amounts are the blinds; a missing one is me.
    pub fn new(blinds: Blinds, bets: &[i64; SEATS], seats: Seats) -> Result<Self, Lost> {
        let ring: Vec<usize> = seats.iter().collect();
        if ring.len() < 3 {
            return lost("fewer than three players");
        }
        let holds = |amount| (0..SEATS).find(|s| bets[*s] == amount && seats.has(*s));
        let after = |seat: usize, k: usize| {
            let at = ring.iter().position(|s| *s == seat).unwrap_or(0);
            ring[(at + k) % ring.len()]
        };
        let (small, big) = match (holds(blinds.small), holds(blinds.big)) {
            (None, None) => return lost("no blinds seen"),
            (Some(small), big) => (small, big.unwrap_or(after(small, 1))),
            (None, Some(big)) => (after(big, ring.len() - 1), big),
        };
        let known = |s: usize| s == ME || bets[s] > 0;
        if after(small, 1) != big || !known(small) || !known(big) {
            return lost(format!("blinds do not fit: {bets:?}"));
        }
        let order: Vec<usize> = (0..ring.len()).map(|k| after(small, k)).collect();
        let mut put = [0; ALL];
        (put[small], put[big]) = (blinds.small, blinds.big);
        let queue = order[2..].iter().chain(&order[..2]).copied().collect();
        Ok(Self {
            blinds,
            button: order[order.len() - 1],
            order,
            seats,
            live: seats,
            allin: Seats::default(),
            hist: vec![],
            total: [0; ALL],
            put,
            cur: blinds.big,
            jump: blinds.big,
            street: 0,
            paid: 0,
            settled: true,
            queue,
            began: Default::default(),
        })
    }

    /// Who has nothing left after the blinds has no more decisions to make.
    pub fn all_in_from_the_start(&mut self, r: &Reading) {
        for s in (0..SEATS).filter(|s| self.put[*s] > 0 && r.bets[*s] == self.put[*s] && r.stacks[*s] == 0) {
            self.allin.add(s);
            self.queue.retain(|q| *q != s);
        }
    }

    pub fn over(&self) -> bool {
        self.live.len() < 2
    }

    pub fn turn(&self) -> Option<usize> {
        self.queue.first().copied()
    }

    /// `to` is what a call brings the seat's chips to, when that is less than the full bet.
    pub fn apply(&mut self, seat: usize, what: Move, to: Option<i64>) -> Result<(), Lost> {
        if self.turn() != Some(seat) {
            return lost(format!("seat {seat} acted, expected {:?}", self.turn()));
        }
        self.queue.remove(0);
        match what {
            Move::Fold => self.live.remove(seat),
            Move::Check => {}
            Move::Call => self.put[seat] = to.unwrap_or(self.cur),
            Move::Raise(to) => {
                self.jump = self.jump.max(to - self.cur);
                (self.cur, self.put[seat]) = (to, to);
                let k = self.order.iter().position(|s| *s == seat).unwrap_or(0);
                self.queue = self.order[k + 1..].iter().chain(&self.order[..k]).copied().collect();
            }
        }
        self.hist.push((seat, what));
        self.advance();
        Ok(())
    }

    fn can_act(&self, seat: usize) -> bool {
        self.live.has(seat) && !self.allin.has(seat)
    }

    pub fn advance(&mut self) {
        let mut queue = std::mem::take(&mut self.queue);
        queue.retain(|s| self.can_act(*s));
        if self.over() {
            return;
        }
        let mut can = self.live.iter().filter(|s| self.can_act(*s));
        let (first, several) = (can.next(), can.next().is_some());
        if let Some(only) = first
            && !several
            && self.put[only] >= self.cur
        {
            queue.clear();
        }
        if queue.is_empty() && self.street < 3 {
            let round: i64 = self.put.iter().sum();
            self.settled = round == 0;
            self.paid += round;
            for (total, put) in self.total.iter_mut().zip(&mut self.put) {
                *total += std::mem::take(put);
            }
            (self.cur, self.jump) = (0, self.blinds.big);
            self.street += 1;
            if several {
                queue = self.order.iter().copied().filter(|s| self.can_act(*s)).collect();
            }
        }
        self.queue = queue;
    }

    /// Takes in one reading. Can fail halfway, so call it on a copy.
    pub fn see(&mut self, r: &Reading) -> Result<(), Lost> {
        self.steps(r)?;
        if self.settled && !self.over() {
            for s in (0..SEATS).filter(|s| self.seats.has(*s) && r.bets[*s] == self.put[*s]) {
                let before = r.stacks[s] + self.put[s] + self.total[s];
                match self.began[s].iter_mut().find(|b| b.0 == before) {
                    Some(seen) => seen.1 += 1,
                    None => self.began[s].push((before, 1)),
                }
            }
        }
        Ok(())
    }

    fn steps(&mut self, r: &Reading) -> Result<(), Lost> {
        let any = r.bets.iter().any(|b| *b > 0);
        for _ in 0..40 {
            if self.over() {
                return Ok(());
            }
            if !self.settled {
                if any && r.pot < self.paid {
                    return Ok(()); // last round's chips are still in front of the players
                }
                self.settled = true;
            }
            let Some(p) = self.turn() else { return Ok(()) };
            if p == ME {
                // A label that came late can show that somebody did not fold after all.
                let late = (0..SEATS).any(|s| r.mine && r.bets[s] > self.put[s]);
                return if late { lost("a bet does not fit my notes") } else { Ok(()) };
            }
            let shown = r.bets[p];
            if !any && r.pot > self.paid && self.put.iter().any(|p| *p > 0) {
                self.collected(r)?;
                continue;
            }
            if shown > self.put[p] {
                if r.stacks[p] == 0 {
                    self.allin.add(p);
                }
                let what = if shown > self.cur { Move::Raise(shown) } else { Move::Call };
                self.apply(p, what, Some(shown))?;
                continue;
            }
            let moved = |s: &usize| *s != ME && (r.bets[*s] > self.put[*s] || r.folded.has(*s));
            let later = self.queue[1..].iter().any(moved);
            // Chips are gone from the stack, but the label with the bet is not there yet.
            let paying = |start: i64| r.stacks[p] < start - self.total[p] - self.put[p];
            if !r.folded.has(p) && self.start(p).is_some_and(paying) {
                return Ok(());
            }
            if r.folded.has(p) || later || r.mine {
                let folds = self.cur > self.put[p] || r.folded.has(p);
                self.apply(p, if folds { Move::Fold } else { Move::Check }, None)?;
                continue;
            }
            return Ok(());
        }
        Ok(())
    }

    /// The chips went to the pot before the last answers were seen: find the folds and calls that add up.
    fn collected(&mut self, r: &Reading) -> Result<(), Lost> {
        let extra = r.pot - self.paid - self.put.iter().sum::<i64>();
        let left = self.queue.clone();
        if left.contains(&ME) {
            return lost("round ended before my turn");
        }
        // What each of them had behind before answering, and so what a call costs them.
        let base = |s: usize| self.start(s).map(|start| start - self.total[s] - self.put[s]);
        let cost: Vec<i64> = left.iter().map(|s| (self.cur - self.put[*s]).min(base(*s).unwrap_or(self.cur))).collect();
        let calls = |how: u32, k: usize| how >> k & 1 == 1;
        let mut fits: Vec<u32> = (0..1u32 << left.len())
            .filter(|how| {
                let mut sum = 0;
                for (k, s) in left.iter().enumerate().filter(|(k, _)| calls(*how, *k)) {
                    if cost[k] == 0 || r.folded.has(*s) {
                        return false;
                    }
                    sum += cost[k];
                }
                sum == extra
            })
            .collect();
        if fits.len() > 1 {
            // The callers' stacks went down, and the others' did not.
            fits.retain(|how| {
                left.iter().enumerate().all(|(k, s)| base(*s).is_some_and(|b| (r.stacks[*s] < b) == calls(*how, k)))
            });
        }
        let [how] = fits[..] else { return lost(format!("{} ways to explain the pot", fits.len())) };
        for (k, s) in left.iter().copied().enumerate() {
            if calls(how, k) {
                if r.stacks[s] == 0 {
                    self.allin.add(s);
                }
                self.apply(s, Move::Call, Some(self.put[s] + cost[k]))?;
            } else {
                self.apply(s, if self.cur == self.put[s] { Move::Check } else { Move::Fold }, None)?;
            }
        }
        Ok(())
    }

    /// The stack this seat began the hand with: the value that was read most often, the first one if there are several.
    pub fn start(&self, seat: usize) -> Option<i64> {
        let most = self.began[seat].iter().map(|b| b.1).max()?;
        self.began[seat].iter().find(|b| b.1 == most).map(|b| b.0)
    }

    pub fn price(&self) -> i64 {
        self.cur - self.put[ME]
    }

    /// Everyone's stack at the start of the hand. `now`: the chips that each has behind now.
    pub fn starts(&self, now: &[i64; ALL]) -> [i64; ALL] {
        std::array::from_fn(|s| self.start(s).unwrap_or((now[s] + self.total[s] + self.put[s]).max(1)))
    }

    /// Likely ways the turn reaches me, when the bots before me fold, check or call. Most folds first.
    pub fn futures(&self, most: usize) -> Vec<Hand> {
        let Some(before) = self.queue.iter().position(|s| *s == ME) else { return vec![] };
        if self.over() || !self.settled {
            return vec![];
        }
        let mut ways: Vec<u32> = (0..1 << before).collect();
        ways.sort_by_key(|how| how.count_ones());
        let mut out: Vec<Hand> = vec![];
        for how in ways.into_iter().take(most) {
            let mut h = self.clone();
            let fine = self.queue[..before].iter().enumerate().all(|(k, s)| {
                let what = match () {
                    _ if h.cur == h.put[*s] => Move::Check,
                    _ if how >> (before - 1 - k) & 1 == 1 => Move::Call,
                    _ => Move::Fold,
                };
                h.apply(*s, what, None).is_ok()
            });
            if fine && h.turn() == Some(ME) && h.street == self.street && out.iter().all(|o| o.hist != h.hist) {
                out.push(h);
            }
        }
        out
    }
}
