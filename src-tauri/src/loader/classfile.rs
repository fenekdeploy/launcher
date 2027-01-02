//! Writes a Java class again with other names, byte for byte as the ASM library does.
//!
//! Forge and NeoForge give the game's classes readable names before they lay their
//! changes over them, and a change names the class it is for by a checksum. So the
//! renamed class must be the one their Java tool writes, down to the order of its
//! constants: this follows ASM's `ClassReader` and `ClassWriter` step by step.
//!
//! A class it does not fully know (`None`) is not guessed at: the loader's own tool
//! does the whole step then.

use std::borrow::Cow;
use std::collections::HashSet;

use super::names::{Names, after_type};
use super::pool::{self, Constant, Dynamic, Handle, Pool};

/// What is done to a class.
pub(super) struct Work<'n> {
    /// The new class begins with all constants of the old one.
    pub keep_constants: bool,
    pub change: Change<'n>,
}

pub(super) enum Change<'n> {
    Names(&'n Names),
    /// Takes the annotations off parameters that only the compiler sees.
    Annotations(AnnotationFix),
    /// Gives records back what the game's packing took. Newer tools also mark a record
    /// without parts.
    Records {
        mark: bool,
    },
    /// Gives local variables names that Java code could have.
    Variables,
    /// Names the source file after the class.
    Source,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum AnnotationFix {
    /// Always takes them off.
    Every,
    /// Only where there are as many as parameters; keeps one for each parameter.
    Counted,
}

pub(super) enum Written {
    Same,
    Class(Vec<u8>),
}

const STATIC: u32 = 0x8;
const FINAL: u32 = 0x10;
const INTERFACE: u32 = 0x200;
const ENUM: u32 = 0x4000;
const DEPRECATED: u32 = 0x2_0000;
const RECORD: u32 = 0x1_0000;

pub(super) const VISIBLE_PARAMETERS: &str = "RuntimeVisibleParameterAnnotations";
pub(super) const INVISIBLE_PARAMETERS: &str = "RuntimeInvisibleParameterAnnotations";
const ANNOTATIONS: [&str; 4] = [
    "RuntimeVisibleAnnotations",
    "RuntimeInvisibleAnnotations",
    "RuntimeVisibleTypeAnnotations",
    "RuntimeInvisibleTypeAnnotations",
];

/// A member's tag, owner, name and descriptor.
type Named<'a> = (u8, &'a [u8], &'a [u8], &'a [u8]);

/// Reads a class file; every read is checked.
pub(super) struct Class<'a> {
    bytes: &'a [u8],
    /// Where each constant's bytes begin, after its tag.
    items: Vec<usize>,
    /// Where the constants end.
    head: usize,
    makers: Vec<usize>,
}

impl<'a> Class<'a> {
    pub fn read(bytes: &'a [u8]) -> Option<Self> {
        if bytes.get(..4)? != [0xca, 0xfe, 0xba, 0xbe] {
            return None;
        }
        let mut class = Self {
            bytes,
            items: Vec::new(),
            head: 0,
            makers: Vec::new(),
        };
        // Java 5 marked made-up members another way, and Java 6 brought the frames.
        if class.major()? < 50 {
            return None;
        }
        let count = class.u16(8)?;
        let mut at = 10;
        class.items.push(0);
        while class.items.len() < count {
            let tag = *bytes.get(at)?;
            class.items.push(at + 1);
            at += match tag {
                pool::UTF8 => 3 + class.u16(at + 1)?,
                pool::LONG | pool::DOUBLE => {
                    class.items.push(0);
                    9
                }
                pool::METHOD_HANDLE => 4,
                pool::CLASS | pool::STRING | pool::METHOD_TYPE | pool::MODULE | pool::PACKAGE => 3,
                pool::INTEGER
                | pool::FLOAT
                | pool::FIELD
                | pool::METHOD
                | pool::INTERFACE_METHOD
                | pool::NAME_AND_TYPE
                | pool::DYNAMIC
                | pool::INVOKE_DYNAMIC => 5,
                _ => return None,
            };
        }
        // A long number takes two places, and the last one has no second.
        if class.items.len() != count.max(1) {
            return None;
        }
        class.head = at;
        for attribute in class.attributes(class.attributes_at()?)?.0 {
            if attribute.name == b"BootstrapMethods" {
                let mut at = attribute.at + 2;
                for _ in 0..class.u16(attribute.at)? {
                    class.makers.push(at);
                    at += 4 + 2 * class.u16(at + 2)?;
                }
            }
        }
        Some(class)
    }

    pub fn major(&self) -> Option<usize> {
        self.u16(6)
    }

    fn u8(&self, at: usize) -> Option<usize> {
        self.bytes.get(at).map(|b| usize::from(*b))
    }

    pub fn u16(&self, at: usize) -> Option<usize> {
        let bytes = self.bytes.get(at..at.checked_add(2)?)?;
        Some(usize::from(u16::from_be_bytes(bytes.try_into().ok()?)))
    }

    fn i16(&self, at: usize) -> Option<i32> {
        Some(i32::from(self.u16(at)? as u16 as i16))
    }

    fn i32(&self, at: usize) -> Option<i32> {
        let bytes = self.bytes.get(at..at.checked_add(4)?)?;
        Some(i32::from_be_bytes(bytes.try_into().ok()?))
    }

    fn i64(&self, at: usize) -> Option<i64> {
        let bytes = self.bytes.get(at..at.checked_add(8)?)?;
        Some(i64::from_be_bytes(bytes.try_into().ok()?))
    }

    /// A constant's tag and place.
    fn item(&self, index: usize) -> Option<(u8, usize)> {
        let at = *self.items.get(index)?;
        (at > 0).then_some(())?;
        Some((*self.bytes.get(at - 1)?, at))
    }

