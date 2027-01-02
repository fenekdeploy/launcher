use std::path::{Path, PathBuf};

use super::*;
use crate::install::plan::plan_game;
use crate::install::rules::{MetaOs, RuleContext};
use crate::storage::paths::Sha1;

const V1_21_1: &[u8] = include_bytes!("../../../../tests/fixtures/mojang/1.21.1.json");
const V26_3: &[u8] = include_bytes!("../../../../tests/fixtures/mojang/26.3.json");
const V1_6_4: &[u8] = include_bytes!("../../../../tests/fixtures/mojang/1.6.4.json");
const B1_7_3: &[u8] = include_bytes!("../../../../tests/fixtures/mojang/b1.7.3.json");
const A1_0_4: &[u8] = include_bytes!("../../../../tests/fixtures/mojang/a1.0.4.json");
const TOKEN: &str = "eyJhbGciOi.test-token.not-real";

fn plan(bytes: &[u8], version: &str, os: MetaOs, arch: &'static str) -> GamePlan {
    let sha = Sha1::parse(&hex::encode(<sha1::Sha1 as sha1::Digest>::digest(bytes))).unwrap();
    plan_game(
        bytes,
        "https://piston-meta.mojang.com/v1/packages/x/v.json",
        &sha,
        version,
        // Old descriptors match libraries on `os.version`, as the app supplies.
        &RuleContext::with_default_features(os, arch, Some("10.0".to_owned())),
    )
    .unwrap()
}

fn identity() -> LaunchIdentity {
    LaunchIdentity {
        player_name: "Player One".into(),
        uuid: "0123456789abcdef0123456789abcdef".into(),
        access_token: SecretString::new(TOKEN),
        xuid: Some("2535400000000000".into()),
        client_id: "00000000-0000-0000-0000-000000000000".into(),
        notoken: false,
        offline: false,
    }
}

fn root() -> DataRoot {
    let base = if cfg!(windows) {
        r"C:\Data\Launcher"
    } else {
        "/home/Jürgen A/.local/share/launcher"
    };
    DataRoot::new(PathBuf::from(base)).unwrap()
}

fn compile_for(plan: &GamePlan) -> CompiledLaunch {
    compile_as(plan, &identity())
}

fn compile_as(plan: &GamePlan, identity: &LaunchIdentity) -> CompiledLaunch {
    compile_with(plan, identity, None)
}

fn compile_with(
    plan: &GamePlan,
    identity: &LaunchIdentity,
    legacy_tweaker: Option<&Path>,
) -> CompiledLaunch {
    let root = root();
    let id = "0f1e2d3c-4b5a-4978-8796-a5b4c3d2e1f0";
    let game_dir = root.path().join("instances").join(id).join("game");
    let natives = root
        .path()
        .join("instances")
        .join(id)
        .join("runs")
        .join("r1")
        .join("natives");
    compile(&LaunchInputs {
        plan,
        root: &root,
        game_dir: &game_dir,
        game_assets: &game_dir,
        natives_dir: &natives,
        max_heap_mib: 4096,
        resolution: Resolution {
            width: 1280,
            height: 720,
        },
        identity,
        launcher_version: "0.1.0",
        extra_jvm_args: &[],
        java_major: 8,
        extra_game_args: &[],
        fullscreen: false,
        compat_jvm: &[],
        closed_servers: None,
        low_writes: None,
        labymod_guard: None,
        skins_agent: None,
        retina_off: false,
        frames_agent: None,
        skins_api: None,
        legacy_tweaker,
        probe: None,
        probe_world: None,
        touch: None,
        guard: None,
        parental: None,
        chat_guard: None,
        skins_off: false,
        skins_share: None,
        skins_menu: None,
        trust_store: None,
    })
    .unwrap()
}

#[test]
fn all_placeholders_resolve_and_order_is_kept() {
    for (bytes, version) in [(V1_21_1, "1.21.1"), (V26_3, "26.3")] {
        for (os, arch) in [
            (MetaOs::Linux, "x86_64"),
            (MetaOs::Windows, "x86_64"),
            (MetaOs::Osx, "arm64"),
        ] {
            let p = plan(bytes, version, os, arch);
            let c = compile_for(&p);
            let all: Vec<&String> = c.jvm_args.iter().chain(c.game_args.iter()).collect();
            assert!(all.iter().all(|a| !a.contains("${")), "{version} {os:?}");
            assert_eq!(c.jvm_args[..2], ["-Xmx4096M", "-Xms512M"]);
            assert_eq!(c.main_class, "net.minecraft.client.main.Main");
            let cp = c.jvm_args.iter().position(|a| a == "-cp").unwrap();
            let entries: Vec<&str> = c.jvm_args[cp + 1].split(CLASSPATH_SEPARATOR).collect();
            assert_eq!(entries.len(), p.classpath.len());
            assert!(entries.last().unwrap().ends_with("client.jar"));
            let n = c.jvm_args.len();
            let lookups = c.jvm_args.iter().position(|a| a == NO_LOOKUPS).unwrap();
            assert!(c.jvm_args[lookups - 1].starts_with("-Dlog4j.configurationFile="));
            if os == MetaOs::Linux {
                assert!(!c.jvm_args.iter().any(|a| a == SYSTEM_PROXIES));
            } else {
                assert_eq!(lookups, n - 2);
                assert_eq!(c.jvm_args[n - 1], SYSTEM_PROXIES);
            }
            let pairs: Vec<(&str, &str)> = c
                .game_args
                .windows(2)
                .map(|w| (w[0].as_str(), w[1].as_str()))
                .collect();
            for expected in [
                ("--username", "Player One"),
                ("--version", version),
                ("--uuid", "0123456789abcdef0123456789abcdef"),
                ("--accessToken", TOKEN),
                ("--width", "1280"),
                ("--height", "720"),
                ("--assetIndex", p.asset_index.id.as_str()),
            ] {
                assert!(pairs.contains(&expected), "{version} {os:?} {expected:?}");
            }
        }
    }
}

#[test]
fn notoken_mode_adds_exactly_one_demo_argument() {
    for (bytes, version) in [(V1_21_1, "1.21.1"), (V26_3, "26.3")] {
        let p = plan(bytes, version, MetaOs::Linux, "x86_64");
        let normal = compile_for(&p);
        assert!(!normal.game_args.iter().any(|a| a == "--demo"), "{version}");
        let notoken = compile_as(
            &p,
            &LaunchIdentity {
                notoken: true,
                offline: false,
                ..identity()
            },
        );
        assert_eq!(
            notoken.game_args.iter().filter(|a| *a == "--demo").count(),
            1
        );
        assert_eq!(
            notoken.game_args.len(),
            normal.game_args.len() + 1,
            "{version}"
        );
    }
}

#[test]
fn the_token_never_reaches_jvm_arguments_or_previews() {
    let c = compile_for(&plan(V26_3, "26.3", MetaOs::Linux, "x86_64"));
    assert!(c.jvm_args.iter().all(|a| !a.contains(TOKEN)));
    assert_eq!(c.game_args.iter().filter(|a| a.contains(TOKEN)).count(), 1);
    let preview = c.preview(Some(root().path().parent().unwrap()));
    assert!(preview.iter().all(|a| !a.contains(TOKEN)));
    assert!(preview.iter().any(|a| a == REDACTED));
    assert!(preview.iter().any(|a| a.starts_with("~")) || cfg!(windows));
}

