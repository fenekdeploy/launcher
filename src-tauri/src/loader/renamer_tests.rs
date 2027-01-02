use super::super::classfile::Class;
use super::super::pool::{self, Constant, Pool};
use super::*;

/// Compares with the jar the loader's own tool made: `RENAMER_STEP` names a file with
/// the tool, the jar to compare with and the arguments, one on each line.
#[test]
#[ignore = "needs the files of a real installation"]
#[allow(clippy::print_stdout)] // the evidence of a run by hand
fn makes_the_same_jar_as_the_loaders_tool() {
    let step = std::fs::read_to_string(std::env::var("RENAMER_STEP").unwrap()).unwrap();
    let mut lines = step.lines().map(str::to_owned);
    let (tool, theirs) = (lines.next().unwrap(), lines.next().unwrap());
    let args: Vec<_> = lines.collect();
    let job = job(&tool, &args).expect("a step of ours");
    let began = std::time::Instant::now();
    let made = build(&job, &CancelToken::new()).unwrap().unwrap();
    println!("{tool}: {:?}", began.elapsed());
    let same = made == std::fs::read(&theirs).unwrap();
    if !same {
        std::fs::write(format!("{theirs}.ours"), &made).unwrap();
    }
    assert!(same, "another jar");
}

const OLD: &str = "net.minecraftforge:ForgeAutoRenamingTool:0.1.22:all";
const NEW: &str = "net.neoforged:AutoRenamingTool:2.0.11:all";

fn args(text: &str) -> Vec<String> {
    text.split(' ').map(str::to_owned).collect()
}

#[test]
fn knows_the_steps_it_can_do() {
    let files = "--input /m/c.jar --output /m/o.jar --names /m/n.txt";
    let all = args(&format!(
        "{files} --ann-fix --ids-fix --src-fix --record-fix --strip-sigs --reverse"
    ));
    assert!(job(OLD, &args(files)).is_some());
    assert!(job(NEW, &all).is_some_and(|job| job.reverse && job.way.unsigned));
    for tool in [
        "0.1.17:all",
        "0.1.25:all",
        "1.0.2:all",
        "1.0.5:all",
        "1.0.6",
    ] {
        let tool = format!("net.minecraftforge:ForgeAutoRenamingTool:{tool}");
        assert!(job(&tool, &all).is_some(), "{tool}");
    }
    for tool in ["1.0.12", "1.0.13", "2.0.3", "2.0.4"] {
        let tool = format!("net.neoforged:AutoRenamingTool:{tool}:all");
        assert!(job(&tool, &all).is_some(), "{tool}");
    }
    for other in [
        "net.minecraftforge:ForgeAutoRenamingTool:0.1.24:all",
        "net.minecraftforge:installertools:1.3.0",
        "",
    ] {
        assert_eq!(job(other, &all), None, "{other}");
    }
    for wrong in [
        "--input /m/c.jar --output /m/o.jar",
        "--input /m/c.jar --output /m/o.jar --names",
        "--input /m/c.jar --output /m/o.jar --names /m/n.txt --lib /m/l.jar",
        "--input /m/c.jar --output /m/o.jar --names /m/n.txt --names /m/n.txt",
        "--input /m/c.jar --output /m/o.jar --names /m/n.txt --src-fix --src-fix",
        "--input /m/c.jar --output /m/o.jar --names /m/n.txt --ids-fix SNOWMEN",
    ] {
        assert_eq!(job(OLD, &args(wrong)), None, "{wrong}");
    }
}

#[test]
fn writes_only_among_the_loaders_files() {
    let dir = tempfile::tempdir().unwrap();
    let step = args("--input /m/c.jar --output /etc/o.jar --names /m/n.txt");
    let cancel = CancelToken::new();
    assert_eq!(run(OLD, &step, dir.path(), &cancel), Outcome::NotOurs);
}

