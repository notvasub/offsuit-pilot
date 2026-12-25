//! The phone: connecting to it, and one held connection that reads, presses, swipes, takes pictures and records.

use crate::ax::{self, Connection, Element, Node, Trouble};
use crate::problem::{Problem, Res, problem};
use idevice::core_device::{
    AppServiceClient, DigitizerEdge, DigitizerEventType, DigitizerTarget, ImageFormat, IndigoHidClient,
    ScreenCaptureServiceClient,
};
use idevice::core_device_proxy::CoreDeviceProxy;
use idevice::provider::{RsdProvider, UsbmuxdProvider};
use idevice::rsd::RsdHandshake;
use idevice::tcp::handle::AdapterHandle;
use idevice::usbmuxd::{Connection as Cable, UsbmuxdAddr, UsbmuxdConnection, UsbmuxdDevice};
use idevice::{IdeviceError, IdeviceService, ReadWrite, RsdService};
use std::time::{Duration, Instant};
use tokio::time::{sleep, timeout};

pub const APP: &str = "com.offsuit.offline";
/// The screen in points. The table's layout is only known for this size.
pub const SIZE: (f64, f64) = (402.0, 874.0);

pub const NO_LABELS: &str = "Offsuit gives no labels any more, which happens now and then. Only restarting it helps. \
Leave the table by hand first to keep its chips, and run this again.";

/// Controls that are never pressed, whatever any model or setting says: they spend credits, chips or money, or lead to
/// real people.
pub const NEVER: [&str; 5] = ["skip hand", "buy", "cash games", "create an account", "unlock"];

pub fn forbidden(label: &str) -> bool {
    let label = label.trim_start().to_lowercase();
    NEVER.iter().any(|n| label.starts_with(n))
}

/// Whether this is a reading of Offsuit. The app itself comes first in every reading.
pub fn is_offsuit(nodes: &[Node]) -> bool {
    nodes.first().is_some_and(|app| app.label == "Offsuit")
}

type Stream = Box<dyn ReadWrite>;

fn name(error: &IdeviceError) -> String {
    let text = format!("{error:?}");
    text.split(['(', ' ', '{']).next().unwrap_or("unknown").to_string()
}

/// The iPhone on the cable.
pub async fn on_cable() -> Res<(UsbmuxdDevice, UsbmuxdProvider)> {
    let address = UsbmuxdAddr::default();
    let none = || problem("No iPhone found. Connect it with a USB cable and unlock it.");
    let mut mux: UsbmuxdConnection = address.connect(1).await.map_err(|_| none())?;
    let devices = mux.get_devices().await.map_err(|_| none())?;
    let mut devices = devices.into_iter().filter(|d| d.connection_type == Cable::Usb);
    let device = devices.next().ok_or_else(none)?;
    if devices.next().is_some() {
        return Err(problem("More than one iPhone or iPad is connected. Leave only the one that should play."));
    }
    let provider = device.to_provider(address, "offsuit-pilot");
    Ok((device, provider))
}

/// A private network link to the phone. Needs no administrator rights.
#[derive(Clone)]
pub struct Link {
    pub net: AdapterHandle,
    pub services: RsdHandshake,
}

impl Link {
    pub async fn open() -> Res<Self> {
        let (_, provider) = on_cable().await?;
        let connect = async {
            let proxy = CoreDeviceProxy::connect(&provider).await?;
            let port = proxy.tunnel_info().server_rsd_port;
            let mut tunnel = proxy.create_software_tunnel()?;
            tunnel.set_mss(4000); // packets of more than about 7 KB never arrive, and small ones are slower
            let mut net = tunnel.to_async_handle();
            let services = RsdHandshake::new(net.connect(port).await?).await?;
            Ok::<_, IdeviceError>(Self { net, services })
        };
        match timeout(Duration::from_secs(15), connect).await {
            Ok(Ok(link)) => Ok(link),
            Ok(Err(e)) => {
                let why = name(&e);
                Err(problem(format!("The iPhone did not answer ({why}). Unlock it and reconnect the cable.")))
            }
            Err(_) => Err(problem("The iPhone did not answer in time. Unlock it and reconnect the cable.")),
        }
    }

