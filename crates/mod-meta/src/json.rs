//! JSON of mod descriptors, as the loaders read it.

use serde_json::Value;

/// `text` as JSON. The loaders take a string broken over lines (YAML Config's
/// description), which JSON does not allow, so such a text is read once more with the
/// control characters in its strings escaped. `None` when it is still no JSON.
pub fn read(text: &str) -> Option<Value> {
    serde_json::from_str(text)
        .or_else(|_| serde_json::from_str(&escaped(text)))
        .ok()
}

fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 64);
    let (mut quoted, mut after_slash) = (false, false);
    for c in text.chars() {
        if quoted && c < ' ' {
            // A backslash at the end of a line stands before the line break itself.
            if after_slash {
                out.pop();
            }
            out.push_str(&format!("\\u{:04x}", u32::from(c)));
            after_slash = false;
            continue;
        }
        if c == '"' && !after_slash {
            quoted = !quoted;
        }
        after_slash = quoted && c == '\\' && !after_slash;
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_broken_over_lines_are_read_as_the_loaders_read_them() {
        let text = "{\n\t\"a\": \"one\n\ttwo \\\"x\\\" \\\\\",\r\n \"b\": \"c\\\nd\", \"e\": 1\n}";
        assert!(serde_json::from_str::<Value>(text).is_err());
        assert_eq!(
            read(text),
            Some(serde_json::json!({ "a": "one\n\ttwo \"x\" \\", "b": "c\nd", "e": 1 }))
        );
        assert_eq!(
            read(r#"{"a": "b\nc"}"#),
            Some(serde_json::json!({ "a": "b\nc" }))
        );
        for bad in ["", "{", "\"a\n", "{\"a\": \"b\n}", "{\"a\"\n\"b\"}", "\\\n"] {
            assert_eq!(read(bad), None, "{bad:?}");
        }
    }
}
