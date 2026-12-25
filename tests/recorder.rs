//! A recording must never go on after the program has ended.

use offsuit_pilot::events::{Event, Tell};
use offsuit_pilot::problem::{Res, problem};
use offsuit_pilot::recorder::{Films, Recorder};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use uuid::Uuid;

/// The phone's side: one recording at a time, which only its number can end.
#[derive(Clone, Default)]
struct Phone(Arc<Mutex<Option<Uuid>>>);

impl Phone {
    fn running(&self) -> bool {
        self.0.lock().unwrap().is_some()
    }
}

impl Films for Phone {
    async fn start(&mut self) -> Res<Uuid> {
        let mut now = self.0.lock().unwrap();
        if now.is_some() {
            return Err(problem("the phone is recording already"));
        }
        Ok(*now.insert(Uuid::new_v4()))
    }
    async fn save(&mut self, id: Uuid, _: &Path) -> Res<()> {
        self.cancel(id).await
    }
    async fn cancel(&mut self, id: Uuid) -> Res<()> {
        let mut now = self.0.lock().unwrap();
        if *now == Some(id) {
            *now = None;
        }
        Ok(())
    }
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("offsuit-pilot-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

async fn recorder(phone: &Phone, folder: &Path) -> (Recorder<Phone>, UnboundedReceiver<Event>) {
    let (send, told) = unbounded_channel();
    let made = Recorder::new(phone.clone(), folder.into(), folder.join("recording"), Tell(send)).await;
    (made.unwrap(), told)
}

#[tokio::test]
async fn a_video_that_was_left_running_is_ended_by_the_next_run() {
    let (phone, folder) = (Phone::default(), folder("left"));
    let (mut crashed, _told) = recorder(&phone, &folder).await;
    crashed.start(1).await;
    drop(crashed);
    assert!(phone.running());
    let (mut film, _told) = recorder(&phone, &folder).await;
    assert!(!phone.running());
    film.start(1).await;
    assert!(phone.running() && folder.join("recording").exists());
    film.stop(true).await;
    assert!(!phone.running() && !folder.join("recording").exists());
    std::fs::remove_dir_all(folder).unwrap();
}

#[tokio::test]
async fn play_goes_on_when_the_phone_is_recording_already() {
    let (phone, folder) = (Phone::default(), folder("already"));
    *phone.0.lock().unwrap() = Some(Uuid::new_v4());
    let (mut film, mut told) = recorder(&phone, &folder).await;
    film.start(1).await;
    film.stop(true).await;
    assert!(matches!(told.try_recv(), Ok(Event::Note { text }) if text.contains("already")));
    std::fs::remove_dir_all(folder).unwrap();
}

/// A phone that never finishes sending a video.
struct Slow(Phone);

impl Films for Slow {
    async fn start(&mut self) -> Res<Uuid> {
        self.0.start().await
    }
    async fn save(&mut self, _: Uuid, _: &Path) -> Res<()> {
        std::future::pending().await
    }
    async fn cancel(&mut self, id: Uuid) -> Res<()> {
        self.0.cancel(id).await
    }
}

#[tokio::test]
async fn a_video_is_ended_even_if_the_game_is_stopped_while_saving_it() {
    let (phone, folder) = (Phone::default(), folder("stopped"));
    let (send, _told) = unbounded_channel();
    let mut film =
        Recorder::new(Slow(phone.clone()), folder.clone(), folder.join("recording"), Tell(send)).await.unwrap();
    film.start(1).await;
    assert!(tokio::time::timeout(std::time::Duration::from_millis(20), film.stop(true)).await.is_err());
    assert!(phone.running());
    film.stop(false).await;
    assert!(!phone.running());
    std::fs::remove_dir_all(folder).unwrap();
}