    pub async fn stream(&mut self, service: &str) -> Res<Stream> {
        let missing = || problem("The phone's developer services are missing. Run: offsuit-pilot setup");
        let port = self.services.services.get(service).ok_or_else(missing)?.port;
        self.net.connect_to_service_port(port).await.map_err(|_| missing())
    }

    pub async fn service<T: RsdService>(&mut self) -> Res<T> {
        let missing = |_| problem("The phone's developer services are missing. Run: offsuit-pilot setup");
        T::connect_rsd(&mut self.net, &mut self.services).await.map_err(missing)
    }

    /// Brings Offsuit to the front, without restarting it.
    pub async fn launch(&mut self) -> Res<()> {
        self.start(false).await
    }

    /// Closes Offsuit and opens it again. That gives up a seat at a table.
    pub async fn restart(&mut self) -> Res<()> {
        self.start(true).await?;
        sleep(Duration::from_secs(4)).await;
        Ok(())
    }

    async fn start(&mut self, afresh: bool) -> Res<()> {
        let mut apps: AppServiceClient<Stream> = self.service().await?;
        apps.launch_application(APP, &[], afresh, false, None, None, None)
            .await
            .map(|_| ())
            .map_err(|_| problem("Offsuit could not be opened. Is it installed, and is the iPhone unlocked?"))
    }

    pub async fn camera(&mut self) -> Res<Camera> {
        Ok(Camera(self.service().await?))
    }
}

/// Takes screenshots over a connection of its own, so that the table can be read at the same time.
pub struct Camera(ScreenCaptureServiceClient<Stream>);

impl Camera {
    /// A screenshot, as PNG.
    pub async fn look(&mut self) -> Res<Vec<u8>> {
        match timeout(Duration::from_secs(8), self.0.take_screenshot(None, ImageFormat::Png)).await {
            Ok(Ok(png)) => Ok(png),
            Ok(Err(e)) => Err(problem(format!("The phone did not send a picture of the screen ({}).", name(&e)))),
            Err(_) => Err(problem("The phone took too long to send a picture of the screen.")),
        }
    }
}

/// What the player needs from a phone. The tests use a pretend one.
#[allow(async_fn_in_trait)]
pub trait Screen {
    async fn read(&mut self) -> Res<Vec<Node>>;
    async fn press(&mut self, element: Element) -> Res<()>;
    async fn fold(&mut self) -> Res<()>;
    async fn drag(&mut self, from: (f64, f64), to: (f64, f64), steps: u32, seconds: f64) -> Res<()>;
    async fn slide(&mut self, from: f64, to: f64, y: f64) -> Res<()>;
    /// Whether another app was in front since the last time this was asked.
    fn interrupted(&mut self) -> bool {
        false
    }
}

/// Reads labels through accessibility and touches the screen.
pub struct Phone {
    link: Link,
    live: Connection,
    finger: IndigoHidClient<Stream>,
    barred: Vec<Element>,
    labelled: Instant,
    seen: Instant,
    interrupted: bool,
}

impl Phone {
    pub async fn open(mut link: Link) -> Res<Self> {
        let live = Self::connect(&mut link).await?;
        let finger = link.service().await?;
        let now = Instant::now();
        Ok(Self { link, live, finger, barred: vec![], labelled: now, seen: now, interrupted: false })
    }

    async fn connect(link: &mut Link) -> Res<Connection> {
        let stream = link.stream(ax::SERVICE).await?;
        Connection::open(stream).await.map_err(|_| problem("The phone closed the connection. Reconnect the cable."))
    }

    async fn touch(&mut self, x: f64, y: f64, event: DigitizerEventType) -> Res<()> {
        self.finger
            .send_digitizer((x / SIZE.0, y / SIZE.1), None, event, DigitizerEdge::None, DigitizerTarget::MainScreen)
            .await
            .map_err(|e| problem(format!("The phone did not take a touch ({}).", name(&e))))
    }

    /// A finger touches whatever app is in front, so this looks again if the last look was a while ago.
    async fn still_there(&mut self) -> Res<()> {
        if self.seen.elapsed() > Duration::from_millis(100) {
            self.read().await?;
        }
        Ok(())
    }
}

