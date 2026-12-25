//! Settings, and where things are kept. Everything the setup downloads lives in one folder, so deleting it removes
//! all of it.

use crate::problem::{Problem, Res, problem};
use crate::tracker::Blinds;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub fn home() -> PathBuf {
    let normal = || Path::new(&std::env::var_os("HOME").unwrap_or_default()).join(".offsuit-pilot");
    std::env::var_os("OFFSUIT_PILOT_HOME").map_or_else(normal, PathBuf::from)
}

/// Writes a file so that it is either the old one or the new one, even if the computer stops halfway.
pub fn write(path: &Path, text: &str) -> Res<()> {
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
    let fresh = path.with_extension("new");
    std::fs::write(&fresh, text)?;
    Ok(std::fs::rename(fresh, path)?)
}

/// One of the stakes that Offsuit offers at its bot table. Offsuit picks the buy-in itself: the highest one if you
/// have enough chips, the lowest one if not.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stakes {
    pub name: &'static str,
    pub blinds: Blinds,
    pub least: i64,
    pub most: i64,
    /// What the sheet says about the buy-in.
    pub buy_in: &'static str,
    /// Where the slider's knob stands for it.
    pub x: f64,
}

const fn stakes(name: &'static str, small: i64, big: i64, buy_in: &'static str, x: f64) -> Stakes {
    Stakes { name, blinds: Blinds { small, big }, least: big * 20, most: big * 100, buy_in, x }
}

pub const STAKES: [Stakes; 8] = [
    stakes("1/2", 1, 2, "Buy-in: 40 / 200", 40.0),
    stakes("5/10", 5, 10, "Buy-in: 200 / 1K", 72.0),
    stakes("50/100", 50, 100, "Buy-in: 2K / 10K", 118.0),
    stakes("500/1K", 500, 1000, "Buy-in: 20K / 100K", 172.0),
    stakes("2K/4K", 2000, 4000, "Buy-in: 80K / 400K", 230.0),
    stakes("5K/10K", 5000, 10_000, "Buy-in: 200K / 1M", 284.0),
    stakes("25K/50K", 25_000, 50_000, "Buy-in: 1M / 5M", 330.0),
    stakes("100K/200K", 100_000, 200_000, "Buy-in: 4M / 20M", 362.0),
];

/// 1234567 -> "1,234,567".
pub fn chips(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::from(if n < 0 { "-" } else { "" });
    for (k, digit) in digits.chars().enumerate() {
        if k > 0 && (digits.len() - k).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Settings {
    pub stakes: String,
    pub hands: u32,
    pub jev: bool,
    pub jev_wait_ms: u64,
    pub jev_model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_command: Option<String>,
    pub think_ms: u64,
    pub threads: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record: Option<String>,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sizing: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tables: Option<String>,
    pub ask_first: bool,
    #[serde(alias = "phone_ready")]
    pub phone_ready: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        Self {
            stakes: "1/2".into(),
            hands: 10,
            jev: true,
            jev_wait_ms: 3000,
            jev_model: "jev-1.16".into(),
            key_command: None,
            think_ms: 5000,
            threads: cores.saturating_sub(4).max(2),
            record: None,
            model: "small".into(),
            sizing: None,
            tables: None,
            ask_first: true,
            phone_ready: false,
        }
    }
}

pub struct Setting {
    pub name: &'static str,
    pub help: &'static str,
    /// Values to choose from, where there are only a few sensible ones.
    pub choices: &'static [&'static str],
}

const fn setting(name: &'static str, help: &'static str, choices: &'static [&'static str]) -> Setting {
    Setting { name, help, choices }
}

const ON_OFF: &[&str] = &["on", "off"];

pub const SETTINGS: [Setting; 13] = [
    setting(
        "stakes",
        "Blinds at the bot table. The buy-in is 20 to 100 big blinds of play chips",
        &["1/2", "5/10", "50/100", "500/1K", "2K/4K", "5K/10K", "25K/50K", "100K/200K"],
    ),
    setting("hands", "How many hands to play, from 1 to 500", &["5", "10", "25", "50", "100", "500"]),
    setting("jev", "Let the Jev model pick each control as well. Needs an OpenCode key", ON_OFF),
    setting("jev-wait-ms", "How long to wait for a pick that is not ready yet", &["0", "500", "1000", "3000"]),
    setting("jev-model", "Which Jev model to ask", &[]),
    setting("key-command", "A command that prints the OpenCode key, if OPENCODE_API_KEY is not set", &[]),
    setting("think-ms", "The longest that Sharingan may think about one move", &["1000", "2000", "5000", "10000"]),
    setting("threads", "Processor threads for Sharingan's live search", &["2", "4", "8", "12", "16"]),
    setting("record", "A folder for videos of the phone's screen, one for each hand", &[]),
    setting(
        "model",
        "Which Sharingan plays: small, sharingan-1, medium, paper, sharingan-2, or a .plcp file of your own",
        &["small", "sharingan-1", "medium", "paper", "sharingan-2"],
    ),
    setting(
        "sizing",
        "Bet sizes of your own .plcp file. Must be the ones it was trained with",
        &["local", "medium", "paper"],
    ),
    setting("tables", "Your own copy of the folder buckets-200", &[]),
    setting("ask-first", "Ask before play chips are used for a buy-in", ON_OFF),
];

