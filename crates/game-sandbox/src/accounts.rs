//! The sandbox accounts' names, passwords and the starter's command line on Windows
//! (`windows`): plain rules, tested on every system.

/// The starter's argument: `<program> --game-sandbox-start <account> -- <game…>`.
pub const START_ARG: &str = "--game-sandbox-start";
/// The starter's second stage, as the account: `<program> --game-sandbox-low <player
/// SID> -- <game…>`.
pub const LOW_ARG: &str = "--game-sandbox-low";
/// The administrator's run: `<program> --game-sandbox-accounts make <file>` or
/// `remove <name>…`.
pub const ACCOUNTS_ARG: &str = "--game-sandbox-accounts";
/// The longest file of names and passwords the administrator's run reads.
pub const MAX_PASSWORDS_FILE: u64 = 512;
/// Carries the account's password to the starter; the game never gets it.
pub const SECRET_VARIABLE: &str = "LAUNCHER_GAME_SECRET";
/// The game's own command line, from the start to the low stage: Windows takes at most
/// 1024 characters on `CreateProcessWithLogonW`'s command line, and a game's class path
/// is longer.
pub const LINE_VARIABLE: &str = "LAUNCHER_GAME_LINE";
/// Set by the low stage for the game it starts: the launcher's agent then gives Java's
/// write check back to a Low game (`java/compat-agent`'s `LowWrites`), and only there.
pub const LOW_GAME_VARIABLE: &str = "LAUNCHER_LOW_GAME";
/// The hold file the starter keeps open while the game runs (`grants`): the next start
/// leaves this one's grants alone until then.
pub const HOLD_VARIABLE: &str = "LAUNCHER_GAME_HOLD";
/// The folder of the game's own that stands for the player's (see `environment_block`).
pub const HOME_VARIABLE: &str = "LAUNCHER_GAME_HOME";

/// The start of the account with the network; six hex digits of the player follow.
pub const GAME_PREFIX: &str = "LauncherGame";
/// The start of the account without it.
pub const NO_NETWORK_PREFIX: &str = "LauncherNoNet";
/// The start of the hosted worlds' servers' account (made the first time the player
/// hosts): a server and a game it plays on never share an account's grants. With the
/// six digits it is 20 letters, Windows' longest account name.
pub const SERVER_PREFIX: &str = "LauncherServer";
/// Letters and digits of a password: 40 of them, about 238 bits.
pub const PASSWORD_LEN: usize = 40;

