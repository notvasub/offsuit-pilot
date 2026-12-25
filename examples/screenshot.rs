//! Draws every page of the interface as an SVG, without a terminal and without a phone. The game in it is made up.
//!
//! cargo run --example screenshot -- <folder>

use offsuit_pilot::config::Settings;
use offsuit_pilot::engine::{Act, By, Chance};
use offsuit_pilot::events::{Event, Pick, Shown, Turn};
use offsuit_pilot::install::Files;
use offsuit_pilot::tracker::{ME, Reading};
use offsuit_pilot::ui::{self, News, Page};
use opentui::testing::TestApp;
use std::fmt::Write;
use std::sync::Mutex;

const WIDTH: u16 = 100;
const HEIGHT: u16 = 32;
const CELL: (f64, f64) = (8.4, 18.0);

/// One rectangle for each run of cells with the same background, and one text for each run with the same style.
fn svg(app: &TestApp) -> String {
    let frame = app.render();
    let color = |c: opentui::prelude::Color| format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b);
    let (w, h) = (frame.width as f64 * CELL.0, frame.height as f64 * CELL.1);
    let back = color(app.theme().background);
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"-14 -14 {} {}\" font-family=\"Menlo, Consolas, monospace\" \
         font-size=\"14\"><rect x=\"-14\" y=\"-14\" width=\"100%\" height=\"100%\" rx=\"10\" fill=\"{back}\"/>",
        w + 28.0,
        h + 28.0
    );
    let mut texts = String::new();
    for y in 0..frame.height {
        let py = y as f64 * CELL.1;
        let paper = |x: u32| frame.cell(x, y).filter(|c| c.bg.a > 0).map(|c| color(c.bg)).filter(|c| *c != back);
        let mut from = 0;
        for x in 1..=frame.width {
            if x < frame.width && paper(x) == paper(from) {
                continue;
            }
            if let Some(paper) = paper(from) {
                let (px, width) = (from as f64 * CELL.0, (x - from) as f64 * CELL.0);
                let height = CELL.1 + 0.4; // hides the seams between the rows
                let _ = write!(
                    out,
                    "<rect x=\"{px:.1}\" y=\"{py}\" width=\"{width:.1}\" height=\"{height}\" fill=\"{paper}\"/>"
                );
            }
            from = x;
        }
        for x in 0..frame.width {
            let Some(cell) = frame.cell(x, y) else { continue };
            let px = x as f64 * CELL.0;
            let text = cell.symbol.trim();
            if !text.is_empty() {
                let text = text.replace('&', "&amp;").replace('<', "&lt;");
                let bold = if cell.attributes.contains(opentui::prelude::Attributes::BOLD) {
                    " font-weight=\"700\""
                } else {
                    ""
                };
                let _ = write!(
                    texts,
                    "<text x=\"{px:.1}\" y=\"{:.1}\" fill=\"{}\"{bold}>{text}</text>",
                    py + 13.5,
                    color(cell.fg)
                );
            }
        }
    }
    out + &texts + "</svg>\n"
}

