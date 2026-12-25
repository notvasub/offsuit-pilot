//! A fast accessibility reader for a real iPhone on iOS 27, over USB. Installs no app on the phone.
//!
//! The usual way is to subscribe to `remoteAXService` and wait 1 to 2.5 s for the phone to push a whole tree. This one
//! keeps the connection open and asks for just what is needed. After the first reading it knows which elements to
//! expect, so it asks about all of them in one go: one trip to the phone instead of four.
//!
//! The request formats were checked against macOS's own AXPTranslatorRequest class and AXe's protocol notes (MIT).

use crate::bplist::{Archive, Item, Writer, archive};
use idevice::ReadWrite;
use std::collections::HashMap;
use std::io;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt, WriteHalf};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

pub const SERVICE: &str = "com.apple.accessibility.axAuditDaemon.remoteAXService";
const LABEL: u64 = 3;
const CHILDREN: u64 = 9;
const FRAME: u64 = 21;
const APPLICATION: u64 = 41;
const PRESS: u64 = 5;

/// An element on the phone's screen. Only the phone knows what the number means.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Element {
    pub pid: i64,
    pub id: i64,
}

#[derive(Clone, Copy)]
pub enum Ask {
    /// What is under a point?
    At(i32, i32),
    /// Which app does this element belong to?
    App(Element),
    Read(Element),
    Press(Element),
}

impl Ask {
    /// The request as a keyed archive of an AXPTranslatorRequest.
    pub fn body(self) -> Vec<u8> {
        let mut w = Writer::new();
        let (kind, element, attribute, action) = match self {
            Ask::At(..) => (6, None, 0, 0),
            Ask::App(e) => (2, Some(e), APPLICATION, 0),
            Ask::Read(e) => (5, Some(e), 0, 0),
            Ask::Press(e) => (7, Some(e), 0, PRESS),
        };
        // Entry 0 is nil, 1 the request, 2 its class, 3 to 5 the element, and the parameters come after that.
        let class_name = w.text("$classname");
        let class_list = w.text("$classes");
        let base = w.text("NSObject");
        let class = |w: &mut Writer, name: &str| {
            let name = w.text(name);
            let list = w.array(&[name, base]);
            w.dict(&[(class_name, name), (class_list, list)])
        };
        let null = w.text("$null");
        let request_class = class(&mut w, "AXPTranslatorRequest");
        let mut objects = vec![null, 0, request_class];
        let mut add = |id| {
            objects.push(id);
            (objects.len() - 1) as u8
        };
        let key = w.text("$class");
        let nil = w.uid(0);
        let mut element_uid = nil;
        if let Some(e) = element {
            let c = class(&mut w, "AXPTranslationObject");
            let c = add(c);
            let n = w.int(e.id as u64);
            let n = add(n);
            let (c, n, no, pid) = (w.uid(c), w.uid(n), w.bool(false), w.int(e.pid as u64));
            let names = ["bridgeDelegateToken", "rawElementData", "didPopuldateAppInfo", "isApplicationElement"];
            let names = names.map(|name| w.text(name));
            let (pid_key, id_key) = (w.text("pid"), w.text("objectID"));
            let object = w.dict(&[
                (key, c),
                (names[0], nil),
                (names[1], nil),
                (names[2], no),
                (names[3], no),
                (pid_key, pid),
                (id_key, n),
            ]);
            let uid = add(object);
            element_uid = w.uid(uid);
        }
        let mut parameters_uid = nil;
        if matches!(self, Ask::At(..) | Ask::Read(_)) {
            let c = class(&mut w, "NSDictionary");
            let dictionary = add(c);
            let (keys, values) = (w.text("NS.keys"), w.text("NS.objects"));
            let mut pairs = vec![];
            if let Ask::At(x, y) = self {
                let c = class(&mut w, "NSValue");
                let c = add(c);
                let text = w.text(&format!("{{{x}, {y}}}"));
                let text = add(text);
                let (c, text, one) = (w.uid(c), w.uid(text), w.int(1));
                let (point, special) = (w.text("NS.pointval"), w.text("NS.special"));
                let value = w.dict(&[(key, c), (point, text), (special, one)]);
                for (name, value) in [("point", value), ("displayId", one)] {
                    let name = w.text(name);
                    let (name, value) = (add(name), add(value));
                    pairs.push((w.uid(name), w.uid(value)));
                }
            } else {
                let c = class(&mut w, "NSArray");
                let c = add(c);
                let numbers = [LABEL, FRAME, CHILDREN].map(|n| {
                    let n = w.int(n);
                    let n = add(n);
                    w.uid(n)
                });
                let (c, numbers) = (w.uid(c), w.array(&numbers));
                let list = w.dict(&[(key, c), (values, numbers)]);
                let name = w.text("attributes");
                let (name, list) = (add(name), add(list));
                pairs.push((w.uid(name), w.uid(list)));
            }
            let c = w.uid(dictionary);
            let k = w.array(&pairs.iter().map(|p| p.0).collect::<Vec<_>>());
            let v = w.array(&pairs.iter().map(|p| p.1).collect::<Vec<_>>());
            let parameters = w.dict(&[(key, c), (keys, k), (values, v)]);
            let uid = add(parameters);
            parameters_uid = w.uid(uid);
        }
        let names = ["requestType", "attributeType", "actionType", "clientType", "translation", "parameters"];
        let names = names.map(|name| w.text(name));
        let numbers = [kind, attribute, action, 2].map(|n| w.int(n));
        let c = w.uid(2);
        objects[1] = w.dict(&[
            (names[0], numbers[0]),
            (names[1], numbers[1]),
            (names[2], numbers[2]),
            (names[3], numbers[3]),
            (names[4], element_uid),
            (names[5], parameters_uid),
            (key, c),
        ]);
        archive(w, &objects)
    }
}

