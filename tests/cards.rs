//! Real screenshots. The right answer is in the file name: hole cards, then the board.

use offsuit_pilot::cards::{name, table};
use std::path::PathBuf;

fn screens() -> Vec<PathBuf> {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()).collect()
}

#[test]
fn cards_are_read() {
    let screens = screens();
    assert_eq!(screens.len(), 8);
    for path in screens {
        let seen = table(&std::fs::read(&path).unwrap()).unwrap();
        let names = |cards: &[_]| cards.iter().map(|c| name(*c)).collect::<Vec<_>>().join("-");
        let (hole, board) = seen.complete().expect("every card is there");
        let board = if board.is_empty() { String::new() } else { format!("_{}", names(board)) };
        assert_eq!(names(&hole) + &board, path.file_stem().unwrap().to_str().unwrap());
    }
}

#[test]
fn another_screen_size_and_half_a_picture_are_refused() {
    let mut other = vec![];
    let mut encoder = png::Encoder::new(&mut other, 1170, 2532);
    encoder.set_color(png::ColorType::Rgb);
    encoder.write_header().unwrap().write_image_data(&vec![0; 1170 * 2532 * 3]).unwrap();
    assert!(table(&other).unwrap_err().0.contains("1170 x 2532"));
    let good = std::fs::read(&screens()[0]).unwrap();
    assert!(table(&good[..good.len() / 2]).is_err());
    assert!(table(b"").is_err());
}
