use super::*;

fn root() -> (tempfile::TempDir, DataRoot) {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    (dir, root)
}

fn var(name: &str, value: &str) -> EnvVar {
    EnvVar {
        name: name.to_owned(),
        value: value.to_owned(),
    }
}

fn with_env(vars: Vec<EnvVar>) -> Options {
    Options {
        env: vars,
        ..Options::default()
    }
}

#[test]
fn names_that_change_the_games_or_javas_code_are_refused_in_any_case() {
    for name in [
        "LD_PRELOAD",
        "SDL_DYNAMIC_API",
        "sdl3_dynamic_api",
        "VK_IMPLICIT_LAYER_PATH",
        "ALSA_PLUGIN_DIR",
        "GIO_EXTRA_MODULES",
        "GTK_MODULES",
        "OPENSSL_MODULES",
        "LIBVA_DRIVERS_PATH",
        "ld_preload",
        "LD_AUDIT",
        "LD_LIBRARY_PATH",
        "LD_DEBUG_OUTPUT",
        "DYLD_INSERT_LIBRARIES",
        "DYLD_FRAMEWORK_PATH",
        "JAVA_TOOL_OPTIONS",
        "_JAVA_OPTIONS",
        "JDK_JAVA_OPTIONS",
        "CLASSPATH",
        "JAVA_HOME",
        "PATH",
        "Path",
        "PATHEXT",
        "COMSPEC",
        "SystemRoot",
        "BASH_ENV",
        "ENV",
        "SHELLOPTS",
        "PS4",
        "IFS",
        "GAMEMODERUNEXEC",
        "GLIBC_TUNABLES",
        "INST_NAME",
        "INST_EXIT_CODE",
        "VK_LAYER_PATH",
        "VK_ADD_LAYER_PATH",
        "VK_INSTANCE_LAYERS",
        "VK_ICD_FILENAMES",
        "VK_DRIVER_FILES",
        "__EGL_VENDOR_LIBRARY_FILENAMES",
        "LIBGL_DRIVERS_PATH",
        "GBM_BACKENDS_PATH",
        "GCONV_PATH",
        "OPENJ9_JAVA_OPTIONS",
        "IBM_JAVA_OPTIONS",
        "PYTHONPATH",
        "PERL5OPT",
        "RUBYOPT",
        "NODE_OPTIONS",
    ] {
        assert!(blocked(name), "{name}");
        let error = validate(&with_env(vec![var(name, "x")])).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput, "{name}");
    }
    for name in [
        "__GL_THREADED_OPTIMIZATIONS",
        "MESA_GL_VERSION_OVERRIDE",
        "DXVK_HUD",
        "MANGOHUD",
        "LDX",
        "PATHS",
    ] {
        assert!(!blocked(name), "{name}");
        validate(&with_env(vec![var(name, "1")])).unwrap();
    }
}

#[test]
fn junk_names_values_and_too_many_variables_are_refused() {
    let long = "A".repeat(MAX_NAME_CHARS + 1);
    for name in [
        "",
        "1ABC",
        "A=B",
        "A B",
        "A-B",
        "Ä",
        "A\0",
        "BASH_FUNC_x%%",
        long.as_str(),
    ] {
        assert!(
            validate(&with_env(vec![var(name, "1")])).is_err(),
            "{name:?}"
        );
    }
    validate(&with_env(vec![var(&"A".repeat(MAX_NAME_CHARS), "1")])).unwrap();
    for value in ["a\nb", "a\0b", "\u{1b}[31m", "a\rb"] {
        assert!(
            validate(&with_env(vec![var("A", value)])).is_err(),
            "{value:?}"
        );
    }
    let long_value = "v".repeat(MAX_VALUE_CHARS + 1);
    assert!(validate(&with_env(vec![var("A", &long_value)])).is_err());
    validate(&with_env(vec![var(
        "A",
        &"\u{432}".repeat(MAX_VALUE_CHARS),
    )]))
    .unwrap();
    // Spaces, quotes and shell words in a value are only text.
    validate(&with_env(vec![var(
        "A",
        "$(rm -rf ~); `x` %PATH% ^& \"q\"",
    )]))
    .unwrap();
    let many = (0..=MAX_VARIABLES)
        .map(|i| var(&format!("V{i}"), "1"))
        .collect();
    assert!(validate(&with_env(many)).is_err());
    let twice = vec![var("Name", "1"), var("NAME", "2")];
    assert!(validate(&with_env(twice)).is_err());
}

