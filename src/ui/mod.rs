//! The interface in the terminal, built with OpenTUI.
//!
//! OpenTUI has one thread for the screen. Everything slow runs next to it and sends its news here.

mod look;
pub mod table;

use crate::config::{SETTINGS, Settings, chips};
use crate::events::{Event, Log, Tell};
use crate::front::{Front, size};
use crate::install::Files;
use crate::player::Played;
use crate::problem::{Problem, Res};
use crate::session::{self, Stop};
use crate::{setup, words};
use look::*;
use opentui::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::Duration;
use table::{Felt, Game, History, Size, Thinking, paint_card};
use tokio::runtime::Handle;

/// What to do after the interface has closed.
#[derive(Clone, Debug, PartialEq)]
pub enum Leave {
    Quit,
    Improve(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Page {
    Home,
    Game,
    Settings,
    Job,
    Improve,
}

/// What the work in the background tells.
pub enum News {
    Game(Event),
    Over(Res<Vec<Played>>),
    Say(String),
    Progress(String, u64, u64),
    Ask(String, bool, Mutex<Option<mpsc::Sender<bool>>>),
    Done(Res<()>),
}

/// Passes the questions and news of a job on to the interface.
struct ToScreen(AppProxy);

impl Front for ToScreen {
    fn say(&self, text: &str) {
        let _ = self.0.send(News::Say(text.to_string()));
    }
    fn progress(&self, title: &str, done: u64, total: u64) {
        let _ = self.0.send(News::Progress(title.to_string(), done, total));
    }
    fn ask(&self, question: &str, normal: bool) -> bool {
        let (send, answer) = mpsc::channel();
        let _ = self.0.send(News::Ask(question.to_string(), normal, Mutex::new(Some(send))));
        answer.recv().unwrap_or(false) // the interface has closed
    }
}

struct Live {
    felt: Custom<Felt>,
    thinking: Custom<Thinking>,
    history: Custom<History>,
    note: Text,
}

struct JobView {
    lines: Text,
    done: RefCell<Vec<Span<'static>>>,
    bar: Custom<Bar>,
}

pub struct Ui {
    body: View,
    status: Text,
    keys: Text,
    page: Cell<Page>,
    settings: RefCell<Settings>,
    work: Handle,
    stop: RefCell<Option<Stop>>,
    /// Whether something runs in the background.
    busy: Cell<bool>,
    live: RefCell<Option<Live>>,
    job: RefCell<Option<JobView>>,
    question: RefCell<Option<(View, mpsc::Sender<bool>)>>,
    leave: RefCell<Leave>,
}

/// A bar for one download, with its numbers.
#[derive(Default)]
struct Bar(Option<(String, u64, u64)>);

impl Component for Bar {
    fn paint(&self, p: &mut Painter<'_>) {
        let Some((title, done, total)) = &self.0 else { return };
        let share = if *total == 0 { 0.0 } else { *done as f64 / *total as f64 };
        let text = format!("{title}   {} of {}   {:.0}%", size(*done), size(*total), share * 100.0);
        p.text(0, 0, &text, Style::new().fg(TEXT));
        let width = p.width();
        p.fill(0, 1, width, 1, TRACK);
        p.fill(0, 1, (share * f64::from(width)) as u32, 1, AMBER);
    }
}

struct Hero;

impl Component for Hero {
    fn paint(&self, p: &mut Painter<'_>) {
        paint_card(p, 0, 0, Some(*b"As"), Size::Big);
        paint_card(p, 8, 0, Some(*b"Kh"), Size::Big);
        p.text(18, 1, "A poker AI that plays on your iPhone,", Style::new().fg(CHALK).bold());
        p.text(18, 2, "against Offsuit's bots, with play chips.", Style::new().fg(MUTED));
    }
}

fn panel(app: &App, title: &str) -> View {
    let title = if title.is_empty() { String::new() } else { format!(" {title} ") };
    View::new(app).border(BorderStyle::Rounded).border_color(LINE).title(title).title_color(MUTED).padding_x(1)
}

fn menu(app: &App) -> Select {
    Select::new(app)
        .colors(TEXT, NIGHT)
        .focused_colors(TEXT, NIGHT)
        .selected_colors(CHALK, Color::hex(0x24332b))
        .description_colors(MUTED, MUTED)
}

/// Builds the frame around the pages. The caller then opens one of them.
pub fn build(app: &App, settings: Settings, work: Handle) -> Rc<Ui> {
    let status = Text::new(app, "").fg(MUTED);
    let keys = Text::new(app, "").fg(MUTED);
    let body = View::new(app).grow(1.0);
    let name = Text::new(app, vec!["♠ ".fg(AMBER), "Offsuit Pilot".fg(TEXT).bold()]);
    let top = View::new(app).row().justify(Justify::SpaceBetween).height(1).padding_x(1).child(&name).child(&status);
    let bottom = View::new(app).height(1).padding_x(1).child(&keys);
    app.root().add(&top).add(&body).add(&bottom);
    let ui = Rc::new(Ui {
        body,
        status,
        keys,
        page: Cell::new(Page::Home),
        settings: RefCell::new(settings),
        work,
        stop: RefCell::default(),
        busy: Cell::new(false),
        live: RefCell::default(),
        job: RefCell::default(),
        question: RefCell::default(),
        leave: RefCell::new(Leave::Quit),
    });
    app.on_message({
        let ui = ui.clone();
        move |cx, news: &News| ui.hear(cx.app(), news)
    });
    app.on_key_capture({
        let ui = ui.clone();
        move |cx, key| {
            if ui.question.borrow().is_some() {
                let answer = match () {
                    () if key.matches("y") => true,
                    () if key.matches("n") || key.matches("escape") => false,
                    () => return,
                };
                cx.stop_propagation();
                ui.answer(answer);
            } else if key.matches("ctrl+c") && ui.page.get() == Page::Game && ui.busy.get() {
                cx.stop_propagation();
                cx.prevent_default();
                ui.stop_now();
            }
        }
    });
    app.on_key({
        let ui = ui.clone();
        move |cx, key| ui.key(cx, key)
    });
    ui
}

impl Ui {
    pub fn page(&self) -> Page {
        self.page.get()
    }

    fn hints(&self, hints: &[(&str, &str)]) {
        let spans = hints.iter().flat_map(|(key, what)| [key.to_string().fg(AMBER), format!(" {what}   ").fg(MUTED)]);
        self.keys.set_text(spans.collect::<Vec<_>>());
    }

    fn stop_now(&self) {
        if let Some(stop) = &*self.stop.borrow() {
            stop.now.send_replace(true);
        }
    }

    fn key(self: &Rc<Self>, cx: &mut Cx<'_>, key: &KeyEvent) {
        let app = cx.app();
        let back = key.matches("escape") || key.matches("q");
        match self.page.get() {
            Page::Home if back => app.quit(),
            Page::Game if self.busy.get() => {
                if key.matches("l") {
                    if let Some(stop) = &*self.stop.borrow() {
                        stop.after_hand.store(true, Ordering::Relaxed);
                    }
                    self.game_hints(true);
                } else if back {
                    self.stop_now();
                }
            }
            Page::Job if self.busy.get() => {
                if back {
                    app.quit(); // downloads go on where they were
                }
            }
            Page::Game | Page::Job if back || key.matches("enter") => self.open(app, Page::Home),
            Page::Settings | Page::Improve if back => self.open(app, Page::Home),
            _ => {}
        }
    }

    pub fn open(self: &Rc<Self>, app: &App, page: Page) {
        let ui = self.clone();
        // After the current event, because it may come from a widget that goes away.
        app.defer(move |cx| ui.show(cx.app(), page));
    }

    fn show(self: &Rc<Self>, app: &App, page: Page) {
        self.body.clear();
        self.page.set(page);
        self.status.set_text("");
        match page {
            Page::Home => self.home(app),
            Page::Settings => self.settings_page(app, 0),
            Page::Improve => self.improve_page(app),
            Page::Game => self.game_page(app),
            Page::Job => self.job_page(app),
        }
    }

    // ------------------------------------------------------------ home

    fn home(self: &Rc<Self>, app: &App) {
        let settings = self.settings.borrow().clone();
        let ready = setup::ready(&settings);
        let play = ("Play", format!("{} hands at the {} table", settings.hands, settings.stakes));
        let set_up = ("Set up", "Get the poker model and your iPhone ready".to_string());
        let mut entries = if ready { vec![play, set_up] } else { vec![set_up, play] };
        entries.insert(1, ("Settings", "Stakes, hands, Jev, thinking time and more".into()));
        entries.push(("Check", "Test the model, Jev and the phone".into()));
        entries.push(("Improve", "Have Claude Code change this program for you".into()));
        entries.push(("Quit", String::new()));
        let names: Vec<&'static str> = entries.iter().map(|e| e.0).collect();
        let list = menu(app).options(entries.into_iter().map(|(n, d)| SelectOption::new(n, d))).grow(1.0);
        list.on_select({
            let ui = self.clone();
            move |cx, index, _| match names[index] {
                "Play" => ui.start_game(cx.app()),
                "Settings" => ui.open(cx.app(), Page::Settings),
                "Set up" => ui.start_job(cx.app(), true),
                "Check" => ui.start_job(cx.app(), false),
                "Improve" => ui.open(cx.app(), Page::Improve),
                _ => cx.quit(),
            }
        });
        let hero = Custom::new(app, Hero).height(5);
        let row = View::new(app).row().gap(2).grow(1.0).max_height(14);
        row.add(&panel(app, "").grow(3.0).child(&list));
        row.add(&panel(app, "This game").grow(2.0).padding_y(1).child(&Text::new(app, summary(&settings))));
        self.body.add(&View::new(app).grow(1.0).padding_x(2).padding_y(1).gap(1).child(&hero).child(&row));
        self.hints(&[("↑↓", "choose"), ("Enter", "open"), ("q", "quit")]);
        list.focus();
    }

    // ------------------------------------------------------------ settings

    fn settings_page(self: &Rc<Self>, app: &App, at: usize) {
        let rows = |s: &Settings| {
            SETTINGS.map(|one| {
                let value = s.get(one.name).filter(|v| !v.is_empty()).unwrap_or("not set".into());
                SelectOption::new(format!("{:<14}{value}", one.name), "")
            })
        };
        let list = menu(app).options(rows(&self.settings.borrow())).show_description(false).show_scroll_indicator(true);
        list.grow(1.0).select(at);
        let help = Text::new(app, SETTINGS[at].help).fg(MUTED).height(2);
        list.on_change({
            let help = help.clone();
            move |_, index, _| {
                help.set_text(SETTINGS[index].help);
            }
        });
        let field = Input::new(app).height(1).visible(false);
        let message = Text::new(app, "").fg(BAD).height(1);
        let editing = Rc::new(Cell::new(false));

        let change = {
            let (ui, list, message) = (self.clone(), list.clone(), message.clone());
            Rc::new(move |value: &str| {
                let mut fresh = ui.settings.borrow().clone();
                let index = list.selected();
                let done = fresh.set(SETTINGS[index].name, value).and_then(|()| fresh.save());
                match done {
                    Ok(()) => {
                        *ui.settings.borrow_mut() = fresh;
                        message.set_text("Saved").fg(GOOD);
                        list.options(rows(&ui.settings.borrow())).select(index);
                        true
                    }
                    Err(why) => {
                        message.set_text(why.0).fg(BAD);
                        false
                    }
                }
            })
        };
        let hints = {
            let ui = self.clone();
            move |typing: bool| {
                if typing {
                    ui.hints(&[("Enter", "save"), ("Esc", "cancel"), ("empty", "back to the normal value")]);
                } else {
                    ui.hints(&[("↑↓", "choose"), ("←→", "change"), ("Enter", "type a value"), ("Esc", "back")]);
                }
            }
        };
        list.on_select({
            let (ui, field, editing, hints) = (self.clone(), field.clone(), editing.clone(), hints.clone());
            move |_, index, _| {
                field.set_value(ui.settings.borrow().get(SETTINGS[index].name).unwrap_or_default());
                field.visible(true).focus();
                editing.set(true);
                hints(true);
            }
        });
        list.on_key({
            let (ui, change, list) = (self.clone(), change.clone(), list.clone());
            move |cx, key| {
                let step = if key.matches("right") {
                    1
                } else if key.matches("left") {
                    -1
                } else {
                    return;
                };
                cx.stop_propagation();
                let one = &SETTINGS[list.selected()];
                if one.choices.is_empty() {
                    return;
                }
                let now = ui.settings.borrow().get(one.name).unwrap_or_default();
                let count = one.choices.len() as isize;
                let next = match one.choices.iter().position(|c| *c == now) {
                    Some(at) => (at as isize + step).rem_euclid(count),
                    None => 0,
                };
                change(one.choices[next as usize]);
            }
        });
        let close = {
            let (field, list, hints) = (field.clone(), list.clone(), hints.clone());
            Rc::new(move || {
                field.visible(false);
                editing.set(false);
                hints(false);
                list.focus();
            })
        };
        field.on_submit({
            let close = close.clone();
            move |_, value| {
                if change(value) {
                    close();
                }
            }
        });
        field.on_key(move |cx, key| {
            if key.matches("escape") {
                cx.stop_propagation();
                close();
            }
        });
        let page = panel(app, "Settings").grow(1.0).child(&list).child(&help).child(&field).child(&message);
        self.body.add(&View::new(app).grow(1.0).padding_x(1).child(&page));
        hints(false);
        list.focus();
    }

    // ------------------------------------------------------------ improve

    fn improve_page(self: &Rc<Self>, app: &App) {
        let text = "Say what you want fixed or added. Claude Code then opens in this terminal, with a copy of the \
                    program's source on a branch of its own and instructions on how it works.\n\nWhen you leave \
                    Claude, the new version is built and has to pass every test. Only then does it replace the one \
                    you have now, which is kept: offsuit-pilot rollback brings it back.";
        let field = Input::new(app).height(1);
        field.on_submit({
            let ui = self.clone();
            move |cx, value| {
                if !value.trim().is_empty() {
                    *ui.leave.borrow_mut() = Leave::Improve(value.trim().to_string());
                    cx.quit();
                }
            }
        });
        let page = panel(app, "Improve Offsuit Pilot").padding_y(1).gap(1).child(&Text::new(app, text).fg(TEXT));
        let page = page.child(&panel(app, "What should change?").highlight_focus().child(&field));
        self.body.add(&View::new(app).grow(1.0).padding_x(1).child(&page));
        self.hints(&[("Enter", "open Claude Code"), ("Esc", "back")]);
        field.focus();
    }

    // ------------------------------------------------------------ setup and check

    fn job_page(self: &Rc<Self>, app: &App) {
        let lines = Text::new(app, "");
        let bar = Custom::new(app, Bar::default()).height(2);
        let page = panel(app, "Progress").grow(1.0).padding_y(1).gap(1).child(&lines).child(&bar);
        self.body.add(&View::new(app).grow(1.0).padding_x(1).child(&page));
        *self.job.borrow_mut() = Some(JobView { lines, done: RefCell::default(), bar });
        self.hints(&[("Esc", "quit")]);
    }

    fn start_job(self: &Rc<Self>, app: &App, set_up: bool) {
        self.open(app, Page::Job);
        self.busy.set(true);
        let (settings, proxy, work) = (self.settings.borrow().clone(), app.proxy(), self.work.clone());
        std::thread::spawn(move || {
            let front = ToScreen(proxy.clone());
            let done = work.block_on(async {
                if set_up { setup::run(settings, false, &front).await } else { setup::check(settings, &front).await }
            });
            let _ = proxy.send(News::Done(done));
        });
    }

    fn job_line(&self, mark: Span<'static>, text: &str) {
        if let Some(job) = &*self.job.borrow() {
            job.bar.update(|bar| bar.0 = None);
            let mut done = job.done.borrow_mut();
            done.extend([mark, format!("{text}\n").fg(TEXT)]);
            job.lines.set_text(done.clone());
        }
    }

    // ------------------------------------------------------------ the game

    fn game_page(self: &Rc<Self>, app: &App) {
        let settings = self.settings.borrow();
        let game = Game { stakes: settings.stakes.clone(), hands: settings.hands, ..Game::default() };
        let live = Live {
            felt: Custom::new(app, Felt(game)).grow(3.0).min_height(10),
            thinking: Custom::new(app, Thinking(None)).grow(1.0),
            history: Custom::new(app, History(vec![])).grow(1.0),
            note: Text::new(app, "").fg(AMBER).truncate(true).height(1),
        };
        let row = View::new(app).row().height(9);
        row.add(&panel(app, "Last decision").grow(1.0).child(&live.thinking));
        row.add(&panel(app, "Hands").grow(1.0).child(&live.history));
        self.body.add(&live.felt).add(&View::new(app).height(1).padding_x(1).child(&live.note)).add(&row);
        *self.live.borrow_mut() = Some(live);
        self.game_hints(false);
    }

    fn game_hints(&self, last: bool) {
        if last {
            self.hints(&[("Esc", "stop now"), ("", "stopping after this hand")]);
        } else {
            self.hints(&[("l", "stop after this hand"), ("Esc", "stop now")]);
        }
    }

    pub fn start_game(self: &Rc<Self>, app: &App) {
        self.open(app, Page::Game);
        self.busy.set(true);
        let stop = Stop::default();
        *self.stop.borrow_mut() = Some(stop.clone());
        let (settings, proxy, work) = (self.settings.borrow().clone(), app.proxy(), self.work.clone());
        std::thread::spawn(move || {
            let (send, mut events) = tokio::sync::mpsc::unbounded_channel();
            let front = ToScreen(proxy.clone());
            let news = proxy.clone();
            let listener = work.spawn(async move {
                let mut log = Log::new(&session::log_folder()).ok();
                while let Some(event) = events.recv().await {
                    if let Some(log) = &mut log {
                        log.write(&event);
                    }
                    let _ = news.send(News::Game(event));
                }
            });
            let over = work.block_on(async {
                let over = session::play(settings, Tell(send), &front, stop).await;
                let _ = listener.await;
                over
            });
            let _ = proxy.send(News::Over(over));
        });
    }

    /// Draws the game after something has happened.
    fn update_game(&self, change: impl FnOnce(&mut Game)) {
        let live = self.live.borrow();
        let Some(live) = &*live else { return };
        let game = live.felt.update(|felt| {
            change(&mut felt.0);
            felt.0.clone()
        });
        if live.thinking.with(|t| t.0 != game.turn) {
            live.thinking.update(|t| t.0.clone_from(&game.turn));
        }
        live.history.update(|h| h.0.clone_from(&game.rows));
        live.note.set_text(game.notes.last().cloned().unwrap_or_default());
        let mut parts = vec![format!("{}   ", game.stakes).fg(TEXT)];
        if let Some(row) = game.rows.last() {
            parts.push(format!("hand {} of {}   ", row.hand, game.hands).fg(MUTED));
            let change = game.change();
            let color = if change > 0 {
                GOOD
            } else if change < 0 {
                BAD
            } else {
                MUTED
            };
            parts.push(format!("{} chips   ", words::change(change)).fg(color));
        }
        if let Some(ms) = game.speed() {
            parts.push(format!("{ms} ms to the touch").fg(MUTED));
        }
        if game.filming {
            parts.push("   ● filming".fg(BAD));
        }
        self.status.set_text(parts);
    }

    // ------------------------------------------------------------ news

    pub fn hear(self: &Rc<Self>, app: &App, news: &News) {
        match news {
            News::Game(event) => self.update_game(|game| game.apply(event)),
            News::Over(over) => {
                self.busy.set(false);
                let text = match over {
                    Ok(hands) => {
                        let change = hands.last().map_or(0, |h| h.end) - hands.first().map_or(0, |h| h.start);
                        let count = words::plural(hands.len(), "hand");
                        format!("{count} played, {} chips. Your seat is still there.", words::change(change))
                    }
                    Err(why) => why.0.clone(),
                };
                self.update_game(|game| {
                    game.status.clone_from(&text);
                    game.notes.push(text);
                });
                if let Some(live) = &*self.live.borrow() {
                    live.note.fg(if over.is_ok() { GOOD } else { BAD });
                }
                self.hints(&[("Enter", "back")]);
            }
            News::Say(text) => self.job_line("✓ ".fg(GOOD), text),
            News::Progress(title, done, total) => {
                if let Some(job) = &*self.job.borrow() {
                    let bar = (done < total).then(|| (title.clone(), *done, *total));
                    job.bar.update(|b| b.0 = bar);
                }
            }
            News::Done(done) => {
                self.busy.set(false);
                match done {
                    Ok(()) => self.job_line("♠ ".fg(AMBER), "Everything is ready."),
                    Err(why) => self.job_line("✗ ".fg(BAD), &why.0),
                }
                if let Ok(fresh) = Settings::load() {
                    *self.settings.borrow_mut() = fresh; // the setup writes down that the phone is ready
                }
                self.hints(&[("Enter", "back")]);
            }
            News::Ask(question, normal, send) => {
                let send = send.lock().ok().and_then(|mut s| s.take());
                if let Some(send) = send {
                    self.ask(app, question, *normal, send);
                }
            }
        }
    }

    fn ask(self: &Rc<Self>, app: &App, question: &str, normal: bool, send: mpsc::Sender<bool>) {
        let list = menu(app).options(["Yes", "No"]).show_description(false).height(2).select(usize::from(!normal));
        list.on_select({
            let ui = self.clone();
            move |cx, index, _| {
                let ui = ui.clone();
                cx.app().defer(move |_| ui.answer(index == 0));
            }
        });
        let text = Text::new(app, question).fg(TEXT);
        let card = panel(app, "").border_color(AMBER).bg(NIGHT).padding_y(1).gap(1).width(Length::percent(80.0));
        let cover = View::new(app).absolute().width(Length::percent(100.0)).height(Length::percent(100.0));
        cover.justify(Justify::Center).align_items(Align::Center).add(&card.child(&text).child(&list));
        app.root().add(&cover);
        *self.question.borrow_mut() = Some((cover, send));
        list.focus();
    }

    fn answer(&self, yes: bool) {
        if let Some((cover, send)) = self.question.borrow_mut().take() {
            cover.detach();
            let _ = send.send(yes);
        }
    }
}

fn summary(settings: &Settings) -> Vec<Span<'static>> {
    let mut out = vec![];
    let mut line = |name: &str, value: String, good: bool| {
        out.push(format!("{name:<9}").fg(MUTED));
        out.push(format!("{value}\n").fg(if good { TEXT } else { AMBER }));
    };
    if let Ok(stakes) = settings.at() {
        line("Stakes", stakes.name.into(), true);
        line("Buy-in", format!("{} to {} play chips", chips(stakes.least), chips(stakes.most)), true);
    }
    line("Hands", settings.hands.to_string(), true);
    let installed = Files::new(settings).is_ok_and(|f| f.missing().is_empty());
    let own = std::path::Path::new(&settings.model).file_name().map(|n| n.to_string_lossy().into_owned());
    let model = own.unwrap_or_default();
    line("Model", if installed { model } else { format!("{model}, not installed yet") }, installed);
    line("Jev", if settings.jev { "picks every touch as well" } else { "off" }.into(), true);
    line("iPhone", if settings.phone_ready { "set up" } else { "not set up yet" }.into(), settings.phone_ready);
    if let Some(folder) = &settings.record {
        line("Videos", folder.clone(), true);
    }
    out
}

fn failed(why: opentui::Error) -> Problem {
    Problem(format!("The interface had a problem: {why}. The option --plain works without it."))
}

pub fn options() -> AppOptions {
    AppOptions::default().with_theme(theme()).with_title("Offsuit Pilot")
}

/// Opens the interface, and with `play` starts a game at once. `work` runs everything slow.
pub fn run(settings: Settings, play: bool, work: Handle) -> Res<Leave> {
    let app = App::new(options()).map_err(failed)?;
    let ui = build(&app, settings, work);
    if play {
        ui.start_game(&app)
    } else {
        ui.open(&app, Page::Home)
    }
    let result = app.run();
    ui.stop_now();
    std::thread::sleep(Duration::from_millis(if ui.busy.get() { 300 } else { 0 })); // lets a video end
    result.map_err(failed)?;
    let leave = ui.leave.borrow().clone();
    Ok(leave)
}
