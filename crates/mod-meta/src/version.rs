//! Versions compared and tested against ranges as the loaders do: Maven's
//! ranges for Forge and NeoForge (`[1.21.1,)`, `[47,48)`), Fabric's
//! predicates for Fabric and Quilt (`>=0.16 <1`, `~1.21`, `1.21.x`).

use std::cmp::Ordering;

use crate::Loader;

/// Longest version and range read; longer ones are not compared.
const MAX_VERSION: usize = 128;
const MAX_RANGE: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Item {
    Num(u64),
    Word(String),
    List(Vec<Item>),
}

/// Where a word stands against a release (Maven's order, with Minecraft's
/// `pre` before `rc`): before it for pre-releases, after it for anything else.
fn rank(word: &str) -> u8 {
    match word {
        "alpha" => 0,
        "beta" => 1,
        "milestone" => 2,
        "pre" | "preview" => 3,
        "rc" | "cr" => 4,
        "snapshot" => 5,
        "" | "ga" | "final" | "release" => 6,
        "sp" => 7,
        _ => 8,
    }
}

/// A parsed version tree (Maven `ComparableVersion` shape) and whether its
/// leading token was a word (so `"mc1.21-2.0"` vs `"2.0"` stays uncomparable).
struct Parsed {
    starts_with_word: bool,
    items: Vec<Item>,
}

/// One token into `list`. A lone `a`, `b` or `m` is short for alpha, beta or
/// milestone only right before a digit (`1.0a1`), as in Maven; elsewhere
/// (`0.5.1.b`, `1.0b`) it is a plain word.
fn push_token(list: &mut Vec<Item>, token: &str, is_digit: bool, before_digit: bool) {
    if token.is_empty() {
        return;
    }
    list.push(if is_digit {
        match token.parse::<u64>() {
            Ok(n) => Item::Num(n),
            Err(_) => Item::Word(token.to_ascii_lowercase()),
        }
    } else {
        let word = token.to_ascii_lowercase();
        Item::Word(match word.as_str() {
            "a" if before_digit => "alpha".to_owned(),
            "b" if before_digit => "beta".to_owned(),
            "m" if before_digit => "milestone".to_owned(),
            _ => word,
        })
    });
}

fn is_zero_item(item: &Item) -> bool {
    match item {
        Item::Num(0) => true,
        Item::Word(w) => rank(w) == rank(""),
        Item::List(xs) => xs.is_empty(),
        _ => false,
    }
}

/// Maven's `ListItem.normalize`: from the end, null items go, a sublist is
/// stepped over, and the first other item stops it, so the zeros before a
/// closing sublist go too (`1.20.0-4.0.1` is `1.20-4.0.1`).
fn normalize(list: &mut Vec<Item>) {
    for item in list.iter_mut() {
        if let Item::List(child) = item {
            normalize(child);
        }
    }
    let mut i = list.len();
    while i > 0 {
        i -= 1;
        if is_zero_item(&list[i]) {
            list.remove(i);
        } else if !matches!(list[i], Item::List(_)) {
            break;
        }
    }
}

/// A version parsed as a Maven `ComparableVersion` tree: `.` stays in the
/// current list, while `-`, `_` and digit/letter transitions open a nested
/// list (`1.21-87` → `[1, 21, [87]]`, `1.21.1-93` → `[1, 21, 1, [93]]`).
/// Build metadata after `+` does not count. `None` for what is no version.
fn parse(version: &str) -> Option<Parsed> {
    let version = version.trim();
    if version.is_empty()
        || version.len() > MAX_VERSION
        || version.contains("${")
        || !version.bytes().all(|b| b.is_ascii_graphic())
    {
        return None;
    }
    let version = version.split('+').next().unwrap_or_default();
    let version = version
        .strip_prefix(['v', 'V'])
        .filter(|v| v.starts_with(|c: char| c.is_ascii_digit()))
        .unwrap_or(version);
    if version.is_empty() {
        return None;
    }
    let bytes = version.as_bytes();
    let mut stack: Vec<Vec<Item>> = vec![Vec::new()];
    let mut start = 0usize;
    let mut in_digits: Option<bool> = None;
    let mut saw_token = false;

    for (i, &b) in bytes.iter().enumerate() {
        if b == b'.' {
            if let Some(d) = in_digits.take() {
                push_token(stack.last_mut()?, &version[start..i], d, false);
                saw_token = true;
            }
            start = i + 1;
        } else if b == b'-' || b == b'_' {
            if let Some(d) = in_digits.take() {
                push_token(stack.last_mut()?, &version[start..i], d, false);
                saw_token = true;
            }
            stack.push(Vec::new());
            start = i + 1;
        } else {
            let d = b.is_ascii_digit();
            match in_digits {
                None => {
                    start = i;
                    in_digits = Some(d);
                }
                Some(prev) if prev != d => {
                    push_token(stack.last_mut()?, &version[start..i], prev, d);
                    saw_token = true;
                    stack.push(Vec::new());
                    start = i;
                    in_digits = Some(d);
                }
                Some(_) => {}
            }
        }
    }
    if let Some(d) = in_digits {
        push_token(stack.last_mut()?, &version[start..], d, false);
        saw_token = true;
    }
    if !saw_token {
        return None;
    }
    while stack.len() > 1 {
        let child = stack.pop()?;
        stack.last_mut()?.push(Item::List(child));
    }
    let mut items = stack.pop()?;
    let starts_with_word = matches!(items.first(), Some(Item::Word(_)));
    normalize(&mut items);
    Some(Parsed {
        starts_with_word,
        items,
    })
}

