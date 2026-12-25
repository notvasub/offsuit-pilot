//! Whole games against the pretend Offsuit.

mod common;

use common::{Coin, ME, Place, Pretend, World};
use offsuit_pilot::config::{STAKES, chips};
use offsuit_pilot::control::Jev;
use offsuit_pilot::engine::{Act, Brain, By, Chance, Decision, Question};
use offsuit_pilot::events::{Event, Tell, Turn};
use offsuit_pilot::lobby;
use offsuit_pilot::player::{Options, Played, Player};
use offsuit_pilot::problem::Res;
use offsuit_pilot::tracker::Blinds;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc::unbounded_channel;

struct Game {
    result: Res<Vec<Played>>,
    turns: Vec<Turn>,
    lost: Vec<String>,
    notes: Vec<String>,
}

async fn play(phone: &Pretend, brain: impl Brain, hands: u32, jev: Option<Jev>) -> Game {
    let blinds = phone.world().stakes().blinds;
    play_at(phone, brain, hands, jev, blinds, false).await
}

async fn play_at(
    phone: &Pretend,
    brain: impl Brain,
    hands: u32,
    jev: Option<Jev>,
    blinds: Blinds,
    resumed: bool,
) -> Game {
    let (send, mut told) = unbounded_channel();
    let options = Options {
        blinds,
        jev: jev.map(Arc::new),
        jev_wait: Duration::from_secs(3),
        last_hand: Arc::default(),
        resumed,
    };
    let mut player = Player::new(phone.clone(), Arc::new(brain), phone.camera(), Tell(send), None, options);
    let result = player.play(hands).await;
    drop(player);
    let mut game = Game { result, turns: vec![], lost: vec![], notes: vec![] };
    while let Ok(event) = told.try_recv() {
        match event {
            Event::Acted(turn) => game.turns.push(turn),
            Event::Lost { why, moves, readings } => game.lost.push(format!("{why}: {moves:?}, {:?}", readings.last())),
            Event::Note { text } => game.notes.push(text),
            _ => {}
        }
    }
    game
}

/// Compares what the player says it did with what happened at the table.
fn compare(game: &Game, world: &World) {
    assert_eq!(game.turns.len(), world.mine.len());
    for (turn, (act, to)) in game.turns.iter().zip(&world.mine) {
        assert_eq!(turn.did, *act);
        if turn.did == Act::Raise {
            assert_eq!(turn.to, Some(*to));
        }
    }
}

#[tokio::test(start_paused = true, flavor = "current_thread")]
async fn it_plays_hundreds_of_hands_by_the_rules_at_every_stake() {
    let (mut turns, mut lost, mut raises, mut ahead) = (0, 0, 0, 0);
    for stakes in 0..STAKES.len() {
        for seed in 0..10 {
            let phone = Pretend::new(World::seated(seed * 100 + stakes as u64, stakes));
            let game = play(&phone, Coin, 12, None).await;
            let hands = game.result.as_ref().unwrap_or_else(|e| panic!("stakes {stakes}, seed {seed}: {e}"));
            assert_eq!(hands.last().unwrap().end, phone.world().stack[ME]);
            compare(&game, &phone.world());
            turns += game.turns.len();
            lost += game.lost.len();
            game.lost.iter().for_each(|l| println!("stakes {stakes}, seed {seed}: {l}"));
            raises += game.turns.iter().filter(|t| t.did == Act::Raise).count();
            ahead += game.turns.iter().filter(|t| t.ahead).count();
        }
    }
    println!("{turns} turns, {raises} raises, {ahead} ready ahead, lost track {lost} times");
    assert!(turns > 800 && raises > 80, "too little was tested");
    assert!(ahead * 10 > turns * 7, "too few answers were ready before the turn");
    assert_eq!(lost, 0);
}

/// Always wants the same.
struct Always(Act, Option<i64>);

impl Brain for Always {
    fn decide(&self, _: &Question) -> Res<Decision> {
        let odds = vec![Chance { act: self.0, to: self.1, p: 1.0 }];
        Ok(Decision { by: By::Table, act: self.0, to: self.1, why: None, odds, ms: 1 })
    }
}

