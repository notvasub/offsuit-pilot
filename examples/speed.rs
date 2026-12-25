//! How long the phone takes to answer: `cargo run --release --example speed`. Only looks, touches nothing.

use offsuit_pilot::phone::{Link, Phone, Screen};
use std::time::Instant;

#[tokio::main]
async fn main() {
    let start = Instant::now();
    let mut link = Link::open().await.unwrap();
    println!("link {} ms", start.elapsed().as_millis());
    let mut camera = link.camera().await.unwrap();
    let mut phone = Phone::open(link).await.unwrap();
    println!("ready {} ms", start.elapsed().as_millis());
    for node in phone.read().await.unwrap() {
        println!("  {:?} {:?}", node.label, node.frame);
    }
    let mut reads = vec![];
    for _ in 0..100 {
        let start = Instant::now();
        phone.read().await.unwrap();
        reads.push(start.elapsed().as_secs_f64() * 1e3);
    }
    reads.sort_by(f64::total_cmp);
    println!("read: median {:.1} ms, fastest {:.1}, slowest tenth {:.1}", reads[50], reads[0], reads[90]);
    let mut looks = vec![];
    for _ in 0..10 {
        let start = Instant::now();
        camera.look().await.unwrap();
        looks.push(start.elapsed().as_secs_f64() * 1e3);
    }
    looks.sort_by(f64::total_cmp);
    println!("picture: median {:.0} ms", looks[5]);
}
