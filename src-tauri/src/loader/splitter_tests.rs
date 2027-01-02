use std::io::{Cursor, Read as _, Write as _};

use super::*;

/// Every step in `SPLITTER_STEPS`, one a line: `tool|their slim jar|their extra
/// jar|arguments split by |`. Both jars this makes are the ones the loader's own Java tool made.
#[test]
#[ignore = "needs the jars of loaders' own tools"]
#[allow(clippy::print_stdout)] // the evidence of a run by hand
fn makes_the_same_jars_as_the_loaders_tool() {
    let list = std::fs::read_to_string(std::env::var("SPLITTER_STEPS").unwrap()).unwrap();
    let mut wrong = 0;
    for line in list.lines() {
        let mut parts = line.split('|').map(str::to_owned);
        let (tool, slim, extra) = (
            parts.next().unwrap(),
            parts.next().unwrap(),
            parts.next().unwrap(),
        );
        let args: Vec<_> = parts.collect();
        let began = std::time::Instant::now();
        let job = job(&tool, &args).expect("a step of ours");
        let made = split(&job, &CancelToken::new()).unwrap().unwrap();
        let took = began.elapsed().as_millis();
        let same = made == [slim, extra].map(|theirs| std::fs::read(theirs).unwrap());
        println!("{same} {tool} {took} ms {}", job.names.display());
        wrong += usize::from(!same);
    }
    assert_eq!(wrong, 0);
}

const TOOL: &str = "net.minecraftforge:jarsplitter:1.1.4";

fn args(text: &str) -> Vec<String> {
    text.split(' ').map(str::to_owned).collect()
}

#[test]
fn knows_the_steps_it_can_do() {
    let all = "--input /m/c.jar --slim /m/s.jar --extra /m/e.jar --srg /m/n.txt";
    assert!(job(TOOL, &args(all)).is_some_and(|job| job.time == DosTime::FORGE));
    // An older one dates every file 1970.
    let old = job("net.minecraftforge:jarsplitter:1.1.0", &args(all));
    assert!(old.is_some_and(|job| job.time == DosTime::EPOCH));
    for (tool, line) in [
        ("net.minecraftforge:jarsplitter:9", all.to_owned()),
        ("net.minecraftforge:binarypatcher:1.1.1", all.to_owned()),
        // The pictures in a jar of their own, a second list of names, and one missing.
        (TOOL, format!("{all} --data /m/d.jar")),
        (TOOL, format!("{all} --srg /m/n2.txt")),
        (TOOL, all.replace(" --srg /m/n.txt", "")),
        (TOOL, all.replace(" /m/n.txt", "")),
    ] {
        assert_eq!(job(tool, &args(&line)), None, "{tool} {line}");
    }
}

fn game(files: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in files {
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file(*name, options).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn files(jar: &Path) -> Vec<(String, String)> {
    let mut jar = zip::ZipArchive::new(std::fs::File::open(jar).unwrap()).unwrap();
    (0..jar.len())
        .map(|i| {
            let mut entry = jar.by_index(i).unwrap();
            let mut text = String::new();
            entry.read_to_string(&mut text).unwrap();
            (entry.name().unwrap().into_owned(), text)
        })
        .collect()
}

#[test]
fn the_named_classes_go_to_one_jar_and_the_rest_to_the_other() {
    let folder = tempfile::tempdir().unwrap();
    let at = |name: &str| folder.path().join(name);
    let list = [
        ("META-INF/MANIFEST.MF", "m"),
        ("a.class", "1"),
        ("com/library/B.class", "2"),
        ("a$b.class", "3"),
        ("a", "not a class"),
    ];
    std::fs::write(at("game.jar"), game(&list)).unwrap();
    std::fs::write(at("names.txt"), "tsrg2 left right\na x/A\na$b x/A$B\n").unwrap();
    let args: Vec<String> = [
        ("--input", "game.jar"),
        ("--slim", "m/slim.jar"),
        ("--extra", "m/extra.jar"),
        ("--srg", "names.txt"),
    ]
    .iter()
    .flat_map(|(flag, file)| [(*flag).to_owned(), at(file).display().to_string()])
    .collect();
    let run = |root: &Path, cancel: &CancelToken| run(TOOL, &args, root, cancel);

    // Never outside the folder of libraries.
    assert_eq!(run(&at("other"), &CancelToken::new()), Outcome::NotOurs);
    let cancelled = CancelToken::new();
    cancelled.cancel();
    assert_eq!(run(&at("m"), &cancelled), Outcome::Cancelled);
    assert!(!at("m").exists());

    assert_eq!(run(&at("m"), &CancelToken::new()), Outcome::Done);
    let own = |(name, text): (&str, &str)| (name.to_owned(), text.to_owned());
    assert_eq!(files(&at("m/slim.jar")), [list[1], list[3]].map(own));
    assert_eq!(
        files(&at("m/extra.jar")),
        [list[0], list[2], list[4]].map(own)
    );

    // Junk leaves the step to the loader's own tool.
    for (file, junk) in [("game.jar", "junk"), ("names.txt", "\u{0}")] {
        let kept = std::fs::read(at(file)).unwrap();
        std::fs::write(at(file), junk).unwrap();
        let outcome = run(&at("m"), &CancelToken::new());
        assert!(matches!(outcome, Outcome::Failed(_)), "{file}");
        std::fs::write(at(file), kept).unwrap();
    }
}
