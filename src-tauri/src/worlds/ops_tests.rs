use super::*;

fn nick(name: &str) -> Nick {
    Nick::parse(name).unwrap()
}

fn set(names: &[&str]) -> BTreeSet<Nick> {
    names.iter().map(|n| nick(n)).collect()
}

fn commands(mode: CommandsMode, friends: &[&str]) -> Commands {
    Commands {
        mode,
        friends: friends.iter().map(|a| (*a).to_owned()).collect(),
    }
}

fn op(name: &str) -> Change {
    Change::Op(nick(name))
}

fn deop(name: &str) -> Change {
    Change::Deop(nick(name))
}

/// A run with the owner `Owner`, members `Ann` (account `a-1`) and `Bob`
/// (`b-2`) admitted, and `a-1` chosen.
fn keeper(mode: CommandsMode) -> Keeper {
    let mut keeper = Keeper::new(nick("Owner"), commands(mode, &["a-1"]));
    assert!(
        keeper
            .set_members(&[nick("Owner"), nick("Ann"), nick("Bob")])
            .is_empty()
    );
    assert!(keeper.admitted("a-1", &nick("Ann"), None).is_empty());
    assert!(keeper.admitted("b-2", &nick("Bob"), None).is_empty());
    keeper
}

#[test]
fn ops_json_holds_only_the_owner() {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    let id: WorldId = uuid::Uuid::new_v4().to_string().parse().unwrap();
    std::fs::create_dir_all(root.world_server_dir(id)).unwrap();
    let file = root.world_server_dir(id).join("ops.json");
    std::fs::write(&file, r#"[{"uuid":"x","name":"Intruder","level":4}]"#).unwrap();

    write_ops(&root, id, Some(&nick("Notch"))).unwrap();
    let written: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(
        written,
        serde_json::json!([{
            "uuid": "b50ad385-829d-3141-a216-7e7d7539ba7f",
            "name": "Notch",
            "level": 4,
            "bypassesPlayerLimit": false,
        }])
    );

    write_ops(&root, id, None).unwrap();
    let written: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(written, serde_json::json!([]));
}

#[test]
fn the_choice_is_bounded_and_strict() {
    assert!(Commands::default().is_off());
    assert!(Commands::default().validate().is_ok());
    let parsed: Commands = serde_json::from_str(r#"{"mode":"friends","friends":["a-1"]}"#).unwrap();
    assert!(parsed.friend("a-1"));
    assert!(parsed.owner());
    for junk in [
        r#"{"mode":"everyone"}"#,
        r#"{"mode":"owner","level":4}"#,
        r#"{"mode":"Friends"}"#,
        r#"{"friends":"a-1"}"#,
        r#"{"mode":null}"#,
    ] {
        assert!(serde_json::from_str::<Commands>(junk).is_err(), "{junk}");
    }
    for account in ["", "a b", "a\nop Evil", "a;b", "ä", &"a".repeat(65)] {
        let choice = commands(CommandsMode::Friends, &[account]);
        assert!(choice.validate().is_err(), "{account:?}");
    }
    let many: Vec<String> = (0..=MAX_FRIENDS).map(|i| format!("a-{i}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    assert!(commands(CommandsMode::Friends, &many).validate().is_err());
    assert!(
        commands(CommandsMode::Friends, &many[..MAX_FRIENDS])
            .validate()
            .is_ok()
    );
    // Kept while off, but nobody has them.
    let off = commands(CommandsMode::Owner, &["a-1"]);
    assert!(!off.friend("a-1"));
    assert!(!commands(CommandsMode::Off, &[]).owner());
}

#[test]
fn a_chosen_friend_is_an_operator_only_while_in_the_world() {
    let mut keeper = keeper(CommandsMode::Friends);
    assert!(
        keeper.sync(&set(&["Owner"])).is_empty(),
        "the owner is in the file"
    );
    assert_eq!(keeper.sync(&set(&["Owner", "Ann", "Bob"])), [op("Ann")]);
    assert!(keeper.sync(&set(&["Owner", "Ann", "Bob"])).is_empty());
    assert_eq!(keeper.sync(&set(&["Owner", "Bob"])), [deop("Ann")]);
    assert!(keeper.sync(&set(&["Bob"])).is_empty(), "the owner keeps it");
    assert_eq!(keeper.sync(&set(&["Ann"])), [op("Ann")]);
}

#[test]
fn only_the_owner_mode_and_off() {
    let mut keeper = keeper(CommandsMode::Owner);
    assert!(keeper.sync(&set(&["Owner", "Ann", "Bob"])).is_empty());
    let mut off = self::keeper(CommandsMode::Off);
    assert!(off.sync(&set(&["Owner", "Ann", "Bob"])).is_empty());
    // Turned on while open: the owner gets `op` when in.
    assert_eq!(
        off.set_commands(commands(CommandsMode::Friends, &["a-1"])),
        [op("Ann"), op("Owner")]
    );
    assert_eq!(
        off.set_commands(commands(CommandsMode::Owner, &["a-1"])),
        [deop("Ann")]
    );
    assert_eq!(off.set_commands(Commands::default()), [deop("Owner")]);
}

#[test]
fn a_change_of_choice_applies_at_once() {
    let mut keeper = keeper(CommandsMode::Friends);
    assert_eq!(keeper.sync(&set(&["Owner", "Ann", "Bob"])), [op("Ann")]);
    assert_eq!(
        keeper.set_commands(commands(CommandsMode::Friends, &["b-2"])),
        [deop("Ann"), op("Bob")]
    );
    assert_eq!(
        keeper.set_commands(commands(CommandsMode::Off, &["b-2"])),
        [deop("Bob"), deop("Owner")]
    );
}

#[test]
fn a_removed_member_or_revoked_admission_loses_it() {
    let mut keeper = keeper(CommandsMode::Friends);
    assert_eq!(keeper.sync(&set(&["Owner", "Ann"])), [op("Ann")]);
    assert_eq!(keeper.revoked(&nick("Ann")), [deop("Ann")]);
    assert!(
        keeper.sync(&set(&["Owner", "Ann"])).is_empty(),
        "no account now"
    );
    assert!(keeper.revoked(&nick("Owner")).is_empty());

    let mut keeper = self::keeper(CommandsMode::Friends);
    assert_eq!(keeper.sync(&set(&["Ann"])), [op("Ann")]);
    assert_eq!(
        keeper.set_members(&[nick("Owner"), nick("Bob")]),
        [deop("Ann")]
    );
    assert!(keeper.sync(&set(&["Ann"])).is_empty());
}

#[test]
fn a_nick_taken_over_by_another_account_gets_nothing() {
    let mut keeper = keeper(CommandsMode::Friends);
    assert_eq!(keeper.sync(&set(&["Ann"])), [op("Ann")]);
    // Ann's account is renamed; another account logs in as Ann.
    assert_eq!(keeper.admitted("c-3", &nick("Ann"), None), [deop("Ann")]);
    assert!(keeper.sync(&set(&["Ann"])).is_empty());
    // The chosen account comes back under its new nick.
    assert!(
        keeper
            .set_members(&[nick("Owner"), nick("Ann"), nick("Anna")])
            .is_empty()
    );
    assert!(
        keeper
            .admitted("a-1", &nick("Anna"), Some(&nick("Ann")))
            .is_empty()
    );
    assert_eq!(keeper.sync(&set(&["Ann", "Anna"])), [op("Anna")]);
}

#[test]
fn an_account_under_a_new_nick_loses_the_old_one_at_once() {
    let mut keeper = keeper(CommandsMode::Friends);
    assert_eq!(keeper.sync(&set(&["Ann"])), [op("Ann")]);
    // The tunnel admits a reconnection before the server tells the leave.
    assert_eq!(
        keeper.admitted("a-1", &nick("Anna"), Some(&nick("Ann"))),
        [deop("Ann")]
    );
    assert!(
        keeper.sync(&set(&["Ann"])).is_empty(),
        "Ann is nobody's now"
    );
}

#[test]
fn nobody_takes_the_owners_place() {
    let mut keeper = keeper(CommandsMode::Friends);
    assert!(keeper.admitted("c-3", &nick("Owner"), None).is_empty());
    assert!(
        keeper
            .admitted("a-1", &nick("Ann"), Some(&nick("Owner")))
            .is_empty()
    );
    assert!(keeper.sync(&set(&["Owner"])).is_empty());
    assert_eq!(keeper.owner(), &nick("Owner"));
}

#[test]
fn a_deop_before_the_server_saw_the_nick_is_sent_again() {
    let mut keeper = Keeper::new(nick("Owner"), commands(CommandsMode::Owner, &[]));
    // Turned off before the owner came in: the server may not know the nick.
    assert_eq!(keeper.set_commands(Commands::default()), [deop("Owner")]);
    assert_eq!(keeper.sync(&set(&["Owner"])), [deop("Owner")]);
    assert!(keeper.sync(&set(&["Owner"])).is_empty());

    // Seen before: once is enough.
    let mut keeper = Keeper::new(nick("Owner"), commands(CommandsMode::Owner, &[]));
    assert!(keeper.sync(&set(&["Owner"])).is_empty());
    assert!(keeper.sync(&set(&[])).is_empty());
    assert_eq!(keeper.set_commands(Commands::default()), [deop("Owner")]);
    assert!(keeper.sync(&set(&["Owner"])).is_empty());
}

#[test]
fn commands_are_single_words() {
    assert_eq!(op("Player_1").command(), "op Player_1");
    assert_eq!(deop("Player_1").command(), "deop Player_1");
}

#[test]
fn an_operator_made_in_the_game_loses_it() {
    let mut keeper = keeper(CommandsMode::Friends);
    assert_eq!(keeper.sync(&set(&["Owner", "Ann", "Bob"])), [op("Ann")]);
    // The owner clicked a text of Bob's that ran `op Bob` and `op Eve`.
    let listed = set(&["Owner", "Ann", "Bob", "Eve"]);
    assert_eq!(
        keeper.sync_listed(&set(&["Owner", "Ann", "Bob"]), &listed),
        [deop("Bob"), deop("Eve")]
    );
    // Eve was never in the world: asked again only once she is.
    assert!(
        keeper
            .sync_listed(
                &set(&["Owner", "Ann", "Bob"]),
                &set(&["Owner", "Ann", "Eve"])
            )
            .is_empty()
    );
    assert_eq!(keeper.sync(&set(&["Owner", "Ann", "Eve"])), [deop("Eve")]);

    // A friend deopped by this sync is not told twice.
    let mut keeper = self::keeper(CommandsMode::Friends);
    assert_eq!(keeper.sync(&set(&["Ann"])), [op("Ann")]);
    assert_eq!(
        keeper.sync_listed(&set(&[]), &set(&["Owner", "Ann"])),
        [deop("Ann")]
    );

    // With commands off even the owner goes.
    let mut off = self::keeper(CommandsMode::Off);
    assert_eq!(
        off.sync_listed(&set(&["Owner"]), &set(&["Owner"])),
        [deop("Owner")]
    );
}

#[test]
fn the_servers_list_is_read_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    let id: WorldId = uuid::Uuid::new_v4().to_string().parse().unwrap();
    assert!(listed(&root, id).is_empty(), "no folder");
    std::fs::create_dir_all(root.world_server_dir(id)).unwrap();
    let file = root.world_server_dir(id).join("ops.json");
    std::fs::write(
        &file,
        r#"[{"uuid":"u","name":"Eve","level":4},{"name":"op Evil"},{"name":7},{},"x",{"name":"Ann"}]"#,
    )
    .unwrap();
    assert_eq!(listed(&root, id), set(&["Ann", "Eve"]));
    for junk in ["{}", "not json", "[", ""] {
        std::fs::write(&file, junk).unwrap();
        assert!(listed(&root, id).is_empty(), "{junk:?}");
    }
    let big = format!("[{}]", vec![r#"{"name":"Eve"}"#; 20_000].join(","));
    std::fs::write(&file, big).unwrap();
    assert!(listed(&root, id).is_empty(), "too large");

    // A server in the sandbox may put a link or a pipe in the file's place.
    #[cfg(unix)]
    {
        std::fs::remove_file(&file).unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let other = elsewhere.path().join("ops.json");
        std::fs::write(&other, r#"[{"name":"Other"}]"#).unwrap();
        std::os::unix::fs::symlink(&other, &file).unwrap();
        assert!(listed(&root, id).is_empty(), "a link is not followed");
        std::fs::remove_file(&file).unwrap();
    }
    #[cfg(target_os = "linux")]
    {
        rustix::fs::mknodat(
            rustix::fs::CWD,
            &file,
            rustix::fs::FileType::Fifo,
            rustix::fs::Mode::from_raw_mode(0o600),
            0,
        )
        .unwrap();
        let started = std::time::Instant::now();
        assert!(listed(&root, id).is_empty(), "a pipe is not read");
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
    }
}
