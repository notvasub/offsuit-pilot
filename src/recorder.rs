//! Videos of the screen, one for each hand, made by the phone itself, so they cost the player no speed.
//!
//! One long video would be simpler, but the phone can fail to save it, and then everything is lost.

use crate::config::home;
use crate::events::{Event, Tell};
use crate::phone::Link;
use crate::problem::{Res, problem};
use futures::StreamExt;
use idevice::xpc::{Dictionary, XPCObject};
use idevice::{ReadWrite, RemoteXpcClient};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::time::timeout;
use uuid::Uuid;

const SERVICE: &str = "com.apple.coredevice.screencaptureservice";
const FEATURE: &str = "com.apple.coredevice.feature.screenrecording";

/// Something that can film the screen. Only the number of a video can end it.
pub trait Films {
    fn start(&mut self) -> impl Future<Output = Res<Uuid>>;
    /// Ends the video and saves it.
    fn save(&mut self, id: Uuid, to: &Path) -> impl Future<Output = Res<()>>;
    /// Ends the video and throws it away.
    fn cancel(&mut self, id: Uuid) -> impl Future<Output = Res<()>>;
}

/// The phone's recording service. A new connection for each video: the phone does not send a second one over the same.
pub struct Video(RemoteXpcClient<Box<dyn ReadWrite>>);

impl Video {
    async fn open(link: &mut Link) -> Res<Self> {
        let stream = link.stream(SERVICE).await?;
        let failed = |_| problem("The phone's recording service did not answer.");
        let mut client = RemoteXpcClient::new(stream).await.map_err(failed)?;
        client.do_handshake().await.map_err(failed)?;
        Ok(Self(client))
    }

    async fn ask(&mut self, what: &str, input: Dictionary) -> Res<plist::Dictionary> {
        let text = |t: &str| XPCObject::String(t.to_string());
        let version: Dictionary = [
            ("originalComponentsCount".to_string(), XPCObject::Int64(2)),
            ("components".to_string(), XPCObject::Array(vec![XPCObject::UInt64(629), XPCObject::UInt64(3)])),
            ("stringValue".to_string(), text("629.3")),
        ]
        .into_iter()
        .collect();
        let request: Dictionary = [
            ("CoreDeviceDDIProtocolVersion", XPCObject::Int64(2)),
            ("action", XPCObject::Dictionary(Dictionary::new())),
            ("coreDeviceVersion", XPCObject::Dictionary(version)),
            ("deviceIdentifier", text(&Uuid::new_v4().to_string())),
            ("featureIdentifier", text(FEATURE)),
            ("input", XPCObject::Dictionary(input)),
            ("invocationIdentifier", text(&Uuid::new_v4().to_string())),
            ("actionIdentifier", text(&format!("com.apple.coredevice.action.{what}"))),
        ]
        .into_iter()
        .map(|(k, v)| (format!("CoreDevice.{k}"), v))
        .collect();
        let gone = |_| problem("the phone closed the connection");
        self.0.send_object(request, true).await.map_err(gone)?;
        let mut reply = self.0.recv().await.map_err(gone)?.into_dictionary().unwrap_or_default();
        match reply.remove("CoreDevice.output") {
            Some(output) => Ok(output.into_dictionary().unwrap_or_default()),
            None if format!("{reply:?}").contains("already in progress") => {
                Err(problem("the phone is recording already; restarting it ends that"))
            }
            None => Err(problem("the phone refused")),
        }
    }

    async fn start(&mut self) -> Res<Uuid> {
        let input = [
            ("displayUniqueID", XPCObject::Null),
            ("codec", XPCObject::String("h264".into())),
            ("maskPolicy", XPCObject::String("ignored".into())),
            ("wakeDisplay", XPCObject::Bool(true)),
        ];
        let input = input.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        let reply = self.ask("startscreenrecording", input).await?;
        let id = reply.get("recordingID").and_then(|v| v.as_string()).and_then(|v| Uuid::parse_str(v).ok());
        id.ok_or_else(|| problem("the phone gave the video no number"))
    }

    fn named(id: Uuid) -> Dictionary {
        [("recordingID".to_string(), XPCObject::Uuid(id))].into_iter().collect()
    }