#[test]
fn platform_flags_and_native_directories() {
    let mac = compile_for(&plan(V1_21_1, "1.21.1", MetaOs::Osx, "arm64"));
    assert_eq!(mac.jvm_args[2], "-XstartOnFirstThread");
    let linux = compile_for(&plan(V26_3, "26.3", MetaOs::Linux, "x86_64"));
    let names: Vec<String> = linux
        .native_dirs
        .iter()
        .map(|d| d.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    for expected in ["java", "jna", "lwjgl", "netty"] {
        assert!(names.contains(&expected.to_owned()), "{names:?}");
    }
    assert!(!linux.game_args.iter().any(|a| a == "--demo"));
}

#[test]
fn unknown_or_misplaced_placeholders_are_errors() {
    let mut p = plan(V1_21_1, "1.21.1", MetaOs::Linux, "x86_64");
    p.game_arguments.push("${launcher_secret_dir}".into());
    let root = root();
    let dir = PathBuf::from("/tmp/g");
    let id = identity();
    let inputs = |p| LaunchInputs {
        plan: p,
        root: &root,
        game_dir: &dir,
        game_assets: &dir,
        natives_dir: &dir,
        max_heap_mib: 2048,
        resolution: Resolution::default(),
        identity: &id,
        launcher_version: "0.1.0",
        extra_jvm_args: &[],
        java_major: 8,
        extra_game_args: &[],
        fullscreen: false,
        compat_jvm: &[],
        closed_servers: None,
        low_writes: None,
        labymod_guard: None,
        skins_agent: None,
        retina_off: false,
        frames_agent: None,
        skins_api: None,
        legacy_tweaker: None,
        probe: None,
        probe_world: None,
        touch: None,
        guard: None,
        parental: None,
        chat_guard: None,
        skins_off: false,
        skins_share: None,
        skins_menu: None,
        trust_store: None,
    };
    let error = compile(&inputs(&p)).err().unwrap();
    assert_eq!(error.code, ErrorCode::UnsupportedVersionMetadata);

    let mut p = plan(V1_21_1, "1.21.1", MetaOs::Linux, "x86_64");
    p.jvm_arguments.push("-Dt=${auth_access_token}".into());
    assert!(
        compile(&inputs(&p)).is_err(),
        "a token in an argfile-bound argument"
    );

    let mut p = plan(V26_3, "26.3", MetaOs::Linux, "x86_64");
    p.jvm_arguments
        .push("-Dx=${natives_directory}/../escape".into());
    assert!(compile(&inputs(&p)).is_err());
}

#[test]
fn user_jvm_options_come_last_and_are_not_substituted() {
    let p = plan(V1_21_1, "1.21.1", MetaOs::Linux, "x86_64");
    let root = root();
    let dir = PathBuf::from("/tmp/g");
    let id = identity();
    let extra = ["-Xmx6G".to_owned(), "-Dlabel=${version_name}".to_owned()];
    let c = compile(&LaunchInputs {
        plan: &p,
        root: &root,
        game_dir: &dir,
        game_assets: &dir,
        natives_dir: &dir,
        max_heap_mib: 2048,
        resolution: Resolution::default(),
        identity: &id,
        launcher_version: "0.1.0",
        extra_jvm_args: &extra,
        java_major: 8,
        extra_game_args: &[],
        fullscreen: false,
        compat_jvm: &[],
        closed_servers: None,
        low_writes: None,
        labymod_guard: None,
        skins_agent: None,
        retina_off: false,
        frames_agent: None,
        skins_api: None,
        legacy_tweaker: None,
        probe: None,
        probe_world: None,
        touch: None,
        guard: None,
        parental: None,
        chat_guard: None,
        skins_off: false,
        skins_share: None,
        skins_menu: None,
        trust_store: None,
    })
    .unwrap();
    assert_eq!(c.jvm_args[..2], ["-Xmx2048M", "-Xms512M"]);
    assert_eq!(c.jvm_args[c.jvm_args.len() - 2..], extra);
    assert_eq!(c.main_class, "net.minecraft.client.main.Main");
}

#[test]
fn the_player_s_options_never_come_after_the_parental_properties() {
    let p = plan(V1_21_1, "1.21.1", MetaOs::Linux, "x86_64");
    let root = root();
    let dir = PathBuf::from("/tmp/g");
    let clock = PathBuf::from("/tmp/g/parental");
    let chat = PathBuf::from("/tmp/g/chat");
    let id = identity();
    let extra = [
        format!("-D{}=", crate::skins_mod::PARENTAL_PROPERTY),
        format!("-D{}=", crate::skins_mod::CHAT_GUARD_PROPERTY),
    ];
    let c = compile(&LaunchInputs {
        plan: &p,
        root: &root,
        game_dir: &dir,
        game_assets: &dir,
        natives_dir: &dir,
        max_heap_mib: 2048,
        resolution: Resolution::default(),
        identity: &id,
        launcher_version: "0.1.0",
        extra_jvm_args: &extra,
        java_major: 8,
        extra_game_args: &[],
        fullscreen: false,
        compat_jvm: &[],
        closed_servers: None,
        low_writes: None,
        labymod_guard: None,
        skins_agent: None,
        retina_off: false,
        frames_agent: None,
        skins_api: None,
        legacy_tweaker: None,
        probe: None,
        probe_world: None,
        touch: None,
        guard: None,
        parental: Some(&clock),
        chat_guard: Some(&chat),
        skins_off: false,
        skins_share: None,
        skins_menu: None,
        trust_store: None,
    })
    .unwrap();
    // Java keeps an option's last value: the launcher's.
    for (name, value) in [
        (crate::skins_mod::PARENTAL_PROPERTY, &clock),
        (crate::skins_mod::CHAT_GUARD_PROPERTY, &chat),
    ] {
        let prefix = format!("-D{name}=");
        let last = c.jvm_args.iter().rfind(|a| a.starts_with(&prefix)).unwrap();
        assert_eq!(*last, format!("{prefix}{}", value.display()));
    }
}

#[test]
fn a_world_probe_alone_keeps_the_skins_off() {
    // The mod is in the game only to find the world's culprit: it draws no skin.
    let p = plan(V1_21_1, "1.21.1", MetaOs::Linux, "x86_64");
    let root = root();
    let dir = PathBuf::from("/tmp/g");
    let probe = PathBuf::from("/tmp/g/probe");
    let id = identity();
    let c = compile(&LaunchInputs {
        plan: &p,
        root: &root,
        game_dir: &dir,
        game_assets: &dir,
        natives_dir: &dir,
        max_heap_mib: 2048,
        resolution: Resolution::default(),
        identity: &id,
        launcher_version: "0.1.0",
        extra_jvm_args: &[],
        java_major: 8,
        extra_game_args: &[],
        fullscreen: false,
        compat_jvm: &[],
        closed_servers: None,
        low_writes: None,
        labymod_guard: None,
        skins_agent: None,
        retina_off: false,
        frames_agent: None,
        skins_api: None,
        legacy_tweaker: None,
        probe: Some(&probe),
        probe_world: Some(ProbeWorld {
            seconds: 60,
            from_menu: false,
        }),
        touch: None,
        guard: None,
        parental: None,
        chat_guard: None,
        skins_off: true,
        skins_share: None,
        skins_menu: None,
        trust_store: None,
    })
    .unwrap();
    assert!(c.jvm_args.iter().any(|a| a == crate::skins_mod::SKINS_OFF));
}
#[test]
fn the_base64_switch_comes_after_the_players_options_on_java_17_and_later() {
    // CVE-2026-114938: x86-64 only, from Java 17; Java 8 and 11 have no intrinsic.
    for major in [17, 21, 25, 26] {
        assert_eq!(
            base64_guard_on(true, major),
            Some("-XX:-UseBASE64Intrinsics")
        );
        assert_eq!(base64_guard_on(false, major), None);
    }
    for major in [0, 8, 11, 16] {
        assert_eq!(base64_guard_on(true, major), None);
    }
    let p = plan(V1_21_1, "1.21.1", MetaOs::Linux, "x86_64");
    let root = root();
    let dir = PathBuf::from("/tmp/g");
    let id = identity();
    let extra = ["-XX:+UseBASE64Intrinsics".to_owned()];
    let compiled = |java_major| {
        compile(&LaunchInputs {
            plan: &p,
            root: &root,
            game_dir: &dir,
            game_assets: &dir,
            natives_dir: &dir,
            max_heap_mib: 2048,
            resolution: Resolution::default(),
            identity: &id,
            launcher_version: "0.1.0",
            extra_jvm_args: &extra,
            java_major,
            extra_game_args: &[],
            fullscreen: false,
            compat_jvm: &[],
            closed_servers: None,
            low_writes: None,
            labymod_guard: None,
            skins_agent: None,
            retina_off: false,
            frames_agent: None,
            skins_api: None,
            legacy_tweaker: None,
            probe: None,
            probe_world: None,
            touch: None,
            guard: None,
            parental: None,
            chat_guard: None,
            skins_off: false,
            skins_share: None,
            skins_menu: None,
            trust_store: None,
        })
        .unwrap()
        .jvm_args
    };
    let modern = compiled(21);
    let at = modern
        .iter()
        .position(|a| a == "-XX:+UseBASE64Intrinsics")
        .unwrap();
    let after = &modern[at + 1..];
    if cfg!(target_arch = "x86_64") {
        assert_eq!(after, ["-XX:-UseBASE64Intrinsics"]);
    } else {
        assert!(after.is_empty());
    }
    let legacy = compiled(8);
    assert!(!legacy.iter().any(|a| a == "-XX:-UseBASE64Intrinsics"));
}

#[test]
fn linux_gets_the_proxy_by_name_and_never_a_password() {
    let options = |set: &[(&str, &str)]| {
        linux_proxies(|name| {
            set.iter()
                .find(|(n, _)| *n == name)
                .map(|(_, value)| (*value).to_owned())
        })
    };
    assert!(options(&[]).is_empty());
    assert_eq!(
        options(&[
            ("https_proxy", "http://someone:secret@proxy.example:3128/"),
            ("HTTPS_PROXY", "http://other.example:1"),
            ("http_proxy", " 10.0.0.1:8080 "),
        ]),
        [
            "-Dhttp.proxyHost=10.0.0.1",
            "-Dhttp.proxyPort=8080",
            "-Dhttps.proxyHost=proxy.example",
            "-Dhttps.proxyPort=3128",
        ]
    );
    assert_eq!(
        options(&[("ALL_PROXY", "http://proxy.example")]),
        [
            "-Dhttp.proxyHost=proxy.example",
            "-Dhttp.proxyPort=80",
            "-Dhttps.proxyHost=proxy.example",
            "-Dhttps.proxyPort=80",
        ]
    );
    for junk in [
        "",
        "  ",
        "http://",
        "socks5://127.0.0.1:1080",
        "https://proxy.example:443",
        "file:///etc/passwd",
        "a b c",
        "http://proxy.example:99999",
        "http://x\n-XX:OnError=sh:1",
    ] {
        assert!(options(&[("ALL_PROXY", junk)]).is_empty(), "{junk:?}");
    }
    // Set for a CGI script by a request's header, not by the player.
    assert!(options(&[("HTTP_PROXY", "http://proxy.example:1")]).is_empty());
}

#[test]
fn the_game_uses_the_system_proxy_unless_the_player_says_otherwise() {
    let p = plan(V1_21_1, "1.21.1", MetaOs::Windows, "x86_64");
    let root = root();
    let dir = PathBuf::from("/tmp/g");
    let id = identity();
    let extra = ["-Djava.net.useSystemProxies=false".to_owned()];
    let c = compile(&LaunchInputs {
        plan: &p,
        root: &root,
        game_dir: &dir,
        game_assets: &dir,
        natives_dir: &dir,
        max_heap_mib: 2048,
        resolution: Resolution::default(),
        identity: &id,
        launcher_version: "0.1.0",
        extra_jvm_args: &extra,
        java_major: 8,
        extra_game_args: &[],
        fullscreen: false,
        compat_jvm: &[],
        closed_servers: None,
        low_writes: None,
        labymod_guard: None,
        skins_agent: None,
        retina_off: false,
        frames_agent: None,
        skins_api: None,
        legacy_tweaker: None,
        probe: None,
        probe_world: None,
        touch: None,
        guard: None,
        parental: None,
        chat_guard: None,
        skins_off: false,
        skins_share: None,
        skins_menu: None,
        trust_store: None,
    })
    .unwrap();
    let ours = c.jvm_args.iter().position(|a| a == SYSTEM_PROXIES).unwrap();
    let theirs = c.jvm_args.iter().position(|a| a == &extra[0]).unwrap();
    assert_eq!(
        c.jvm_args.iter().filter(|a| *a == SYSTEM_PROXIES).count(),
        1
    );
    // A later -D of the same name wins in Java, so the player's choice stands.
    assert!(ours < theirs);
    // A phone's allowlist leaves it out: no proxy settings to read there.
    assert!(!crate::launch::phone::jvm_option_allowed(SYSTEM_PROXIES));
}

#[test]
fn the_game_trusts_the_launchers_certificates_unless_the_player_says_otherwise() {
    let p = plan(V1_21_1, "1.21.1", MetaOs::Windows, "x86_64");
    let root = root();
    let dir = PathBuf::from("/tmp/g");
    let id = identity();
    let extra = ["-Djavax.net.ssl.trustStore=/mine.jks".to_owned()];
    let store = PathBuf::from("/data/java-trust.jks");
    let c = compile(&LaunchInputs {
        plan: &p,
        root: &root,
        game_dir: &dir,
        game_assets: &dir,
        natives_dir: &dir,
        max_heap_mib: 2048,
        resolution: Resolution::default(),
        identity: &id,
        launcher_version: "0.1.0",
        extra_jvm_args: &extra,
        java_major: 8,
        extra_game_args: &[],
        fullscreen: false,
        compat_jvm: &[],
        closed_servers: None,
        low_writes: None,
        labymod_guard: None,
        skins_agent: None,
        retina_off: false,
        frames_agent: None,
        skins_api: None,
        legacy_tweaker: None,
        probe: None,
        probe_world: None,
        touch: None,
        guard: None,
        parental: None,
        chat_guard: None,
        skins_off: false,
        skins_share: None,
        skins_menu: None,
        trust_store: Some(&store),
    })
    .unwrap();
    let proxies = c.jvm_args.iter().position(|a| a == SYSTEM_PROXIES).unwrap();
    let ours = c
        .jvm_args
        .iter()
        .position(|a| a == "-Djavax.net.ssl.trustStore=/data/java-trust.jks")
        .unwrap();
    let theirs = c.jvm_args.iter().position(|a| a == &extra[0]).unwrap();
    assert_eq!(ours, proxies + 1);
    assert_eq!(c.jvm_args[ours + 1], "-Djavax.net.ssl.trustStoreType=JKS");
    // A later -D of the same name wins in Java, so the player's choice stands.
    assert!(ours < theirs);
}

#[test]
fn the_frame_counter_names_its_file_and_comes_before_the_user_jvm_options() {
    let root = root();
    let dir = PathBuf::from("/tmp/g");
    let id = identity();
    let agent = root
        .path()
        .join("shared")
        .join("fenekskins")
        .join("fenekskins-frames-0.1.0.jar");
    let out = root.path().join("runs").join("frames.json");
    let extra = ["-Xmx6G".to_owned()];
    let p = plan(V1_21_1, "1.21.1", MetaOs::Linux, "x86_64");
    let compiled = compile(&LaunchInputs {
        plan: &p,
        root: &root,
        game_dir: &dir,
        game_assets: &dir,
        natives_dir: &dir,
        max_heap_mib: 2048,
        resolution: Resolution::default(),
        identity: &id,
        launcher_version: "0.1.0",
        extra_jvm_args: &extra,
        java_major: 8,
        extra_game_args: &[],
        fullscreen: false,
        compat_jvm: &[],
        closed_servers: None,
        low_writes: None,
        labymod_guard: None,
        skins_agent: None,
        retina_off: false,
        frames_agent: Some((agent.as_path(), out.as_path())),
        skins_api: None,
        legacy_tweaker: None,
        probe: None,
        probe_world: None,
        touch: None,
        guard: None,
        parental: None,
        chat_guard: None,
        skins_off: false,
        skins_share: None,
        skins_menu: None,
        trust_store: None,
    })
    .unwrap();
    let n = compiled.jvm_args.len();
    assert_eq!(
        compiled.jvm_args[n - 2..],
        [
            format!(
                "-javaagent:{}={}",
                agent.to_str().unwrap(),
                out.to_str().unwrap()
            ),
            extra[0].clone()
        ]
    );
}

#[test]
fn the_skins_agent_comes_before_the_user_jvm_options() {
    let root = root();
    let dir = PathBuf::from("/tmp/g");
    let id = identity();
    let agent = root
        .path()
        .join("shared")
        .join("fenekskins")
        .join("fenekskins-agent-26.3-0.1.0.jar");
    let extra = ["-Xmx6G".to_owned()];
    for (bytes, version) in [(V1_21_1, "1.21.1"), (V26_3, "26.3")] {
        let p = plan(bytes, version, MetaOs::Linux, "x86_64");
        let inputs = |agent, api| LaunchInputs {
            plan: &p,
            root: &root,
            game_dir: &dir,
            game_assets: &dir,
            natives_dir: &dir,
            max_heap_mib: 2048,
            resolution: Resolution::default(),
            identity: &id,
            launcher_version: "0.1.0",
            extra_jvm_args: &extra,
            java_major: 8,
            extra_game_args: &[],
            fullscreen: false,
            compat_jvm: &[],
            closed_servers: None,
            low_writes: None,
            labymod_guard: None,
            skins_agent: agent,
            retina_off: false,
            frames_agent: None,
            skins_api: api,
            legacy_tweaker: None,
            probe: None,
            probe_world: None,
            touch: None,
            guard: None,
            parental: None,
            chat_guard: None,
            skins_off: false,
            skins_share: None,
            skins_menu: None,
            trust_store: None,
        };
        let without = compile(&inputs(None, None)).unwrap();
        assert!(
            !without
                .jvm_args
                .iter()
                .any(|a| a.starts_with("-javaagent") || a.starts_with("-Dfenekskins")),
            "{version}"
        );
        let with = compile(&inputs(Some(agent.as_path()), None)).unwrap();
        let expected = format!("-javaagent:{}", agent.to_str().unwrap());
        let n = with.jvm_args.len();
        // Right before the user's options, after the version's own and the logging one.
        assert_eq!(with.jvm_args[n - 2..], [expected.clone(), extra[0].clone()]);
        assert_eq!(with.jvm_args[..n - 2], without.jvm_args[..n - 2]);
        assert_eq!(with.main_class, without.main_class);
        assert_eq!(with.game_args, without.game_args);
        assert!(
            with.jvm_args
                .iter()
                .filter(|a| a.starts_with("-javaagent"))
                .count()
                == 1
        );

        let api = compile(&inputs(
            Some(agent.as_path()),
            Some("http://127.0.0.1:8899"),
        ))
        .unwrap();
        assert_eq!(
            api.jvm_args[n - 2..],
            [
                "-Dfenekskins.api=http://127.0.0.1:8899".to_owned(),
                expected,
                extra[0].clone()
            ]
        );
    }
}

#[test]
fn fullscreen_and_user_game_arguments_come_last_and_are_not_substituted() {
    let p = plan(V1_21_1, "1.21.1", MetaOs::Linux, "x86_64");
    let root = root();
    let dir = PathBuf::from("/tmp/g");
    let id = identity();
    let extra = [
        "--quickPlaySingleplayer".to_owned(),
        "My ${version_name}".to_owned(),
    ];
    let c = compile(&LaunchInputs {
        plan: &p,
        root: &root,
        game_dir: &dir,
        game_assets: &dir,
        natives_dir: &dir,
        max_heap_mib: 2048,
        resolution: Resolution::default(),
        identity: &id,
        launcher_version: "0.1.0",
        extra_jvm_args: &[],
        java_major: 8,
        extra_game_args: &extra,
        fullscreen: true,
        compat_jvm: &[],
        closed_servers: None,
        low_writes: None,
        labymod_guard: None,
        skins_agent: None,
        retina_off: false,
        frames_agent: None,
        skins_api: None,
        legacy_tweaker: None,
        probe: None,
        probe_world: None,
        touch: None,
        guard: None,
        parental: None,
        chat_guard: None,
        skins_off: false,
        skins_share: None,
        skins_menu: None,
        trust_store: None,
    })
    .unwrap();
    let n = c.game_args.len();
    assert_eq!(
        c.game_args[n - 3..],
        [
            "--fullscreen",
            "--quickPlaySingleplayer",
            "My ${version_name}"
        ]
    );
    // The window size stays for when fullscreen is left.
    assert!(c.game_args.contains(&"--width".to_owned()));
}

#[test]
fn substitution_is_exact() {
    let mut values = HashMap::new();
    values.insert("a", "1".to_owned());
    values.insert("b", "${a}".to_owned());
    assert_eq!(
        substitute("x${a}y${b}z", &values).unwrap(),
        "x1y${a}z",
        "no recursion"
    );
    assert!(substitute("${c}", &values).is_err());
    assert!(substitute("${a", &values).is_err());
}

#[test]
fn legacy_arguments_resolve_and_the_session_stays_secret() {
    let p = plan(V1_6_4, "1.6.4", MetaOs::Linux, "x86_64");
    let c = compile_for(&p);
    let all: Vec<&String> = c.jvm_args.iter().chain(c.game_args.iter()).collect();
    assert!(all.iter().all(|a| !a.contains("${")));
    let session = format!("token:{TOKEN}:0123456789abcdef0123456789abcdef");
    let pairs: Vec<(&str, &str)> = c
        .game_args
        .windows(2)
        .map(|w| (w[0].as_str(), w[1].as_str()))
        .collect();
    assert!(pairs.contains(&("--session", session.as_str())));
    assert!(pairs.contains(&("--username", "Player One")));
    // The session is a game argument only, and the preview hides all of it.
    assert!(!c.jvm_args.iter().any(|a| a.contains(TOKEN)));
    assert!(c.secrets().contains(&session));
    let preview = c.preview(None).join(" ");
    assert!(!preview.contains(TOKEN) && !preview.contains("token:"));
    assert!(
        c.jvm_args
            .iter()
            .any(|a| a.starts_with("-Djava.library.path="))
    );
}

#[test]
fn launch_wrapper_versions_take_positional_name_and_session() {
    let p = plan(B1_7_3, "b1.7.3", MetaOs::Windows, "x86_64");
    assert_eq!(p.main_class, "net.minecraft.launchwrapper.Launch");
    assert!(!p.natives.is_empty(), "LWJGL 2 natives are extracted");
    assert_eq!(p.runtime.major, 8);
    let c = compile_for(&p);
    assert!(c.game_args.iter().all(|a| !a.contains("${")));
    // `${auth_player_name} ${auth_session} --gameDir … --assetsDir …`
    assert_eq!(c.game_args[0], "Player One");
    assert!(c.game_args[1].starts_with("token:"));
    let assets = c.game_args.iter().position(|a| a == "--assetsDir").unwrap();
    assert!(
        c.game_args[assets + 1].ends_with("game"),
        "the by-name assets directory"
    );
}

#[test]
fn games_on_launchwrapper_1_5_get_the_launchers_tweaker() {
    use crate::launch::legacy::{LEGACY_TWEAKER_CLASS, LegacyTweaker, legacy_tweaker};
    let old = plan(B1_7_3, "b1.7.3", MetaOs::Windows, "x86_64");
    assert_eq!(legacy_tweaker(&old), Some(LegacyTweaker::GameFolder));
    assert_eq!(
        legacy_tweaker(&plan(V1_6_4, "1.6.4", MetaOs::Windows, "x86_64")),
        None
    );
    assert_eq!(
        legacy_tweaker(&plan(V1_21_1, "1.21.1", MetaOs::Windows, "x86_64")),
        None
    );
    // A descriptor that names its own tweaker keeps it.
    let mut own = old.clone();
    own.game_arguments
        .extend(["--tweakClass".to_owned(), "x.Tweaker".to_owned()]);
    assert_eq!(legacy_tweaker(&own), None);

    let jar = root()
        .path()
        .join("shared")
        .join("launcher")
        .join("legacy-tweaker-0.jar");
    let c = compile_with(&old, &identity(), Some(&jar));
    let jar_text = jar.to_str().unwrap();
    assert!(
        c.jvm_args.iter().any(|a| a.ends_with(jar_text)),
        "the jar ends the classpath"
    );
    let at = c
        .game_args
        .iter()
        .position(|a| a == "--tweakClass")
        .unwrap();
    assert_eq!(c.game_args[at + 1], LEGACY_TWEAKER_CLASS);
    assert!(at > c.game_args.iter().position(|a| a == "--assetsDir").unwrap());
    assert!(
        !compile_for(&old)
            .game_args
            .contains(&"--tweakClass".to_owned())
    );
}

#[test]
fn the_oldest_games_get_the_launchers_tweaker_in_place_of_mojangs() {
    use crate::launch::legacy::{
        ALPHA_TWEAKER_CLASS, ALPHA_VANILLA_TWEAKER, LegacyTweaker, legacy_tweaker,
    };
    let alpha = plan(A1_0_4, "a1.0.4", MetaOs::Windows, "x86_64");
    assert_eq!(legacy_tweaker(&alpha), Some(LegacyTweaker::WindowClose));
    // Another tweaker, or a second one, is the descriptor's own.
    let mut other = alpha.clone();
    let named = other
        .game_arguments
        .iter()
        .position(|a| a == ALPHA_VANILLA_TWEAKER)
        .unwrap();
    other.game_arguments[named] = "x.Tweaker".to_owned();
    assert_eq!(legacy_tweaker(&other), None);
    let mut two = alpha.clone();
    two.game_arguments
        .extend(["--tweakClass".to_owned(), "x.Tweaker".to_owned()]);
    assert_eq!(legacy_tweaker(&two), None);

    let jar = root()
        .path()
        .join("shared")
        .join("launcher")
        .join("legacy-tweaker-0.jar");
    let c = compile_with(&alpha, &identity(), Some(&jar));
    let jar_text = jar.to_str().unwrap();
    assert!(c.jvm_args.iter().any(|a| a.ends_with(jar_text)));
    let tweaks: Vec<&str> = c
        .game_args
        .windows(2)
        .filter(|pair| pair[0] == "--tweakClass")
        .map(|pair| pair[1].as_str())
        .collect();
    assert_eq!(
        tweaks,
        [ALPHA_TWEAKER_CLASS],
        "Mojang's is replaced, not joined"
    );
    // Without the jar the game starts as Mojang's launcher starts it.
    let mojang = compile_for(&alpha);
    assert!(mojang.game_args.contains(&ALPHA_VANILLA_TWEAKER.to_owned()));
    assert!(!mojang.game_args.contains(&ALPHA_TWEAKER_CLASS.to_owned()));
}

#[test]
fn a_world_launch_plays_the_nick_with_its_offline_uuid_and_without_demo() {
    let p = plan(V1_21_1, "1.21.1", MetaOs::Linux, "x86_64");
    let root = root();
    let dir = PathBuf::from("/tmp/g");
    let play = crate::launch::service::WorldPlay {
        nick: crate::worlds::identity::Nick::parse("Notch").unwrap(),
        port: 41234,
        room: "room-1".to_owned(),
    };
    let id = play.identity();
    let c = compile(&LaunchInputs {
        plan: &p,
        root: &root,
        game_dir: &dir,
        game_assets: &dir,
        natives_dir: &dir,
        max_heap_mib: 2048,
        resolution: Resolution::default(),
        identity: &id,
        launcher_version: "0.1.0",
        extra_jvm_args: &[],
        java_major: 8,
        extra_game_args: &[],
        fullscreen: false,
        compat_jvm: &[],
        closed_servers: None,
        low_writes: None,
        labymod_guard: None,
        skins_agent: None,
        retina_off: false,
        frames_agent: None,
        skins_api: None,
        legacy_tweaker: None,
        probe: None,
        probe_world: None,
        touch: None,
        guard: None,
        parental: None,
        chat_guard: None,
        skins_off: false,
        skins_share: None,
        skins_menu: None,
        trust_store: None,
    })
    .unwrap();
    assert!(!c.game_args.contains(&"--demo".to_owned()), "no demo");
    let at = |flag: &str| {
        let i = c.game_args.iter().position(|a| a == flag).unwrap();
        c.game_args[i + 1].clone()
    };
    assert_eq!(at("--username"), "Notch");
    // The UUID the world's offline-mode server gives this nick.
    assert_eq!(at("--uuid"), "b50ad385829d3141a2167e7d7539ba7f");
}

/// With a real Java: the game gets its main class and arguments, the token
/// among them, from the entry class, and the command line holds none of them.
/// Skipped where no JDK is installed, also where `javac` is only the stub
/// macOS ships without one.
#[test]
fn the_token_reaches_the_game_but_not_its_command_line() {
    use std::io::{Read, Write};
    let javac = std::env::var_os("JAVA_HOME")
        .map(|home| PathBuf::from(home).join("bin").join("javac"))
        .filter(|p| p.exists() || p.with_extension("exe").exists())
        .unwrap_or_else(|| PathBuf::from("javac"));
    let works = std::process::Command::new(&javac)
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !works {
        eprintln!("no javac: skipped");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("Echo.java"),
        "public class Echo { public static void main(String[] a) {\n\
         System.out.println(System.getProperty(\"sun.java.command\"));\n\
         for (String s : a) { StringBuilder b = new StringBuilder(\"[\");\n\
         for (char c : s.toCharArray()) b.append(c == '\\n' ? \"\\\\n\" : c < 128 ? String.valueOf(c) : String.format(\"\\\\u%04x\", (int) c));\n\
         System.out.println(b.append(']')); } } }\n",
    )
    .unwrap();
    let built = std::process::Command::new(&javac)
        .args(["-encoding", "UTF-8", "-d"])
        .arg(dir.path())
        .arg(dir.path().join("Echo.java"))
        .status()
        .unwrap();
    assert!(built.success());
    let java = javac.with_file_name(if cfg!(windows) { "java.exe" } else { "java" });
    let java = if java.exists() {
        java
    } else {
        PathBuf::from("java")
    };
    let p = plan(V1_21_1, "1.21.1", MetaOs::Linux, "x86_64");
    let mut c = compile_for(&p);
    c.working_dir = dir.path().to_path_buf();
    c.jvm_args = vec!["-cp".to_owned(), dir.path().to_str().unwrap().to_owned()];
    c.main_class = "Echo".to_owned();
    c.game_args.push("Jürgen ü".to_owned());
    c.game_args.push("two\nlines".to_owned());
    for force_argfile in [false, true] {
        let run = dir.path().join(format!("run-{force_argfile}"));
        std::fs::create_dir_all(&run).unwrap();
        let (mut command, _, input) = crate::launch::argfile::build_command(
            &java,
            &c,
            (&run.join("jvm.args"), &run.join("entry")),
            force_argfile,
        )
        .unwrap();
        let shown = format!("{command:?}");
        assert!(!shown.contains(TOKEN) && !shown.contains("--accessToken"));
        let mut child = command
            .env_remove("JAVA_TOOL_OPTIONS")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(&input).unwrap();
        let mut out = String::new();
        child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut out)
            .unwrap();
        assert!(child.wait().unwrap().success(), "{out}");
        let mut lines = out.lines();
        // On a Mac, AppKit's own arguments follow.
        let command = if cfg!(target_os = "macos") {
            "launcher.entry.Main -ApplePersistenceIgnoreState YES"
        } else {
            "launcher.entry.Main"
        };
        assert_eq!(lines.next(), Some(command));
        let args: Vec<&str> = lines.collect();
        assert!(
            args.windows(2)
                .any(|w| w == ["[--accessToken]", &format!("[{TOKEN}]")])
        );
        assert!(args.contains(&"[J\\u00fcrgen \\u00fc]") && args.contains(&"[two\\nlines]"));
        assert_eq!(args.len(), c.game_args.len());
    }
}

