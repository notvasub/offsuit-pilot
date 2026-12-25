//! Reads playing cards from a screenshot of Offsuit's table.
//!
//! Offsuit's cards have no accessibility labels, but they are always in the same places and always drawn the same way.
//! So there is no need for text recognition: a rank is compared with stored shapes, and a suit is told by its colour
//! and outline. The spots were measured on a 1206 x 2622 screen (402 x 874 points).

use crate::problem::{Problem, Res, problem};

pub const WIDTH: usize = 1206;
pub const HEIGHT: usize = 2622;
/// Left, top, right and bottom of each card.
const HOLE: [[usize; 4]; 2] = [[65, 2027, 275, 2455], [295, 2027, 598, 2455]];
const BOARD: [[usize; 4]; 5] = [
    [65, 1111, 269, 1404],
    [281, 1111, 484, 1404],
    [497, 1111, 700, 1404],
    [712, 1111, 916, 1404],
    [928, 1111, 1132, 1404],
];
const SHAPE: (usize, usize) = (24, 32);
const GLYPH: usize = 1 + 4 + SHAPE.0 * SHAPE.1;
/// Each stored shape: the rank's letter, width divided by height, and the shape itself.
static GLYPHS: &[u8] = include_bytes!("glyphs.bin");
const CLUB: [f64; 7] = [0.28, 0.41, 0.84, 0.93, 0.98, 1.0, 0.97];
const SPADE: [f64; 7] = [0.2, 0.32, 0.72, 0.8, 0.9, 0.96, 1.0];

/// A card such as "As". The rank is '?' when it cannot be read, for example while the card is still moving.
pub type Card = [u8; 2];

pub fn name(card: Card) -> String {
    card.iter().map(|b| *b as char).collect()
}

#[derive(Debug, PartialEq)]
pub struct Table {
    /// `None` where there is no card.
    pub hole: [Option<Card>; 2],
    pub board: Vec<Card>,
}

impl Table {
    /// My cards and the board, if every one of them could be read.
    pub fn complete(&self) -> Option<([Card; 2], &[Card])> {
        let hole = [self.hole[0]?, self.hole[1]?];
        let all: Vec<Card> = hole.iter().chain(&self.board).copied().collect();
        let fine = all.iter().enumerate().all(|(k, c)| c[0] != b'?' && !all[..k].contains(c));
        fine.then_some((hole, &self.board))
    }
}

struct Picture {
    pixels: Vec<u8>,
    channels: usize,
}

/// Decodes only as far down as there are cards.
fn decode(bytes: &[u8]) -> Res<Picture> {
    let broken = |_| problem("The phone sent a picture that cannot be read.");
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    decoder.ignore_checksums(true);
    let mut reader = decoder.read_info().map_err(broken)?;
    let (width, height) = reader.info().size();
    if (width as usize, height as usize) != (WIDTH, HEIGHT) {
        let supported = format!("{WIDTH} x {HEIGHT}");
        return Err(Problem(format!(
            "This iPhone's screen is {width} x {height}. Only {supported} is supported for now."
        )));
    }
    let channels = reader.output_color_type().0.samples();
    if channels < 3 {
        return Err(problem("The phone sent a picture without colours."));
    }
    let bottom = HOLE[0][3];
    let mut pixels = Vec::with_capacity(bottom * WIDTH * channels);
    for _ in 0..bottom {
        let row = reader.next_row().map_err(broken)?.ok_or_else(|| problem("The phone sent half a picture."))?;
        pixels.extend_from_slice(row.data());
    }
    Ok(Picture { pixels, channels })
}

pub fn table(png: &[u8]) -> Res<Table> {
    let picture = decode(png)?;
    let hole = HOLE.map(|b| card(&picture, b));
    let board = BOARD.iter().filter_map(|b| card(&picture, *b)).collect();
    Ok(Table { hole, board })
}

/// A cut-out piece of a card: which pixels are ink, and their colours.
struct Piece {
    width: usize,
    height: usize,
    ink: Vec<bool>,
    colour: Vec<[u8; 3]>,
}

impl Piece {
    fn row(&self, y: usize) -> &[bool] {
        &self.ink[y * self.width..(y + 1) * self.width]
    }

    /// How much of a row is ink.
    fn filled(&self, y: usize) -> f64 {
        self.row(y).iter().filter(|i| **i).count() as f64 / self.width as f64
    }

    fn cut(&self, top: usize, bottom: usize) -> Piece {
        let used = |x: &usize| (top..bottom).any(|y| self.row(y)[*x]);
        let left = (0..self.width).find(used).unwrap_or(0);
        let right = (0..self.width).rev().find(used).unwrap_or(0) + 1;
        let mut out = Piece { width: right - left, height: bottom - top, ink: vec![], colour: vec![] };
        for y in top..bottom {
            let row = y * self.width;
            out.ink.extend_from_slice(&self.ink[row + left..row + right]);
            out.colour.extend_from_slice(&self.colour[row + left..row + right]);
        }
        out
    }
}