#[test]
fn a_command_line_is_words_never_a_shell() {
    assert_eq!(
        words(r#"C:\Scripts\obs start.bat "a b" 'c d'"#).unwrap(),
        [r"C:\Scripts\obs", "start.bat", "a b", "c d"]
    );
    // Shell syntax stays literal words for the program.
    assert_eq!(
        words("prog a;b && c | d $(touch x) `y` %PATH% ^& > out").unwrap(),
        [
            "prog", "a;b", "&&", "c", "|", "d", "$(touch", "x)", "`y`", "%PATH%", "^&", ">", "out"
        ]
    );
    for bad in [
        "",
        "   ",
        "\"\" arg",
        "prog \"open",
        "prog\nsecond",
        "prog\0",
        "prog\r",
    ] {
        assert!(words(bad).is_err(), "{bad:?}");
    }
    assert!(words(&"p".repeat(MAX_COMMAND_CHARS + 1)).is_err());
    assert!(words(&"a ".repeat(MAX_COMMAND_WORDS + 1)).is_err());
}

#[cfg(unix)]
#[test]
fn a_tilde_at_a_words_start_is_the_home_folder() {
    let home = home_dir().expect("HOME");
    let words = words("~/bin/sync.sh ~ ~other a~/b").unwrap();
    assert_eq!(words[0], home.join("bin/sync.sh").to_string_lossy());
    assert_eq!(words[1], home.to_string_lossy());
    assert_eq!(words[2], "~other");
    assert_eq!(words[3], "a~/b");
}

#[test]
fn options_this_system_does_not_have_are_refused() {
    let wrapper = Options {
        wrapper: "mangohud".to_owned(),
        ..Options::default()
    };
    assert_eq!(validate(&wrapper).is_ok(), !cfg!(windows));
    let priority = Options {
        priority: Priority::High,
        ..Options::default()
    };
    assert_eq!(validate(&priority).is_ok(), cfg!(windows));
    let gamemode = Options {
        gamemode: true,
        ..Options::default()
    };
    assert_eq!(validate(&gamemode).is_ok(), cfg!(target_os = "linux"));
}

/// A program outside the data folder, as an existing file (it never runs here).
fn program(dir: &Path, name: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, "").unwrap();
    path.to_string_lossy().into_owned()
}

struct Setup {
    _dirs: (tempfile::TempDir, tempfile::TempDir),
    root: DataRoot,
    tools: PathBuf,
    sync: String,
}

fn setup() -> Setup {
    let (dir, root) = root();
    let tools = tempfile::tempdir().unwrap();
    let sync = program(tools.path(), "sync-worlds");
    Setup {
        tools: tools.path().to_path_buf(),
        _dirs: (dir, tools),
        root,
        sync,
    }
}

fn commands(sync: &str) -> Options {
    Options {
        pre_launch: format!("  \"{sync}\" pull "),
        post_exit: format!("\"{sync}\" push"),
        env: vec![var("", ""), var(" MESA_GL_VERSION_OVERRIDE", "4.6")],
        ..Options::default()
    }
}

/// The player's yes in the launcher's own dialog: everything it asked.
fn yes(root: &DataRoot, id: InstanceId) {
    let asked = questions(root, id, false).unwrap();
    confirm(root, id, &asked, false).unwrap();
}

fn yes_to(root: &DataRoot, id: InstanceId, kind: CommandKind) {
    let asked: Vec<_> = questions(root, id, false)
        .unwrap()
        .into_iter()
        .filter(|q| q.kind == kind)
        .collect();
    confirm(root, id, &asked, false).unwrap();
}

#[test]
fn a_new_or_changed_command_or_variable_waits_for_the_players_yes() {
    let Setup { root, sync, .. } = &setup();
    let id = InstanceId::generate();
    // Nothing set: nothing to confirm.
    assert_eq!(for_launch(root, id, false).unwrap(), Checked::default());
    let view = save(root, id, commands(sync), false).unwrap();
    assert_eq!(view.options.pre_launch, format!("\"{sync}\" pull"));
    assert_eq!(view.options.env, [var("MESA_GL_VERSION_OVERRIDE", "4.6")]);
    assert_eq!(
        view.unconfirmed,
        [
            CommandKind::PreLaunch,
            CommandKind::PostExit,
            CommandKind::Env
        ]
    );
    let error = for_launch(root, id, false).unwrap_err();
    assert_eq!(
        error.safe_details.as_ref().unwrap()["commands"],
        "preLaunch,postExit,env".into()
    );
    // The dialog shows the resolved program, its arguments and the variables.
    let asked = questions(root, id, false).unwrap();
    assert_eq!(asked[0].shown, format!("{sync} pull"));
    assert_eq!(asked[2].shown, "MESA_GL_VERSION_OVERRIDE=4.6");
    yes_to(root, id, CommandKind::PreLaunch);
    assert_eq!(view_of(root, id), [CommandKind::PostExit, CommandKind::Env]);
    yes(root, id);
    assert!(view_of(root, id).is_empty());
    let checked = for_launch(root, id, false).unwrap();
    assert_eq!(checked.pre_launch.unwrap(), [sync.as_str(), "pull"]);
    assert_eq!(checked.post_exit.unwrap(), [sync.as_str(), "push"]);
    assert_eq!(checked.wrapper, None);
    // A save without changes keeps the yes; a changed command or variable asks again.
    assert!(
        save(root, id, commands(sync), false)
            .unwrap()
            .unconfirmed
            .is_empty()
    );
    let mut changed = commands(sync);
    changed.pre_launch = format!("\"{sync}\" pull --all");
    changed.env.push(var("DXVK_HUD", "1"));
    let view = save(root, id, changed, false).unwrap();
    assert_eq!(view.unconfirmed, [CommandKind::PreLaunch, CommandKind::Env]);
    assert!(for_launch(root, id, false).is_err());
}

fn view_of(root: &DataRoot, id: InstanceId) -> Vec<CommandKind> {
    view(root, id, false).unconfirmed
}