fn number<T: std::str::FromStr + PartialOrd + std::fmt::Display>(text: &str, low: T, high: T) -> Res<T> {
    match text.parse::<T>() {
        Ok(n) if n >= low && n <= high => Ok(n),
        _ => Err(Problem(format!("It must be a number from {low} to {high}."))),
    }
}

fn on_off(text: &str) -> Res<bool> {
    match text {
        "on" | "yes" | "true" => Ok(true),
        "off" | "no" | "false" => Ok(false),
        _ => Err(problem("It must be on or off.")),
    }
}

/// A path as typed, made absolute, with ~ for the home folder.
pub fn full_path(text: &str) -> Res<PathBuf> {
    let path = match text.strip_prefix("~/") {
        Some(rest) => Path::new(&std::env::var_os("HOME").unwrap_or_default()).join(rest),
        None => PathBuf::from(text),
    };
    Ok(std::path::absolute(path)?)
}

impl Settings {
    pub fn path() -> PathBuf {
        home().join("config.json")
    }

    pub fn load() -> Res<Self> {
        let path = Self::path();
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        let bad = |e| {
            Problem(format!("The settings in {} cannot be read ({e}). Correct or delete the file.", path.display()))
        };
        let mut all: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&text).map_err(bad)?;
        all.retain(|_, v| !v.is_null());
        let out: Self = serde_json::from_value(all.into()).map_err(bad)?;
        out.at()?;
        Ok(out)
    }

    pub fn save(&self) -> Res<()> {
        let text = serde_json::to_string_pretty(self).map_err(|e| Problem(e.to_string()))?;
        write(&Self::path(), &(text + "\n"))
    }

    pub fn at(&self) -> Res<Stakes> {
        let all = STAKES.map(|s| s.name).join(", ");
        let found = STAKES.into_iter().find(|s| s.name.eq_ignore_ascii_case(&self.stakes));
        found.ok_or_else(|| Problem(format!("Offsuit has no {} table. Choose one of: {all}.", self.stakes)))
    }

    pub fn jev_wait(&self) -> Duration {
        Duration::from_millis(self.jev_wait_ms)
    }

    pub fn get(&self, name: &str) -> Option<String> {
        let on = |b: bool| if b { "on" } else { "off" }.to_string();
        let or_none = |v: &Option<String>| v.clone().unwrap_or_default();
        Some(match name {
            "stakes" => self.stakes.clone(),
            "hands" => self.hands.to_string(),
            "jev" => on(self.jev),
            "jev-wait-ms" => self.jev_wait_ms.to_string(),
            "jev-model" => self.jev_model.clone(),
            "key-command" => or_none(&self.key_command),
            "think-ms" => self.think_ms.to_string(),
            "threads" => self.threads.to_string(),
            "record" => or_none(&self.record),
            "model" => self.model.clone(),
            "sizing" => or_none(&self.sizing),
            "tables" => or_none(&self.tables),
            "ask-first" => on(self.ask_first),
            _ => return None,
        })
    }

    /// Changes one setting, or explains why it cannot have that value. An empty value goes back to the normal one.
    pub fn set(&mut self, name: &str, value: &str) -> Res<()> {
        let value = value.trim();
        if value.is_empty() {
            let normal = Self::default().get(name).unwrap_or_default();
            if !normal.is_empty() {
                return self.set(name, &normal);
            }
        }
        let optional = |v: &str| (!v.is_empty()).then(|| v.to_string());
        let path = |v: &str| -> Res<Option<String>> {
            Ok(if v.is_empty() { None } else { Some(full_path(v)?.display().to_string()) })
        };
        match name {
            "stakes" => {
                let fresh = Self { stakes: value.to_string(), ..self.clone() };
                self.stakes = fresh.at()?.name.to_string();
            }
            "hands" => self.hands = number(value, 1, 500)?,
            "jev" => self.jev = on_off(value)?,
            "jev-wait-ms" => self.jev_wait_ms = number(value, 0, 20_000)?,
            "jev-model" => self.jev_model = value.to_string(),
            "key-command" => self.key_command = optional(value),
            "think-ms" => self.think_ms = number(value, 100, 60_000)?,
            "threads" => self.threads = number(value, 1, 256)?,
            "record" => self.record = path(value)?,
            "model" if crate::install::find(value).is_some() => self.model = value.to_string(),
            "model" if value.ends_with(".plcp") => self.model = path(value)?.unwrap_or_default(),
            "model" => return Err(problem("It must be one of the known models or a .plcp file.")),
            "sizing" if value.is_empty() || ["local", "medium", "paper"].contains(&value) => {
                self.sizing = optional(value);
            }
            "sizing" => return Err(problem("It must be local, medium or paper.")),
            "tables" => self.tables = path(value)?,
            "ask-first" => self.ask_first = on_off(value)?,
            _ => {
                let all = SETTINGS.map(|s| s.name).join(", ");
                return Err(Problem(format!("There is no setting called {name}. There are: {all}.")));
            }
        }
        Ok(())
    }
}
