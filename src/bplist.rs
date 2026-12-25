//! Apple's binary property lists and keyed archives, just the parts that the accessibility service uses.
//!
//! A screen is read many times a second, so this borrows from the message instead of building a tree of objects.

/// Writes a keyed archive. Objects are added one by one and refer to each other by number.
pub struct Writer {
    bytes: Vec<u8>,
    offsets: Vec<usize>,
}

pub type Id = u8;

impl Writer {
    pub fn new() -> Self {
        Self { bytes: b"bplist00".to_vec(), offsets: Vec::with_capacity(48) }
    }

    fn begin(&mut self) -> Id {
        self.offsets.push(self.bytes.len());
        (self.offsets.len() - 1) as Id
    }

    fn head(&mut self, kind: u8, len: usize) {
        if len < 15 {
            self.bytes.push(kind | len as u8);
        } else {
            self.bytes.push(kind | 0x0f);
            self.number(len as u64);
        }
    }

    fn number(&mut self, n: u64) {
        match n {
            0..=0xff => self.bytes.extend([0x10, n as u8]),
            0x100..=0xffff => {
                self.bytes.push(0x11);
                self.bytes.extend((n as u16).to_be_bytes());
            }
            0x1_0000..=0xffff_ffff => {
                self.bytes.push(0x12);
                self.bytes.extend((n as u32).to_be_bytes());
            }
            _ => {
                self.bytes.push(0x13);
                self.bytes.extend(n.to_be_bytes());
            }
        }
    }

    pub fn int(&mut self, n: u64) -> Id {
        let id = self.begin();
        self.number(n);
        id
    }

    pub fn bool(&mut self, v: bool) -> Id {
        let id = self.begin();
        self.bytes.push(if v { 0x09 } else { 0x08 });
        id
    }

    /// Plain ASCII only, which is all that is ever sent.
    pub fn text(&mut self, s: &str) -> Id {
        debug_assert!(s.is_ascii());
        let id = self.begin();
        self.head(0x50, s.len());
        self.bytes.extend(s.as_bytes());
        id
    }

    pub fn data(&mut self, d: &[u8]) -> Id {
        let id = self.begin();
        self.head(0x40, d.len());
        self.bytes.extend(d);
        id
    }

    /// A reference to an entry of the archive's object list.
    pub fn uid(&mut self, n: u8) -> Id {
        let id = self.begin();
        self.bytes.extend([0x80, n]);
        id
    }

    pub fn array(&mut self, items: &[Id]) -> Id {
        let id = self.begin();
        self.head(0xa0, items.len());
        self.bytes.extend(items);
        id
    }

    pub fn dict(&mut self, pairs: &[(Id, Id)]) -> Id {
        let id = self.begin();
        self.head(0xd0, pairs.len());
        self.bytes.extend(pairs.iter().map(|p| p.0));
        self.bytes.extend(pairs.iter().map(|p| p.1));
        id
    }

    pub fn finish(mut self, top: Id) -> Vec<u8> {
        let table = self.bytes.len();
        for offset in &self.offsets {
            self.bytes.extend((*offset as u16).to_be_bytes());
        }
        self.bytes.extend([0, 0, 0, 0, 0, 0, 2, 1]);
        for n in [self.offsets.len(), top as usize, table] {
            self.bytes.extend((n as u64).to_be_bytes());
        }
        self.bytes
    }
}

impl Default for Writer {
    fn default() -> Self {
        Self::new()
    }
}

