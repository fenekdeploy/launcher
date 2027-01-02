//! The names that the game's classes, fields and methods get, and which method of a
//! class takes its name from a parent: as in the renaming tool of Forge and NeoForge.

use std::borrow::Cow;
use std::collections::HashMap;
use std::collections::hash_map::Entry;

use super::classfile::{Class, argument_types, slots};
use super::jar::Made;

/// The largest file with names (10 MB today).
const MAX_NAMES: u64 = 64 * 1024 * 1024;
pub(super) const NAMES: &str = "the names can't be read";

const STATIC: u32 = 0x8;
const PRIVATE: u32 = 0x2;
const INTERFACE: u32 = 0x200;

type Text = Box<[u8]>;

/// The file with the names, as it is read.
#[derive(Default)]
pub(super) struct Mapping {
    classes: HashMap<Text, NamedClass>,
}

struct NamedClass {
    to: Text,
    fields: HashMap<Text, NamedField>,
    /// By name and descriptor together.
    methods: HashMap<Text, NamedMethod>,
}

struct NamedField {
    to: Text,
    descriptor: Option<Text>,
}

struct NamedMethod {
    from: Text,
    descriptor: Text,
    to: Text,
    parameters: Vec<(usize, Text)>,
    /// Which of its class's methods it was read as, from 0.
    place: usize,
}

fn joined(name: &[u8], descriptor: &[u8]) -> Text {
    [name, descriptor].concat().into()
}

impl NamedClass {
    fn new(to: &str) -> Self {
        Self {
            to: to.as_bytes().into(),
            fields: HashMap::new(),
            methods: HashMap::new(),
        }
    }

    fn field(&mut self, from: &[u8], to: &[u8], descriptor: Option<&[u8]>) {
        let field = NamedField {
            to: to.into(),
            descriptor: descriptor.map(Into::into),
        };
        self.fields.insert(from.into(), field);
    }

    fn method(&mut self, from: &[u8], descriptor: &[u8], to: &[u8]) -> &mut NamedMethod {
        let method = NamedMethod {
            from: from.into(),
            descriptor: descriptor.into(),
            to: to.into(),
            parameters: Vec::new(),
            place: self.methods.len(),
        };
        let entry = self.methods.entry(joined(from, descriptor));
        entry.insert_entry(method).into_mut()
    }
}

impl Mapping {
    /// [`Self::read`] from a file.
    pub fn open(path: &std::path::Path, reverse: bool) -> Made<Self> {
        let size = std::fs::metadata(path).map_err(|_| NAMES)?.len();
        (size <= MAX_NAMES).then_some(()).ok_or(NAMES)?;
        let text = std::fs::read_to_string(path).map_err(|_| NAMES)?;
        Self::read(&text, reverse).ok_or(NAMES)
    }

    /// Whether the file with the names lists this class.
    pub fn has_class(&self, name: &str) -> bool {
        self.classes.contains_key(name.as_bytes())
    }

    /// The names as Forge's tool writes them without comments and types (`--sanitize`): every
    /// class, then its fields and its methods, each by name. Methods of one name come in the
    /// order of Java's `HashMap`.
    pub fn plain(&self) -> Option<String> {
        let text = |bytes| std::str::from_utf8(bytes).ok();
        let mut out = String::new();
        let mut classes: Vec<_> = self.classes.iter().collect();
        classes.sort_unstable_by_key(|(name, _)| *name);
        for (name, class) in classes {
            out.extend([text(name)?, " ", text(&class.to)?, "\n"]);
            let mut fields: Vec<_> = class.fields.iter().collect();
            fields.sort_unstable_by_key(|(name, _)| *name);
            for (name, field) in fields {
                out.extend(["\t", text(name)?, " ", text(&field.to)?, "\n"]);
            }
            let room = java_room(class.methods.len());
            let mut methods: Vec<_> = class.methods.iter().collect();
            methods.sort_unstable_by_key(|(key, m)| (&m.from, java_place(key, room), m.place));
            for (_, method) in methods {
                let (from, descriptor) = (text(&method.from)?, text(&method.descriptor)?);
                out.extend(["\t", from, " ", descriptor, " ", text(&method.to)?, "\n"]);
            }
        }
        Some(out)
    }

