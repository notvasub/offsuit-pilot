//! Getting the phone ready: trust, Developer Mode and Apple's developer image.

use crate::install::{Progress, checked};
use crate::phone::{Link, on_cable};
use crate::problem::{Problem, Res, problem};
use idevice::amfi::AmfiClient;
use idevice::cryptexd::{Cryptex1Assets, install_ddi, installed_ddi};
use idevice::lockdown::LockdownClient;
use idevice::mobile_image_mounter::ImageMounter;
use idevice::provider::IdeviceProvider;
use idevice::usbmuxd::UsbmuxdAddr;
use idevice::{IdeviceError, IdeviceService};
use std::time::{Duration, Instant};
use tokio::time::sleep;

const NOT_TRUSTED: &str = "This computer is not trusted by the iPhone yet. Unlock it and run: offsuit-pilot setup";

/// Apple's developer image for iOS 27, as published for tools like this one, with the SHA-256 of each file.
const IMAGE: &str = "https://raw.githubusercontent.com/doronz88/DeveloperDiskImage/ddi-27C47.1/PersonalizedImages/Xcode_iOS_DDI_Cryptex/";
const IMAGE_FILES: [(&str, &str); 5] = [
    ("BuildManifest.plist", "82dfaea6380c3c4e4c9f2d367b0f8524d3ccf3669ad5ce7d4a4f84b9daed61cb"),
    ("Image.dmg", "e4b0de4bdf85edaacd01da60813e19aace08c727acb4ceb0e5309c7a3d2d8cea"),
    ("Image.dmg.cryptex_info", "d4cc2a0ac05e7df055e508a121188f046e0c811fb51df3196b47fa6d27631dfc"),
    ("Image.dmg.root_hash", "757685da3dbc0d572682359ae9fb6ddcc53bf46f9af178359d55a03c6d40f500"),
    ("Image.dmg.trustcache", "d679b8aba65c3b38a0effb50c6e64865bcf83501bf614e212bd1343731b540ba"),
];

/// Asks the phone to trust this computer, and waits for the answer on its screen.
async fn pair(say: &(dyn Fn(String) + Sync)) -> Res<()> {
    let (device, provider) = on_cable().await?;
    let no_answer = |_| problem("The iPhone did not answer. Unlock it and reconnect the cable.");
    let mut mux = UsbmuxdAddr::default().connect(1).await.map_err(no_answer)?;
    let buid = mux.get_buid().await.map_err(no_answer)?;
    let host = uuid::Uuid::new_v4().to_string().to_uppercase();
    let start = Instant::now();
    let mut told = false;
    loop {
        let mut lockdown = LockdownClient::connect(&provider).await.map_err(no_answer)?;
        match lockdown.pair_once(host.clone(), buid.clone(), None).await {
            Ok(record) => {
                let record = record.serialize().map_err(no_answer)?;
                return mux.save_pair_record(&device.udid, record).await.map_err(no_answer);
            }
            Err(IdeviceError::UserDeniedPairing) => {
                return Err(problem(
                    "The iPhone was told not to trust this computer. Reconnect the cable and tap Trust.",
                ));
            }
            Err(IdeviceError::PasswordProtected) if !told => say("Unlock the iPhone".into()),
            Err(IdeviceError::PairingDialogResponsePending) if !told => {
                say("Tap Trust on the iPhone and enter its passcode there".into());
            }
            Err(IdeviceError::PasswordProtected | IdeviceError::PairingDialogResponsePending) => {}
            Err(_) => return Err(problem("The iPhone could not be paired. Reconnect the cable and try again.")),
        }
        told = true;
        if start.elapsed() > Duration::from_secs(90) {
            return Err(problem("Tap Trust on the iPhone, enter its passcode there, and run this again."));
        }
        sleep(Duration::from_secs(1)).await;
    }
}

/// Checks the phone, and with `setup` also gets it ready. Safe to run again at any time.
pub async fn phone(setup: bool, say: &(dyn Fn(String) + Sync), progress: Progress<'_>) -> Res<Link> {
    let (_, provider) = on_cable().await?;
    let mut paired = provider.get_pairing_file().await;
    if paired.is_err() && setup {
        pair(say).await?;
        paired = provider.get_pairing_file().await;
    }
    let paired = paired.map_err(|_| problem(NOT_TRUSTED))?;
    let silent = |_| problem("The iPhone did not answer. Unlock it and reconnect the cable.");
    let mut lockdown = LockdownClient::connect(&provider).await.map_err(silent)?;
    if let Err(e) = lockdown.start_session(&paired).await {
        if !(setup && matches!(e, IdeviceError::InvalidHostID)) {
            return Err(problem(NOT_TRUSTED));
        }
        pair(say).await?; // the phone has forgotten this computer
        let paired = provider.get_pairing_file().await.map_err(|_| problem(NOT_TRUSTED))?;
        lockdown = LockdownClient::connect(&provider).await.map_err(silent)?;
        lockdown.start_session(&paired).await.map_err(|_| problem(NOT_TRUSTED))?;
    }
    let version = lockdown.get_value(Some("ProductVersion"), None).await.map_err(silent)?;
    let version = version.as_string().unwrap_or("0").to_string();
    if version.split('.').next().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0) < 27 {
        return Err(Problem(format!("This iPhone has iOS {version}. iOS 27 or later is needed.")));
    }
    say(format!("iPhone connected, iOS {version}"));

    let mut mounter = ImageMounter::connect(&provider).await.map_err(silent)?;
    if !mounter.query_developer_mode_status().await.map_err(silent)? {
        if let Ok(mut amfi) = AmfiClient::connect(&provider).await {
            let _ = amfi.reveal_developer_mode_option_in_ui().await; // makes the switch appear in Settings
        }
        return Err(problem(
            "Developer Mode is off. On the iPhone, open Settings > Privacy & Security > Developer Mode, turn it on, \
             let the phone restart, unlock it and confirm. Then run this again.",
        ));
    }
    say("Developer Mode is on".into());

    let mut link = Link::open().await?;
    if link.services.services.contains_key(crate::ax::SERVICE) {
        say("Apple's developer image is loaded".into());
        return Ok(link);
    }
    if !setup {
        return Err(problem("Apple's developer image is not loaded. Run: offsuit-pilot setup"));
    }
    let folder = crate::config::home().join("developer-image");
    tokio::task::block_in_place(|| {
        IMAGE_FILES
            .iter()
            .try_for_each(|(name, sha)| checked(&format!("{IMAGE}{name}"), &folder.join(name), sha, progress))
    })?;
    let failed = |e: IdeviceError| {
        let why = format!("{e:?}");
        let why = why.split(['(', ' ', '{']).next().unwrap_or("unknown").to_string();
        Problem(format!(
            "The developer image could not be loaded ({why}). Is the phone unlocked and this computer online?"
        ))
    };
    if installed_ddi(&mut link.net, &mut link.services).await.map_err(failed)?.is_none() {
        say("Loading Apple's developer image".into());
        let assets = Cryptex1Assets::load(&folder).await.map_err(failed)?;
        install_ddi(&mut link.net, &mut link.services, &assets).await.map_err(failed)?;
    }
    sleep(Duration::from_secs(2)).await;
    let link = Link::open().await?; // the new services are only listed on a new connection
    if !link.services.services.contains_key(crate::ax::SERVICE) {
        return Err(problem(
            "The developer image is loaded, but its services are missing. Restart the iPhone and try again.",
        ));
    }
    say("Apple's developer image is loaded".into());
    Ok(link)
}
