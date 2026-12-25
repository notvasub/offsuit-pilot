//! The setup: the poker model, the phone, and a launcher to double-click. And the way back.

use crate::config::{Settings, home};
use crate::front::{Front, size};
use crate::install::{self, Files};
use crate::problem::{Problem, Res, problem};
use crate::{phone, prepare};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub fn launcher() -> PathBuf {
    Path::new(&std::env::var_os("HOME").unwrap_or_default()).join("Applications/Offsuit Pilot.command")
}

/// Whether a game can start with these settings.
pub fn ready(settings: &Settings) -> bool {
    settings.phone_ready && Files::new(settings).is_ok_and(|f| f.missing().is_empty())
}

pub async fn run(mut settings: Settings, skip_phone: bool, front: &dyn Front) -> Res<()> {
    tokio::task::block_in_place(|| engine(&settings, front))?;
    settings.save()?; // only now: another model that was asked for may not have been installed
    if skip_phone {
        return Ok(());
    }
    let question = "Get the iPhone ready? Connect it with a USB cable and unlock it. This makes it trust this computer \
                    if it does not yet, and loads Apple's developer image, the same one that Xcode loads. No app or \
                    profile is installed.";
    if !tokio::task::block_in_place(|| front.ask(question, true)) {
        front.say("Skipped the iPhone. Run the setup again when it is there");
        return Ok(());
    }
    let progress = |title: &str, done, total| front.progress(title, done, total);
    prepare::phone(true, &|text| front.say(&text), &progress).await?;
    settings.phone_ready = true;
    settings.save()?;
    if cfg!(target_os = "macos") {
        make_launcher(front)?;
    }
    Ok(())
}

fn engine(settings: &Settings, front: &dyn Front) -> Res<()> {
    if Files::new(settings)?.missing().is_empty() {
        front.say("Sharingan is installed");
        return Ok(());
    }
    if let Some((left, space)) = install::needed(settings) {
        let folder = home();
        if install::free_space(&folder).is_some_and(|free| free < space) {
            return Err(Problem(format!("About {} of free disk space is needed.", size(space as u64))));
        }
        let question = format!(
            "Download Sharingan ({})? {} are left, and they are kept in {}. If it is interrupted, it goes on later.",
            settings.model,
            size(left as u64),
            folder.display()
        );
        if !front.ask(&question, true) {
            return Err(problem("Nothing was downloaded."));
        }
    }
    install::engine(settings, &|title, done, total| front.progress(title, done, total))?;
    front.say("Sharingan is installed");
    Ok(())
}

fn make_launcher(front: &dyn Front) -> Res<()> {
    let program = std::env::current_exe()?;
    let file = launcher();
    let quoted = program.display().to_string().replace('\'', "'\\''");
    crate::config::write(&file, &format!("#!/bin/sh\nexec '{quoted}'\n"))?;
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755))?;
    front.say(&format!("Launcher made: {} (double-click it to play)", file.display()));
    Ok(())
}

/// Removes everything that the setup made. The user's own model and tables stay where they are.
pub fn uninstall(front: &dyn Front) -> Res<()> {
    let folder = home();
    if [".git", "Cargo.toml"].iter().any(|name| folder.join(name).exists()) {
        return Err(Problem(format!("{} holds the source of a program, so nothing was deleted.", folder.display())));
    }
    let made = [
        "models",
        "developer-image",
        "runs",
        "source",
        "previous",
        "config.json",
        "recording", //
        "rust",
        "src",
        "logs",
        "build.log", // from version 0.1
    ];
    let made: Vec<PathBuf> = made.iter().map(|name| folder.join(name)).collect();
    let settings = Settings::load().unwrap_or_default();
    let own = [Some(settings.model).filter(|m| m.ends_with(".plcp")), settings.tables];
    let real = |p: &Path| p.canonicalize().unwrap_or(p.to_path_buf());
    if own.iter().flatten().any(|p| made.iter().any(|m| real(Path::new(p)).starts_with(real(m)))) {
        return Err(Problem(format!("Your own copy of the model is inside {}. Move it first.", folder.display())));
    }
    if made.iter().any(|p| p.exists()) {
        let mut question = format!("Delete the model, the settings and the logs in {}?", folder.display());
        if folder.join("source").exists() {
            question += " The source that `improve` works on goes too, with all changes that are only there.";
        }
        if !front.ask(&question, false) {
            return Ok(());
        }
        for path in made.iter().filter(|p| p.symlink_metadata().is_ok()) {
            if path.is_dir() && !path.is_symlink() {
                std::fs::remove_dir_all(path)?
            } else {
                std::fs::remove_file(path)?
            }
        }
        let _ = std::fs::remove_dir(&folder); // only if nothing else is in it
        front.say(&format!("Deleted what the setup put in {}", folder.display()));
    }
    if launcher().exists() {
        std::fs::remove_file(launcher())?;
        front.say(&format!("Deleted {}", launcher().display()));
    }
    Ok(())
}

/// Checks the model, Jev and the phone, and says what works.
pub async fn check(settings: Settings, front: &dyn Front) -> Res<()> {
    use crate::phone::Screen;
    let missing = Files::new(&settings)?.missing();
    if !missing.is_empty() {
        return Err(Problem(format!("Not installed yet: {}. Run: offsuit-pilot setup", missing.join(" and "))));
    }
    crate::session::check_models(&settings, front).await?;
    let mut link = prepare::phone(false, &|text| front.say(&text), &|_, _, _| {}).await?;
    link.launch().await?;
    let mut camera = link.camera().await?;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let mut phone = phone::Phone::open(link).await?;
    phone.read().await?; // the first one also has to find everything
    let start = std::time::Instant::now();
    let nodes = phone.read().await?;
    let ms = start.elapsed().as_millis();
    if nodes.iter().all(|n| n.label.is_empty()) {
        return Err(problem(phone::NO_LABELS));
    }
    front.say(&format!("Offsuit's labels can be read, in {ms} ms"));
    crate::cards::table(&camera.look().await?)?;
    front.say("Pictures work, and the screen has the right size");
    Ok(())
}