    /// Reads the names in the forms that installers give; `None` for another.
    pub fn read(text: &str, reverse: bool) -> Option<Self> {
        let mut lines = text.lines().map(without_comment).filter(|l| !l.is_empty());
        let first = lines.next()?;
        let mapping = if let Some(names) = first.strip_prefix("tsrg2 ") {
            Self::tsrg(names.split(' ').count(), lines)?
        } else if first.contains(" -> ") {
            Self::proguard(std::iter::once(first).chain(lines))?
        } else {
            // The older form has no line of its own at the top.
            Self::tsrg(2, std::iter::once(first).chain(lines))?
        };
        Some(if reverse { mapping.reverse() } else { mapping })
    }

    fn tsrg<'t>(names: usize, lines: impl Iterator<Item = &'t str>) -> Option<Self> {
        if names < 2 {
            return None;
        }
        let mut mapping = Self::default();
        let mut class: Option<&mut NamedClass> = None;
        // The method that the lines of parameters belong to.
        let mut method: Option<Text> = None;
        for line in lines {
            let depth = line.bytes().take_while(|b| *b == b'\t').count();
            let parts: Vec<&str> = line[depth..].split(' ').collect();
            match depth {
                0 => {
                    (parts.len() == names).then_some(())?;
                    method = None;
                    class = None;
                    if !parts[0].ends_with('/') {
                        let entry = mapping.classes.entry(parts[0].as_bytes().into());
                        class = Some(entry.insert_entry(NamedClass::new(parts[1])).into_mut());
                    }
                }
                1 => {
                    let class = class.as_deref_mut()?;
                    let from = parts[0].as_bytes();
                    method = None;
                    if parts.len() == names {
                        class.field(from, parts[1].as_bytes(), None);
                    } else if parts.len() == names + 1 {
                        let (descriptor, to) = (parts[1].as_bytes(), parts[2].as_bytes());
                        if descriptor.starts_with(b"(") {
                            class.method(from, descriptor, to);
                            method = Some(joined(from, descriptor));
                        } else {
                            class.field(from, to, Some(descriptor));
                        }
                    } else {
                        return None;
                    }
                }
                2 => {
                    let methods = &mut class.as_deref_mut()?.methods;
                    let method = methods.get_mut(method.as_ref()?)?;
                    if parts.len() == names + 1 {
                        let index = parts[0].parse().ok()?;
                        method.parameters.push((index, parts[2].as_bytes().into()));
                    } else if parts != ["static"] {
                        return None;
                    }
                }
                _ => return None,
            }
        }
        Some(mapping)
    }

    fn proguard<'t>(lines: impl Iterator<Item = &'t str>) -> Option<Self> {
        let mut mapping = Self::default();
        let mut class: Option<&mut NamedClass> = None;
        for line in lines {
            let line = line.replace('.', "/");
            let (from, to) = line.split_once(" -> ")?;
            if !line.starts_with("    ") {
                let class_line = NamedClass::new(to.strip_suffix(':')?);
                let entry = mapping.classes.entry(from.as_bytes().into());
                class = Some(entry.insert_entry(class_line).into_mut());
                continue;
            }
            let class = class.as_deref_mut()?;
            // A method may have its lines in front: "12:15:".
            let from = from.trim_start().rsplit(':').next()?;
            let (kind, name) = from.split_once(' ')?;
            let kind = descriptor_of(kind)?;
            match name.split_once('(') {
                Some((name, arguments)) => {
                    let mut descriptor = String::from("(");
                    let arguments = arguments.strip_suffix(')')?;
                    for argument in arguments.split(',').filter(|a| !a.is_empty()) {
                        descriptor.push_str(&descriptor_of(argument)?);
                    }
                    descriptor.push(')');
                    descriptor.push_str(&kind);
                    class.method(name.as_bytes(), descriptor.as_bytes(), to.as_bytes());
                }
                None => class.field(name.as_bytes(), to.as_bytes(), Some(kind.as_bytes())),
            }
        }
        Some(mapping)
    }

    fn reverse(self) -> Self {
        let mut mapping = Self::default();
        for (from, class) in &self.classes {
            let mut back = NamedClass {
                to: from.clone(),
                fields: HashMap::new(),
                methods: HashMap::new(),
            };
            for (name, field) in &class.fields {
                let descriptor = field.descriptor.as_ref().map(|d| self.descriptor(d));
                back.field(&field.to, name, descriptor.as_deref());
            }
            for method in class.methods.values() {
                let descriptor = self.descriptor(&method.descriptor);
                back.method(&method.to, &descriptor, &method.from);
            }
            mapping.classes.insert(class.to.clone(), back);
        }
        mapping
    }

    /// Adds what `other` names besides: classes, fields, methods and their parameters. What
    /// both name keeps its name here.
    pub fn merge(&mut self, other: Self) {
        for (from, theirs) in other.classes {
            let Some(ours) = self.classes.get_mut(&from) else {
                self.classes.insert(from, theirs);
                continue;
            };
            for (name, field) in theirs.fields {
                ours.fields.entry(name).or_insert(field);
            }
            for (key, method) in theirs.methods {
                match ours.methods.entry(key) {
                    Entry::Occupied(mut our) => {
                        let ours = &mut our.get_mut().parameters;
                        for (at, name) in method.parameters {
                            if ours.iter().all(|(there, _)| *there != at) {
                                ours.push((at, name));
                            }
                        }
                    }
                    Entry::Vacant(place) => {
                        place.insert(method);
                    }
                }
            }
        }
    }

    /// A class's new name. An inner one without a name of its own follows its outer one.
    fn class<'t>(&self, name: &'t [u8]) -> Cow<'t, [u8]> {
        let mut end = name.len();
        loop {
            if let Some(class) = self.classes.get(&name[..end]) {
                return [&class.to, &name[end..]].concat().into();
            }
            match name[..end].iter().rposition(|b| *b == b'$') {
                Some(at) => end = at,
                None => return name.into(),
            }
        }
    }

    fn descriptor<'t>(&self, descriptor: &'t [u8]) -> Cow<'t, [u8]> {
        if !descriptor.contains(&b'L') {
            return descriptor.into();
        }
        let mut out = Vec::with_capacity(descriptor.len() + 32);
        let mut rest = descriptor;
        while let Some((first, after)) = rest.split_first() {
            out.push(*first);
            rest = after;
            if *first == b'L' {
                let Some(end) = rest.iter().position(|b| *b == b';') else {
                    return descriptor.into();
                };
                out.extend_from_slice(&self.class(&rest[..end]));
                rest = &rest[end..];
            }
        }
        out.into()
    }
}

