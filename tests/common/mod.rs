//! A pretend Offsuit: a home screen, the stakes sheet, and a bot table where random bots play by the rules. It shows
//! labels at the places where the real app has them, and panics when something is pressed that must never be.

#![allow(dead_code)] // not every test file uses all of it

use offsuit_pilot::ax::{Element, Node};
use offsuit_pilot::cards::{self, Card};
use offsuit_pilot::config::{STAKES, Stakes, chips};
use offsuit_pilot::engine::{Act, Brain, By, Chance, Decision, Question};
use offsuit_pilot::phone::Screen;
use offsuit_pilot::player::CardFeed;
use offsuit_pilot::problem::Res;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, sleep};

pub const ME: usize = 5;

pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.0 ^ self.0 >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ z >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ z >> 31
    }
    pub fn below(&mut self, n: i64) -> i64 {
        (self.next() % n.max(1) as u64) as i64
    }
    pub fn percent(&mut self, p: i64) -> bool {
        self.below(100) < p
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    Home,
    Sheet,
    Table,
}

const CHECK: i64 = 1;
const CALL: i64 = 2;
const RAISE: i64 = 4;
const MENU: i64 = 5;
const CONFIRM: i64 = 6;
const NEXT: i64 = 7;
const ARENA: i64 = 8;
const START: i64 = 9;
/// Nothing with this number or a higher one may ever be pressed.
const FORBIDDEN: i64 = 100;

pub struct World {
    pub rng: Rng,
    pub place: Place,
    pub balance: i64,
    pub slider: usize,
    /// Whether dragging the stakes slider does anything.
    pub slider_works: bool,
    pub stack: [i64; 6],
    pub put: [i64; 6],
    pub live: [bool; 6],
    folded_label: [bool; 6],
    pub pot: i64,
    pub queue: Vec<usize>,
    cur: i64,
    jump: i64,
    pub street: usize,
    pub small: usize,
    pub deck: Vec<Card>,
    menu: Option<i64>,
    raise_shown: i64,
    pub over: bool,
    due: Instant,
    pub hands: u32,
    pub mine: Vec<(Act, i64)>,
    /// This many touches at my turn are ignored, as if they had missed.
    pub misses: u32,
    /// What the bet slider can be moved to at most, to make it fail.
    pub stuck_at: Option<i64>,
    pub pressed: Vec<String>,
}

fn node(id: i64, label: impl Into<String>, frame: [i32; 4]) -> Node {
    Node { element: Element { pid: 1, id }, label: label.into(), frame }
}

