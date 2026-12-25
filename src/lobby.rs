//! Getting to a seat at Offsuit's bot table, at the stakes in the settings and with play chips.

use crate::ax::Node;
use crate::config::{Stakes, chips};
use crate::phone::Screen;
use crate::problem::{Problem, Res, problem};
use crate::screen::{amount, is_amount, view};
use std::time::Duration;
use tokio::time::{Instant, sleep};

const SLIDER_Y: f64 = 712.0;

fn find<'a>(nodes: &'a [Node], label: &str) -> Option<&'a Node> {
    nodes.iter().find(|n| n.label == label)
}

/// All my chips: the only number in the middle of the home screen. Small counters can be at its edges.
fn balance(nodes: &[Node]) -> Option<i64> {
    let central = |n: &&Node| (n.frame[0] + n.frame[2] / 2 - 201).abs() < 20;
    let mut numbers = nodes.iter().filter(central).filter(|n| is_amount(&n.label)).map(|n| amount(&n.label));
    let first = numbers.next()?;
    numbers.all(|n| n == first).then_some(first)
}

/// Whether the sheet shows these stakes, and a buy-in that belongs to them.
fn shows(nodes: &[Node], stakes: &Stakes, buy_in: i64) -> bool {
    let big = nodes.iter().find(|n| n.frame[3] > 50 && is_amount(&n.label));
    find(nodes, &format!("{} stakes", stakes.name)).is_some()
        && find(nodes, stakes.buy_in).is_some()
        && big.is_some_and(|n| amount(&n.label) == buy_in)
}

/// From wherever Offsuit is to a bot table. `agree` is asked before any play chips are used for a buy-in. Returns
/// whether a table was open already.
///
/// An open table is only accepted at "Next hand", a button that only the bot table has. So the player can never end up
/// acting at a table with real people.
pub async fn find_seat<S: Screen>(
    phone: &mut S,
    stakes: &Stakes,
    agree: impl AsyncFn(String) -> bool,
    say: impl Fn(&str),
) -> Res<bool> {
    let mut start = Instant::now();
    let (mut told, mut buy_in, mut opened) = (false, None, None::<Instant>);
    while start.elapsed() < Duration::from_secs(120) {
        let nodes = phone.read().await?;
        let v = view(&nodes);
        if v.next_hand.is_some() {
            if v.stack <= 0 {
                return Err(problem("You have no chips left at this table. Leave it in Offsuit, then run this again."));
            }
            // The table does not say what its stakes are. The player checks the blinds as soon as it sees them.
            let question = format!("A bot table is open already. Is it the {} table? Then I go on there.", stakes.name);
            if !agree(question).await {
                return Err(problem("Nothing was started. Leave the table in Offsuit, then run this again."));
            }
            return Ok(true);
        }
        if let Some(sheet) = find(&nodes, "Start game").map(|n| n.element) {
            // It could be the sheet for games with real people.
            let (Some(buy_in), true) = (buy_in, opened.is_some_and(|o| o.elapsed() < Duration::from_secs(4))) else {
                return Err(problem(
                    "Close the open game sheet in Offsuit first. I only use one that I opened through AI Arena.",
                ));
            };
            set_stakes(phone, stakes, buy_in).await?;
            let nodes = phone.read().await?; // looked at again: this is what gets pressed
            let begin = find(&nodes, "Start game").filter(|n| n.element == sheet && shows(&nodes, stakes, buy_in));
            let begin = begin.ok_or_else(|| problem("The game sheet changed, so I did not sit down."))?;
            phone.press(begin.element).await?;
            return Ok(false);
        }
        if let Some(arena) = nodes.iter().find(|n| n.label.starts_with("AI Arena")) {
            // Asked before the sheet opens, so that nobody has time to switch to another sheet in between.
            if buy_in.is_none() {
                let have = balance(&nodes).ok_or_else(|| problem("I could not read how many chips you have."))?;
                if have < stakes.least {
                    return Err(Problem(format!(
                        "You have {} chips. The {} table needs at least {}. Choose lower stakes.",
                        chips(have),
                        stakes.name,
                        chips(stakes.least)
                    )));
                }
                // Offsuit takes the highest buy-in, or the lowest one if there are too few chips for that.
                let amount = if have >= stakes.most { stakes.most } else { stakes.least };
                buy_in = Some(amount);
                let question = format!(
                    "Sit down at Offsuit's bot table? Stakes {}, buy-in {} of your {} play chips.",
                    stakes.name,
                    chips(amount),
                    chips(have)
                );
                if !agree(question).await {
                    return Err(problem("Nothing was started."));
                }
                start = Instant::now();
                continue; // look at the screen again: the answer may have taken a while
            }
            phone.press(arena.element).await?;
            opened = Some(Instant::now());
            sleep(Duration::from_millis(1200)).await;
            continue;
        }
        if !told {
            say("Waiting for Offsuit's home screen, or for a bot table that shows Next hand");
            told = true;
        }
        sleep(Duration::from_millis(500)).await;
    }
    Err(problem("I could not find the way to the bot table. Open Offsuit's home screen and run this again."))
}

/// Drags the stakes slider to its place. Offsuit sets it higher again after every restart.
async fn set_stakes<S: Screen>(phone: &mut S, stakes: &Stakes, buy_in: i64) -> Res<()> {
    for start in [201.0, 60.0, 130.0, 300.0, 360.0] {
        if shows(&phone.read().await?, stakes, buy_in) {
            return Ok(());
        }
        phone.drag((start, SLIDER_Y), (stakes.x, SLIDER_Y), 14, 0.35).await?;
        sleep(Duration::from_millis(900)).await;
    }
    if shows(&phone.read().await?, stakes, buy_in) {
        return Ok(());
    }
    Err(Problem(format!("I could not set the stakes to {}. Nothing was started.", stakes.name)))
}
