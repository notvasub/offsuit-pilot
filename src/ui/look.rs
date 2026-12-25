//! Colors: a card table at night.

use opentui::prelude::{Color, Theme};

pub const NIGHT: Color = Color::hex(0x0e1411);
pub const TEXT: Color = Color::hex(0xe9ece6);
pub const MUTED: Color = Color::hex(0x8b9a90);
pub const LINE: Color = Color::hex(0x2c3b33);
pub const AMBER: Color = Color::hex(0xf2b84b);
pub const GOOD: Color = Color::hex(0x7fd6a0);
pub const BAD: Color = Color::hex(0xf07a6a);
pub const BAR: Color = Color::hex(0x4f6a5b);
pub const TRACK: Color = Color::hex(0x1b2520);

pub const FELT: Color = Color::hex(0x14532f);
pub const FELT_DARK: Color = Color::hex(0x104427);
pub const FELT_TEXT: Color = Color::hex(0xa9cdb6);
pub const FELT_DIM: Color = Color::hex(0x5f9276);
pub const CHALK: Color = Color::hex(0xf4f7f1);
pub const PAPER: Color = Color::hex(0xf7f3e8);
pub const BLACK_SUIT: Color = Color::hex(0x1d2430);
pub const RED_SUIT: Color = Color::hex(0xc22f35);
pub const RED_TEXT: Color = Color::hex(0xf07a6a);
pub const BACK: Color = Color::hex(0x24407a);
pub const BACK_LINES: Color = Color::hex(0x4a6bb0);

pub fn theme() -> Theme {
    Theme {
        background: NIGHT,
        surface: TRACK,
        foreground: TEXT,
        muted: MUTED,
        accent: AMBER,
        border: LINE,
        focus: AMBER,
        highlight_bg: Color::hex(0x24332b),
        highlight_fg: CHALK,
        input_bg: TRACK,
        input_focused_bg: Color::hex(0x24332b),
        cursor: AMBER,
        success: GOOD,
        warning: AMBER,
        error: BAD,
        ..Theme::dark()
    }
}
