use super::*;

/// Every step in `BINPATCH_STEPS`, one a line: `tool|expected jar|arguments split by |`.
/// The jar this makes is the one the loader's own Java tool made.
#[test]
#[ignore = "needs the jars of loaders' own tools"]
#[allow(clippy::print_stdout)] // the evidence of a run by hand
fn makes_the_same_jar_as_the_loaders_tools() {
    let list = std::fs::read_to_string(std::env::var("BINPATCH_STEPS").unwrap()).unwrap();
    let mut wrong = 0;
    for line in list.lines() {
        let mut parts = line.split('|');
        let (tool, expected) = (parts.next().unwrap(), parts.next().unwrap());
        let args: Vec<String> = parts.map(str::to_owned).collect();
        let began = std::time::Instant::now();
        let job = job(tool, &args).expect("a step of ours");
        let made = build(&job, &CancelToken::new()).map(Option::unwrap);
        let took = began.elapsed().as_millis();
        match made {
            Ok(made) => {
                let theirs = std::fs::read(expected).unwrap();
                let same = made == theirs;
                let first = made.iter().zip(&theirs).position(|(a, b)| a != b);
                println!(
                    "{same} {tool} {took} ms, {} of {} bytes, first other {first:?}",
                    made.len(),
                    theirs.len()
                );
                if !same {
                    std::fs::write(format!("{expected}.ours"), made).unwrap();
                    wrong += 1;
                }
            }
            Err(reason) => {
                println!("FAILED {tool}: {reason}");
                wrong += 1;
            }
        }
    }
    assert_eq!(wrong, 0);
}

fn args(text: &str) -> Vec<String> {
    text.split(' ').map(str::to_owned).collect()
}

const FORGE: &str = "net.minecraftforge:binarypatcher:1.1.1";
const NEOFORGE: &str = "net.neoforged.installertools:installertools:4.0.17:fatjar";
const ONE_STEP: &str = "net.neoforged.installertools:installertools:4.0.6:fatjar";

#[test]
fn knows_the_steps_it_can_do() {
    let old = args("--clean /m/c.jar --output /m/o.jar --apply /w/p.lzma");
    assert!(job(FORGE, &old).is_some());
    assert!(
        job(
            "net.neoforged.installertools:binarypatcher:2.1.2:fatjar",
            &old
        )
        .is_some()
    );
    // Another tool, a version that is not known, a setting that is not known or is given
    // twice, and one that is missing.
    assert_eq!(job("net.minecraftforge:jarsplitter:1.1.4", &old), None);
    assert_eq!(job("net.minecraftforge:binarypatcher:2.0.0", &old), None);
    assert_eq!(job("org.example:binarypatcher:1.1.1", &old), None);
    // Forge's oldest builds date every file 1970, and three of them eight hours later than
    // the rest.
    for (version, time) in [
        ("1.0.4", None),
        ("1.0.5", Some(DosTime::EPOCH)),
        ("1.0.6", Some(DosTime::FORGE_1_0_6)),
        ("1.0.7", Some(DosTime::FORGE)),
        ("1.0.12", Some(DosTime::FORGE)),
        ("1.1.1", Some(DosTime::FORGE)),
    ] {
        let job = job(&format!("net.minecraftforge:binarypatcher:{version}"), &old);
        let made = job.map(|job| match job.form {
            Form::Jar(form) => form.time,
            Form::Bundle(form) => form.created,
        });
        assert_eq!(made, time, "{version}");
    }
    assert_eq!(job("net.minecraftforge:binarypatcher", &old), None);
    for more in [
        "--legacy",
        "--pack200",
        "--prefix x",
        "--output /m/x.jar",
        "--marker",
        "x",
    ] {
        let mut args = old.clone();
        args.extend(more.split(' ').map(str::to_owned));
        assert_eq!(job(FORGE, &args), None, "{more}");
    }
    assert_eq!(job(FORGE, &old[..4]), None);

    let new = "--task PROCESS_MINECRAFT_JAR --no-mod-manifest --input /m/c.jar --output /m/o.jar \
               --extract-libraries-to /w/libraries/ --apply-patches /w/p.lzma";
    assert!(job(NEOFORGE, &args(new)).is_some());
    // This version renames nothing; an earlier one always renames too, and says so.
    assert_eq!(
        job(NEOFORGE, &args(&format!("{new} --input-mappings /m/x.txt"))),
        None
    );
    assert_eq!(
        job(NEOFORGE, &args(&new.replace(" --no-mod-manifest", ""))),
        None
    );
    assert_eq!(
        job(
            NEOFORGE,
            &args(&new.replace("PROCESS_MINECRAFT_JAR", "MCP_DATA"))
        ),
        None
    );
    let both = "--task PROCESS_MINECRAFT_JAR --input /m/c.jar --output /m/o.jar \
                --extract-libraries-to /w/libraries/ --apply-patches /w/p.lzma \
                --input-mappings /m/x.txt --neoform-data /m/n.tsrg.lzma";
    assert!(job(ONE_STEP, &args(both)).is_some());
    assert_eq!(job(NEOFORGE, &args(both)), None);
    for (from, to) in [
        (" --input-mappings /m/x.txt", ""),
        (" --neoform-data /m/n.tsrg.lzma", ""),
        ("n.tsrg.lzma", "n.zip"),
        ("--input ", "--no-mod-manifest --input "),
    ] {
        assert_eq!(job(ONE_STEP, &args(&both.replace(from, to))), None, "{to}");
    }
}

