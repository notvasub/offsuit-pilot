//! Labels as the phone really gave them, with their places on the screen.

use offsuit_pilot::ax::{Element, Node};
use offsuit_pilot::screen::{View, amount, view};

type Label = (&'static str, [i32; 4]);

const BOTS: [Label; 10] = [
    ("Akash", [31, 210, 33, 11]),
    ("James", [107, 210, 34, 11]),
    ("Leo", [191, 210, 19, 11]),
    ("Emir", [266, 210, 23, 11]),
    ("Ruby", [341, 210, 27, 11]),
    ("612", [35, 223, 24, 18]),
    ("41", [116, 223, 16, 18]),
    ("333", [187, 223, 27, 18]),
    ("183", [266, 223, 24, 18]),
    ("1,279", [336, 223, 37, 18]),
];
const ME: [Label; 2] = [("High Card\n189", [223, 676, 157, 142]), ("", [221, 674, 161, 146])];

fn seen(labels: impl IntoIterator<Item = Label>) -> View {
    let node = |(k, (label, frame)): (usize, Label)| Node {
        element: Element { pid: 1, id: k as i64 },
        label: label.to_string(),
        frame,
    };
    view(&labels.into_iter().enumerate().map(node).collect::<Vec<_>>())
}

fn table(more: &[Label]) -> View {
    seen(BOTS.into_iter().chain(more.iter().copied()).chain(ME))
}

#[test]
fn between_hands() {
    let v = table(&[("Pair", [30, 486, 22, 16]), ("0", [367, 480, 15, 28]), ("Next hand", [20, 604, 362, 50])]);
    assert!(v.next_hand.is_some() && !v.mine() && v.full());
    assert_eq!(v.stacks.into_values().collect::<Vec<_>>(), [612, 41, 333, 183, 1279]);
    assert_eq!((v.stack, v.pot), (189, 0));
}

#[test]
fn my_turn() {
    let v = table(&[
        ("Call 4", [20, 604, 148, 50]),
        ("Raise 10", [176, 604, 148, 50]),
        ("6", [274, 261, 8, 14]),
        ("Fold", [36, 160, 26, 14]),
        ("13", [360, 480, 22, 28]),
    ]);
    assert!(v.mine() && v.price() == 4 && v.next_hand.is_none() && v.pot == 13);
    assert_eq!(v.raise.unwrap().label, "Raise 10");
    assert_eq!(
        (v.bets.into_iter().collect::<Vec<_>>(), v.folded.into_iter().collect::<Vec<_>>()),
        (vec![(3, 6)], vec![0])
    );
}

#[test]
fn amounts() {
    let all = ["Call 1.5K", "4M", "22,330", "Check", "", "9.", "Raise 1,000"].map(amount);
    assert_eq!(all, [1500, 4_000_000, 22_330, 0, 0, 9, 1000]);
}

#[test]
fn seats_go_by_place_and_not_by_the_order_of_the_labels() {
    let v = seen(BOTS.into_iter().chain(ME).rev());
    assert_eq!(v.names, ["Akash", "James", "Leo", "Emir", "Ruby"]);
    assert_eq!((v.stacks[&0], v.stacks[&4]), (612, 1279));
}

#[test]
fn a_call_for_everything_costs_the_whole_stack() {
    let v = table(&[("All In", [20, 604, 362, 50])]);
    assert!(v.mine() && v.price() == 189 && v.stack == 189);
}