#[test]
fn the_share_folder_reaches_the_mod_only_when_given() {
    let p = plan(V1_21_1, "1.21.1", MetaOs::Linux, "x86_64");
    let root = root();
    let dir = PathBuf::from("/tmp/g");
    let share = PathBuf::from("/tmp/g/runs/r1/share");
    let id = identity();
    let inputs = |share| LaunchInputs {
        plan: &p,
        root: &root,
        game_dir: &dir,
        game_assets: &dir,
        natives_dir: &dir,
        max_heap_mib: 2048,
        resolution: Resolution::default(),
        identity: &id,
        launcher_version: "0.1.0",
        extra_jvm_args: &[],
        java_major: 8,
        extra_game_args: &[],
        fullscreen: false,
        compat_jvm: &[],
        closed_servers: None,
        low_writes: None,
        labymod_guard: None,
        skins_agent: None,
        retina_off: false,
        frames_agent: None,
        skins_api: None,
        legacy_tweaker: None,
        probe: None,
        probe_world: None,
        touch: None,
        guard: None,
        parental: None,
        chat_guard: None,
        skins_off: false,
        skins_share: share,
        skins_menu: Some("pause,lan"),
        trust_store: None,
    };
    let with = compile(&inputs(Some(share.as_path()))).unwrap();
    assert!(
        with.jvm_args
            .contains(&"-Dfenekskins.share=/tmp/g/runs/r1/share".to_owned())
    );
    assert!(with.jvm_args.contains(&"-Dfenekskins.lan=on".to_owned()));
    assert!(
        with.jvm_args
            .contains(&"-Dfenekskins.menu=pause,lan".to_owned())
    );
    let without = compile(&inputs(None)).unwrap();
    assert!(!without.jvm_args.iter().any(|a| a.contains("fenekskins.")));
}