/// One element as it was read.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub element: Element,
    pub label: String,
    /// x, y, width and height in points.
    pub frame: [i32; 4],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reply {
    pub element: Option<Element>,
    pub label: Option<String>,
    pub frame: [i32; 4],
    pub children: Vec<Element>,
}

fn element(a: &Archive, item: Item) -> Option<Element> {
    match (a.field(item, "pid")?, a.field(item, "objectID")?) {
        (Item::Int(pid), Item::Int(id)) => Some(Element { pid, id }),
        _ => None,
    }
}

/// "{{0, 0}, {402, 874}}" as whole numbers.
fn numbers(text: &[u8]) -> [i32; 4] {
    let text = std::str::from_utf8(text).unwrap_or("");
    let mut found = text
        .split(|c: char| !(c.is_ascii_digit() || matches!(c, '-' | '.' | 'e')))
        .filter_map(|n| n.parse::<f64>().ok());
    [(); 4].map(|_| found.next().unwrap_or(0.0).round_ties_even() as i32)
}

/// Reads an answer. `None` for messages that are not an answer to a question, such as news that the screen changed.
pub fn reply(bytes: &[u8]) -> Option<Reply> {
    let Some(a) = Archive::open(bytes) else { return Some(Reply::default()) };
    let root = a.object(a.root)?;
    let kind = a.field(root, "associatedRequestType");
    let nonzero = |name| !matches!(a.field(root, name), None | Some(Item::Int(0) | Item::Bool(false)));
    if matches!(kind, None | Some(Item::Int(11))) || nonzero("notification") || nonzero("treeDump") {
        return None;
    }
    let mut out = Reply::default();
    let Some(result) = a.field(root, "resultData") else { return Some(out) };
    out.element = element(&a, result);
    for (k, v) in a.list(result, "NS.keys").zip(a.list_with_nil(result, "NS.objects")) {
        let (Item::Int(k), Some(v)) = (k, v) else { continue };
        match k as u64 {
            LABEL => out.label = a.string(v),
            FRAME => {
                if let Some(Item::Ascii(text)) = a.field(v, "NS.rectval") {
                    out.frame = numbers(text);
                }
            }
            CHILDREN => out.children = a.list(v, "NS.objects").filter_map(|c| element(&a, c)).collect(),
            _ => {}
        }
    }
    Some(out)
}

// ---------------------------------------------------------------- the message format around it (DTX)

const MAGIC: u32 = 0x1f3d_5b79;

