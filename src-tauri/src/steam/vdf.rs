//! Steam's two VDF formats, read with limits.
//!
//! - Binary, `shortcuts.vdf`: the player's non-Steam games. Each node is a type byte, a
//!   key ending in a zero byte and a value: `0x00` a map that ends with `0x08`, `0x01` a
//!   string ending in a zero byte, `0x02` four bytes of a number, `0x03` four bytes of a
//!   float, `0x07` and `0x0a` eight bytes. A file with any other type, too deep, too long
//!   or with bytes after its end is not understood and is never written back.
//! - Text, `loginusers.vdf`: quoted keys and values and braces, read only.
//!
//! Keys and strings stay bytes, so a file read and written again is the same file.

/// A file longer than this is not read.
pub const MAX_FILE: usize = 1024 * 1024;
/// Maps inside maps, at most.
const MAX_DEPTH: usize = 8;
/// Nodes in a whole file, at most.
const MAX_NODES: usize = 50_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Map(Vec<(Vec<u8>, Value)>),
    Str(Vec<u8>),
    Int(u32),
    /// A value of fixed length the launcher only carries along: its type and bytes.
    Raw(u8, Vec<u8>),
}

impl Value {
    pub fn str(text: &str) -> Self {
        Self::Str(text.as_bytes().to_vec())
    }

    /// The value of `key` in a map.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Self::Map(items) => items
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key.as_bytes()))
                .map(|(_, v)| v),
            _ => None,
        }
    }

    /// A string value as text, when it is one and is UTF-8.
    pub fn text(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Self::Str(bytes) => std::str::from_utf8(bytes).ok(),
            _ => None,
        }
    }

    pub fn int(&self, key: &str) -> Option<u32> {
        match self.get(key)? {
            Self::Int(n) => Some(*n),
            _ => None,
        }
    }
}

const MAP: u8 = 0x00;
const STR: u8 = 0x01;
const INT: u8 = 0x02;
const END: u8 = 0x08;

fn fixed_len(kind: u8) -> Option<usize> {
    match kind {
        0x03 => Some(4),
        0x07 | 0x0a => Some(8),
        _ => None,
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    nodes: usize,
}

impl Reader<'_> {
    fn byte(&mut self) -> Option<u8> {
        let b = *self.bytes.get(self.at)?;
        self.at += 1;
        Some(b)
    }

    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let end = self.at.checked_add(n)?;
        let slice = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(slice)
    }

    fn zstr(&mut self) -> Option<Vec<u8>> {
        let rest = self.bytes.get(self.at..)?;
        let len = rest.iter().position(|&b| b == 0)?;
        let text = rest[..len].to_vec();
        self.at += len + 1;
        Some(text)
    }

    fn map(&mut self, depth: usize) -> Option<Vec<(Vec<u8>, Value)>> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut items = Vec::new();
        loop {
            let kind = self.byte()?;
            if kind == END {
                return Some(items);
            }
            self.nodes += 1;
            if self.nodes > MAX_NODES {
                return None;
            }
            let key = self.zstr()?;
            let value = match kind {
                MAP => Value::Map(self.map(depth + 1)?),
                STR => Value::Str(self.zstr()?),
                INT => {
                    let b = self.take(4)?;
                    Value::Int(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                }
                other => Value::Raw(other, self.take(fixed_len(other)?)?.to_vec()),
            };
            items.push((key, value));
        }
    }
}

/// Reads a binary VDF file: the top map, or `None` when it is not understood.
pub fn read_binary(bytes: &[u8]) -> Option<Value> {
    if bytes.len() > MAX_FILE {
        return None;
    }
    let mut reader = Reader {
        bytes,
        at: 0,
        nodes: 0,
    };
    let top = reader.map(0)?;
    (reader.at == bytes.len()).then_some(Value::Map(top))
}

fn write_map(items: &[(Vec<u8>, Value)], out: &mut Vec<u8>) {
    for (key, value) in items {
        let kind = match value {
            Value::Map(_) => MAP,
            Value::Str(_) => STR,
            Value::Int(_) => INT,
            Value::Raw(kind, _) => *kind,
        };
        out.push(kind);
        out.extend_from_slice(key);
        out.push(0);
        match value {
            Value::Map(inner) => write_map(inner, out),
            Value::Str(text) => {
                out.extend_from_slice(text);
                out.push(0);
            }
            Value::Int(n) => out.extend_from_slice(&n.to_le_bytes()),
            Value::Raw(_, bytes) => out.extend_from_slice(bytes),
        }
    }
    out.push(END);
}