/// Compares an item against an absent (null) item in Maven order:
/// `0`/`ga`/empty list equal null, pre-release words are less, numbers and
/// unknown qualifiers (such as `-NEOFORGE`) are greater.
fn cmp_vs_null(item: &Item) -> Ordering {
    match item {
        Item::Num(0) => Ordering::Equal,
        Item::Num(_) => Ordering::Greater,
        Item::Word(w) => rank(w).cmp(&rank("")),
        Item::List(xs) => xs
            .iter()
            .map(cmp_vs_null)
            .find(|o| *o != Ordering::Equal)
            .unwrap_or(Ordering::Equal),
    }
}

fn cmp_item(a: &Item, b: &Item) -> Ordering {
    match (a, b) {
        (Item::Num(x), Item::Num(y)) => x.cmp(y),
        (Item::Num(_), Item::Word(_) | Item::List(_)) => Ordering::Greater,
        (Item::Word(_) | Item::List(_), Item::Num(_)) => Ordering::Less,
        (Item::Word(_), Item::List(_)) => Ordering::Less,
        (Item::List(_), Item::Word(_)) => Ordering::Greater,
        (Item::Word(x), Item::Word(y)) => match (rank(x), rank(y)) {
            (8, 8) => x.cmp(y),
            (r, s) => r.cmp(&s),
        },
        (Item::List(x), Item::List(y)) => cmp_list(x, y),
    }
}