#[test]
fn a_save_from_the_form_never_confirms_anything() {
    let Setup { root, sync, .. } = &setup();
    let id = InstanceId::generate();
    // What the form's IPC call carries: a `confirm` field next to the options or
    // inside them is refused with the payload, never read as a yes.
    let options = serde_json::json!({ "preLaunch": format!("\"{sync}\" pull") });
    for forged in [
        serde_json::json!({ "instanceId": id, "options": options, "confirm": ["preLaunch"] }),
        serde_json::json!({
            "instanceId": id,
            "options": { "preLaunch": options["preLaunch"], "confirm": ["preLaunch"] },
        }),
    ] {
        assert!(
            serde_json::from_value::<crate::commands::SetAdvancedLaunchPayload>(forged).is_err()
        );
    }
    let payload: crate::commands::SetAdvancedLaunchPayload =
        serde_json::from_value(serde_json::json!({ "instanceId": id, "options": options }))
            .unwrap();
    save(root, payload.instance_id, payload.options, false).unwrap();
    assert!(read_file(root).instances[&id].confirmed.is_empty());
    assert!(for_launch(root, id, false).is_err());
    // A yes given in the dialog to other options does not cover new ones.
    yes(root, id);
    save(root, id, with_env(vec![var("A", "1")]), false).unwrap();
    assert_eq!(view_of(root, id), [CommandKind::Env]);
    // A question made up by the form matches nothing.
    confirm(
        root,
        id,
        &[Question {
            kind: CommandKind::Env,
            shown: String::new(),
            digest: "0".repeat(64),
        }],
        false,
    )
    .unwrap();
    assert!(read_file(root).instances[&id].confirmed.is_empty());
}

#[test]
fn a_program_is_a_full_path_outside_the_data_folder() {
    let Setup {
        root, sync, tools, ..
    } = &setup();
    let id = InstanceId::generate();
    let only = |pre: String| Options {
        pre_launch: pre,
        ..Options::default()
    };
    let refused = |pre: &str| {
        save(root, id, only(pre.to_owned()), false)
            .unwrap_err()
            .message
    };
    assert!(refused("bin/sync.sh").contains("full path"));
    assert!(refused("./sync.sh").contains("full path"));
    assert!(refused(r"..\sync.bat").contains("full path"));
    assert!(
        refused(&format!("{}", tools.join("missing").display()))
            .contains("Couldn’t find the program")
    );
    assert!(refused("no-such-program-d126").contains("Couldn’t find the program"));
    // A program a pack or an import could have put there.
    std::fs::create_dir_all(root.path().join("instances")).unwrap();
    let inside = program(&root.path().join("instances"), "tool");
    assert!(refused(&format!("\"{inside}\"")).contains("data folder"));
    #[cfg(unix)]
    {
        // A link outside that points inside is refused too.
        let link = tools.join("link");
        std::os::unix::fs::symlink(&inside, &link).unwrap();
        assert!(refused(&format!("{}", link.display())).contains("data folder"));
    }
    save(root, id, only(format!("\"{sync}\"")), false).unwrap();
    // A program removed after the save waits for a yes again, and the launch stops.
    yes(root, id);
    for_launch(root, id, false).unwrap();
    std::fs::remove_file(sync).unwrap();
    assert_eq!(view_of(root, id), [CommandKind::PreLaunch]);
    assert!(for_launch(root, id, false).is_err());
}

#[cfg(unix)]
#[test]
fn a_bare_name_is_found_on_path() {
    let (_dir, root) = root();
    let words = resolved(&root, InstanceId::generate(), "sh -c true").unwrap();
    assert!(Path::new(&words[0]).is_absolute(), "{words:?}");
    assert!(words[0].ends_with("/sh"));
    assert_eq!(&words[1..], ["-c", "true"]);
}

#[cfg(unix)]
#[test]
fn a_file_of_the_game_folder_is_not_given_by_a_relative_path_either() {
    let (_dir, root) = root();
    let id = InstanceId::generate();
    let game = root.game_dir(id);
    std::fs::create_dir_all(game.join("mods")).unwrap();
    std::fs::write(game.join("run.sh"), b"").unwrap();
    std::fs::write(game.join("mods/a b.sh"), b"").unwrap();
    for refused in [
        "sh \"mods/a b.sh\"",
        "sh run.sh",
        "sh ./later.sh",
        "sh scripts/later.sh",
        "sh --init-file=scripts/a.sh",
        "sh ../../x",
    ] {
        assert!(resolved(&root, id, refused).is_err(), "{refused}");
    }
    for fine in [
        "sh -c true",
        "sh -c \"sleep 1; touch /tmp/a\"",
        "sh later.sh",
        "sh --title=Fenek . https://fenek.to/a",
        "sh /etc/hosts",
    ] {
        assert!(resolved(&root, id, fine).is_ok(), "{fine}");
    }
    // Put there after the launch was checked: the command does not start.
    let words = resolved(&root, id, "sh later.sh").unwrap();
    std::fs::write(game.join("later.sh"), b"").unwrap();
    let facts = Facts {
        name: String::new(),
        id,
        dir: root.instance_dir(id),
        game_dir: game,
        java: PathBuf::from("/java"),
        version: "1.21.1".to_owned(),
    };
    let ended = run(&words, &facts, &[], Some(Duration::from_secs(5)), |_| {});
    assert!(matches!(ended, Ended::NotStarted(_)), "{ended:?}");
}