/// Writes a binary VDF file from its top map. Keys and strings with a zero byte cannot
/// be written: `None`.
pub fn write_binary(top: &Value) -> Option<Vec<u8>> {
    fn clean(value: &Value) -> bool {
        match value {
            Value::Map(items) => items.iter().all(|(k, v)| !k.contains(&0) && clean(v)),
            Value::Str(text) => !text.contains(&0),
            Value::Int(_) => true,
            Value::Raw(kind, bytes) => fixed_len(*kind) == Some(bytes.len()),
        }
    }
    let Value::Map(items) = top else {
        return None;
    };
    if !clean(top) {
        return None;
    }
    let mut out = Vec::new();
    write_map(items, &mut out);
    (out.len() <= MAX_FILE).then_some(out)
}

/// Reads a text VDF file (`"key" "value"` and `"key" { … }`): the top map, or `None`.
pub fn read_text(text: &str) -> Option<Value> {
    if text.len() > MAX_FILE {
        return None;
    }
    let mut tokens = Tokens {
        chars: text.char_indices().peekable(),
        text,
    };
    let mut nodes = 0;
    let top = text_map(&mut tokens, 0, &mut nodes, true)?;
    Some(Value::Map(top))
}

#[derive(Debug, PartialEq, Eq)]
enum Token {
    Str(String),
    Open,
    Close,
}

struct Tokens<'a> {
    chars: std::iter::Peekable<std::str::CharIndices<'a>>,
    text: &'a str,
}

impl Tokens<'_> {
    /// The next token; `Some(None)` at the end of the text, `None` on junk.
    fn next(&mut self) -> Option<Option<Token>> {
        loop {
            let Some(&(at, c)) = self.chars.peek() else {
                return Some(None);
            };
            if c.is_whitespace() {
                self.chars.next();
                continue;
            }
            // A comment to the end of the line.
            if self.text[at..].starts_with("//") {
                for (_, c) in self.chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
                continue;
            }
            self.chars.next();
            return match c {
                '{' => Some(Some(Token::Open)),
                '}' => Some(Some(Token::Close)),
                '"' => {
                    let mut out = String::new();
                    loop {
                        let (_, c) = self.chars.next()?;
                        match c {
                            '"' => break,
                            '\\' => {
                                let (_, e) = self.chars.next()?;
                                out.push(match e {
                                    'n' => '\n',
                                    't' => '\t',
                                    other => other,
                                });
                            }
                            other => out.push(other),
                        }
                    }
                    Some(Some(Token::Str(out)))
                }
                _ => None,
            };
        }
    }
}

