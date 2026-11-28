//! A bounded reader of SNBT, the text form of the game's NBT that FTB Quests
//! writes its quest book and progress in: `{ key: value }` without
//! commas between fields, `[ ... ]` lists, `[I; 1, 2]` arrays, quoted strings,
//! numbers with a type letter (`1L`, `0.5d`) and `true`/`false`. The files
//! come from a pack's author and from the game, so depth, sizes and counts are
//! bounded and a value is read as JSON, which the rest of the core knows.

use serde_json::{Map, Number, Value};

/// Lists and compounds inside each other, at most.
pub const MAX_DEPTH: usize = 64;
/// Characters of one string or key, at most.
pub const MAX_STRING: usize = 64 * 1024;
/// Values in one file, at most.
pub const MAX_VALUES: usize = 500_000;

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
    values: usize,
}

/// The value of an SNBT text; none for junk or one past the bounds.
pub fn parse(text: &str) -> Option<Value> {
    let mut reader = Reader {
        text: text.as_bytes(),
        at: 0,
        values: 0,
    };
    let value = reader.value(0)?;
    reader.space();
    (reader.at == reader.text.len()).then_some(value)
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.get(self.at).copied()
    }

    /// Skips spaces, line ends and the commas that may part values.
    fn space(&mut self) {
        while let Some(b) = self.peek() {
            if b.is_ascii_whitespace() || b == b',' {
                self.at += 1;
            } else {
                break;
            }
        }
    }

    fn value(&mut self, depth: usize) -> Option<Value> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.values += 1;
        if self.values > MAX_VALUES {
            return None;
        }
        self.space();
        match self.peek()? {
            b'{' => self.compound(depth),
            b'[' => self.list(depth),
            b'"' | b'\'' => self.quoted().map(Value::String),
            _ => {
                let word = self.word()?;
                Some(scalar(&word))
            }
        }
    }

    fn compound(&mut self, depth: usize) -> Option<Value> {
        self.at += 1;
        let mut map = Map::new();
        loop {
            self.space();
            match self.peek()? {
                b'}' => {
                    self.at += 1;
                    return Some(Value::Object(map));
                }
                b'"' | b'\'' => {
                    let key = self.quoted()?;
                    map.insert(key, self.field(depth)?);
                }
                _ => {
                    let key = self.word()?;
                    map.insert(key, self.field(depth)?);
                }
            }
        }
    }

    /// The `: value` after a key.
    fn field(&mut self, depth: usize) -> Option<Value> {
        self.space();
        if self.peek()? != b':' {
            return None;
        }
        self.at += 1;
        self.value(depth + 1)
    }

    fn list(&mut self, depth: usize) -> Option<Value> {
        self.at += 1;
        // A typed array: `[I; ...]`, `[L; ...]`, `[B; ...]`.
        if matches!(self.peek(), Some(b'I' | b'L' | b'B'))
            && self.text.get(self.at + 1) == Some(&b';')
        {
            self.at += 2;
        }
        let mut list = Vec::new();
        loop {
            self.space();
            if self.peek()? == b']' {
                self.at += 1;
                return Some(Value::Array(list));
            }
            list.push(self.value(depth + 1)?);
        }
    }

    /// A string in `"` or `'`, with `\` before a quote or a `\`.
    fn quoted(&mut self) -> Option<String> {
        let quote = self.peek()?;
        self.at += 1;
        let mut bytes = Vec::new();
        loop {
            let b = self.peek()?;
            self.at += 1;
            if b == quote {
                break;
            }
            if b == b'\\' {
                let next = self.peek()?;
                self.at += 1;
                match next {
                    b'n' => bytes.push(b'\n'),
                    b't' => bytes.push(b'\t'),
                    // `\\`, `\"`, `\'`; other escapes keep their `\`, as FTB
                    // Quests' own `\&` for a plain `&` does.
                    b'\\' | b'"' | b'\'' => bytes.push(next),
                    other => {
                        bytes.push(b'\\');
                        bytes.push(other);
                    }
                }
            } else {
                bytes.push(b);
            }
            if bytes.len() > MAX_STRING {
                return None;
            }
        }
        String::from_utf8(bytes).ok()
    }

    /// A bare word: a key, a number, `true`, `false` or a plain string.
    fn word(&mut self) -> Option<String> {
        let start = self.at;
        while let Some(b) = self.peek() {
            if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'+') {
                self.at += 1;
            } else {
                break;
            }
            if self.at - start > MAX_STRING {
                return None;
            }
        }
        if self.at == start {
            return None;
        }
        std::str::from_utf8(&self.text[start..self.at])
            .ok()
            .map(str::to_owned)
    }
}