    fn utf8(&self, index: usize) -> Option<&'a [u8]> {
        let (tag, at) = self.item(index)?;
        (tag == pool::UTF8).then_some(())?;
        self.bytes.get(at + 2..at + 2 + self.u16(at)?)
    }

    /// The text whose number stands at `at`.
    pub fn text(&self, at: usize) -> Option<&'a [u8]> {
        self.utf8(self.u16(at)?)
    }

    /// The same, where 0 stands for no text.
    fn some_text(&self, at: usize) -> Option<Option<&'a [u8]>> {
        match self.u16(at)? {
            0 => Some(None),
            index => self.utf8(index).map(Some),
        }
    }

    /// The name of the class (or another constant that only names a text) at `at`.
    pub fn class(&self, at: usize) -> Option<&'a [u8]> {
        let (_, item) = self.item(self.u16(at)?)?;
        self.text(item)
    }

    fn some_class(&self, at: usize) -> Option<Option<&'a [u8]>> {
        match self.u16(at)? {
            0 => Some(None),
            _ => self.class(at).map(Some),
        }
    }

    pub fn access(&self) -> Option<usize> {
        self.u16(self.head)
    }

    pub fn name(&self) -> Option<&'a [u8]> {
        self.class(self.head + 2)
    }

    pub fn parent(&self) -> Option<Option<&'a [u8]>> {
        self.some_class(self.head + 4)
    }

    pub fn interfaces(&self) -> Option<Vec<&'a [u8]>> {
        (0..self.u16(self.head + 6)?)
            .map(|i| self.class(self.head + 8 + 2 * i))
            .collect()
    }

    /// The fields, then the methods.
    pub fn members(&self) -> Option<[Vec<Member<'a>>; 2]> {
        let mut at = self.head + 8 + 2 * self.u16(self.head + 6)?;
        let mut both = [Vec::new(), Vec::new()];
        for members in &mut both {
            let count = self.u16(at)?;
            at += 2;
            for _ in 0..count {
                let (attributes, end) = self.attributes(at + 8)?;
                members.push(Member {
                    access: self.u16(at)? as u32,
                    name: self.text(at + 2)?,
                    descriptor: self.text(at + 4)?,
                    attributes,
                });
                at = end;
            }
        }
        Some(both)
    }

    fn attributes_at(&self) -> Option<usize> {
        let mut at = self.head + 8 + 2 * self.u16(self.head + 6)?;
        for _ in 0..2 {
            let count = self.u16(at)?;
            at += 2;
            for _ in 0..count {
                at = self.skip_attributes(at + 8)?;
            }
        }
        Some(at + 2)
    }

    /// The end of a list of attributes that begins at `at`, after its count.
    fn skip_attributes(&self, mut at: usize) -> Option<usize> {
        for _ in 0..self.u16(at.checked_sub(2)?)? {
            let length = usize::try_from(self.i32(at + 2)?).ok()?;
            at = at.checked_add(6)?.checked_add(length)?;
        }
        (at <= self.bytes.len()).then_some(at)
    }

    /// The attributes that begin at `at`, after their count, and where they end.
    fn attributes(&self, mut at: usize) -> Option<(Vec<Attribute<'a>>, usize)> {
        let mut all = Vec::new();
        let mut names = HashSet::new();
        for _ in 0..self.u16(at.checked_sub(2)?)? {
            let name = self.text(at)?;
            let length = usize::try_from(self.i32(at + 2)?).ok()?;
            at = at.checked_add(6)?;
            let end = at.checked_add(length)?;
            all.push(Attribute {
                name,
                at,
                bytes: self.bytes.get(at..end)?,
            });
            // Only the table of lines may be split; ASM takes the last of any other.
            if !names.insert(name) && name != b"LineNumberTable" {
                return None;
            }
            at = end;
        }
        Some((all, at))
    }

    fn constant(&self, index: usize) -> Option<Constant> {
        self.constant_within(index, 0)
    }

    fn constant_within(&self, index: usize, depth: usize) -> Option<Constant> {
        let (tag, at) = self.item(index)?;
        Some(match tag {
            pool::INTEGER => Constant::Int(self.i32(at)?),
            pool::FLOAT => Constant::Float(self.i32(at)? as u32),
            pool::LONG => Constant::Long(self.i64(at)?),
            pool::DOUBLE => Constant::Double(self.i64(at)?),
            pool::STRING => Constant::Text(self.text(at)?.to_vec()),
            pool::CLASS => Constant::Class(self.text(at)?.to_vec()),
            pool::METHOD_TYPE => Constant::MethodType(self.text(at)?.to_vec()),
            pool::METHOD_HANDLE => Constant::Handle(self.handle(index)?),
            // A constant made with itself is junk.
            pool::DYNAMIC if depth < 3 => Constant::Dynamic(Box::new(self.dynamic(at, depth)?)),
            _ => return None,
        })
    }

    fn handle(&self, index: usize) -> Option<Handle> {
        let (tag, at) = self.item(index)?;
        (tag == pool::METHOD_HANDLE).then_some(())?;
        let (tag, member) = self.item(self.u16(at + 1)?)?;
        let (_, owner, name, descriptor) = self.member_at(member)?;
        Some(Handle {
            kind: self.u8(at)? as u8,
            owner: owner.to_vec(),
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            interface: tag == pool::INTERFACE_METHOD,
        })
    }

    /// The tag, owner, name and descriptor of the member constant at `at`.
    fn member_at(&self, at: usize) -> Option<Named<'a>> {
        let (_, pair) = self.item(self.u16(at + 2)?)?;
        let tag = *self.bytes.get(at.checked_sub(1)?)?;
        Some((tag, self.class(at)?, self.text(pair)?, self.text(pair + 2)?))
    }

    fn dynamic(&self, at: usize, depth: usize) -> Option<Dynamic> {
        let (_, pair) = self.item(self.u16(at + 2)?)?;
        let maker = *self.makers.get(self.u16(at)?)?;
        let arguments = (0..self.u16(maker + 2)?)
            .map(|i| self.constant_within(self.u16(maker + 4 + 2 * i)?, depth + 1))
            .collect::<Option<_>>()?;
        Some(Dynamic {
            name: self.text(pair)?.to_vec(),
            descriptor: self.text(pair + 2)?.to_vec(),
            maker: self.handle(self.u16(maker)?)?,
            arguments,
        })
    }

    /// The table of constants a new class begins with.
    fn pool(&self) -> Option<Pool> {
        let mut pool = Pool::from_class(self.items.len(), self.bytes.get(10..self.head)?.to_vec());
        let mut lambdas = false;
        for index in 1..self.items.len() {
            let Some((tag, at)) = self.item(index) else {
                continue;
            };
            let number = index as u16;
            match tag {
                pool::UTF8 => pool.known(number, tag, &[self.utf8(index)?], 0),
                pool::INTEGER | pool::FLOAT => {
                    pool.known(number, tag, &[], i64::from(self.i32(at)?));
                }
                pool::LONG | pool::DOUBLE => pool.known(number, tag, &[], self.i64(at)?),
                pool::FIELD | pool::METHOD | pool::INTERFACE_METHOD => {
                    let (_, owner, name, descriptor) = self.member_at(at)?;
                    pool.known(number, tag, &[owner, name, descriptor], 0);
                }
                pool::NAME_AND_TYPE => {
                    pool.known(number, tag, &[self.text(at)?, self.text(at + 2)?], 0);
                }
                pool::METHOD_HANDLE => {
                    let handle = self.handle(index)?;
                    let texts: [&[u8]; 3] = [&handle.owner, &handle.name, &handle.descriptor];
                    pool.known(number, tag, &texts, i64::from(handle.kind));
                }
                pool::DYNAMIC | pool::INVOKE_DYNAMIC => {
                    lambdas = true;
                    let (_, pair) = self.item(self.u16(at + 2)?)?;
                    let texts = [self.text(pair)?, self.text(pair + 2)?];
                    pool.known(number, tag, &texts, self.u16(at)? as i64);
                }
                _ => pool.known(number, tag, &[self.text(at)?], 0),
            }
        }
        if lambdas {
            for at in &self.makers {
                let end = at + 4 + 2 * self.u16(at + 2)?;
                pool.known_maker(self.bytes.get(*at..end)?);
            }
        }
        Some(pool)
    }
}

pub(super) struct Member<'a> {
    pub access: u32,
    pub name: &'a [u8],
    pub descriptor: &'a [u8],
    attributes: Vec<Attribute<'a>>,
}

#[derive(Clone, Copy)]
struct Attribute<'a> {
    name: &'a [u8],
    /// Where its bytes begin in the class.
    at: usize,
    bytes: &'a [u8],
}

/// Attributes on their way out: a name gets its number only when the class is put
/// together, so they wait for that.
#[derive(Default)]
struct Out<'a> {
    list: Vec<(Cow<'a, [u8]>, Vec<u8>, Inner<'a>)>,
}