/// One of the player's account names: the prefix and six lowercase hex digits.
pub fn valid_name(name: &str) -> bool {
    [GAME_PREFIX, NO_NETWORK_PREFIX, SERVER_PREFIX]
        .iter()
        .any(|prefix| {
            name.strip_prefix(prefix).is_some_and(|rest| {
                rest.len() == 6
                    && rest
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
        })
}

/// A password as the launcher makes them.
pub fn valid_password(password: &str) -> bool {
    password.len() == PASSWORD_LEN && password.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// The player's two account names, with and without the network: one pair per
/// player of the computer, so two players never share an account or its password.
pub fn names_for(player_sid: &str) -> (String, String) {
    let tag = tag(player_sid);
    (
        format!("{GAME_PREFIX}{tag}"),
        format!("{NO_NETWORK_PREFIX}{tag}"),
    )
}

/// The player's hosted worlds' servers' account.
pub fn server_name_for(player_sid: &str) -> String {
    format!("{SERVER_PREFIX}{}", tag(player_sid))
}

/// Six hex digits of the player's SID. FNV-1a: only to tell the players of one computer
/// apart.
fn tag(player_sid: &str) -> String {
    let mut hash: u32 = 0x811C_9DC5;
    for byte in player_sid.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    format!("{:06x}", hash & 0x00FF_FFFF)
}

/// The administrator's file: `<game account> <password>` and `<no-network account>
/// <password>`, one line each, the same player's pair.
pub fn parse_passwords(text: &str) -> Option<[(String, String); 2]> {
    let mut lines = text.lines();
    let (first, second) = (lines.next()?, lines.next()?);
    if lines.next().is_some() {
        return None;
    }
    let pair = |line: &str| {
        let (name, password) = line.split_once(' ')?;
        (valid_name(name) && valid_password(password))
            .then(|| (name.to_owned(), password.to_owned()))
    };
    let (game, offline) = (pair(first)?, pair(second)?);
    let same = game
        .0
        .strip_prefix(GAME_PREFIX)
        .zip(offline.0.strip_prefix(NO_NETWORK_PREFIX))
        .is_some_and(|(a, b)| a == b);
    same.then_some([game, offline])
}

/// The administrator's file for the servers' account: one line, `<server account>
/// <password>`.
pub fn parse_server_password(text: &str) -> Option<(String, String)> {
    let mut lines = text.lines();
    let line = lines.next()?;
    if lines.next().is_some() {
        return None;
    }
    let (name, password) = line.split_once(' ')?;
    (name.starts_with(SERVER_PREFIX) && valid_name(name) && valid_password(password))
        .then(|| (name.to_owned(), password.to_owned()))
}

/// The name of the administrator's file as the launcher makes it:
/// `launcher-<uuid>.tmp`. The administrator's run reads and deletes no other file, so
/// an approved start with a file of the player's choosing cannot delete anything else.
pub fn valid_passwords_file_name(name: &str) -> bool {
    name.strip_prefix("launcher-")
        .and_then(|rest| rest.strip_suffix(".tmp"))
        .is_some_and(|id| {
            id.len() == 36
                && id.bytes().enumerate().all(|(i, b)| match i {
                    8 | 13 | 18 | 23 => b == b'-',
                    _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
                })
        })
}

/// Whether the administrator's run may make or renew `accounts` for the player who
/// wrote the file (its owner, `owner_sid`): only that player's own pair, or their
/// servers' account. A file naming another player's accounts would reset their
/// passwords.
pub fn accounts_are_owners(accounts: &[(String, String)], owner_sid: &str) -> bool {
    let (game, offline) = names_for(owner_sid);
    let server = server_name_for(owner_sid);
    !accounts.is_empty()
        && accounts
            .iter()
            .all(|(name, _)| *name == game || *name == offline || *name == server)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_administrators_file_is_the_launchers_own_and_names_its_writers_accounts() {
        assert!(valid_passwords_file_name(
            "launcher-0f8fad5b-d9cb-469f-a165-70867728950e.tmp"
        ));
        for junk in [
            "",
            "launcher-.tmp",
            "keep.txt",
            "launcher-0f8fad5b-d9cb-469f-a165-70867728950e.tmp.txt",
            "launcher-0F8FAD5B-D9CB-469F-A165-70867728950E.tmp",
            "launcher-0f8fad5b-d9cb-469f-a165-70867728950.tmp",
            "launcher-0f8fad5bxd9cb-469f-a165-70867728950e.tmp",
            "launcher-0f8fad5b-d9cb-469f-a165-70867728950e.tmp:stream",
            "x-launcher-0f8fad5b-d9cb-469f-a165-70867728950e.tmp",
        ] {
            assert!(!valid_passwords_file_name(junk), "{junk:?}");
        }
        let me = "S-1-5-21-1-2-3-1001";
        let other = "S-1-5-21-1-2-3-1002";
        let password = "a".repeat(PASSWORD_LEN);
        let pair = |sid: &str| {
            let (g, o) = names_for(sid);
            vec![(g, password.clone()), (o, password.clone())]
        };
        assert!(accounts_are_owners(&pair(me), me));
        assert!(accounts_are_owners(
            &[(server_name_for(me), password.clone())],
            me
        ));
        assert!(!accounts_are_owners(&pair(other), me));
        assert!(!accounts_are_owners(
            &[(server_name_for(other), password.clone())],
            me
        ));
        assert!(!accounts_are_owners(&[], me));
    }

    #[test]
    fn only_our_two_names_pass() {
        assert!(valid_name("LauncherGame0a1b2c"));
        assert!(valid_name("LauncherNoNetffffff"));
        let (game, offline) = names_for("S-1-5-21-1-2-3-1001");
        assert!(valid_name(&game) && valid_name(&offline));
        assert_ne!(names_for("S-1-5-21-1-2-3-1002").0, game);
        for bad in [
            "LauncherGame",
            "LauncherGame0A1B2C",
            "LauncherGame0a1b2c3",
            "Administrator",
            "LauncherGame0a1b2\u{0}",
            "LauncherGame../..",
            "LauncherGame0a1b2\u{e9}",
        ] {
            assert!(!valid_name(bad), "{bad}");
        }
    }

    #[test]
    fn the_administrators_file_is_one_players_pair() {
        let pw = "a".repeat(PASSWORD_LEN);
        let good = format!("LauncherGame0a1b2c {pw}\nLauncherNoNet0a1b2c {pw}\n");
        assert!(parse_passwords(&good).is_some());
        for bad in [
            format!("LauncherGame0a1b2c {pw}\nLauncherNoNet0a1b2d {pw}\n"),
            format!("LauncherNoNet0a1b2c {pw}\nLauncherGame0a1b2c {pw}\n"),
            format!("LauncherGame0a1b2c {pw}\n"),
            format!("LauncherGame0a1b2c {pw}\nLauncherNoNet0a1b2c {pw}\nAdministrator {pw}\n"),
            format!("LauncherGame0a1b2c short\nLauncherNoNet0a1b2c {pw}\n"),
            format!("Administrator {pw}\nLauncherNoNet0a1b2c {pw}\n"),
            format!("LauncherGame0a1b2c {pw}!\nLauncherNoNet0a1b2c {pw}\n"),
            String::new(),
        ] {
            assert!(parse_passwords(&bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn the_servers_account_is_the_players_own_and_made_alone() {
        let player = "S-1-5-21-1-2-3-1001";
        let server = server_name_for(player);
        let (game, _) = names_for(player);
        assert_eq!(server.len(), 20, "Windows' longest account name");
        assert!(valid_name(&server));
        assert_eq!(server[SERVER_PREFIX.len()..], game[GAME_PREFIX.len()..]);
        let password = "a".repeat(PASSWORD_LEN);
        assert_eq!(
            parse_server_password(&format!("{server} {password}\n")),
            Some((server.clone(), password.clone()))
        );
        // Not the pair's file, not two lines, not another prefix.
        assert!(parse_server_password(&format!("{game} {password}")).is_none());
        assert!(
            parse_server_password(&format!("{server} {password}\n{server} {password}")).is_none()
        );
        assert!(parse_server_password(&format!("{server} short")).is_none());
        assert!(parse_passwords(&format!("{server} {password}\n{server} {password}")).is_none());
    }
}