#[test]
fn writes_only_inside_the_shared_folder() {
    let dir = tempfile::tempdir().unwrap();
    let outside = dir.path().join("outside.jar");
    let args = args(&format!(
        "--clean /none --output {} --apply /none",
        outside.display()
    ));
    let root = dir.path().join("maven");
    assert_eq!(
        run(FORGE, &args, &root, &CancelToken::new()),
        Outcome::NotOurs
    );
    assert!(!outside.exists());
}

fn game(files: &[(&str, &[u8])]) -> (tempfile::TempDir, Game) {
    let dir = tempfile::tempdir().unwrap();
    let mut jar = Jar::new(false);
    for (name, data) in files {
        jar.add(name, data, DosTime::FORGE).unwrap();
    }
    std::fs::write(dir.path().join("game.jar"), jar.finish().unwrap()).unwrap();
    let file = std::fs::File::open(dir.path().join("game.jar")).unwrap();
    let file: Box<dyn Source> = Box::new(std::io::BufReader::new(file));
    let game = zip::ZipArchive::new(file).unwrap();
    (dir, game)
}

/// A change that copies the first `keep` bytes and adds `more`.
fn delta(keep: u8, more: &[u8]) -> Vec<u8> {
    let mut out = vec![0xd1, 0xff, 0xd1, 0xff, 4];
    if keep > 0 {
        out.extend_from_slice(&[249, 0, 0, keep]);
    }
    out.push(more.len() as u8);
    out.extend_from_slice(more);
    out.push(0);
    out
}

fn patch(class: &str, clean: Option<&[u8]>, change: &[u8]) -> Vec<u8> {
    let mut out = vec![1];
    for _ in 0..2 {
        out.extend_from_slice(&(class.len() as u16).to_be_bytes());
        out.extend_from_slice(class.as_bytes());
    }
    out.push(u8::from(clean.is_some()));
    if let Some(clean) = clean {
        out.extend_from_slice(&adler32(clean).to_be_bytes());
    }
    out.extend_from_slice(&(change.len() as u32).to_be_bytes());
    out.extend_from_slice(change);
    out
}

fn entries(jar: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut zip = zip::ZipArchive::new(Cursor::new(jar)).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut entry = zip.by_index(i).unwrap();
            let name = entry.name().unwrap().into_owned();
            (name, read(&mut entry).unwrap())
        })
        .collect()
}