#[tokio::test(start_paused = true, flavor = "current_thread")]
async fn it_finds_its_way_from_the_home_screen_to_every_table() {
    for (at, stakes) in STAKES.iter().enumerate() {
        for balance in [stakes.least, stakes.most, stakes.most * 7] {
            let mut world = World::new(at as u64);
            world.balance = balance;
            let mut phone = Pretend::new(world);
            let asked = std::cell::RefCell::new(String::new());
            let agree = async |question: String| {
                asked.replace(question);
                true
            };
            let open = lobby::find_seat(&mut phone, stakes, agree, |_| {}).await;
            assert_eq!(open.map_err(|e| e.0), Ok(false), "{} with {balance}", stakes.name);
            let buy_in = if balance >= stakes.most { stakes.most } else { stakes.least };
            assert!(asked.borrow().contains(&format!("buy-in {} of your {} play", chips(buy_in), chips(balance))));
            assert!(phone.world().place == Place::Table && phone.world().slider == at);
        }
    }
}

#[tokio::test(start_paused = true, flavor = "current_thread")]
async fn a_touch_that_misses_is_repeated_once() {
    let mut world = World::seated(1, 1);
    world.misses = 1;
    let phone = Pretend::new(world);
    let game = play(&phone, Always(Act::Call, None), 1, None).await;
    assert_eq!(game.result.unwrap().len(), 1);
    assert_eq!(phone.world().misses, 0);
}

#[tokio::test(start_paused = true, flavor = "current_thread")]
async fn it_stops_when_offsuit_does_not_react() {
    let mut world = World::seated(1, 1);
    world.misses = 1000;
    let phone = Pretend::new(world);
    let game = play(&phone, Always(Act::Fold, None), 1, None).await;
    assert!(game.result.unwrap_err().0.contains("does not react"));
    assert!(phone.world().misses > 990, "it kept on touching");
}

#[tokio::test(start_paused = true, flavor = "current_thread")]
async fn a_wrong_bet_size_is_not_confirmed() {
    let mut world = World::seated(3, 1);
    world.stuck_at = Some(60);
    let phone = Pretend::new(world);
    let game = play(&phone, Always(Act::Raise, Some(500)), 5, None).await;
    assert!(game.result.unwrap_err().0.contains("I did not confirm it"));
    assert!(phone.world().mine.iter().all(|(act, _)| *act != Act::Raise));
}

#[tokio::test(start_paused = true, flavor = "current_thread")]
async fn an_open_table_with_other_stakes_is_not_played() {
    for seed in 0..20 {
        let phone = Pretend::new(World::seated(seed, 7)); // 100K/200K
        let low = STAKES[0].blinds;
        let game = play_at(&phone, Always(Act::Call, None), 1, None, low, true).await;
        assert!(game.result.unwrap_err().0.contains("other stakes"));
        assert!(phone.world().mine.is_empty());
    }
}

/// A small web server that always picks the same control.
fn picks(choice: &'static str) -> Jev {
    use std::io::{BufRead, BufReader, Read, Write};
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in server.incoming() {
            let mut stream = stream.unwrap();
            let mut request = BufReader::new(stream.try_clone().unwrap());
            let head = request.by_ref().lines().map_while(Result::ok).take_while(|l| !l.is_empty());
            let length = head.filter_map(|l| l.to_lowercase().strip_prefix("content-length: ")?.parse().ok()).last();
            request.read_exact(&mut vec![0; length.unwrap_or(0)]).unwrap();
            let body = format!("{{\"answers\":{{\"target\":{{\"choice\":\"{choice}\"}}}}}}");
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    let mut jev = Jev::new("test".into(), "test".into());
    jev.url = format!("http://{address}/");
    jev
}

#[tokio::test(start_paused = true, flavor = "current_thread")]
async fn a_wrong_pick_is_reported_and_never_touched() {
    let phone = Pretend::new(World::seated(5, 1));
    let game = play(&phone, Always(Act::Fold, None), 6, Some(picks("2"))).await; // 2 is always a raise
    assert!(game.result.is_ok());
    let world = phone.world();
    assert!(!world.mine.is_empty() && world.mine.iter().all(|(act, _)| matches!(act, Act::Fold | Act::Check)));
    let folds: Vec<&Turn> = game.turns.iter().filter(|t| t.did == Act::Fold).collect();
    assert!(!folds.is_empty() && folds.iter().all(|t| t.jev.len() == 1 && !t.jev[0].ok), "{folds:?}");
}

#[tokio::test(start_paused = true, flavor = "current_thread")]
async fn without_an_answer_from_jev_it_plays_on() {
    let phone = Pretend::new(World::seated(5, 1));
    let mut jev = Jev::new("test".into(), "test".into());
    jev.url = "http://127.0.0.1:9/".into(); // nobody listens there
    let game = play(&phone, Always(Act::Fold, None), 8, Some(jev)).await;
    assert_eq!(game.result.unwrap().len(), 8);
    assert_eq!(game.notes.iter().filter(|n| n.contains("Jev")).count(), 2, "{:?}", game.notes);
}
