//! The interface, driven by keys on a pretend terminal.

use offsuit_pilot::config::Settings;
use offsuit_pilot::engine::{Act, By, Chance};
use offsuit_pilot::events::{Event, Turn};
use offsuit_pilot::problem::problem;
use offsuit_pilot::ui::{self, News, Page, Ui};
use opentui::testing::TestApp;
use std::rc::Rc;
use std::sync::{Mutex, OnceLock, mpsc};
use tokio::runtime::Runtime;

fn open(width: u16, height: u16, page: Page) -> (TestApp, Rc<Ui>) {
    static WORK: OnceLock<Runtime> = OnceLock::new();
    let work = WORK.get_or_init(|| {
        let home = std::env::temp_dir().join(format!("offsuit-pilot-ui-{}", std::process::id()));
        // SAFETY: every test comes through here first, and nothing else reads the environment before that.
        unsafe { std::env::set_var("OFFSUIT_PILOT_HOME", home) };
        Runtime::new().unwrap()
    });
    let app = TestApp::with_options(width, height, ui::options());
    let ui = ui::build(&app, Settings::default(), work.handle().clone());
    ui.open(&app, page);
    app.render();
    (app, ui)
}

#[test]
fn settings_are_changed_with_the_arrows_and_saved() {
    let (app, _ui) = open(90, 28, Page::Settings);
    assert!(app.text().contains("stakes        1/2"));
    app.press("right");
    assert!(app.text().contains("stakes        5/10"), "{}", app.text());
    assert_eq!(Settings::load().unwrap().stakes, "5/10");
    app.press("left");
    app.press("left"); // around the end
    assert!(app.text().contains("stakes        100K/200K"));

    app.press("down");
    app.press("enter");
    app.press("backspace");
    app.press("backspace");
    app.type_text("900");
    app.press("enter");
    assert!(app.text().contains("from 1 to 500"), "{}", app.text());
    app.press("escape");
    assert_eq!(Settings::load().unwrap().hands, 10);
    let _ = std::fs::remove_dir_all(Settings::path().parent().unwrap());
}

#[test]
fn a_question_is_answered_with_a_key() {
    let (app, ui) = open(90, 28, Page::Home);
    for (key, answer) in [("y", true), ("n", false), ("escape", false), ("enter", true)] {
        let (send, got) = mpsc::channel();
        ui.hear(&app, &News::Ask("Sit down?".into(), true, Mutex::new(Some(send))));
        assert!(app.text().contains("Sit down?"));
        app.press(key);
        app.render();
        assert_eq!(got.try_recv(), Ok(answer), "{key}");
        assert!(!app.text().contains("Sit down?"));
        assert!(!app.is_quitting());
    }
}

#[test]
fn the_menu_opens_pages_and_escape_goes_back() {
    let (app, ui) = open(90, 28, Page::Home);
    app.press("down");
    app.press("enter");
    app.render();
    assert_eq!(ui.page(), Page::Settings);
    app.press("escape");
    app.render();
    assert_eq!(ui.page(), Page::Home);
    app.press("q");
    assert!(app.is_quitting());
}

fn turn(did: Act, to: Option<i64>) -> Event {
    let odds = vec![Chance { act: did, to, p: 0.7 }, Chance { act: Act::Fold, to: None, p: 0.3 }];
    Event::Acted(Turn {
        hole: vec![*b"Ts", *b"Td"],
        board: vec![],
        price: 10,
        pot: 25,
        by: By::Table,
        wanted: did,
        did,
        to,
        odds,
        why: None,
        model_ms: 4,
        ahead: false,
        turn_to_touch_ms: 31,
        jev: vec![],
    })
}

#[test]
fn a_game_is_shown_at_every_size() {
    for (width, height) in [(80, 24), (120, 40), (200, 60), (40, 12), (12, 5)] {
        let (app, ui) = open(width, height, Page::Game);
        let names = ["Olivia", "Luna", "Evelyn", "Marc", "Mia"].map(String::from).to_vec();
        for event in [
            Event::Status { text: "Getting to the table".into() },
            Event::HandStart { hand: 1, stack: 1000, names },
            Event::Cards { hole: vec![*b"Ts", *b"Td"], board: vec![] },
            turn(Act::Raise, Some(30)),
            Event::HandEnd { hand: 1, start: 1000, end: 1045 },
        ] {
            ui.hear(&app, &News::Game(event));
            app.render();
        }
        let text = app.text();
        if width >= 80 {
            for part in ["Olivia", "10", "1,045", "raise to 30", "70%", "+45", "31 ms to the touch"] {
                assert!(text.contains(part), "{part} is missing at {width} x {height}:\n{text}");
            }
        }
        ui.hear(&app, &News::Over(Err(problem("The cable is loose."))));
        assert!(width < 80 || app.text().contains("The cable is loose."));
    }
}