fn form() -> JarForm {
    JarForm {
        data: true,
        unpatched: true,
        store: true,
        marker: Some(".mark".into()),
        hashed: false,
        time: DosTime::FORGE,
        unsigned: true,
        listed: false,
    }
}

fn changes(patches: &[Vec<u8>]) -> Vec<u8> {
    let mut jar = Jar::new(false);
    for (i, patch) in patches.iter().enumerate() {
        jar.add(&format!("{i}.binpatch"), patch, DosTime::FORGE)
            .unwrap();
    }
    jar.finish().unwrap()
}

#[test]
fn changes_adds_and_removes_classes() {
    let signed =
        b"Manifest-Version: 1.0\nMain-Class: a.B\n\nName: a/B.class\nSHA-256-Digest: xx\n yy\n\n";
    let (_dir, mut game) = game(&[
        ("META-INF/MANIFEST.MF", signed),
        ("META-INF/MOJANG.SF", b"x"),
        ("a/B.class", b"clean"),
        ("a/Gone.class", b"gone"),
        ("a/Same.class", b"same"),
    ]);
    let patches = changes(&[
        patch("a/B", Some(b"clean"), &delta(3, b"!")),
        patch("a/Gone", Some(b"gone"), b""),
        patch("a/New", None, &delta(0, b"new")),
    ]);
    let jar = from_jar(&patches, &mut game, &form(), &CancelToken::new())
        .unwrap()
        .unwrap();
    let expected: [(&str, &[u8]); 5] = [
        (
            "META-INF/MANIFEST.MF",
            b"Manifest-Version: 1.0\r\nMain-Class: a.B\r\n\r\n",
        ),
        ("a/B.class", b"cle!"),
        ("a/Same.class", b"same"),
        ("a/New.class", b"new"),
        (".mark", b""),
    ];
    let expected = expected.map(|(name, data)| (name.to_owned(), data.to_vec()));
    assert_eq!(entries(&jar), expected);
}

#[test]
fn refuses_another_game_and_junk() {
    let (_dir, mut game) = game(&[("a/B.class", b"other")]);
    let cancel = CancelToken::new();
    for patches in [
        patch("a/B", Some(b"clean"), &delta(3, b"!")),
        patch("a/B", None, &delta(0, b"new")),
        patch("a/C", Some(b"clean"), &delta(3, b"!")),
    ] {
        let made = from_jar(&changes(&[patches]), &mut game, &form(), &cancel);
        assert_eq!(made, Err(OTHER_GAME));
    }
    let good = patch("a/B", Some(b"other"), &delta(3, b"!"));
    for end in 0..good.len() {
        let made = from_jar(
            &changes(&[good[..end].to_vec()]),
            &mut game,
            &form(),
            &cancel,
        );
        assert_eq!(made, Err(DAMAGED), "{end}");
    }
    // A copy past the end, a name that leaves the jar, and no jar at all.
    for bad in [
        patch("a/B", Some(b"other"), &delta(200, b"!")),
        patch("../B", None, &delta(0, b"!")),
    ] {
        let made = from_jar(&changes(&[bad]), &mut game, &form(), &cancel);
        assert_eq!(made, Err(DAMAGED));
    }
    assert_eq!(from_jar(b"junk", &mut game, &form(), &cancel), Err(DAMAGED));
}

/// Flags, the file, the clean bytes a change is made for, and the data.
type Entry<'a> = (u8, &'a str, Option<&'a [u8]>, Vec<u8>);

/// A bundle's step that renames nothing.
fn plain() -> BundleForm {
    BundleForm {
        created: DosTime::FORGE,
        names: None,
        libraries: None,
    }
}