impl World {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: Rng(seed),
            place: Place::Home,
            balance: 22_330,
            slider: 3,
            slider_works: true,
            stack: [0; 6],
            put: [0; 6],
            live: [false; 6],
            folded_label: [false; 6],
            pot: 0,
            queue: vec![],
            cur: 0,
            jump: 0,
            street: 0,
            small: 0,
            deck: vec![],
            menu: None,
            raise_shown: 0,
            over: true,
            due: Instant::now(),
            hands: 0,
            mine: vec![],
            misses: 0,
            stuck_at: None,
            pressed: vec![],
        }
    }

    /// At a table, before the first hand.
    pub fn seated(seed: u64, stakes: usize) -> Self {
        let mut w = Self::new(seed);
        w.slider = stakes;
        w.place = Place::Table;
        let most = STAKES[stakes].most;
        w.stack = std::array::from_fn(|_| most - w.rng.below(most / 2));
        w.stack[ME] = most;
        w.small = w.rng.below(6) as usize;
        w
    }

    pub fn stakes(&self) -> &'static Stakes {
        &STAKES[self.slider]
    }

    fn big(&self) -> i64 {
        self.stakes().blinds.big
    }

    fn pay(&mut self, seat: usize, to: i64) {
        let more = (to - self.put[seat]).min(self.stack[seat]);
        self.stack[seat] -= more;
        self.put[seat] += more;
    }

    fn deal(&mut self) {
        self.hands += 1;
        // A bot without chips sits out for one hand, although its new chips can be seen at once.
        let playing: Vec<bool> = self.stack.iter().map(|chips| *chips > 0).collect();
        for seat in 0..ME {
            if self.stack[seat] == 0 {
                self.stack[seat] = self.stakes().most;
            }
        }
        let after = |seat: usize| (1..=6).map(|k| (seat + k) % 6).find(|s| playing[*s]).unwrap();
        self.small = after(self.small);
        let big = after(self.small);
        (self.put, self.pot, self.street, self.over, self.menu) = ([0; 6], 0, 0, false, None);
        (self.live, self.folded_label) = (std::array::from_fn(|s| playing[s]), [false; 6]);
        let blinds = self.stakes().blinds;
        let small = self.small;
        self.pay(small, blinds.small);
        self.pay(big, blinds.big);
        (self.cur, self.jump) = (blinds.big, blinds.big);
        self.queue = (1..=6).map(|k| (big + k) % 6).filter(|s| self.live[*s] && self.stack[*s] > 0).collect();
        let mut all: Vec<Card> = b"23456789TJQKA".iter().flat_map(|r| b"shdc".iter().map(|s| [*r, *s])).collect();
        for k in (1..all.len()).rev() {
            all.swap(k, self.rng.below(k as i64 + 1) as usize);
        }
        self.deck = all;
        self.wait(300);
        self.my_turn();
    }

    fn wait(&mut self, ms: u64) {
        self.due = Instant::now() + Duration::from_millis(ms);
    }

    fn my_turn(&mut self) {
        self.menu = None;
        self.raise_shown = self.least();
    }

    pub fn least(&self) -> i64 {
        (self.cur + self.jump).max(self.big()).min(self.most())
    }

    pub fn most(&self) -> i64 {
        self.stack[ME] + self.put[ME]
    }

    pub fn price(&self) -> i64 {
        (self.cur - self.put[ME]).min(self.stack[ME])
    }

    /// All chips that are in the middle.
    pub fn middle(&self) -> i64 {
        self.pot + self.put.iter().sum::<i64>()
    }

    fn act(&mut self, seat: usize, act: Act, to: i64) {
        assert_eq!(self.queue.first(), Some(&seat), "it was not their turn");
        self.queue.remove(0);
        match act {
            Act::Fold => {
                self.live[seat] = false;
                self.folded_label[seat] = true;
            }
            Act::Check => assert_eq!(self.put[seat], self.cur, "a check with something to pay"),
            Act::Call => self.pay(seat, self.cur),
            Act::Raise | Act::AllIn => {
                let all = self.stack[seat] + self.put[seat];
                assert!(to > self.cur && to <= all, "a raise to {to} with {all} over {}", self.cur);
                assert!(to >= self.cur + self.jump || to == all, "a raise that is too small");
                self.pay(seat, to);
                self.jump = self.jump.max(to - self.cur);
                self.cur = to;
                let others = (1..6).map(|k| (seat + k) % 6);
                self.queue = others.filter(|s| self.live[*s] && self.stack[*s] > 0).collect();
            }
        }
        if seat == ME {
            self.mine.push((act, to));
        }
        let wait = 120 + self.rng.below(500) as u64;
        self.wait(wait);
        if self.live.iter().filter(|l| **l).count() == 1 {
            self.queue.clear();
        }
        self.my_turn();
    }

    /// Lets time pass: the bots act, cards are dealt, and hands end.
    pub fn tick(&mut self) {
        if self.place != Place::Table || self.over || Instant::now() < self.due {
            return;
        }
        if let Some(&seat) = self.queue.first() {
            if seat == ME {
                return;
            }
            let owed = self.cur - self.put[seat];
            let all = self.stack[seat] + self.put[seat];
            let least = self.cur + self.jump;
            let raises = self.queue.len() > 1 || self.stack[ME] > 0;
            return if raises && all > least && self.rng.percent(12) {
                let to = if self.rng.percent(8) { all } else { least + self.big() * self.rng.below(4) };
                self.act(seat, Act::Raise, to.min(all));
            } else if owed == 0 {
                self.act(seat, Act::Check, 0);
            } else if self.rng.percent(45) {
                self.act(seat, Act::Call, 0);
            } else {
                self.act(seat, Act::Fold, 0);
            };
        }
        // The round is over: the chips go to the middle.
        self.pot += self.put.iter().sum::<i64>();
        self.put = [0; 6];
        let playing: Vec<usize> = (0..6).filter(|s| self.live[*s]).collect();
        if playing.len() == 1 || self.street == 3 {
            let winner = playing[self.rng.below(playing.len() as i64) as usize];
            self.stack[winner] += self.pot;
            (self.pot, self.over) = (0, true);
            return;
        }
        self.street += 1;
        (self.cur, self.jump) = (0, self.big());
        let able: Vec<usize> =
            (0..6).map(|k| (self.small + k) % 6).filter(|s| self.live[*s] && self.stack[*s] > 0).collect();
        self.queue = if able.len() > 1 { able } else { vec![] };
        self.wait(900);
        self.my_turn();
    }

    pub fn table_cards(&self) -> cards::Table {
        let board = [0, 3, 4, 5][self.street];
        cards::Table { hole: std::array::from_fn(|k| Some(self.deck[k])), board: self.deck[2..2 + board].to_vec() }
    }

    pub fn is_mine(&self) -> bool {
        self.place == Place::Table && !self.over && self.queue.first() == Some(&ME) && Instant::now() >= self.due
    }

    pub fn nodes(&self) -> Vec<Node> {
        let mut out = vec![];
        match self.place {
            Place::Home => {
                out.push(node(20, chips(self.balance), [0, 150, 402, 72]));
                out.push(node(FORBIDDEN, "Cash Games\nPlay against real opponents", [30, 282, 342, 200]));
                out.push(node(ARENA, "AI Arena\nPlay against AI opponents", [372, 282, 30, 200]));
                out.push(node(FORBIDDEN, "Create an account\nKeep your chips and items\nCreate", [20, 572, 362, 72]));
                out.push(node(21, chips(self.balance), [177, 77, 47, 18]));
                out.push(node(36, "3", [346, 68, 48, 36])); // unread messages
            }
            Place::Sheet => {
                let stakes = self.stakes();
                let buy_in = if self.balance >= stakes.most { stakes.most } else { stakes.least };
                let short = if buy_in % 1000 == 0 { format!("{}K", buy_in / 1000) } else { buy_in.to_string() };
                out.push(node(22, short, [20, 437, 362, 80]));
                out.push(node(23, format!("{} stakes", stakes.name), [20, 660, 180, 20]));
                out.push(node(24, stakes.buy_in, [202, 660, 180, 20]));
                out.push(node(START, "Start game", [20, 760, 362, 60]));
                out.push(node(FORBIDDEN, "Buy 100K", [20, 830, 362, 30]));
            }
            Place::Table => self.table(&mut out),
        }
        out
    }

    fn table(&self, out: &mut Vec<Node>) {
        for (seat, name) in ["Olivia", "Luna", "Evelyn", "Marc", "Mia"].into_iter().enumerate() {
            let x = 19 + 76 * seat as i32;
            out.push(node(30, name, [x, 210, 60, 15]));
            out.push(node(31, chips(self.stack[seat]), [x, 224, 60, 18]));
            if self.put[seat] > 0 {
                out.push(node(32, chips(self.put[seat]), [x + 15, 261, 30, 20]));
            }
            if self.folded_label[seat] {
                out.push(node(33, "Fold", [x + 10, 160, 40, 20]));
            }
        }
        out.push(node(34, chips(self.pot), [300, 480, 80, 30]));
        out.push(node(35, format!("High Card\n{}", chips(self.stack[ME])), [221, 675, 160, 145]));
        if self.over {
            out.push(node(NEXT, "Next hand", [20, 604, 362, 50]));
        } else if self.is_mine() {
            if let Some(shown) = self.menu {
                let range = (self.most() - self.least()).max(1);
                let x = 136.0 + 184.0 * (shown - self.least()) as f64 / range as f64;
                out.push(node(36, chips(shown), [44, 565, 44, 20]));
                out.push(node(37, "", [x as i32 - 24, 551, 48, 48]));
                out.push(node(CONFIRM, "", [352, 560, 30, 30]));
                out.push(node(38, "1 BB", [20, 604, 95, 50]));
            } else {
                let price = self.price();
                out.push(match price {
                    0 => node(CHECK, "Check", [20, 604, 150, 50]),
                    _ if price == self.stack[ME] => node(CALL, "All-in", [20, 604, 150, 50]),
                    _ => node(CALL, format!("Call {}", chips(price)), [20, 604, 150, 50]),
                });
                if self.stack[ME] > price {
                    out.push(node(RAISE, format!("Raise {}", chips(self.raise_shown)), [176, 604, 150, 50]));
                    out.push(node(MENU, "", [332, 604, 50, 50]));
                }
            }
        } else if !self.live[ME] {
            out.push(node(FORBIDDEN, "Skip hand", [20, 604, 362, 50]));
        }
    }

    fn press(&mut self, id: i64) {
        assert!(id < FORBIDDEN, "it pressed something that it must never press");
        let labels = self.nodes();
        let label = labels.iter().find(|n| n.element.id == id).map(|n| n.label.clone());
        let label = label.expect("it pressed something that is not there");
        self.pressed.push(label);
        if self.misses > 0 && self.is_mine() {
            self.misses -= 1;
            return;
        }
        match id {
            ARENA => self.place = Place::Sheet,
            START => {
                let stakes = self.stakes();
                let buy_in = if self.balance >= stakes.most { stakes.most } else { stakes.least };
                assert!(self.balance >= buy_in, "it could not pay for this");
                self.balance -= buy_in;
                self.stack = [stakes.most; 6];
                self.stack[ME] = buy_in;
                self.place = Place::Table;
                self.deal();
            }
            NEXT => self.deal(),
            CHECK => self.act(ME, Act::Check, 0),
            CALL => self.act(ME, Act::Call, 0),
            RAISE => self.act(ME, Act::Raise, self.raise_shown),
            MENU => self.menu = Some(self.raise_shown),
            CONFIRM => {
                let to = self.menu.expect("the menu is open");
                self.act(ME, Act::Raise, to);
            }
            _ => panic!("nothing happens when that is pressed"),
        }
    }
}