#[test]
fn the_touch_file_reaches_the_mod_only_when_given() {
    let p = plan(V1_21_1, "1.21.1", MetaOs::Linux, "x86_64");
    let root = root();
    let dir = PathBuf::from("/tmp/g");
    let touch = PathBuf::from("/tmp/g/runs/r1/touch");
    let id = identity();
    let inputs = |touch| LaunchInputs {
        plan: &p,
        root: &root,
        game_dir: &dir,
        game_assets: &dir,
        natives_dir: &dir,
        max_heap_mib: 2048,
        resolution: Resolution::default(),
        identity: &id,
        launcher_version: "0.1.0",
        extra_jvm_args: &[],
        java_major: 8,
        extra_game_args: &[],
        fullscreen: false,
        compat_jvm: &[],
        closed_servers: None,
        low_writes: None,
        labymod_guard: None,
        skins_agent: None,
        retina_off: false,
        frames_agent: None,
        skins_api: None,
        legacy_tweaker: None,
        probe: None,
        probe_world: None,
        touch,
        guard: None,
        parental: None,
        chat_guard: None,
        skins_off: false,
        skins_share: None,
        skins_menu: None,
        trust_store: None,
    };
    let with = compile(&inputs(Some(touch.as_path()))).unwrap();
    assert!(
        with.jvm_args
            .contains(&"-Dfenekskins.touch=/tmp/g/runs/r1/touch".to_owned())
    );
    let without = compile(&inputs(None)).unwrap();
    assert!(
        !without
            .jvm_args
            .iter()
            .any(|a| a.contains("fenekskins.touch"))
    );
}

