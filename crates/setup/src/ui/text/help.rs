//! The words of the uninstaller's help (`layout/help.rs`).

use super::{Arg, Lang, Reader, Span};
use crate::help::{Cure, When};

pub struct HelpWords {
    pub title: &'static str,
    pub crash_title: &'static str,
    pub cure_add: &'static str,
    pub cure_update: &'static str,
    pub cure_disable: &'static str,
    pub cure_play: &'static str,
    pub ask_title: &'static str,
    pub ask_says: &'static str,
    pub ask_cut: &'static str,
    pub ask_button: &'static str,
    pub tell_title: &'static str,
    pub tell_lead: &'static str,
    pub tell_hint: &'static str,
    pub tell_reads: &'static str,
    pub reading_title: &'static str,
    pub reading_crash: &'static str,
    pub reading: &'static str,
    pub told_title: &'static str,
    pub told_mod: &'static str,
    pub told_wrong: &'static str,
    pub told_again: &'static str,
    pub told_show: &'static str,
    pub told_chat: &'static str,
    pub unseen_title: &'static str,
    pub unseen_says: &'static str,
    pub offline_title: &'static str,
    pub busy_title: &'static str,
    pub busy_crash: &'static str,
    pub busy_chat: &'static str,
    pub smooth_title: &'static str,
    pub smooth_says: &'static str,
    pub smooth_on: &'static str,
    pub sign_title: &'static str,
    pub sign_bought: [&'static str; 2],
    pub sign_ends: [&'static str; 2],
    pub sign_password: [&'static str; 2],
    pub bought_title: &'static str,
    pub bought_account: &'static str,
    pub bought_line: &'static str,
    pub bought_says: &'static str,
    pub bought_other: &'static str,
    pub bought_nick: &'static str,
    pub friends_title: &'static str,
    pub friends_join: [&'static str; 2],
    pub friends_mods: [&'static str; 2],
    pub friends_invite: [&'static str; 2],
    pub hard_title: &'static str,
    pub hard_lead: &'static str,
    pub hard: [&'static str; 4],
    pub scan: [&'static str; 2],
    pub clean_title: &'static str,
    pub clean_says: &'static str,
    pub clean_open: &'static str,
    pub doubt_says: &'static str,
    pub doubt_open: &'static str,
    pub changed: [&'static str; 2],
    pub changed_fix: &'static str,
    pub signed: [&'static str; 2],
    pub signed_more: &'static str,
    pub unknown: [&'static str; 2],
}

impl Reader<'_> {
    pub(super) fn help(&self) -> HelpWords {
        let c = self;
        let pair = |key: &str| [c.word(&format!("{key}.0")), c.word(&format!("{key}.1"))];
        HelpWords {
            title: c.word("un.help.title"),
            crash_title: c.word("un.crash.title"),
            cure_add: c.word("un.cure.button.add"),
            cure_update: c.word("un.cure.button.update"),
            cure_disable: c.word("un.cure.button.disable"),
            cure_play: c.word("un.cure.button.play"),
            ask_title: c.word("un.ask.title"),
            ask_says: c.word("un.ask.says"),
            ask_cut: c.word("un.ask.cut"),
            ask_button: c.word("un.hard.fenek"),
            tell_title: c.word("un.tell.title"),
            tell_lead: c.word("un.tell.lead"),
            tell_hint: c.word("un.tell.hint"),
            tell_reads: c.word("un.tell.reads"),
            reading_title: c.word("un.reading.title"),
            reading_crash: c.word("un.reading.crash"),
            reading: c.word("un.reading.words"),
            told_title: c.word("un.told.title"),
            told_mod: c.word("un.told.mod"),
            told_wrong: c.word("un.told.wrong"),
            told_again: c.word("un.told.again"),
            told_show: c.word("un.told.show"),
            told_chat: c.word("un.told.chat"),
            unseen_title: c.word("un.unseen.title"),
            unseen_says: c.word("un.unseen.says"),
            offline_title: c.word("un.told.offline"),
            busy_title: c.word("un.busy.title"),
            busy_crash: c.word("un.busy.crash"),
            busy_chat: c.word("un.busy.chat"),
            smooth_title: c.word("un.smooth.title"),
            smooth_says: c.word("un.smooth.says"),
            smooth_on: c.word("un.smooth.on"),
            sign_title: c.word("un.sign.title"),
            sign_bought: pair("un.sign.bought"),
            sign_ends: pair("un.sign.ends"),
            sign_password: pair("un.sign.password"),
            bought_title: c.word("un.bought.title"),
            bought_account: c.word("un.bought.account"),
            bought_line: c.word("un.bought.line"),
            bought_says: c.word("un.bought.says"),
            bought_other: c.word("un.bought.other"),
            bought_nick: c.word("un.bought.nick"),
            friends_title: c.word("un.friends.title"),
            friends_join: pair("un.friends.join"),
            friends_mods: pair("un.friends.mods"),
            friends_invite: pair("un.friends.invite"),
            hard_title: c.word("un.hard.title"),
            hard_lead: c.word("un.hard.lead"),
            hard: ["mods", "play", "skin", "fenek"].map(|k| c.word(&format!("un.hard.{k}"))),
            scan: [c.word("un.scan.title"), c.word("un.scan.status")],
            clean_title: c.word("un.virus.clean"),
            clean_says: c.word("un.virus.clean_says"),
            clean_open: c.word("un.virus.clean_open"),
            doubt_says: c.word("un.virus.doubt_says"),
            doubt_open: c.word("un.virus.doubt_open"),
            changed: pair("un.virus.changed"),
            changed_fix: c.word("un.virus.changed_fix"),
            signed: pair("un.virus.signed"),
            signed_more: c.word("un.virus.signed_more"),
            unknown: pair("un.virus.unknown"),
        }
    }
}

/// Around a name put into a template: no name holds these characters (`help::word`).
const NAME: [char; 2] = ['\u{2}', '\u{3}'];

/// A catalog's words with a bold part between `<b>` and `</b>`.
pub fn marked(text: &str) -> Vec<Span> {
    named(&text.replace("<b>", "\u{2}").replace("</b>", "\u{3}"))
}

/// Words with the filled in names bold.
fn named(text: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    for (i, part) in text.split(NAME).enumerate() {
        if !part.is_empty() {
            let span = if i % 2 == 1 { Span::bold } else { Span::plain };
            spans.push(span(part.to_owned()));
        }
    }
    spans
}

/// Fenek's words, the mod's `name` in them bold.
pub fn with_name(words: &str, name: &str) -> Vec<Span> {
    let bold = format!("{}{name}{}", NAME[0], NAME[1]);
    let words = words.replace(NAME, " ");
    if name.is_empty() {
        return vec![Span::plain(words)];
    }
    named(&words.replacen(name, &bold, 1))
}

/// What broke the game and what is done about it.
pub fn cure(lang: Lang, cure: &Cure) -> Vec<Span> {
    let name = |n: &str| format!("{}{n}{}", NAME[0], NAME[1]);
    let about = |key: &str, m: &str| lang.say(key, &[("mod", Arg::Text(&name(m)))]);
    let said = match cure {
        Cure::Add { about, needs } => {
            let (about, needs) = (name(about), name(needs));
            let args = [("mod", Arg::Text(&about)), ("needs", Arg::Text(&needs))];
            lang.say("un.cure.add", &args)
        }
        Cure::Update(m) => about("un.cure.update", m),
        Cure::Disable(m) => about("un.cure.disable", m),
        Cure::Memory => lang.say("un.cure.memory", &[]),
        Cure::Java => lang.say("un.cure.java", &[]),
        Cure::Graphics => lang.say("un.cure.graphics", &[]),
        Cure::Repair => lang.say("un.cure.repair", &[]),
    };
    named(&said)
}

/// "Yesterday, 18:40".
pub fn played(lang: Lang, when: &When) -> String {
    match when {
        When::Today(time) => lang.say("un.when.today", &[("time", Arg::Text(time))]),
        When::Yesterday(time) => lang.say("un.when.yesterday", &[("time", Arg::Text(time))]),
        When::Date(date) => date.clone(),
    }
}

/// "Yesterday: 24 frames per second", or only when it was played.
pub fn frames(lang: Lang, when: &When, fps: Option<u32>) -> String {
    let Some(fps) = fps else {
        return played(lang, when);
    };
    let n = ("n", Arg::Number(u64::from(fps)));
    match when {
        When::Today(_) => lang.say("un.smooth.today", &[n]),
        When::Yesterday(_) => lang.say("un.smooth.yesterday", &[n]),
        When::Date(date) => lang.say("un.smooth.date", &[n, ("date", Arg::Text(date))]),
    }
}

fn number(lang: Lang, key: &str, n: u32) -> String {
    lang.say(key, &[("n", Arg::Number(u64::from(n)))])
}

/// "One antivirus isn't sure".
pub fn doubt(lang: Lang, flagged: u32) -> String {
    number(lang, "un.virus.doubt", flagged)
}

/// "70 antiviruses checked Fenek and found nothing".
pub fn found_nothing(lang: Lang, clean: u32) -> String {
    number(lang, "un.virus.nothing", clean)
}

/// "The other 69 say it's clean".
pub fn others_clean(lang: Lang, clean: u32) -> String {
    number(lang, "un.virus.others", clean)
}

/// "of 70", under the ring's number.
pub fn of_antiviruses(lang: Lang, all: u32) -> String {
    lang.say("un.virus.of", &[("total", Arg::Number(u64::from(all)))])
}

/// "Version 1.2.9, checked yesterday".
pub fn checked(lang: Lang, version: &str, when: &When) -> String {
    let version = ("version", Arg::Text(version));
    match when {
        When::Today(_) => lang.say("un.virus.checked.today", &[version]),
        When::Yesterday(_) => lang.say("un.virus.checked.yesterday", &[version]),
        When::Date(date) => lang.say(
            "un.virus.checked.date",
            &[version, ("date", Arg::Text(date))],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A count given as text fits no catalog with plural forms, and the fallback shows instead.
    #[test]
    fn counts_of_antiviruses_are_said_in_every_catalog() {
        let en = Lang::En;
        for &lang in super::super::langs() {
            for n in [1, 2, 3, 5, 11, 21, 69, 70] {
                let said = [
                    doubt(lang, n),
                    found_nothing(lang, n),
                    others_clean(lang, n),
                    of_antiviruses(lang, n),
                ];
                let fallback = [
                    doubt(en, n),
                    found_nothing(en, n),
                    others_clean(en, n),
                    of_antiviruses(en, n),
                ];
                for (said, fallback) in said.iter().zip(&fallback) {
                    assert!(lang == en || said != fallback, "{} {said}", lang.tag());
                }
                for counted in &said[2..] {
                    assert!(counted.contains(&n.to_string()), "{} {counted}", lang.tag());
                }
            }
        }
    }

    #[test]
    fn names_stand_out() {
        let bold = |spans: &[Span]| -> Vec<String> {
            spans
                .iter()
                .filter(|s| s.bold)
                .map(|s| s.text.clone())
                .collect()
        };
        for &lang in super::super::langs() {
            let add = Cure::Add {
                about: "Iris <b>".into(),
                needs: "Sodium".into(),
            };
            assert!(bold(&cure(lang, &add)).iter().any(|b| b == "Sodium"));
            let one = cure(lang, &Cure::Disable("Create".into()));
            assert_eq!(bold(&one), ["Create"], "{}", lang.tag());
            let h = &lang.un().help;
            for text in [h.bought_says, h.clean_says] {
                assert_eq!(bold(&marked(text)).len(), 1, "{} {text}", lang.tag());
            }
        }
    }
}