/// Appends one message that calls a method with one argument on the phone's side.
pub fn message(out: &mut Vec<u8>, id: u32, selector: &str, argument: &[u8]) {
    let selector = {
        let mut w = Writer::new();
        let objects = [w.text("$null"), w.text(selector)];
        archive(w, &objects)
    };
    let list = 16 + 12 + argument.len(); // the list of arguments, with its own header
    let total = list + selector.len();
    let mut put = |numbers: &[u32]| numbers.iter().for_each(|n| out.extend(n.to_le_bytes()));
    put(&[MAGIC, 32, 1 << 16, (16 + total) as u32, id, 0, 0, 0]);
    put(&[2, list as u32, total as u32, 0]);
    put(&[0x1f0, 0, (list - 16) as u32, 0, 10, 2, argument.len() as u32]);
    out.extend(argument);
    out.extend(selector);
}

fn archived_data(body: &[u8]) -> Vec<u8> {
    let mut w = Writer::new();
    let objects = [w.text("$null"), w.data(body)];
    archive(w, &objects)
}

fn archived_true() -> Vec<u8> {
    let mut w = Writer::new();
    let objects = [w.text("$null"), w.bool(true)];
    archive(w, &objects)
}

fn word(b: &[u8], at: usize) -> usize {
    b.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

/// The first argument of an incoming method call, unpacked from its archive: the bytes of an accessibility answer.
fn first_argument(payload: &[u8]) -> Option<Vec<u8>> {
    let size = word(payload, 4);
    let mut rest = payload.get(16 + 16..16 + size)?;
    loop {
        match word(rest, 0) {
            10 => rest = rest.get(4..)?,
            3 => rest = rest.get(8..)?,
            4 | 6 | 9 => rest = rest.get(12..)?,
            _ if word(rest, 0) & 0xff == 2 => break,
            _ => return None,
        }
    }
    let a = Archive::open(rest.get(8..8 + word(rest, 4))?)?;
    match a.object(a.root)? {
        Item::Data(d) => Some(d.to_vec()),
        object => match a.field(object, "NS.data").or_else(|| a.field(object, "value"))? {
            Item::Data(d) => Some(d.to_vec()),
            _ => None,
        },
    }
}

#[derive(Debug)]
pub enum Trouble {
    /// The phone did not answer in time. The connection cannot be used any more.
    Lost,
    /// Nothing could be read, for example because the screen was changing.
    Nothing,
    Link(io::Error),
}

impl From<io::Error> for Trouble {
    fn from(e: io::Error) -> Self {
        Trouble::Link(e)
    }
}

type Stream = Box<dyn ReadWrite>;

/// One open connection. Never sends `clientNeedsAccessibility: NO`: others report that it stops the phone's daemon.
pub struct Connection {
    write: std::sync::Arc<tokio::sync::Mutex<WriteHalf<Stream>>>,
    answers: mpsc::UnboundedReceiver<Reply>,
    reader: JoinHandle<()>,
    next: u32,
    known: Vec<Element>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

impl Connection {
    pub async fn open(stream: Stream) -> io::Result<Self> {
        let (mut read, write) = tokio::io::split(stream);
        let write = std::sync::Arc::new(tokio::sync::Mutex::new(write));
        let (send, answers) = mpsc::unbounded_channel();
        let back = write.clone();
        let reader = tokio::spawn(async move {
            let mut whole = Vec::new();
            loop {
                let mut head = [0; 32];
                if read.read_exact(&mut head).await.is_err() || word(&head, 0) != MAGIC as usize {
                    return;
                }
                let (part, parts) = (word(&head, 8) & 0xffff, word(&head, 8) >> 16);
                if parts > 1 && part == 0 {
                    continue; // the first part of a long message is only a header
                }
                let (start, size) = (whole.len(), word(&head, 12));
                if size > 1 << 26 {
                    return;
                }
                whole.resize(start + size, 0);
                if read.read_exact(&mut whole[start..]).await.is_err() {
                    return;
                }
                if part + 1 < parts {
                    continue;
                }
                let payload = std::mem::take(&mut whole);
                if word(&head, 28) == 1 {
                    let mut ok = Vec::with_capacity(48);
                    for n in [MAGIC, 32, 1 << 16, 16, word(&head, 16) as u32, word(&head, 20) as u32 + 1, 0, 0] {
                        ok.extend(n.to_le_bytes());
                    }
                    ok.extend([0; 16]);
                    if back.lock().await.write_all(&ok).await.is_err() {
                        return;
                    }
                }
                if payload.first() == Some(&2)
                    && let Some(answer) = first_argument(&payload).as_deref().and_then(reply)
                    && send.send(answer).is_err()
                {
                    return;
                }
            }
        });
        let mut hello = Vec::new();
        let capabilities = {
            let mut w = Writer::new();
            let null = w.text("$null");
            let (class_name, class_list, base) = (w.text("$classname"), w.text("$classes"), w.text("NSObject"));
            let name = w.text("NSDictionary");
            let list = w.array(&[name, base]);
            let class = w.dict(&[(class_name, name), (class_list, list)]);
            let names = ["com.apple.private.DTXBlockCompression", "com.apple.private.DTXConnection"].map(|n| w.text(n));
            let versions = [0, 1].map(|n| w.int(n));
            let (c, k, v) = (w.text("$class"), w.text("NS.keys"), w.text("NS.objects"));
            let two = w.uid(2);
            let keys = [3, 4].map(|n| w.uid(n));
            let values = [5, 6].map(|n| w.uid(n));
            let (keys, values) = (w.array(&keys), w.array(&values));
            let object = w.dict(&[(c, two), (k, keys), (v, values)]);
            archive(w, &[null, object, class, names[0], names[1], versions[0], versions[1]])
        };
        message(&mut hello, 1, "_notifyOfPublishedCapabilities:", &capabilities);
        message(&mut hello, 2, "clientNeedsAccessibility:", &archived_true());
        write.lock().await.write_all(&hello).await?;
        Ok(Self { write, answers, reader, next: 3, known: vec![] })
    }

    /// Sends questions together. Answers do not say which question they belong to, so their order is the match.
    pub async fn ask(&mut self, questions: &[Ask], patience: Duration) -> Result<Vec<Reply>, Trouble> {
        let mut bytes = Vec::with_capacity(questions.len() * 1024);
        for q in questions {
            message(&mut bytes, self.next, "processDataFromHost:", &archived_data(&q.body()));
            self.next += 1;
        }
        self.write.lock().await.write_all(&bytes).await?;
        let mut out = Vec::with_capacity(questions.len());
        let all = async {
            while out.len() < questions.len() {
                match self.answers.recv().await {
                    Some(answer) => out.push(answer),
                    None => return false,
                }
            }
            true
        };
        match tokio::time::timeout(patience, all).await {
            Ok(true) => Ok(out),
            _ => Err(Trouble::Lost), // a late answer would be matched to the wrong question
        }
    }

    /// Everything on the screen, the app itself first.
    pub async fn tree(&mut self) -> Result<Vec<Node>, Trouble> {
        let patience = Duration::from_millis(700);
        // What was there last time is asked about together with "what is under the middle of the screen?". The app in
        // front is still the same one if that belongs to the same process.
        let mut questions = vec![Ask::At(201, 437)];
        questions.extend(self.known.iter().map(|e| Ask::Read(*e)));
        let mut answers = self.ask(&questions, patience).await?;
        let hit = answers[0].element.ok_or(Trouble::Nothing)?;
        let mut have: HashMap<Element, Reply> = HashMap::with_capacity(answers.len() * 2);
        let app = match self.known.first() {
            Some(app) if app.pid == hit.pid => {
                have.extend(self.known.iter().copied().zip(answers.drain(1..)));
                *app
            }
            _ => self.ask(&[Ask::App(hit)], patience).await?.remove(0).element.unwrap_or(hit),
        };
        let mut order = vec![app];
        let mut at = 0;
        while at < order.len() && order.len() < 400 {
            let new: Vec<Element> = order[at..].iter().copied().filter(|e| !have.contains_key(e)).collect();
            if !new.is_empty() {
                let asks: Vec<Ask> = new.iter().map(|e| Ask::Read(*e)).collect();
                let answers = self.ask(&asks, patience).await?;
                have.extend(new.into_iter().zip(answers));
            }
            let level = order.len();
            for k in at..level {
                for child in &have[&order[k]].children {
                    if !order.contains(child) {
                        order.push(*child);
                    }
                }
            }
            at = level;
        }
        self.known.clone_from(&order);
        let node = |element| {
            let r = have.remove(&element).unwrap_or_default();
            Node { element, label: r.label.unwrap_or_default(), frame: r.frame }
        };
        Ok(order.into_iter().map(node).collect())
    }

    /// Presses an element the way VoiceOver does.
    pub async fn press(&mut self, element: Element) -> Result<(), Trouble> {
        self.ask(&[Ask::Press(element)], Duration::from_secs(3)).await.map(|_| ())
    }
}