/// How many places Java's `HashMap` has once so many keys were put in.
pub(super) fn java_room(keys: usize) -> usize {
    let mut room = 16_usize;
    while keys > room / 4 * 3 {
        room *= 2;
    }
    room
}

/// The place of a key among them: the map gives its keys back from the first place on.
pub(super) fn java_place(key: &[u8], room: usize) -> usize {
    let hash = key
        .iter()
        .fold(0_u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(*b)));
    (hash ^ (hash >> 16)) as usize & (room - 1)
}

/// The tools' rule: the character before a `#` goes too.
fn without_comment(line: &str) -> &str {
    let line = match line.find('#') {
        Some(0) => "",
        Some(at) => line.get(..at - 1).unwrap_or(""),
        None => line,
    };
    line.trim_end_matches(' ')
}

fn descriptor_of(kind: &str) -> Option<String> {
    let one = kind.trim_end_matches("[]");
    let arrays = (kind.len() - one.len()) / 2;
    // As many as a class file may have.
    if arrays > 255 {
        return None;
    }
    let one = match one {
        "int" => "I".into(),
        "void" => "V".into(),
        "boolean" => "Z".into(),
        "byte" => "B".into(),
        "char" => "C".into(),
        "short" => "S".into(),
        "double" => "D".into(),
        "float" => "F".into(),
        "long" => "J".into(),
        class if class.contains('/') => format!("L{class};"),
        _ => return None,
    };
    Some("[".repeat(arrays) + &one)
}

/// What the versions of the tool do differently with names.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Habits {
    /// An inner class keeps its short name when the class keeps its own.
    pub keep_inner: bool,
    pub annotation_values: AnnotationValues,
}

/// Whether the values of the game's own annotations are renamed where they are used.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum AnnotationValues {
    #[default]
    Kept,
    /// Only of annotations without a package: the tool looks for them by a name with dots.
    OutsidePackages,
    Renamed,
}

