//! Plays hands: follows the table, asks the poker model, and carries out its decision.
//!
//! While the bots are still acting, the likely ways that my turn can come are already sent to the model, and the
//! touches that would follow to Jev. So most decisions are ready before the buttons appear, and the time that is left
//! is reading the screen and touching it.

use crate::cards::{self, Card};
use crate::control::{Controls, Goal, Jev, controls, sizes};
use crate::engine::{AHEAD, Act, Brain, By, Decision, Question};
use crate::events::{Event, Pick, Shown, Tell, Turn};
use crate::phone::{Camera, Screen};
use crate::problem::{Problem, Res, problem};
use crate::recorder::Recorder;
use crate::screen::{BetMenu, View, amount, bet_menu, bet_menu_button, blur, view};
use crate::tracker::{Blinds, Hand, ME, Move, Reading, Seats, deal};
use std::collections::{HashMap, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{Notify, Semaphore, mpsc, watch};
use tokio::task::AbortHandle;
use tokio::time::{Instant, sleep, timeout};

/// By street.
const BOARD_CARDS: [usize; 4] = [0, 3, 4, 5];
/// Without any progress for this long, it gives up.
const STUCK: Duration = Duration::from_secs(90);
/// The pot must stay the same for this long: Offsuit counts it up chip by chip.
const COUNTING: Duration = Duration::from_millis(300);
/// The table may contradict the notes for this long, for example while a label is missing.
const DOUBT: Duration = Duration::from_millis(700);

/// After a wait of this long, a bet is looked at again before it is confirmed.
const STALE: Duration = Duration::from_millis(50);

const IDLE: &str = "The table has not moved for a while, so I stopped. Nothing is running any more.";

// ---------------------------------------------------------------- answers that are prepared ahead

/// Work that runs on its own and keeps its result.
struct Prepared<T> {
    result: watch::Receiver<Option<Res<T>>>,
    urgent: Arc<Notify>,
    task: AbortHandle,
}

/// Nobody can ask for the result any more, so what has not started yet never will.
impl<T> Drop for Prepared<T> {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl<T: Clone + Send + Sync + 'static> Prepared<T> {
    /// Starts when the queue lets it, or at once when it becomes urgent.
    fn new(queue: Arc<Semaphore>, work: impl FnOnce() -> Res<T> + Send + 'static) -> Self {
        let (send, result) = watch::channel(None);
        let urgent = Arc::new(Notify::new());
        let hurry = urgent.clone();
        let task = tokio::spawn(async move {
            let place = tokio::select! {
                place = queue.acquire_owned() => place.ok(),
                () = hurry.notified() => None,
            };
            let run = move || {
                let done = work();
                drop(place); // only now may the next one start, even if nobody waits for this one any more
                done
            };
            let done = tokio::task::spawn_blocking(run).await;
            send.send_replace(Some(done.unwrap_or_else(|_| Err(problem("the work was stopped")))));
        });
        Self { result, urgent, task: task.abort_handle() }
    }

    fn ready(&self) -> bool {
        self.result.borrow().is_some()
    }

    fn wait(&self) -> impl Future<Output = Res<T>> + Send + use<T> {
        self.urgent.notify_one();
        let mut result = self.result.clone();
        async move {
            match result.wait_for(|r| r.is_some()).await {
                Ok(done) => done.clone().unwrap_or_else(|| Err(problem("no answer"))),
                Err(_) => Err(problem("the work was stopped")),
            }
        }
    }
}

/// What Jev was asked, with the number of its pick and the milliseconds it took.
type Asked = HashMap<(String, Controls), Prepared<(usize, u64)>>;

/// Asks Jev, and remembers what was asked already.
#[derive(Clone)]
struct Picks {
    jev: Arc<Jev>,
    asked: Arc<Mutex<Asked>>,
    queue: Arc<Semaphore>,
}

impl Picks {
    /// Puts a question in the queue, if it was not asked before.
    fn prepare(&self, goal: Goal, listed: Controls) {
        self.with(goal, listed, |_| ());
    }

    /// The answer to a question that is needed now.
    fn ask(&self, goal: Goal, listed: Controls) -> impl Future<Output = Res<(usize, u64)>> + Send + use<> {
        self.with(goal, listed, |prepared| prepared.wait())
    }

    fn with<T>(&self, goal: Goal, listed: Controls, then: impl FnOnce(&Prepared<(usize, u64)>) -> T) -> T {
        let mut asked = self.asked.lock().unwrap_or_else(|e| e.into_inner());
        let key = (goal.text(), listed);
        let new = || {
            let (jev, (want, listed)) = (self.jev.clone(), key.clone());
            Prepared::new(self.queue.clone(), move || jev.pick(&want, &listed))
        };
        if asked.len() > 2000 {
            asked.clear();
        }
        then(asked.entry(key.clone()).or_insert_with(new))
    }
}

// ---------------------------------------------------------------- cards

/// Which cards the player is waiting for: the hand's number and how many cards the board must have.
type Want = Option<(u32, usize)>;
type Seen = (u32, Res<cards::Table>);

/// Reads the cards next to the player, and only takes pictures while new cards are due.
pub struct CardFeed {
    pub want: watch::Sender<Want>,
    pub seen: mpsc::Receiver<Seen>,
}

impl CardFeed {
    pub fn new(mut camera: Camera) -> Self {
        let (want, mut wanted) = watch::channel(None);
        let (send, seen) = mpsc::channel(4);
        tokio::spawn(async move {
            loop {
                let Ok(now) = wanted.wait_for(|w| w.is_some()).await.map(|w| *w) else { return };
                let Some((hand, _)) = now else { continue };
                let table = match camera.look().await {
                    Ok(png) => tokio::task::block_in_place(|| cards::table(&png)),
                    Err(e) => Err(e),
                };
                let failed = table.is_err();
                if send.send((hand, table)).await.is_err() || failed {
                    return;
                }
            }
        });
        Self { want, seen }
    }
}

// ---------------------------------------------------------------- the player

pub struct Options {
    pub blinds: Blinds,
    pub jev: Option<Arc<Jev>>,
    pub jev_wait: Duration,
    pub last_hand: Arc<AtomicBool>,
    /// The table was open already, so its stakes are not certain.
    pub resumed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Played {
    pub start: i64,
    pub end: i64,
}

pub struct Player<S: Screen, B: Brain> {
    phone: S,
    brain: Arc<B>,
    cards: CardFeed,
    tell: Tell,
    pub film: Option<Recorder>,
    blinds: Blinds,
    picks: Option<Picks>,
    jev_wait: Duration,
    jev_failed: u32,
    resumed: bool,
    answers: HashMap<u64, Prepared<Decision>>,
    queue: Arc<Semaphore>,
    number: u32,
    hand: Option<Hand>,
    hole: Option<[Card; 2]>,
    board: Vec<Card>,
    /// The seats of the last small and big blind.
    last_blinds: Option<[usize; 2]>,
    last: View,
    pot: (i64, Instant),
    doubt: Option<Instant>,
    readings: VecDeque<Reading>,
    shown: Shown,
    /// Set from outside to stop once the current hand is over.
    pub last_hand: Arc<AtomicBool>,
}

/// What a raise can be. Offsuit's slider moves one big blind at a time, from the least to everything.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Raise {
    pub least: i64,
    pub most: i64,
    pub to: i64,
}

impl Raise {
    pub fn new(hand: &Hand, stack: i64, wanted: i64) -> Self {
        let most = stack + hand.put[ME];
        let step = hand.blinds.big;
        let least = step.max(hand.cur + hand.jump).min(most);
        let steps = ((wanted - least).max(0) + (step - 1) / 2) / step;
        let to = if wanted >= most { most } else { (least + step * steps).min(most) };
        Self { least, most, to }
    }
}

/// Fits a decision to the buttons that are there.
fn playable(d: &mut Decision, all_in: i64, can_check: bool, can_raise: bool) {
    let known = matches!(d.by, By::Table | By::Search);
    if d.by == By::Rule && matches!(d.act, Act::Raise | Act::AllIn) {
        d.act = Act::Call; // the rule thinks that opponents hold random cards, so it raises too much
    }
    if d.act == Act::AllIn {
        (d.act, d.to) = (Act::Raise, Some(all_in));
    }
    if d.act == Act::Raise && d.to.is_none_or(|to| to <= 0) {
        d.act = Act::Fold;
    }
    if d.act == Act::Raise && !can_raise {
        d.act = Act::Call;
    }
    d.act = match d.act {
        Act::Fold | Act::Call if can_check => Act::Check,
        Act::Check if !can_check => {
            if known {
                Act::Call
            } else {
                Act::Fold
            }
        }
        act => act,
    };
}

impl<S: Screen, B: Brain> Player<S, B> {
    pub fn new(phone: S, brain: Arc<B>, cards: CardFeed, tell: Tell, film: Option<Recorder>, options: Options) -> Self {
        let picks = options.jev.map(|jev| Picks { jev, asked: Arc::default(), queue: Arc::new(Semaphore::new(8)) });
        Self {
            phone,
            brain,
            cards,
            tell,
            film,
            blinds: options.blinds,
            picks,
            jev_wait: options.jev_wait,
            jev_failed: 0,
            resumed: options.resumed,
            answers: HashMap::new(),
            queue: Arc::new(Semaphore::new(AHEAD)),
            number: 0,
            hand: None,
            hole: None,
            board: vec![],
            last_blinds: None,
            last: View::default(),
            pot: (0, Instant::now()),
            doubt: None,
            readings: VecDeque::new(),
            shown: Shown::default(),
            last_hand: options.last_hand,
        }
    }

    // ------------------------------------------------------------ asking ahead

    fn question(&self, hand: &Hand, now: &[i64; 6]) -> Option<Question> {
        Some(Question { hand: hand.clone(), hole: self.hole?, board: self.board.clone(), starts: hand.starts(now) })
    }

    /// Asks the model, once for each situation. Returns the situation's number.
    fn ask(&mut self, question: Question) -> u64 {
        let mut h = DefaultHasher::new();
        (question.seed(), question.starts).hash(&mut h);
        let key = h.finish();
        self.answers.entry(key).or_insert_with(|| {
            let brain = self.brain.clone();
            Prepared::new(self.queue.clone(), move || brain.decide(&question))
        });
        key
    }

    /// Asks about the situations that are likely when my turn comes, and forgets the ones that cannot come any more.
    fn look_ahead(&mut self) {
        let Some(hand) = &self.hand else { return };
        if self.hole.is_none() || self.board.len() != BOARD_CARDS[hand.street] {
            return;
        }
        let before = hand.put;
        let futures = hand.futures(8);
        let mut keep = vec![];
        for future in futures {
            // What the bots call with is still in the stacks that are shown now.
            let now = std::array::from_fn(|s| {
                let shown = if s == ME { self.last.stack } else { self.last.stacks.get(&s).copied().unwrap_or(0) };
                shown - (future.put[s] - before[s])
            });
            let Some(question) = self.question(&future, &now) else { return };
            let key = self.ask(question);
            keep.push(key);
            if let (Some(picks), Some(answer)) = (self.picks.clone(), self.answers.get(&key)) {
                let mut result = answer.result.clone();
                let stack = now[ME];
                tokio::spawn(async move {
                    let decision = match result.wait_for(|r| r.is_some()).await {
                        Ok(r) => r.clone(),
                        Err(_) => return,
                    };
                    if let Some(Ok(decision)) = decision {
                        pick_ahead(&picks, decision, &future, stack);
                    }
                });
            }
        }
        self.answers.retain(|key, answer| {
            let wanted = keep.contains(key);
            if !wanted {
                answer.task.abort();
            }
            wanted
        });
    }

    // ------------------------------------------------------------ cards

    fn cards_due(&self) -> Want {
        let hand = self.hand.as_ref()?;
        let due = !hand.over() && hand.settled && hand.live.has(ME);
        let count = BOARD_CARDS[hand.street];
        (due && (self.hole.is_none() || self.board.len() < count)).then_some((self.number, count))
    }

    fn take_cards(&mut self) -> Res<()> {
        while let Ok((number, table)) = self.cards.seen.try_recv() {
            let table = table?;
            let Some((_, count)) = self.cards_due().filter(|w| w.0 == number) else { continue };
            let Some((hole, board)) = table.complete() else { continue };
            if board.len() != count || self.hole.is_some_and(|h| h != hole) {
                continue;
            }
            (self.hole, self.board) = (Some(hole), board.to_vec());
            self.tell.event(Event::Cards { hole: hole.to_vec(), board: board.to_vec() });
            self.look_ahead();
        }
        let due = self.cards_due();
        self.cards.want.send_if_modified(|want| std::mem::replace(want, due) != due);
        Ok(())
    }

    // ------------------------------------------------------------ playing

    async fn look(&mut self) -> Res<View> {
        Ok(view(&self.phone.read().await?))
    }

    /// Plays from a table that shows "Next hand", or from one that has just been opened.
    pub async fn play(&mut self, hands: u32) -> Res<Vec<Played>> {
        let mut log: Vec<Played> = vec![];
        loop {
            let mut v = self.wait_for_next_hand(log.is_empty()).await?;
            if let Some(last) = log.last_mut() {
                sleep(Duration::from_millis(400)).await; // the chips are still being counted
                v = view(&self.phone.read().await?);
                last.end = v.stack;
                self.tell.event(Event::HandEnd { hand: self.number, start: last.start, end: last.end });
                if let Some(film) = &mut self.film {
                    sleep(Duration::from_millis(1500)).await; // so that the end can be seen
                    let private = self.phone.interrupted();
                    film.stop(!private).await;
                    if private {
                        self.tell.note("Another app was in front for a moment, so the video of this hand was deleted.");
                    }
                }
            }
            let enough = log.len() == hands as usize || self.last_hand.load(Ordering::Relaxed) || v.stack <= 0;
            if enough && !log.is_empty() {
                return Ok(log);
            }
            self.number += 1;
            if let Some(film) = &mut self.film {
                self.phone.interrupted(); // what was in front before does not matter
                film.start(self.number).await;
            }
            let dealt = v.next_hand.is_none();
            if let Some(next) = v.next_hand {
                self.phone.press(next).await?;
            }
            // Bots without chips sit out the next hand, although new chips appear next to their names during it.
            let broke =
                if v.full() { v.stacks.iter().filter(|s| *s.1 == 0).map(|s| *s.0).collect() } else { Seats::default() };
            let mut start = v.stack;
            let v = self.new_deal(broke).await?;
            if dealt {
                start = v.stack + self.hand.as_ref().map_or(0, |h| h.put[ME]); // my blind was paid already
            }
            log.push(Played { start, end: start });
            self.tell.event(Event::HandStart { hand: self.number, stack: start, names: v.names });
            self.play_hand().await?;
            self.cards.want.send_replace(None);
        }
    }

    async fn wait_for_next_hand(&mut self, first: bool) -> Res<View> {
        let start = Instant::now();
        while start.elapsed() < STUCK {
            let v = self.look().await?;
            if v.next_hand.is_some() || (first && v.full() && !v.bets.is_empty()) {
                return Ok(v);
            }
        }
        Err(problem(IDLE))
    }

    /// Waits for the blinds and starts following the hand.
    async fn new_deal(&mut self, mut broke: Seats) -> Res<View> {
        (self.hand, self.hole, self.doubt) = (None, None, None);
        self.board.clear();
        self.readings.clear();
        self.answers.clear();
        self.pot = (0, Instant::now());
        let start = Instant::now();
        let v = loop {
            let v = self.look().await?;
            if !v.bets.is_empty() && v.full() {
                break v;
            }
            if start.elapsed() > STUCK {
                return Err(problem("No cards were dealt, so I stopped."));
            }
        };
        let bets = Reading::from(&v).bets;
        v.bets.keys().for_each(|s| broke.remove(*s));
        let playing = Seats::all().iter().filter(|s| !broke.has(*s)).collect();
        self.hand = Hand::new(self.blinds, &bets, playing).ok();
        if !broke.is_empty() {
            self.last_blinds = None; // who gets the next blinds is not certain then
        } else {
            // A blind's label can be missing for a moment. The blinds move one seat every hand.
            self.hand = self.hand.take().or_else(|| deal(self.blinds, self.last_blinds, &bets));
            self.last_blinds = match &self.hand {
                Some(hand) => Some([hand.order[0], hand.order[1]]),
                None => self.last_blinds.map(|both| both.map(|seat| (seat + 1) % 6)),
            };
        }
        if let Some(hand) = &mut self.hand {
            hand.all_in_from_the_start(&Reading::from(&v));
        }
        let ours = |bet: &i64| *bet == self.blinds.small || *bet == self.blinds.big;
        if self.resumed && self.hand.is_none() && !v.bets.values().any(ours) {
            return Err(problem("This table has other stakes than you chose, so I stopped. The hand waits for you."));
        }
        self.resumed = false;
        self.last = v.clone();
        Ok(v)
    }

    async fn play_hand(&mut self) -> Res<()> {
        let (mut since, mut moved, mut before, mut missed) = (None, Instant::now(), Reading::default(), 0);
        while moved.elapsed() < STUCK {
            self.take_cards()?;
            let started = Instant::now();
            let nodes = self.phone.read().await?;
            let v = view(&nodes);
            if v.next_hand.is_some() {
                return Ok(());
            }
            if !v.full() {
                continue;
            }
            let reading = Reading::from(&v);
            if reading != before {
                (before, moved) = (reading, Instant::now());
            }
            self.last = v.clone();
            self.follow(&reading);
            self.show(&reading, v.stack);
            if !v.mine() {
                since = None;
                continue;
            }
            let since_now = *since.get_or_insert(started);
            let Some((decision, ahead)) = self.decide(&v, since_now.elapsed()).await? else { continue };
            let mut turn = Turn {
                hole: self.hole.map(|h| h.to_vec()).unwrap_or_default(),
                board: self.board.clone(),
                price: v.price(),
                pot: v.pot + v.bets.values().sum::<i64>(),
                by: decision.by,
                wanted: decision.act,
                did: decision.act,
                to: decision.to,
                odds: decision.odds,
                why: decision.why,
                model_ms: decision.ms,
                ahead,
                turn_to_touch_ms: 0,
                jev: vec![],
            };
            let touched = self.carry_out(&mut turn, &v, bet_menu_button(&nodes)).await?;
            if !self.landed(&v).await? {
                missed += 1;
                if missed > 1 {
                    return Err(problem("Offsuit does not react to my touches, so I stopped. It is your turn."));
                }
                since = None;
                continue;
            }
            missed = 0;
            self.apply(&turn, &v)?;
            turn.turn_to_touch_ms = (touched - since_now).as_millis() as u64;
            self.tell.event(Event::Acted(turn));
            (since, moved) = (None, Instant::now());
        }
        Err(problem(IDLE))
    }

    /// Tells what the table looks like, if that has changed.
    fn show(&mut self, bots: &Reading, stack: i64) {
        let hand = self.hand.as_ref();
        let shown = Shown {
            bots: *bots,
            stack,
            turn: if bots.mine { Some(ME) } else { hand.and_then(|h| h.turn()) },
            put: hand.map_or(0, |h| h.put[ME]),
            button: hand.map(|h| h.button),
            folded: hand.is_some_and(|h| !h.live.has(ME)),
        };
        if self.shown != shown {
            self.shown = shown.clone();
            self.tell.event(Event::Table(Box::new(shown)));
        }
    }

    /// Whether Offsuit took my move: my buttons go away, or the chips change.
    async fn landed(&mut self, before: &View) -> Res<bool> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(2500) {
            let nodes = self.phone.read().await?;
            let v = view(&nodes);
            // Not the pot: it can still be counting up from the round before.
            let changed = (v.price(), v.stack) != (before.price(), before.stack);
            if v.next_hand.is_some() || (v.full() && bet_menu(&nodes).is_none() && (!v.mine() || changed)) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn follow(&mut self, reading: &Reading) {
        let now = Instant::now();
        if reading.pot != self.pot.0 {
            self.pot = (reading.pot, now);
        }
        if self.readings.back() != Some(reading) {
            self.readings.push_back(*reading);
            if self.readings.len() > 20 {
                self.readings.pop_front();
            }
        }
        let Some(hand) = &self.hand else { return };
        let counting = reading.bets == [0; 5] && now - self.pot.1 < COUNTING;
        if !hand.live.has(ME) || counting {
            return;
        }
        let mut next = hand.clone(); // on a copy, because it can fail halfway
        match next.see(reading) {
            Ok(()) => {
                let news = next.hist.len() != hand.hist.len();
                (self.hand, self.doubt) = (Some(next), None);
                if news {
                    self.look_ahead();
                }
            }
            Err(why) => {
                if now - *self.doubt.get_or_insert(now) > DOUBT {
                    self.lose_track(&why.0);
                }
            }
        }
    }

    fn lose_track(&mut self, why: &str) {
        let moves = self.hand.take().map(|h| h.hist).unwrap_or_default();
        let readings = self.readings.iter().copied().collect();
        self.tell.event(Event::Lost { why: why.to_string(), moves, readings });
        self.tell.note(format!("I lost track of the betting in this hand ({why}), so I will only check or fold."));
    }

    /// Writes my own move into the notes.
    fn apply(&mut self, turn: &Turn, v: &View) -> Res<()> {
        let Some(hand) = &mut self.hand else { return Ok(()) };
        let to = turn.to.unwrap_or(0);
        let (what, chips) = match turn.did {
            Act::Fold => (Move::Fold, None),
            Act::Check => (Move::Check, None),
            Act::Call => (Move::Call, Some(hand.cur.min(hand.put[ME] + v.stack))),
            Act::Raise | Act::AllIn => (Move::Raise(to), None),
        };
        if (matches!(what, Move::Raise(_)) && to >= v.stack + hand.put[ME])
            || (what == Move::Call && v.price() >= v.stack)
        {
            hand.allin.add(ME);
        }
        if let Err(why) = hand.apply(ME, what, chips) {
            self.lose_track(&why.0);
        }
        Ok(())
    }

    /// Returns the decision, and whether it was ready before my turn. `None` means: read the table again.
    async fn decide(&mut self, v: &View, waited: Duration) -> Res<Option<(Decision, bool)>> {
        let fits = |h: &Hand| h.turn() == Some(ME) && h.settled && self.board.len() == BOARD_CARDS[h.street];
        let put = self.hand.as_ref().map_or(0, |h| h.put[ME]);
        let (mut decision, ready) = match self.hand.clone().filter(|h| self.hole.is_some() && fits(h)) {
            Some(hand) => {
                let rounded = v.call.as_ref().map_or(0, |b| blur(&b.label));
                if v.check.is_none() && (hand.price().min(v.stack) - v.price()).abs() > rounded {
                    if waited > Duration::from_millis(500) {
                        self.lose_track("the price to call is not what it should be");
                    }
                    return Ok(None);
                }
                let mut now = [0; 6];
                v.stacks.iter().for_each(|(s, chips)| now[*s] = *chips);
                now[ME] = v.stack;
                let Some(question) = self.question(&hand, &now) else { return Ok(None) };
                let key = self.ask(question);
                let Some(answer) = self.answers.get(&key) else { return Ok(None) };
                let ready = answer.ready();
                (answer.wait().await?, ready)
            }
            // The cards or the bots' last moves are still coming in.
            None if self.hand.is_some() && waited < Duration::from_secs(3) => return Ok(None),
            None => {
                if self.hand.is_some() {
                    self.lose_track("the table and my notes do not agree");
                }
                (Decision { by: By::Safe, act: Act::Fold, to: None, why: None, odds: vec![], ms: 0 }, false)
            }
        };
        playable(&mut decision, v.stack + put, v.check.is_some(), v.raise.is_some());
        Ok(Some((decision, ready)))
    }

    // ------------------------------------------------------------ touching

    /// Compares Jev's pick with the right one. It is waited for, but never obeyed blindly.
    async fn compare(&mut self, turn: &mut Turn, goal: Goal, listed: Controls, right: usize) {
        let Some(picks) = &self.picks else { return };
        let start = Instant::now();
        let answer = timeout(self.jev_wait, picks.ask(goal, listed)).await;
        let waited_ms = start.elapsed().as_millis() as u64;
        let why = match answer {
            Ok(Ok((pick, ms))) => {
                self.jev_failed = 0;
                return turn.jev.push(Pick { pick, ok: pick == right, ms, waited_ms });
            }
            Err(_) if self.jev_wait < Duration::from_secs(1) => return, // told not to wait for it
            Err(_) => "it is too slow".to_string(),
            Ok(Err(why)) => why.0,
        };
        self.jev_failed += 1;
        match self.jev_failed {
            1 => self.tell.note(format!("No answer from Jev ({why}); going on without it.")),
            3 => {
                self.picks = None;
                self.tell.note(format!("Jev keeps failing ({why}), so I play on without it."));
            }
            _ => {}
        }
    }

    /// Touches the controls, and writes what was done into the turn. Returns when the first touch started.
    async fn carry_out(&mut self, turn: &mut Turn, v: &View, open_menu: Option<crate::ax::Element>) -> Res<Instant> {
        let gone = || problem("A button is gone, so I stopped. It is your turn.");
        let price = v.price();
        let (goal, right) = match turn.wanted {
            Act::Fold => (Goal::Fold, 4),
            Act::Check => (Goal::Check, 1),
            Act::Call => (Goal::Call, 1),
            Act::Raise | Act::AllIn => return self.raise(turn, v, open_menu).await,
        };
        turn.to = None;
        self.compare(turn, goal, controls(price, None, true), right).await;
        let touched = Instant::now();
        if goal == Goal::Fold {
            self.phone.fold().await?;
        } else {
            let button = if goal == Goal::Check { &v.check } else { &v.call };
            let button = button.as_ref().or(v.all_in.as_ref()).ok_or_else(gone)?;
            self.phone.press(button.element).await?;
        }
        Ok(touched)
    }

    async fn raise(&mut self, turn: &mut Turn, v: &View, open_menu: Option<crate::ax::Element>) -> Res<Instant> {
        let gone = || problem("A button is gone, so I stopped. It is your turn.");
        let hand = self.hand.clone().ok_or_else(gone)?;
        let button = v.raise.as_ref().ok_or_else(gone)?;
        let Raise { least, most, to } = Raise::new(&hand, v.stack, turn.to.unwrap_or(0));
        let shown = amount(&button.label); // the button keeps the last amount, so it need not be the least
        let quick = to == shown && blur(&button.label) == 0;
        let goal = Goal::Raise(to);
        let start = Instant::now();
        self.compare(turn, goal, controls(v.price(), Some(shown), hand.cur > 0), if quick { 2 } else { 3 }).await;
        if start.elapsed() > STALE && view(&self.phone.read().await?).raise.as_ref() != Some(button) {
            return Err(problem("The buttons changed while I waited for Jev, so I stopped. It is your turn."));
        }
        let touched = Instant::now();
        turn.to = Some(to);
        if quick {
            self.phone.press(button.element).await?;
            return Ok(touched);
        }
        self.phone.press(open_menu.ok_or_else(gone)?).await?;
        let mut menu = self.menu().await?;
        if menu.shown != to {
            self.compare(turn, goal, sizes(menu.shown, to), 2).await;
        }
        let per_chip = 184.0 / (most - least).max(1) as f64; // how far the knob moves for one chip
        let mut aim = 136.0 + per_chip * (to - least) as f64;
        for _ in 0..5 {
            if menu.shown == to {
                break;
            }
            self.phone.slide(menu.knob_x, aim.clamp(110.0, 330.0), 574.0).await?;
            sleep(Duration::from_millis(80)).await;
            menu = self.menu().await?;
            aim += per_chip * (to - menu.shown) as f64;
        }
        // What the slider shows can be a step away from what was wanted.
        if (menu.shown - to).abs() > hand.blinds.big.max(to * 3 / 100).max(blur(&menu.label)) {
            return Err(Problem(format!(
                "The bet slider shows {} instead of {to}. I did not confirm it; it is your turn.",
                menu.shown
            )));
        }
        let start = Instant::now();
        self.compare(turn, Goal::Raise(menu.shown), sizes(menu.shown, menu.shown), 1).await;
        if start.elapsed() > STALE && self.menu().await? != menu {
            return Err(problem("The bet slider was moved, so I did not confirm the bet. It is your turn."));
        }
        self.phone.press(menu.confirm).await?;
        turn.to = Some(menu.shown);
        Ok(touched)
    }

    async fn menu(&mut self) -> Res<BetMenu> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(4) {
            // Longer than it takes to notice that the labels are gone.
            if let Some(menu) = bet_menu(&self.phone.read().await?) {
                return Ok(menu);
            }
        }
        Err(problem("The bet size menu did not open. I did not bet; it is your turn."))
    }
}

/// Asks Jev about the touches that would follow, as far as they can be told before the buttons are there.
fn pick_ahead(picks: &Picks, mut decision: Decision, hand: &Hand, stack: i64) {
    let price = hand.price().min(stack);
    playable(&mut decision, stack + hand.put[ME], price == 0, stack > price);
    let ask = |goal, listed| picks.prepare(goal, listed);
    match decision.act {
        Act::Fold => ask(Goal::Fold, controls(price, None, true)),
        Act::Check => ask(Goal::Check, controls(price, None, true)),
        Act::Call => ask(Goal::Call, controls(price, None, true)),
        Act::Raise | Act::AllIn => {
            // The button and the menu normally start at the least.
            let raise = Raise::new(hand, stack, decision.to.unwrap_or(0));
            ask(Goal::Raise(raise.to), controls(price, Some(raise.least), hand.cur > 0));
            if raise.to != raise.least {
                ask(Goal::Raise(raise.to), sizes(raise.least, raise.to));
                ask(Goal::Raise(raise.to), sizes(raise.to, raise.to));
            }
        }
    }
}
