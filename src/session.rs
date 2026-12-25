//! One game from start to end: opens the model and the phone, finds the seat, plays, and cleans up.

use crate::config::{Settings, home};
use crate::control::{self, Goal, Jev};
use crate::engine::{Brain, Engine, Question};
use crate::events::Tell;
use crate::front::Front;
use crate::install::Files;
use crate::phone::{NO_LABELS, Phone, Screen};
use crate::player::{CardFeed, Options, Played, Player};
use crate::problem::{Problem, Res, problem};
use crate::recorder::{Camera, Recorder, reminder};
use crate::tracker::{Blinds, Hand, Seats};
use crate::{cards, config, lobby, prepare, words};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use tokio::sync::watch;
use tokio::time::sleep;

/// A new or empty folder for the videos.
fn video_folder(settings: &Settings) -> Res<Option<PathBuf>> {
    let Some(folder) = &settings.record else { return Ok(None) };
    let folder = config::full_path(folder)?;
    if folder.exists() && (!folder.is_dir() || folder.read_dir()?.next().is_some()) {
        return Err(Problem(format!("{} exists already. Name a new folder for the videos.", folder.display())));
    }
    std::fs::create_dir_all(&folder)?;
    Ok(Some(folder))
}

fn jev(settings: &Settings, tell: &Tell) -> Res<Option<Arc<Jev>>> {
    if !settings.jev {
        return Ok(None);
    }
    let key = control::key(settings)?;
    if key.is_none() {
        tell.note("Playing without Jev: there is no OpenCode key. Set OPENCODE_API_KEY, or the setting key-command.");
    }
    Ok(key.map(|key| Arc::new(Jev::new(key, settings.jev_model.clone()))))
}

/// Whether Offsuit describes its screen. It needs a moment for it after it was opened.
async fn labelled(phone: &mut Phone) -> Res<bool> {
    for _ in 0..10 {
        if phone.read().await?.iter().any(|n| !n.label.is_empty()) {
            return Ok(true);
        }
        sleep(Duration::from_millis(250)).await;
    }
    Ok(false)
}

async fn background<T: Send + 'static>(work: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> {
    tokio::task::spawn_blocking(work).await.unwrap_or_else(|_| Err(problem("The program had an internal error.")))
}

/// How the user ends a game early.
#[derive(Clone)]
pub struct Stop {
    /// At once, even in the middle of a hand.
    pub now: watch::Sender<bool>,
    pub after_hand: Arc<AtomicBool>,
}

impl Default for Stop {
    fn default() -> Self {
        Self { now: watch::channel(false).0, after_hand: Arc::default() }
    }
}

/// Plays with these settings until the hands are played or the user stops it.
pub async fn play(settings: Settings, tell: Tell, front: &dyn Front, stop: Stop) -> Res<Vec<Played>> {
    let mut now = stop.now.subscribe();
    let stakes = settings.at()?;
    let folder = video_folder(&settings)?;
    let jev = tokio::task::block_in_place(|| jev(&settings, &tell))?;
    let missing = Files::new(&settings)?.missing();
    if !missing.is_empty() {
        return Err(Problem(format!("Not installed yet: {}. Run: offsuit-pilot setup", missing.join(" and "))));
    }
    tell.status("Opening Sharingan and connecting to the iPhone");
    let mut film = None;
    let game = async {
        let opened = settings.clone();
        let engine = background(move || Engine::open(&opened));
        let quiet = |_: String| {};
        let (engine, link) = tokio::try_join!(engine, prepare::phone(false, &quiet, &|_, _, _| {}))?;
        let mut link = link;
        link.launch().await?;
        let mut camera = link.camera().await?;
        sleep(Duration::from_millis(300)).await;
        cards::table(&camera.look().await?)?; // says so if the screen has another size
        let mut phone = Phone::open(link.clone()).await?;
        if !labelled(&mut phone).await? {
            let question = "Offsuit gives no labels, which happens now and then, and only restarting it helps. Restart \
                            it now? If you have a seat at a table, say no and leave the table by hand first.";
            if !tokio::task::block_in_place(|| front.ask(question, true)) {
                return Err(problem(NO_LABELS));
            }
            tell.status("Restarting Offsuit");
            link.restart().await?;
            phone = Phone::open(link.clone()).await?;
        }
        tell.status("Getting to the table");
        let ask =
            async |question: String| !settings.ask_first || tokio::task::block_in_place(|| front.ask(&question, true));
        let resumed = lobby::find_seat(&mut phone, &stakes, ask, |text| tell.status(text)).await?;
        if let Some(folder) = folder {
            film = Some(Recorder::new(Camera::new(link), folder, reminder(), tell.clone()).await?);
        }
        let options = Options {
            blinds: stakes.blinds,
            jev,
            jev_wait: settings.jev_wait(),
            last_hand: stop.after_hand.clone(),
            resumed,
        };
        let feed = CardFeed::new(camera);
        Ok::<_, Problem>(Player::new(phone, Arc::new(engine), feed, tell.clone(), film.take(), options))
    };
    let stopped = || problem("Stopped. If it was your turn, the hand is still waiting on the phone.");
    let mut player = tokio::select! {
        player = game => player?,
        _ = now.wait_for(|s| *s) => return Err(stopped()),
    };
    let result = tokio::select! {
        played = player.play(settings.hands) => played,
        _ = now.wait_for(|s| *s) => Err(stopped()),
    };
    if let Some(film) = &mut player.film {
        film.stop(result.is_ok()).await;
    }
    result
}

/// Asks the model and Jev one question each.
pub async fn check_models(settings: &Settings, front: &dyn Front) -> Res<()> {
    let opened = settings.clone();
    let answer = background(move || {
        let engine = Engine::open(&opened)?;
        let blinds = Blinds { small: 1, big: 2 };
        let hand = Hand::new(blinds, &[0, 0, 0, 1, 2], Seats::all()).map_err(|e| Problem(e.0))?;
        engine.decide(&Question { hand, hole: [*b"Ah", *b"As"], board: vec![], starts: [200; 6] })
    })
    .await?;
    let best = answer.odds.iter().max_by(|a, b| a.p.total_cmp(&b.p));
    let why = answer.why.unwrap_or_default();
    let best = best.ok_or_else(|| Problem(format!("Sharingan gave no real answer: {why}")))?;
    front.say(&format!("Sharingan works: with two aces it mostly wants to {}", words::act(best.act)));
    if !settings.jev {
        front.say("Jev is turned off");
        return Ok(());
    }
    let settings = settings.clone();
    let text = background(move || {
        let Some(key) = control::key(&settings)? else {
            return Ok("No OpenCode key was found, so games are played without Jev".to_string());
        };
        let jev = Jev::new(key, settings.jev_model.clone());
        Ok(match jev.pick(&Goal::Check.text(), &control::controls(0, Some(10), false)) {
            Ok((_, ms)) => format!("Jev answers in {ms} ms"),
            Err(why) => format!("Jev does not answer ({why}), so games are played without it"),
        })
    });
    front.say(&text.await?);
    Ok(())
}

pub fn log_folder() -> PathBuf {
    home().join("runs")
}