/// What an attribute holds after its own bytes.
enum Inner<'a> {
    None,
    /// The code's own attributes, named after `Code` itself.
    Code(Out<'a>),
    /// The parts of a record, named before `Record` itself.
    Parts(Vec<(u16, u16, Out<'a>)>),
}

impl<'a> Out<'a> {
    fn add(&mut self, name: &'static str, bytes: Vec<u8>) {
        let name = Cow::Borrowed(name.as_bytes());
        self.list.push((name, bytes, Inner::None));
    }

    /// Attributes ASM does not know, as they are.
    fn unknown(&mut self, attributes: &[Attribute<'a>]) {
        for attribute in attributes {
            let name = Cow::Borrowed(attribute.name);
            self.list
                .push((name, attribute.bytes.to_vec(), Inner::None));
        }
    }

    /// The count and the attributes, with their names in the pool.
    fn write(self, pool: &mut Pool) -> Vec<u8> {
        let mut out = (self.list.len() as u16).to_be_bytes().to_vec();
        for (name, mut bytes, inner) in self.list {
            let index = match inner {
                Inner::None => pool.utf8(&name),
                Inner::Code(own) => {
                    let index = pool.utf8(&name);
                    bytes.extend_from_slice(&own.write(pool));
                    index
                }
                Inner::Parts(parts) => {
                    bytes.extend_from_slice(&(parts.len() as u16).to_be_bytes());
                    for (name, descriptor, own) in parts {
                        bytes.extend_from_slice(&name.to_be_bytes());
                        bytes.extend_from_slice(&descriptor.to_be_bytes());
                        bytes.extend_from_slice(&own.write(pool));
                    }
                    pool.utf8(&name)
                }
            };
            out.extend_from_slice(&index.to_be_bytes());
            out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
            out.extend_from_slice(&bytes);
        }
        out
    }
}

/// Annotations of one kind: how many, and their bytes.
#[derive(Default)]
struct Notes {
    count: u16,
    bytes: Vec<u8>,
}

impl Notes {
    fn add(&mut self, note: &[u8]) {
        self.count += 1;
        self.bytes.extend_from_slice(note);
    }

    fn write(self, name: &'static str, out: &mut Out<'_>) {
        if self.count > 0 {
            let mut bytes = self.count.to_be_bytes().to_vec();
            bytes.extend_from_slice(&self.bytes);
            out.add(name, bytes);
        }
    }
}

/// Annotations of a method's parameters: the count the class gives, and each one's.
struct ParameterNotes {
    count: usize,
    each: Vec<Vec<Vec<u8>>>,
}

impl ParameterNotes {
    fn write(self, name: &'static str, out: &mut Out<'_>) -> Option<()> {
        if self.each.iter().all(Vec::is_empty) {
            return Some(());
        }
        let count = if self.count == 0 {
            self.each.len()
        } else {
            self.count
        };
        let mut bytes = vec![count as u8];
        // ASM drops the annotations past the count.
        for notes in self.each.get(..count)? {
            bytes.extend_from_slice(&(notes.len() as u16).to_be_bytes());
            bytes.extend(notes.iter().flatten());
        }
        out.add(name, bytes);
        Some(())
    }
}

/// Writes `bytes` again with `work` done to it. The abstract methods it renames go to
/// `parameters`, one line for each.
pub(super) fn rewrite(
    bytes: &[u8],
    work: &Work<'_>,
    parameters: &mut Vec<String>,
) -> Option<Written> {
    let class = Class::read(bytes)?;
    let pool = if work.keep_constants {
        class.pool()?
    } else {
        Pool::new()
    };
    let mut writer = Writer {
        pool,
        change: &work.change,
        changed: matches!(
            work.change,
            Change::Names(_) | Change::Annotations(AnnotationFix::Every)
        ),
        own: class.name()?,
        class: &class,
        parameters,
    };
    let written = writer.run()?;
    Some(if writer.changed {
        Written::Class(written)
    } else {
        Written::Same
    })
}

struct Writer<'w, 'a> {
    class: &'w Class<'a>,
    own: &'a [u8],
    pool: Pool,
    change: &'w Change<'w>,
    changed: bool,
    parameters: &'w mut Vec<String>,
}

type Text<'a> = Cow<'a, [u8]>;

impl<'a> Writer<'_, 'a> {
    fn names(&self) -> Option<&Names> {
        match self.change {
            Change::Names(names) => Some(names),
            _ => None,
        }
    }

    fn type_name<'t>(&self, name: &'t [u8]) -> Text<'t> {
        match self.names() {
            Some(names) => names.type_name(name),
            None => name.into(),
        }
    }

    fn descriptor<'t>(&self, descriptor: &'t [u8]) -> Text<'t> {
        match self.names() {
            Some(names) => names.descriptor(descriptor),
            None => descriptor.into(),
        }
    }

    fn signature<'t>(&self, signature: &'t [u8], one_type: bool) -> Option<Text<'t>> {
        match self.names() {
            Some(names) => names.signature(signature, one_type).map(Cow::Owned),
            None => Some(signature.into()),
        }
    }

    fn field<'t>(&self, owner: &[u8], name: &'t [u8], descriptor: &[u8]) -> Text<'t> {
        let new = self.names().and_then(|n| n.field(owner, name, descriptor));
        new.map_or(name.into(), Cow::Owned)
    }

    fn method<'t>(&self, owner: &[u8], name: &'t [u8], descriptor: &[u8]) -> Text<'t> {
        let new = self.names().and_then(|n| n.method(owner, name, descriptor));
        new.map_or(name.into(), Cow::Owned)
    }

    fn put_class(&mut self, name: &[u8]) -> u16 {
        let name = self.type_name(name);
        self.pool.class(&name)
    }

    fn constant(&self, value: Constant) -> Constant {
        if self.names().is_none() {
            return value;
        }
        match value {
            Constant::Class(name) => Constant::Class(self.type_name(&name).into_owned()),
            Constant::MethodType(d) => Constant::MethodType(self.descriptor(&d).into_owned()),
            Constant::Handle(handle) => Constant::Handle(self.handle(&handle)),
            Constant::Dynamic(value) => Constant::Dynamic(Box::new(Dynamic {
                descriptor: self.descriptor(&value.descriptor).into_owned(),
                maker: self.handle(&value.maker),
                arguments: value
                    .arguments
                    .into_iter()
                    .map(|a| self.constant(a))
                    .collect(),
                name: value.name,
            })),
            other => other,
        }
    }

    fn handle(&self, handle: &Handle) -> Handle {
        let name = if handle.kind <= pool::LAST_FIELD_HANDLE {
            self.field(&handle.owner, &handle.name, &handle.descriptor)
        } else {
            self.method(&handle.owner, &handle.name, &handle.descriptor)
        };
        Handle {
            kind: handle.kind,
            owner: self.type_name(&handle.owner).into_owned(),
            name: name.into_owned(),
            descriptor: self.descriptor(&handle.descriptor).into_owned(),
            interface: handle.interface,
        }
    }

    fn run(&mut self) -> Option<Vec<u8>> {
        let class = self.class;
        let mut access = class.access()? as u32;
        let (attributes, _) = class.attributes(class.attributes_at()?)?;
        let known = Known::sort(&attributes);
        let parent = class.parent()?;
        let is_record = parent == Some(b"java/lang/Record");
        let had_record = known.get("Record").is_some();
        if had_record {
            access |= RECORD;
        }
        if known.get("Deprecated").is_some() {
            access |= DEPRECATED;
        }
        if known.get("Synthetic").is_some() {
            access |= 0x1000;
        }
        // Not found in a game; the loader's own tool knows them.
        if [
            "Module",
            "ModulePackages",
            "ModuleMainClass",
            "SourceDebugExtension",
        ]
        .iter()
        .any(|name| known.get(name).is_some())
        {
            return None;
        }
        if matches!(self.change, Change::Records { mark: true }) && is_record && !had_record {
            access |= RECORD;
            self.changed = true;
        }

        let this = self.put_class(self.own);
        let signature = self.member_signature(&known, false)?;
        let parent = match parent {
            Some(name) => self.put_class(name),
            None => 0,
        };
        let mut head = Vec::new();
        for part in [access as u16, this, parent] {
            head.extend_from_slice(&part.to_be_bytes());
        }
        let interfaces = class.interfaces()?;
        head.extend_from_slice(&(interfaces.len() as u16).to_be_bytes());
        for name in interfaces {
            head.extend_from_slice(&self.put_class(name).to_be_bytes());
        }
        let mut source = match known.get("SourceFile") {
            Some(a) => {
                let name = self.source(class.text(a.at)?);
                Some(self.pool.utf8(&name))
            }
            None => None,
        };
        let nest_host = match known.get("NestHost") {
            Some(a) => Some(self.put_class(class.class(a.at)?)),
            None => None,
        };
        let enclosing = match known.get("EnclosingMethod") {
            Some(a) => Some(self.enclosing(a.at)?),
            None => None,
        };
        let annotations = self.annotations(&known)?;
        let nest_members = self.class_list(known.get("NestMembers"))?;
        let permitted = self.class_list(known.get("PermittedSubclasses"))?;
        let inner = match known.get("InnerClasses") {
            Some(a) => self.inner_classes(a.at)?,
            None => Vec::new(),
        };
        let mut parts = Vec::new();
        if let Some(a) = known.get("Record") {
            let mut at = a.at + 2;
            for _ in 0..class.u16(a.at)? {
                at = self.record_part(at, &mut parts)?;
            }
        }
        let [fields, methods] = class.members()?;
        let mut new_fields = Vec::with_capacity(fields.len());
        let mut new_parts = Vec::new();
        for field in &fields {
            let known = Known::sort(&field.attributes);
            let mut access = field.access;
            if matches!(self.change, Change::Records { .. })
                && is_record
                && access & (FINAL | STATIC) == FINAL
            {
                access = access & !0b101 | 0b10;
                self.changed |= access != field.access;
                new_parts.push((field.name, field.descriptor, known.get("Signature")));
            }
            new_fields.push(self.field_out(field, access, &known)?);
        }
        let annotated = self.annotation_fix(access, &inner, &methods)?;
        let mut new_methods = Vec::with_capacity(methods.len());
        for method in &methods {
            new_methods.push(self.method_out(method, annotated.as_ref())?);
        }
        if source.is_none() && matches!(self.change, Change::Source) {
            let name = self.source(b"");
            source = Some(self.pool.utf8(&name));
        }
        if parts.is_empty() {
            for (name, descriptor, signature) in new_parts {
                self.changed = true;
                let mut own = Out::default();
                let part = (self.pool.utf8(name), self.pool.utf8(descriptor));
                if let Some(a) = signature {
                    let index = self.pool.utf8(class.text(a.at)?);
                    own.add("Signature", index.to_be_bytes().to_vec());
                }
                parts.push((part.0, part.1, own));
            }
        }

        // From here on only the attributes' names join the constants.
        let mut body = Vec::new();
        for members in [new_fields, new_methods] {
            body.extend_from_slice(&(members.len() as u16).to_be_bytes());
            for (head, attributes) in members {
                for part in head {
                    body.extend_from_slice(&part.to_be_bytes());
                }
                body.extend_from_slice(&attributes.write(&mut self.pool));
            }
        }
        let mut out = Out::default();
        if !inner.is_empty() {
            let mut bytes = (inner.len() as u16).to_be_bytes().to_vec();
            bytes.extend(inner.iter().flat_map(|i| i.bytes));
            out.add("InnerClasses", bytes);
        }
        if let Some(bytes) = enclosing {
            out.add("EnclosingMethod", bytes);
        }
        for (name, index) in [("Signature", signature), ("SourceFile", source)] {
            if let Some(index) = index {
                out.add(name, index.to_be_bytes().to_vec());
            }
        }
        if access & DEPRECATED != 0 {
            out.add("Deprecated", Vec::new());
        }
        write_annotations(annotations, &mut out);
        if let Some(makers) = self.pool.makers() {
            out.add("BootstrapMethods", makers);
        }
        if let Some(index) = nest_host {
            out.add("NestHost", index.to_be_bytes().to_vec());
        }
        if let Some(bytes) = nest_members {
            out.add("NestMembers", bytes);
        }
        if let Some(bytes) = permitted {
            out.add("PermittedSubclasses", bytes);
        }
        if access & RECORD != 0 || !parts.is_empty() {
            out.list
                .push((b"Record".into(), Vec::new(), Inner::Parts(parts)));
        }
        out.unknown(&known.unknown);
        let attributes = out.write(&mut self.pool);

        let count = self.pool.sound_count()?;
        let mut written =
            Vec::with_capacity(self.pool.bytes.len() + body.len() + attributes.len() + 64);
        written.extend_from_slice(class.bytes.get(..8)?);
        written.extend_from_slice(&count.to_be_bytes());
        written.extend_from_slice(&self.pool.bytes);
        written.extend_from_slice(&head);
        written.extend_from_slice(&body);
        written.extend_from_slice(&attributes);
        Some(written)
    }

    fn member_signature(&mut self, known: &Known<'a>, one_type: bool) -> Option<Option<u16>> {
        let Some(a) = known.get("Signature") else {
            return Some(None);
        };
        let signature = self.signature(self.class.text(a.at)?, one_type)?;
        Some(Some(self.pool.utf8(&signature)))
    }

    /// The name of the source file; empty stands for none.
    fn source(&mut self, now: &'a [u8]) -> Text<'a> {
        if !matches!(self.change, Change::Source) {
            return now.into();
        }
        let name = self.own.rsplit(|b| *b == b'/').next().unwrap_or_default();
        let name = name.split(|b| *b == b'$').next().unwrap_or_default();
        let name = [name, b".java"].concat();
        self.changed |= name != now;
        name.into()
    }

    fn enclosing(&mut self, at: usize) -> Option<Vec<u8>> {
        let owner = self.class.class(at)?;
        let class = self.put_class(owner);
        let method = match self.class.u16(at + 2)? {
            0 => 0,
            index => {
                let (_, pair) = self.class.item(index)?;
                let (name, descriptor) = (self.class.text(pair)?, self.class.text(pair + 2)?);
                let name = self.method(owner, name, descriptor);
                let descriptor = self.descriptor(descriptor);
                self.pool.name_and_type(&name, &descriptor)
            }
        };
        Some([class.to_be_bytes(), method.to_be_bytes()].concat())
    }

    fn class_list(&mut self, attribute: Option<Attribute<'a>>) -> Option<Option<Vec<u8>>> {
        let Some(a) = attribute else {
            return Some(None);
        };
        let count = self.class.u16(a.at)?;
        if count == 0 {
            return Some(None);
        }
        let mut bytes = (count as u16).to_be_bytes().to_vec();
        for i in 0..count {
            let name = self.class.class(a.at + 2 + 2 * i)?;
            bytes.extend_from_slice(&self.put_class(name).to_be_bytes());
        }
        Some(Some(bytes))
    }

    fn inner_classes(&mut self, at: usize) -> Option<Vec<InnerClass<'a>>> {
        let class = self.class;
        let mut all = Vec::new();
        let mut seen = HashSet::new();
        for i in 0..class.u16(at)? {
            let at = at + 2 + 8 * i;
            let name = class.class(at)?;
            let outer = class.some_class(at + 2)?;
            let short = class.some_text(at + 4)?;
            let access = class.u16(at + 6)?;
            let index = self.put_class(name);
            if !seen.insert(index) {
                continue;
            }
            let outer_index = match outer {
                Some(outer) => self.put_class(outer),
                None => 0,
            };
            let short_index = match short {
                Some(short) => {
                    let short = match self.names() {
                        Some(names) => names.inner_name(name, short),
                        None => short.into(),
                    };
                    self.pool.utf8(&short)
                }
                None => 0,
            };
            let mut bytes = [0; 8];
            let parts = [index, outer_index, short_index, access as u16];
            for (to, part) in bytes.as_chunks_mut().0.iter_mut().zip(parts) {
                *to = part.to_be_bytes();
            }
            all.push(InnerClass {
                name,
                outer,
                named: short.is_some(),
                access: access as u32,
                bytes,
            });
        }
        Some(all)
    }

    fn record_part(&mut self, at: usize, parts: &mut Vec<(u16, u16, Out<'a>)>) -> Option<usize> {
        let class = self.class;
        let (name, descriptor) = (class.text(at)?, class.text(at + 2)?);
        let (attributes, end) = class.attributes(at + 6)?;
        let known = Known::sort(&attributes);
        let new_name = self.field(self.own, name, descriptor);
        let new_descriptor = self.descriptor(descriptor);
        let name = self.pool.utf8(&new_name);
        let descriptor = self.pool.utf8(&new_descriptor);
        let signature = self.member_signature(&known, true)?;
        let annotations = self.annotations(&known)?;
        let mut own = Out::default();
        if let Some(index) = signature {
            own.add("Signature", index.to_be_bytes().to_vec());
        }
        write_annotations(annotations, &mut own);
        // Marks that ASM does not know on a record's part.
        if known.get("Deprecated").is_some() || known.get("Synthetic").is_some() {
            return None;
        }
        own.unknown(&known.unknown);
        parts.push((name, descriptor, own));
        Some(end)
    }

    fn field_out(
        &mut self,
        field: &Member<'a>,
        access: u32,
        known: &Known<'a>,
    ) -> Option<([u16; 3], Out<'a>)> {
        let access = flags(access, known);
        let name = self.field(self.own, field.name, field.descriptor);
        let descriptor = self.descriptor(field.descriptor);
        let name = self.pool.utf8(&name);
        let descriptor = self.pool.utf8(&descriptor);
        let signature = self.member_signature(known, true)?;
        let mut out = Out::default();
        if let Some(a) = known.get("ConstantValue") {
            let value = self.constant(self.class.constant(self.class.u16(a.at)?)?);
            let index = self.pool.constant(&value);
            out.add("ConstantValue", index.to_be_bytes().to_vec());
        }
        write_marks(signature, access, &mut out);
        let annotations = self.annotations(known)?;
        write_annotations(annotations, &mut out);
        out.unknown(&known.unknown);
        Some(([access as u16, name, descriptor], out))
    }

    fn method_out(
        &mut self,
        method: &Member<'a>,
        fix: Option<&Synthetic>,
    ) -> Option<([u16; 3], Out<'a>)> {
        let class = self.class;
        let known = Known::sort(&method.attributes);
        let access = flags(method.access, &known);
        let new_name = self.method(self.own, method.name, method.descriptor);
        let new_descriptor = self.descriptor(method.descriptor);
        let name = self.pool.utf8(&new_name);
        let descriptor = self.pool.utf8(&new_descriptor);
        let signature = self.member_signature(&known, false)?;
        let mut thrown = Vec::new();
        if let Some(a) = known.get("Exceptions") {
            for i in 0..class.u16(a.at)? {
                thrown.push(self.put_class(class.class(a.at + 2 + 2 * i)?));
            }
        }
        if access & 0x500 != 0 {
            self.note_abstract(method, &new_name, &new_descriptor)?;
        }
        let mut parameters = None;
        if let Some(a) = known.get("MethodParameters") {
            let count = class.u8(a.at)?;
            let mut bytes = vec![count as u8];
            for i in 0..count {
                let at = a.at + 1 + 4 * i;
                let name = match class.some_text(at)? {
                    Some(name) => self.pool.utf8(name),
                    None => 0,
                };
                bytes.extend_from_slice(&name.to_be_bytes());
                bytes.extend_from_slice(&(class.u16(at + 2)? as u16).to_be_bytes());
            }
            parameters = (count > 0).then_some(bytes);
        }
        let default = match known.get("AnnotationDefault") {
            Some(a) => {
                let mut bytes = Vec::new();
                self.note_value(a.at, &mut bytes, 0)?;
                Some(bytes)
            }
            None => None,
        };
        let annotations = self.annotations(&known)?;
        let mut visible = self.parameter_notes(method, known.get(VISIBLE_PARAMETERS))?;
        let mut invisible = self.parameter_notes(method, known.get(INVISIBLE_PARAMETERS))?;
        if let Some(fix) = fix.filter(|fix| fix.concerns(method)) {
            fix.apply(&mut visible, &mut invisible)?;
        }
        let code = match known.get("Code") {
            Some(a) => Some(self.code(method, a)?),
            None => None,
        };

        let mut out = Out::default();
        if let Some((bytes, own)) = code {
            out.list.push((b"Code".into(), bytes, Inner::Code(own)));
        }
        if !thrown.is_empty() {
            let mut bytes = (thrown.len() as u16).to_be_bytes().to_vec();
            bytes.extend(thrown.iter().flat_map(|i| i.to_be_bytes()));
            out.add("Exceptions", bytes);
        }
        write_marks(signature, access, &mut out);
        write_annotations(annotations, &mut out);
        if let Some(notes) = visible {
            notes.write(VISIBLE_PARAMETERS, &mut out)?;
        }
        if let Some(notes) = invisible {
            notes.write(INVISIBLE_PARAMETERS, &mut out)?;
        }
        if let Some(bytes) = default {
            out.add("AnnotationDefault", bytes);
        }
        if let Some(bytes) = parameters {
            out.add("MethodParameters", bytes);
        }
        out.unknown(&known.unknown);
        Some(([access as u16, name, descriptor], out))
    }

    /// The line of `fernflower_abstract_parameter_names.txt` for an abstract method.
    fn note_abstract(&mut self, method: &Member<'a>, name: &[u8], new: &[u8]) -> Option<()> {
        let Some(names) = self.names() else {
            return Some(());
        };
        let types = argument_types(method.descriptor)?;
        if types.is_empty() {
            return Some(());
        }
        let mut line = String::new();
        for part in [&*names.type_name(self.own), name, new] {
            line.push_str(std::str::from_utf8(part).ok()?);
            line.push(' ');
        }
        let mut slot = usize::from(method.access & STATIC == 0);
        let mut all = Vec::new();
        for kind in types {
            let name = names.parameter(self.own, method.name, method.descriptor, slot);
            all.push(match name {
                Some(name) => String::from_utf8(name).ok()?,
                None => format!("var{slot}"),
            });
            slot += slots(kind);
        }
        line.push_str(&all.join(" "));
        self.parameters.push(line);
        Some(())
    }

    /// All four kinds, in the order of [`ANNOTATIONS`].
    fn annotations(&mut self, known: &Known<'a>) -> Option<[Notes; 4]> {
        let mut all: [Notes; 4] = Default::default();
        for (kind, name) in ANNOTATIONS.iter().enumerate() {
            let Some(a) = known.get(name) else {
                continue;
            };
            let mut at = a.at + 2;
            for _ in 0..self.class.u16(a.at)? {
                let mut note = Vec::new();
                if kind >= 2 {
                    let end = self.target_end(at)?;
                    note.extend_from_slice(self.class.bytes.get(at..end)?);
                    at = end;
                }
                at = self.note(at, &mut note, 0)?;
                all[kind].add(&note);
            }
        }
        Some(all)
    }

    /// Where the target and the path of a type annotation end.
    fn target_end(&self, at: usize) -> Option<usize> {
        let path = match self.class.u8(at)? {
            0x00 | 0x01 | 0x16 => at + 2,
            0x13..=0x15 => at + 1,
            0x10..=0x12 | 0x17 | 0x42..=0x46 => at + 3,
            0x47..=0x4b => at + 4,
            0x40 | 0x41 => at + 3 + 6 * self.class.u16(at + 1)?,
            _ => return None,
        };
        Some(path + 1 + 2 * self.class.u8(path)?)
    }

    /// One annotation: its type, then its named values.
    fn note(&mut self, at: usize, out: &mut Vec<u8>, depth: usize) -> Option<usize> {
        let kind = self.class.text(at)?;
        let descriptor = self.descriptor(kind);
        let index = self.pool.utf8(&descriptor);
        out.extend_from_slice(&index.to_be_bytes());
        let count = self.class.u16(at + 2)?;
        out.extend_from_slice(&(count as u16).to_be_bytes());
        let mut at = at + 4;
        for _ in 0..count {
            let name = self.class.text(at)?;
            let name = match self.names() {
                Some(names) => names.annotation_value(kind, name),
                None => name.into(),
            };
            let name = self.pool.utf8(&name);
            out.extend_from_slice(&name.to_be_bytes());
            at = self.note_value(at + 2, out, depth + 1)?;
        }
        Some(at)
    }

    fn note_value(&mut self, at: usize, out: &mut Vec<u8>, depth: usize) -> Option<usize> {
        if depth > 32 {
            return None;
        }
        let class = self.class;
        let tag = *class.bytes.get(at)?;
        out.push(tag);
        let at = at + 1;
        let index = match tag {
            b'B' | b'C' | b'S' | b'Z' => {
                let Constant::Int(value) = class.constant(class.u16(at)?)? else {
                    return None;
                };
                self.pool.integer(match tag {
                    b'B' => i32::from(value as i8),
                    b'C' => i32::from(value as u16),
                    b'S' => i32::from(value as i16),
                    _ => i32::from(value != 0),
                })
            }
            b'D' | b'F' | b'I' | b'J' => self.pool.constant(&class.constant(class.u16(at)?)?),
            b's' => self.pool.utf8(class.text(at)?),
            b'c' => {
                let descriptor = self.descriptor(class.text(at)?);
                self.pool.utf8(&descriptor)
            }
            b'e' => {
                let descriptor = self.descriptor(class.text(at)?);
                let index = self.pool.utf8(&descriptor);
                out.extend_from_slice(&index.to_be_bytes());
                let index = self.pool.utf8(class.text(at + 2)?);
                out.extend_from_slice(&index.to_be_bytes());
                return Some(at + 4);
            }
            b'@' => return self.note(at, out, depth + 1),
            b'[' => {
                let count = class.u16(at)?;
                out.extend_from_slice(&(count as u16).to_be_bytes());
                let mut at = at + 2;
                for _ in 0..count {
                    at = self.note_value(at, out, depth + 1)?;
                }
                return Some(at);
            }
            _ => return None,
        };
        out.extend_from_slice(&index.to_be_bytes());
        Some(at + 2)
    }

    fn parameter_notes(
        &mut self,
        method: &Member<'a>,
        attribute: Option<Attribute<'a>>,
    ) -> Option<Option<ParameterNotes>> {
        let Some(a) = attribute else {
            return Some(None);
        };
        let count = self.class.u8(a.at)?;
        let mut each = vec![Vec::new(); argument_types(method.descriptor)?.len()];
        let mut at = a.at + 1;
        for i in 0..count {
            let notes = self.class.u16(at)?;
            at += 2;
            for _ in 0..notes {
                let mut note = Vec::new();
                at = self.note(at, &mut note, 0)?;
                each.get_mut(i)?.push(note);
            }
        }
        Some(Some(ParameterNotes { count, each }))
    }

    /// Whether constructors here have parameters that only the compiler sees, and
    /// annotations that stand one place off because of it.
    fn annotation_fix(
        &mut self,
        access: u32,
        inner: &[InnerClass<'a>],
        methods: &[Member<'a>],
    ) -> Option<Option<Synthetic>> {
        let Change::Annotations(how) = self.change else {
            return Some(None);
        };
        let first = if access & ENUM != 0 {
            b"Ljava/lang/String;I".to_vec()
        } else {
            let own = inner.iter().find(|i| i.name == self.own);
            let Some(own) = own.filter(|i| i.access & (STATIC | INTERFACE) == 0 && i.named) else {
                return Some(None);
            };
            let outer = match own.outer {
                Some(outer) => outer,
                None => match self.own.iter().rposition(|b| *b == b'$') {
                    Some(at) => &self.own[..at],
                    None => return Some(None),
                },
            };
            [b"L", outer, b";"].concat()
        };
        let fix = Synthetic {
            count: argument_types(&[b"(", first.as_slice(), b")"].concat())?.len(),
            first,
            how: *how,
        };
        for method in methods.iter().filter(|m| fix.concerns(m)) {
            let known = Known::sort(&method.attributes);
            let all = argument_types(method.descriptor)?.len();
            for name in [VISIBLE_PARAMETERS, INVISIBLE_PARAMETERS] {
                if let Some(a) = known.get(name) {
                    self.changed |= self.class.u8(a.at)? == all;
                }
            }
        }
        Some(Some(fix))
    }

    fn code(&mut self, method: &Member<'a>, code: Attribute<'a>) -> Option<(Vec<u8>, Out<'a>)> {
        Code::read(self.class, code)?.write(self, method)
    }
}

struct InnerClass<'a> {
    name: &'a [u8],
    outer: Option<&'a [u8]>,
    named: bool,
    access: u32,
    bytes: [u8; 8],
}

/// The parameters a constructor begins with that are not in the game's source.
struct Synthetic {
    first: Vec<u8>,
    count: usize,
    how: AnnotationFix,
}

impl Synthetic {
    fn concerns(&self, method: &Member<'_>) -> bool {
        method.name == b"<init>"
            && method
                .descriptor
                .strip_prefix(b"(")
                .is_some_and(|d| d.starts_with(&self.first))
    }

    fn apply(
        &self,
        visible: &mut Option<ParameterNotes>,
        invisible: &mut Option<ParameterNotes>,
    ) -> Option<()> {
        if self.how == AnnotationFix::Every {
            for notes in [visible, invisible].into_iter().flatten() {
                notes.each.drain(..self.count);
                notes.count = notes.each.len();
            }
            return Some(());
        }
        // The newer tool holds one annotation for each parameter, of either kind, and
        // looks at the count it read last.
        if visible.is_some() && invisible.is_some() {
            return None;
        }
        for notes in [visible, invisible].into_iter().flatten() {
            if notes.each.iter().any(|n| n.len() > 1) {
                return None;
            }
            let any = notes.each.iter().any(|n| !n.is_empty());
            if any && notes.count == notes.each.len() {
                notes.each.drain(..self.count);
                notes.count = notes.each.len();
                // It leaves the place of the parameters it took at the end.
                notes.each.resize(notes.count + self.count, Vec::new());
            }
        }
        Some(())
    }
}

/// The attributes ASM reads itself, and the rest.
struct Known<'a> {
    known: Vec<Attribute<'a>>,
    unknown: Vec<Attribute<'a>>,
}

