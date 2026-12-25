//! Changing this program with Claude Code, safely: on a copy of the source, and only installed if every test passes.

use crate::config::home;
use crate::front::Front;
use crate::problem::{Problem, Res, problem};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
const INSTRUCTIONS: &str = include_str!("improve.md");
/// The rules as this version knows them, whatever has happened to the copy in the source.
const RULES: &str = include_str!("../tests/safety.rs");
const NAME: &str = "offsuit-pilot";
/// The key for Jev, which is kept from everything that is run here.
const KEY: &str = "OPENCODE_API_KEY";

fn has(program: &str) -> bool {
    let quiet = Command::new(program).arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status();
    quiet.is_ok_and(|s| s.success())
}

/// Runs a program in a folder, with its output on the screen.
fn run(folder: &Path, program: &str, args: &[&str]) -> Res<()> {
    let status = Command::new(program).args(args).current_dir(folder).env_remove(KEY).status();
    let status = status.map_err(|e| Problem(format!("{program} could not be started ({e}).")))?;
    if status.success() { Ok(()) } else { Err(Problem(format!("{program} {} failed.", args.join(" ")))) }
}

fn output(folder: &Path, program: &str, args: &[&str]) -> Res<String> {
    let out = Command::new(program).args(args).current_dir(folder).env_remove(KEY).output()?;
    if !out.status.success() {
        return Err(Problem(format!("{program} {} failed.", args.join(" "))));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// "Show my win rate!" -> "show-my-win-rate"
fn short_name(request: &str) -> String {
    let plain: String =
        request.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { ' ' }).collect();
    let words: Vec<&str> = plain.split_whitespace().take(5).collect();
    if words.is_empty() { "change".into() } else { words.join("-") }
}

/// The source to work on: the folder that was named, or a copy that is kept for this.
fn source(named: Option<&Path>) -> Res<PathBuf> {
    if let Some(folder) = named {
        let about = std::fs::read_to_string(folder.join("Cargo.toml")).unwrap_or_default();
        if !about.contains(&format!("name = \"{NAME}\"")) {
            return Err(Problem(format!("{} is not the source of this program.", folder.display())));
        }
        return Ok(folder.canonicalize()?);
    }
    let folder = home().join("source");
    if !folder.join(".git").exists() {
        std::fs::create_dir_all(home())?;
        run(&home(), "git", &["clone", "--quiet", REPOSITORY, "source"])?;
    } else if output(&folder, "git", &["status", "--porcelain"])?.is_empty() {
        let _ = run(&folder, "git", &["fetch", "--quiet", "--tags", "origin"]); // without internet it goes on as it is
    }
    Ok(folder)
}

/// Everything that a new version has to pass before it may be installed.
fn passes(folder: &Path, front: &dyn Front) -> Res<()> {
    front.say("Checking the new version. The first time takes a few minutes");
    run(folder, "sh", &["scripts/fetch-opentui.sh"])?;
    let suite = "safety_of_the_installed_version";
    let rules = folder.join(format!("tests/{suite}.rs"));
    std::fs::write(&rules, RULES)?;
    // The tests decide. Tidying up needs parts of Rust that not everybody has.
    for tidy in [&["fmt"][..], &["clippy", "--quiet", "--all-targets"]] {
        let _ = Command::new("cargo").args(tidy).current_dir(folder).stderr(Stdio::null()).status();
    }
    let target = folder.join("target").display().to_string(); // wherever the user normally has it
    // Asked for by name and counted, because a change to Cargo.toml could leave them out of the others.
    let own = || {
        let told = output(folder, "cargo", &["test", "--target-dir", &target, "--test", suite])?;
        let all = RULES.lines().filter(|l| l.starts_with("#[test]") || l.starts_with("#[tokio::test")).count();
        let passed = told.contains(&format!("test result: ok. {all} passed; 0 failed; 0 ignored"));
        if passed { Ok(()) } else { Err(problem("The safety tests of the installed version did not all run.")) }
    };
    let result = run(folder, "cargo", &["test", "--quiet", "--target-dir", &target])
        .and_then(|()| own())
        .and_then(|()| run(folder, "cargo", &["build", "--quiet", "--release", "--target-dir", &target]));
    let _ = std::fs::remove_file(rules);
    result
}

fn previous() -> PathBuf {
    home().join("previous").join(NAME)
}

/// Puts a program in the place of this one, and keeps this one. The program that is running goes on undisturbed.
fn install(fresh: &Path) -> Res<()> {
    let version = output(Path::new("/"), &fresh.display().to_string(), &["--version"])?;
    if !version.starts_with(NAME) {
        return Err(problem("The new version does not start."));
    }
    let program = std::env::current_exe()?.canonicalize()?;
    let next = program.with_extension("new");
    std::fs::copy(fresh, &next)?;
    std::fs::create_dir_all(home().join("previous"))?;
    let kept = previous().with_extension("new");
    std::fs::copy(&program, &kept)?;
    std::fs::rename(kept, previous())?;
    Ok(std::fs::rename(next, program)?)
}

/// Goes back to the version from before the last change. Doing it twice undoes it.
pub fn rollback(front: &dyn Front) -> Res<()> {
    let earlier = home().join("previous").join("earlier");
    if !previous().exists() && !earlier.exists() {
        return Err(problem("There is no earlier version. One is kept when `improve` installs a new one."));
    }
    if !earlier.exists() {
        std::fs::copy(previous(), &earlier)?; // installing puts the present version in the place of the previous one
    }
    install(&earlier)?;
    std::fs::remove_file(earlier)?;
    front.say("The version from before is back. Run this again to undo it");
    Ok(())
}

pub fn improve(request: &str, named: Option<&Path>, front: &dyn Front) -> Res<()> {
    for (program, where_from) in [
        ("git", "On a Mac, `xcode-select --install` installs it."),
        ("claude", "Get Claude Code from https://claude.com/claude-code"),
        ("cargo", "Get Rust from https://rustup.rs"),
    ] {
        if !has(program) {
            return Err(Problem(format!("`{program}` is needed for this, and it is not installed. {where_from}")));
        }
    }
    let folder = source(named)?;
    if !output(&folder, "git", &["status", "--porcelain"])?.is_empty() {
        let question = format!("There are unfinished changes in {}. Go on with them?", folder.display());
        if !front.ask(&question, true) {
            return Ok(());
        }
    } else if named.is_none() {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        let branch = format!("improve/{}-{now}", short_name(request));
        // From the version that is installed, so that nothing else changes with it.
        let tag = format!("v{}", env!("CARGO_PKG_VERSION"));
        let base = if output(&folder, "git", &["rev-parse", "--verify", "--quiet", &tag]).is_ok() {
            &tag
        } else {
            "origin/main"
        };
        run(&folder, "git", &["switch", "--quiet", "--create", &branch, base])?;
    }
    let before = output(&folder, "git", &["rev-parse", "HEAD"])?;
    let claude = Command::new("claude")
        .args(["--append-system-prompt", INSTRUCTIONS, request])
        .current_dir(&folder)
        .env_remove(KEY)
        .status()
        .map_err(|e| Problem(format!("Claude Code could not be started ({e}).")))?;
    let same = output(&folder, "git", &["rev-parse", "HEAD"])? == before;
    if same && output(&folder, "git", &["status", "--porcelain"])?.is_empty() {
        front.say("Nothing was changed");
        return Ok(());
    }
    if !claude.success() && !front.ask("Claude Code ended with an error. Check its changes anyway?", false) {
        return Ok(());
    }
    if let Err(why) = passes(&folder, front) {
        return Err(Problem(format!(
            "{why} So nothing was installed, and the version you have still works. The changes are in {}. Run \
             `offsuit-pilot improve` again to go on with them.",
            folder.display()
        )));
    }
    let fresh = folder.join("target/release").join(NAME);
    if front.ask("The new version passes every test. Use it from now on?", true) {
        install(&fresh)?;
        front.say("Installed. `offsuit-pilot rollback` brings the old one back");
    } else {
        front.say(&format!("Not installed. It is at {}", fresh.display()));
    }
    println!(
        "\nTo offer the change to everybody, open a pull request with GitHub's own tool:\n  cd '{}' && gh pr create --web",
        folder.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::short_name;

    #[test]
    fn a_request_becomes_a_branch_name() {
        assert_eq!(short_name("Show my win rate, please, in big letters!"), "show-my-win-rate-please");
        assert_eq!(short_name("';rm -rf /"), "rm-rf");
        assert_eq!(short_name("改进"), "change");
    }
}