impl Screen for Phone {
    /// What is on the screen, without the app itself. Stops when another app is in front, so nothing outside Offsuit is
    /// ever used or touched.
    async fn read(&mut self) -> Res<Vec<Node>> {
        let (mut away, mut blank) = (0, 0);
        loop {
            let mut nodes = match self.live.tree().await {
                Ok(nodes) => nodes,
                Err(trouble) => {
                    blank += 1;
                    if blank > 60 {
                        return Err(problem("The screen cannot be read. Is the iPhone unlocked?"));
                    }
                    if !matches!(trouble, Trouble::Nothing) {
                        self.live = Self::connect(&mut self.link).await?;
                    }
                    sleep(Duration::from_millis(50)).await;
                    continue;
                }
            };
            if !is_offsuit(&nodes) {
                away += 1; // a redraw can leave the app nameless for one read
                self.interrupted |= away > 1;
                if away > 4 {
                    return Err(problem("Offsuit is no longer in front, so I stopped."));
                }
                // A short interruption need not end the game.
                sleep(Duration::from_millis(if away == 1 { 100 } else { 1300 })).await;
                continue;
            }
            nodes.remove(0);
            self.seen = Instant::now();
            if nodes.iter().any(|n| !n.label.is_empty()) {
                self.labelled = Instant::now();
            } else if self.labelled.elapsed() > Duration::from_secs(3) {
                return Err(problem(NO_LABELS));
            }
            self.barred.clear();
            self.barred.extend(nodes.iter().filter(|n| forbidden(&n.label)).map(|n| n.element));
            return Ok(nodes);
        }
    }

    fn interrupted(&mut self) -> bool {
        std::mem::take(&mut self.interrupted)
    }

    async fn press(&mut self, element: Element) -> Res<()> {
        if self.barred.contains(&element) {
            return Err(problem("Refused: this control spends credits, chips or money, or leads to real people."));
        }
        if self.live.press(element).await.is_err() {
            // Whether it arrived is not known, so it is not repeated here: the caller looks at what happened.
            self.live = Self::connect(&mut self.link).await?;
        }
        Ok(())
    }

    /// A finger swipe up on the cards. Offsuit has no other way to fold.
    async fn fold(&mut self) -> Res<()> {
        self.drag((0.3 * SIZE.0, 0.87 * SIZE.1), (0.3 * SIZE.0, 0.55 * SIZE.1), 10, 0.12).await
    }

    async fn drag(&mut self, from: (f64, f64), to: (f64, f64), steps: u32, seconds: f64) -> Res<()> {
        self.still_there().await?;
        self.touch(from.0, from.1, DigitizerEventType::Start).await?;
        for k in 1..=steps {
            sleep(Duration::from_secs_f64(seconds / steps as f64)).await;
            let part = k as f64 / steps as f64;
            let (x, y) = (from.0 + (to.0 - from.0) * part, from.1 + (to.1 - from.1) * part);
            self.touch(x, y, DigitizerEventType::Position).await?;
        }
        self.touch(to.0, to.1, DigitizerEventType::End).await
    }

    /// Moves a slider knob to an exact spot. It goes 40 points too far first: tiny moves do not count as a drag.
    async fn slide(&mut self, from: f64, to: f64, y: f64) -> Res<()> {
        self.still_there().await?;
        let far = if to < SIZE.0 / 2.0 { to + 40.0 } else { to - 40.0 };
        self.touch(from, y, DigitizerEventType::Start).await?;
        let there = (1..=4).map(|k| from + (far - from) * k as f64 / 4.0);
        let back = (1..=5).map(|k| far + (to - far) * k as f64 / 5.0);
        for x in there.chain(back).chain([to, to]) {
            sleep(Duration::from_millis(12)).await;
            self.touch(x, y, DigitizerEventType::Position).await?;
        }
        sleep(Duration::from_millis(30)).await;
        self.touch(to, y, DigitizerEventType::End).await
    }
}

impl From<Trouble> for Problem {
    fn from(_: Trouble) -> Self {
        problem("The phone stopped answering. Reconnect the cable and run this again.")
    }
}
