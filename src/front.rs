//! What the longer jobs need from whatever is in front of the user: the interface or a plain terminal.

use std::io::{IsTerminal, Write};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

pub trait Front: Sync {
    /// Something is done, or needs to be known.
    fn say(&self, text: &str);
    fn progress(&self, title: &str, done: u64, total: u64);
    /// Asks a yes or no question and waits for the answer.
    fn ask(&self, question: &str, normal: bool) -> bool;
}

pub fn size(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => format!("{} kB", bytes / 1000),
        1_000_000..1_000_000_000 => format!("{:.0} MB", bytes as f64 / 1e6),
        _ => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}

/// Whether a question is waiting for an answer in the terminal.
pub static ASKING: AtomicBool = AtomicBool::new(false);

/// Lines of text, and a progress line that is written over.
pub struct Terminal {
    pub yes: bool,
    drawn: Mutex<Option<Instant>>,
}

impl Terminal {
    pub fn new(yes: bool) -> Self {
        Self { yes, drawn: Mutex::new(None) }
    }
}

impl Front for Terminal {
    fn say(&self, text: &str) {
        println!("✓ {text}");
    }

    fn progress(&self, title: &str, done: u64, total: u64) {
        let mut drawn = self.drawn.lock().unwrap_or_else(|e| e.into_inner());
        let end = done >= total;
        if !std::io::stderr().is_terminal() || (!end && drawn.is_some_and(|d| d.elapsed().as_millis() < 100)) {
            return;
        }
        *drawn = Some(Instant::now());
        let share = if total == 0 { 1.0 } else { done as f64 / total as f64 };
        let filled = (share * 30.0) as usize;
        let bar = "━".repeat(filled) + &"╌".repeat(30 - filled);
        let numbers = format!("{} of {}", size(done), size(total));
        eprint!("\r\x1b[2K  {bar} {:>3.0}%  {title}, {numbers}", share * 100.0);
        if end {
            eprint!("\r\x1b[2K");
        }
        let _ = std::io::stderr().flush();
    }

    fn ask(&self, question: &str, normal: bool) -> bool {
        if self.yes {
            return true;
        }
        if !std::io::stdin().is_terminal() {
            println!("{question} There is nobody to answer. Use --yes to agree.");
            return false;
        }
        ASKING.store(true, Ordering::Relaxed);
        print!("{question} {} ", if normal { "[Y/n]" } else { "[y/N]" });
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        let read = std::io::stdin().read_line(&mut line).unwrap_or(0);
        ASKING.store(false, Ordering::Relaxed);
        if read == 0 {
            return false; // the input has ended
        }
        match line.trim().to_lowercase().as_str() {
            "" => normal,
            answer => answer == "y" || answer == "yes",
        }
    }
}
