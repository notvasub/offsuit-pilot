//! The installer against a small web server that keeps hanging up, and the join of the model's parts.

use offsuit_pilot::install::{Model, model, sha256};
use offsuit_pilot::problem::Res;
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const PIECE: usize = 40_000;

/// Serves these files, but never more than one piece at a time, so that the rest has to be asked for again.
fn serve(files: HashMap<String, Vec<u8>>) -> String {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", server.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in server.incoming() {
            let mut stream = stream.unwrap();
            let lines: Vec<String> =
                BufReader::new(&stream).lines().map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
            let Some(name) = lines.first().and_then(|l| l.split(['/', ' ']).nth(2)) else { continue };
            let range = lines.iter().find_map(|l| l.to_lowercase().strip_prefix("range: bytes=").map(str::to_string));
            let start: usize = range.and_then(|r| r.trim_end_matches('-').parse().ok()).unwrap_or(0);
            let data = &files[name];
            let _ = if start >= data.len() {
                write!(stream, "HTTP/1.1 416 No\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            } else {
                let code = if start > 0 { "206 Partial Content" } else { "200 OK" };
                let left = data.len() - start;
                write!(stream, "HTTP/1.1 {code}\r\nContent-Length: {left}\r\nConnection: close\r\n\r\n")
                    .and_then(|()| stream.write_all(&data[start..data.len().min(start + PIECE)]))
            };
        }
    });
    url
}

fn digest(data: &[u8]) -> &'static str {
    static COUNT: AtomicUsize = AtomicUsize::new(0); // the tests run at the same time
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("offsuit-pilot-{}-{count}.data", std::process::id()));
    fs::write(&path, data).unwrap();
    let sha = sha256(&path, "", &|_, _, _| {}).unwrap();
    fs::remove_file(path).unwrap();
    sha.leak()
}

struct Place {
    folder: PathBuf,
    model: Model,
    url: String,
}

const FIRST: usize = 90_000;
const SECOND: usize = 30_000;

/// A model in two parts. `sent` is what the server has as the second one.
fn place(name: &str, sent: &[u8]) -> Place {
    let folder = std::env::temp_dir().join(format!("offsuit-pilot-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let (first, second) = (vec![b'a'; FIRST], vec![b'b'; SECOND]);
    let whole = [first.clone(), second.clone()].concat();
    let parts: &'static [&'static str] = vec![digest(&first), digest(&second)].leak();
    let model =
        Model { name: "test", file: "m.plcp", sizing: "local", size: 1.2e5, sha: digest(&whole), parts, repo: "" };
    let files = [("m.plcp.part-00".to_string(), first), ("m.plcp.part-01".to_string(), sent.to_vec())];
    Place { folder, model, url: serve(files.into()) }
}

impl Place {
    fn install(&self) -> Res<()> {
        model(&self.model, &self.folder, &self.url, &|_, _, _| {})
    }
    fn whole(&self) -> Option<Vec<u8>> {
        fs::read(self.folder.join("m.plcp")).ok()
    }
    fn left(&self) -> usize {
        fs::read_dir(&self.folder).unwrap().count()
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn right(data: &[u8]) -> bool {
    data.len() == FIRST + SECOND && data[..FIRST].iter().all(|b| *b == b'a') && data[FIRST..].iter().all(|b| *b == b'b')
}

#[test]
fn the_model_is_downloaded_and_joined() {
    let place = place("joined", &[b'b'; SECOND]);
    place.install().unwrap();
    assert!(right(&place.whole().unwrap()));
    assert_eq!(place.left(), 1, "something was left behind");
}

#[test]
fn an_interrupted_join_is_repeated() {
    let place = place("interrupted", &[b'b'; SECOND]);
    let write = |name: &str, data: Vec<u8>| fs::write(place.folder.join(name), data).unwrap();
    write("m.plcp.joining", [vec![b'a'; FIRST], vec![b'b'; 7]].concat()); // stopped after seven bytes
    write("m.plcp.part-01", vec![b'b'; SECOND]);
    write("m.plcp.joined", format!("1 {FIRST}").into_bytes());
    place.install().unwrap();
    assert!(right(&place.whole().unwrap()));
}

#[test]
fn a_damaged_download_is_thrown_away() {
    let place = place("damaged", &[b'x'; SECOND]);
    assert!(place.install().is_err());
    assert!(place.whole().is_none() && !Path::new(&place.folder.join("m.plcp.part-01")).exists());
}