fn text_map(
    tokens: &mut Tokens<'_>,
    depth: usize,
    nodes: &mut usize,
    top: bool,
) -> Option<Vec<(Vec<u8>, Value)>> {
    if depth > MAX_DEPTH {
        return None;
    }
    let mut items = Vec::new();
    loop {
        let key = match tokens.next()? {
            None => return top.then_some(items),
            Some(Token::Close) => return (!top).then_some(items),
            Some(Token::Str(key)) => key,
            Some(Token::Open) => return None,
        };
        *nodes += 1;
        if *nodes > MAX_NODES {
            return None;
        }
        let value = match tokens.next()?? {
            Token::Str(value) => Value::Str(value.into_bytes()),
            Token::Open => Value::Map(text_map(tokens, depth + 1, nodes, false)?),
            Token::Close => return None,
        };
        items.push((key.into_bytes(), value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file as Steam writes it: one shortcut with tags and a float the launcher only
    /// carries.
    fn sample() -> Vec<u8> {
        let mut b = vec![0x00];
        b.extend_from_slice(b"shortcuts\0");
        b.push(0x00);
        b.extend_from_slice(b"0\0");
        b.push(0x02);
        b.extend_from_slice(b"appid\0");
        b.extend_from_slice(&0x8123_4567u32.to_le_bytes());
        b.push(0x01);
        b.extend_from_slice(b"AppName\0Some Game\0");
        b.push(0x01);
        b.extend_from_slice(b"Exe\0\"/usr/bin/game\"\0");
        b.push(0x03);
        b.extend_from_slice(b"Weight\0");
        b.extend_from_slice(&1.5f32.to_le_bytes());
        b.push(0x00);
        b.extend_from_slice(b"tags\0");
        b.push(0x01);
        b.extend_from_slice(b"0\0favorite\0");
        b.push(0x08);
        b.push(0x08);
        b.push(0x08);
        b.push(0x08);
        b
    }

    #[test]
    fn a_file_read_and_written_is_the_same_file() {
        let bytes = sample();
        let top = read_binary(&bytes).unwrap();
        let shortcuts = top.get("shortcuts").unwrap();
        let first = shortcuts.get("0").unwrap();
        assert_eq!(first.int("appid"), Some(0x8123_4567));
        assert_eq!(first.text("AppName"), Some("Some Game"));
        assert_eq!(first.text("exe"), Some("\"/usr/bin/game\""));
        assert_eq!(write_binary(&top).unwrap(), bytes);
        // An empty file of Steam's.
        let empty = b"\0shortcuts\0\x08\x08";
        assert_eq!(write_binary(&read_binary(empty).unwrap()).unwrap(), empty);
    }

    #[test]
    fn a_cut_forged_or_odd_file_is_not_understood() {
        let bytes = sample();
        for cut in 0..bytes.len() {
            assert_eq!(read_binary(&bytes[..cut]), None, "{cut}");
        }
        let mut more = bytes.clone();
        more.push(0);
        assert_eq!(read_binary(&more), None);
        // An unknown type.
        let mut odd = bytes.clone();
        let at = odd.len() - 4;
        odd[at] = 0x09;
        assert_eq!(read_binary(&odd), None);
        // Too deep.
        let mut deep = Vec::new();
        for _ in 0..20 {
            deep.extend_from_slice(b"\0k\0");
        }
        deep.extend(std::iter::repeat_n(0x08, 21));
        assert_eq!(read_binary(&deep), None);
        // Too long.
        assert_eq!(read_binary(&vec![0x08; MAX_FILE + 1]), None);
        // Too many nodes.
        let mut many = Vec::new();
        for _ in 0..=MAX_NODES {
            many.extend_from_slice(b"\x01k\0v\0");
        }
        many.push(0x08);
        assert_eq!(read_binary(&many), None);
    }

    #[test]
    fn nothing_with_a_zero_byte_is_written() {
        let top = Value::Map(vec![(b"a".to_vec(), Value::Str(b"x\0y".to_vec()))]);
        assert_eq!(write_binary(&top), None);
        let top = Value::Map(vec![(b"a\0".to_vec(), Value::str("x"))]);
        assert_eq!(write_binary(&top), None);
        let top = Value::Map(vec![(b"a".to_vec(), Value::Raw(0x03, vec![1, 2]))]);
        assert_eq!(write_binary(&top), None);
        assert_eq!(write_binary(&Value::str("x")), None);
    }

    #[test]
    fn reads_the_signed_in_users() {
        let text = r#"
"users"
{
	// Steam writes a comment sometimes
	"76561198000000001"
	{
		"AccountName"		"one"
		"PersonaName"		"One \"Q\""
		"MostRecent"		"0"
		"Timestamp"		"1700000000"
	}
	"76561198000000002"
	{
		"AccountName"		"two"
		"MostRecent"		"1"
		"Timestamp"		"1600000000"
	}
}
"#;
        let top = read_text(text).unwrap();
        let users = top.get("users").unwrap();
        let Value::Map(items) = users else { panic!() };
        assert_eq!(items.len(), 2);
        assert_eq!(
            users.get("76561198000000002").unwrap().text("MostRecent"),
            Some("1")
        );
        assert_eq!(
            users.get("76561198000000001").unwrap().text("PersonaName"),
            Some("One \"Q\"")
        );
        for junk in [
            "\"users\" {",
            "\"users\" { \"a\" }",
            "{ }",
            "\"users\" } ",
            "\"a\" \"b",
            "users { }",
            &"\"a\" {".repeat(20),
        ] {
            assert_eq!(read_text(junk), None, "{junk}");
        }
        assert_eq!(read_text(""), Some(Value::Map(Vec::new())));
    }
}
