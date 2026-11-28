//! Our review of a project, as the catalog gives it to the launcher's page
//! (`GET /v1/projects/<id>/review`): read again here with bounds, in one language,
//! with only the catalog's own pictures. The page shows it first and the author's own
//! text behind a switch.

use serde::Serialize;
use serde_json::{Map, Value};

use super::{line, our_picture};

/// The languages reviews are written in; any other interface reads the source one.
const LANGS: [&str; 2] = ["en", "ru"];
const MAX_SECTIONS: usize = 14;
const MAX_CLAIMS: usize = 40;
const MAX_PICTURES: usize = 12;
const MAX_ROWS: usize = 40;
/// The tables of a mod's things a review gives, and the rows of each.
const MAX_THINGS: usize = 6;
const MAX_THING_ROWS: usize = 30;
const MAX_COLUMNS: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    /// When a moderator released it (Unix seconds).
    pub at: i64,
    /// The language it is in: a language tag.
    pub lang: String,
    pub summary: String,
    pub sections: Vec<Section>,
    /// The bot's numbers, made by our code from its play.
    pub table: Vec<Row>,
    /// The section after which the table goes.
    pub table_at: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub heading: String,
    /// Its claims as points rather than one paragraph.
    pub list: bool,
    pub claims: Vec<Claim>,
    pub pictures: Vec<Shot>,
    /// The tables of the mod's things shown after it (its food, tools, mobs…).
    pub tables: Vec<Things>,
}