impl<'a> Known<'a> {
    fn sort(attributes: &[Attribute<'a>]) -> Self {
        const NAMES: [&str; 27] = [
            "AnnotationDefault",
            "BootstrapMethods",
            "Code",
            "ConstantValue",
            "Deprecated",
            "EnclosingMethod",
            "Exceptions",
            "InnerClasses",
            "MethodParameters",
            "Module",
            "ModuleMainClass",
            "ModulePackages",
            "NestHost",
            "NestMembers",
            "PermittedSubclasses",
            "Record",
            "RuntimeInvisibleAnnotations",
            "RuntimeInvisibleParameterAnnotations",
            "RuntimeInvisibleTypeAnnotations",
            "RuntimeVisibleAnnotations",
            "RuntimeVisibleParameterAnnotations",
            "RuntimeVisibleTypeAnnotations",
            "Signature",
            "SourceDebugExtension",
            "SourceFile",
            "StackMapTable",
            "Synthetic",
        ];
        let (known, unknown) = attributes
            .iter()
            .partition(|a| NAMES.iter().any(|name| name.as_bytes() == a.name));
        Self { known, unknown }
    }

    fn get(&self, name: &str) -> Option<Attribute<'a>> {
        self.known
            .iter()
            .find(|a| a.name == name.as_bytes())
            .copied()
    }
}