#[test]
fn a_yes_belongs_to_one_installation_and_one_field() {
    let Setup { root, sync, .. } = &setup();
    let (first, second) = (InstanceId::generate(), InstanceId::generate());
    save(root, first, commands(sync), false).unwrap();
    yes(root, first);
    // The same entry copied under another installation, or the post-exit text
    // moved to the pre-launch field, is not confirmed.
    let mut data = read_file(root);
    let entry = data.instances[&first].clone();
    data.instances.insert(second, entry.clone());
    write_file(root, &data).unwrap();
    for_launch(root, first, false).unwrap();
    assert!(for_launch(root, second, false).is_err());
    let mut swapped = entry;
    swapped.options.pre_launch = format!("\"{sync}\" push");
    data.instances.insert(first, swapped);
    write_file(root, &data).unwrap();
    assert_eq!(view_of(root, first), [CommandKind::PreLaunch]);
}

#[test]
fn the_dialog_text_names_the_installation_and_what_runs() {
    let words = text::for_language("en");
    let asked = [
        Question {
            kind: CommandKind::PreLaunch,
            shown: "/opt/sync pull".to_owned(),
            digest: String::new(),
        },
        Question {
            kind: CommandKind::Env,
            shown: "A=1\nB=2".to_owned(),
            digest: String::new(),
        },
    ];
    let text = question_text(&words, "Survival\n\u{1b}[31mfake\u{202e}", &asked);
    assert!(text.contains("\u{201c}Survival"));
    assert!(text.contains("/opt/sync pull"));
    assert!(text.contains("A=1\nB=2"));
    assert!(!text.contains('\u{1b}'));
    assert!(!text.contains("Survival\n"));
    for language in ["ru", "ar", "xx"] {
        assert!(!text::for_language(language).run.is_empty());
    }
}