#[test]
fn the_guard_file_and_skins_off_reach_the_mod_only_when_given() {
    let p = plan(V1_21_1, "1.21.1", MetaOs::Linux, "x86_64");
    let root = root();
    let dir = PathBuf::from("/tmp/g");
    let guard = PathBuf::from("/tmp/g/runs/r1/guard.jsonl");
    let id = identity();
    let inputs = |guard, skins_off| LaunchInputs {
        plan: &p,
        root: &root,
        game_dir: &dir,
        game_assets: &dir,
        natives_dir: &dir,
        max_heap_mib: 2048,
        resolution: Resolution::default(),
        identity: &id,
        launcher_version: "0.1.0",
        extra_jvm_args: &[],
        java_major: 8,
        extra_game_args: &[],
        fullscreen: false,
        compat_jvm: &[],
        closed_servers: None,
        low_writes: None,
        labymod_guard: None,
        skins_agent: None,
        retina_off: false,
        frames_agent: None,
        skins_api: None,
        legacy_tweaker: None,
        probe: None,
        probe_world: None,
        touch: None,
        guard,
        parental: None,
        chat_guard: None,
        skins_off,
        skins_share: None,
        skins_menu: None,
        trust_store: None,
    };
    let with = compile(&inputs(Some(guard.as_path()), true)).unwrap();
    assert!(
        with.jvm_args
            .contains(&"-Dfenekskins.guard=/tmp/g/runs/r1/guard.jsonl".to_owned())
    );
    assert!(with.jvm_args.contains(&"-Dfenekskins.skins=off".to_owned()));
    let skins_on = compile(&inputs(Some(guard.as_path()), false)).unwrap();
    assert!(
        !skins_on
            .jvm_args
            .iter()
            .any(|a| a.contains("fenekskins.skins"))
    );
    // Skins off is the guard's word only: without the guard the mod is not there at all.
    let without = compile(&inputs(None, true)).unwrap();
    assert!(
        !without
            .jvm_args
            .iter()
            .any(|a| a.contains("fenekskins.guard") || a.contains("fenekskins.skins"))
    );
}