fn cmp_list(a: &[Item], b: &[Item]) -> Ordering {
    for i in 0..a.len().max(b.len()) {
        let order = match (a.get(i), b.get(i)) {
            (Some(x), Some(y)) => cmp_item(x, y),
            (Some(x), None) => cmp_vs_null(x),
            (None, Some(y)) => cmp_vs_null(y).reverse(),
            (None, None) => Ordering::Equal,
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    Ordering::Equal
}

/// Which of two versions is newer; `None` when they cannot be compared (not
/// versions, or one starts with a word and the other with a number).
pub fn compare(a: &str, b: &str) -> Option<Ordering> {
    let (a, b) = (parse(a)?, parse(b)?);
    if a.starts_with_word != b.starts_with_word {
        return None;
    }
    Some(cmp_list(&a.items, &b.items))
}

/// Whether `version` is in any of `ranges`, written for `loader`; no ranges:
/// any version. `None` when that cannot be told.
pub fn allows(loader: Loader, ranges: &[String], version: &str) -> Option<bool> {
    if ranges.is_empty() {
        return Some(true);
    }
    let mut known = true;
    for range in ranges {
        let answer = if range.len() > MAX_RANGE {
            None
        } else if loader.maven() {
            maven(range, version)
        } else {
            fabric(range, version)
        };
        match answer {
            Some(true) => return Some(true),
            Some(false) => {}
            None => known = false,
        }
    }
    known.then_some(false)
}

// ----- Maven -----

/// A Maven range: restrictions joined by commas (`[1.0,2.0),[3.0,)`), `[a]`
/// for exactly one; a bare version only recommends itself and takes any.
fn maven(spec: &str, version: &str) -> Option<bool> {
    let spec: String = spec.chars().filter(|c| !c.is_whitespace()).collect();
    if spec.is_empty() || spec == "*" || !spec.starts_with(['[', '(']) {
        return Some(true);
    }
    let mut known = true;
    let mut rest = spec.as_str();
    while !rest.is_empty() {
        if !rest.starts_with(['[', '(']) {
            return None;
        }
        let close = rest.find([']', ')'])?;
        let from = rest.starts_with('[');
        let to = rest.as_bytes()[close] == b']';
        match restriction(&rest[1..close], from, to, version) {
            Some(true) => return Some(true),
            Some(false) => {}
            None => known = false,
        }
        rest = &rest[close + 1..];
        rest = rest.strip_prefix(',').unwrap_or(rest);
    }
    known.then_some(false)
}

fn restriction(body: &str, from: bool, to: bool, version: &str) -> Option<bool> {
    let Some((low, high)) = body.split_once(',') else {
        return Some(compare(version, body)? == Ordering::Equal);
    };
    if !low.is_empty() {
        let order = compare(version, low)?;
        if order == Ordering::Less || (order == Ordering::Equal && !from) {
            return Some(false);
        }
    }
    if !high.is_empty() {
        let order = compare(version, high)?;
        if order == Ordering::Greater || (order == Ordering::Equal && !to) {
            return Some(false);
        }
    }
    Some(true)
}

// ----- Fabric -----

/// A Fabric predicate: constraints joined by spaces, all of which must hold.
fn fabric(predicate: &str, version: &str) -> Option<bool> {
    let mut known = true;
    for constraint in predicate.split_whitespace() {
        match fabric_one(constraint, version) {
            Some(true) => {}
            Some(false) => return Some(false),
            None => known = false,
        }
    }
    known.then_some(true)
}

/// The numbers a version starts with (`1.21.1-pre2` → 1, 21, 1).
fn numbers(version: &str) -> Vec<u64> {
    let mut out = Vec::new();
    for piece in version
        .split(['+', '-'])
        .next()
        .unwrap_or_default()
        .split('.')
    {
        let digits: String = piece.chars().take_while(char::is_ascii_digit).collect();
        match digits.parse() {
            Ok(n) => out.push(n),
            Err(_) => break,
        }
        if digits.len() != piece.len() {
            break;
        }
    }
    out
}

/// The version after the `at`-th number goes one up (`1.21.4`, 1 → `1.22`).
fn bump(numbers: &[u64], at: usize) -> Option<String> {
    let mut kept: Vec<u64> = numbers.get(..=at)?.to_vec();
    let last = kept.last_mut()?;
    *last = last.checked_add(1)?;
    Some(
        kept.iter()
            .map(u64::to_string)
            .collect::<Vec<_>>()
            .join("."),
    )
}

fn at_least(version: &str, low: &str) -> Option<bool> {
    Some(compare(version, low)? != Ordering::Less)
}

fn below(version: &str, high: &str) -> Option<bool> {
    Some(compare(version, high)? == Ordering::Less)
}

fn between(version: &str, low: &str, high: &str) -> Option<bool> {
    Some(at_least(version, low)? && below(version, high)?)
}

fn fabric_one(constraint: &str, version: &str) -> Option<bool> {
    if constraint == "*" {
        return Some(true);
    }
    let (op, bound) = [">=", "<=", ">", "<", "=", "~", "^"]
        .iter()
        .find_map(|op| constraint.strip_prefix(op).map(|b| (*op, b)))
        .unwrap_or(("", constraint));
    // `1.21.x`: the numbers before the x are fixed.
    let pieces: Vec<&str> = bound.split('.').collect();
    if let Some(wild) = pieces.iter().position(|p| matches!(*p, "x" | "X" | "*")) {
        if wild == 0 {
            return Some(true);
        }
        let fixed = pieces[..wild].join(".");
        let high = bump(&numbers(&fixed), wild - 1)?;
        return match op {
            ">=" => at_least(version, &fixed),
            ">" => at_least(version, &high),
            "<" => below(version, &fixed),
            "<=" => below(version, &high),
            _ => between(version, &fixed, &high),
        };
    }
    match op {
        ">=" => at_least(version, bound),
        "<=" => Some(compare(version, bound)? != Ordering::Greater),
        ">" => Some(compare(version, bound)? == Ordering::Greater),
        "<" => below(version, bound),
        // ~1.21.1: the same 1.21; ~1: the same 1.
        "~" => {
            let numbers = numbers(bound);
            let at = if numbers.len() >= 2 { 1 } else { 0 };
            between(version, bound, &bump(&numbers, at)?)
        }
        // ^1.2.3: the same major version.
        "^" => between(version, bound, &bump(&numbers(bound), 0)?),
        _ => Some(compare(version, bound)? == Ordering::Equal),
    }
}
