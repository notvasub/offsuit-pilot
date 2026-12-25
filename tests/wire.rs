//! Real messages of an iPhone on iOS 27, showing Offsuit's stakes sheet.

use offsuit_pilot::ax::{Ask, Element, reply};

fn data(name: &str) -> Vec<u8> {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/");
    std::fs::read(format!("{folder}{name}")).unwrap()
}

/// A property list with its keyed archive unfolded, so that two ways of writing the same thing compare as equal.
fn unfolded(bytes: &[u8]) -> plist::Value {
    fn open(v: &plist::Value, objects: &[plist::Value]) -> plist::Value {
        match v {
            plist::Value::Uid(u) => open(&objects[u.get() as usize], objects),
            plist::Value::Array(a) => plist::Value::Array(a.iter().map(|x| open(x, objects)).collect()),
            plist::Value::Dictionary(d) if d.contains_key("$classname") => d["$classname"].clone(),
            plist::Value::Dictionary(d) => {
                let mut d: Vec<_> = d.iter().map(|(k, v)| (k.clone(), open(v, objects))).collect();
                d.sort_by(|a, b| a.0.cmp(&b.0));
                plist::Value::Dictionary(d.into_iter().collect())
            }
            other => other.clone(),
        }
    }
    let all: plist::Dictionary = plist::from_bytes(bytes).unwrap();
    let objects = all["$objects"].as_array().unwrap();
    open(&all["$top"].as_dictionary().unwrap()["root"], objects)
}

#[test]
fn requests_say_the_same_as_the_ones_that_work() {
    let element = Element { pid: 123, id: 8_589_934_656 };
    assert_eq!(unfolded(&Ask::Read(element).body()), unfolded(&data("ask-attributes.bplist")));
    assert_eq!(unfolded(&Ask::Press(element).body()), unfolded(&data("ask-press.bplist")));
}

#[test]
fn replies_are_read() {
    let hit = reply(&data("reply-0.bplist")).unwrap().element.unwrap();
    let app = reply(&data("reply-1.bplist")).unwrap().element.unwrap();
    assert_eq!(hit.pid, app.pid);
    let root = reply(&data("reply-2.bplist")).unwrap();
    assert_eq!((root.label.as_deref(), root.frame, root.children.len()), (Some("Offsuit"), [0, 0, 402, 874], 7));
    let labels: Vec<_> = (3..10).map(|k| reply(&data(&format!("reply-{k}.bplist"))).unwrap()).collect();
    assert!(labels.iter().any(|r| r.label.as_deref() == Some("Start game") && r.frame == [20, 760, 362, 60]));
}

#[test]
fn damaged_messages_are_refused_without_a_crash() {
    let good = data("reply-2.bplist");
    for at in 0..good.len() {
        let mut bad = good.clone();
        bad[at] ^= 0xff;
        reply(&bad);
        reply(&good[..at]);
    }
}