/// The phone's side of the pretend Offsuit.
#[derive(Clone)]
pub struct Pretend(pub Arc<Mutex<World>>);

impl Pretend {
    pub fn new(world: World) -> Self {
        Self(Arc::new(Mutex::new(world)))
    }
    pub fn world(&self) -> MutexGuard<'_, World> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Cards as the camera would read them, a moment after they were dealt.
    pub fn camera(&self) -> CardFeed {
        let (want, mut wanted) = watch::channel(None);
        let (send, seen) = mpsc::channel(4);
        let world = self.clone();
        tokio::spawn(async move {
            loop {
                let Ok(now) = wanted.wait_for(|w: &Option<_>| w.is_some()).await.map(|w| *w) else { return };
                let Some((hand, _)) = now else { continue };
                sleep(Duration::from_millis(170)).await;
                let table = world.world().table_cards();
                if send.send((hand, Ok(table))).await.is_err() {
                    return;
                }
            }
        });
        CardFeed { want, seen }
    }
}

impl Screen for Pretend {
    async fn read(&mut self) -> Res<Vec<Node>> {
        sleep(Duration::from_millis(18)).await;
        let mut world = self.world();
        world.tick();
        Ok(world.nodes())
    }

    async fn press(&mut self, element: Element) -> Res<()> {
        self.world().press(element.id);
        Ok(())
    }