/// Wraps an object list in the frame that every keyed archive has. The root is entry 1.
pub fn archive(mut w: Writer, objects: &[Id]) -> Vec<u8> {
    let keys = [w.text("$archiver"), w.text("$version"), w.text("$top"), w.text("$objects")];
    let (name, version, root, one) = (w.text("NSKeyedArchiver"), w.int(100_000), w.text("root"), w.uid(1));
    let (top, objects) = (w.dict(&[(root, one)]), w.array(objects));
    let all = w.dict(&[(keys[0], name), (keys[1], version), (keys[2], top), (keys[3], objects)]);
    w.finish(all)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Item<'a> {
    Null,
    Bool(bool),
    Int(i64),
    Real(f64),
    Ascii(&'a [u8]),
    Utf16(&'a [u8]),
    Data(&'a [u8]),
    Uid(usize),
    Array(&'a [u8]),
    Dict(&'a [u8], &'a [u8]),
}

/// A keyed archive that is read in place. Anything malformed reads as `None`, never as a panic.
#[derive(Clone, Copy)]
pub struct Archive<'a> {
    bytes: &'a [u8],
    offsets: &'a [u8],
    offset_size: usize,
    ref_size: usize,
    objects: &'a [u8],
    pub root: usize,
}

fn big_endian(b: &[u8]) -> usize {
    b.iter().fold(0, |n, x| n << 8 | *x as usize)
}

impl<'a> Archive<'a> {
    pub fn open(bytes: &'a [u8]) -> Option<Self> {
        if !bytes.starts_with(b"bplist00") || bytes.len() < 40 {
            return None;
        }
        let tail = &bytes[bytes.len() - 32..];
        let (offset_size, ref_size) = (tail[6] as usize, tail[7] as usize);
        let (count, top, table) = (big_endian(&tail[8..16]), big_endian(&tail[16..24]), big_endian(&tail[24..32]));
        if !(1..=8).contains(&offset_size) || !(1..=8).contains(&ref_size) {
            return None;
        }
        let offsets = bytes.get(table..table.checked_add(count.checked_mul(offset_size)?)?)?;
        let mut a = Self { bytes, offsets, offset_size, ref_size, objects: &[], root: 0 };
        let Item::Array(objects) = a.entry(a.raw(top)?, "$objects")? else { return None };
        let Item::Uid(root) = a.entry(a.entry(a.raw(top)?, "$top")?, "root")? else { return None };
        (a.objects, a.root) = (objects, root);
        Some(a)
    }

    /// An object by its number in the property list.
    fn raw(&self, index: usize) -> Option<Item<'a>> {
        let at = index.checked_mul(self.offset_size)?;
        let start = big_endian(self.offsets.get(at..at + self.offset_size)?);
        let b = self.bytes.get(start..)?;
        let (kind, low) = (b.first()? >> 4, (b[0] & 0x0f) as usize);
        let (len, body) = if low == 15 && kind >= 4 && kind != 8 {
            let size = 1usize << (b.get(1)? & 0x0f).min(3);
            (big_endian(b.get(2..2 + size)?), b.get(2 + size..)?)
        } else {
            (low, &b[1..])
        };
        Some(match kind {
            0 if low == 8 || low == 9 => Item::Bool(low == 9),
            0 => Item::Null,
            1 => {
                let size = 1usize << low;
                let n = b.get(1..1 + size)?;
                Item::Int(big_endian(&n[size.saturating_sub(8)..]) as i64)
            }
            2 if low == 2 => Item::Real(f32::from_be_bytes(b.get(1..5)?.try_into().ok()?) as f64),
            2 if low == 3 => Item::Real(f64::from_be_bytes(b.get(1..9)?.try_into().ok()?)),
            4 => Item::Data(body.get(..len)?),
            5 => Item::Ascii(body.get(..len)?),
            6 => Item::Utf16(body.get(..len.checked_mul(2)?)?),
            8 => Item::Uid(big_endian(b.get(1..2 + low)?)),
            10 | 12 => Item::Array(body.get(..len.checked_mul(self.ref_size)?)?),
            13 => {
                let size = len.checked_mul(self.ref_size)?;
                Item::Dict(body.get(..size)?, body.get(size..size.checked_mul(2)?)?)
            }
            _ => return None,
        })
    }

    /// The value of a key in a plain dictionary.
    fn entry(&self, item: Item<'a>, name: &str) -> Option<Item<'a>> {
        let Item::Dict(keys, values) = item else { return None };
        let at = keys
            .chunks_exact(self.ref_size)
            .position(|k| matches!(self.raw(big_endian(k)), Some(Item::Ascii(s)) if s == name.as_bytes()))?;
        self.raw(big_endian(values.chunks_exact(self.ref_size).nth(at)?))
    }

    /// An archived object by its number. Number 0 is nil.
    pub fn object(&self, uid: usize) -> Option<Item<'a>> {
        if uid == 0 {
            return None;
        }
        self.raw(big_endian(self.objects.chunks_exact(self.ref_size).nth(uid)?))
    }

    fn follow(&self, item: Item<'a>) -> Option<Item<'a>> {
        match item {
            Item::Uid(n) => self.object(n),
            other => Some(other),
        }
    }

    /// A field of an archived object, with references resolved. `None` when it is missing or nil.
    pub fn field(&self, object: Item<'a>, name: &str) -> Option<Item<'a>> {
        self.follow(self.entry(object, name)?)
    }

    pub fn list(&self, object: Item<'a>, name: &str) -> impl Iterator<Item = Item<'a>> + use<'a, '_> {
        let refs = match self.entry(object, name) {
            Some(Item::Array(refs)) => refs,
            _ => &[],
        };
        refs.chunks_exact(self.ref_size).filter_map(|r| self.follow(self.raw(big_endian(r))?))
    }

    /// Like `list`, but keeps nil entries, so that the positions still fit another list.
    pub fn list_with_nil(&self, object: Item<'a>, name: &str) -> impl Iterator<Item = Option<Item<'a>>> + use<'a, '_> {
        let refs = match self.entry(object, name) {
            Some(Item::Array(refs)) => refs,
            _ => &[],
        };
        refs.chunks_exact(self.ref_size).map(|r| self.follow(self.raw(big_endian(r))?))
    }

    pub fn string(&self, item: Item<'a>) -> Option<String> {
        match item {
            Item::Ascii(b) => Some(String::from_utf8_lossy(b).into_owned()),
            Item::Utf16(b) => {
                let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
                Some(String::from_utf16_lossy(&units))
            }
            Item::Dict(..) => self.string(self.field(item, "NS.string").or_else(|| self.field(item, "NSString"))?),
            _ => None,
        }
    }
}