/// A bare word as a value: `true`, `false`, a number with or without its type
/// letter, or else the word itself.
fn scalar(word: &str) -> Value {
    match word {
        "true" => return Value::Bool(true),
        "false" => return Value::Bool(false),
        _ => {}
    }
    let digits = match word.as_bytes().last() {
        Some(b'b' | b'B' | b's' | b'S' | b'l' | b'L' | b'f' | b'F' | b'd' | b'D') => {
            &word[..word.len() - 1]
        }
        _ => word,
    };
    let numeric = !digits.is_empty()
        && digits
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.' | b'e' | b'E'))
        && digits.bytes().any(|b| b.is_ascii_digit());
    if numeric {
        if let Ok(n) = digits.parse::<i64>() {
            return Value::Number(n.into());
        }
        if let Some(n) = digits
            .parse::<f64>()
            .ok()
            .filter(|f| f.is_finite())
            .and_then(Number::from_f64)
        {
            return Value::Number(n);
        }
    }
    Value::String(word.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_what_ftb_quests_writes() {
        let text = r#"{
	default_quest_shape: "circle"
	grid_scale: 0.5d
	id: "1385B715792E61A1"
	quests: [
		{
			dependencies: ["0000000000002329"]
			rewards: [{ table_id: 264534277666289367L, type: "loot" }]
			tasks: [{ id: "104CF098E2B9D97B", type: "checkmark" }]
			x: -2.0d
			y: 1.5d
			optional: true
		}
	]
	"quoted key": 'single \'quoted\''
	bytes: [B; 1b, 2b]
	ints: [I; 1, -2]
	title: "Create: Bells \\& Whistles"
}"#;
        let value = parse(text).unwrap();
        assert_eq!(value["default_quest_shape"], "circle");
        assert_eq!(value["grid_scale"], json!(0.5));
        let quest = &value["quests"][0];
        assert_eq!(quest["dependencies"], json!(["0000000000002329"]));
        assert_eq!(
            quest["rewards"][0]["table_id"],
            json!(264_534_277_666_289_367_i64)
        );
        assert_eq!(quest["x"], json!(-2.0));
        assert_eq!(quest["optional"], json!(true));
        assert_eq!(value["quoted key"], "single 'quoted'");
        assert_eq!(value["bytes"], json!([1, 2]));
        assert_eq!(value["ints"], json!([1, -2]));
        assert_eq!(value["title"], "Create: Bells \\& Whistles");
    }

    #[test]
    fn junk_and_bounds_give_nothing() {
        for junk in [
            "",
            "{",
            "{ a }",
            "{ a: }",
            "[1, 2",
            "\"open",
            "{ a: 1 } trailing",
            "{ : 1 }",
            "{ a: @ }",
        ] {
            assert_eq!(parse(junk), None, "{junk}");
        }
        let deep = "[".repeat(MAX_DEPTH + 2) + &"]".repeat(MAX_DEPTH + 2);
        assert_eq!(parse(&deep), None);
        let fine = "[".repeat(MAX_DEPTH) + &"]".repeat(MAX_DEPTH);
        assert!(parse(&fine).is_some());
        let long = format!("\"{}\"", "a".repeat(MAX_STRING + 1));
        assert_eq!(parse(&long), None);
        let many = format!("[{}]", "1 ".repeat(MAX_VALUES + 1));
        assert_eq!(parse(&many), None);
    }

    #[test]
    fn words_that_are_not_numbers_stay_words() {
        assert_eq!(scalar("1e400"), json!("1e400"));
        assert_eq!(scalar("99999999999999999999L"), json!(1e20));
        assert_eq!(scalar("minecraft"), json!("minecraft"));
        assert_eq!(scalar("d"), json!("d"));
        assert_eq!(scalar("-"), json!("-"));
        assert_eq!(scalar("3f"), json!(3));
    }
}