#[test]
fn forge_1_7_gets_the_launchers_sorting_tweaker_after_its_own() {
    use crate::install::plan::LoaderPlan;
    use crate::launch::legacy::{
        FORGE_1_7_TWEAKER, FORGE_SORT_TWEAKER_CLASS, LegacyTweaker, legacy_tweaker,
    };
    use crate::loader::LoaderKind;
    let mut forge = plan(V1_6_4, "1.6.4", MetaOs::Windows, "x86_64");
    crate::launch::service::LAUNCHWRAPPER_MAIN_CLASS.clone_into(&mut forge.main_class);
    forge.loader = Some(LoaderPlan {
        kind: LoaderKind::Forge,
        version: "10.12.0.967".to_owned(),
        manifest_sha1: Sha1::parse("0123456789abcdef0123456789abcdef01234567").unwrap(),
        profile_id: "1.7.2-Forge10.12.0.967".to_owned(),
        game_main_class: "net.minecraft.client.main.Main".to_owned(),
        provided: Vec::new(),
    });
    forge
        .game_arguments
        .extend(["--tweakClass".to_owned(), FORGE_1_7_TWEAKER.to_owned()]);
    let mut wrapper = forge.libraries[0].clone();
    wrapper.provenance = Some("net.minecraft:launchwrapper:1.12".to_owned());
    forge.libraries.push(wrapper);
    assert_eq!(legacy_tweaker(&forge), Some(LegacyTweaker::ForgeSort));
    // Forge 1.6.3 and 1.6.4 run LaunchWrapper 1.8, which takes several tweakers;
    // 1.6.1 and 1.6.2 run 1.3, which takes one.
    let mut wrapper_1_8 = forge.clone();
    wrapper_1_8.libraries.last_mut().unwrap().provenance =
        Some("net.minecraft:launchwrapper:1.8".to_owned());
    assert_eq!(legacy_tweaker(&wrapper_1_8), Some(LegacyTweaker::ForgeSort));
    let mut wrapper_1_3 = forge.clone();
    wrapper_1_3.libraries.last_mut().unwrap().provenance =
        Some("net.minecraft:launchwrapper:1.3".to_owned());
    assert_eq!(legacy_tweaker(&wrapper_1_3), None);

    // Forge from 1.8, another loader, or a second tweaker: left as they are.
    let mut later = forge.clone();
    let named = later
        .game_arguments
        .iter()
        .position(|a| a == FORGE_1_7_TWEAKER)
        .unwrap();
    later.game_arguments[named] = "net.minecraftforge.fml.common.launcher.FMLTweaker".to_owned();
    assert_eq!(legacy_tweaker(&later), None);
    let mut other = forge.clone();
    other.loader.as_mut().unwrap().kind = LoaderKind::Cleanroom;
    assert_eq!(legacy_tweaker(&other), None);
    let mut two = forge.clone();
    two.game_arguments
        .extend(["--tweakClass".to_owned(), "x.Tweaker".to_owned()]);
    assert_eq!(legacy_tweaker(&two), None);
    let mut modern = forge.clone();
    modern.main_class = "cpw.mods.bootstraplauncher.BootstrapLauncher".to_owned();
    assert_eq!(legacy_tweaker(&modern), None);

    let jar = root()
        .path()
        .join("shared")
        .join("launcher")
        .join("legacy-tweaker-0.jar");
    let c = compile_with(&forge, &identity(), Some(&jar));
    let jar_text = jar.to_str().unwrap();
    assert!(c.jvm_args.iter().any(|a| a.ends_with(jar_text)));
    let tweakers: Vec<&str> = c
        .game_args
        .windows(2)
        .filter(|pair| pair[0] == "--tweakClass")
        .map(|pair| pair[1].as_str())
        .collect();
    assert_eq!(tweakers, [FORGE_1_7_TWEAKER, FORGE_SORT_TWEAKER_CLASS]);
}