fn flags(access: u32, known: &Known<'_>) -> u32 {
    let mut access = access;
    if known.get("Deprecated").is_some() {
        access |= DEPRECATED;
    }
    if known.get("Synthetic").is_some() {
        access |= 0x1000;
    }
    access
}

fn write_marks(signature: Option<u16>, access: u32, out: &mut Out<'_>) {
    if let Some(index) = signature {
        out.add("Signature", index.to_be_bytes().to_vec());
    }
    if access & DEPRECATED != 0 {
        out.add("Deprecated", Vec::new());
    }
}

fn write_annotations(annotations: [Notes; 4], out: &mut Out<'_>) {
    for (notes, name) in annotations.into_iter().zip(ANNOTATIONS) {
        notes.write(name, out);
    }
}

/// The first letter of each argument's type in a method's descriptor.
pub(super) fn argument_types(descriptor: &[u8]) -> Option<Vec<u8>> {
    let mut types = Vec::new();
    let mut at = 1;
    loop {
        let first = *descriptor.get(at)?;
        if first == b')' {
            return Some(types);
        }
        at = after_type(descriptor, at)?;
        types.push(first);
    }
}

/// How many places a value of this type takes among a method's variables.
pub(super) fn slots(kind: u8) -> usize {
    if matches!(kind, b'J' | b'D') { 2 } else { 1 }
}

