//! The constant pool of a Java class as the ASM library writes it: which constant gets
//! which number decides the bytes of the whole class.

use std::collections::HashMap;

/// A constant that an instruction loads or a lambda is made with.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Constant {
    Int(i32),
    Float(u32),
    Long(i64),
    Double(i64),
    Text(Vec<u8>),
    Class(Vec<u8>),
    MethodType(Vec<u8>),
    Handle(Handle),
    Dynamic(Box<Dynamic>),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Handle {
    pub kind: u8,
    pub owner: Vec<u8>,
    pub name: Vec<u8>,
    pub descriptor: Vec<u8>,
    pub interface: bool,
}

/// A constant that the game's code makes at its first use.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Dynamic {
    pub name: Vec<u8>,
    pub descriptor: Vec<u8>,
    pub maker: Handle,
    pub arguments: Vec<Constant>,
}

pub(super) const UTF8: u8 = 1;
pub(super) const INTEGER: u8 = 3;
pub(super) const FLOAT: u8 = 4;
pub(super) const LONG: u8 = 5;
pub(super) const DOUBLE: u8 = 6;
pub(super) const CLASS: u8 = 7;
pub(super) const STRING: u8 = 8;
pub(super) const FIELD: u8 = 9;
pub(super) const METHOD: u8 = 10;
pub(super) const INTERFACE_METHOD: u8 = 11;
pub(super) const NAME_AND_TYPE: u8 = 12;
pub(super) const METHOD_HANDLE: u8 = 15;
pub(super) const METHOD_TYPE: u8 = 16;
pub(super) const DYNAMIC: u8 = 17;
pub(super) const INVOKE_DYNAMIC: u8 = 18;
pub(super) const MODULE: u8 = 19;
pub(super) const PACKAGE: u8 = 20;
/// Not a constant of the file: how a lambda's maker is kept in the same table.
const MAKER: u8 = 64;

/// Handles up to this kind name a field.
pub(super) const LAST_FIELD_HANDLE: u8 = 4;

#[derive(Clone, Copy, PartialEq)]
struct Key {
    tag: u8,
    texts: [u32; 3],
    data: i64,
}

struct Entry {
    key: Key,
    hash: u32,
    index: u16,
    next: Option<u32>,
}

/// ASM's `SymbolTable`. A class may name one constant twice, and then the place in this
/// table decides which one is taken: so it is the same table, with the same growth.
pub(super) struct Pool {
    pub bytes: Vec<u8>,
    pub count: usize,
    texts: HashMap<Box<[u8]>, u32>,
    hashes: Vec<i32>,
    entries: Vec<Entry>,
    slots: Vec<Option<u32>>,
    makers: Option<Vec<u8>>,
    maker_count: usize,
    /// A text longer than a class file can hold was asked for.
    too_long: bool,
}

const NONE: u32 = u32::MAX;

impl Pool {
    pub fn new() -> Self {
        Self::with(1, Vec::new(), 256)
    }

    /// A table that begins with the constants a class already has.
    pub fn from_class(count: usize, bytes: Vec<u8>) -> Self {
        Self::with(count, bytes, count * 2)
    }

    fn with(count: usize, bytes: Vec<u8>, slots: usize) -> Self {
        Self {
            bytes,
            count,
            texts: HashMap::new(),
            hashes: Vec::new(),
            entries: Vec::new(),
            slots: vec![None; slots.max(1)],
            makers: None,
            maker_count: 0,
            too_long: false,
        }
    }

    fn text(&mut self, text: &[u8]) -> u32 {
        if let Some(id) = self.texts.get(text) {
            return *id;
        }
        let id = self.hashes.len() as u32;
        self.texts.insert(text.into(), id);
        self.hashes.push(java_hash(text));
        id
    }

    fn key(&mut self, tag: u8, texts: &[&[u8]], data: i64) -> (Key, u32) {
        let mut ids = [NONE; 3];
        let mut product = 1_i32;
        for (id, text) in ids.iter_mut().zip(texts) {
            *id = self.text(text);
            product = product.wrapping_mul(self.hashes[*id as usize]);
        }
        let sum = match tag {
            INTEGER | FLOAT => data as i32,
            LONG | DOUBLE => (data as i32).wrapping_add((data >> 32) as i32),
            METHOD_HANDLE => product.wrapping_mul(data as i32),
            DYNAMIC | INVOKE_DYNAMIC => product.wrapping_mul((data as i32).wrapping_add(1)),
            _ => product,
        };
        let hash = i32::from(tag).wrapping_add(sum) & 0x7fff_ffff;
        let key = Key {
            tag,
            texts: ids,
            data,
        };
        (key, hash as u32)
    }