fn game() -> Vec<Event> {
    let cards = |all: &str| {
        all.split(' ').filter(|c| !c.is_empty()).map(|c| c.as_bytes().try_into().unwrap()).collect::<Vec<_>>()
    };
    let names: Vec<String> = ["Olivia", "Luna", "Evelyn", "Marc", "Mia"].map(String::from).into();
    let chance = |act, to, p| Chance { act, to, p };
    let pick = Pick { pick: 1, ok: true, ms: 420, waited_ms: 0 };
    let turn = |hole: &str, board: &str, did, to, price, odds, ms| {
        Event::Acted(Turn {
            hole: cards(hole),
            board: cards(board),
            price,
            pot: 120,
            by: if board.is_empty() { By::Table } else { By::Search },
            wanted: did,
            did,
            to,
            odds,
            why: None,
            model_ms: 3,
            ahead: true,
            turn_to_touch_ms: ms,
            jev: vec![pick.clone()],
        })
    };
    let start = |hand, stack| Event::HandStart { hand, stack, names: names.clone() };
    let hand = |hole: &str, board: &str| Event::Cards { hole: cards(hole), board: cards(board) };
    let fold = || vec![chance(Act::Fold, None, 1.0)];
    let shown = Shown {
        bots: Reading {
            bets: [0, 60, 0, 0, 0],
            stacks: [1746, 873, 307, 1153, 1230],
            folded: [0, 2, 3].into_iter().collect(),
            pot: 120,
            mine: true,
        },
        stack: 1045,
        turn: Some(ME),
        put: 0,
        button: Some(3),
        folded: false,
    };
    vec![
        start(1, 1000),
        hand("Jh 3d", ""),
        turn("Jh 3d", "", Act::Fold, None, 10, fold(), 22),
        Event::HandEnd { hand: 1, start: 1000, end: 995 },
        start(2, 995),
        hand("Ac Qc", ""),
        turn("Ac Qc", "", Act::Raise, Some(30), 10, vec![chance(Act::Raise, Some(30), 0.8)], 41),
        Event::HandEnd { hand: 2, start: 995, end: 1075 },
        start(3, 1075),
        hand("Ks Kd", ""),
        turn("Ks Kd", "", Act::Raise, Some(30), 10, vec![chance(Act::Raise, Some(30), 0.95)], 33),
        hand("Ks Kd", "9h 4c 2s"),
        turn(
            "Ks Kd",
            "9h 4c 2s",
            Act::Raise,
            Some(180),
            60,
            vec![
                chance(Act::Raise, Some(180), 0.62),
                chance(Act::Call, Some(60), 0.27),
                chance(Act::AllIn, None, 0.11),
            ],
            36,
        ),
        Event::Table(Box::new(shown)),
    ]
}

fn main() {
    let folder = std::env::args().nth(1).expect("Name a folder for the pictures.");
    std::fs::create_dir_all(&folder).unwrap();
    // A home of its own, where everything looks installed.
    let home = std::env::temp_dir().join(format!("offsuit-pilot-screenshot-{}", std::process::id()));
    // SAFETY: nothing else runs yet.
    unsafe { std::env::set_var("OFFSUIT_PILOT_HOME", &home) };
    let mut settings = Settings { phone_ready: true, ..Settings::default() };
    settings.set("stakes", "5/10").unwrap();
    let files = Files::new(&settings).unwrap();
    std::fs::create_dir_all(&files.tables).unwrap();
    std::fs::write(&files.model, "").unwrap();
    std::fs::write(files.tables.join("river.u16"), "").unwrap();

    let work = tokio::runtime::Runtime::new().unwrap();
    for name in ["home", "game", "settings", "improve", "setup", "question"] {
        let app = TestApp::with_options(WIDTH, HEIGHT, ui::options());
        let page = ui::build(&app, settings.clone(), work.handle().clone());
        page.open(
            &app,
            match name {
                "game" => Page::Game,
                "settings" => Page::Settings,
                "improve" => Page::Improve,
                "setup" => Page::Job,
                _ => Page::Home,
            },
        );
        app.render();
        match name {
            "game" => game().into_iter().for_each(|event| page.hear(&app, &News::Game(event))),
            "improve" => app.type_text("Show how often I win when I see a flop"),
            "setup" => {
                page.hear(&app, &News::Say("Sharingan is installed".into()));
                page.hear(&app, &News::Say("iPhone connected, iOS 27.0".into()));
                page.hear(&app, &News::Progress("Downloading Image.dmg".into(), 12_000_000, 20_000_000));
            }
            "question" => {
                let text = "Sit down at Offsuit's bot table? Stakes 5/10, buy-in 1,000 of your 22,271 play chips.";
                page.hear(&app, &News::Ask(text.into(), true, Mutex::new(Some(std::sync::mpsc::channel().0))));
            }
            _ => {}
        }
        std::fs::write(format!("{folder}/{name}.svg"), svg(&app)).unwrap();
        println!("== {name}\n{}", app.text());
    }
    std::fs::remove_dir_all(home).unwrap();
}