/// A method's code. Its instructions keep their order, but one that loads a constant
/// grows or shrinks with the constant's number, so every place in the code may move.
struct Code<'w, 'a> {
    class: &'w Class<'a>,
    stack: u16,
    locals: u16,
    start: usize,
    length: usize,
    handlers: usize,
    attributes: Vec<Attribute<'a>>,
}

const NOWHERE: u32 = u32::MAX;

/// A place in the code to fill once all places are known.
struct Jump {
    from: usize,
    at: usize,
    to: usize,
    wide: bool,
}

impl<'w, 'a> Code<'w, 'a> {
    fn read(class: &'w Class<'a>, code: Attribute<'a>) -> Option<Self> {
        let at = code.at;
        let length = usize::try_from(class.i32(at + 4)?).ok()?;
        if length == 0 || length > 0xffff {
            return None;
        }
        let handlers = at + 8 + length;
        let (attributes, _) = class.attributes(handlers + 4 + 8 * class.u16(handlers)?)?;
        Some(Self {
            class,
            stack: class.u16(at)? as u16,
            locals: class.u16(at + 2)? as u16,
            start: at + 8,
            length,
            handlers,
            attributes,
        })
    }

    fn attribute(&self, name: &str) -> Option<Attribute<'a>> {
        self.attributes
            .iter()
            .find(|a| a.name == name.as_bytes())
            .copied()
    }

    fn write(self, w: &mut Writer<'_, 'a>, method: &Member<'a>) -> Option<(Vec<u8>, Out<'a>)> {
        let class = self.class;
        let mut caught = Vec::new();
        for i in 0..class.u16(self.handlers)? {
            let at = self.handlers + 2 + 8 * i;
            let kind = match class.some_class(at + 6)? {
                Some(name) => w.put_class(name),
                None => 0,
            };
            caught.push((class.u16(at)?, class.u16(at + 2)?, class.u16(at + 4)?, kind));
        }
        let mut visible = TypeNotes::read(&self, w, ANNOTATIONS[2])?;
        let mut invisible = TypeNotes::read(&self, w, ANNOTATIONS[3])?;
        let mut frames = Frames::new(class, self.attribute("StackMapTable"));
        if self.attribute("StackMap").is_some() {
            return None;
        }

        let mut places = vec![NOWHERE; self.length + 1];
        let mut out: Vec<u8> = Vec::with_capacity(self.length + 8);
        let mut jumps = Vec::new();
        let mut at = 0;
        while at < self.length {
            places[at] = out.len() as u32;
            frames.visit(at, out.len(), &places, w)?;
            let begins = out.len();
            let next = self.instruction(at, &mut out, &mut jumps, w)?;
            visible.visit(at, begins, w)?;
            invisible.visit(at, begins, w)?;
            at = next;
        }
        if at != self.length || out.len() > 0xffff {
            return None;
        }
        places[at] = out.len() as u32;
        let place = |at: usize| -> Option<u16> {
            let place = *places.get(at)?;
            (place != NOWHERE).then_some(place as u16)
        };
        for jump in jumps {
            let far = i32::from(place(jump.to)?) - jump.from as i32;
            if jump.wide {
                out[jump.at..jump.at + 4].copy_from_slice(&far.to_be_bytes());
            } else {
                // ASM turns a jump that became too far into other instructions.
                let far = i16::try_from(far).ok()?;
                out[jump.at..jump.at + 2].copy_from_slice(&far.to_be_bytes());
            }
        }

        let (variables, types) = self.variables(w, method, &place)?;
        visible.variables(&place, w)?;
        invisible.variables(&place, w)?;

        let mut bytes = Vec::with_capacity(out.len() + 32);
        bytes.extend_from_slice(&self.stack.to_be_bytes());
        bytes.extend_from_slice(&self.locals.to_be_bytes());
        bytes.extend_from_slice(&(out.len() as u32).to_be_bytes());
        bytes.extend_from_slice(&out);
        bytes.extend_from_slice(&(caught.len() as u16).to_be_bytes());
        for (start, end, handler, kind) in caught {
            for part in [place(start)?, place(end)?, place(handler)?, kind] {
                bytes.extend_from_slice(&part.to_be_bytes());
            }
        }
        let mut own = Out::default();
        frames.write(&mut own);
        table("LineNumberTable", self.lines(&place)?, 4, &mut own)?;
        table("LocalVariableTable", variables, 10, &mut own)?;
        table("LocalVariableTypeTable", types, 10, &mut own)?;
        visible.notes.write(ANNOTATIONS[2], &mut own);
        invisible.notes.write(ANNOTATIONS[3], &mut own);
        let unknown: Vec<_> = self
            .attributes
            .iter()
            .filter(|a| {
                ![
                    "StackMapTable",
                    "LineNumberTable",
                    "LocalVariableTable",
                    "LocalVariableTypeTable",
                    ANNOTATIONS[2],
                    ANNOTATIONS[3],
                ]
                .iter()
                .any(|name| name.as_bytes() == a.name)
            })
            .copied()
            .collect();
        own.unknown(&unknown);
        Some((bytes, own))
    }

    /// Lines come in the order of the code; ASM leaves out one at no instruction.
    fn lines(&self, place: &impl Fn(usize) -> Option<u16>) -> Option<Vec<u8>> {
        let mut lines = Vec::new();
        for a in self
            .attributes
            .iter()
            .filter(|a| a.name == b"LineNumberTable")
        {
            for i in 0..self.class.u16(a.at)? {
                let at = a.at + 2 + 4 * i;
                lines.push((self.class.u16(at)?, self.class.u16(at + 2)?));
            }
        }
        lines.sort_by_key(|(at, _)| *at);
        let mut bytes = Vec::with_capacity(lines.len() * 4);
        let mut last = None;
        for (at, line) in lines {
            // A first line 0 means none to ASM.
            if last != Some(at) && line == 0 {
                continue;
            }
            last = Some(at);
            if let Some(new) = place(at).filter(|_| at < self.length) {
                bytes.extend_from_slice(&new.to_be_bytes());
                bytes.extend_from_slice(&(line as u16).to_be_bytes());
            }
        }
        Some(bytes)
    }

    /// The table of variables, and the one of those with a generic type.
    fn variables(
        &self,
        w: &mut Writer<'_, 'a>,
        method: &Member<'a>,
        place: &impl Fn(usize) -> Option<u16>,
    ) -> Option<(Vec<u8>, Vec<u8>)> {
        let class = self.class;
        let (mut variables, mut types) = (Vec::new(), Vec::new());
        let Some(table) = self.attribute("LocalVariableTable") else {
            return Some((variables, types));
        };
        let mut generic = Vec::new();
        if let Some(a) = self.attribute("LocalVariableTypeTable") {
            for i in 0..class.u16(a.at)? {
                let at = a.at + 2 + 10 * i;
                generic.push((class.u16(at)?, class.u16(at + 8)?, class.text(at + 6)?));
            }
        }
        let mut renamed = std::collections::HashMap::new();
        for i in 0..class.u16(table.at)? {
            let at = table.at + 2 + 10 * i;
            let start = class.u16(at)?;
            let end = start + class.u16(at + 2)?;
            let slot = class.u16(at + 8)?;
            let name = class.text(at + 4)?;
            let mut name: Text<'_> = name.into();
            let new = w
                .names()
                .and_then(|n| n.parameter(w.own, method.name, method.descriptor, slot));
            if let Some(new) = new {
                name = new.into();
            }
            if matches!(w.change, Change::Variables) && !is_java_name(&name) {
                w.changed = true;
                let version = renamed.entry(slot).or_insert(0);
                *version += 1;
                name = format!("lvt_{slot}_{version}_").into_bytes().into();
            }
            let descriptor = w.descriptor(class.text(at + 6)?);
            let signature = generic
                .iter()
                .rev()
                .find(|(at, of, _)| *at == start && *of == slot);
            let from = place(start)?;
            let range = [from, place(end)?.checked_sub(from)?];
            let mut row = |to: &mut Vec<u8>, kind: &[u8]| {
                let parts = [
                    range[0],
                    range[1],
                    w.pool.utf8(&name),
                    w.pool.utf8(kind),
                    slot as u16,
                ];
                to.extend(parts.iter().flat_map(|p| p.to_be_bytes()));
            };
            if let Some((_, _, signature)) = signature {
                let new = match w.change {
                    Change::Names(names) => names.signature(signature, true)?,
                    _ => signature.to_vec(),
                };
                row(&mut types, &new);
            }
            row(&mut variables, &descriptor);
        }
        Some((variables, types))
    }

    /// Copies the instruction at `at` and gives the place of the next one.
    fn instruction(
        &self,
        at: usize,
        out: &mut Vec<u8>,
        jumps: &mut Vec<Jump>,
        w: &mut Writer<'_, 'a>,
    ) -> Option<usize> {
        let class = self.class;
        let here = self.start + at;
        let opcode = *class.bytes.get(here)?;
        let from = out.len();
        let copy = |out: &mut Vec<u8>, length: usize| {
            out.extend_from_slice(class.bytes.get(here..here + length)?);
            Some(at + length)
        };
        let indexed = |out: &mut Vec<u8>, index: u16| {
            out.push(opcode);
            out.extend_from_slice(&index.to_be_bytes());
        };
        let target = |far: i32| usize::try_from(i32::try_from(at).ok()?.checked_add(far)?).ok();
        match opcode {
            // One byte: no operand, or a variable named by the opcode.
            0x00..=0x0f
            | 0x1a..=0x35
            | 0x3b..=0x83
            | 0x85..=0x98
            | 0xac..=0xb1
            | 0xbe
            | 0xbf
            | 0xc2
            | 0xc3 => copy(out, 1),
            // bipush, newarray, ret.
            0x10 | 0xbc => copy(out, 2),
            0xa9 => copy(out, 2),
            // sipush.
            0x11 => copy(out, 3),
            // A load or store of a variable: ASM takes the short form where there is one.
            0x15..=0x19 | 0x36..=0x3a => {
                self.variable(opcode, class.u8(here + 1)?, out);
                Some(at + 2)
            }
            // iinc.
            0x84 => copy(out, 3),
            // wide.
            0xc4 => {
                let real = *class.bytes.get(here + 1)?;
                let slot = class.u16(here + 2)?;
                match real {
                    0x84 => {
                        let by = class.i16(here + 4)?;
                        if slot > 255 || i8::try_from(by).is_err() {
                            copy(out, 6)
                        } else {
                            out.extend_from_slice(&[real, slot as u8, by as i8 as u8]);
                            Some(at + 6)
                        }
                    }
                    0x15..=0x19 | 0x36..=0x3a => {
                        self.variable(real, slot, out);
                        Some(at + 4)
                    }
                    _ => None,
                }
            }
            // ldc, ldc_w, ldc2_w.
            0x12..=0x14 => {
                let index = if opcode == 0x12 {
                    class.u8(here + 1)?
                } else {
                    class.u16(here + 1)?
                };
                let value = w.constant(class.constant(index)?);
                let double = match &value {
                    Constant::Long(_) | Constant::Double(_) => true,
                    Constant::Dynamic(d) => matches!(d.descriptor.first(), Some(b'J' | b'D')),
                    _ => false,
                };
                let index = w.pool.constant(&value);
                match (double, u8::try_from(index)) {
                    (false, Ok(index)) => out.extend_from_slice(&[0x12, index]),
                    _ => {
                        out.push(if double { 0x14 } else { 0x13 });
                        out.extend_from_slice(&index.to_be_bytes());
                    }
                }
                Some(at + if opcode == 0x12 { 2 } else { 3 })
            }
            // Jumps.
            0x99..=0xa8 | 0xc6 | 0xc7 => {
                jumps.push(Jump {
                    from,
                    at: from + 1,
                    to: target(class.i16(here + 1)?)?,
                    wide: false,
                });
                copy(out, 3)
            }
            0xc8 | 0xc9 => {
                jumps.push(Jump {
                    from,
                    at: from + 1,
                    to: target(class.i32(here + 1)?)?,
                    wide: true,
                });
                copy(out, 5)
            }
            // tableswitch, lookupswitch.
            0xaa | 0xab => {
                let mut read = here + 4 - (at & 3);
                out.push(opcode);
                while !out.len().is_multiple_of(4) {
                    out.push(0);
                }
                let mut jump = |out: &mut Vec<u8>, read: usize| -> Option<()> {
                    jumps.push(Jump {
                        from,
                        at: out.len(),
                        to: target(class.i32(read)?)?,
                        wide: true,
                    });
                    out.extend_from_slice(&[0; 4]);
                    Some(())
                };
                jump(out, read)?;
                let first = class.i32(read + 4)?;
                out.extend_from_slice(&first.to_be_bytes());
                read += 8;
                if opcode == 0xaa {
                    let last = class.i32(read)?;
                    out.extend_from_slice(&last.to_be_bytes());
                    read += 4;
                    let count = i64::from(last) - i64::from(first) + 1;
                    for _ in 0..usize::try_from(count).ok()? {
                        jump(out, read)?;
                        read += 4;
                    }
                } else {
                    for _ in 0..usize::try_from(first).ok()? {
                        out.extend_from_slice(&class.i32(read)?.to_be_bytes());
                        jump(out, read + 4)?;
                        read += 8;
                    }
                }
                Some(read - self.start)
            }
            // Fields and methods.
            0xb2..=0xb9 => {
                let (_, item) = class.item(class.u16(here + 1)?)?;
                let (tag, owner, name, descriptor) = class.member_at(item)?;
                let (new_name, tag) = if opcode < 0xb6 {
                    (w.field(owner, name, descriptor), pool::FIELD)
                } else if tag == pool::INTERFACE_METHOD {
                    (w.method(owner, name, descriptor), tag)
                } else {
                    (w.method(owner, name, descriptor), pool::METHOD)
                };
                let owner = w.type_name(owner);
                let descriptor = w.descriptor(descriptor);
                let index = w.pool.member(tag, &owner, &new_name, &descriptor);
                indexed(out, index);
                if opcode != 0xb9 {
                    return Some(at + 3);
                }
                let count = argument_types(&descriptor)?.into_iter().map(slots);
                out.extend_from_slice(&[(1 + count.sum::<usize>()) as u8, 0]);
                Some(at + 5)
            }
            // invokedynamic.
            0xba => {
                let (tag, item) = class.item(class.u16(here + 1)?)?;
                (tag == pool::INVOKE_DYNAMIC).then_some(())?;
                let value = self.lambda(class.dynamic(item, 0)?, w)?;
                let index = w.pool.dynamic(pool::INVOKE_DYNAMIC, &value);
                indexed(out, index);
                out.extend_from_slice(&[0, 0]);
                Some(at + 5)
            }
            // new, anewarray, checkcast, instanceof, multianewarray.
            0xbb | 0xbd | 0xc0 | 0xc1 | 0xc5 => {
                let index = w.put_class(class.class(here + 1)?);
                indexed(out, index);
                if opcode == 0xc5 {
                    out.push(class.u8(here + 3)? as u8);
                    return Some(at + 4);
                }
                Some(at + 3)
            }
            _ => None,
        }
    }

    fn variable(&self, opcode: u8, slot: usize, out: &mut Vec<u8>) {
        let short = slot as u8;
        if slot < 4 {
            let first = if opcode < 0x36 {
                0x1a + ((opcode - 0x15) << 2)
            } else {
                0x3b + ((opcode - 0x36) << 2)
            };
            out.push(first + short);
        } else if slot < 256 {
            out.extend_from_slice(&[opcode, short]);
        } else {
            out.extend_from_slice(&[0xc4, opcode]);
            out.extend_from_slice(&(slot as u16).to_be_bytes());
        }
    }

    /// A lambda carries the name of the method it stands for, which has no owner in the
    /// class file: the type it is made as is the owner.
    fn lambda(&self, value: Dynamic, w: &Writer<'_, 'a>) -> Option<Dynamic> {
        if w.names().is_none() {
            return Some(value);
        }
        const LOOKUP: &[u8] = b"(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;";
        const PLAIN: &[u8] = b"Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/CallSite;";
        const OTHER: &[u8] = b"[Ljava/lang/Object;)Ljava/lang/invoke/CallSite;";
        let maker = &value.maker;
        let rest = maker.descriptor.strip_prefix(LOOKUP);
        let is_lambda = maker.kind == 6
            && !maker.interface
            && maker.owner == b"java/lang/invoke/LambdaMetafactory"
            && ((maker.name == b"metafactory" && rest == Some(PLAIN))
                || (maker.name == b"altMetafactory" && rest == Some(OTHER)));
        let mut name = value.name.clone();
        if is_lambda {
            let end = value.descriptor.iter().rposition(|b| *b == b')')?;
            let returned = &value.descriptor[end + 1..];
            if let (Some(owner), Some(Constant::MethodType(kind))) = (
                returned
                    .strip_prefix(b"L")
                    .and_then(|r| r.strip_suffix(b";")),
                value.arguments.first(),
            ) {
                name = w.method(owner, &value.name, kind).into_owned();
            } else {
                return None;
            }
        }
        Some(Dynamic {
            name,
            descriptor: w.descriptor(&value.descriptor).into_owned(),
            maker: w.handle(maker),
            arguments: value.arguments.into_iter().map(|a| w.constant(a)).collect(),
        })
    }
}