    fn find(&self, key: &Key, hash: u32) -> Option<u16> {
        let mut at = self.slots[hash as usize % self.slots.len()];
        while let Some(place) = at {
            let entry = &self.entries[place as usize];
            if entry.hash == hash && entry.key == *key {
                return Some(entry.index);
            }
            at = entry.next;
        }
        None
    }

    fn put(&mut self, key: Key, hash: u32, index: u16) {
        let room = self.slots.len();
        let place = self.entries.len() as u32;
        let slot = &mut self.slots[hash as usize % room];
        self.entries.push(Entry {
            key,
            hash,
            index,
            next: *slot,
        });
        *slot = Some(place);
    }

    fn grow(&mut self) {
        let room = self.slots.len();
        if self.entries.len() <= room * 3 / 4 {
            return;
        }
        let mut slots = vec![None; room * 2 + 1];
        for old in (0..room).rev() {
            let mut at = self.slots[old];
            while let Some(place) = at {
                let entry = &mut self.entries[place as usize];
                let slot = &mut slots[entry.hash as usize % (room * 2 + 1)];
                at = entry.next;
                entry.next = *slot;
                *slot = Some(place);
            }
        }
        self.slots = slots;
    }

    /// Notes a constant that the class came with.
    pub fn known(&mut self, index: u16, tag: u8, texts: &[&[u8]], data: i64) {
        let (key, hash) = self.key(tag, texts, data);
        self.put(key, hash, index);
    }

    /// The constant's number; `write` gives the bytes of one that is new.
    fn get(
        &mut self,
        tag: u8,
        texts: &[&[u8]],
        data: i64,
        write: impl FnOnce(&mut Self) -> Vec<u8>,
    ) -> u16 {
        let (key, hash) = self.key(tag, texts, data);
        if let Some(index) = self.find(&key, hash) {
            return index;
        }
        let bytes = write(self);
        self.bytes.push(tag);
        self.bytes.extend_from_slice(&bytes);
        // A pool that is too large is refused at the end, before anything is written.
        let index = self.count as u16;
        self.count += if matches!(tag, LONG | DOUBLE) { 2 } else { 1 };
        self.grow();
        self.put(key, hash, index);
        index
    }

    /// How many constants there are, or none when they do not fit a class file: such a
    /// class is left to the loader's own tool.
    pub fn sound_count(&self) -> Option<u16> {
        let sound = !self.too_long && self.maker_count <= usize::from(u16::MAX);
        u16::try_from(self.count).ok().filter(|_| sound)
    }

    pub fn utf8(&mut self, text: &[u8]) -> u16 {
        self.too_long |= text.len() > usize::from(u16::MAX);
        self.get(UTF8, &[text], 0, |_| {
            let mut bytes = (text.len() as u16).to_be_bytes().to_vec();
            bytes.extend_from_slice(text);
            bytes
        })
    }

    /// A constant that only points to a text: a class, a string, a method's type.
    fn named(&mut self, tag: u8, text: &[u8]) -> u16 {
        self.get(tag, &[text], 0, |pool| {
            pool.utf8(text).to_be_bytes().to_vec()
        })
    }

    pub fn class(&mut self, name: &[u8]) -> u16 {
        self.named(CLASS, name)
    }

    pub fn integer(&mut self, value: i32) -> u16 {
        self.get(INTEGER, &[], i64::from(value), |_| {
            value.to_be_bytes().to_vec()
        })
    }

    pub fn name_and_type(&mut self, name: &[u8], descriptor: &[u8]) -> u16 {
        self.get(NAME_AND_TYPE, &[name, descriptor], 0, |pool| {
            let name = pool.utf8(name);
            pair(name, pool.utf8(descriptor))
        })
    }

    /// A field or a method of a class.
    pub fn member(&mut self, tag: u8, owner: &[u8], name: &[u8], descriptor: &[u8]) -> u16 {
        self.get(tag, &[owner, name, descriptor], 0, |pool| {
            let owner = pool.class(owner);
            pair(owner, pool.name_and_type(name, descriptor))
        })
    }