/// A table of the mod's things the catalog's code made from the bot's play: the mod's
/// rows, then the plain game's for comparison.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Things {
    pub id: String,
    pub title: String,
    pub columns: Vec<String>,
    pub rows: Vec<ThingRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThingRow {
    pub cells: Vec<String>,
    /// A row of the game without mods.
    pub plain: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Claim {
    pub text: String,
    /// The one a player should not miss.
    pub lead: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shot {
    pub caption: String,
    /// The claim of its section it shows: the page puts it right after that claim.
    pub after: usize,
    pub thumb: String,
    pub full: String,
    /// The same picture moving (an animated WebP), when the catalog made one.
    pub anim: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub label: String,
    pub plain: String,
    pub with: String,
    pub change: String,
    /// Whether the change is clear; an unclear one is shown muted.
    pub clear: bool,
    /// `better`, `worse` or empty.
    pub tone: String,
}

/// The review in the interface's language (else the source language), or `None` when the
/// catalog has none or what it sent does not hold together.
pub fn review_of(value: &Value, ui_lang: Option<&str>) -> Option<Review> {
    let review = &value["review"];
    if review["label"].as_str() != Some("bot") {
        return None;
    }
    let lang = match ui_lang {
        Some(l) if LANGS.contains(&l) => l,
        _ => "en",
    };
    let text = &review[lang];
    let summary = line(text["summary"].as_str()?, 400);
    if summary.is_empty() {
        return None;
    }
    let empty = Map::new();
    let pictures = review["pictures"].as_object().unwrap_or(&empty);
    let mut used: Vec<String> = Vec::new();
    let things = things_of(&text["tables"]);
    let mut placed: Vec<&str> = Vec::new();
    let mut sections = Vec::new();
    for sec in text["sections"].as_array()?.iter().take(MAX_SECTIONS) {
        let heading = line(sec["heading"].as_str().unwrap_or_default(), 120);
        if heading.is_empty() {
            continue;
        }
        let mut claims: Vec<Claim> = sec["claims"]
            .as_array()
            .into_iter()
            .flatten()
            .take(MAX_CLAIMS)
            .filter_map(|c| {
                let text = line(c["text"].as_str()?, 600);
                (!text.is_empty()).then_some(Claim {
                    text,
                    lead: c["lead"] == true,
                })
            })
            .collect();
        if claims.is_empty() {
            let text = line(sec["text"].as_str().unwrap_or_default(), 4000);
            if text.is_empty() {
                continue;
            }
            claims.push(Claim { text, lead: false });
        }
        let mut shots = Vec::new();
        for pic in sec["pictures"]
            .as_array()
            .into_iter()
            .flatten()
            .take(MAX_PICTURES)
        {
            let Some(id) = pic["id"].as_str().filter(|id| picture_id(id)) else {
                continue;
            };
            if used.iter().any(|u| u == id) {
                continue;
            }
            let files = &pictures.get(id).cloned().unwrap_or(Value::Null);
            let full = files["url"].as_str().and_then(our_picture);
            let thumb = files["thumb"]
                .as_str()
                .and_then(our_picture)
                .or(full.clone());
            let caption = line(pic["caption"].as_str().unwrap_or_default(), 300);
            let (Some(full), Some(thumb)) = (full, thumb) else {
                continue;
            };
            if caption.is_empty() {
                continue;
            }
            used.push(id.to_owned());
            let anim = files["anim"]
                .as_str()
                .and_then(our_picture)
                .filter(|a| a.ends_with(".webp"));
            // After the claim it shows; one kept before that went after the last claim.
            let after = pic["after"]
                .as_u64()
                .and_then(|a| usize::try_from(a).ok())
                .filter(|a| *a < claims.len())
                .unwrap_or(claims.len() - 1);
            shots.push(Shot {
                caption,
                after,
                thumb,
                full,
                anim,
            });
        }
        let mut tables = Vec::new();
        for id in sec["tables"]
            .as_array()
            .into_iter()
            .flatten()
            .take(MAX_THINGS)
            .filter_map(Value::as_str)
        {
            if placed.contains(&id) {
                continue;
            }
            if let Some(table) = things.iter().find(|t| t.id == id) {
                placed.push(&table.id);
                tables.push(table.clone());
            }
        }
        sections.push(Section {
            heading,
            list: sec["kind"].as_str() == Some("list"),
            claims,
            pictures: shots,
            tables,
        });
    }
    if sections.is_empty() {
        return None;
    }
    let table = text["table"]
        .as_array()
        .into_iter()
        .flatten()
        .take(MAX_ROWS)
        .filter_map(|r| {
            let label = line(r["label"].as_str()?, 100);
            let plain = line(r["plain"].as_str()?, 240);
            let with = line(r["with"].as_str()?, 240);
            if label.is_empty() || plain.is_empty() || with.is_empty() {
                return None;
            }
            let tone = match r["tone"].as_str() {
                Some(t @ ("better" | "worse")) => t.to_owned(),
                _ => String::new(),
            };
            Some(Row {
                label,
                plain,
                with,
                change: line(r["change"].as_str().unwrap_or_default(), 100),
                clear: r["clear"] == true,
                tone,
            })
        })
        .collect();
    let table_at = text["tableAt"]
        .as_u64()
        .and_then(|a| usize::try_from(a).ok())
        .unwrap_or(0)
        .min(sections.len() - 1);
    Some(Review {
        at: review["at"].as_i64().unwrap_or(0).max(0),
        lang: lang.to_owned(),
        summary,
        sections,
        table,
        table_at,
    })
}

/// The tables of a mod's things a review gives (`food`, `tools`…), each whole: a title,
/// two to six columns, rows of as many cells, and at least one row of the mod's own.
fn things_of(value: &Value) -> Vec<Things> {
    let mut out: Vec<Things> = Vec::new();
    for t in value.as_array().into_iter().flatten().take(MAX_THINGS) {
        let Some(id) = t["id"].as_str().filter(|id| {
            matches!(
                *id,
                "food" | "weapons" | "tools" | "armor" | "mobs" | "crops"
            )
        }) else {
            continue;
        };
        if out.iter().any(|x| x.id == id) {
            continue;
        }
        let title = line(t["title"].as_str().unwrap_or_default(), 100);
        let columns: Vec<String> = t["columns"]
            .as_array()
            .into_iter()
            .flatten()
            .take(MAX_COLUMNS)
            .map(|c| line(c.as_str().unwrap_or_default(), 40))
            .collect();
        if title.is_empty() || columns.len() < 2 || columns.iter().any(String::is_empty) {
            continue;
        }
        let rows: Vec<ThingRow> = t["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .take(MAX_THING_ROWS)
            .filter_map(|r| {
                let cells: Vec<String> = r["cells"]
                    .as_array()?
                    .iter()
                    .map(|c| line(c.as_str().unwrap_or_default(), 60))
                    .collect();
                (cells.len() == columns.len() && cells.iter().all(|c| !c.is_empty())).then(|| {
                    ThingRow {
                        cells,
                        plain: r["plain"] == true,
                    }
                })
            })
            .collect();
        if rows.iter().any(|r| !r.plain) {
            out.push(Things {
                id: id.to_owned(),
                title,
                columns,
                rows,
            });
        }
    }
    out
}

/// p1 to p999: a review's pictures.
fn picture_id(id: &str) -> bool {
    let Some(n) = id.strip_prefix('p') else {
        return false;
    };
    (1..=3).contains(&n.len()) && !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn pic(hash: char, ext: &str) -> String {
        format!(
            "https://{}/i/{}.{ext}",
            super::super::FILES_HOST,
            hash.to_string().repeat(64)
        )
    }

    fn sample() -> Value {
        let text = |lang: &str| {
            json!({
                "summary": format!("A wand mod ({lang})."),
                "sections": [
                    { "heading": "What it adds", "kind": "text", "text": "x", "claims": [
                        { "text": "It adds a <b>wand</b>.", "lead": true },
                        { "text": "The wand casts fire.", "lead": false },
                    ], "pictures": [
                        { "id": "p1", "caption": "The wand", "after": 0 },
                        { "id": "p1", "caption": "Again" },
                        { "id": "p2", "caption": "Elsewhere" },
                        { "id": "../x", "caption": "Junk" },
                        { "id": "p3", "caption": "Moving", "after": 99 },
                    ], "tables": ["food", "food", "mobs", "nothing"] },
                    { "heading": "", "claims": [{ "text": "No heading" }] },
                    { "heading": "In short", "kind": "list", "claims": [] , "text": "Fine.",
                      "tables": ["food", "tools"] },
                ],
                "tables": [
                    { "id": "food", "title": "Food", "columns": ["Food", "Hunger"], "rows": [
                        { "cells": ["Stew", "14"], "plain": false },
                        { "cells": ["Bread", "5"], "plain": true },
                        { "cells": ["Short"], "plain": false },
                        { "cells": ["", "1"], "plain": false },
                    ] },
                    { "id": "mobs", "title": "Mobs", "columns": ["Mob", "Health"], "rows": [
                        { "cells": ["Zombie", "20"], "plain": true },
                    ] },
                    { "id": "tools", "title": "", "columns": ["Tool", "Speed"], "rows": [
                        { "cells": ["Knife", "2"] },
                    ] },
                    { "id": "../x", "title": "Junk", "columns": ["A", "B"], "rows": [
                        { "cells": ["a", "b"] },
                    ] },
                ],
                "table": [
                    { "label": "Frames", "plain": "60", "with": "58", "change": "-3%", "tone": "worse", "clear": true },
                    { "label": "Junk", "plain": "", "with": "1" },
                    { "label": "Load", "plain": "10 s", "with": "10 s", "change": "", "tone": "<b>" },
                ],
                "tableAt": 9,
            })
        };
        json!({ "review": {
            "label": "bot", "at": 20,
            "pictures": {
                "p1": { "url": pic('a', "jpg"), "thumb": pic('b', "jpg") },
                "p2": { "url": "https://evil.example/i/x.jpg", "thumb": "https://evil.example/i/x.jpg" },
                "p3": { "url": pic('c', "jpg"), "anim": pic('d', "webp") },
            },
            "en": text("en"), "ru": text("ru"),
        } })
    }

    #[test]
    fn a_review_is_read_in_the_interfaces_language_with_our_pictures_only() {
        let ru = review_of(&sample(), Some("ru")).unwrap();
        assert_eq!(ru.lang, "ru");
        assert_eq!(ru.summary, "A wand mod (ru).");
        // The source language for every other language a review is not written in.
        assert_eq!(review_of(&sample(), Some("de")).unwrap().lang, "en");
        assert_eq!(review_of(&sample(), None).unwrap().lang, "en");
        // A section without a heading is left out; one without claims keeps its text.
        assert_eq!(ru.sections.len(), 2);
        assert!(ru.sections[1].list);
        assert_eq!(ru.sections[1].claims[0].text, "Fine.");
        // Text stays text: the page escapes it.
        assert_eq!(ru.sections[0].claims[0].text, "It adds a <b>wand</b>.");
        assert!(ru.sections[0].claims[0].lead);
        // Each picture once, only from the catalog's files.
        let shots = &ru.sections[0].pictures;
        assert_eq!(shots.len(), 2);
        assert_eq!(shots[0].thumb, pic('b', "jpg"));
        assert_eq!(shots[1].anim.as_deref(), Some(pic('d', "webp").as_str()));
        assert_eq!(shots[1].thumb, pic('c', "jpg"));
        // Each after the claim it shows; one out of bounds after the last.
        assert_eq!(shots[0].after, 0);
        assert_eq!(shots[1].after, 1);
        // A table of things: once, whole rows only, and only with a row of the mod's own.
        let tables = &ru.sections[0].tables;
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].id, "food");
        assert_eq!(tables[0].rows.len(), 2);
        assert!(tables[0].rows[1].plain);
        // Placed once: a later section naming it again gets nothing.
        assert!(ru.sections[1].tables.is_empty());
        // The table: whole rows only, a tone from the two known; its place in bounds.
        assert_eq!(ru.table.len(), 2);
        assert_eq!(ru.table[0].tone, "worse");
        assert!(ru.table[0].clear);
        assert!(!ru.table[1].clear);
        assert_eq!(ru.table[1].tone, "");
        assert_eq!(ru.table_at, 1);
    }

    #[test]
    fn junk_gives_no_review() {
        assert_eq!(review_of(&json!({ "review": null }), Some("ru")), None);
        assert_eq!(review_of(&json!("nope"), Some("ru")), None);
        let mut human = sample();
        human["review"]["label"] = json!("human");
        assert_eq!(review_of(&human, Some("ru")), None);
        let mut empty = sample();
        empty["review"]["ru"]["sections"] = json!([]);
        assert_eq!(review_of(&empty, Some("ru")), None);
        assert!(picture_id("p1") && picture_id("p160"));
        assert!(!picture_id("p0") && !picture_id("p1000") && !picture_id("x1") && !picture_id("p"));
    }
}