/// All names of a game: what the file says, and what follows from who extends whom.
pub(super) struct Names {
    mapping: Mapping,
    habits: Habits,
    keys: HashMap<Text, u32>,
    classes: HashMap<Text, Option<Members>>,
    methods: Vec<Method>,
}

/// The fields and methods a class has, also from its parents, by their keys.
#[derive(Default)]
struct Members {
    interface: bool,
    fields: HashMap<u32, Text>,
    methods: HashMap<u32, u32>,
}

/// A method, shared by all classes that inherit it.
struct Method {
    name: Text,
    to: Text,
    /// The file names it itself.
    named: bool,
    inheritable: bool,
    takes_nothing: bool,
    /// The names of the variables that are its parameters, by place.
    parameters: Vec<Option<Text>>,
}

/// What is needed of a class to know its names.
struct Shape {
    access: u32,
    parents: Vec<Text>,
    fields: Vec<(Text, Text)>,
    methods: Vec<(u32, Text, Text)>,
}

impl Names {
    /// `classes` are the game's class files.
    pub fn new<'c>(
        mapping: Mapping,
        classes: impl Iterator<Item = Option<Cow<'c, [u8]>>>,
        habits: Habits,
    ) -> Option<Self> {
        let mut shapes = HashMap::new();
        let mut order = Vec::new();
        for bytes in classes {
            let bytes = bytes?;
            let class = Class::read(&bytes)?;
            let [fields, methods] = class.members()?;
            let parents = class.parent()?.into_iter().chain(class.interfaces()?);
            let shape = Shape {
                access: class.access()? as u32,
                parents: parents.map(Into::into).collect(),
                fields: fields
                    .iter()
                    .map(|f| (f.name.into(), f.descriptor.into()))
                    .collect(),
                methods: methods
                    .iter()
                    .map(|m| (m.access, m.name.into(), m.descriptor.into()))
                    .collect(),
            };
            let name: Text = class.name()?.into();
            order.push(name.clone());
            shapes.insert(name, shape);
        }
        let mut names = Self {
            mapping,
            habits,
            keys: HashMap::new(),
            classes: HashMap::new(),
            methods: Vec::new(),
        };
        for name in order {
            names.learn(&name, &shapes, 0)?;
        }
        // From here on only the classes' names are looked up in the file.
        for class in names.mapping.classes.values_mut() {
            class.fields = HashMap::new();
            class.methods = HashMap::new();
        }
        Some(names)
    }

    fn key(&mut self, name: &[u8], descriptor: &[u8]) -> u32 {
        let next = self.keys.len() as u32;
        *self.keys.entry(joined(name, descriptor)).or_insert(next)
    }

    fn learn(&mut self, name: &[u8], shapes: &HashMap<Text, Shape>, depth: usize) -> Option<()> {
        if self.classes.contains_key(name) {
            return Some(());
        }
        // Classes that extend each other in a ring are junk.
        if depth > 200 {
            return None;
        }
        // A class of Java or of a library keeps its names.
        let Some(shape) = shapes.get(name) else {
            self.classes.insert(name.into(), None);
            return Some(());
        };
        for parent in &shape.parents {
            self.learn(parent, shapes, depth + 1)?;
        }

        let mut own = Members {
            interface: shape.access & INTERFACE != 0,
            ..Members::default()
        };
        for (field, descriptor) in &shape.fields {
            let named = self.mapping.classes.get(name);
            let to = named.and_then(|c| c.fields.get(field));
            let to = to.map_or_else(|| field.clone(), |f| f.to.clone());
            own.fields.insert(self.key(field, descriptor), to);
        }
        for (access, method, descriptor) in &shape.methods {
            let key = joined(method, descriptor);
            let named = self.mapping.classes.get(name);
            let named = named.and_then(|c| c.methods.get(&key));
            let made = Method {
                name: method.clone(),
                to: named.map_or_else(|| method.clone(), |m| m.to.clone()),
                named: named.is_some(),
                inheritable: access & (PRIVATE | STATIC) == 0,
                takes_nothing: descriptor.starts_with(b"()"),
                parameters: match named {
                    Some(named) => named.places(access & STATIC == 0)?,
                    None => Vec::new(),
                },
            };
            let at = self.methods.len() as u32;
            self.methods.push(made);
            own.methods.insert(self.key(method, descriptor), at);
        }
        for parent in &shape.parents {
            let Some(Some(parent)) = self.classes.get(parent) else {
                continue;
            };
            for (key, to) in &parent.fields {
                own.fields.entry(*key).or_insert_with(|| to.clone());
            }
            for (key, theirs) in &parent.methods {
                let their = &self.methods[*theirs as usize];
                if parent.interface && !their.inheritable {
                    continue;
                }
                let ours = *own.methods.entry(*key).or_insert(*theirs);
                let our = &self.methods[ours as usize];
                if !our.named && our.name != their.to {
                    self.methods[ours as usize].to = their.to.clone();
                } else if !their.named && their.name != our.to {
                    self.methods[*theirs as usize].to = our.to.clone();
                }
            }
        }
        self.classes.insert(name.into(), Some(own));
        Some(())
    }

    fn members(&self, owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<(&Members, u32)> {
        let members = self.classes.get(owner)?.as_ref()?;
        let key = self.keys.get(&joined(name, descriptor))?;
        Some((members, *key))
    }

    pub fn field(&self, owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<Vec<u8>> {
        let (members, key) = self.members(owner, name, descriptor)?;
        members.fields.get(&key).map(|to| to.to_vec())
    }

    fn method_of(&self, owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<&Method> {
        let (members, key) = self.members(owner, name, descriptor)?;
        self.methods.get(*members.methods.get(&key)? as usize)
    }

    pub fn method(&self, owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<Vec<u8>> {
        let method = self.method_of(owner, name, descriptor)?;
        Some(method.to.to_vec())
    }

    /// The name of the parameter that is the method's variable at `slot`.
    pub fn parameter(
        &self,
        owner: &[u8],
        name: &[u8],
        descriptor: &[u8],
        slot: usize,
    ) -> Option<Vec<u8>> {
        let method = self.method_of(owner, name, descriptor)?;
        Some(method.parameters.get(slot)?.as_ref()?.to_vec())
    }

    /// The name of a value of the annotation with this descriptor.
    pub fn annotation_value<'t>(&self, annotation: &[u8], name: &'t [u8]) -> Cow<'t, [u8]> {
        let class = annotation
            .strip_prefix(b"L")
            .and_then(|a| a.strip_suffix(b";"));
        let Some(class) = class.filter(|c| match self.habits.annotation_values {
            AnnotationValues::Kept => false,
            AnnotationValues::OutsidePackages => !c.contains(&b'/'),
            AnnotationValues::Renamed => true,
        }) else {
            return name.into();
        };
        let methods = self.classes.get(class).and_then(Option::as_ref);
        let methods = methods.into_iter().flat_map(|c| c.methods.values());
        let named = methods.filter(|at| {
            let method = &self.methods[**at as usize];
            method.takes_nothing && *method.name == *name
        });
        match named.min() {
            Some(at) => self.methods[*at as usize].to.to_vec().into(),
            None => name.into(),
        }
    }

    /// The new name of a class or of an array's type.
    pub fn type_name<'t>(&self, name: &'t [u8]) -> Cow<'t, [u8]> {
        if name.starts_with(b"[") {
            self.descriptor(name)
        } else {
            self.mapping.class(name)
        }
    }

    pub fn descriptor<'t>(&self, descriptor: &'t [u8]) -> Cow<'t, [u8]> {
        self.mapping.descriptor(descriptor)
    }

    /// The short name of an inner class.
    pub fn inner_name<'t>(&self, name: &[u8], short: &'t [u8]) -> Cow<'t, [u8]> {
        let new = self.type_name(name);
        if self.habits.keep_inner {
            let last = |name: &[u8]| name.iter().rposition(|b| *b == b'/');
            let same = match (last(name), last(&new)) {
                (Some(from), Some(to)) => name[from..] == new[to..],
                _ => false,
            };
            if same || *new == *name {
                return short.into();
            }
        }
        let Some(at) = new.iter().rposition(|b| *b == b'$') else {
            return short.into();
        };
        let digits = new[at + 1..].iter().take_while(|b| b.is_ascii_digit());
        new[at + 1 + digits.count()..].to_vec().into()
    }

    /// A generic signature: of one type, or of a class or a method.
    pub fn signature(&self, signature: &[u8], one_type: bool) -> Option<Vec<u8>> {
        let mut read = Signature {
            names: self,
            rest: signature,
            out: Vec::with_capacity(signature.len() + 32),
        };
        if one_type {
            read.kind(0)?;
        } else {
            if read.take(b'<') {
                while !read.take(b'>') {
                    read.copy_through(b':')?;
                    if !matches!(read.rest.first()?, b':' | b'>')
                        && matches!(read.rest.first()?, b'L' | b'[' | b'T')
                    {
                        read.kind(0)?;
                    }
                    while read.take(b':') {
                        read.kind(0)?;
                    }
                }
            }
            if read.take(b'(') {
                while !read.take(b')') {
                    read.kind(0)?;
                }
                read.kind(0)?;
                while read.take(b'^') {
                    read.kind(0)?;
                }
            } else {
                while !read.rest.is_empty() {
                    read.kind(0)?;
                }
            }
        }
        read.rest.is_empty().then_some(read.out)
    }
}

