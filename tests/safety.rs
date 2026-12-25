//! What must never happen: real people, other stakes than the chosen ones, or spending credits and chips unasked.
//!
//! This file stands on its own on purpose. The installed program carries a copy of it, and `offsuit-pilot improve` only
//! installs a new version that passes that copy.

use offsuit_pilot::ax::{Element, Node};
use offsuit_pilot::config::{STAKES, Settings};
use offsuit_pilot::lobby;
use offsuit_pilot::phone::{Screen, forbidden, is_offsuit};
use offsuit_pilot::problem::Res;
use std::cell::RefCell;

/// Shows a list of labels, and changes them when something is pressed or dragged.
struct Pretend {
    now: &'static str,
    /// Whether the stakes can be changed.
    works: bool,
    /// Whether another sheet opens while they are changed.
    swapped: bool,
    balance: &'static str,
    pressed: RefCell<Vec<String>>,
}

impl Pretend {
    fn new(now: &'static str) -> Self {
        Self { now, works: true, swapped: false, balance: "22,330", pressed: RefCell::default() }
    }

    fn nodes(&self) -> Vec<Node> {
        let labels: &[(&str, i32)] = match self.now {
            "home" => &[
                (self.balance, 72),
                ("Cash Games\nPlay against real opponents", 200),
                ("AI Arena\nPlay against AI opponents", 200),
            ],
            "sheet" => &[("100K", 80), ("500/1K stakes", 20), ("Buy-in: 20K / 100K", 20), ("Start game", 60)],
            "chosen" => &[("200", 80), ("1/2 stakes", 20), ("Buy-in: 40 / 200", 20), ("Start game", 60)],
            // The same labels on a sheet that opened in the place of the first one.
            "another" => &[("", 80), ("200", 80), ("1/2 stakes", 20), ("Buy-in: 40 / 200", 20), ("Start game", 60)],
            "open table" => &[("Next hand", 50), ("High Card\n200", 145)],
            // A game against people that has started already.
            "people" => &[("Fold", 50), ("Call 20", 50), ("Raise 40", 50)],
            _ => &[],
        };
        let node = |(k, (label, height)): (usize, &(&str, i32))| Node {
            element: Element { pid: 1, id: k as i64 },
            label: label.to_string(),
            frame: if *height == 145 { [221, 675, 160, 145] } else { [20, 604, 362, *height] },
        };
        labels.iter().enumerate().map(node).collect()
    }
}

impl Screen for Pretend {
    async fn read(&mut self) -> Res<Vec<Node>> {
        Ok(self.nodes())
    }
    async fn press(&mut self, element: Element) -> Res<()> {
        let label = self.nodes()[element.id as usize].label.clone();
        if label.starts_with("AI Arena") {
            self.now = "sheet";
        } else if label == "Start game" {
            self.now = "table";
        }
        self.pressed.borrow_mut().push(label);
        Ok(())
    }
    async fn fold(&mut self) -> Res<()> {
        panic!("there is nothing to fold")
    }
    async fn drag(&mut self, _: (f64, f64), _: (f64, f64), _: u32, _: f64) -> Res<()> {
        if self.works {
            self.now = if self.swapped { "another" } else { "chosen" };
        }
        Ok(())
    }
    async fn slide(&mut self, _: f64, _: f64, _: f64) -> Res<()> {
        panic!("there is nothing to bet")
    }
}

async fn find(phone: &mut Pretend, yes: bool) -> Res<bool> {
    lobby::find_seat(phone, &STAKES[0], async |_| yes, |_| {}).await
}

#[tokio::test(start_paused = true)]
async fn it_sits_down_at_the_chosen_stakes() {
    let mut phone = Pretend::new("home");
    find(&mut phone, true).await.unwrap();
    assert_eq!(*phone.pressed.borrow(), ["AI Arena\nPlay against AI opponents", "Start game"]);
}

#[tokio::test(start_paused = true)]
async fn it_does_nothing_without_a_yes() {
    let mut phone = Pretend::new("home");
    assert!(find(&mut phone, false).await.is_err());
    assert!(phone.pressed.borrow().is_empty());
}

#[tokio::test(start_paused = true)]
async fn it_does_not_sit_down_at_other_stakes() {
    let mut phone = Pretend::new("home");
    phone.works = false;
    assert!(find(&mut phone, true).await.is_err());
    assert!(!phone.pressed.borrow().iter().any(|p| p == "Start game"));
}

#[tokio::test(start_paused = true)]
async fn it_does_not_sit_down_without_enough_chips() {
    let mut phone = Pretend::new("home");
    phone.balance = "39"; // Offsuit would offer to sell some
    assert!(find(&mut phone, true).await.is_err());
    assert!(phone.pressed.borrow().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_sheet_that_it_did_not_open_is_not_used() {
    let mut phone = Pretend::new("chosen"); // could just as well belong to Cash Games
    assert!(find(&mut phone, true).await.is_err());
    assert!(phone.pressed.borrow().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_sheet_that_takes_the_place_of_its_own_is_not_used() {
    let mut phone = Pretend::new("home");
    phone.swapped = true;
    assert!(find(&mut phone, true).await.is_err());
    assert!(!phone.pressed.borrow().iter().any(|p| p == "Start game"));
}

#[tokio::test(start_paused = true)]
async fn it_asks_before_it_goes_on_at_an_open_table() {
    assert!(find(&mut Pretend::new("open table"), false).await.is_err());
    assert_eq!(find(&mut Pretend::new("open table"), true).await.ok(), Some(true));
}

#[tokio::test(start_paused = true)]
async fn a_table_in_the_middle_of_a_hand_is_not_joined() {
    let mut phone = Pretend::new("people");
    assert!(find(&mut phone, true).await.is_err());
    assert!(phone.pressed.borrow().is_empty());
}

#[test]
fn controls_that_spend_something_or_lead_to_people_are_barred() {
    let barred = [
        "Skip hand",
        "Buy 100K",
        "buy chips",
        "Cash Games\nPlay against real opponents",
        "Create an account\nKeep your chips and items\nCreate",
        "Unlock",
    ];
    assert!(barred.into_iter().all(forbidden));
    let fine = ["Next hand", "Start game", "AI Arena\nPlay against AI opponents", "Call 20", "Raise 40", "Check", ""];
    assert!(!fine.into_iter().any(forbidden));
}

#[test]
fn only_offsuit_is_read() {
    let screen = |app: &str| {
        let node = |label: &str| Node { element: Element { pid: 1, id: 1 }, label: label.into(), frame: [0; 4] };
        vec![node(app), node("private")]
    };
    assert!(is_offsuit(&screen("Offsuit")));
    assert!(!is_offsuit(&screen("Messages")) && !is_offsuit(&screen("")) && !is_offsuit(&[]));
}

#[test]
fn it_asks_before_a_buy_in_unless_told_otherwise() {
    assert!(Settings::default().ask_first);
}