    fn handle(&mut self, handle: &Handle) -> u16 {
        let texts: [&[u8]; 3] = [&handle.owner, &handle.name, &handle.descriptor];
        self.get(METHOD_HANDLE, &texts, i64::from(handle.kind), |pool| {
            let tag = if handle.kind <= LAST_FIELD_HANDLE {
                FIELD
            } else if handle.interface {
                INTERFACE_METHOD
            } else {
                METHOD
            };
            let member = pool.member(tag, texts[0], texts[1], texts[2]);
            let mut bytes = vec![handle.kind];
            bytes.extend_from_slice(&member.to_be_bytes());
            bytes
        })
    }

    pub fn constant(&mut self, value: &Constant) -> u16 {
        match value {
            Constant::Int(value) => self.integer(*value),
            Constant::Float(bits) => self.get(FLOAT, &[], i64::from(*bits as i32), |_| {
                bits.to_be_bytes().to_vec()
            }),
            Constant::Long(value) => self.get(LONG, &[], *value, |_| value.to_be_bytes().to_vec()),
            Constant::Double(bits) => self.get(DOUBLE, &[], *bits, |_| bits.to_be_bytes().to_vec()),
            Constant::Text(text) => self.named(STRING, text),
            Constant::Class(name) => self.class(name),
            Constant::MethodType(descriptor) => self.named(METHOD_TYPE, descriptor),
            Constant::Handle(handle) => self.handle(handle),
            Constant::Dynamic(value) => self.dynamic(DYNAMIC, value),
        }
    }

    /// A made constant, or the call that makes a lambda ([`INVOKE_DYNAMIC`]).
    pub fn dynamic(&mut self, tag: u8, value: &Dynamic) -> u16 {
        let maker = self.maker(&value.maker, &value.arguments);
        self.get(
            tag,
            &[&value.name, &value.descriptor],
            i64::from(maker),
            |pool| pair(maker, pool.name_and_type(&value.name, &value.descriptor)),
        )
    }

    fn maker(&mut self, handle: &Handle, arguments: &[Constant]) -> u16 {
        // ASM begins the list even if the maker turns out to be there already.
        self.makers.get_or_insert_default();
        let arguments: Vec<u16> = arguments.iter().map(|a| self.constant(a)).collect();
        let mut bytes = self.handle(handle).to_be_bytes().to_vec();
        bytes.extend_from_slice(&(arguments.len() as u16).to_be_bytes());
        for argument in arguments {
            bytes.extend_from_slice(&argument.to_be_bytes());
        }
        let (key, hash) = self.key(MAKER, &[&bytes], 0);
        if let Some(index) = self.find(&key, hash) {
            return index;
        }
        self.makers
            .get_or_insert_default()
            .extend_from_slice(&bytes);
        let index = self.maker_count as u16;
        self.maker_count += 1;
        self.grow();
        self.put(key, hash, index);
        index
    }

    /// Notes a maker that the class came with.
    pub fn known_maker(&mut self, bytes: &[u8]) {
        self.makers.get_or_insert_default().extend_from_slice(bytes);
        let (key, hash) = self.key(MAKER, &[bytes], 0);
        self.put(key, hash, self.maker_count as u16);
        self.maker_count += 1;
    }

    /// The makers' attribute, if there are any.
    pub fn makers(&self) -> Option<Vec<u8>> {
        let makers = self.makers.as_ref()?;
        let mut bytes = (self.maker_count as u16).to_be_bytes().to_vec();
        bytes.extend_from_slice(makers);
        Some(bytes)
    }
}

fn pair(first: u16, second: u16) -> Vec<u8> {
    [first.to_be_bytes(), second.to_be_bytes()].concat()
}

/// `String.hashCode` of a text in the class file's own UTF-8.
fn java_hash(text: &[u8]) -> i32 {
    let mut hash = 0_i32;
    let mut at = 0;
    let part = |at: usize| i32::from(text.get(at).copied().unwrap_or(0) & 0x3f);
    while let Some(byte) = text.get(at) {
        let byte = i32::from(*byte);
        let (unit, length) = if byte < 0x80 {
            (byte, 1)
        } else if byte & 0xe0 == 0xc0 {
            (((byte & 0x1f) << 6) + part(at + 1), 2)
        } else {
            (((byte & 0xf) << 12) + (part(at + 1) << 6) + part(at + 2), 3)
        };
        hash = hash.wrapping_mul(31).wrapping_add(unit);
        at += length;
    }
    hash
}