impl NamedMethod {
    fn places(&self, instance: bool) -> Option<Vec<Option<Text>>> {
        if self.descriptor.starts_with(b"()") {
            return Some(Vec::new());
        }
        let mut places = Vec::new();
        if instance {
            places.push(Some(b"this".as_slice().into()));
        }
        for (index, kind) in argument_types(&self.descriptor)?.into_iter().enumerate() {
            let mut named = self.parameters.iter().rev();
            let name = named.find(|(at, _)| *at == index).map(|(_, n)| n.clone());
            places.extend(std::iter::repeat_n(name, slots(kind)));
        }
        Some(places)
    }
}

struct Signature<'s> {
    names: &'s Names,
    rest: &'s [u8],
    out: Vec<u8>,
}

impl<'s> Signature<'s> {
    fn take(&mut self, byte: u8) -> bool {
        let there = self.rest.first() == Some(&byte);
        if there {
            self.out.push(byte);
            self.rest = &self.rest[1..];
        }
        there
    }

    fn until(&mut self, ends: &[u8]) -> Option<&'s [u8]> {
        let end = self.rest.iter().position(|b| ends.contains(b))?;
        let (text, rest) = self.rest.split_at(end);
        self.rest = rest;
        Some(text)
    }

    fn copy_through(&mut self, end: u8) -> Option<()> {
        let text = self.until(&[end])?;
        self.out.extend_from_slice(text);
        self.take(end).then_some(())
    }

    fn kind(&mut self, depth: usize) -> Option<()> {
        // ASM's older versions lose count of deeper ones.
        if depth > 24 {
            return None;
        }
        let first = *self.rest.first()?;
        self.take(first);
        match first {
            b'Z' | b'C' | b'B' | b'S' | b'I' | b'F' | b'J' | b'D' | b'V' => Some(()),
            b'[' => self.kind(depth + 1),
            b'T' => self.copy_through(b';'),
            b'L' => {
                let mut class = self.until(b".;<")?.to_vec();
                let name = self.names.type_name(&class).into_owned();
                self.out.extend_from_slice(&name);
                loop {
                    if self.take(b'<') {
                        while !self.take(b'>') {
                            if self.take(b'*') {
                                continue;
                            }
                            let _wildcard = self.take(b'+') || self.take(b'-');
                            self.kind(depth + 1)?;
                        }
                    }
                    if self.take(b';') {
                        return Some(());
                    }
                    self.take(b'.').then_some(())?;
                    let outer = [&self.names.type_name(&class), b"$".as_slice()].concat();
                    class.push(b'$');
                    class.extend_from_slice(self.until(b".;<")?);
                    let name = self.names.type_name(&class);
                    let short = match name.strip_prefix(outer.as_slice()) {
                        Some(short) => short,
                        None => name.rsplit(|b| *b == b'$').next()?,
                    };
                    self.out.extend_from_slice(short);
                }
            }
            _ => None,
        }
    }
}

/// The place after the type that begins at `at` of a descriptor.
pub(super) fn after_type(descriptor: &[u8], mut at: usize) -> Option<usize> {
    while *descriptor.get(at)? == b'[' {
        at += 1;
    }
    if descriptor[at] != b'L' {
        return Some(at + 1);
    }
    let end = descriptor[at..].iter().position(|b| *b == b';')?;
    Some(at + end + 1)
}