/// None: more rows, put together from several tables, than one may have.
fn table(name: &'static str, rows: Vec<u8>, width: usize, out: &mut Out<'_>) -> Option<()> {
    if !rows.is_empty() {
        let count = u16::try_from(rows.len() / width).ok()?;
        let mut bytes = count.to_be_bytes().to_vec();
        bytes.extend_from_slice(&rows);
        out.add(name, bytes);
    }
    Some(())
}

/// Whether Java code could name a variable this way.
fn is_java_name(name: &[u8]) -> bool {
    let Ok(name) = std::str::from_utf8(name) else {
        return false;
    };
    let mut letters = name.chars();
    letters
        .next()
        .is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '$'))
        && letters.all(|c| c.is_alphanumeric() || matches!(c, '_' | '$'))
}

/// The table of what the variables and the stack hold where jumps land.
struct Frames<'w, 'a> {
    class: &'w Class<'a>,
    /// Where the next one is read, and how many are left.
    at: usize,
    left: usize,
    /// The place in the code of the one read, its kind and where its values begin.
    next: Option<(usize, u8, usize)>,
    begun: bool,
    out: Vec<u8>,
    count: u16,
    last: usize,
}

impl<'w, 'a> Frames<'w, 'a> {
    fn new(class: &'w Class<'a>, table: Option<Attribute<'a>>) -> Self {
        let left = table.and_then(|a| class.u16(a.at)).unwrap_or(0);
        Self {
            class,
            at: table.map_or(0, |a| a.at + 2),
            left,
            next: None,
            begun: false,
            out: Vec::new(),
            count: 0,
            last: 0,
        }
    }

