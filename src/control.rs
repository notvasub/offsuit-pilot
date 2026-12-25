//! Choosing which control to touch for a decision that has already been made.
//!
//! The rules here always know the right control. With an OpenCode Go key, the small Jev model picks one as well, from
//! the same list. Its pick is timed and compared, and a wrong one is reported but never touched.

use crate::config::Settings;
use crate::problem::{Problem, Res, problem};
use serde_json::{Value, json};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const URL: &str = "https://opencode.ai/inference/go/systemone/v1/systemone";

/// A control as it is described to Jev, by its number.
pub type Controls = Vec<String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal {
    Fold,
    Check,
    Call,
    Raise(i64),
}

impl Goal {
    pub fn text(self) -> String {
        match self {
            Goal::Fold => "Fold this hand".into(),
            Goal::Check => "Check".into(),
            Goal::Call => "Call the bet".into(),
            Goal::Raise(to) => format!("Raise to {to} chips in total"),
        }
    }
}

/// The table's controls when it is my turn. `least` is what the raise button says, if it has been read.
pub fn controls(price: i64, least: Option<i64>, raising: bool) -> Controls {
    let least = least.map_or("the minimum".to_string(), |n| n.to_string());
    vec![
        if price > 0 { format!("Button: Call {price}") } else { "Button: Check".into() },
        format!("Button: {} {least} exactly", if raising { "Raise to" } else { "Bet" }),
        format!("Button: open the bet size menu, to raise or bet any amount other than {least}"),
        "Your two cards: swipe up to fold".into(),
        "Your picture: shows the odds".into(),
    ]
}

/// The controls of the open bet size menu.
pub fn sizes(shown: i64, to: i64) -> Controls {
    vec![
        format!("Button: confirm the amount shown now, {shown}"),
        format!("Slider: drag until it shows {to}"),
        "Button: set the amount to half the pot".into(),
        "Button: set the amount to the whole pot".into(),
        "Button: close the bet size menu".into(),
    ]
}

/// The OpenCode key: from the environment, from the command in the settings, or from OpenCode if you are signed in
/// there. It is only sent to OpenCode, and never stored or shown.
pub fn key(settings: &Settings) -> Res<Option<String>> {
    if let Some(key) = std::env::var("OPENCODE_API_KEY").ok().filter(|k| !k.trim().is_empty()) {
        return Ok(Some(key.trim().to_string()));
    }
    let Some(command) = &settings.key_command else { return Ok(signed_in()) };
    let out = Command::new("sh").args(["-c", command]).stderr(Stdio::null()).output()?;
    let key = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || key.is_empty() || key.contains(char::is_whitespace) {
        return Err(problem("The command in the setting key-command did not print a key."));
    }
    Ok(Some(key))
}

/// The key of the active OpenCode Go account, if OpenCode is installed.
fn signed_in() -> Option<String> {
    let out = Command::new("opencode").args(["auth", "export"]).stdin(Stdio::null()).stderr(Stdio::null()).output();
    let saved: Vec<Value> = serde_json::from_slice(&out.ok()?.stdout).ok()?;
    let account = saved.iter().find(|a| a["integrationID"] == "opencode-go" && a["active"] == true)?;
    account["value"]["key"].as_str().map(str::to_string)
}

pub struct Jev {
    pub url: String,
    agent: ureq::Agent,
    key: String,
    model: String,
}

impl Jev {
    pub fn new(key: String, model: String) -> Self {
        // Connections stay open, which saves the handshake on every question.
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(20))
            .max_idle_connections_per_host(8)
            .user_agent("offsuit-pilot")
            .build();
        Self { url: URL.to_string(), agent, key, model }
    }

    /// The number of the control that Jev picks, from 1, and the milliseconds it took. Blocks.
    pub fn pick(&self, want: &str, listed: &Controls) -> Res<(usize, u64)> {
        let criteria: serde_json::Map<String, Value> =
            listed.iter().enumerate().map(|(k, text)| ((k + 1).to_string(), json!(text))).collect();
        let question = "Which listed control should be touched next to reach the goal exactly?";
        let body = json!({
            "model": self.model,
            "state": {"goal": want, "app": "Offsuit poker", "screen": listed},
            "questions": {"target": {"type": "choice", "instructions": question, "criteria": criteria}},
        });
        let start = Instant::now();
        let reply = self.agent.post(&self.url).set("Authorization", &format!("Bearer {}", self.key)).send_json(body);
        let reply: Value = match reply {
            Ok(reply) => reply.into_json()?,
            Err(ureq::Error::Status(code, _)) => return Err(Problem(format!("error {code}"))),
            Err(ureq::Error::Transport(e)) => return Err(Problem(e.kind().to_string())),
        };
        let choice = reply["answers"]["target"]["choice"].as_str().and_then(|c| c.parse().ok());
        Ok((choice.ok_or_else(|| problem("no choice"))?, start.elapsed().as_millis() as u64))
    }
}
