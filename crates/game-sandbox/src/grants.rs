//! The ledger of what each sandboxed start gave its Windows account (`windows`): plain
//! rules, tested on every system.
//!
//! The installations share the player's account, so what one start grants (its game
//! folder, its version's files, the folders above them) would stay open to the next
//! game, whatever installation it is. Each start writes its grants here under its hold,
//! a file the launcher and the starter keep open while the game runs; the next start
//! takes back the grants of the holds no one keeps open any more, except those a live
//! start or this one also needs.

/// The longest ledger read; anything after it is left out.
pub const MAX_LEDGER_BYTES: usize = 1 << 20;
/// The most grants kept.
pub const MAX_GRANTS: usize = 4096;
/// The longest path recorded (Windows' own longest).
const MAX_PATH: usize = 32_767;

/// One grant: whose start (`hold`), to which account (`sid`), what (`kind`), where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    /// The hold file's name: 32 hex digits.
    pub hold: String,
    /// The account's SID, `S-1-…`.
    pub sid: String,
    pub kind: Kind,
    /// The start's installation: its game folder, in the form the launcher compares
    /// paths in. Two installations may share the folder above.
    pub installation: String,
    /// An absolute path, in the form the launcher compares paths in.
    pub path: String,
}

/// What a grant gave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Read, for everything in it.
    Read,
    /// Write, for everything in it.
    Write,
    /// List the folder itself.
    List,
}

impl Kind {
    fn letter(self) -> char {
        match self {
            Self::Read => 'R',
            Self::Write => 'W',
            Self::List => 'L',
        }
    }

    fn of(letter: &str) -> Option<Self> {
        match letter {
            "R" => Some(Self::Read),
            "W" => Some(Self::Write),
            "L" => Some(Self::List),
            _ => None,
        }
    }
}

