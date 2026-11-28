//! Windows command lines: one string the started program splits back into arguments.

/// A command line argument as Windows' programs read it back (`CommandLineToArgvW`
/// and the C runtime's rules).
pub fn quote(arg: &[u16], out: &mut Vec<u16>) {
    const QUOTE: u16 = b'"' as u16;
    const SLASH: u16 = b'\\' as u16;
    let plain = !arg.is_empty()
        && !arg
            .iter()
            .any(|&c| c == b' ' as u16 || c == b'\t' as u16 || c == b'\n' as u16 || c == QUOTE);
    if plain {
        out.extend_from_slice(arg);
        return;
    }
    out.push(QUOTE);
    let mut slashes = 0usize;
    for &c in arg {
        if c == SLASH {
            slashes += 1;
            continue;
        }
        if c == QUOTE {
            out.extend(std::iter::repeat_n(SLASH, slashes * 2 + 1));
        } else {
            out.extend(std::iter::repeat_n(SLASH, slashes));
        }
        slashes = 0;
        out.push(c);
    }
    out.extend(std::iter::repeat_n(SLASH, slashes * 2));
    out.push(QUOTE);
}

/// A command line split back as the C runtime splits it: what a program sees of
/// [`quote`]'s line.
pub fn split_back(line: &[u16]) -> Vec<String> {
    // The C runtime's rules, enough for what `quote` writes.
    let mut out = Vec::new();
    let mut current = Vec::new();
    let mut in_quotes = false;
    let mut any = false;
    let mut i = 0;
    while i < line.len() {
        let c = line[i];
        if c == b'\\' as u16 {
            let mut n = 0;
            while i < line.len() && line[i] == b'\\' as u16 {
                n += 1;
                i += 1;
            }
            if i < line.len() && line[i] == b'"' as u16 {
                current.extend(std::iter::repeat_n(b'\\' as u16, n / 2));
                if n % 2 == 1 {
                    current.push(b'"' as u16);
                    i += 1;
                }
            } else {
                current.extend(std::iter::repeat_n(b'\\' as u16, n));
            }
            any = true;
            continue;
        }
        if c == b'"' as u16 {
            in_quotes = !in_quotes;
            any = true;
        } else if (c == b' ' as u16 || c == b'\t' as u16) && !in_quotes {
            if any {
                out.push(String::from_utf16_lossy(&current));
                current.clear();
                any = false;
            }
        } else {
            current.push(c);
            any = true;
        }
        i += 1;
    }
    if any {
        out.push(String::from_utf16_lossy(&current));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_come_back_as_they_went() {
        let args = [
            "plain",
            "with space",
            "quote\"inside",
            "ends\\",
            "C:\\Program Files\\Java\\",
            "",
            "a\\\\\"b",
            "tab\there",
            "-Dx=\"y z\"",
        ];
        let mut line = Vec::new();
        for (i, a) in args.iter().enumerate() {
            if i > 0 {
                line.push(b' ' as u16);
            }
            quote(&a.encode_utf16().collect::<Vec<_>>(), &mut line);
        }
        assert_eq!(split_back(&line), args);
    }
}