fn u16s(values: &[u16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}

fn attribute(pool: &mut Pool, name: &str, bytes: &[u8]) -> Vec<u8> {
    let mut out = pool.utf8(name.as_bytes()).to_be_bytes().to_vec();
    out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    out.extend_from_slice(bytes);
    out
}

/// A class `name` with a field `a` of its own type, and `la a(la, String)`, which
/// returns that field of its first argument.
fn class(name: &str, parent: &str) -> Vec<u8> {
    let mut pool = Pool::new();
    let kind = format!("L{name};");
    let method = format!("({kind}Ljava/lang/String;){kind}");
    let head = [
        0x21,
        pool.class(name.as_bytes()),
        pool.class(parent.as_bytes()),
        0,
    ];
    let (short, text) = (pool.utf8(b"a"), pool.utf8(kind.as_bytes()));
    let field = u16s(&[1, 2, short, text, 0, 1]);
    // aload 1, getfield, ifnull to the end, ldc_w, pop, aload_1, areturn.
    let member = pool.member(pool::FIELD, name.as_bytes(), b"a", kind.as_bytes());
    let constant = pool.constant(&Constant::Class(name.as_bytes().to_vec()));
    let mut code = u16s(&[2, 3, 0, 14]);
    code.extend_from_slice(&[0x19, 1, 0xb4]);
    code.extend_from_slice(&member.to_be_bytes());
    code.extend_from_slice(&[0xc6, 0, 7, 0x13]);
    code.extend_from_slice(&constant.to_be_bytes());
    code.extend_from_slice(&[0x57, 0x2b, 0xb0]);
    code.extend_from_slice(&u16s(&[0, 3]));
    let frames = attribute(&mut pool, "StackMapTable", &[0, 1, 12]);
    let snowman = pool.utf8("\u{2603}".as_bytes());
    let string = pool.utf8(b"Ljava/lang/String;");
    let table = u16s(&[2, 0, 14, snowman, text, 1, 0, 14, snowman, string, 2]);
    let variables = attribute(&mut pool, "LocalVariableTable", &table);
    let lines = attribute(&mut pool, "LineNumberTable", &u16s(&[2, 0, 7, 12, 8]));
    for own in [lines, variables, frames] {
        code.extend_from_slice(&own);
    }
    let code = attribute(&mut pool, "Code", &code);
    let descriptor = pool.utf8(method.as_bytes());
    let method = u16s(&[1, short, descriptor, 1]);

    let mut out = vec![0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 61];
    out.extend_from_slice(&(pool.count as u16).to_be_bytes());
    out.extend_from_slice(&pool.bytes);
    out.extend_from_slice(&u16s(&head));
    out.extend_from_slice(&field);
    out.extend_from_slice(&method);
    out.extend_from_slice(&code);
    out.extend_from_slice(&[0, 0]);
    out
}

const TABLE: &str = "tsrg2 left right
la net/game/Parent
\ta net/game/none
\ta (Lla;Ljava/lang/String;)Lla; find
\t\t0 o first
lb net/game/Child
\ta child
";

#[test]
fn renames_a_class_and_what_it_holds() {
    let parent = class("la", "java/lang/Object");
    let child = class("lb", "la");
    let mapping = Mapping::read(TABLE, false).unwrap();
    let classes = [&parent, &child].map(|c| Some(Cow::Borrowed(c.as_slice())));
    let names = Names::new(mapping, classes.into_iter(), Habits::default()).unwrap();
    let text = "--input a --output b --names c --ann-fix --ids-fix --src-fix --record-fix";
    let job = job(OLD, &args(text)).unwrap();
    let mut lines = Vec::new();
    let mut data = parent;
    for work in &passes(&job.way, &names) {
        if let Written::Class(new) = rewrite(&data, work, &mut lines).unwrap() {
            data = new;
        }
    }
    let renamed = Class::read(&data).unwrap();
    assert_eq!(renamed.name().unwrap(), b"net/game/Parent");
    let [fields, methods] = renamed.members().unwrap();
    assert_eq!(fields[0].name, b"net/game/none");
    assert_eq!(fields[0].descriptor, b"Lnet/game/Parent;");
    assert_eq!(methods[0].name, b"find");
    let holds = |text: &str| {
        let text = text.as_bytes();
        data.windows(text.len()).any(|part| part == text)
    };
    // The parameter the file names, the one it does not, and the source file.
    assert!(holds("first") && holds("lvt_2_1_") && holds("Parent.java"));
    // A method that a class has from its parent goes by the parent's name.
    assert_eq!(
        names.method(b"lb", b"a", b"(Lla;Ljava/lang/String;)Lla;"),
        Some(b"find".to_vec())
    );
    assert_eq!(names.method(b"lb", b"a", b"()V"), None);
}

#[test]
fn a_damaged_class_is_refused_not_guessed_at() {
    let whole = class("la", "java/lang/Object");
    let mapping = || Mapping::read(TABLE, false).unwrap();
    let text = "--input a --output b --names c --ann-fix --ids-fix --src-fix --record-fix";
    let mut read = 0;
    let mut check = |bytes: &[u8]| {
        for tool in [OLD, NEW] {
            let job = job(tool, &args(text)).unwrap();
            let classes = std::iter::once(Some(Cow::Borrowed(bytes)));
            let Some(names) = Names::new(mapping(), classes, job.way.version.habits) else {
                continue;
            };
            let mut data = bytes.to_vec();
            for work in &passes(&job.way, &names) {
                match rewrite(&data, work, &mut Vec::new()) {
                    Some(Written::Class(new)) => data = new,
                    Some(Written::Same) => {}
                    None => return,
                }
            }
            read += 1;
        }
    };
    check(&whole);
    for at in 0..whole.len() {
        check(&whole[..at]);
        for value in [0, 1, 7, 0x40, 0x7f, 0xaa, 0xc4, 0xff] {
            let mut junk = whole.clone();
            junk[at] = value;
            check(&junk);
        }
    }
    assert!(read > 2);
}

#[test]
fn reads_the_three_forms_of_names() {
    let find = "(Lla;Ljava/lang/String;)Lla;";
    let child = class("la", "java/lang/Object");
    let older = "la net/game/Parent\n\ta (Lla;Ljava/lang/String;)Lla; find\n";
    let reversed = "# a comment\nnet.game.Parent -> la:\n    int[] count -> c\n    \
                    12:15:net.game.Parent find(net.game.Parent,java.lang.String) -> a\n";
    for (text, reverse) in [(TABLE, false), (older, false), (reversed, true)] {
        let mapping = Mapping::read(text, reverse).unwrap();
        let classes = std::iter::once(Some(Cow::Borrowed(child.as_slice())));
        let names = Names::new(mapping, classes, Habits::default()).unwrap();
        assert_eq!(&*names.type_name(b"la$1"), b"net/game/Parent$1");
        let method = names.method(b"la", b"a", find.as_bytes());
        assert_eq!(method, Some(b"find".to_vec()), "{text}");
        let signature = b"<T:Ljava/lang/Object;:Lla;>Ljava/util/Map<TT;+[Lla<*>.b;>;";
        let new = names.signature(signature, false).unwrap();
        assert_eq!(
            String::from_utf8(new).unwrap(),
            "<T:Ljava/lang/Object;:Lnet/game/Parent;>Ljava/util/Map<TT;+[Lnet/game/Parent<*>.b;>;"
        );
        for junk in ["", "L", "Lla", "Lla<", "<T:", "[", "Lla;Q", "TT"] {
            assert_eq!(names.signature(junk.as_bytes(), true), None, "{junk}");
        }
    }
    for junk in [
        "",
        "#",
        "tsrg2 left",
        "tsrg2 left right\n\ta b",
        "tsrg2 left right\na b c",
        "v1\tleft\tright",
        "PK: a b",
        "a.b -> c:\n    word",
        "a.b -> c:\n    nothing d -> e",
        "    int a -> b",
        "\t",
    ] {
        assert!(Mapping::read(junk, false).is_none(), "{junk}");
    }
}

#[test]
fn joins_names_from_two_files() {
    let mut mapping = Mapping::read(TABLE, false).unwrap();
    let more = "tsrg2 left right\nla la\n\ta other\n\ta (Lla;Ljava/lang/String;)Lla; a\n\
                \t\t0 o ignored\n\t\t1 o second\nlc net/game/Third\n";
    mapping.merge(Mapping::read(more, false).unwrap());
    let child = class("la", "java/lang/Object");
    let classes = std::iter::once(Some(Cow::Borrowed(child.as_slice())));
    let names = Names::new(mapping, classes, Habits::default()).unwrap();
    // What both name keeps the first file's name.
    assert_eq!(&*names.type_name(b"la"), b"net/game/Parent");
    assert_eq!(&*names.type_name(b"lc"), b"net/game/Third");
    let find = b"(Lla;Ljava/lang/String;)Lla;";
    assert_eq!(names.method(b"la", b"a", find), Some(b"find".to_vec()));
}

#[test]
fn what_a_class_or_a_jar_cannot_hold_is_refused() {
    let long = vec![b'a'; usize::from(u16::MAX) + 1];
    let mut pool = Pool::new();
    pool.utf8(&long[1..]);
    assert_eq!(pool.sound_count(), Some(2));
    pool.utf8(&long);
    assert_eq!(pool.sound_count(), None);

    let mut jar = Jar::new(false);
    let name = String::from_utf8(long).unwrap();
    assert!(jar.add(&name, b"", DosTime::FOLDER).is_err());
    assert!(jar.add(&name[1..], b"", DosTime::FOLDER).is_ok());
    assert!(jar.room(1, 0).is_ok() && jar.room(usize::from(u16::MAX), 0).is_err());

    // A long number in the last place, which has room for one constant alone.
    for (count, sound) in [(2, false), (3, true)] {
        let mut class = vec![0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 65, 0, count, 5];
        class.extend_from_slice(&[0; 64]);
        assert_eq!(Class::read(&class).is_some(), sound, "{count}");
    }
}

#[test]
fn a_type_of_countless_arrays_is_no_type() {
    let line = |arrays: usize| format!("a.B -> c:\n    int{} d -> e\n", "[]".repeat(arrays));
    for (arrays, sound) in [(1, true), (255, true), (256, false), (300_000, false)] {
        assert_eq!(
            super::super::names::Mapping::read(&line(arrays), false).is_some(),
            sound,
            "{arrays}"
        );
    }
}

/// Each line of `PLAIN_NAMES`: `Mojang's file|what Forge's tool made of it`.
#[test]
#[ignore = "needs Mojang's names and the files of the loader's own tool"]
fn makes_the_same_plain_names_as_the_loaders_tool() {
    let list = std::fs::read_to_string(std::env::var("PLAIN_NAMES").unwrap()).unwrap();
    for line in list.lines() {
        let (mojang, theirs) = line.split_once('|').unwrap();
        let made = Mapping::open(Path::new(mojang), false).unwrap().plain();
        let same = made.unwrap() == std::fs::read_to_string(theirs).unwrap();
        assert!(same, "{theirs}");
    }
}

#[test]
fn plain_names_lose_comments_and_types_and_come_in_order() {
    let mojang = "# {\"fileName\":\"B.java\",\"id\":\"sourceFile\"}\n\
         a.B -> x:\n\
         # a comment\n\
         \x20   int second -> b\n\
         \x20   a.C[] first -> a\n\
         \x20   12:15:void run(a.C,int) -> c\n\
         \x20   16:16:void <init>() -> <init>\n\
         a.A -> y:\n";
    let made = Mapping::read(mojang, false).unwrap().plain().unwrap();
    assert_eq!(
        made,
        "a/A y\na/B x\n\tfirst a\n\tsecond b\n\t<init> ()V <init>\n\trun (La/C;I)V c\n"
    );
}