    fn read_next(&mut self) -> Option<()> {
        let before = self.next.map(|(place, _, _)| place);
        self.next = None;
        if self.left == 0 {
            return Some(());
        }
        self.left -= 1;
        let kind = self.class.u8(self.at)? as u8;
        let (delta, values) = match kind {
            0..=127 => (usize::from(kind & 63), self.at + 1),
            247..=255 => (self.class.u16(self.at + 1)?, self.at + 3),
            _ => return None,
        };
        let place = before.map_or(delta, |b| b + delta + 1);
        self.next = Some((place, kind, values));
        self.at = match kind {
            0..=63 | 248..=251 => values,
            64..=127 | 247 => self.skip(values, 1)?,
            252..=254 => self.skip(values, usize::from(kind - 251))?,
            _ => {
                let at = self.skip(values + 2, self.class.u16(values)?)?;
                self.skip(at + 2, self.class.u16(at)?)?
            }
        };
        Some(())
    }

    fn skip(&self, mut at: usize, count: usize) -> Option<usize> {
        for _ in 0..count {
            at += if self.class.u8(at)? >= 7 { 3 } else { 1 };
        }
        Some(at)
    }

    /// Writes the frame at the instruction that stood at `at` and now stands at `now`.
    fn visit(
        &mut self,
        at: usize,
        now: usize,
        places: &[u32],
        w: &mut Writer<'_, 'a>,
    ) -> Option<()> {
        if !self.begun {
            self.begun = true;
            self.read_next()?;
        }
        while let Some((place, kind, values)) = self.next.filter(|(place, _, _)| *place <= at) {
            // One between two instructions never comes in ASM, nor any after it.
            if place < at {
                return None;
            }
            let delta = if self.count == 0 {
                now
            } else {
                (now - self.last).checked_sub(1)?
            };
            let short = u8::try_from(delta).ok().filter(|d| *d < 64);
            let long = (delta as u16).to_be_bytes();
            let mut put = |head: u8| {
                self.out.push(head);
                self.out.extend_from_slice(&long);
            };
            match kind {
                0..=63 | 251 => match short {
                    Some(delta) => self.out.push(delta),
                    None => put(251),
                },
                64..=127 | 247 => {
                    match short {
                        Some(delta) => self.out.push(64 + delta),
                        None => put(247),
                    }
                    self.values(values, 1, places, w)?;
                }
                248..=250 => put(kind),
                252..=254 => {
                    put(kind);
                    self.values(values, usize::from(kind - 251), places, w)?;
                }
                _ => {
                    put(255);
                    let mut at = values;
                    for _ in 0..2 {
                        let count = self.class.u16(at)?;
                        self.out.extend_from_slice(&(count as u16).to_be_bytes());
                        at = self.values(at + 2, count, places, w)?;
                    }
                }
            }
            self.count += 1;
            self.last = now;
            self.read_next()?;
        }
        Some(())
    }

    fn values(
        &mut self,
        mut at: usize,
        count: usize,
        places: &[u32],
        w: &mut Writer<'_, 'a>,
    ) -> Option<usize> {
        for _ in 0..count {
            let kind = self.class.u8(at)? as u8;
            self.out.push(kind);
            let value = match kind {
                0..=6 => {
                    at += 1;
                    continue;
                }
                7 => w.put_class(self.class.class(at + 1)?),
                // An object not ready yet, named by the instruction that made it. ASM's
                // versions differ on one that comes later in the code.
                8 => {
                    let place = *places.get(self.class.u16(at + 1)?)?;
                    (place != NOWHERE).then_some(place as u16)?
                }
                _ => return None,
            };
            self.out.extend_from_slice(&value.to_be_bytes());
            at += 3;
        }
        Some(at)
    }

    fn write(self, out: &mut Out<'_>) {
        if self.count > 0 {
            let mut bytes = self.count.to_be_bytes().to_vec();
            bytes.extend_from_slice(&self.out);
            out.add("StackMapTable", bytes);
        }
    }
}

/// The type annotations inside a method's code, of one kind.
struct TypeNotes {
    /// Where each one begins in the class.
    all: Vec<usize>,
    next: usize,
    notes: Notes,
}

impl TypeNotes {
    fn read<'a>(code: &Code<'_, 'a>, w: &mut Writer<'_, 'a>, name: &str) -> Option<Self> {
        let mut read = Self {
            all: Vec::new(),
            next: 0,
            notes: Notes::default(),
        };
        let Some(a) = code.attribute(name) else {
            return Some(read);
        };
        let mut at = a.at + 2;
        for _ in 0..code.class.u16(a.at)? {
            read.all.push(at);
            let end = w.target_end(at)?;
            let mut note = code.class.bytes.get(at..end)?.to_vec();
            if code.class.u8(at)? == 0x42 {
                at = w.note(end, &mut note, 0)?;
                read.notes.add(&note);
            } else {
                at = skip_note(code.class, end, 0)?;
            }
        }
        Some(read)
    }

    /// The place of the instruction the next one is about, if it is about one.
    fn instruction(&self, class: &Class<'_>) -> Option<Option<usize>> {
        let Some(at) = self.all.get(self.next) else {
            return Some(None);
        };
        if class.u8(*at)? < 0x43 {
            return Some(None);
        }
        class.u16(at + 1).map(Some)
    }

    fn visit(&mut self, at: usize, now: usize, w: &mut Writer<'_, '_>) -> Option<()> {
        while self.next < self.all.len() {
            let place = self.instruction(w.class)?;
            if place.is_some_and(|place| place > at) {
                break;
            }
            if place == Some(at) {
                let from = self.all[self.next];
                let end = w.target_end(from)?;
                let mut note = w.class.bytes.get(from..end)?.to_vec();
                note[1..3].copy_from_slice(&(now as u16).to_be_bytes());
                w.note(end, &mut note, 0)?;
                self.notes.add(&note);
            }
            self.next += 1;
        }
        Some(())
    }

    fn variables(
        &mut self,
        place: &impl Fn(usize) -> Option<u16>,
        w: &mut Writer<'_, '_>,
    ) -> Option<()> {
        for from in std::mem::take(&mut self.all) {
            if !matches!(w.class.u8(from)?, 0x40 | 0x41) {
                continue;
            }
            let end = w.target_end(from)?;
            let mut note = w.class.bytes.get(from..end)?.to_vec();
            for i in 0..w.class.u16(from + 1)? {
                let at = 3 + 6 * i;
                let start = w.class.u16(from + at)?;
                let stop = place(start + w.class.u16(from + at + 2)?)?;
                let start = place(start)?;
                note[at..at + 2].copy_from_slice(&start.to_be_bytes());
                note[at + 2..at + 4].copy_from_slice(&stop.checked_sub(start)?.to_be_bytes());
            }
            w.note(end, &mut note, 0)?;
            self.notes.add(&note);
        }
        Some(())
    }
}

fn skip_note(class: &Class<'_>, at: usize, depth: usize) -> Option<usize> {
    let count = class.u16(at + 2)?;
    let mut at = at + 4;
    for _ in 0..count {
        at = skip_value(class, at + 2, depth + 1)?;
    }
    Some(at)
}

fn skip_value(class: &Class<'_>, at: usize, depth: usize) -> Option<usize> {
    if depth > 32 {
        return None;
    }
    match *class.bytes.get(at)? {
        b'e' => Some(at + 5),
        b'@' => skip_note(class, at + 1, depth + 1),
        b'[' => {
            let mut next = at + 3;
            for _ in 0..class.u16(at + 1)? {
                next = skip_value(class, next, depth + 1)?;
            }
            Some(next)
        }
        _ => Some(at + 3),
    }
}
