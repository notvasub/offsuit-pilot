//! Plain lines of text, for when the output is not a terminal or somebody prefers it.

use crate::config::chips;
use crate::events::Event;
use crate::words;

pub fn line(event: &Event) -> Option<String> {
    Some(match event {
        Event::HandStart { hand, stack, .. } => format!("Hand {hand}, {} chips", chips(*stack)),
        Event::Cards { hole, board } if board.is_empty() => format!("  Cards: {}", words::cards(hole)),
        Event::Cards { hole, board } => format!("  Cards: {}, board: {}", words::cards(hole), words::cards(board)),
        Event::Acted(turn) => {
            let ready =
                if turn.ahead { "ready before the turn".into() } else { format!("{} ms to decide", turn.model_ms) };
            let jev = words::jev(turn).map(|j| format!("; {j}")).unwrap_or_default();
            format!(
                "  {} ({}, {ready}, {} ms to the touch{jev})",
                words::did(turn),
                words::by(turn.by),
                turn.turn_to_touch_ms
            )
        }
        Event::HandEnd { start, end, .. } => format!("  {} chips", words::change(end - start)),
        Event::Note { text } | Event::Status { text } => text.clone(),
        Event::Lost { .. } | Event::Table(_) | Event::Recording { .. } => return None,
    })
}