/// Whether `text` is a hold's name: 32 lowercase hex digits.
pub fn valid_hold(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether `text` looks like a SID in its text form.
fn valid_sid(text: &str) -> bool {
    text.len() <= 184
        && text.starts_with("S-1-")
        && text[4..]
            .split('-')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether `text` is an absolute Windows path the ledger can hold: a drive or a share,
/// no line break or tab.
fn valid_path(text: &str) -> bool {
    let bytes = text.as_bytes();
    let drive =
        bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\';
    let share = text.starts_with(r"\\") && !text.starts_with(r"\\?\");
    text.len() <= MAX_PATH && (drive || share) && !text.chars().any(|c| c.is_control())
}

impl Grant {
    /// A grant from its parts, or `None` when one of them cannot be recorded.
    pub fn new(hold: &str, sid: &str, kind: Kind, installation: &str, path: &str) -> Option<Self> {
        (valid_hold(hold) && valid_sid(sid) && valid_path(installation) && valid_path(path)).then(
            || Self {
                hold: hold.to_owned(),
                sid: sid.to_owned(),
                kind,
                installation: installation.to_owned(),
                path: path.to_owned(),
            },
        )
    }

    fn same_place(&self, other: &Self) -> bool {
        self.sid == other.sid && self.path.eq_ignore_ascii_case(&other.path)
    }
}

/// The ledger's grants: one a line, `hold sid kind path` with tabs. A line that is not
/// one is left out, as is everything after [`MAX_GRANTS`] or [`MAX_LEDGER_BYTES`].
pub fn parse(text: &str) -> Vec<Grant> {
    let mut end = text.len().min(MAX_LEDGER_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end]
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(5, '\t');
            let (hold, sid, kind, installation, path) = (
                parts.next()?,
                parts.next()?,
                parts.next()?,
                parts.next()?,
                parts.next()?,
            );
            Grant::new(hold, sid, Kind::of(kind)?, installation, path)
        })
        .take(MAX_GRANTS)
        .collect()
}

/// The ledger's text for `grants`, at most [`MAX_GRANTS`] of them (the last ones).
pub fn render(grants: &[Grant]) -> String {
    let from = grants.len().saturating_sub(MAX_GRANTS);
    grants[from..]
        .iter()
        .map(|g| {
            format!(
                "{}\t{}\t{}\t{}\t{}\n",
                g.hold,
                g.sid,
                g.kind.letter(),
                g.installation,
                g.path
            )
        })
        .collect()
}

/// What a start does with the ledger `old`, given which holds are still kept open
/// (`live`), the player's sandbox accounts' SIDs (`accounts`) and its own grants
/// (`ours`): the ledger it writes (the live starts' grants and its own), the grants it
/// takes back (the ended starts', once each) and the kept grants it gives again after
/// that. A read or write taken back takes all the account's allowed entries at its
/// place, so a kept grant there is given again; an ended grant whose place keeps the
/// same or a write grant stays, since nothing more is open there. A grant of any other
/// SID is dropped untouched: an edited or broken line never takes anyone else's rights.
pub fn plan(
    old: Vec<Grant>,
    live: impl Fn(&str) -> bool,
    accounts: &[&str],
    ours: Vec<Grant>,
) -> (Vec<Grant>, Vec<Grant>, Vec<Grant>) {
    let (mut kept, ended): (Vec<Grant>, Vec<Grant>) = old
        .into_iter()
        .filter(|g| accounts.contains(&g.sid.as_str()))
        .partition(|g| live(&g.hold));
    kept.extend(ours);
    let mut back: Vec<Grant> = Vec::new();
    for grant in ended {
        let covered = kept
            .iter()
            .any(|k| k.same_place(&grant) && (k.kind == grant.kind || k.kind == Kind::Write));
        if covered
            || back
                .iter()
                .any(|b| b.same_place(&grant) && b.kind == grant.kind)
        {
            continue;
        }
        back.push(grant);
    }
    // Only a read or write is taken back by all the account's entries at its place; a
    // list goes by itself.
    let again: Vec<Grant> = kept
        .iter()
        .filter(|k| back.iter().any(|b| b.kind != Kind::List && b.same_place(k)))
        .cloned()
        .collect();
    (kept, back, again)
}

/// Whether a start of `installation` as `sid` would run beside a live start of another
/// installation as the same account (one of `old` whose hold is `live`, with a write):
/// that one's folders stay open to the account, so this start is not closed in. Two
/// installations are the same only when their game folders are.
pub fn beside_another(
    old: &[Grant],
    live: impl Fn(&str) -> bool,
    sid: &str,
    installation: &str,
) -> bool {
    old.iter().any(|g| {
        g.sid == sid
            && g.kind == Kind::Write
            && !g.installation.eq_ignore_ascii_case(installation)
            && live(&g.hold)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SID: &str = "S-1-5-21-1-2-3-1001";
    const OTHER_SID: &str = "S-1-5-21-1-2-3-1002";

    fn hold(n: u8) -> String {
        format!("{n:032x}")
    }

    fn grant(h: u8, sid: &str, kind: Kind, path: &str) -> Grant {
        Grant::new(&hold(h), sid, kind, &format!(r"C:\installation{h}"), path)
            .expect("a valid grant")
    }

    #[test]
    fn the_ledger_reads_back_what_it_wrote() {
        let grants = vec![
            grant(
                1,
                SID,
                Kind::Write,
                r"C:\Users\p\AppData\Local\launcher\instances\a\game",
            ),
            grant(
                1,
                SID,
                Kind::List,
                r"C:\Users\p\AppData\Local\launcher\instances\a",
            ),
            grant(2, OTHER_SID, Kind::Read, r"\\server\share\java"),
        ];
        assert_eq!(parse(&render(&grants)), grants);
    }

    #[test]
    fn junk_lines_are_left_out() {
        let good = grant(1, SID, Kind::Read, r"D:\games\libraries");
        let text = [
            "",
            "nonsense",
            &format!("{}\t{SID}\tX\tC:\\i\tC:\\a", hold(1)),
            &format!("ABC\t{SID}\tR\tC:\\i\tC:\\a"),
            &format!("{}\tS-1-5-x\tR\tC:\\i\tC:\\a", hold(1)),
            &format!("{}\t{SID}\tR\tC:\\i\trelative\\path", hold(1)),
            &format!("{}\t{SID}\tR\tC:\\i\t\\\\?\\C:\\a", hold(1)),
            &format!("{}\t{SID}\tR\tC:\\i\tC:\\a\u{7}b", hold(1)),
            &render(std::slice::from_ref(&good)),
        ]
        .join("\n");
        assert_eq!(parse(&text), vec![good]);
        assert!(Grant::new(&hold(1), SID, Kind::Read, "C:\\i", "C:\\a\nb").is_none());
        assert!(Grant::new(&hold(1), SID, Kind::Read, "relative", "C:\\a").is_none());
        // A line of the older form, without the installation: left out.
        assert!(parse(&format!("{}\t{SID}\tR\tC:\\a\n", hold(1))).is_empty());
    }

    #[test]
    fn a_long_ledger_is_cut() {
        let one = render(&[grant(1, SID, Kind::Read, r"C:\a")]);
        let text = one.repeat(MAX_GRANTS + 10);
        assert_eq!(parse(&text).len(), MAX_GRANTS);
        let many: Vec<Grant> = (0..MAX_GRANTS + 3)
            .map(|i| grant(1, SID, Kind::Read, &format!(r"C:\a{i}")))
            .collect();
        let kept = parse(&render(&many));
        assert_eq!(kept.len(), MAX_GRANTS);
        assert_eq!(
            kept.last().map(|g| g.path.as_str()),
            Some(&*format!(r"C:\a{}", MAX_GRANTS + 2))
        );
        // Cut inside a character: still read.
        let wide = "é".repeat(MAX_LEDGER_BYTES);
        assert!(parse(&wide).is_empty());
    }

    #[test]
    fn an_ended_starts_grants_go_back_unless_a_live_one_or_ours_needs_the_place() {
        let ended_game = grant(1, SID, Kind::Write, r"C:\data\instances\a\game");
        let ended_list = grant(1, SID, Kind::List, r"C:\data\instances\a");
        let ended_shared = grant(1, SID, Kind::Read, r"C:\data\libraries");
        let ended_running = grant(1, SID, Kind::Write, r"C:\data\instances\c\game");
        let live_game = grant(2, SID, Kind::Write, r"C:\data\instances\c\game");
        let other_account = grant(1, OTHER_SID, Kind::Read, r"C:\data\libraries");
        let old = vec![
            ended_game.clone(),
            ended_list.clone(),
            ended_shared.clone(),
            ended_running,
            live_game.clone(),
            other_account.clone(),
            ended_game.clone(),
        ];
        let ours = vec![grant(3, SID, Kind::Read, r"c:\DATA\libraries")];
        let (kept, back, again) = plan(old, |h| h == hold(2), &[SID, OTHER_SID], ours.clone());
        assert_eq!(kept, [vec![live_game], ours].concat());
        // The shared folder stays (ours, in another letter case), the running game's
        // place stays (live), the same grant goes back once.
        assert_eq!(back, vec![ended_game, ended_list, other_account]);
        assert!(again.is_empty());
    }

    #[test]
    fn an_ended_write_goes_back_where_a_kept_grant_only_reads_or_lists() {
        let place = r"C:\data\versions\26.4";
        let ended_write = grant(1, SID, Kind::Write, place);
        let ended_read = grant(1, SID, Kind::Read, r"C:\data\assets");
        for kind in [Kind::Read, Kind::List] {
            let ours = vec![grant(3, SID, kind, place)];
            let (kept, back, again) =
                plan(vec![ended_write.clone()], |_| false, &[SID], ours.clone());
            assert_eq!(kept, ours);
            // Taking the write back takes every entry there: the kept one is given again.
            assert_eq!(back, vec![ended_write.clone()]);
            assert_eq!(again, ours);
        }
        // A kept write covers an ended read or list; a kept list does not cover a read.
        let ours = vec![grant(3, SID, Kind::Write, place)];
        let (_, back, again) = plan(vec![ended_write.clone()], |_| false, &[SID], ours);
        assert!(back.is_empty() && again.is_empty());
        let ours = vec![grant(3, SID, Kind::List, r"c:\DATA\assets")];
        let (_, back, again) = plan(vec![ended_read.clone()], |_| false, &[SID], ours.clone());
        assert_eq!(back, vec![ended_read]);
        assert_eq!(again, ours);
        // An ended list goes by itself: nothing to give again.
        let ended_list = grant(1, SID, Kind::List, place);
        let ours = vec![grant(3, SID, Kind::Read, place)];
        let (_, back, again) = plan(vec![ended_list.clone()], |_| false, &[SID], ours);
        assert_eq!(back, vec![ended_list]);
        assert!(again.is_empty());
    }

    #[test]
    fn nothing_ended_takes_nothing_back() {
        let old = vec![grant(1, SID, Kind::Write, r"C:\data\instances\a\game")];
        let (kept, back, again) = plan(old.clone(), |_| true, &[SID], Vec::new());
        assert_eq!(kept, old);
        assert!(back.is_empty() && again.is_empty());
    }

    #[test]
    fn a_grant_of_any_other_sid_is_dropped_untouched() {
        let player = "S-1-5-21-1-2-3-1000";
        let administrators = "S-1-5-32-544";
        let old = vec![
            grant(1, player, Kind::Write, r"C:\Users\p"),
            grant(1, administrators, Kind::Write, r"C:\Windows"),
            grant(2, player, Kind::List, r"C:\Users\p\AppData"),
            grant(1, SID, Kind::Write, r"C:\data\instances\a\game"),
        ];
        for live in [true, false] {
            let (kept, back, _) = plan(old.clone(), |_| live, &[SID, OTHER_SID], Vec::new());
            assert!(kept.iter().chain(&back).all(|g| g.sid == SID));
            assert_eq!(kept.len() + back.len(), 1);
        }
    }

    #[test]
    fn a_start_beside_another_installations_running_game_is_refused() {
        // Two installations in one folder the player chose: not the same one.
        let a = Grant::new(
            &hold(1),
            SID,
            Kind::Write,
            r"C:\Games\modpackA",
            r"C:\Games\modpackA",
        )
        .expect("a valid grant");
        let a_list = Grant::new(&hold(1), SID, Kind::List, r"C:\Games\modpackA", r"C:\Games")
            .expect("a valid grant");
        let old = vec![a, a_list];
        let running = |h: &str| h == hold(1);
        assert!(beside_another(&old, running, SID, r"C:\Games\modpackB"));
        // The same installation (in another letter case) runs beside itself.
        assert!(!beside_another(&old, running, SID, r"c:\games\MODPACKA"));
        // Once A ended, or as the other account, B is not refused.
        assert!(!beside_another(&old, |_| false, SID, r"C:\Games\modpackB"));
        assert!(!beside_another(
            &old,
            running,
            OTHER_SID,
            r"C:\Games\modpackB"
        ));
    }
}