#[test]
fn a_world_probe_gives_its_seconds_only_with_the_probe_and_in_bounds() {
    let p = plan(V1_21_1, "1.21.1", MetaOs::Linux, "x86_64");
    let root = root();
    let dir = PathBuf::from("/tmp/g");
    let probe = PathBuf::from("/tmp/g/runs/r1/probe");
    let id = identity();
    let inputs = |probe, probe_world: Option<(u32, bool)>| LaunchInputs {
        plan: &p,
        root: &root,
        game_dir: &dir,
        game_assets: &dir,
        natives_dir: &dir,
        max_heap_mib: 2048,
        resolution: Resolution::default(),
        identity: &id,
        launcher_version: "0.1.0",
        extra_jvm_args: &[],
        java_major: 8,
        extra_game_args: &[],
        fullscreen: false,
        compat_jvm: &[],
        closed_servers: None,
        low_writes: None,
        labymod_guard: None,
        skins_agent: None,
        retina_off: false,
        frames_agent: None,
        skins_api: None,
        legacy_tweaker: None,
        probe,
        probe_world: probe_world.map(|(seconds, from_menu)| ProbeWorld { seconds, from_menu }),
        touch: None,
        guard: None,
        parental: None,
        chat_guard: None,
        skins_off: false,
        skins_share: None,
        skins_menu: None,
        trust_store: None,
    };
    let world = |c: &CompiledLaunch| {
        c.jvm_args
            .iter()
            .filter(|a| a.starts_with("-Dfenekskins.probe.") || a.starts_with("-Dfml."))
            .cloned()
            .collect::<Vec<_>>()
    };
    let with = compile(&inputs(Some(probe.as_path()), Some((120, false)))).unwrap();
    assert_eq!(world(&with), ["-Dfenekskins.probe.world=120"]);
    assert!(
        with.jvm_args
            .contains(&"-Dfenekskins.probe=/tmp/g/runs/r1/probe".to_owned())
    );
    // Before 1.20 the mod opens the copy, and Forge's question about missing mods is answered.
    let from_menu = compile(&inputs(Some(probe.as_path()), Some((120, true)))).unwrap();
    assert_eq!(
        world(&from_menu),
        [
            "-Dfenekskins.probe.world=120",
            "-Dfenekskins.probe.open=launcher-culprit-search",
            "-Dfml.queryResult=confirm"
        ]
    );
    for (probe, play) in [
        (None, Some((120, true))),
        (Some(probe.as_path()), None),
        (Some(probe.as_path()), Some((5, true))),
        (Some(probe.as_path()), Some((100_000, true))),
    ] {
        assert!(world(&compile(&inputs(probe, play)).unwrap()).is_empty());
    }
}