fn bundle(changes: &[Entry<'_>]) -> Vec<u8> {
    let mut out = BUNDLE.to_vec();
    out.extend_from_slice(&(changes.len() as u32).to_be_bytes());
    out.push(3);
    for (flags, name, clean, data) in changes {
        out.push(*flags);
        out.extend_from_slice(&(name.len() as u16).to_be_bytes());
        out.extend_from_slice(name.as_bytes());
        if let Some(clean) = clean {
            out.extend_from_slice(&adler32(clean).to_be_bytes());
        }
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(data);
    }
    out
}

#[test]
fn reads_neoforges_bundle() {
    const MAIN: &str = "net/minecraft/client/main/Main.class";
    let (_dir, mut client) = game(&[(MAIN, b"clean"), ("a/Gone.class", b"gone")]);
    let cancel = CancelToken::new();
    let good = bundle(&[
        (0x09, MAIN, Some(b"clean"), delta(3, b"!")),
        (0x11, "a/Gone.class", None, vec![]),
        (0x01, "a/New.class", None, b"new".to_vec()),
        // For the server alone.
        (0x02, "a/Server.class", None, b"no".to_vec()),
    ]);
    let jar = from_bundle(&good, &mut client, &plain(), &cancel)
        .unwrap()
        .unwrap();
    let files: Vec<_> = entries(&jar)
        .into_iter()
        .filter(|(name, _)| !name.ends_with('/'))
        .collect();
    assert_eq!(
        files,
        [
            (MAIN.to_owned(), b"cle!".to_vec()),
            ("a/New.class".to_owned(), b"new".to_vec())
        ]
    );
    for end in 0..good.len() {
        assert!(from_bundle(&good[..end], &mut client, &plain(), &cancel).is_err());
    }
    // A change whose file is not there.
    let other = bundle(&[(0x09, "a/X.class", Some(b"x"), delta(1, b"!"))]);
    assert_eq!(
        from_bundle(&other, &mut client, &plain(), &cancel),
        Err(OTHER_GAME)
    );
    // Over a server, the same bundle gives only what is for the server.
    let (_dir, mut server) = game(&[("net/minecraft/server/Main.class", b"x")]);
    let jar = from_bundle(&good, &mut server, &plain(), &cancel)
        .unwrap()
        .unwrap();
    let files = entries(&jar);
    assert!(files.contains(&("a/Server.class".to_owned(), b"no".to_vec())));
    assert!(files.iter().all(|(name, _)| name != "a/New.class"));
}

#[test]
fn opens_the_game_inside_a_servers_file() {
    let mut inner = Jar::new(false);
    inner.add("a/B.class", b"clean", DosTime::FORGE).unwrap();
    let inner = inner.finish().unwrap();
    let hash = |bytes: &[u8]| hex::encode(sha2::Sha256::digest(bytes));
    let changes = bundle(&[(0x0a, "a/B.class", Some(b"clean"), delta(3, b"!"))]);
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("maven");
    let made = |versions: &str, libraries: &str, format: &str, folder: Option<&Path>| {
        let manifest = format!("Manifest-Version: 1.0\r\nBundler-Format: {format}\r\n");
        let (_dir, mut server) = game(&[
            ("META-INF/MANIFEST.MF", manifest.as_bytes()),
            ("META-INF/versions.list", versions.as_bytes()),
            ("META-INF/libraries.list", libraries.as_bytes()),
            ("META-INF/versions/1/server-1.jar", &inner),
            ("META-INF/libraries/x/lib.jar", b"library"),
            ("META-INF/libraries/../out.jar", b"library"),
        ]);
        let form = BundleForm {
            libraries: folder.map(Path::to_owned),
            ..plain()
        };
        from_bundle(&changes, &mut server, &form, &CancelToken::new())
    };
    let version = format!("{}\t1\t1/server-1.jar", hash(&inner));
    let library = format!("{}\tx:lib:1\tx/lib.jar", hash(b"library"));
    // Another form of the file, and nowhere to put the libraries.
    let other = made(&version, &library, "2.0", Some(&folder));
    assert_eq!(other, Err(OTHER_GAME));
    assert_eq!(made(&version, &library, "1.0", None), Err(GAME));
    // Another hash, a path that is not there, two games and no list.
    for bad in [
        version.replace('\t', "0\t"),
        version.replace("1/server", "2/server"),
        format!("{version}\n{version}"),
        "server-1.jar".to_owned(),
        String::new(),
    ] {
        assert_eq!(made(&bad, &library, "1.0", Some(&folder)), Err(GAME));
    }
    for bad in [
        library.replace("lib:1\t", "lib:1\t\t"),
        library.replace("x/lib.jar", "../out.jar"),
        library.replace("x/lib.jar", "x/none.jar"),
        library.replace("x/lib.jar", "/x/lib.jar"),
        format!("0{library}"),
    ] {
        assert_eq!(made(&version, &bad, "1.0", Some(&folder)), Err(GAME));
    }
    assert!(!folder.exists() && !dir.path().join("out.jar").exists());
    // The same library twice.
    let twice = format!("{library}\n{library}");
    assert_eq!(made(&version, &twice, "1.0", Some(&folder)), Err(GAME));
    // More libraries than a server has.
    let many: Vec<String> = (0..=MAX_LIBRARIES)
        .map(|n| library.replace("x/lib.jar", &format!("many/{n}.jar")))
        .collect();
    let names: Vec<String> = (0..=MAX_LIBRARIES)
        .map(|n| format!("META-INF/libraries/many/{n}.jar"))
        .collect();
    let (list, versions) = (many.join("\n"), version.clone());
    let mut files: Vec<(&str, &[u8])> = vec![
        ("META-INF/MANIFEST.MF", b"Bundler-Format: 1.0\r\n"),
        ("META-INF/versions.list", versions.as_bytes()),
        ("META-INF/libraries.list", list.as_bytes()),
        ("META-INF/versions/1/server-1.jar", &inner),
    ];
    files.extend(names.iter().map(|name| (name.as_str(), &b"library"[..])));
    let (_dir, mut server) = game(&files);
    let opened = server_inside(&mut server, Some(&folder), &CancelToken::new());
    assert!(opened.is_err());
    // Another file by that name does not stay.
    std::fs::write(folder.join("x/lib.jar"), b"another").unwrap();

    let jar = made(&version, &library, "1.0", Some(&folder))
        .unwrap()
        .unwrap();
    assert!(entries(&jar).contains(&("a/B.class".to_owned(), b"cle!".to_vec())));
    assert_eq!(std::fs::read(folder.join("x/lib.jar")).unwrap(), b"library");
}

#[test]
fn describes_the_game_as_a_mod() {
    let toml = mod_manifest(br#"{"id":"1.21.11"}"#).unwrap();
    assert!(toml.contains("\nversion=\"1.21.11\"\n"));
    for bad in [&b""[..], b"{}", br#"{"id":1}"#, br#"{"id":"1\"\n[x]"}"#] {
        assert_eq!(mod_manifest(bad), Err(GAME));
    }
}

#[test]
fn a_cancelled_step_writes_nothing() {
    let (_dir, mut game) = game(&[("a/B.class", b"clean")]);
    let cancel = CancelToken::new();
    cancel.cancel();
    assert_eq!(
        from_jar(&changes(&[]), &mut game, &form(), &cancel),
        Ok(None)
    );
}

#[test]
fn the_server_can_hand_the_step_back() {
    let value = |v: serde_json::Value| OWN_STEP.from(&serde_json::json!({ "forgeOwnStep": v }));
    assert_eq!(value(0.into()), 0);
    assert_eq!(value(1.into()), 1);
    assert_eq!(value(2.into()), 1);
    assert_eq!(value("0".into()), 1);
}

/// Two names in one place of the map come out newest first, as `computeIfAbsent` leaves
/// them; the server's new classes have such pairs.
#[test]
fn names_in_one_place_come_newest_first() {
    let mut names = ["Aa", "x", "BB"];
    in_hash_order(&mut names);
    assert_eq!(names, ["BB", "Aa", "x"]);
}