#[test]
fn a_file_changed_by_hand_brings_nothing_the_form_refuses() {
    let (_dir, root) = root();
    let id = InstanceId::generate();
    let text = |env: &str| {
        format!(
            r#"{{"schemaVersion":1,"instances":{{"{id}":{{"options":{{"env":[{env}]}},"confirmed":[]}}}}}}"#
        )
    };
    std::fs::write(
        root.path().join(FILE),
        text(r#"{"name":"LD_PRELOAD","value":"/tmp/x.so"}"#),
    )
    .unwrap();
    assert!(load(&root, id).is_err());
    assert!(for_launch(&root, id, false).is_err());
    std::fs::write(root.path().join(FILE), text(r#"{"name":"A","value":"1"}"#)).unwrap();
    assert_eq!(load(&root, id).unwrap().env, [var("A", "1")]);
    // Unknown fields, another schema, junk and a huge file: nothing at all.
    for junk in [
        text(r#"{"name":"A","value":"1","shell":true}"#),
        text(r#"{"name":"A","value":"1"}"#).replace("\"schemaVersion\":1", "\"schemaVersion\":2"),
        "{not json".to_owned(),
        String::new(),
    ] {
        std::fs::write(root.path().join(FILE), junk).unwrap();
        assert_eq!(load(&root, id).unwrap(), Options::default());
    }
    let huge = vec![b' '; usize::try_from(MAX_FILE_BYTES).unwrap() + 1];
    std::fs::write(root.path().join(FILE), huge).unwrap();
    assert_eq!(load(&root, id).unwrap(), Options::default());
    // A forged confirmation is only a string that matches nothing.
    std::fs::write(
        root.path().join(FILE),
        format!(
            r#"{{"schemaVersion":1,"instances":{{"{id}":{{"options":{{"env":[{{"name":"A","value":"1"}}]}},"confirmed":["{}"]}}}}}}"#,
            "0".repeat(64)
        ),
    )
    .unwrap();
    assert!(for_launch(&root, id, false).is_err());
}

#[test]
fn empty_options_leave_no_entry_and_a_deleted_installation_none() {
    let Setup { root, sync, .. } = &setup();
    let (id, other) = (InstanceId::generate(), InstanceId::generate());
    save(root, id, commands(sync), false).unwrap();
    save(root, other, with_env(vec![var("A", "1")]), false).unwrap();
    save(root, id, Options::default(), false).unwrap();
    assert!(!read_file(root).instances.contains_key(&id));
    forget(root, other);
    assert!(read_file(root).instances.is_empty());
    // Saving refuses what validation refuses and keeps the file as it was.
    save(root, id, with_env(vec![var("A", "1")]), false).unwrap();
    assert!(save(root, id, with_env(vec![var("PATH", "/tmp")]), false).is_err());
    assert_eq!(load(root, id).unwrap().env, [var("A", "1")]);
}

#[test]
fn the_options_never_live_in_the_installations_folder() {
    let Setup { root, sync, .. } = &setup();
    let id = InstanceId::generate();
    save(root, id, commands(sync), false).unwrap();
    assert!(root.path().join(FILE).is_file());
    assert!(!root.instance_dir(id).exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(root.path().join(FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "{mode:o}");
    }
}

#[test]
fn a_report_has_names_and_yes_or_no_only() {
    let options = Options {
        env: vec![var("MESA_GL_VERSION_OVERRIDE", "4.6secret")],
        pre_launch: "/home/player/secret.sh".to_owned(),
        wrapper: "mangohud --dlsym".to_owned(),
        ..Options::default()
    };
    let facts = report_facts(&options);
    let text = facts.to_string();
    assert!(text.contains("MESA_GL_VERSION_OVERRIDE"));
    for hidden in ["4.6secret", "secret.sh", "player", "mangohud", "dlsym"] {
        assert!(!text.contains(hidden), "{hidden} in {text}");
    }
    assert_eq!(facts["preLaunch"], true);
    assert_eq!(facts["postExit"], false);
    assert_eq!(facts["wrapper"], true);
    assert_eq!(report_facts(&Options::default()), Value::Null);
}

#[test]
fn the_discrete_card_is_found_from_sysfs() {
    let dir = tempfile::tempdir().unwrap();
    let card = |name: &str, vendor: &str, boot: &str| {
        let device = dir.path().join(name).join("device");
        std::fs::create_dir_all(&device).unwrap();
        std::fs::write(device.join("vendor"), format!("{vendor}\n")).unwrap();
        std::fs::write(device.join("boot_vga"), boot).unwrap();
    };
    card("card0", "0x8086", "1");
    std::fs::create_dir_all(dir.path().join("card0-HDMI-A-1")).unwrap();
    assert_eq!(gpu::cards_in(dir.path()).len(), 1);
    assert!(gpu::discrete_vars(&gpu::cards_in(dir.path())).is_empty());
    card("card1", "0x1002", "0");
    assert_eq!(
        gpu::discrete_vars(&gpu::cards_in(dir.path())),
        [("DRI_PRIME", "1")]
    );
    card("card1", "0x10DE", "0");
    let vars = gpu::discrete_vars(&gpu::cards_in(dir.path()));
    assert!(vars.contains(&("__NV_PRIME_RENDER_OFFLOAD", "1")));
    assert!(vars.contains(&("__GLX_VENDOR_LIBRARY_NAME", "nvidia")));
    assert!(gpu::cards_in(&dir.path().join("missing")).is_empty());
}

#[test]
fn chips_without_a_pci_vendor_are_named_by_their_driver() {
    let dir = tempfile::tempdir().unwrap();
    let card = |name: &str, uevent: &str, vendor: Option<&str>| {
        let device = dir.path().join(name).join("device");
        std::fs::create_dir_all(&device).unwrap();
        std::fs::write(device.join("uevent"), uevent).unwrap();
        if let Some(vendor) = vendor {
            std::fs::write(device.join("vendor"), vendor).unwrap();
        }
    };
    card("card0", "OF_NAME=gpu\nDRIVER=v3d\n", None);
    card("card1", "DRIVER=vc4-drm\n", None);
    card("card2", "DRIVER=i915\n", Some("0x8086"));
    card("card3", "DRIVER=../../etc\n", None);
    card("card0-HDMI-A-1", "DRIVER=vc4\n", None);
    assert_eq!(gpu::soc_drivers_in(dir.path()), ["v3d", "vc4-drm"]);
    assert!(gpu::soc_drivers_in(&dir.path().join("missing")).is_empty());
}

#[test]
fn a_wrapper_is_not_given_a_file_that_came_to_the_game_folder() {
    let console = crate::console::Console::default();
    let game = tempfile::tempdir().unwrap();
    let checked = Checked {
        wrapper: Some(vec!["/bin/sh".to_owned(), "later.sh".to_owned()]),
        ..Checked::default()
    };
    let java = || {
        let mut command = Command::new("/opt/java/bin/java");
        command.current_dir(game.path());
        command
    };
    assert!(apply(java(), &checked, false, &console).is_ok());
    std::fs::write(game.path().join("later.sh"), b"").unwrap();
    assert!(apply(java(), &checked, false, &console).is_err());
}

#[test]
fn the_launchers_own_variables_win_and_the_wrapper_goes_first() {
    let console = crate::console::Console::default();
    let mut command = Command::new("/opt/java/bin/java");
    command
        .args(["-Xmx2G", "launcher.entry.Main"])
        .current_dir("/game")
        .env("SDL_VIDEO_DRIVER", "x11")
        .env_remove("JAVA_TOOL_OPTIONS");
    let checked = Checked {
        options: Options {
            env: vec![var("sdl_video_driver", "wayland"), var("A", "1")],
            ..Options::default()
        },
        wrapper: (!cfg!(windows)).then(|| vec!["mangohud".to_owned(), "--dlsym".to_owned()]),
        ..Checked::default()
    };
    let (command, grouped) = apply(command, &checked, false, &console).unwrap();
    let envs: Vec<_> = command
        .get_envs()
        .map(|(k, v)| {
            (
                k.to_string_lossy().into_owned(),
                v.map(|v| v.to_string_lossy().into_owned()),
            )
        })
        .collect();
    assert!(envs.contains(&("SDL_VIDEO_DRIVER".to_owned(), Some("x11".to_owned()))));
    assert!(envs.contains(&("A".to_owned(), Some("1".to_owned()))));
    assert!(envs.contains(&("JAVA_TOOL_OPTIONS".to_owned(), None)));
    assert!(!envs.iter().any(|(k, _)| k == "sdl_video_driver"));
    assert_eq!(command.get_current_dir(), Some(Path::new("/game")));
    if cfg!(windows) {
        assert!(!grouped);
        assert_eq!(command.get_program(), "/opt/java/bin/java");
    } else {
        assert!(grouped);
        assert_eq!(command.get_program(), "mangohud");
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(
            args,
            [
                "--dlsym",
                "/opt/java/bin/java",
                "-Xmx2G",
                "launcher.entry.Main"
            ]
        );
    }
}

#[cfg(unix)]
fn facts(dir: &Path) -> Facts {
    std::fs::create_dir_all(dir.join("game")).unwrap();
    Facts {
        name: "My \u{ab}world\u{bb}; $(touch pwned) `id` \"q\"".to_owned(),
        id: InstanceId::generate(),
        dir: dir.to_path_buf(),
        game_dir: dir.join("game"),
        java: dir.join("java"),
        version: "1.21.10".to_owned(),
    }
}

#[cfg(unix)]
fn collect() -> (
    std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    impl FnMut(&str) + Send + 'static,
) {
    let lines = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = std::sync::Arc::clone(&lines);
    (lines, move |line: &str| {
        sink.lock().unwrap().push(line.to_owned());
    })
}

#[cfg(unix)]
#[test]
fn a_command_gets_the_installation_as_variables_and_runs_in_its_game_folder() {
    let dir = tempfile::tempdir().unwrap();
    let facts = facts(dir.path());
    let script = dir.path().join("show.sh");
    // Written by `cp`, so no handle that writes it can reach a fork (ETXTBSY).
    crate::test_script::write_unrun(
        &script,
        "#!/bin/sh\nprintf '%s|%s|%s|%s\\n' \"$INST_NAME\" \"$INST_MC_VERSION\" \"$(pwd)\" \"$INST_EXIT_CODE\"\nprintf '%s\\n' \"$@\"\nexit 3\n",
    );
    let (lines, sink) = collect();
    let words = words(&format!("{} 'a;b' $(touch x)", script.display())).unwrap();
    let ended = run(
        &words,
        &facts,
        &[("INST_EXIT_CODE", "7".to_owned())],
        None,
        sink,
    );
    assert_eq!(ended, Ended::Code(Some(3)));
    let lines = lines.lock().unwrap().clone();
    let game = std::fs::canonicalize(&facts.game_dir).unwrap();
    // The name comes from the installation (a pack may have chosen it): plain
    // letters, digits and spaces only reach the command.
    assert_eq!(
        lines[0],
        format!(
            "My _world__ __touch pwned_ _id_ _q_|1.21.10|{}|7",
            game.display()
        )
    );
    assert_eq!(&lines[1..], ["a;b", "$(touch", "x)"]);
    // Nothing in the name or the arguments ran.
    assert!(!facts.game_dir.join("pwned").exists());
    assert!(!facts.game_dir.join("x").exists());
}

#[cfg(unix)]
#[test]
fn a_command_that_takes_too_long_is_ended_with_its_children() {
    let dir = tempfile::tempdir().unwrap();
    let facts = facts(dir.path());
    let marker = dir.path().join("late");
    let words = vec![
        "/bin/sh".to_owned(),
        "-c".to_owned(),
        format!("(sleep 3; touch '{}') & sleep 30", marker.display()),
    ];
    let started = std::time::Instant::now();
    let (_lines, sink) = collect();
    let ended = run(&words, &facts, &[], Some(Duration::from_millis(500)), sink);
    assert_eq!(ended, Ended::TimedOut);
    assert!(started.elapsed() < Duration::from_secs(10));
    std::thread::sleep(Duration::from_secs(4));
    assert!(!marker.exists(), "a child of the command outlived it");
    let console = crate::console::Console::default();
    let error = pre_launch_result(&console, ended).unwrap_err();
    assert_eq!(error.code, ErrorCode::GameSpawnFailed);
}

#[cfg(unix)]
#[test]
fn a_missing_program_or_a_failure_stops_the_launch() {
    let dir = tempfile::tempdir().unwrap();
    let facts = facts(dir.path());
    let console = crate::console::Console::default();
    let (_lines, sink) = collect();
    let missing = run(&["/no/such/program".to_owned()], &facts, &[], None, sink);
    assert!(matches!(missing, Ended::NotStarted(_)));
    assert!(pre_launch_result(&console, missing).is_err());
    let (_lines, sink) = collect();
    // Through /bin/sh: macOS has no /bin/true or /bin/false.
    let exit = |code: &str| {
        vec![
            "/bin/sh".to_owned(),
            "-c".to_owned(),
            format!("exit {code}"),
        ]
    };
    let failed = run(&exit("1"), &facts, &[], None, sink);
    assert!(pre_launch_result(&console, failed).is_err());
    let (_lines, sink) = collect();
    let fine = run(&exit("0"), &facts, &[], None, sink);
    pre_launch_result(&console, fine).unwrap();
}

#[cfg(unix)]
#[test]
fn a_commands_output_is_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let facts = facts(dir.path());
    let (lines, sink) = collect();
    let words = vec![
        "/bin/sh".to_owned(),
        "-c".to_owned(),
        "i=0; while [ $i -lt 1000 ]; do echo line; i=$((i+1)); done".to_owned(),
    ];
    assert_eq!(run(&words, &facts, &[], None, sink), Ended::Code(Some(0)));
    assert_eq!(lines.lock().unwrap().len(), MAX_OUTPUT_LINES + 1);
}

#[cfg(unix)]
#[test]
fn the_java_below_a_wrapper_is_found() {
    let sleep = ["/bin/sleep", "/usr/bin/sleep"]
        .into_iter()
        .map(Path::new)
        .find(|p| p.is_file())
        .unwrap();
    // A wrapper that stays: sh with `sleep` (standing in for Java) below it.
    let mut wrapper = Command::new("/bin/sh")
        .args(["-c", &format!("{} 5; true", sleep.display())])
        .spawn()
        .unwrap();
    let found = java_below(wrapper.id(), sleep, Duration::from_secs(5));
    assert!(found.is_some_and(|pid| pid != wrapper.id()));
    let _ = wrapper.kill();
    let _ = wrapper.wait();
    // A wrapper that replaced itself.
    let mut exec = Command::new("/bin/sh")
        .args(["-c", &format!("exec {} 5", sleep.display())])
        .spawn()
        .unwrap();
    assert_eq!(
        java_below(exec.id(), sleep, Duration::from_secs(5)),
        Some(exec.id())
    );
    let _ = exec.kill();
    let _ = exec.wait();
}

#[cfg(unix)]
#[test]
fn a_grouped_child_is_stopped_with_everything_it_started() {
    use crate::lifecycle::child;
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("late");
    let mut command = Command::new("/bin/sh");
    command
        .arg("-c")
        .arg(format!("(sleep 2; touch '{}') & wait", marker.display()));
    // The spawn makes the group itself; on Linux as a session of its own.
    #[cfg(not(target_os = "linux"))]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let (tx, rx) = std::sync::mpsc::channel();
    let supervised = child::spawn_grouped(
        command,
        Box::new(|_| {}),
        || {},
        move |o| {
            let _ = tx.send(o);
        },
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(supervised.kill());
    rx.recv_timeout(Duration::from_secs(10)).unwrap();
    std::thread::sleep(Duration::from_secs(3));
    assert!(!marker.exists(), "the wrapper's child outlived a stop");
}

/// Characters that hide or fake text in the confirmation (bidi controls, line
/// separators, invisible ones, other spaces), each refused in values, commands and
/// arguments.
const HIDDEN: &[char] = &[
    '\u{202a}',
    '\u{202b}',
    '\u{202c}',
    '\u{202d}',
    '\u{202e}',
    '\u{2066}',
    '\u{2067}',
    '\u{2068}',
    '\u{2069}',
    '\u{2028}',
    '\u{2029}',
    '\u{200b}',
    '\u{200c}',
    '\u{200d}',
    '\u{200e}',
    '\u{200f}',
    '\u{2060}',
    '\u{2061}',
    '\u{2062}',
    '\u{2063}',
    '\u{2064}',
    '\u{feff}',
    '\u{ad}',
    '\u{61c}',
    '\u{180e}',
    '\u{a0}',
    '\u{2003}',
    '\u{3000}',
    '\u{85}',
    '\t',
    '\u{e0041}',
];

#[test]
fn characters_that_hide_or_fake_text_are_refused() {
    let Setup { root, sync, .. } = &setup();
    let id = InstanceId::generate();
    for &c in HIDDEN {
        assert!(hidden(c), "{:?}", c);
        assert!(
            validate(&with_env(vec![var("A", &format!("a{c}b"))])).is_err(),
            "value {c:?}"
        );
        assert!(words(&format!("prog{c} arg")).is_err(), "program {c:?}");
        assert!(words(&format!("prog arg{c}x")).is_err(), "argument {c:?}");
        let quoted = Options {
            pre_launch: format!("\"{sync}\" \"evil{c}{}\"", "\u{2028}".repeat(40)),
            ..Options::default()
        };
        assert!(save(root, id, quoted, false).is_err(), "saved with {c:?}");
    }
    for c in ['a', ' ', '\u{432}', '\u{627}', '\u{4e2d}', '-', '\u{e9}'] {
        assert!(!hidden(c), "{c:?}");
    }
    assert!(read_file(root).instances.is_empty());
}

#[test]
fn the_dialog_shows_the_installation_name_as_plain_text() {
    let words = text::for_language("en");
    let name: String = format!(
        "Surv\u{202e}lavi\u{2066}x\u{2069}\u{2028}fake line{}\u{200b}end",
        "\u{2029}".repeat(40)
    );
    let text = question_text(&words, &name, &[]);
    assert!(!text.chars().any(|c| hidden(c) && c != '\n'), "{text:?}");
    assert!(
        text.contains("\u{201c}Survlavixfake lineend\u{201d}"),
        "{text:?}"
    );
    assert!(text.ends_with(words.warning));
    for language in ["ru", "ar"] {
        assert!(!text::for_language(language).warning.is_empty());
    }
}

#[test]
fn a_file_inside_the_data_folder_is_not_given_to_a_command() {
    let Setup {
        root, sync, tools, ..
    } = &setup();
    let id = InstanceId::generate();
    let folder = root.path().join("instances");
    std::fs::create_dir_all(&folder).unwrap();
    let script = program(&folder, "run.sh");
    let pre = |text: String| Options {
        pre_launch: text,
        ..Options::default()
    };
    let error = save(root, id, pre(format!("\"{sync}\" \"{script}\"")), false).unwrap_err();
    assert!(error.message.contains("data folder"), "{}", error.message);
    // One that does not exist yet is refused by its path.
    let later = folder.join("later.sh").to_string_lossy().into_owned();
    assert!(save(root, id, pre(format!("\"{sync}\" \"{later}\"")), false).is_err());
    #[cfg(unix)]
    {
        let link = tools.join("run-link");
        std::os::unix::fs::symlink(&script, &link).unwrap();
        assert!(
            save(
                root,
                id,
                pre(format!("\"{sync}\" {}", link.display())),
                false
            )
            .is_err()
        );
    }
    // Nor as an option's value.
    for option in ["--config=", "-c=", "-f", "NAME="] {
        let given = pre(format!("\"{sync}\" \"{option}{script}\""));
        assert!(save(root, id, given, false).is_err(), "{option}");
    }
    // Files elsewhere and words that are not paths are fine.
    let elsewhere = program(tools, "fine.sh");
    for option in ["", "--config=", "-f"] {
        let given = pre(format!("\"{sync}\" \"{option}{elsewhere}\" --all"));
        save(root, id, given, false).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn a_close_goes_to_the_java_only_while_it_is_still_below_the_wrapper() {
    let sleep = ["/bin/sleep", "/usr/bin/sleep"]
        .into_iter()
        .map(Path::new)
        .find(|p| p.is_file())
        .unwrap();
    let mut wrapper = Command::new("/bin/sh")
        .args(["-c", &format!("{} 5; true", sleep.display())])
        .spawn()
        .unwrap();
    let java = java_below(wrapper.id(), sleep, Duration::from_secs(5)).unwrap();
    assert_ne!(java, wrapper.id());
    assert!(still_below(java, wrapper.id(), sleep));
    // Another program at that PID, or another parent: no.
    assert!(!still_below(java, wrapper.id(), Path::new("/bin/sh")));
    let mut other = Command::new(sleep).arg("5").spawn().unwrap();
    assert!(!still_below(java, other.id(), sleep));
    let _ = other.kill();
    let _ = other.wait();
    // The wrapper gone, its Java is no longer below it.
    let _ = wrapper.kill();
    let _ = wrapper.wait();
    std::thread::sleep(Duration::from_millis(300));
    assert!(!still_below(java, wrapper.id(), sleep));
    let _ = Command::new("kill").arg(java.to_string()).status();
}

#[test]
fn under_the_parental_control_only_the_parents_yes_lets_a_command_run() {
    let Setup { root, sync, .. } = &setup();
    let id = InstanceId::generate();
    // Set and confirmed by the player before the parent set a PIN.
    save(root, id, commands(sync), false).unwrap();
    yes(root, id);
    for_launch(root, id, false).unwrap();
    // With a PIN, that yes no longer counts: the game does not start with them.
    assert!(for_launch(root, id, true).is_err());
    assert_eq!(view(root, id, true).unconfirmed.len(), 3);
    assert_eq!(questions(root, id, true).unwrap().len(), 3);
    // The parent's yes, given with the PIN open, counts in both.
    let asked = questions(root, id, true).unwrap();
    confirm(root, id, &asked, true).unwrap();
    for_launch(root, id, true).unwrap();
    for_launch(root, id, false).unwrap();
    // A save without changes keeps it; a changed command asks the parent again.
    save(root, id, commands(sync), true).unwrap();
    for_launch(root, id, true).unwrap();
    let mut changed = commands(sync);
    changed.pre_launch = format!("\"{sync}\" pull --all");
    let view = save(root, id, changed, true).unwrap();
    assert_eq!(view.unconfirmed, [CommandKind::PreLaunch]);
    assert!(for_launch(root, id, true).is_err());
}

#[test]
fn creation_flags_always_include_no_window_for_every_priority_and_smooth() {
    const NO_WINDOW: u32 = crate::lifecycle::child::WINDOWS_NO_WINDOW;
    const NORMAL: u32 = 0x0000_0020;
    const ABOVE_NORMAL: u32 = 0x0000_8000;
    const HIGH: u32 = 0x0000_0080;

    let cases = [
        (Priority::Normal, false, NO_WINDOW | NORMAL),
        (Priority::Normal, true, NO_WINDOW | ABOVE_NORMAL),
        (Priority::AboveNormal, false, NO_WINDOW | ABOVE_NORMAL),
        (Priority::AboveNormal, true, NO_WINDOW | ABOVE_NORMAL),
        (Priority::High, false, NO_WINDOW | HIGH),
        (Priority::High, true, NO_WINDOW | HIGH),
    ];
    for (priority, smooth, expected) in cases {
        let checked = Checked {
            options: Options {
                priority,
                ..Options::default()
            },
            pre_launch: None,
            post_exit: None,
            wrapper: None,
        };
        let flags = creation_flags(&checked, smooth);
        assert_ne!(
            flags & NO_WINDOW,
            0,
            "missing CREATE_NO_WINDOW for {priority:?} (smooth={smooth})"
        );
        assert_eq!(flags, expected, "{priority:?} (smooth={smooth})");
    }
}

#[test]
fn utf8_locale_fallback_triggers_only_for_unset_or_c_posix_locales() {
    assert!(needs_utf8_locale_fallback(None, None, None));
    assert!(needs_utf8_locale_fallback(Some(""), Some(""), Some("")));
    assert!(needs_utf8_locale_fallback(
        Some("C"),
        None,
        Some("en_US.UTF-8")
    ));
    assert!(needs_utf8_locale_fallback(
        None,
        Some("POSIX"),
        Some("en_US.UTF-8")
    ));
    assert!(needs_utf8_locale_fallback(None, None, Some("c")));
    assert!(!needs_utf8_locale_fallback(Some("C.UTF-8"), None, None));
    assert!(!needs_utf8_locale_fallback(
        None,
        Some("ru_RU.UTF-8"),
        Some("C")
    ));
    assert!(!needs_utf8_locale_fallback(None, None, Some("en_US.UTF-8")));
}