#[test]
fn the_parental_files_reach_the_mod_only_when_given() {
    let p = plan(V1_21_1, "1.21.1", MetaOs::Linux, "x86_64");
    let root = root();
    let dir = PathBuf::from("/tmp/g");
    let parental = PathBuf::from("/tmp/g/runs/r1/parental");
    let chat = PathBuf::from("/tmp/g/runs/r1/chat-guard");
    let id = identity();
    let inputs = |parental, chat_guard, skins_off| LaunchInputs {
        plan: &p,
        root: &root,
        game_dir: &dir,
        game_assets: &dir,
        natives_dir: &dir,
        max_heap_mib: 2048,
        resolution: Resolution::default(),
        identity: &id,
        launcher_version: "0.1.0",
        extra_jvm_args: &[],
        java_major: 8,
        extra_game_args: &[],
        fullscreen: false,
        compat_jvm: &[],
        closed_servers: None,
        low_writes: None,
        labymod_guard: None,
        skins_agent: None,
        retina_off: false,
        frames_agent: None,
        skins_api: None,
        legacy_tweaker: None,
        probe: None,
        probe_world: None,
        touch: None,
        guard: None,
        parental,
        chat_guard,
        skins_off,
        skins_share: None,
        skins_menu: None,
        trust_store: None,
    };
    let both = compile(&inputs(
        Some(parental.as_path()),
        Some(chat.as_path()),
        true,
    ))
    .unwrap();
    for arg in [
        "-Dfenekskins.parental=/tmp/g/runs/r1/parental",
        "-Dfenekskins.chatguard=/tmp/g/runs/r1/chat-guard",
        "-Dfenekskins.skins=off",
    ] {
        assert!(both.jvm_args.contains(&arg.to_owned()), "{arg}");
    }
    let chat_only = compile(&inputs(None, Some(chat.as_path()), false)).unwrap();
    assert!(
        !chat_only
            .jvm_args
            .iter()
            .any(|a| a.contains("fenekskins.parental"))
    );
    assert!(
        !chat_only
            .jvm_args
            .iter()
            .any(|a| a.contains("fenekskins.skins"))
    );
    let none = compile(&inputs(None, None, true)).unwrap();
    assert!(!none.jvm_args.iter().any(|a| a.contains("fenekskins")));
}

#[test]
fn the_closed_servers_agent_comes_before_the_players_options() {
    let p = plan(V1_21_1, "1.21.1", MetaOs::Linux, "x86_64");
    let root = root();
    let dir = PathBuf::from("/tmp/g");
    let id = identity();
    let option = "-javaagent:/tmp/g/shared/launcher/compat-agent-ab.jar=servers=/tmp/g/runs/r1/closed-servers";
    let players = ["-Xss2m".to_owned()];
    let low = "-javaagent:/tmp/g/shared/launcher/compat-agent-ab.jar=low";
    let inputs = |closed_servers, low_writes| LaunchInputs {
        plan: &p,
        root: &root,
        game_dir: &dir,
        game_assets: &dir,
        natives_dir: &dir,
        max_heap_mib: 2048,
        resolution: Resolution::default(),
        identity: &id,
        launcher_version: "0.1.0",
        extra_jvm_args: &players,
        java_major: 8,
        extra_game_args: &[],
        fullscreen: false,
        compat_jvm: &[],
        closed_servers,
        low_writes,
        labymod_guard: None,
        skins_agent: None,
        retina_off: false,
        frames_agent: None,
        skins_api: None,
        legacy_tweaker: None,
        probe: None,
        probe_world: None,
        touch: None,
        guard: None,
        parental: None,
        chat_guard: None,
        skins_off: false,
        skins_share: None,
        skins_menu: None,
        trust_store: None,
    };
    let with = compile(&inputs(Some(option), Some(low))).unwrap();
    let at = |arg: &str| with.jvm_args.iter().position(|a| a == arg);
    assert_eq!(
        with.jvm_args
            .iter()
            .filter(|a| a.contains("servers="))
            .count(),
        1
    );
    assert!(at(option).unwrap() < at("-Xss2m").unwrap());
    // Java's write check at Low integrity, also before the player's options.
    assert!(at(low).unwrap() < at("-Xss2m").unwrap());
    let without = compile(&inputs(None, None)).unwrap();
    assert!(!without.jvm_args.iter().any(|a| a.contains("servers=")));
    assert!(!without.jvm_args.iter().any(|a| a.ends_with("=low")));
}

fn labymod_inputs<'a>(
    plan: &'a GamePlan,
    root: &'a DataRoot,
    game_dir: &'a Path,
    identity: &'a LaunchIdentity,
    guard: Option<&'a str>,
    compat: &'a [String],
) -> LaunchInputs<'a> {
    LaunchInputs {
        plan,
        root,
        game_dir,
        game_assets: game_dir,
        natives_dir: game_dir,
        max_heap_mib: 4096,
        resolution: Resolution {
            width: 1280,
            height: 720,
        },
        identity,
        launcher_version: "0.1.0",
        extra_jvm_args: &[],
        java_major: 8,
        extra_game_args: &[],
        fullscreen: false,
        compat_jvm: compat,
        closed_servers: Some("-javaagent:/agent.jar=servers=/closed"),
        low_writes: None,
        labymod_guard: guard,
        skins_agent: None,
        retina_off: false,
        frames_agent: None,
        skins_api: None,
        legacy_tweaker: None,
        probe: None,
        probe_world: None,
        touch: None,
        guard: None,
        parental: None,
        chat_guard: None,
        skins_off: false,
        skins_share: None,
        skins_menu: None,
        trust_store: None,
    }
}

#[test]
fn labymod_never_starts_without_its_guard_and_the_guard_comes_first() {
    let mut p = plan(V1_21_1, "1.21.1", MetaOs::Linux, "x86_64");
    p.loader = Some(crate::install::plan::LoaderPlan {
        kind: crate::loader::LoaderKind::LabyMod,
        version: "50.3".into(),
        manifest_sha1: Sha1::parse("0123456789abcdef0123456789abcdef01234567").unwrap(),
        profile_id: "1.21.1".into(),
        game_main_class: "net.minecraft.client.main.Main".into(),
        provided: Vec::new(),
    });
    let root = root();
    let game_dir = root.path().join("game");
    let id = identity();
    assert!(compile(&labymod_inputs(&p, &root, &game_dir, &id, None, &[])).is_err());

    let compat = vec!["-javaagent:/agent.jar=/opengl32.dll".to_owned()];
    let guard = "-javaagent:/agent.jar=labymod=/run/labymod-guard";
    let c = compile(&labymod_inputs(
        &p,
        &root,
        &game_dir,
        &id,
        Some(guard),
        &compat,
    ))
    .unwrap();
    let first = c
        .jvm_args
        .iter()
        .position(|a| a.starts_with("-javaagent:"))
        .unwrap();
    assert_eq!(c.jvm_args[first], guard);
    assert_eq!(
        c.jvm_args
            .iter()
            .filter(|a| a.contains("=labymod="))
            .count(),
        1
    );

    // Any other installation never gets it.
    p.loader = None;
    let c = compile(&labymod_inputs(&p, &root, &game_dir, &id, Some(guard), &[])).unwrap();
    assert!(!c.jvm_args.iter().any(|a| a.contains("=labymod=")));
}

#[test]
fn an_agent_under_a_folder_with_an_equals_sign_is_reached_from_the_game_folder() {
    // `-javaagent:` ends the jar's path at its first `=`.
    let (game, agent) = if cfg!(windows) {
        (r"C:\a=b\instances\x\game", r"C:\a=b\shared\agent.jar")
    } else {
        ("/home/a=b/instances/x/game", "/home/a=b/shared/agent.jar")
    };
    let path = agent_path(Path::new(agent), Path::new(game)).unwrap();
    assert!(!path.contains('='), "{path}");
    assert_eq!(
        PathBuf::from(game)
            .join(&path)
            .components()
            .filter(|c| *c == std::path::Component::ParentDir)
            .count(),
        3
    );
    // Without one, the path stays as it is.
    let plain = if cfg!(windows) {
        r"C:\d\agent.jar"
    } else {
        "/d/agent.jar"
    };
    assert_eq!(
        agent_path(Path::new(plain), Path::new(game)).unwrap(),
        plain
    );
    // An `=` below the shared part has no way around it.
    let below = if cfg!(windows) {
        r"C:\a=b\x=y\agent.jar"
    } else {
        "/home/a=b/x=y/agent.jar"
    };
    assert!(agent_path(Path::new(below), Path::new(game)).is_err());
}