fn card(picture: &Picture, [left, top, right, bottom]: [usize; 4]) -> Option<Card> {
    let (width, height) = (right - left, bottom - top);
    let mut area =
        Piece { width, height, ink: Vec::with_capacity(width * height), colour: Vec::with_capacity(width * height) };
    let mut white = 0;
    for y in top..bottom {
        let row = &picture.pixels[(y * WIDTH + left) * picture.channels..(y * WIDTH + right) * picture.channels];
        for p in row.chunks_exact(picture.channels) {
            let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
            let light = r + g + b;
            white += (light > 235 * 3) as usize;
            area.ink.push(light < 140 * 3 || r.max(g).max(b) - r.min(g).min(b) > 70);
            area.colour.push([p[0], p[1], p[2]]);
        }
    }
    if (white as f64) < 0.4 * (width * height) as f64 {
        return None; // no white card here
    }
    // Rows with ink, in groups with more than 12 empty rows between them. A card has a rank and a suit; the rest is
    // rounded corners. A card back is one long group of stripes.
    let mut groups: Vec<(usize, usize, usize)> = vec![];
    for y in (0..height).filter(|y| area.row(*y).iter().filter(|i| **i).count() > 1) {
        match groups.last_mut() {
            Some(g) if y - g.1 <= 12 => (g.1, g.2) = (y, g.2 + 1),
            _ => groups.push((y, y, 1)),
        }
    }
    groups.retain(|g| g.2 > 20 && g.0 > 3 && g.1 < height - 4);
    let [a, b] = groups[..] else { return None };
    Some([rank(&area.cut(a.0, a.1 + 1)), suit(&area.cut(b.0, b.1 + 1))])
}

/// Shrinks a shape smoothly (bicubic, the way the stored shapes were made).
fn shrink(piece: &Piece) -> Vec<f32> {
    fn weights(from: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
        let scale = from as f64 / to as f64;
        let wide = scale.max(1.0);
        let cubic = |x: f64| {
            let (x, a) = (x.abs(), -0.5);
            if x < 1.0 {
                ((a + 2.0) * x - (a + 3.0)) * x * x + 1.0
            } else if x < 2.0 {
                (((x - 5.0) * x + 8.0) * x - 4.0) * a
            } else {
                0.0
            }
        };
        (0..to)
            .map(|k| {
                let centre = (k as f64 + 0.5) * scale;
                let first = (centre - 2.0 * wide + 0.5).max(0.0) as usize;
                let last = ((centre + 2.0 * wide + 0.5) as usize).min(from);
                let w: Vec<f64> = (first..last).map(|x| cubic((x as f64 + 0.5 - centre) / wide)).collect();
                let sum: f64 = w.iter().sum();
                (first, w.iter().map(|v| (v / sum) as f32).collect())
            })
            .collect()
    }
    let across = weights(piece.width, SHAPE.0);
    let down = weights(piece.height, SHAPE.1);
    let mut lines = Vec::with_capacity(piece.height * SHAPE.0);
    for y in 0..piece.height {
        let row = piece.row(y);
        for (first, w) in &across {
            let sum: f32 = w.iter().zip(&row[*first..]).map(|(w, ink)| w * *ink as u8 as f32).sum();
            lines.push(sum.clamp(0.0, 1.0));
        }
    }
    let mut out = Vec::with_capacity(SHAPE.0 * SHAPE.1);
    for (first, w) in &down {
        for x in 0..SHAPE.0 {
            let sum: f32 = w.iter().enumerate().map(|(k, w)| w * lines[(first + k) * SHAPE.0 + x]).sum();
            out.push(sum.clamp(0.0, 1.0));
        }
    }
    out
}

fn rank(piece: &Piece) -> u8 {
    let small = shrink(piece);
    let ratio = piece.width as f32 / piece.height as f32;
    let distance = |g: &[u8]| {
        let stored = f32::from_le_bytes([g[1], g[2], g[3], g[4]]);
        let apart: f32 = small.iter().zip(&g[5..]).map(|(a, b)| (a - *b as f32 / 255.0).abs()).sum();
        apart / small.len() as f32 + (ratio - stored).abs()
    };
    let all = GLYPHS.as_chunks::<GLYPH>().0.iter().map(|g| (distance(g), g[0]));
    let Some((apart, best)) = all.min_by(|a, b| a.0.total_cmp(&b.0)) else { return b'?' };
    if apart >= 0.06 {
        return b'?';
    }
    if best == b'6' || best == b'9' {
        // The same shape upside down: the loop, where a row crosses ink twice, sits low in a six.
        let crossings = |y: &usize| {
            let row = piece.row(*y);
            (0..row.len()).filter(|x| row[*x] && (*x == 0 || !row[*x - 1])).count()
        };
        let twice: Vec<usize> = (0..piece.height).filter(|y| crossings(y) == 2).collect();
        let middle = twice.iter().sum::<usize>() as f64 / twice.len().max(1) as f64;
        return if middle > piece.height as f64 / 2.0 { b'6' } else { b'9' };
    }
    best
}

fn suit(piece: &Piece) -> u8 {
    let mut sum = [0f64; 3];
    let mut count = 0.0;
    for (_, colour) in piece.ink.iter().zip(&piece.colour).filter(|p| *p.0) {
        count += 1.0;
        for (s, c) in sum.iter_mut().zip(colour) {
            *s += *c as f64;
        }
    }
    let [red, green, blue] = sum.map(|s| s / count);
    if blue > red + 40.0 {
        return b'd';
    }
    if green > red + 40.0 {
        return b'c';
    }
    let row_at = |share: f64| (piece.height as f64 * share) as usize;
    if red > blue + 60.0 {
        // A heart starts wide, a diamond starts with a point.
        return if piece.filled(row_at(0.08).max(1)) > 0.35 { b'h' } else { b'd' };
    }
    let widths = [0.05, 0.1, 0.35, 0.4, 0.45, 0.5, 0.6].map(|share| piece.filled(row_at(share)));
    let far = |model: [f64; 7]| -> f64 { widths.iter().zip(model).map(|(a, b)| (a - b).abs()).sum() };
    if far(CLUB) < far(SPADE) { b'c' } else { b's' }
}