    async fn cancel(&mut self, id: Uuid) -> Res<()> {
        self.ask("cancelscreenrecording", Self::named(id)).await.map(|_| ())
    }

    async fn save(&mut self, id: Uuid, to: &Path) -> Res<()> {
        let reply = self.ask("stopscreenrecording", Self::named(id)).await?;
        let transfer = reply.get("fileTransfer").and_then(|t| t.as_dictionary());
        let length =
            |d: &plist::Dictionary| d.get("expectedLength").or(d.get("s")).and_then(|v| v.as_unsigned_integer());
        let size = transfer.and_then(|t| length(t).or_else(|| length(t.get("data")?.as_dictionary()?)));
        let size = size.ok_or_else(|| problem("the phone did not say how long the video is"))?;
        let part = to.with_extension("part"); // so that a video that has its name is always whole
        let mut file = tokio::fs::File::create(&part).await?;
        let mut chunks = std::pin::pin!(self.0.iter_file_chunks(size as usize, 0));
        while let Some(chunk) = chunks.next().await {
            file.write_all(&chunk.map_err(|_| problem("the phone stopped sending"))?).await?;
        }
        file.sync_all().await?;
        Ok(tokio::fs::rename(part, to).await?)
    }
}

/// Films the phone on the cable.
pub struct Camera {
    link: Link,
    video: Option<Video>,
}

impl Camera {
    pub fn new(link: Link) -> Self {
        Self { link, video: None }
    }

    async fn video(&mut self) -> Res<Video> {
        match self.video.take() {
            Some(video) => Ok(video),
            None => Video::open(&mut self.link).await,
        }
    }
}

impl Films for Camera {
    async fn start(&mut self) -> Res<Uuid> {
        let mut video = Video::open(&mut self.link).await?;
        let id = video.start().await?;
        self.video = Some(video);
        Ok(id)
    }
    async fn save(&mut self, id: Uuid, to: &Path) -> Res<()> {
        self.video().await?.save(id, to).await
    }
    async fn cancel(&mut self, id: Uuid) -> Res<()> {
        self.video().await?.cancel(id).await
    }
}

pub struct Recorder<F: Films = Camera> {
    films: F,
    folder: PathBuf,
    /// The phone goes on recording for two hours if nobody stops it, and only the number can stop it. So it is written
    /// down here until the video has ended.
    reminder: PathBuf,
    tell: Tell,
    running: Option<(u32, Uuid)>,
}

pub fn reminder() -> PathBuf {
    home().join("recording")
}

impl<F: Films> Recorder<F> {
    pub async fn new(mut films: F, folder: PathBuf, reminder: PathBuf, tell: Tell) -> Res<Self> {
        let left_over = std::fs::read_to_string(&reminder).ok().and_then(|t| Uuid::parse_str(t.trim()).ok());
        if let Some(id) = left_over
            && films.cancel(id).await.is_ok()
        {
            std::fs::remove_file(&reminder)?;
        }
        Ok(Self { films, folder, reminder, tell, running: None })
    }

    pub async fn start(&mut self, hand: u32) {
        match self.films.start().await {
            Ok(id) => {
                self.running = Some((hand, id));
                if crate::config::write(&self.reminder, &id.to_string()).is_err() {
                    self.stop(false).await;
                    return self.tell.note("This hand is not filmed: the reminder to end the video cannot be written.");
                }
                self.tell.event(Event::Recording { hand });
            }
            Err(why) => self.tell.note(format!("This hand is not filmed ({why}).")),
        }
    }

    /// Ends the video. It is thrown away if something went wrong: another app may have been in front.
    pub async fn stop(&mut self, keep: bool) {
        // Forgotten only at the end: the user can stop the game while this waits, and then it is called once more.
        let Some((hand, id)) = self.running else { return };
        let to = self.folder.join(format!("hand-{hand:02}.mp4"));
        let end = async { if keep { self.films.save(id, &to).await } else { self.films.cancel(id).await } };
        let result = timeout(Duration::from_secs(60), end).await;
        match result.unwrap_or_else(|_| Err(problem("the phone took too long"))) {
            Ok(()) => {
                let _ = std::fs::remove_file(&self.reminder);
            }
            Err(why) => self.tell.note(format!("The video of hand {hand} could not be saved ({why}).")),
        }
        self.running = None;
    }
}