    async fn fold(&mut self) -> Res<()> {
        let mut world = self.world();
        assert!(world.is_mine() && world.menu.is_none(), "a fold when it is not my turn");
        if world.misses > 0 {
            world.misses -= 1;
        } else {
            world.act(ME, Act::Fold, 0);
        }
        Ok(())
    }

    async fn drag(&mut self, _: (f64, f64), to: (f64, f64), _: u32, _: f64) -> Res<()> {
        let mut world = self.world();
        if world.place == Place::Sheet && world.slider_works {
            let near = |s: &Stakes| (s.x - to.0).abs();
            world.slider = (0..STAKES.len()).min_by(|a, b| near(&STAKES[*a]).total_cmp(&near(&STAKES[*b]))).unwrap();
        }
        Ok(())
    }

    async fn slide(&mut self, _: f64, to: f64, _: f64) -> Res<()> {
        let mut world = self.world();
        assert!(world.menu.is_some(), "the bet menu is not open");
        let (least, most, big) = (world.least(), world.most(), world.big());
        let part = ((to - 136.0) / 184.0).clamp(0.0, 1.0);
        let steps = (part * (most - least) as f64 / big as f64).round() as i64;
        let shown = if part > 0.995 { most } else { (least + steps * big).min(most) };
        world.menu = Some(shown.min(world.stuck_at.unwrap_or(i64::MAX)).max(least));
        Ok(())
    }
}

/// Decides at random, but always the same for the same question.
pub struct Coin;

impl Brain for Coin {
    fn decide(&self, q: &Question) -> Res<Decision> {
        let mut rng = Rng(q.seed());
        let left = q.starts[ME] - q.hand.total[ME];
        let act = match rng.below(10) {
            0 | 1 => Act::Fold,
            2..=6 => Act::Call,
            _ => Act::Raise,
        };
        let to = if rng.percent(10) { left } else { q.hand.cur + q.hand.jump + rng.below(8 * q.hand.blinds.big) };
        let to = (act == Act::Raise).then_some(to.min(left));
        Ok(Decision { by: By::Table, act, to, why: None, odds: vec![Chance { act, to, p: 1.0 }], ms: 1 })
    }
}
