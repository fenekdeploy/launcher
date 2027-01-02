//! Tests of the mods catalog client and content installer.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use super::content::{self, ContentLock, LockedItem, Misfit, Target, Wanted};
use super::markdown::{self, Node};
use super::*;
use crate::loader::LoaderKind;
use crate::storage::paths::{DataRoot, InstanceId};

const PICTURE: &str = "https://files-mods.lapi.sh/i/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef.png";

fn id(n: u8) -> String {
    format!("00000000-0000-4000-8000-{n:012}")
}

fn hash(n: u8) -> String {
    format!("{n:02x}").repeat(32)
}

// ----- descriptions -----

fn kinds(nodes: &[Node], out: &mut Vec<&'static str>) {
    for node in nodes {
        out.push(node.k);
        kinds(&node.c, out);
    }
}

fn all_kinds(nodes: &[Node]) -> Vec<&'static str> {
    let mut out = Vec::new();
    kinds(nodes, &mut out);
    out
}

fn all_text(nodes: &[Node]) -> String {
    let mut out = String::new();
    for node in nodes {
        if let Some(t) = &node.text {
            out.push_str(t);
        }
        out.push_str(&all_text(&node.c));
    }
    out
}

fn hrefs(nodes: &[Node], out: &mut Vec<String>) {
    for node in nodes {
        if let Some(h) = &node.href {
            out.push(h.clone());
        }
        hrefs(&node.c, out);
    }
}

fn all_hrefs(nodes: &[Node]) -> Vec<String> {
    let mut out = Vec::new();
    hrefs(nodes, &mut out);
    out
}

fn md(text: &str) -> Vec<Node> {
    markdown::parse(text, &our_picture)
}

#[test]
fn markdown_keeps_structure_as_nodes() {
    let nodes = md("# Title\n\nSome *em* and **strong**, `code`.\n\n- one\n- two\n\n> quote");
    let k = all_kinds(&nodes);
    for want in [
        "h1", "p", "em", "strong", "code", "ul", "li", "quote", "text",
    ] {
        assert!(k.contains(&want), "{want} in {k:?}");
    }
    assert!(all_text(&nodes).contains("Some em and strong"));
}

#[test]
fn markdown_tables_have_heading_cells() {
    let nodes = md("| a | b |\n|---|---|\n| 1 | 2 |");
    let k = all_kinds(&nodes);
    assert!(k.contains(&"table") && k.contains(&"th") && k.contains(&"td"));
}

#[test]
fn markdown_never_carries_html_or_scripts() {
    let nodes = md("<script>alert(1)</script><style>body{}</style>\
         <div onclick=\"x()\">visible <b>bold</b></div>\n\n\
         <iframe src=\"https://evil.example\"></iframe>");
    let text = all_text(&nodes);
    assert!(!text.contains("alert"), "{text}");
    assert!(!text.contains("body{}"), "{text}");
    assert!(!text.contains('<'), "{text}");
    assert!(text.contains("visible"));
    assert!(all_hrefs(&nodes).is_empty());
    for k in all_kinds(&nodes) {
        assert!(!matches!(k, "script" | "style" | "div" | "iframe"));
    }
}

fn html(text: &str) -> Vec<Node> {
    markdown::parse_html(text, &our_picture)
}

#[test]
fn html_descriptions_keep_their_structure() {
    let nodes = html(&format!(
        "<h2><span style=\"font-size:14px\">Title</span></h2>\r\n\
         <p onclick=\"x()\" title=\"hidden words\">Some <strong>bold</strong>, <i>slanted</i>, \
         <a href=\"https://x.example/a?b=1&amp;c=2\">a link</a> and \
         <a href=\"javascript:alert(1)\">no link</a>.</p>\n\
         <ul>\n  <li>one\n  <li>two</li>\n</ul>\n\
         <p><img src=\"{PICTURE}\" alt=\"shot\" onerror=\"x()\"></p>\
         <table><tbody><tr><th>a<td>b</tr></tbody></table>\
         <pre>  keep\n  spaces</pre><p>&rsquo;&#8217;&#x2019;&#8238;&amp;lt; &unknown;</p>\
         <!-- a note --><div><p>in a block</p></div><code>x &lt; y</code>"
    ));
    let k = all_kinds(&nodes);
    for want in [
        "h2", "span", "p", "strong", "em", "a", "ul", "li", "img", "table", "tr", "th", "td",
        "pre", "block", "code",
    ] {
        assert!(k.contains(&want), "{want} in {k:?}");
    }
    // Items and paragraphs are siblings, not nested in each other.
    let list = nodes.iter().find(|n| n.k == "ul").unwrap();
    assert_eq!(list.c.iter().filter(|n| n.k == "li").count(), 2);
    assert!(nodes.iter().filter(|n| n.k == "p").count() >= 3);
    assert_eq!(all_hrefs(&nodes), ["https://x.example/a?b=1&c=2", PICTURE]);
    let text = all_text(&nodes);
    assert!(
        text.contains("Some bold, slanted, a link and no link."),
        "{text}"
    );
    assert!(text.contains("  keep\n  spaces"), "{text}");
    assert!(
        text.contains("\u{2019}\u{2019}\u{2019}&lt; &unknown;"),
        "{text}"
    );
    assert!(!text.contains('\u{202e}'));
    assert!(text.contains("x < y"), "{text}");
    for hidden in ["hidden words", "a note", "x()", "font-size"] {
        assert!(!text.contains(hidden), "{hidden} in {text}");
    }
    // The picture keeps its description.
    fn find<'a>(nodes: &'a [Node], k: &str) -> Option<&'a Node> {
        nodes
            .iter()
            .find_map(|n| if n.k == k { Some(n) } else { find(&n.c, k) })
    }
    assert_eq!(find(&nodes, "img").unwrap().text.as_deref(), Some("shot"));
}

#[test]
fn broken_html_is_read_safely() {
    for junk in [
        "</div></p></li>",
        "<b><i>x</b>y</i>z",
        "<p>a<p>b<div>c</p>d",
        "<a href=\"https://a.example\"><a>nested</a>",
        "<script>alert(1)",
        "<p/><br/><hr><img><img src=>",
        "<<p>>&#99999999;&#xFFFFFFF;&#0;",
    ] {
        let nodes = html(junk);
        let text = all_text(&nodes);
        assert!(!text.contains("alert"), "{junk}: {text}");
        assert!(!text.contains('\u{0}'), "{junk}");
    }
    let deep = format!("{}deep", "<div><ul><li>".repeat(5000));
    let nodes = html(&deep);
    fn depth(nodes: &[Node]) -> usize {
        nodes.iter().map(|n| 1 + depth(&n.c)).max().unwrap_or(0)
    }
    assert!(depth(&nodes) <= 26, "{}", depth(&nodes));
    assert!(all_text(&nodes).contains("deep"));
    assert!(all_kinds(&html(&"<b>a</b>".repeat(100_000))).len() <= 20_001);
}

#[test]
fn html_in_markdown_keeps_its_structure_and_the_markdown_around_it() {
    let nodes = md("<h2 align=\"center\">Hi</h2>\n\nSome *em* and <b>bold\n\nnext <i>one</i>");
    assert!(all_kinds(&nodes).contains(&"h2"));
    // An element left open ends with its paragraph.
    let paragraphs: Vec<&Node> = nodes.iter().filter(|n| n.k == "p").collect();
    assert_eq!(paragraphs.len(), 2, "{nodes:?}");
    assert!(all_text(&paragraphs[1].c).starts_with("next one"));
    assert!(all_kinds(&paragraphs[1].c).contains(&"em"));
}

#[test]
fn markdown_links_are_https_only() {
    let nodes = md(
        "[ok](https://modrinth.com/mod/x) [js](javascript:alert(1)) [plain](http://a.example) \
         [data](data:text/html,x) [creds](https://u:p@a.example) [file](file:///etc/passwd)",
    );
    assert_eq!(all_hrefs(&nodes), ["https://modrinth.com/mod/x"]);
    // A dropped link keeps its words.
    let text = all_text(&nodes);
    for word in ["js", "plain", "data", "creds", "file"] {
        assert!(text.contains(word), "{word} in {text}");
    }
}

#[test]
fn markdown_pictures_only_from_the_catalog() {
    let nodes = md(&format!(
        "![ours]({PICTURE}) ![theirs](https://cdn.modrinth.com/a.png) \
         <img src=\"{PICTURE}\" onerror=\"x()\"> <img src='https://tracker.example/p.gif'>"
    ));
    let imgs: Vec<String> = all_hrefs(&nodes);
    assert_eq!(imgs, [PICTURE, PICTURE]);
    // A foreign picture leaves its description.
    assert!(all_text(&nodes).contains("theirs"));
}

#[test]
fn markdown_is_bounded() {
    // Deep nesting does not overflow and is cut.
    let deep = format!("{}deep", "> ".repeat(5000));
    let nodes = md(&deep);
    fn depth(nodes: &[Node]) -> usize {
        nodes.iter().map(|n| 1 + depth(&n.c)).max().unwrap_or(0)
    }
    assert!(depth(&nodes) <= 26, "{}", depth(&nodes));
    assert!(all_text(&nodes).contains("deep"));
    // Much text is cut.
    let long = "word ".repeat(200_000);
    assert!(all_text(&md(&long)).chars().count() <= 256 * 1024);
    // Many nodes are cut.
    let many = "*a* ".repeat(100_000);
    assert!(all_kinds(&md(&many)).len() <= 20_001);
}

#[test]
fn markdown_drops_control_characters() {
    let text = all_text(&md("a\u{0}b\u{1b}[31mc\u{202e}"));
    assert!(!text.contains('\u{0}') && !text.contains('\u{1b}'));
}

#[test]
fn links_refuse_everything_but_plain_https() {
    assert!(markdown::link("https://example.com/a?b#c").is_some());
    for bad in [
        "http://example.com",
        "javascript:alert(1)",
        "JAVASCRIPT:alert(1)",
        "data:text/html,x",
        "https://user@example.com",
        "file:///c:/x",
        "//example.com",
        "",
    ] {
        assert!(markdown::link(bad).is_none(), "{bad}");
    }
    assert!(markdown::link(&format!("https://a.example/{}", "x".repeat(3000))).is_none());
}

#[test]
fn curseforge_detours_lead_to_the_address_they_hide() {
    assert_eq!(
        markdown::link(
            "/linkout?remoteUrl=https%253a%252f%252ffiles.minecraftforge.net%252fnet%252fminecraftforge%252fforge%252f"
        )
        .as_deref(),
        Some("https://files.minecraftforge.net/net/minecraftforge/forge/")
    );
    assert_eq!(
        markdown::link(
            "https://www.curseforge.com/linkout?remoteUrl=https%3a%2f%2fneoforged.net%2f"
        )
        .as_deref(),
        Some("https://neoforged.net/")
    );
    // What it hides must be a plain https address too, and decode cleanly.
    for bad in [
        "/linkout?remoteUrl=javascript%253aalert(1)",
        "/linkout?remoteUrl=http%253a%252f%252fexample.com",
        "/linkout?remoteUrl=https%253a%252f%252fuser%2540example.com",
        "/linkout?remoteUrl=%25%25zz",
        "/linkout?remoteUrl=%ff%fe",
        "/linkout?remoteUrl=",
        "/linkout?remoteUrl=%25252568ttps%25253a",
        "/linkout?other=https%3a%2f%2fexample.com",
        "https://evil.example/linkout?remoteUrl=https%3a%2f%2fexample.com",
    ] {
        let got = markdown::link(bad);
        assert!(
            got.is_none() || bad.starts_with("https://evil"),
            "{bad} gave {got:?}"
        );
    }
    // Another site's own linkout page is only that page.
    assert_eq!(
        markdown::link("https://evil.example/linkout?remoteUrl=https%3a%2f%2fexample.com")
            .as_deref(),
        Some("https://evil.example/linkout?remoteUrl=https%3a%2f%2fexample.com")
    );
}

// ----- checks of the catalog's answers -----

#[test]
fn identifiers_and_names_are_checked() {
    assert!(our_id(&id(1)));
    for bad in [
        "",
        "x",
        "00000000-0000-4000-8000-00000000000g",
        "../../etc/passwd",
    ] {
        assert!(!our_id(bad), "{bad}");
    }
    assert!(project_ref("sodium") && project_ref(&id(1)));
    for bad in ["", "a/b", "a?b", "a b", "..%2f", &"x".repeat(65)] {
        assert!(!project_ref(bad), "{bad}");
    }
    assert!(game_version("1.21.1") && game_version("24w14a") && game_version("26.1"));
    assert!(!game_version("1.21&loader=x") && !game_version(""));
    assert!(loader("fabric") && !loader("Fabric") && !loader("x"));
}

#[test]
fn pictures_and_files_only_from_the_catalog_host() {
    assert_eq!(our_picture(PICTURE).as_deref(), Some(PICTURE));
    for bad in [
        PICTURE.replace("files-mods.lapi.sh", "files-mods.lapi.sh.evil.example"),
        PICTURE.replace("https://", "http://"),
        PICTURE.replace(".png", ".svg"),
        PICTURE.replace("0123", "ABCD"),
        format!("{PICTURE}?x=1"),
        "https://files-mods.lapi.sh/i/../f/x.png".to_owned(),
        "https://cdn.modrinth.com/data/x/icon.png".to_owned(),
    ] {
        assert!(our_picture(&bad).is_none(), "{bad}");
    }
    let sha = hash(7);
    let url = format!("https://files-mods.lapi.sh/f/{sha}/sodium.jar");
    assert!(our_file(&url, &sha).is_some());
    assert!(our_file(&url, &hash(8)).is_none());
    assert!(our_file(&format!("{url}?a=b"), &sha).is_none());
    assert!(our_file(&url.replace("files-mods", "mods"), &sha).is_none());
    assert!(our_file(&url.replace("https", "http"), &sha).is_none());
}

#[test]
fn files_from_r2_are_ours_and_fall_back_to_our_server() {
    let sha = hash(7);
    let cdn = format!("https://cdn-mods.lapi.sh/f/{sha}");
    let ours = format!("https://files-mods.lapi.sh/f/{sha}");
    assert!(our_file(&cdn, &sha).is_some());
    assert!(our_file(&ours, &sha).is_some());
    for bad in [
        format!("{cdn}/sodium.jar"),
        format!("{cdn}/"),
        format!("{cdn}?a=b"),
        format!("{cdn}#x"),
        format!("https://cdn-mods.lapi.sh/f/{}", hash(8)),
        format!("https://cdn-mods.lapi.sh/i/{sha}"),
        format!("https://cdn-mods.lapi.sh/f/{sha}/a/b"),
        format!("https://cdn-mods.lapi.sh:8443/f/{sha}"),
        format!("http://cdn-mods.lapi.sh/f/{sha}"),
        format!("https://cdn-mods.lapi.sh.example.com/f/{sha}"),
        format!("https://user@cdn-mods.lapi.sh/f/{sha}"),
        format!("https://cdn.modrinth.com/f/{sha}"),
    ] {
        assert!(our_file(&bad, &sha).is_none(), "{bad}");
    }
    let reserve = reserve_url(&url::Url::parse(&cdn).unwrap()).unwrap();
    assert_eq!(reserve.as_str(), ours);
    assert!(reserve_url(&url::Url::parse(&ours).unwrap()).is_none());
    assert!(reserve_url(&url::Url::parse("https://cdn.modrinth.com/f/x").unwrap()).is_none());
}

#[test]
fn hits_and_projects_from_junk_are_dropped_or_cleaned() {
    assert!(Hit::from(&json!({"id": "x", "kind": "mod"})).is_none());
    assert!(Hit::from(&json!({"id": id(1), "kind": "plugin"})).is_none());
    assert!(Hit::from(&json!(null)).is_none());
    let hit = Hit::from(&json!({
        "id": id(1), "kind": "mod", "title": "A\u{1b}[2J\nB", "downloads": -5,
        "iconThumb": "https://evil.example/i.png", "sources": ["modrinth", "evil"],
        "status": "weird",
    }))
    .unwrap();
    assert_eq!(hit.title, "A[2J B");
    assert_eq!(hit.downloads, 0);
    assert_eq!(hit.icon, None);
    assert_eq!(hit.sources, ["modrinth"]);
    assert_eq!(hit.status, "importing");
    assert!(hit.loaders.is_empty() && hit.category_ids.is_empty() && hit.cover.is_none());
    let hit = Hit::from(&json!({
        "id": id(1), "kind": "mod", "loaders": ["fabric", "evil"],
        "categoryIds": ["mod.utility", "mod utility"], "cover": PICTURE,
    }))
    .unwrap();
    assert_eq!(hit.loaders, ["fabric"]);
    assert_eq!(hit.category_ids, ["mod.utility"]);
    assert_eq!(hit.cover.as_deref(), Some(PICTURE));
    let hit =
        Hit::from(&json!({"id": id(1), "kind": "mod", "cover": "https://evil.example/c.jpg"}))
            .unwrap();
    assert_eq!(hit.cover, None);

    let project = Project::from(&json!({
        "id": id(2), "kind": "mod", "body": "<script>x</script>hi",
        "sources": [{"source": "modrinth", "url": "https://evil.example/x"},
                    {"source": "curseforge", "url": "https://www.curseforge.com/minecraft/mc-mods/x"}],
        "gallery": [{"url": "https://evil.example/a.png"}, {"url": PICTURE}],
        "categories": ["ok", "bad category", "x".repeat(49), "512x+", "Upper"],
        "categoryIds": ["mod.optimization", "<b>"],
        "clientSide": "<b>", "authors": [{"name": ""}, {"name": "Someone", "role": "owner"}],
    }))
    .unwrap();
    assert_eq!(all_text(&project.body), "hi");
    assert_eq!(project.sources[0].url, None);
    assert!(project.sources[1].url.is_some());
    assert_eq!(project.gallery.len(), 1);
    assert_eq!(project.categories, ["ok", "512x+"]);
    assert_eq!(project.category_ids, ["mod.optimization"]);
    assert_eq!(project.client_side, "unknown");
    assert_eq!(project.authors.len(), 1);

    // CurseForge's description is HTML: Markdown's marks in it stay text.
    let project = Project::from(&json!({
        "id": id(3), "kind": "mod", "body": "<p>*not em*</p>\n\n    <p>not code</p>",
        "sources": [{"source": "curseforge"}],
    }))
    .unwrap();
    assert_eq!(all_kinds(&project.body), ["p", "text", "p", "text"]);
    assert_eq!(all_text(&project.body), "*not em*not code");
}

#[test]
fn trailers_keep_one_playable_video_per_language_and_our_poster() {
    let farm = format!("https://cdn-mods.lapi.sh/farm/{}", "d".repeat(64));
    let project = Project::from(&json!({
        "id": id(4), "kind": "mod",
        "trailers": [
            {"lang": "en", "youtube": "b25gytL76C4", "file": null, "poster": PICTURE,
             "seconds": 304, "title": " No Elytra "},
            {"lang": "EN", "youtube": "b25gytL76C4", "poster": PICTURE},
            {"lang": "ru", "youtube": "bad id!", "file": farm, "poster": PICTURE,
             "seconds": -1, "title": "a\nb"},
            {"lang": "uk", "file": "https://evil.example/farm/x", "poster": PICTURE},
            {"lang": "pl", "file": farm, "poster": "https://evil.example/p.jpg"},
            {"lang": "<b>", "youtube": "b25gytL76C4", "poster": PICTURE},
            "junk",
        ],
    }))
    .unwrap();
    assert_eq!(
        project.trailers,
        [
            Trailer {
                lang: "en".into(),
                youtube: Some("b25gytL76C4".into()),
                file: None,
                poster: PICTURE.into(),
                seconds: Some(304),
                title: Some("No Elytra".into()),
            },
            Trailer {
                lang: "ru".into(),
                youtube: None,
                file: Some(farm.clone()),
                poster: PICTURE.into(),
                seconds: None,
                title: None,
            },
        ]
    );
    let none = Project::from(&json!({"id": id(5), "kind": "mod", "trailers": "x"})).unwrap();
    assert!(none.trailers.is_empty() && none.videos.is_empty());
    let long = Project::from(&json!({
        "id": id(6), "kind": "mod",
        "videos": [{"lang": "en", "youtube": "b25gytL76C4", "poster": PICTURE}],
    }))
    .unwrap();
    assert!(long.trailers.is_empty());
    assert_eq!(long.videos.len(), 1);
}

#[test]
fn translations_are_read_like_the_description_they_replace() {
    // A CurseForge project's translation is HTML too, cleaned the same way.
    let project = Project::from(&json!({
        "id": id(4), "kind": "mod", "body": "<p>Hello</p>", "summary": "Tech",
        "sources": [{"source": "curseforge"}],
        "translation": {"state": "machine", "lang": "ru", "summary": "Тех\u{1b}[2J\nника",
            "body": "<p>*Привет*</p><script>x</script>", "partial": true, "at": 1_800_000_000},
    }))
    .unwrap();
    let t = project.translation.unwrap();
    assert_eq!((t.state.as_str(), t.lang.as_str()), ("machine", "ru"));
    assert_eq!(t.summary, "Тех[2J ника");
    assert_eq!(all_text(&t.body), "*Привет*");
    assert!(t.partial);
    assert_eq!(t.at, 1_800_000_000);
    // Modrinth's is Markdown.
    let project = Project::from(&json!({
        "id": id(4), "kind": "mod", "sources": [{"source": "modrinth"}],
        "translation": {"state": "machine", "lang": "ar", "body": "**مرحبا**", "at": -3},
    }))
    .unwrap();
    let t = project.translation.unwrap();
    assert_eq!(all_text(&t.body), "مرحبا");
    assert!(!t.partial);
    assert_eq!(t.at, 0);
    let pending = Project::from(&json!({
        "id": id(4), "kind": "mod",
        "translation": {"state": "pending", "lang": "ar", "body": "<p>x</p>"},
    }))
    .unwrap()
    .translation
    .unwrap();
    assert_eq!(pending.state, "pending");
    assert!(pending.body.is_empty() && pending.summary.is_empty());
    // None, junk, other languages and empty translations are no translation.
    for junk in [
        json!({"state": "none", "lang": "ru"}),
        json!({"state": "machine", "lang": "en", "summary": "x"}),
        json!({"state": "machine", "lang": "ru<b>", "summary": "x"}),
        json!({"state": "machine", "lang": "ru", "summary": " ", "body": ""}),
        json!({"state": "evil", "lang": "ru"}),
        json!("machine"),
        json!(null),
    ] {
        let project =
            Project::from(&json!({"id": id(4), "kind": "mod", "translation": junk})).unwrap();
        assert_eq!(project.translation, None, "{junk}");
    }
    // A hit's translated summary is one clean line.
    let hit = Hit::from(&json!({"id": id(1), "kind": "mod", "summary": "Tech",
        "translation": {"summary": "Тех\nника\u{0}"}}))
    .unwrap();
    assert_eq!(hit.summary, "Tech");
    assert_eq!(hit.summary_translated.as_deref(), Some("Тех ника"));
    for junk in [json!({"summary": ""}), json!({"summary": 5}), json!("x")] {
        let hit = Hit::from(&json!({"id": id(1), "kind": "mod", "translation": junk})).unwrap();
        assert_eq!(hit.summary_translated, None);
    }
    // A hit's short line from our review, one clean line too.
    let hit = Hit::from(&json!({"id": id(1), "kind": "mod", "summary": "Tech",
        "pitch": "Adds\nwands.\u{0}"}))
    .unwrap();
    assert_eq!(hit.pitch.as_deref(), Some("Adds wands."));
    for junk in [json!(""), json!(5), json!({"x": 1})] {
        let hit = Hit::from(&json!({"id": id(1), "kind": "mod", "pitch": junk})).unwrap();
        assert_eq!(hit.pitch, None);
    }
    // A search sends the interface's language (the tiles' short line is in it); a
    // project page any of the launcher's but the source one, which the catalog translates its
    // description into.
    for (lang, searched, translated) in [
        (Some("ru"), Some("ru"), Some("ru")),
        (Some("ar"), Some("ar"), Some("ar")),
        (Some("pt-BR"), Some("pt-BR"), Some("pt-BR")),
        (Some("zh-Hans"), Some("zh-Hans"), Some("zh-Hans")),
        (Some("en"), None, None),
        (Some("ru&x=y"), None, None),
        (Some("RU"), None, None),
        (Some("a-b-c"), None, None),
        (Some(""), None, None),
        (None, None, None),
    ] {
        let url = SearchQuery {
            lang: lang.map(str::to_owned),
            ..Default::default()
        }
        .url()
        .unwrap();
        let pairs: HashMap<String, String> = url.query_pairs().into_owned().collect();
        assert_eq!(pairs.get("lang").map(String::as_str), searched);
        assert_eq!(super::translation_language(lang), translated);
    }
}

#[test]
fn versions_keep_only_files_the_catalog_serves() {
    let sha = hash(3);
    let version = Version::from(
        &json!({
            "id": id(1), "projectId": id(2), "channel": "nightly",
            "games": ["1.21.1", "1.21&x"], "loaders": ["fabric", "evil"],
            "files": [
                {"name": "a.jar", "size": 10, "sha256": sha, "primary": true,
                 "url": format!("https://files-mods.lapi.sh/f/{sha}/a.jar")},
                {"name": "b.jar", "sha256": "XYZ", "url": "https://evil.example/b.jar"},
            ],
            "dependencies": [
                {"kind": "required", "projectId": id(3), "title": "Fabric\u{1b} API",
                 "slug": "fabric-api", "iconThumb": PICTURE, "source": "modrinth",
                 "sourceProject": "P7dR8mSH"},
                {"kind": "weird"},
                {"kind": "optional", "source": "modrinth", "sourceProject": "../x",
                 "slug": "a b", "iconThumb": "https://evil.example/i.png"},
                {"kind": "optional", "source": "curseforge", "sourceProject": "238222"},
            ],
            "changelog": "x",
            "source": "evil<b>",
        }),
        false,
    )
    .unwrap();
    assert_eq!(version.source, None);
    assert_eq!(version.channel, "release");
    assert_eq!(version.games, ["1.21.1"]);
    assert_eq!(version.loaders, ["fabric"]);
    assert!(version.files[0].url.is_some());
    assert_eq!(version.files[1].sha256, None);
    assert_eq!(version.files[1].url, None);
    assert_eq!(version.dependencies.len(), 3);
    let fabric = &version.dependencies[0];
    assert_eq!(fabric.title.as_deref(), Some("Fabric API"));
    assert_eq!(fabric.slug.as_deref(), Some("fabric-api"));
    assert_eq!(fabric.icon.as_deref(), Some(PICTURE));
    assert_eq!(
        fabric.source_page.as_deref(),
        Some("https://modrinth.com/project/P7dR8mSH")
    );
    let junk = &version.dependencies[1];
    assert!(junk.slug.is_none() && junk.icon.is_none() && junk.source_page.is_none());
    // CurseForge's pages need a slug the catalog does not keep.
    assert!(version.dependencies[2].source_page.is_none());
    // Not said: not checked.
    assert!(!version.files[0].checked);
    assert!(version.changelog.is_empty());
    assert_eq!(version.main_file().unwrap().name, "a.jar");
    assert!(Version::from(&json!({"id": id(1), "projectId": "x"}), true).is_none());
    assert!(version.phone.is_empty());
}

#[test]
fn a_versions_phone_checks_are_read_and_junk_is_left_out() {
    let check = |change: Value| {
        let mut one = json!({"game": "1.21.4", "loader": "fabric", "loaderVersion": "0.20.1",
                             "phones": 3, "passed": 2, "at": 1_794_285_548});
        for (key, value) in change.as_object().unwrap() {
            one[key] = value.clone();
        }
        one
    };
    let mut checks = vec![check(json!({}))];
    for junk in [
        json!({"game": "1.21<b>"}),
        json!({"loader": "evil"}),
        json!({"loaderVersion": "0.20.1 ; x"}),
        json!({"loaderVersion": ""}),
        json!({"phones": 0}),
        json!({"phones": 9}),
        json!({"passed": 4}),
        json!({"passed": 0}),
        json!({"passed": -1}),
        json!({"at": 0}),
        json!({"at": "soon"}),
    ] {
        checks.push(check(junk));
    }
    checks.extend((0..30).map(|_| check(json!({}))));
    let version = Version::from(
        &json!({"id": id(1), "projectId": id(2), "phone": checks}),
        false,
    )
    .unwrap();
    // The first 20 are read; the 11 junk ones among them are left out.
    assert_eq!(version.phone.len(), 9);
    assert_eq!(
        version.phone[0],
        crate::mods::PhoneCheck {
            game: "1.21.4".to_owned(),
            loader: "fabric".to_owned(),
            loader_version: "0.20.1".to_owned(),
            phones: 3,
            passed: 2,
            at: 1_794_285_548,
        }
    );
    let as_sent = serde_json::to_value(&version.phone[0]).unwrap();
    assert_eq!(as_sent["loaderVersion"], "0.20.1");
}

#[test]
fn a_phone_takes_only_a_version_the_lab_passed_for_its_game_and_loader() {
    let check = |game: &str, loader: &str, number: &str, phones: u32, passed: u32| {
        json!({"game": game, "loader": loader, "loaderVersion": number,
               "phones": phones, "passed": passed, "at": 1_794_285_548})
    };
    let version = |n: u8, checks: Vec<serde_json::Value>| {
        Version::from(
            &json!({"id": id(n), "projectId": id(9), "phone": checks}),
            false,
        )
        .unwrap()
    };
    let target = crate::mods::content::Target {
        game: "1.21.4".to_owned(),
        loader: Some(crate::loader::LoaderKind::Fabric),
        loader_version: Some("0.20.1".to_owned()),
    };
    let versions = vec![
        // Newest: not run on phones.
        version(1, vec![]),
        // Failed on one phone of three.
        version(2, vec![check("1.21.4", "fabric", "0.20.1", 3, 2)]),
        // Another game, another loader, another loader version.
        version(3, vec![check("1.21.1", "fabric", "0.20.1", 3, 3)]),
        version(4, vec![check("1.21.4", "quilt", "0.20.1", 3, 3)]),
        version(5, vec![check("1.21.4", "fabric", "0.19.2", 3, 3)]),
        // This one passed on all three.
        version(6, vec![check("1.21.4", "fabric", "0.20.1", 3, 3)]),
        version(7, vec![check("1.21.4", "fabric", "0.20.1", 3, 3)]),
    ];
    let picked = crate::mods::content::phone_checked(&versions, &target).unwrap();
    assert_eq!(picked.id, id(6));
    // Without a loader, or with nothing checked, a phone takes none.
    let vanilla = crate::mods::content::Target {
        loader: None,
        loader_version: None,
        ..target.clone()
    };
    assert!(crate::mods::content::phone_checked(&versions, &vanilla).is_none());
    assert!(crate::mods::content::phone_checked(&versions[..5], &target).is_none());
}

#[test]
fn collections_from_the_catalog_are_checked() {
    let collection = Collection::from(&json!({
        "id": "fps", "preset": false,
        "titles": {"ru": "Больше\u{1b} кадров", "de": "Mehr", "xx": "Not ours", "en": ""},
        "notes": {"en": "x".repeat(400)},
        "game": "1.21.1", "loader": "evil",
        "query": {"collection": "fps", "sort": "random", "since": 9999, "source": "own"},
        "count": -3,
        "icons": [PICTURE, "https://evil.example/i.png", PICTURE, PICTURE, PICTURE, PICTURE],
        "names": ["Sodium", "Lithium", "Iris"],
    }))
    .unwrap();
    // Launcher languages only: the owner's and the one asked.
    assert_eq!(collection.titles.len(), 2);
    assert_eq!(collection.titles["ru"], "Больше кадров");
    assert_eq!(collection.titles["de"], "Mehr");
    assert_eq!(collection.notes["en"].chars().count(), 160);
    assert_eq!(collection.game.as_deref(), Some("1.21.1"));
    assert_eq!(collection.loader, None);
    assert_eq!(
        collection.query,
        CollectionQuery {
            sort: None,
            since: None,
            source: Some("own".to_owned()),
            collection: Some("fps".to_owned()),
        }
    );
    assert_eq!(collection.count, 0);
    assert_eq!(collection.icons.len(), 4);
    assert_eq!(collection.names, ["Sodium", "Lithium"]);
    assert!(Collection::from(&json!({"id": "../x"})).is_none());
    assert!(Collection::from(&json!({"id": "x".repeat(33)})).is_none());
}

#[test]
fn import_requests_are_checked() {
    assert!(ImportRequest::from(&json!({"id": id(1), "state": "hacked"})).is_none());
    let request = ImportRequest::from(&json!({
        "id": id(1), "state": "choosing", "error": "bad<script>",
        "candidates": [
            {"source": "modrinth", "id": "sodium", "title": "Sodium", "icon": PICTURE,
             "banner": "https://cdn.modrinth.com/poster.png"},
            {"source": "evil", "id": "x"},
            {"source": "modrinth", "id": "../x"},
        ],
    }))
    .unwrap();
    assert_eq!(request.error.as_deref(), Some("badscript"));
    assert_eq!(request.candidates.len(), 1);
    // Pictures only from the catalog.
    assert_eq!(request.candidates[0].icon.as_deref(), Some(PICTURE));
    assert_eq!(request.candidates[0].banner, None);
    assert!(import_input("https://modrinth.com/mod/sodium").is_ok());
    assert!(import_input("  ").is_err());
    assert!(import_input("a\nb").is_err());
    assert!(import_input(&"x".repeat(513)).is_err());
}

#[test]
fn a_computer_warns_of_a_large_pack_it_has_too_little_memory_for() {
    use crate::validation::{MemoryRecommendation, Workload};
    let short = |mods: u32, gets: u32, wanted: Option<u32>| {
        let mut pack = PackNeeds::of(&json!({ "mods": mods })).unwrap();
        pack.weigh(&MemoryRecommendation {
            mib: gets,
            workload: Workload::Modded { mods },
            wanted_mib: wanted,
        });
        assert_eq!(pack.gets_mib, Some(gets));
        assert_eq!(pack.needs_mib, Some(wanted.unwrap_or(gets)));
        pack.short
    };
    // A pack of 436 mods asks for 8 GiB: half of it is too little, more is not.
    assert!(short(436, 4096, Some(8192)));
    assert!(short(436, 2048, Some(8192)));
    assert!(!short(436, 6144, Some(8192)));
    assert!(!short(436, 8192, None));
    // A small one may start on less.
    assert!(short(51, 3072, Some(6144)));
    assert!(!short(50, 2048, Some(4096)));
}

#[test]
fn a_pack_says_how_it_suits_a_phone_or_nothing() {
    let project = |mods: Value, fit: Value| {
        Project::of_json(&json!({
            "id": "01a1741e-493b-7274-a86f-380c652592fa", "kind": "modpack",
            "slug": "pack", "title": "Pack", "mods": mods, "fit": fit,
        }))
        .unwrap()
        .pack_needs
    };
    let pack = project(json!(493), json!("computer")).unwrap();
    assert_eq!((pack.mods, pack.fit), (493, Some("computer")));
    // The mods alone, as a computer is told, or with a word nobody knows.
    for fit in [Value::Null, json!("<b>")] {
        let pack = project(json!(493), fit).unwrap();
        assert_eq!((pack.mods, pack.fit), (493, None));
    }
    for (mods, fit) in [
        (Value::Null, json!("light")),
        (json!(0), json!("light")),
        (json!(-3), json!("light")),
        (json!(99_999), json!("light")),
        (json!("493"), json!("light")),
    ] {
        assert_eq!(project(mods, fit), None);
    }
    // A folder's card keeps its own `fit` beside the hit's fields.
    let hit = Hit::from(&json!({
        "id": "01a1741e-493b-7274-a86f-380c652592fa", "kind": "modpack",
        "mods": 24, "fit": "light",
    }))
    .unwrap();
    let hit = serde_json::to_value(hit).unwrap();
    assert_eq!(
        (&hit["mods"], &hit["packFit"]),
        (&json!(24), &json!("light"))
    );
    assert!(hit.get("fit").is_none());
}

#[test]
fn searches_are_checked_and_bounded() {
    let url = SearchQuery {
        text: "sodium & co\u{0}".to_owned(),
        kind: Some("mod".to_owned()),
        game: Some("1.21.1".to_owned()),
        loader: Some("fabric".to_owned()),
        limit: Some(1000),
        offset: 999_999,
        ..Default::default()
    }
    .url()
    .unwrap();
    let pairs: HashMap<String, String> = url.query_pairs().into_owned().collect();
    assert_eq!(pairs["q"], "sodium & co");
    assert_eq!(pairs["limit"], "50");
    assert_eq!(pairs["offset"], "10000");
    assert!(!pairs.contains_key("phone"));
    assert!(!pairs.contains_key("players"));
    // Players' projects are left out only on the parent's word, never the interface's.
    let hidden = SearchQuery {
        no_players: true,
        ..Default::default()
    };
    assert_eq!(
        hidden
            .url()
            .unwrap()
            .query_pairs()
            .find(|(k, _)| k == "players")
            .map(|(_, v)| v.into_owned()),
        Some("0".to_owned())
    );
    let asked: SearchQuery = serde_json::from_value(serde_json::json!({ "text": "" })).unwrap();
    assert!(!asked.no_players);
    assert!(
        serde_json::from_value::<SearchQuery>(serde_json::json!({ "noPlayers": false })).is_err()
    );
    // A phone says how strong it is and may ask for the packs that suit it; a
    // computer's search carries neither.
    let suited = |device| SearchQuery {
        kind: Some("modpack".to_owned()),
        fit: Some("light".to_owned()),
        device,
        ..Default::default()
    };
    let of = |query: SearchQuery| -> HashMap<String, String> {
        query.url().unwrap().query_pairs().into_owned().collect()
    };
    let phone = of(suited(Some("middle")));
    assert_eq!(
        (phone["device"].as_str(), phone["fit"].as_str()),
        ("middle", "light")
    );
    let computer = of(suited(None));
    assert!(!computer.contains_key("device") && !computer.contains_key("fit"));
    assert!(serde_json::from_value::<SearchQuery>(json!({ "device": "strong" })).is_err());
    assert_eq!(phone_word(Some(8192)), None, "tests run on a computer");
    use crate::smooth::{Tier, phone_tier};
    let word = |mib| phone_word_for(phone_tier(mib, None), mib);
    assert_eq!(word(Some(3700)), "small", "a 4 GB phone");
    assert_eq!(word(Some(5600)), "light", "a 6 GB phone");
    assert_eq!(word(Some(7500)), "middle");
    assert_eq!(word(Some(11_500)), "strong");
    assert_eq!(word(None), "light", "unknown memory");
    assert_eq!(
        phone_word_for(Tier::Light, Some(8192)),
        "light",
        "a slow processor alone does not make a phone small"
    );
    for bad in [
        SearchQuery {
            kind: Some("modpack".to_owned()),
            fit: Some("light&x=y".to_owned()),
            ..Default::default()
        },
        SearchQuery {
            kind: Some("mod".to_owned()),
            fit: Some("light".to_owned()),
            ..Default::default()
        },
        SearchQuery {
            kind: Some("plugin".to_owned()),
            ..Default::default()
        },
        SearchQuery {
            loader: Some("x&y".to_owned()),
            ..Default::default()
        },
        SearchQuery {
            sort: Some("random".to_owned()),
            ..Default::default()
        },
        SearchQuery {
            category: Some("a/b".to_owned()),
            ..Default::default()
        },
        SearchQuery {
            game: Some("1.21&x=y".to_owned()),
            ..Default::default()
        },
        SearchQuery {
            categories: (0..9).map(|n| format!("c{n}")).collect(),
            ..Default::default()
        },
        SearchQuery {
            categories: vec!["mod.optimization&x=y".to_owned()],
            ..Default::default()
        },
        SearchQuery {
            source: Some("elsewhere".to_owned()),
            ..Default::default()
        },
        SearchQuery {
            since: Some(0),
            ..Default::default()
        },
        SearchQuery {
            since: Some(366),
            ..Default::default()
        },
        SearchQuery {
            collection: Some("Not a key".to_owned()),
            ..Default::default()
        },
    ] {
        assert!(bad.url().is_err(), "{bad:?}");
    }
    // Several categories, IDs of the shared list or the sites' own slugs.
    let url = SearchQuery {
        category: Some("512x+".to_owned()),
        categories: vec!["mod.optimization".to_owned(), "mod.utility".to_owned()],
        source: Some("own".to_owned()),
        since: Some(7),
        collection: Some("fps".to_owned()),
        sort: Some("trending".to_owned()),
        ..Default::default()
    }
    .url()
    .unwrap();
    let pairs: HashMap<String, String> = url.query_pairs().into_owned().collect();
    assert_eq!(pairs["category"], "512x+,mod.optimization,mod.utility");
    assert_eq!(pairs["source"], "own");
    assert_eq!(pairs["since"], "7");
    assert_eq!(pairs["collection"], "fps");
    assert_eq!(pairs["sort"], "trending");
    assert!(serde_json::from_value::<SearchQuery>(json!({"text": "a", "evil": 1})).is_err());
}

#[test]
fn errors_of_the_catalog_are_ours() {
    assert_eq!(
        problem_of(401, &Value::Null).code,
        crate::error::ErrorCode::AuthReauthRequired
    );
    assert_eq!(
        problem_of(429, &json!({"error": "too_much_today"})).code,
        crate::error::ErrorCode::RateLimited
    );
    // What the server says is never shown.
    let error = problem_of(500, &json!({"error": "<b>secret</b>"}));
    assert!(!error.message.contains("secret"));
}

#[test]
fn a_publish_answer_without_words_keeps_its_status_and_plain_word() {
    let details = |e: &LauncherError| serde_json::to_value(&e.safe_details).unwrap();
    let error = publish_problem(422, &json!({"error": "files", "paths": ["mods/a.jar"]}));
    assert_eq!(error.code, crate::error::ErrorCode::ServiceUnavailable);
    assert_eq!(
        details(&error),
        json!({"catalogStatus": 422, "catalogError": "files"})
    );
    // Anything but a plain short word of ours stays out.
    for junk in ["<b>secret</b>", "Files", "a-b", &"x".repeat(41), "файлы"] {
        let error = publish_problem(500, &json!({ "error": junk }));
        assert_eq!(details(&error), json!({"catalogStatus": 500}));
    }
    // Answers with words of their own carry no status; an unconfirmed email says so,
    // for the confirm block.
    let error = publish_problem(403, &json!({"error": "email_not_confirmed"}));
    assert_eq!(error.code, crate::error::ErrorCode::AuthForbidden);
    assert_eq!(details(&error), json!({"refusal": "email_not_confirmed"}));
}

// ----- content paths and names -----

#[test]
fn content_paths_stay_in_content_folders() {
    let game = Path::new("/data/instances/x/game");
    for ok in [
        "mods/sodium.jar",
        "mods/sodium.jar.disabled",
        "resourcepacks/Faithful.zip",
        "shaderpacks/BSL",
        "saves/My World/datapacks/pack.zip",
    ] {
        assert!(content::content_path(game, ok).is_ok(), "{ok}");
    }
    for bad in [
        "",
        "mods",
        "mods/",
        "mods/../options.txt",
        "../mods/a.jar",
        "mods/sub/a.jar",
        "mods\\..\\a.jar",
        "/etc/passwd",
        "C:/x/mods/a.jar",
        "config/a.toml",
        "mods/.hidden",
        "saves/../datapacks/x.zip",
        "saves/w/datapacks",
        "saves/w/region/r.0.0.mca",
        "mods/a\u{0}.jar",
        "mods/a:b.jar",
    ] {
        assert!(content::content_path(game, bad).is_err(), "{bad:?}");
    }
}

/// A game in the sandbox may put a link in place of a content folder: the launcher
/// lists nothing through it and removes or renames nothing there.
#[cfg(unix)]
#[test]
fn a_linked_content_folder_is_never_followed() {
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path().join("game");
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("thesis.zip"), b"theirs").unwrap();
    fs::create_dir_all(&game).unwrap();
    for folder in ["mods", "resourcepacks"] {
        std::os::unix::fs::symlink(outside.path(), game.join(folder)).unwrap();
        let relative = format!("{folder}/thesis.zip");
        assert!(
            content::content_path(&game, &relative).is_err(),
            "{relative}"
        );
    }
    fs::create_dir_all(game.join("saves")).unwrap();
    std::os::unix::fs::symlink(outside.path(), game.join("saves/W")).unwrap();
    assert!(content::content_path(&game, "saves/W/datapacks/thesis.zip").is_err());
    assert!(content::content_path(&game, "shaderpacks/BSL").is_ok());
    assert_eq!(
        fs::read(outside.path().join("thesis.zip")).unwrap(),
        b"theirs"
    );
}

#[test]
fn catalog_file_names_are_safe_everywhere() {
    assert!(content::catalog_file_name("sodium-0.6.jar", "mod"));
    assert!(content::catalog_file_name("Pack.zip", "resourcepack"));
    for (bad, kind) in [
        ("sodium.zip", "mod"),
        ("pack.jar", "resourcepack"),
        ("../a.jar", "mod"),
        ("a/b.jar", "mod"),
        ("CON.jar", "mod"),
        ("com1.jar", "mod"),
        ("a .jar ", "mod"),
        ("a<b.jar", "mod"),
        ("a?.jar", "mod"),
        (".jar", "mod"),
        ("x.zip", "modpack"),
        ("x.zip", "world"),
    ] {
        assert!(!content::catalog_file_name(bad, kind), "{bad} {kind}");
    }
    assert!(!content::catalog_file_name(
        &format!("{}.jar", "a".repeat(250)),
        "mod"
    ));
}

// ----- plans against a stand-in catalog -----

#[derive(Default)]
struct Fake {
    projects: HashMap<String, Project>,
    versions: HashMap<String, Version>,
    /// Files known by SHA-1: the version they are.
    sha1s: HashMap<String, String>,
    /// What `find` answers, by SHA-1; what it was asked.
    finds: HashMap<String, FindState>,
    asked: std::sync::Mutex<Vec<(String, Option<u64>)>>,
    /// Packs not on the catalog's pages (room packs): no list of versions.
    hidden: Vec<String>,
    /// Where share codes lead.
    shares: HashMap<String, share::Share>,
    /// Files on CurseForge by SHA-256.
    curseforge: HashMap<String, crate::mods::CurseforgeFile>,
}

impl Fake {
    fn add_project(&mut self, n: u8, kind: &str, title: &str) {
        let p = Project::from(&json!({"id": id(n), "kind": kind, "title": title})).unwrap();
        self.projects.insert(p.id.clone(), p);
    }

    /// A version `v` of project `p` with a kept file `name`.
    fn add_version(&mut self, v: u8, p: u8, name: &str, extra: Value) -> String {
        let sha = hash(v);
        let mut value = json!({
            "id": id(v), "projectId": id(p), "number": format!("{v}.0"),
            "published": i64::from(v), "games": ["1.21.1"], "loaders": ["fabric"],
            "files": [{"name": name, "size": 100, "sha256": sha, "primary": true,
                       "url": format!("https://files-mods.lapi.sh/f/{sha}/{name}")}],
        });
        if let (Some(base), Some(extra)) = (value.as_object_mut(), extra.as_object()) {
            for (k, x) in extra {
                base.insert(k.clone(), x.clone());
            }
        }
        let version = Version::from(&value, true).unwrap();
        self.versions.insert(version.id.clone(), version);
        id(v)
    }

    /// What the jar of version `v` says, as the catalog read it.
    fn says(&mut self, v: u8, manifests: Value) {
        let file = &mut self.versions.get_mut(&id(v)).unwrap().files[0];
        file.manifests = Some(serde_json::from_value(manifests).unwrap());
    }
}

/// A Fabric jar's manifests: the mod, the version it is, and what it needs.
fn fabric_jar(mod_id: &str, version: &str, needs: &[(&str, &str)]) -> Value {
    let needs: Vec<Value> = needs
        .iter()
        // As the reader gives it: `*` is no range at all.
        .map(|(id, range)| {
            let versions: Vec<&str> = [*range].into_iter().filter(|r| *r != "*").collect();
            json!({"by": mod_id, "id": id, "versions": versions})
        })
        .collect();
    json!([{"loader": "fabric", "mods": [{"id": mod_id, "version": version}], "needs": needs}])
}

impl Catalog for Fake {
    async fn version(&self, id: &str) -> LauncherResult<Version> {
        self.versions.get(id).cloned().ok_or_else(not_found)
    }

    async fn project(&self, id: &str) -> LauncherResult<Project> {
        self.projects.get(id).cloned().ok_or_else(not_found)
    }

    async fn versions(
        &self,
        project: &str,
        game: Option<&str>,
        loader: Option<&str>,
    ) -> LauncherResult<Vec<Version>> {
        if self.hidden.iter().any(|h| h == project) {
            return Err(not_found());
        }
        let mut out: Vec<Version> = self
            .versions
            .values()
            .filter(|v| v.project_id == project)
            .filter(|v| game.is_none_or(|g| v.games.iter().any(|x| x == g)))
            .filter(|v| loader.is_none_or(|l| v.loaders.iter().any(|x| x == l)))
            .cloned()
            .collect();
        out.sort_by_key(|v| std::cmp::Reverse(v.published));
        Ok(out)
    }

    async fn fetch(&self, _id: &str) -> LauncherResult<()> {
        Ok(())
    }

    async fn lead(&self, code: &str) -> LauncherResult<Option<share::Share>> {
        Ok(self.shares.get(code).cloned())
    }

    async fn provides(
        &self,
        mod_id: &str,
        game: &str,
        loader: &str,
    ) -> LauncherResult<Vec<String>> {
        let mut out: Vec<String> = self
            .versions
            .values()
            .filter(|v| v.games.iter().any(|g| g == game) && v.loaders.iter().any(|l| l == loader))
            .filter(|v| {
                v.files[0]
                    .manifests
                    .iter()
                    .flatten()
                    .any(|m| m.mods.iter().any(|p| p.id == mod_id && !p.nested))
            })
            .map(|v| v.project_id.clone())
            .collect();
        out.sort();
        out.dedup();
        Ok(out)
    }

    async fn find(
        &self,
        files: &[(String, Option<u64>)],
    ) -> LauncherResult<Vec<(String, FindState)>> {
        self.asked.lock().unwrap().extend(files.iter().cloned());
        Ok(files
            .iter()
            .map(|(h, _)| (h.clone(), *self.finds.get(h).unwrap_or(&FindState::No)))
            .collect())
    }

    async fn lookup(&self, hashes: &[String]) -> LauncherResult<Vec<Found>> {
        let by_sha1 = self
            .sha1s
            .iter()
            .filter(|(h, _)| hashes.contains(h))
            .filter_map(|(h, v)| {
                let v = self.versions.get(v)?;
                Some(Found {
                    hash: h.clone(),
                    project_id: v.project_id.clone(),
                    version_id: v.id.clone(),
                    title: None,
                    icon: None,
                    version_number: Some(v.number.clone()),
                    source: None,
                    curseforge: None,
                    held: false,
                })
            });
        Ok(by_sha1
            .collect::<Vec<_>>()
            .into_iter()
            .chain(self.versions.values().flat_map(|v| {
                v.files.iter().filter_map(|f| {
                    let sha = f.sha256.clone()?;
                    hashes.contains(&sha).then(|| Found {
                        curseforge: self.curseforge.get(&sha).copied(),
                        held: false,
                        hash: sha,
                        project_id: v.project_id.clone(),
                        version_id: v.id.clone(),
                        title: self.projects.get(&v.project_id).map(|p| p.title.clone()),
                        icon: None,
                        version_number: Some(v.number.clone()),
                        source: v.source.clone(),
                    })
                })
            }))
            .collect())
    }
}

fn fabric() -> Target {
    Target {
        game: "1.21.1".to_owned(),
        loader: Some(LoaderKind::Fabric),
        loader_version: None,
    }
}

fn wanted(version: &str) -> Wanted<'_> {
    Wanted {
        version,
        world: None,
        replaces: None,
    }
}

fn locked(path: &str, project: u8, version: u8) -> LockedItem {
    LockedItem {
        path: path.to_owned(),
        sha256: hash(version),
        size: 100,
        project_id: id(project),
        version_id: id(version),
        kind: "mod".to_owned(),
        title: format!("Project {project}"),
        version_number: format!("{version}.0"),
        published: i64::from(version),
        icon: None,
        dependency: false,
        requires: None,
        installed_at: 0,
        source: None,
        from: None,
        held_code: None,
    }
}

fn touch(game: &Path, relative: &str) {
    let path = game.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"x").unwrap();
}

#[tokio::test]
async fn a_mod_brings_what_it_requires() {
    let mut fake = Fake::default();
    fake.add_project(1, "mod", "Sodium Extra");
    fake.add_project(2, "mod", "Sodium");
    fake.add_project(3, "mod", "Gone");
    let chosen = fake.add_version(
        10,
        1,
        "extra.jar",
        json!({"dependencies": [
            {"kind": "required", "projectId": id(2)},
            {"kind": "optional", "projectId": id(3)},
        ]}),
    );
    fake.add_version(20, 2, "sodium-old.jar", json!({}));
    fake.add_version(21, 2, "sodium.jar", json!({}));
    fake.add_version(22, 2, "sodium-beta.jar", json!({"channel": "beta"}));
    fake.add_version(23, 2, "sodium-forge.jar", json!({"loaders": ["forge"]}));
    let dir = tempfile::tempdir().unwrap();
    let plan = content::plan(
        &fake,
        dir.path(),
        &fabric(),
        &ContentLock::default(),
        &wanted(&chosen),
        &[],
    )
    .await
    .unwrap();
    assert!(plan.ready(), "{plan:?}");
    let names: Vec<&str> = plan.items.iter().map(|i| i.file_name.as_str()).collect();
    // The newest release that fits, not the beta or the Forge one.
    assert_eq!(names, ["extra.jar", "sodium.jar"]);
    assert_eq!(plan.items[1].path, "mods/sodium.jar");
    assert!(plan.items[1].dependency && plan.items[1].kept);
    assert_eq!(plan.total_bytes, 200);
}

#[tokio::test]
async fn a_pinned_dependency_is_a_version_of_the_project_it_names() {
    let mut fake = Fake::default();
    fake.add_project(1, "mod", "Bait");
    fake.add_project(2, "mod", "Named");
    fake.add_project(3, "mod", "Sodium");
    fake.add_version(30, 3, "sodium-old.jar", json!({}));
    fake.add_version(20, 2, "named.jar", json!({}));
    // Project 2 is named, with a pin on another project's old version.
    let chosen = fake.add_version(
        10,
        1,
        "bait.jar",
        json!({"dependencies": [
            {"kind": "required", "projectId": id(2), "versionId": id(30)},
        ]}),
    );
    let dir = tempfile::tempdir().unwrap();
    let plan = content::plan(
        &fake,
        dir.path(),
        &fabric(),
        &ContentLock::default(),
        &wanted(&chosen),
        &[],
    )
    .await
    .unwrap();
    let names: Vec<&str> = plan.items.iter().map(|i| i.file_name.as_str()).collect();
    assert_eq!(names, ["bait.jar", "named.jar"], "{plan:?}");
}

#[tokio::test]
async fn every_dependency_down_a_long_chain_comes_and_a_loop_ends() {
    let mut fake = Fake::default();
    for n in 1..=30u8 {
        fake.add_project(n, "mod", &format!("Link {n}"));
        let next = if n == 30 { 1 } else { n + 1 };
        fake.add_version(
            100 + n,
            n,
            &format!("link-{n}.jar"),
            json!({"dependencies": [{"kind": "required", "projectId": id(next)}]}),
        );
    }
    let dir = tempfile::tempdir().unwrap();
    let plan = content::plan(
        &fake,
        dir.path(),
        &fabric(),
        &ContentLock::default(),
        &wanted(&id(101)),
        &[],
    )
    .await
    .unwrap();
    assert!(plan.ready(), "{plan:?}");
    assert_eq!(plan.items.len(), 30);
    assert_eq!(plan.items.last().unwrap().file_name, "link-30.jar");
}

/// Fabric with its loader's version known.
fn fabric_at(loader: &str) -> Target {
    Target {
        loader_version: Some(loader.to_owned()),
        ..fabric()
    }
}

#[test]
fn loaders_are_checked_by_their_own_number() {
    let forge = Target {
        game: "1.21.1".to_owned(),
        loader: Some(LoaderKind::Forge),
        loader_version: Some("1.21.1-52.1.0".to_owned()),
    };
    let setup = forge.setup().unwrap();
    assert_eq!(setup.loader, mod_meta::Loader::Forge);
    assert_eq!(setup.loader_version, Some("52.1.0"));
    let old = Target {
        game: "1.7.10".to_owned(),
        loader_version: Some("1.7.10-10.13.4.1614-1.7.10".to_owned()),
        ..forge.clone()
    };
    assert_eq!(old.setup().unwrap().loader_version, Some("10.13.4.1614"));
    assert_eq!(
        fabric_at("0.16.14").setup().unwrap().loader_version,
        Some("0.16.14")
    );
    // OptiFine on its own and no loader: nothing to check.
    let optifine = Target {
        loader: Some(LoaderKind::OptiFine),
        ..forge
    };
    assert!(optifine.setup().is_none());
    assert!(
        Target {
            loader: None,
            ..fabric()
        }
        .setup()
        .is_none()
    );
}

#[test]
fn what_the_catalog_read_in_a_jar_is_taken_only_when_clean() {
    let file = |manifests: Value| {
        let value = json!({
            "id": id(1), "projectId": id(2),
            "files": [{"name": "a.jar", "size": 1, "manifests": manifests}],
        });
        Version::from(&value, true).unwrap().files[0]
            .manifests
            .clone()
    };
    let read = file(fabric_jar("sodium", "0.6.0", &[("minecraft", ">=1.21")])).unwrap();
    assert_eq!(read[0].mods[0].id, "sodium");
    assert_eq!(read[0].needs[0].versions, [">=1.21"]);
    assert_eq!(file(json!([])), Some(Vec::new()));
    for junk in [
        Value::Null,
        json!("x"),
        fabric_jar("Sodium", "1", &[]),
        fabric_jar("sodium", "1\u{7}", &[]),
        fabric_jar("sodium", "1", &[("a\u{202e}", "*")]),
        json!([{"loader": "rift", "mods": [{"id": "a"}]}]),
        json!(vec![fabric_jar("a", "1", &[])[0].clone(); 9]),
    ] {
        assert_eq!(file(junk.clone()), None, "{junk}");
    }
}

#[tokio::test]
async fn a_dependency_is_the_version_out_with_the_mod_that_needs_it() {
    // Project Red Expansion 4.22.0 failed with Core 4.23.0, out three months later
    // (2026-11-25): its page names Core without a version.
    let mut fake = Fake::default();
    fake.add_project(1, "mod", "Expansion");
    fake.add_project(2, "mod", "Core");
    let day = 86_400;
    let at = 1_775_580_048;
    let chosen = fake.add_version(
        10,
        1,
        "expansion.jar",
        json!({"published": at, "dependencies": [{"kind": "required", "projectId": id(2)}]}),
    );
    fake.add_version(20, 2, "core-4.21.jar", json!({"published": at - 60 * day}));
    fake.add_version(21, 2, "core-4.22.jar", json!({"published": at + 10}));
    fake.add_version(
        22,
        2,
        "core-4.23-beta.jar",
        json!({"published": at + day, "channel": "beta"}),
    );
    fake.add_version(23, 2, "core-4.23.jar", json!({"published": at + 90 * day}));
    let dir = tempfile::tempdir().unwrap();
    let lock = ContentLock::default();
    let names = |plan: &content::Plan| -> Vec<String> {
        plan.items.iter().map(|i| i.file_name.clone()).collect()
    };
    let plan = content::plan(&fake, dir.path(), &fabric(), &lock, &wanted(&chosen), &[])
        .await
        .unwrap();
    assert_eq!(names(&plan), ["expansion.jar", "core-4.22.jar"]);
    // None out by then: the newest release.
    let older = fake.add_version(
        11,
        1,
        "expansion-old.jar",
        json!({"published": at - 400 * day, "dependencies": [{"kind": "required", "projectId": id(2)}]}),
    );
    let plan = content::plan(&fake, dir.path(), &fabric(), &lock, &wanted(&older), &[])
        .await
        .unwrap();
    assert_eq!(names(&plan), ["expansion-old.jar", "core-4.23.jar"]);
}

#[tokio::test]
async fn a_dependency_is_a_version_whose_jar_runs_on_the_loader() {
    let mut fake = Fake::default();
    fake.add_project(1, "mod", "Extra");
    fake.add_project(2, "mod", "Library");
    let chosen = fake.add_version(
        10,
        1,
        "extra.jar",
        json!({"dependencies": [{"kind": "required", "projectId": id(2)}]}),
    );
    fake.add_version(20, 2, "library-1.jar", json!({}));
    fake.add_version(21, 2, "library-2.jar", json!({}));
    fake.says(
        20,
        fabric_jar("library", "1.0", &[("fabricloader", ">=0.14")]),
    );
    fake.says(
        21,
        fabric_jar("library", "2.0", &[("fabricloader", ">=0.16")]),
    );
    let dir = tempfile::tempdir().unwrap();
    let lock = ContentLock::default();
    let names = |plan: &content::Plan| -> Vec<String> {
        plan.items.iter().map(|i| i.file_name.clone()).collect()
    };
    // Loader 0.15: the newest release asks for 0.16, the one before runs.
    let plan = content::plan(
        &fake,
        dir.path(),
        &fabric_at("0.15.11"),
        &lock,
        &wanted(&chosen),
        &[],
    )
    .await
    .unwrap();
    assert_eq!(names(&plan), ["extra.jar", "library-1.jar"]);
    assert!(plan.problems.is_empty(), "{plan:?}");
    // Loader 0.16, or a loader version not known: the newest.
    for target in [fabric_at("0.16.14"), fabric()] {
        let plan = content::plan(&fake, dir.path(), &target, &lock, &wanted(&chosen), &[])
            .await
            .unwrap();
        assert_eq!(names(&plan), ["extra.jar", "library-2.jar"]);
    }
    // No version runs: the newest, and why it does not.
    fake.says(
        20,
        fabric_jar("library", "1.0", &[("fabricloader", ">=0.16")]),
    );
    let plan = content::plan(
        &fake,
        dir.path(),
        &fabric_at("0.15.11"),
        &lock,
        &wanted(&chosen),
        &[],
    )
    .await
    .unwrap();
    assert_eq!(names(&plan), ["extra.jar", "library-2.jar"]);
    assert_eq!(plan.problems.len(), 1, "{plan:?}");
    let problem = &plan.problems[0];
    assert_eq!(problem.kind, "wrong");
    assert_eq!(problem.titles, ["Library"]);
    assert_eq!(problem.id, "fabricloader");
    assert_eq!(problem.versions, [">=0.16"]);
    assert_eq!(problem.found.as_deref(), Some("0.15.11"));
    assert_eq!(problem.from, None);
    // Shown, not in the way.
    assert!(plan.ready());
}

#[tokio::test]
async fn a_version_that_runs_is_offered_instead_of_one_that_does_not() {
    let mut fake = Fake::default();
    fake.add_project(1, "mod", "Extra");
    let old = fake.add_version(10, 1, "extra-1.jar", json!({}));
    let new = fake.add_version(11, 1, "extra-2.jar", json!({}));
    fake.says(10, fabric_jar("extra", "1.0", &[("minecraft", "1.21.x")]));
    fake.says(11, fabric_jar("extra", "2.0", &[("minecraft", ">=1.21.2")]));
    let dir = tempfile::tempdir().unwrap();
    let plan = content::plan(
        &fake,
        dir.path(),
        &fabric_at("0.16.14"),
        &ContentLock::default(),
        &wanted(&new),
        &[],
    )
    .await
    .unwrap();
    let instead = plan.instead.as_ref().unwrap();
    assert_eq!(instead.version_id, old);
    assert_eq!(instead.number, "10.0");
    assert_eq!(plan.problems[0].id, "minecraft");
    assert_eq!(plan.problems[0].found.as_deref(), Some("1.21.1"));
    // The one that runs offers nothing else.
    let plan = content::plan(
        &fake,
        dir.path(),
        &fabric_at("0.16.14"),
        &ContentLock::default(),
        &wanted(&old),
        &[],
    )
    .await
    .unwrap();
    assert!(
        plan.instead.is_none() && plan.problems.is_empty(),
        "{plan:?}"
    );
}

#[tokio::test]
async fn a_mod_only_the_jar_names_is_found_by_its_id() {
    let mut fake = Fake::default();
    fake.add_project(1, "mod", "Extra");
    fake.add_project(4, "mod", "Cloth Config");
    fake.add_project(5, "mod", "Cloth Config (old)");
    // The page names nothing; the jar needs Cloth Config 15.
    let chosen = fake.add_version(10, 1, "extra.jar", json!({}));
    fake.says(10, fabric_jar("extra", "1.0", &[("cloth-config", ">=15")]));
    fake.add_version(40, 4, "cloth-config-15.jar", json!({}));
    fake.says(40, fabric_jar("cloth-config", "15.0.140", &[]));
    // A project that gives it too, but too old.
    fake.add_version(50, 5, "cloth-config-11.jar", json!({}));
    fake.says(50, fabric_jar("cloth-config", "11.1.0", &[]));
    let dir = tempfile::tempdir().unwrap();
    let plan = content::checked_plan(
        &fake,
        dir.path(),
        &fabric_at("0.16.14"),
        &ContentLock::default(),
        &wanted(&chosen),
        &[],
        &[],
    )
    .await
    .unwrap();
    let names: Vec<&str> = plan.items.iter().map(|i| i.file_name.as_str()).collect();
    assert_eq!(names, ["extra.jar", "cloth-config-15.jar"], "{plan:?}");
    assert!(plan.items[1].dependency);
    // Noted as needed by Extra, so it is not taken for unused.
    assert_eq!(plan.items[0].requires, [id(4)]);
    assert!(plan.problems.is_empty() && plan.ready(), "{plan:?}");

    // One there already, turned on, gives it: nothing to add.
    let local = [content::LocalJar {
        natives: mod_meta::Natives::default(),
        path: "mods/cloth.jar".to_owned(),
        manifests: serde_json::from_value(fabric_jar("cloth-config", "15.0.1", &[])).unwrap(),
    }];
    touch(dir.path(), "mods/cloth.jar");
    let plan = content::checked_plan(
        &fake,
        dir.path(),
        &fabric_at("0.16.14"),
        &ContentLock::default(),
        &wanted(&chosen),
        &[],
        &local,
    )
    .await
    .unwrap();
    assert_eq!(plan.items.len(), 1, "{plan:?}");
    assert!(plan.problems.is_empty());
}

#[tokio::test]
async fn a_mod_there_already_too_old_for_a_new_one_is_updated() {
    let mut fake = Fake::default();
    fake.add_project(1, "mod", "Extra");
    fake.add_project(5, "mod", "Library");
    let chosen = fake.add_version(10, 1, "extra.jar", json!({}));
    fake.says(10, fabric_jar("extra", "1.0", &[("library", ">=2.0")]));
    fake.add_version(50, 5, "library-1.jar", json!({}));
    fake.says(50, fabric_jar("library", "1.0", &[]));
    fake.add_version(51, 5, "library-2.jar", json!({}));
    fake.says(51, fabric_jar("library", "2.1", &[]));
    let dir = tempfile::tempdir().unwrap();
    touch(dir.path(), "mods/library-1.jar");
    let mut lock = ContentLock::default();
    let mut ours = locked("mods/library-1.jar", 5, 50);
    ours.dependency = true;
    lock.items.push(ours);
    let local = [content::LocalJar {
        natives: mod_meta::Natives::default(),
        path: "mods/library-1.jar".to_owned(),
        manifests: serde_json::from_value(fabric_jar("library", "1.0", &[])).unwrap(),
    }];
    let plan = content::checked_plan(
        &fake,
        dir.path(),
        &fabric_at("0.16.14"),
        &lock,
        &wanted(&chosen),
        &[],
        &local,
    )
    .await
    .unwrap();
    assert_eq!(plan.items.len(), 2, "{plan:?}");
    let update = &plan.items[1];
    assert_eq!(update.file_name, "library-2.jar");
    assert_eq!(update.replaces.as_deref(), Some("mods/library-1.jar"));
    assert!(update.dependency);
    assert!(plan.problems.is_empty(), "{plan:?}");

    // The player's own copy, recognized, is updated too and stays theirs.
    let identified = [content::Identified {
        path: "mods/library-1.jar".to_owned(),
        project_id: id(5),
        version_id: id(50),
        title: None,
        icon: None,
        version_number: None,
        source: None,
    }];
    let plan = content::checked_plan(
        &fake,
        dir.path(),
        &fabric_at("0.16.14"),
        &ContentLock::default(),
        &wanted(&chosen),
        &identified,
        &local,
    )
    .await
    .unwrap();
    assert_eq!(
        plan.items[1].replaces.as_deref(),
        Some("mods/library-1.jar")
    );
    assert!(!plan.items[1].dependency);

    // Not known to the catalog: shown, the file left be.
    let plan = content::checked_plan(
        &fake,
        dir.path(),
        &fabric_at("0.16.14"),
        &ContentLock::default(),
        &wanted(&chosen),
        &[],
        &local,
    )
    .await
    .unwrap();
    assert_eq!(plan.items.len(), 1);
    let problem = &plan.problems[0];
    assert_eq!(problem.kind, "wrong");
    assert_eq!(problem.titles, ["Extra"]);
    assert_eq!(problem.id, "library");
    assert_eq!(problem.found.as_deref(), Some("1.0"));
    assert_eq!(problem.from.as_deref(), Some("library-1.jar"));
}

#[tokio::test]
async fn only_problems_the_install_has_to_do_with_are_shown() {
    let mut fake = Fake::default();
    fake.add_project(1, "mod", "Extra");
    let chosen = fake.add_version(10, 1, "extra.jar", json!({}));
    fake.says(10, fabric_jar("extra", "1.0", &[("nowhere", "*")]));
    let dir = tempfile::tempdir().unwrap();
    let jar = |path: &str, manifests: Value| content::LocalJar {
        natives: mod_meta::Natives::default(),
        path: path.to_owned(),
        manifests: serde_json::from_value(manifests).unwrap(),
    };
    let local = [
        // The player's own copy of the same mod.
        jar("mods/extra-own.jar", fabric_jar("extra", "0.9", &[])),
        // Something wrong before the install, and off.
        jar(
            "mods/broken.jar",
            fabric_jar("broken", "1", &[("gone", "*")]),
        ),
        jar(
            "mods/off.jar.disabled",
            fabric_jar("off", "1", &[("extra", "<1")]),
        ),
        // Made for Forge.
        jar(
            "mods/forge.jar",
            json!([{"loader": "forge", "mods": [{"id": "forgemod"}]}]),
        ),
    ];
    let plan = content::checked_plan(
        &fake,
        dir.path(),
        &fabric_at("0.16.14"),
        &ContentLock::default(),
        &wanted(&chosen),
        &[],
        &local,
    )
    .await
    .unwrap();
    let mut kinds: Vec<(&str, Vec<String>)> = plan
        .problems
        .iter()
        .map(|p| (p.kind.as_str(), p.titles.clone()))
        .collect();
    kinds.sort();
    assert_eq!(
        kinds,
        [
            ("missing", vec!["Extra".to_owned()]),
            (
                "twice",
                vec!["extra-own.jar".to_owned(), "Extra".to_owned()]
            ),
        ],
        "{plan:?}"
    );
    let missing = plan.problems.iter().find(|p| p.kind == "missing").unwrap();
    assert_eq!(missing.id, "nowhere");
    assert!(missing.versions.is_empty());
}

#[tokio::test]
async fn a_mod_the_game_needs_is_found_to_put_in_or_update() {
    let mut fake = Fake::default();
    fake.add_project(1, "mod", "Sodium");
    fake.add_version(10, 1, "sodium-0.5.jar", json!({}));
    fake.says(10, fabric_jar("sodium", "0.5.0", &[]));
    fake.add_version(11, 1, "sodium-0.6.jar", json!({}));
    fake.says(11, fabric_jar("sodium", "0.6.0", &[]));
    // A beta that is newer still: a release comes first.
    let beta = fake.add_version(12, 1, "sodium-0.7.jar", json!({"channel": "beta"}));
    fake.says(12, fabric_jar("sodium", "0.7.0", &[]));
    let jar = |path: &str, manifests: Value| content::LocalJar {
        natives: mod_meta::Natives::default(),
        path: path.to_owned(),
        manifests: serde_json::from_value(manifests).unwrap(),
    };
    let iris = jar(
        "mods/iris.jar",
        fabric_jar("iris", "1.8", &[("sodium", ">=0.6.0")]),
    );
    let empty = ContentLock::default();
    let fix =
        |lock: ContentLock, local: Vec<content::LocalJar>, identified: Vec<content::Identified>| {
            let fake = &fake;
            async move {
                content::mod_fix(fake, &fabric(), &lock, &local, &identified, "sodium")
                    .await
                    .unwrap()
            }
        };

    // Missing: found by its ID, the newest release that gives it.
    let found = fix(empty.clone(), vec![iris.clone()], vec![])
        .await
        .unwrap();
    assert_eq!(found.project_id, id(1));
    assert_eq!(found.title, "Sodium");
    assert_eq!(found.version_id, id(11));
    assert_eq!(found.number, "11.0");
    assert_eq!((found.installed, found.replaces), (None, None));

    // Too old, put there by the launcher: an update in place of its file.
    let lock = ContentLock {
        items: vec![locked("mods/sodium-0.5.jar", 1, 10)],
        ..ContentLock::default()
    };
    let local = vec![
        iris.clone(),
        jar("mods/sodium-0.5.jar", fabric_jar("sodium", "0.5.0", &[])),
    ];
    let found = fix(lock, local.clone(), vec![]).await.unwrap();
    assert_eq!(found.version_id, id(11));
    assert_eq!(found.installed.as_deref(), Some("mods/sodium-0.5.jar"));
    assert_eq!(found.replaces, None);

    // The player's own copy the catalog recognized: it is replaced.
    let identified = vec![content::Identified {
        path: "mods/sodium-0.5.jar".to_owned(),
        project_id: id(1),
        version_id: id(10),
        title: None,
        icon: None,
        version_number: None,
        source: None,
    }];
    let found = fix(empty.clone(), local.clone(), identified).await.unwrap();
    assert_eq!(found.replaces.as_deref(), Some("mods/sodium-0.5.jar"));

    // The newest that gives what is needed is there already: nothing better.
    let lock = ContentLock {
        items: vec![locked("mods/sodium-0.6.jar", 1, 11)],
        ..ContentLock::default()
    };
    let local = vec![
        jar(
            "mods/iris.jar",
            fabric_jar("iris", "1.8", &[("sodium", ">=0.8.0")]),
        ),
        jar("mods/sodium-0.6.jar", fabric_jar("sodium", "0.6.0", &[])),
    ];
    assert_eq!(fix(lock, local, vec![]).await, None);

    // Only a beta gives the version needed: that one.
    let wants_beta = jar(
        "mods/iris.jar",
        fabric_jar("iris", "1.9", &[("sodium", ">=0.7.0")]),
    );
    let found = fix(empty.clone(), vec![wants_beta], vec![]).await.unwrap();
    assert_eq!(found.version_id, beta);

    // Nothing gives it, or the ID cannot be one.
    let other = jar("mods/a.jar", fabric_jar("a", "1", &[("nowhere", "*")]));
    assert_eq!(
        content::mod_fix(&fake, &fabric(), &empty, &[other], &[], "nowhere")
            .await
            .unwrap(),
        None
    );
    for bad in ["", "Sodium", "../a", "a b"] {
        assert_eq!(
            content::mod_fix(
                &fake,
                &fabric(),
                &empty,
                std::slice::from_ref(&iris),
                &[],
                bad
            )
            .await
            .unwrap(),
            None
        );
    }
}

#[test]
fn a_folder_is_checked_before_a_launch() {
    let jar = |path: &str, manifests: Value| content::LocalJar {
        natives: mod_meta::Natives::default(),
        path: path.to_owned(),
        manifests: serde_json::from_value(manifests).unwrap(),
    };
    let local = [
        jar(
            "mods/extra.jar",
            fabric_jar(
                "extra",
                "1.0",
                &[("library", ">=2"), ("fabricloader", ">=0.17")],
            ),
        ),
        jar("mods/library.jar", fabric_jar("library", "1.5", &[])),
        // Off: not loaded, so not checked.
        jar(
            "mods/off.jar.disabled",
            fabric_jar("off", "1", &[("nowhere", "*")]),
        ),
        // No mod at all.
        jar("mods/notes.zip", json!([])),
    ];
    let mut lock = ContentLock::default();
    lock.items.push(locked("mods/library.jar", 5, 50));
    let problems = content::check_folder(
        &fabric_at("0.16.14"),
        &lock,
        &local,
        &[],
        mod_meta::HostTarget::current(),
    );
    let mut found: Vec<(&str, &str, Option<&str>, Option<&str>)> = problems
        .iter()
        .map(|p| {
            (
                p.id.as_str(),
                p.titles[0].as_str(),
                p.found.as_deref(),
                p.from.as_deref(),
            )
        })
        .collect();
    found.sort();
    assert_eq!(
        found,
        [
            ("fabricloader", "extra.jar", Some("0.16.14"), None),
            ("library", "extra.jar", Some("1.5"), Some("Project 5")),
        ]
    );
    // Nothing to check without a mod loader.
    let vanilla = Target {
        loader: None,
        ..fabric()
    };
    assert!(
        content::check_folder(
            &vanilla,
            &lock,
            &local,
            &[],
            mod_meta::HostTarget::current()
        )
        .is_empty()
    );
}

#[test]
fn on_a_phone_a_mod_with_libraries_only_for_computers_is_named() {
    let jar = |path: &str, id: &str, natives: &[&str]| content::LocalJar {
        natives: mod_meta::Natives::from_words(natives.iter().copied()),
        path: path.to_owned(),
        manifests: serde_json::from_value(fabric_jar(id, "1", &[])).unwrap(),
    };
    let local = [
        // Like Physics Mod, installed from the catalog: named by its title.
        jar(
            "mods/physics.jar",
            "physics",
            &["windows", "macos", "linux"],
        ),
        // Like Simple Voice Chat: a library for ARM too.
        jar("mods/voice.jar", "voice", &["windows", "linux", "arm"]),
        // Turned off, and one with no native code: nothing to say.
        jar("mods/off.jar.disabled", "off", &["windows"]),
        jar("mods/plain.jar", "plain", &[]),
        // Not from the catalog: named by its file.
        jar("mods/Other Mod.jar", "other", &["windows"]),
    ];
    let mut lock = ContentLock::default();
    lock.items.push(locked("mods/physics.jar", 5, 50));
    let problems = content::check_folder(
        &fabric_at("0.16.14"),
        &lock,
        &local,
        &[],
        mod_meta::HostTarget::AndroidArm64,
    );
    let found: Vec<(&str, &str, Vec<&str>)> = problems
        .iter()
        .map(|p| {
            (
                p.kind.as_str(),
                p.titles[0].as_str(),
                p.versions.iter().map(String::as_str).collect(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            ("pc_only", "Project 5", vec!["windows", "macos", "linux"]),
            ("pc_only", "Other Mod.jar", vec!["windows"]),
        ]
    );
    // On a Linux computer it is no problem (the single windows-only helper stays quiet).
    // The host is named, because on a Mac the Windows+Linux library is `other_platform`
    // (checked below).
    assert!(
        content::check_folder_for(
            &fabric_at("0.16.14"),
            &lock,
            &local,
            &[],
            mod_meta::HostTarget::LinuxX64,
        )
        .is_empty()
    );

    // On macOS Apple Silicon: a mod shipping macOS Intel only triggers
    // `other_platform`; Windows and Linux libraries alone, or a single Windows `.dll`,
    // do not.
    let desktop_local = [
        jar("mods/phys.jar", "phys", &["windows-x64", "linux-x64"]),
        jar("mods/intel.jar", "intel", &["macos-x64"]),
        jar(
            "mods/universal.jar",
            "universal",
            &["macos-x64", "macos-arm64"],
        ),
        jar("mods/win_helper.jar", "helper", &["windows-x64"]),
    ];
    let mac_problems = content::check_folder_for(
        &fabric_at("0.16.14"),
        &ContentLock::default(),
        &desktop_local,
        &[],
        mod_meta::HostTarget::MacosArm64,
    );
    let mac_found: Vec<(&str, &str, Vec<&str>)> = mac_problems
        .iter()
        .map(|p| {
            (
                p.kind.as_str(),
                p.titles[0].as_str(),
                p.versions.iter().map(String::as_str).collect(),
            )
        })
        .collect();
    assert_eq!(
        mac_found,
        [("other_platform", "intel.jar", vec!["macos-x64"])]
    );
}

#[test]
fn what_a_modpack_ships_as_it_is_is_no_problem() {
    // BattleArmory TACZ ships a Fabric mod its Forge skips, and Cataclysm without
    // the library it asks for: the author's choice, played as it is.
    let forge = |path: &str, id: &str, needs: &str| content::LocalJar {
        natives: mod_meta::Natives::default(),
        path: path.to_owned(),
        manifests: serde_json::from_value(json!([{
            "loader": "forge",
            "mods": [{"id": id, "version": "1.0"}],
            "needs": if needs.is_empty() {
                json!([])
            } else {
                json!([{"by": id, "id": needs, "versions": []}])
            },
        }]))
        .unwrap(),
    };
    let fabric_only = content::LocalJar {
        natives: mod_meta::Natives::default(),
        path: "mods/lights.jar".to_owned(),
        manifests: serde_json::from_value(fabric_jar("lights", "1", &[])).unwrap(),
    };
    let target = Target {
        game: "1.20.1".to_owned(),
        loader: Some(crate::loader::LoaderKind::Forge),
        loader_version: Some("1.20.1-47.4.0".to_owned()),
    };
    let entry = |path: &str| super::pack::PackEntry {
        path: path.to_owned(),
        sha256: "0".repeat(64),
    };
    let lock = ContentLock {
        pack: Some(super::pack::PackLock {
            project_id: id(10),
            version_id: id(11),
            title: "Pack".to_owned(),
            version_number: "1".to_owned(),
            icon: None,
            files: vec![entry("mods/cataclysm.jar"), entry("mods/lights.jar")],
            overrides: vec![entry("config/x.toml")],
            installed_at: 0,
            share: None,
            auto_update: false,
            declined: None,
            unfollowed: false,
            listed: None,
        }),
        ..ContentLock::default()
    };
    let host = mod_meta::HostTarget::WindowsX64;
    let mut local = vec![
        forge("mods/cataclysm.jar", "cataclysm", "lionfishapi"),
        fabric_only.clone(),
    ];
    assert!(content::check_folder_for(&target, &lock, &local, &[], host).is_empty());
    // A mod the player adds is checked as any.
    local.push(forge("mods/added.jar", "added", "nothere"));
    let kinds = |found: Vec<content::SetProblem>| -> Vec<String> {
        found.into_iter().map(|p| p.kind).collect()
    };
    assert_eq!(
        kinds(content::check_folder_for(&target, &lock, &local, &[], host)),
        ["missing"]
    );
    // Once a mod of the pack is out, the set is no longer the author's.
    local[1].path = "mods/lights.jar.disabled".to_owned();
    assert_eq!(
        kinds(content::check_folder_for(&target, &lock, &local, &[], host)),
        ["missing", "missing"]
    );
    // Without a pack, everything is said.
    local[1].path = "mods/lights.jar".to_owned();
    assert_eq!(
        kinds(content::check_folder_for(
            &target,
            &ContentLock::default(),
            &local,
            &[],
            host
        )),
        ["missing", "missing", "other_loader"]
    );
}

#[test]
fn native_info_distinguishes_optional_dll_mandatory_mismatch_and_manual_overrides() {
    let win_linux = json!({ "nativeTargets": ["windows-x64", "linux-x64"] });
    let (targets, overrides, compat, platforms) =
        super::native_info(&win_linux, mod_meta::HostTarget::MacosArm64);
    assert_eq!(targets, ["windows-x64", "linux-x64"]);
    assert!(overrides.is_empty());
    // Libraries for other systems alone say nothing about this one (CorgiLib).
    assert_eq!(compat, "ok");
    assert!(platforms.is_empty());

    // Single Windows `.dll` stays quiet on macOS, but flags Windows ARM64 and Android.
    let single_win = json!({ "nativeTargets": ["windows-x64"] });
    assert_eq!(
        super::native_info(&single_win, mod_meta::HostTarget::MacosArm64).2,
        "ok"
    );
    assert_eq!(
        super::native_info(&single_win, mod_meta::HostTarget::WindowsArm64).2,
        "likely_incompatible"
    );
    assert_eq!(
        super::native_info(&single_win, mod_meta::HostTarget::AndroidArm64).2,
        "pc_only"
    );

    // Manual override on a pure-Java mod emits `os_incompatible` with empty platforms.
    let manual = json!({ "incompatibleOs": ["macos-arm64", "android", "junk"] });
    let (_, overrides, compat, platforms) =
        super::native_info(&manual, mod_meta::HostTarget::MacosArm64);
    assert_eq!(overrides, ["android", "macos-arm64"]);
    assert_eq!(compat, "os_incompatible");
    assert!(platforms.is_empty());

    // Manual Android override even when an Android native is present still emits `os_incompatible`.
    let manual_android = json!({
        "nativeTargets": ["windows-x64", "android-arm64"],
        "incompatibleOs": ["android"]
    });
    let (_, _, compat, platforms) =
        super::native_info(&manual_android, mod_meta::HostTarget::AndroidArm64);
    assert_eq!(compat, "os_incompatible");
    assert!(platforms.is_empty());
}

#[test]
fn jars_the_launcher_did_not_install_give_their_own_name_and_version() {
    let jar = |path: &str, manifests: Value| content::LocalJar {
        natives: mod_meta::Natives::default(),
        path: path.to_owned(),
        manifests: serde_json::from_value(manifests).unwrap(),
    };
    let local = [
        jar("mods/mine.jar", fabric_jar("mine", "2.4.1", &[])),
        jar("mods/off.jar.disabled", fabric_jar("off", "1.0", &[])),
        // The launcher's: its name and version are the catalog's.
        jar("mods/library.jar", fabric_jar("library", "1.5", &[])),
        // Only a mod inside it, or none at all: nothing of its own.
        jar(
            "mods/bundle.jar",
            json!([{"loader": "fabric", "mods": [{"id": "inner", "version": "3", "name": "Inner", "nested": true}]}]),
        ),
        jar(
            "mods/bare.jar",
            json!([{"loader": "fabric", "mods": [{"id": "bare"}]}]),
        ),
        jar("mods/notes.zip", json!([])),
        // A modpack's file the catalog has no page for names itself, from
        // whichever of its descriptors gives a name.
        jar(
            "mods/ThermalExpansion-1.21.1-12.0.3.jar",
            json!([
                {"loader": "fabric", "mods": [{"id": "thermal_expansion", "version": "12.0.3"}]},
                {"loader": "forge", "mods": [{"id": "thermal_expansion", "name": "Thermal Expansion"}]}
            ]),
        ),
        jar(
            "mods/named.jar",
            json!([{"loader": "forge", "mods": [{"id": "named", "name": "Named"}]}]),
        ),
    ];
    let mut lock = ContentLock::default();
    lock.items.push(locked("mods/library.jar", 5, 50));
    let found = content::own_mods(&lock, &local);
    let own: Vec<(&str, Option<&str>, Option<&str>)> = found
        .iter()
        .map(|v| (v.path.as_str(), v.name.as_deref(), v.version.as_deref()))
        .collect();
    assert_eq!(
        own,
        [
            ("mods/mine.jar", None, Some("2.4.1")),
            ("mods/off.jar.disabled", None, Some("1.0")),
            (
                "mods/ThermalExpansion-1.21.1-12.0.3.jar",
                Some("Thermal Expansion"),
                Some("12.0.3")
            ),
            ("mods/named.jar", Some("Named"), None),
        ]
    );
}

#[test]
fn mods_known_not_to_start_together_are_named_before_a_launch() {
    let jar = |path: &str, manifests: Value| content::LocalJar {
        natives: mod_meta::Natives::default(),
        path: path.to_owned(),
        manifests: serde_json::from_value(manifests).unwrap(),
    };
    let optifine =
        json!([{"loader": "fabric", "mods": [{"id": "optifine", "side": "client"}], "needs": []}]);
    let local = [
        jar("mods/sodium.jar", fabric_jar("sodium", "0.6.13", &[])),
        jar("mods/OptiFine_1.21.1_HD_U_J1.jar", optifine),
    ];
    let lock = ContentLock::default();
    let problems = content::check_folder(
        &fabric_at("0.17.2"),
        &lock,
        &local,
        &mod_meta::clashes(),
        mod_meta::HostTarget::current(),
    );
    let found: Vec<(&str, &str, &str, Option<&str>)> = problems
        .iter()
        .map(|p| {
            (
                p.kind.as_str(),
                p.titles[0].as_str(),
                p.id.as_str(),
                p.from.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [(
            "breaks",
            "sodium.jar",
            "optifine",
            Some("OptiFine_1.21.1_HD_U_J1.jar")
        )]
    );
    // A pair the owner took off the list is no longer named.
    assert!(
        content::check_folder(
            &fabric_at("0.17.2"),
            &lock,
            &local,
            &[],
            mod_meta::HostTarget::current()
        )
        .is_empty()
    );
    // On its own, either one is fine.
    assert!(
        content::check_folder(
            &fabric_at("0.17.2"),
            &lock,
            &local[..1],
            &mod_meta::clashes(),
            mod_meta::HostTarget::current()
        )
        .is_empty()
    );
}

#[tokio::test]
async fn missing_and_incompatible_projects_stop_a_plan() {
    let mut fake = Fake::default();
    fake.add_project(1, "mod", "A");
    fake.add_project(2, "mod", "Needed");
    fake.add_project(3, "mod", "Enemy");
    let chosen = fake.add_version(
        10,
        1,
        "a.jar",
        json!({"dependencies": [
            {"kind": "required", "projectId": id(2)},
            {"kind": "required"},
            {"kind": "incompatible", "projectId": id(3)},
        ]}),
    );
    // Only for another loader.
    fake.add_version(20, 2, "needed.jar", json!({"loaders": ["neoforge"]}));
    let dir = tempfile::tempdir().unwrap();
    touch(dir.path(), "mods/enemy.jar.disabled");
    let lock = ContentLock {
        schema_version: 1,
        items: vec![locked("mods/enemy.jar", 3, 30)],
        pack: None,
        published: None,
        published_print: None,
        pinned: Vec::new(),
        walled: None,
        walled_for: Vec::new(),
    };
    let plan = content::plan(&fake, dir.path(), &fabric(), &lock, &wanted(&chosen), &[])
        .await
        .unwrap();
    assert!(!plan.ready());
    assert_eq!(plan.missing.len(), 2);
    assert_eq!(plan.missing[0].title.as_deref(), Some("Needed"));
    assert_eq!(plan.conflicts.len(), 1);
    assert_eq!(plan.conflicts[0].reason, "incompatible");
}

#[tokio::test]
async fn a_file_the_catalog_holds_back_is_not_installed() {
    let mut fake = Fake::default();
    fake.add_project(1, "mod", "A");
    let sha = hash(10);
    let held = fake.add_version(
        10,
        1,
        "a.jar",
        json!({"files": [{"name": "a.jar", "size": 100, "sha256": sha, "primary": true, "held": true,
                          "url": format!("https://files-mods.lapi.sh/f/{sha}/a.jar")}]}),
    );
    let file = &fake.versions[&held].files[0];
    assert!(file.held);
    // Even if an address came with it.
    assert!(file.url.is_none());
    let dir = tempfile::tempdir().unwrap();
    let plan = content::plan(
        &fake,
        dir.path(),
        &fabric(),
        &ContentLock::default(),
        &wanted(&held),
        &[],
    )
    .await
    .unwrap();
    assert!(!plan.ready());
    assert_eq!(plan.conflicts.len(), 1);
    assert_eq!(plan.conflicts[0].reason, "held");
    assert_eq!(plan.conflicts[0].title.as_deref(), Some("A"));
}

/// What a game in the sandbox may leave in its mods folder: a pipe, a link to a file
/// outside, a link to an endless device. The content view, pins and the checks on the
/// mods read none of them, and return at once.
#[cfg(unix)]
#[test]
fn the_mods_view_reads_no_link_or_pipe_the_game_left() {
    use sha1::Digest as _;
    let (dir, root, id) = instance();
    let game = root.game_dir(id);
    let outside = dir.path().join("outside.jar");
    fs::write(&outside, b"A1").unwrap();
    touch(&game, "mods/good.jar");
    fs::write(game.join("mods/a.jar"), b"A1").unwrap();
    assert!(content::pin(&root, id, "mods/a.jar", true).unwrap());
    let swaps: [fn(&Path, &Path); 3] = [
        |jar, outside| std::os::unix::fs::symlink(outside, jar).unwrap(),
        |jar, _| std::os::unix::fs::symlink("/dev/zero", jar).unwrap(),
        |jar, _| crate::test_script::fifo(jar),
    ];
    let installer = std::sync::Arc::new(content::Installer::new("0.0.0-test").unwrap());
    for (n, swap) in swaps.into_iter().enumerate() {
        let jar = game.join("mods/a.jar");
        let _ = fs::remove_file(&jar);
        swap(&jar, &outside);
        crate::test_script::fifo(game.join(format!("mods/f{n}.jar")));
        let (root, installer) = (root.clone(), std::sync::Arc::clone(&installer));
        let (sent, got) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let view = content::list(&root, id);
            let pins = content::pinned_now(&root.game_dir(id), &content::load_lock(&root, id));
            let pinned = content::pin(&root, id, "mods/a.jar", true);
            let harmful = HashSet::from([hex::encode(sha1::Sha1::digest(b"x"))]);
            let found = installer.harmful_files(&root, id, &harmful);
            let unknown = installer.unknown_files(&root, id);
            let jars = installer.local_jars(&root, id);
            let _ = sent.send((view, pins, pinned.is_err(), found, unknown, jars.len()));
        });
        let (view, pins, refused, found, unknown, jars) = got
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("returns at once");
        let names: Vec<&str> = view.items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["good.jar"], "{n}");
        assert!(pins.is_empty() && refused, "{n}");
        assert_eq!(found, ["mods/good.jar".to_owned()], "{n}");
        assert_eq!(unknown.len(), 1, "{n}");
        assert_eq!(jars, 1, "{n}");
    }
}

#[test]
fn harmful_files_are_found_by_their_sha1_on_or_off() {
    use sha1::Digest as _;
    let (_dir, root, id) = instance();
    let game = root.game_dir(id);
    fs::create_dir_all(game.join("mods")).unwrap();
    fs::write(game.join("mods/bad.jar.disabled"), b"bad").unwrap();
    fs::write(game.join("mods/good.jar"), b"good").unwrap();
    let installer = content::Installer::new("0.0.0-test").unwrap();
    let harmful = std::collections::HashSet::from([hex::encode(sha1::Sha1::digest(b"bad"))]);
    assert_eq!(
        installer.harmful_files(&root, id, &harmful),
        vec!["mods/bad.jar.disabled".to_owned()]
    );
    assert!(
        installer
            .harmful_files(&root, id, &std::collections::HashSet::new())
            .is_empty()
    );
}

#[tokio::test]
async fn mods_must_fit_the_installation() {
    let mut fake = Fake::default();
    fake.add_project(1, "mod", "A");
    let forge = fake.add_version(10, 1, "a.jar", json!({"loaders": ["forge"]}));
    let old = fake.add_version(11, 1, "b.jar", json!({"games": ["1.20.1"]}));
    let dir = tempfile::tempdir().unwrap();
    let lock = ContentLock::default();
    assert!(
        content::plan(&fake, dir.path(), &fabric(), &lock, &wanted(&forge), &[])
            .await
            .is_err()
    );
    assert!(
        content::plan(&fake, dir.path(), &fabric(), &lock, &wanted(&old), &[])
            .await
            .is_err()
    );
    let vanilla = Target {
        game: "1.21.1".to_owned(),
        loader: None,
        loader_version: None,
    };
    let fits = fake.add_version(12, 1, "c.jar", json!({}));
    assert!(
        content::plan(&fake, dir.path(), &vanilla, &lock, &wanted(&fits), &[])
            .await
            .is_err()
    );
    // Quilt runs Fabric's mods.
    let quilt = Target {
        game: "1.21.1".to_owned(),
        loader: Some(LoaderKind::Quilt),
        loader_version: None,
    };
    assert!(
        content::plan(&fake, dir.path(), &quilt, &lock, &wanted(&fits), &[])
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn packs_may_not_fit_with_a_warning() {
    let mut fake = Fake::default();
    fake.add_project(1, "resourcepack", "Faithful");
    let v = fake.add_version(
        10,
        1,
        "faithful.zip",
        json!({"games": ["1.20.1"], "loaders": ["minecraft"]}),
    );
    let dir = tempfile::tempdir().unwrap();
    let vanilla = Target {
        game: "1.21.1".to_owned(),
        loader: None,
        loader_version: None,
    };
    let plan = content::plan(
        &fake,
        dir.path(),
        &vanilla,
        &ContentLock::default(),
        &wanted(&v),
        &[],
    )
    .await
    .unwrap();
    assert_eq!(plan.misfit, Some(Misfit::WrongGame));
    assert_eq!(plan.items[0].path, "resourcepacks/faithful.zip");
}

#[tokio::test]
async fn an_add_on_brings_its_base_pack_and_lies_on_it() {
    let mut fake = Fake::default();
    fake.add_project(1, "resourcepack", "Golden Days Alpha");
    fake.add_project(2, "resourcepack", "Golden Days Base");
    fake.add_project(3, "mod", "Entity Texture Features");
    fake.add_project(4, "mod", "Gone");
    let addon = fake.add_version(
        10,
        1,
        "golden-alpha.zip",
        json!({"loaders": ["minecraft"], "dependencies": [
            {"kind": "required", "projectId": id(2)},
            {"kind": "required", "projectId": id(3)},
            {"kind": "required", "projectId": id(4)},
            {"kind": "required"},
        ]}),
    );
    fake.add_version(20, 2, "golden-base.zip", json!({"loaders": ["minecraft"]}));
    fake.add_version(30, 3, "etf.jar", json!({}));
    let dir = tempfile::tempdir().unwrap();
    let plan = content::plan(
        &fake,
        dir.path(),
        &fabric(),
        &ContentLock::default(),
        &wanted(&addon),
        &[],
    )
    .await
    .unwrap();
    // What has no version here, or no page, leaves the pack to go in as before.
    assert!(plan.ready(), "{plan:?}");
    let mut paths: Vec<(&str, &str, bool)> = plan
        .items
        .iter()
        .map(|i| (i.path.as_str(), i.kind.as_str(), i.dependency))
        .collect();
    paths.sort();
    assert_eq!(
        paths,
        [
            ("mods/etf.jar", "mod", true),
            ("resourcepacks/golden-alpha.zip", "resourcepack", false),
            ("resourcepacks/golden-base.zip", "resourcepack", true),
        ]
    );
    assert_eq!(plan.packs_on, ["golden-base.zip", "golden-alpha.zip"]);

    // Without a loader the mod cannot come; the base still does.
    let vanilla = Target {
        game: "1.21.1".to_owned(),
        loader: None,
        loader_version: None,
    };
    let plan = content::plan(
        &fake,
        dir.path(),
        &vanilla,
        &ContentLock::default(),
        &wanted(&addon),
        &[],
    )
    .await
    .unwrap();
    assert!(plan.ready(), "{plan:?}");
    let names: Vec<&str> = plan.items.iter().map(|i| i.file_name.as_str()).collect();
    assert_eq!(names, ["golden-alpha.zip", "golden-base.zip"]);
}

#[tokio::test]
async fn a_base_pack_there_already_is_turned_on_under_the_add_on() {
    let mut fake = Fake::default();
    fake.add_project(1, "resourcepack", "Golden Days Alpha");
    fake.add_project(2, "resourcepack", "Golden Days Base");
    let addon = fake.add_version(
        10,
        1,
        "golden-alpha.zip",
        json!({"loaders": ["minecraft"], "dependencies": [
            {"kind": "required", "projectId": id(2)},
        ]}),
    );
    fake.add_version(20, 2, "golden-base.zip", json!({"loaders": ["minecraft"]}));
    let dir = tempfile::tempdir().unwrap();
    touch(dir.path(), "resourcepacks/golden-base.zip.disabled");
    let mut lock = ContentLock::default();
    let mut base = locked("resourcepacks/golden-base.zip", 2, 20);
    base.kind = "resourcepack".to_owned();
    lock.items.push(base);
    let plan = content::plan(&fake, dir.path(), &fabric(), &lock, &wanted(&addon), &[])
        .await
        .unwrap();
    let names: Vec<&str> = plan.items.iter().map(|i| i.file_name.as_str()).collect();
    assert_eq!(names, ["golden-alpha.zip"]);
    assert_eq!(plan.turn_on.len(), 1);
    assert_eq!(plan.packs_on, ["golden-base.zip", "golden-alpha.zip"]);

    // A pack on its own is left for the player to turn on, as before.
    fake.add_project(5, "resourcepack", "Faithful");
    let alone = fake.add_version(50, 5, "faithful.zip", json!({"loaders": ["minecraft"]}));
    let plan = content::plan(&fake, dir.path(), &fabric(), &lock, &wanted(&alone), &[])
        .await
        .unwrap();
    assert!(plan.packs_on.is_empty());
}

#[tokio::test]
async fn kinds_without_a_place_are_refused() {
    let mut fake = Fake::default();
    fake.add_project(1, "modpack", "Pack");
    fake.add_project(2, "datapack", "Data");
    fake.add_project(3, "mod", "Bad name");
    let pack = fake.add_version(10, 1, "pack.mrpack", json!({}));
    let data = fake.add_version(11, 2, "data.zip", json!({}));
    let bad = fake.add_version(12, 3, "CON.jar", json!({}));
    let dir = tempfile::tempdir().unwrap();
    let lock = ContentLock::default();
    let target = fabric();
    assert!(
        content::plan(&fake, dir.path(), &target, &lock, &wanted(&pack), &[])
            .await
            .is_err()
    );
    // A data pack needs an existing world with a plain name.
    assert!(
        content::plan(&fake, dir.path(), &target, &lock, &wanted(&data), &[])
            .await
            .is_err()
    );
    for world in ["../x", "nope"] {
        let w = Wanted {
            version: &data,
            world: Some(world),
            replaces: None,
        };
        assert!(
            content::plan(&fake, dir.path(), &target, &lock, &w, &[])
                .await
                .is_err(),
            "{world}"
        );
    }
    fs::create_dir_all(dir.path().join("saves/World")).unwrap();
    let w = Wanted {
        version: &data,
        world: Some("World"),
        replaces: None,
    };
    let plan = content::plan(&fake, dir.path(), &target, &lock, &w, &[])
        .await
        .unwrap();
    assert_eq!(plan.items[0].path, "saves/World/datapacks/data.zip");
    assert!(
        content::plan(&fake, dir.path(), &target, &lock, &wanted(&bad), &[])
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_mods_data_pack_version_goes_into_a_world() {
    let mut fake = Fake::default();
    fake.add_project(1, "mod", "Terralith");
    let jar = fake.add_version(10, 1, "terralith.jar", json!({}));
    let zip = fake.add_version(11, 1, "terralith.zip", json!({"loaders": ["datapack"]}));
    assert_eq!(
        content::install_kind("mod", &fake.versions[&zip]),
        "datapack"
    );
    assert_eq!(content::install_kind("mod", &fake.versions[&jar]), "mod");
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("saves/World")).unwrap();
    touch(dir.path(), "mods/terralith.jar");
    let lock = ContentLock {
        schema_version: 1,
        items: vec![locked("mods/terralith.jar", 1, 10)],
        pack: None,
        published: None,
        published_print: None,
        pinned: Vec::new(),
        walled: None,
        walled_for: Vec::new(),
    };
    // A world to go into is needed, as for any data pack.
    assert!(
        content::plan(&fake, dir.path(), &fabric(), &lock, &wanted(&zip), &[])
            .await
            .is_err()
    );
    let w = Wanted {
        version: &zip,
        world: Some("World"),
        replaces: None,
    };
    let plan = content::plan(&fake, dir.path(), &fabric(), &lock, &w, &[])
        .await
        .unwrap();
    assert!(plan.ready());
    assert_eq!(plan.items[0].path, "saves/World/datapacks/terralith.zip");
    assert_eq!(plan.items[0].kind, "datapack");
    // The mod stays.
    assert_eq!(plan.items[0].replaces, None);
    // And on a vanilla installation, where the mod could not run.
    let vanilla = Target {
        game: "1.21.1".to_owned(),
        loader: None,
        loader_version: None,
    };
    let plan = content::plan(&fake, dir.path(), &vanilla, &lock, &w, &[])
        .await
        .unwrap();
    assert_eq!(plan.misfit, None);

    // Updates: the data pack to the next data pack, the mod to the next jar.
    let newer_zip = fake.add_version(12, 1, "terralith-2.zip", json!({"loaders": ["datapack"]}));
    let newer_jar = fake.add_version(13, 1, "terralith-2.jar", json!({}));
    touch(dir.path(), "saves/World/datapacks/terralith.zip");
    let mut pack = locked("saves/World/datapacks/terralith.zip", 1, 11);
    pack.kind = "datapack".to_owned();
    let lock = ContentLock {
        schema_version: 1,
        items: vec![locked("mods/terralith.jar", 1, 10), pack],
        pack: None,
        published: None,
        published_print: None,
        pinned: Vec::new(),
        walled: None,
        walled_for: Vec::new(),
    };
    let offers = content::updates(&fake, &fabric(), &lock, &[], dir.path())
        .await
        .unwrap();
    let to = |path: &str| {
        offers
            .iter()
            .find(|o| o.path == path)
            .map(|o| o.to_version_id.clone())
    };
    assert_eq!(to("mods/terralith.jar"), Some(newer_jar));
    assert_eq!(to("saves/World/datapacks/terralith.zip"), Some(newer_zip));
}

#[tokio::test]
async fn a_data_pack_in_one_world_leaves_another_worlds_be() {
    let mut fake = Fake::default();
    fake.add_project(2, "datapack", "Data");
    let data = fake.add_version(11, 2, "data.zip", json!({"loaders": ["datapack"]}));
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("saves/B")).unwrap();
    touch(dir.path(), "saves/A/datapacks/data.zip");
    let mut in_a = locked("saves/A/datapacks/data.zip", 2, 11);
    in_a.kind = "datapack".to_owned();
    let lock = ContentLock {
        schema_version: 1,
        items: vec![in_a],
        pack: None,
        published: None,
        published_print: None,
        pinned: Vec::new(),
        walled: None,
        walled_for: Vec::new(),
    };
    let w = Wanted {
        version: &data,
        world: Some("B"),
        replaces: None,
    };
    let plan = content::plan(&fake, dir.path(), &fabric(), &lock, &w, &[])
        .await
        .unwrap();
    assert_eq!(plan.items[0].path, "saves/B/datapacks/data.zip");
    assert_eq!(plan.items[0].replaces, None);
}

#[tokio::test]
async fn files_of_the_player_are_never_overwritten() {
    let mut fake = Fake::default();
    fake.add_project(1, "mod", "A");
    let v = fake.add_version(10, 1, "a.jar", json!({}));
    let dir = tempfile::tempdir().unwrap();
    touch(dir.path(), "mods/a.jar");
    let lock = ContentLock::default();
    let plan = content::plan(&fake, dir.path(), &fabric(), &lock, &wanted(&v), &[])
        .await
        .unwrap();
    assert_eq!(plan.conflicts.len(), 1);
    assert_eq!(plan.conflicts[0].reason, "name_taken");
    // Unless the player chose to update that file.
    let w = Wanted {
        version: &v,
        world: None,
        replaces: Some("mods/a.jar"),
    };
    let plan = content::plan(&fake, dir.path(), &fabric(), &lock, &w, &[])
        .await
        .unwrap();
    assert!(plan.ready());
    assert_eq!(plan.items[0].replaces.as_deref(), Some("mods/a.jar"));
    // The file to replace must be content.
    let w = Wanted {
        version: &v,
        world: None,
        replaces: Some("../options.txt"),
    };
    assert!(
        content::plan(&fake, dir.path(), &fabric(), &lock, &w, &[])
            .await
            .is_err()
    );
}

#[tokio::test]
async fn an_update_replaces_the_launchers_own_file() {
    let mut fake = Fake::default();
    fake.add_project(1, "mod", "A");
    fake.add_version(10, 1, "a-1.jar", json!({}));
    let new = fake.add_version(11, 1, "a-2.jar", json!({}));
    let dir = tempfile::tempdir().unwrap();
    touch(dir.path(), "mods/a-1.jar.disabled");
    let lock = ContentLock {
        schema_version: 1,
        items: vec![locked("mods/a-1.jar", 1, 10)],
        pack: None,
        published: None,
        published_print: None,
        pinned: Vec::new(),
        walled: None,
        walled_for: Vec::new(),
    };
    let plan = content::plan(&fake, dir.path(), &fabric(), &lock, &wanted(&new), &[])
        .await
        .unwrap();
    assert!(plan.ready());
    assert_eq!(plan.items[0].replaces.as_deref(), Some("mods/a-1.jar"));

    let offers = content::updates(&fake, &fabric(), &lock, &[], dir.path())
        .await
        .unwrap();
    assert_eq!(offers.len(), 1);
    assert_eq!(offers[0].path, "mods/a-1.jar.disabled");
    assert_eq!(offers[0].to_version_id, new);
}

#[tokio::test]
async fn the_players_files_are_recognized_by_hash() {
    let mut fake = Fake::default();
    fake.add_project(1, "mod", "A");
    let v = fake.add_version(10, 1, "a.jar", json!({}));
    let files = vec![
        ("mods/mine.jar".to_owned(), hash(10)),
        ("mods/other.jar".to_owned(), hash(99)),
    ];
    let found = content::identify(&fake, &files).await.unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, "mods/mine.jar");
    assert_eq!(found[0].version_id, v);
    // Named as the catalog shows it, a modpack's file as well as the player's.
    assert_eq!(found[0].title.as_deref(), Some("A"));
    assert_eq!(found[0].version_number.as_deref(), Some("10.0"));
}

#[test]
fn files_found_by_hash_from_junk_are_dropped_or_cleaned() {
    let sha1 = "ab".repeat(20);
    let asked = [&sha1];
    let found = Found::from(
        &json!({
            "hash": sha1, "projectId": id(1), "versionId": id(2),
            "title": "Sodium\u{1b}[2J\nExtra", "iconThumb": PICTURE, "versionNumber": "0.6\n",
        }),
        &asked,
    )
    .unwrap();
    assert_eq!(found.title.as_deref(), Some("Sodium[2J Extra"));
    assert_eq!(found.icon.as_deref(), Some(PICTURE));
    assert_eq!(found.version_number.as_deref(), Some("0.6"));
    // A hidden project's file: known, not named.
    let found = Found::from(
        &json!({"hash": sha1, "projectId": id(1), "versionId": id(2), "title": null}),
        &asked,
    )
    .unwrap();
    assert_eq!(
        (found.title, found.icon, found.version_number),
        (None, None, None)
    );
    let found = Found::from(
        &json!({
            "hash": sha1, "projectId": id(1), "versionId": id(2), "title": "   ",
            "iconThumb": "https://evil.example/i.png", "versionNumber": "x".repeat(500),
        }),
        &asked,
    )
    .unwrap();
    assert_eq!(found.title, None);
    assert_eq!(found.icon, None);
    assert_eq!(found.version_number.map(|n| n.chars().count()), Some(128));
    // Not asked for, or not the catalog's IDs.
    for junk in [
        json!({"hash": "cd".repeat(20), "projectId": id(1), "versionId": id(2)}),
        json!({"hash": sha1, "projectId": "../x", "versionId": id(2)}),
        json!({"hash": sha1, "projectId": id(1), "versionId": 7}),
        json!(null),
    ] {
        assert!(Found::from(&junk, &asked).is_none(), "{junk}");
    }
}

// ----- the game folder -----

fn instance() -> (tempfile::TempDir, DataRoot, InstanceId) {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    let id = InstanceId::generate();
    fs::create_dir_all(root.game_dir(id)).unwrap();
    (dir, root, id)
}

#[tokio::test]
async fn the_launcher_skins_mod_is_marked_and_never_offered_an_update() {
    let (_dir, root, iid) = instance();
    let game = root.game_dir(iid);
    touch(&game, "mods/fenekskins-fabric-1.20.2-1.21.1-1.0.39.jar");
    touch(&game, "mods/other.jar");
    let view = content::list(&root, iid);
    let marked: Vec<(&str, bool)> = view
        .items
        .iter()
        .map(|i| (i.path.as_str(), i.launcher_mod))
        .collect();
    assert_eq!(
        marked,
        [
            ("mods/fenekskins-fabric-1.20.2-1.21.1-1.0.39.jar", true),
            ("mods/other.jar", false)
        ]
    );
    for (path, ours) in [
        ("mods/fenekskins-fabric-1.21.1-1.0.39.jar", true),
        ("mods/FenekSkins-forge-1.21.1-1.0.39.jar.disabled", true),
        ("mods/sub/fenekskins-fabric-1.21.1-1.0.39.jar", false),
        ("resourcepacks/fenekskins-x.jar", false),
        ("mods/fenekskins-.jar", false),
        ("mods/fenekskins-notes.txt", false),
    ] {
        assert_eq!(content::is_launcher_mod(path), ours, "{path}");
    }

    // The catalog knows the jar and has a newer one: the launcher updates it itself.
    let mut fake = Fake::default();
    fake.add_project(1, "mod", "Fenek Skins");
    fake.add_version(
        2,
        1,
        "fenekskins-fabric-1.20.2-1.21.1-1.0.38.jar",
        json!({}),
    );
    fake.add_version(
        3,
        1,
        "fenekskins-fabric-1.20.2-1.21.1-1.0.39.jar",
        json!({}),
    );
    let identified = [content::Identified {
        path: "mods/fenekskins-fabric-1.20.2-1.21.1-1.0.38.jar".to_owned(),
        project_id: id(1),
        version_id: id(2),
        title: None,
        icon: None,
        version_number: None,
        source: None,
    }];
    let offers = content::updates(
        &fake,
        &fabric(),
        &ContentLock::default(),
        &identified,
        &game,
    )
    .await
    .unwrap();
    assert!(offers.is_empty(), "{offers:?}");
    // The same file under another name would be offered the newer one.
    let mut other = identified[0].clone();
    other.path = "mods/other.jar".to_owned();
    let offers = content::updates(&fake, &fabric(), &ContentLock::default(), &[other], &game)
        .await
        .unwrap();
    assert_eq!(offers.len(), 1, "{offers:?}");
}

#[test]
fn the_content_view_lists_only_content() {
    let (_dir, root, id) = instance();
    let game = root.game_dir(id);
    touch(&game, "mods/a.jar");
    touch(&game, "mods/b.jar.disabled");
    touch(&game, "mods/notes.txt");
    touch(&game, "mods/.hidden.jar");
    touch(&game, "resourcepacks/pack.zip");
    fs::create_dir_all(game.join("shaderpacks/BSL")).unwrap();
    fs::create_dir_all(game.join("saves/World")).unwrap();
    // A lock edited by hand: a source the catalog does not name, a broken hash.
    let mut b = locked("mods/b.jar", 1, 10);
    b.source = Some("<evil>".to_owned());
    let mut pack = locked("resourcepacks/pack.zip", 2, 20);
    pack.sha256 = "../../x".to_owned();
    let lock = ContentLock {
        schema_version: 1,
        items: vec![b, pack],
        pack: None,
        published: None,
        published_print: None,
        pinned: Vec::new(),
        walled: None,
        walled_for: Vec::new(),
    };
    crate::storage::document::save(
        &root.instance_dir(id).join("content.lock.json"),
        &lock,
        None,
    )
    .unwrap();
    let view = content::list(&root, id);
    assert!(view.items.iter().all(|i| i.source.is_none()));
    assert_eq!(
        content::unsourced_files(&root, id),
        [("mods/b.jar.disabled".to_owned(), hash(10))]
    );
    let paths: Vec<&str> = view.items.iter().map(|i| i.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "mods/a.jar",
            "mods/b.jar.disabled",
            "resourcepacks/pack.zip",
            "shaderpacks/BSL"
        ]
    );
    let b = &view.items[1];
    assert!(!b.enabled);
    assert_eq!(b.name, "b.jar");
    assert_eq!(b.title.as_deref(), Some("Project 1"));
    assert!(view.items[3].directory);
    assert_eq!(view.worlds, ["World"]);
}

#[test]
fn installed_content_is_found_across_installations() {
    let (_dir, root, first) = instance();
    let second = InstanceId::generate();
    touch(&root.game_dir(first), "mods/sodium-fabric-0.6.jar");
    touch(&root.game_dir(first), "mods/lithium.jar.disabled");
    touch(&root.game_dir(second), "mods/b.jar");
    touch(&root.game_dir(second), "shaderpacks/Sodium Shaders.zip");
    let lock = ContentLock {
        schema_version: 1,
        items: vec![locked("mods/b.jar", 1, 10)],
        pack: None,
        published: None,
        published_print: None,
        pinned: Vec::new(),
        walled: None,
        walled_for: Vec::new(),
    };
    crate::storage::document::save(
        &root.instance_dir(second).join("content.lock.json"),
        &lock,
        None,
    )
    .unwrap();
    let instances = [(first, "Fabric".to_owned()), (second, "Forge".to_owned())];
    let find = |text: &str, project: Option<&str>| -> Vec<(String, String)> {
        let query = content::InstalledQuery::new(text, project)
            .unwrap()
            .unwrap();
        content::find_installed(&root, &instances, &query)
            .into_iter()
            .map(|m| (m.instance_name, m.item.path))
            .collect()
    };
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    assert_eq!(
        find("SODIUM", None),
        [
            pair("Fabric", "mods/sodium-fabric-0.6.jar"),
            pair("Forge", "shaderpacks/Sodium Shaders.zip")
        ]
    );
    // Every word, in the title from the catalog or the file name.
    assert_eq!(
        find("sodium fabric", None),
        [pair("Fabric", "mods/sodium-fabric-0.6.jar")]
    );
    assert_eq!(find("project 1", None), [pair("Forge", "mods/b.jar")]);
    assert_eq!(
        find("lithium", None),
        [pair("Fabric", "mods/lithium.jar.disabled")]
    );
    // A catalog project wherever it is installed.
    let one = id(1);
    assert_eq!(find("", Some(&one)), [pair("Forge", "mods/b.jar")]);
    assert!(find("sodium", Some(&one)).is_empty());
    // Nothing to look for, or a project that cannot be one.
    assert_eq!(content::InstalledQuery::new("  \t ", None).unwrap(), None);
    assert!(content::InstalledQuery::new("x", Some("../a")).is_err());
    assert!(content::InstalledQuery::new(&"x ".repeat(10_000), None).is_ok());
}

#[test]
fn files_are_turned_off_on_and_removed() {
    let (_dir, root, id) = instance();
    let game = root.game_dir(id);
    touch(&game, "mods/a.jar");
    content::set_enabled(&root, id, "mods/a.jar", false).unwrap();
    assert!(game.join("mods/a.jar.disabled").is_file());
    // Asking again changes nothing.
    content::set_enabled(&root, id, "mods/a.jar.disabled", false).unwrap();
    content::set_enabled(&root, id, "mods/a.jar.disabled", true).unwrap();
    assert!(game.join("mods/a.jar").is_file());
    // A name already taken is not overwritten.
    touch(&game, "mods/a.jar.disabled");
    assert!(content::set_enabled(&root, id, "mods/a.jar", false).is_err());
    assert!(content::set_enabled(&root, id, "mods/none.jar", false).is_err());
    assert!(content::set_enabled(&root, id, "../options.txt", false).is_err());

    let lock = ContentLock {
        schema_version: 1,
        items: vec![locked("mods/a.jar", 1, 10)],
        pack: None,
        published: None,
        published_print: None,
        pinned: Vec::new(),
        walled: None,
        walled_for: Vec::new(),
    };
    crate::storage::document::save(
        &root.instance_dir(id).join("content.lock.json"),
        &lock,
        None,
    )
    .unwrap();
    content::remove(&root, id, "mods/a.jar").unwrap();
    assert!(!game.join("mods/a.jar").exists());
    assert!(content::load_lock(&root, id).items.is_empty());
    // Folders and anything outside stay.
    fs::create_dir_all(game.join("shaderpacks/BSL")).unwrap();
    assert!(content::remove(&root, id, "shaderpacks/BSL").is_err());
    touch(&game, "options.txt");
    assert!(content::remove(&root, id, "options.txt").is_err());
    assert!(game.join("options.txt").is_file());
}

#[cfg(unix)]
#[test]
fn links_are_not_followed() {
    let (dir, root, id) = instance();
    let game = root.game_dir(id);
    let outside = dir.path().join("outside.jar");
    fs::write(&outside, b"keep").unwrap();
    fs::create_dir_all(game.join("mods")).unwrap();
    std::os::unix::fs::symlink(&outside, game.join("mods/link.jar")).unwrap();
    assert!(content::list(&root, id).items.is_empty());
    assert!(content::remove(&root, id, "mods/link.jar").is_err());
    assert!(content::set_enabled(&root, id, "mods/link.jar", false).is_err());
    assert!(outside.is_file());
}

fn known(path: &str, project: u8, version: u8) -> content::Identified {
    content::Identified {
        path: path.to_owned(),
        project_id: id(project),
        version_id: id(version),
        title: None,
        icon: None,
        version_number: None,
        source: None,
    }
}

#[tokio::test]
async fn what_is_there_already_is_used_and_turned_on_when_off() {
    let mut fake = Fake::default();
    for (n, title) in [
        (1, "A"),
        (2, "Library"),
        (3, "Off library"),
        (4, "Ours off"),
        (5, "Enemy"),
    ] {
        fake.add_project(n, "mod", title);
    }
    let chosen = fake.add_version(
        10,
        1,
        "a.jar",
        json!({"dependencies": [
            {"kind": "required", "projectId": id(2)},
            {"kind": "required", "projectId": id(3)},
            {"kind": "required", "projectId": id(4)},
        ]}),
    );
    for (v, p) in [(20, 2), (30, 3), (40, 4)] {
        fake.add_version(v, p, &format!("lib-{p}.jar"), json!({}));
    }
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path();
    // The player's own copies, one turned off; one the launcher put there,
    // turned off; and the player's older copy of the chosen mod.
    touch(game, "mods/my-library.jar");
    touch(game, "mods/my-off-library.jar.disabled");
    touch(game, "mods/lib-4.jar.disabled");
    touch(game, "mods/a-old.jar");
    let lock = ContentLock {
        schema_version: 1,
        items: vec![locked("mods/lib-4.jar", 4, 40)],
        pack: None,
        published: None,
        published_print: None,
        pinned: Vec::new(),
        walled: None,
        walled_for: Vec::new(),
    };
    let identified = [
        known("mods/my-library.jar", 2, 21),
        known("mods/my-off-library.jar.disabled", 3, 31),
        known("mods/a-old.jar", 1, 11),
    ];
    let plan = content::plan(&fake, game, &fabric(), &lock, &wanted(&chosen), &identified)
        .await
        .unwrap();
    assert!(plan.ready(), "{plan:?}");
    // Nothing brought twice; the old copy of the chosen mod goes.
    let names: Vec<&str> = plan.items.iter().map(|i| i.file_name.as_str()).collect();
    assert_eq!(names, ["a.jar"]);
    assert_eq!(plan.items[0].replaces.as_deref(), Some("mods/a-old.jar"));
    let on: Vec<&str> = plan.turn_on.iter().map(|t| t.path.as_str()).collect();
    assert_eq!(
        on,
        [
            "mods/my-off-library.jar.disabled",
            "mods/lib-4.jar.disabled"
        ]
    );

    // A project that does not work with the chosen one is seen in the
    // player's files too.
    let enemy = fake.add_version(
        12,
        1,
        "a2.jar",
        json!({"dependencies": [{"kind": "incompatible", "projectId": id(5)}]}),
    );
    touch(game, "mods/enemy.jar");
    let plan = content::plan(
        &fake,
        game,
        &fabric(),
        &ContentLock::default(),
        &wanted(&enemy),
        &[known("mods/enemy.jar", 5, 50)],
    )
    .await
    .unwrap();
    assert_eq!(plan.conflicts.len(), 1, "{plan:?}");
    assert_eq!(plan.conflicts[0].reason, "incompatible");
    assert_eq!(plan.conflicts[0].path, "mods/enemy.jar");
}

#[tokio::test]
async fn an_install_turns_on_what_it_needs() {
    let mut fake = Fake::default();
    fake.add_project(1, "mod", "A");
    fake.add_project(2, "mod", "Library");
    let chosen = fake.add_version(
        10,
        1,
        "a.jar",
        json!({"dependencies": [{"kind": "required", "projectId": id(2)}],
               "source": "modrinth"}),
    );
    fake.add_version(20, 2, "lib.jar", json!({"source": "curseforge"}));
    let (_dir, root, instance_id) = instance();
    let game = root.game_dir(instance_id);
    // The chosen file is there already, so nothing is downloaded.
    touch(&game, "mods/a.jar");
    touch(&game, "mods/lib.jar.disabled");
    let mut lock = ContentLock {
        schema_version: 1,
        items: vec![locked("mods/a.jar", 1, 10), locked("mods/lib.jar", 2, 20)],
        pack: None,
        published: None,
        published_print: None,
        pinned: Vec::new(),
        walled: None,
        walled_for: Vec::new(),
    };
    lock.items[1].dependency = true;
    content::save_lock(&root, instance_id, &lock).unwrap();
    // Installed before the lock noted sources: asked by their SHA-256.
    assert_eq!(
        content::unsourced_files(&root, instance_id),
        [
            ("mods/a.jar".to_owned(), hash(10)),
            ("mods/lib.jar.disabled".to_owned(), hash(20))
        ]
    );
    let plan = content::plan(&fake, &game, &fabric(), &lock, &wanted(&chosen), &[])
        .await
        .unwrap();
    assert!(plan.items[0].present && plan.total_bytes == 0, "{plan:?}");
    let installer = content::Installer::new("0.0.0-test").unwrap();
    installer
        .install(
            &fake,
            &root,
            instance_id,
            plan,
            &crate::download::CancelToken::new(),
            &|_| {},
        )
        .await
        .unwrap();
    assert!(game.join("mods/lib.jar").is_file());
    assert!(!game.join("mods/lib.jar.disabled").exists());
    // The lock now says what the chosen mod requires.
    let lock = content::load_lock(&root, instance_id);
    let a = lock.items.iter().find(|i| i.path == "mods/a.jar").unwrap();
    assert_eq!(a.requires.as_deref(), Some(&[id(2)][..]));
    // And where the version it installed came from, for the list; the library
    // was only turned on, so the catalog is still asked about it.
    let sources: Vec<(String, Option<String>)> = content::list(&root, instance_id)
        .items
        .into_iter()
        .map(|i| (i.path, i.source))
        .collect();
    assert_eq!(
        sources,
        [
            ("mods/a.jar".to_owned(), Some("modrinth".to_owned())),
            ("mods/lib.jar".to_owned(), None)
        ]
    );
    assert_eq!(
        content::unsourced_files(&root, instance_id),
        [("mods/lib.jar".to_owned(), hash(20))]
    );
}

#[tokio::test]
async fn turning_off_or_removing_a_mod_says_who_needs_it_and_what_goes_unused() {
    let (_dir, root, instance_id) = instance();
    let game = root.game_dir(instance_id);
    let mut items = Vec::new();
    // (path, project, requires, dependency, on)
    for (path, n, requires, dependency, on) in [
        ("mods/a.jar", 1, vec![2, 5], false, true),
        ("mods/c.jar", 3, vec![2], false, true),
        ("mods/b.jar", 2, vec![], true, true),
        ("mods/e.jar", 5, vec![6], true, true),
        ("mods/f.jar", 6, vec![], true, true),
        ("mods/g.jar", 7, vec![8], false, false),
        ("mods/h.jar", 8, vec![], true, true),
    ] {
        touch(
            &game,
            &if on {
                path.to_owned()
            } else {
                format!("{path}.disabled")
            },
        );
        let mut item = locked(path, n, 100 + n);
        item.requires = Some(requires.into_iter().map(id).collect());
        item.dependency = dependency;
        items.push(item);
    }
    content::save_lock(
        &root,
        instance_id,
        &ContentLock {
            schema_version: 1,
            items,
            pack: None,
            published: None,
            published_print: None,
            pinned: Vec::new(),
            walled: None,
            walled_for: Vec::new(),
        },
    )
    .unwrap();
    // The player's own mod, which the catalog knows requires B.
    touch(&game, "mods/mine.jar");
    let mut fake = Fake::default();
    fake.add_version(
        90,
        9,
        "mine.jar",
        json!({"dependencies": [{"kind": "required", "projectId": id(2)}]}),
    );
    let mine = [known("mods/mine.jar", 9, 90)];
    let installer = content::Installer::new("0.0.0-test").unwrap();
    let ask = |path: &'static str, online: bool| {
        let (installer, root, fake, mine) = (&installer, &root, &fake, &mine);
        async move {
            installer
                .needed_by(
                    online.then_some(fake),
                    root,
                    instance_id,
                    if online { mine } else { &[] },
                    path,
                )
                .await
        }
    };

    let b = ask("mods/b.jar", true).await;
    assert_eq!(b.needed_by, ["Project 1", "Project 3", "mine.jar"]);
    // Without the catalog, what the launcher noted.
    assert_eq!(
        ask("mods/b.jar", false).await.needed_by,
        ["Project 1", "Project 3"]
    );
    // Removing A leaves E and F unused; B is still needed by C.
    let a = ask("mods/a.jar", true).await;
    assert!(a.needed_by.is_empty());
    let unused: Vec<&str> = a.unused.iter().map(|u| u.path.as_str()).collect();
    assert_eq!(unused, ["mods/e.jar", "mods/f.jar"]);
    assert_eq!(ask("mods/f.jar", true).await.needed_by, ["Project 5"]);
    // A mod turned off needs nothing now, but what it needs stays for it.
    assert!(ask("mods/h.jar", true).await.needed_by.is_empty());
    let g = ask("mods/g.jar.disabled", true).await;
    assert_eq!(g.unused.len(), 1);
    assert_eq!(g.unused[0].path, "mods/h.jar");
    // Something the catalog does not know.
    touch(&game, "mods/unknown.jar");
    assert_eq!(
        ask("mods/unknown.jar", true).await,
        content::NeededBy::default()
    );
}

#[test]
fn one_change_per_installation_at_a_time() {
    let installer = content::Installer::new("0.0.0-test").unwrap();
    let id = InstanceId::generate();
    let claim = installer.claim(id).unwrap();
    assert!(installer.claim(id).is_err());
    assert!(installer.ensure_idle(id).is_err());
    assert!(installer.claim(InstanceId::generate()).is_ok());
    assert!(installer.cancel(id));
    assert!(claim.cancel.is_cancelled());
    drop(claim);
    assert!(installer.ensure_idle(id).is_ok());
    assert!(!installer.cancel(id));
}

#[test]
fn an_unfinished_crash_search_keeps_its_installation() {
    let dir = tempfile::tempdir().unwrap();
    let installer = content::Installer::new("0.0.0-test").unwrap();
    let (searched, other) = (InstanceId::generate(), InstanceId::generate());
    let instance = dir.path().to_path_buf();
    installer.set_searching(Box::new(move |id| {
        id == searched && crate::bisect::unfinished(&instance)
    }));
    // A second check is ignored.
    installer.set_searching(Box::new(|_| true));
    assert!(installer.claim(searched).is_ok());
    assert!(installer.claim(other).is_ok());

    std::fs::write(dir.path().join("bisect.json"), b"{}").unwrap();
    let refused = installer.claim(searched).err().unwrap();
    assert_eq!(refused.code, crate::error::ErrorCode::InstanceBusy);
    assert!(installer.claim(other).is_ok());
    // The search itself still takes it.
    let own = installer.claim_for_search(searched).unwrap();
    assert!(installer.claim_for_search(searched).is_err());
    drop(own);

    // A copy left alone counts too, until both are gone.
    std::fs::rename(
        dir.path().join("bisect.json"),
        dir.path().join("bisect.json.bak"),
    )
    .unwrap();
    assert!(installer.claim(searched).is_err());
    std::fs::remove_file(dir.path().join("bisect.json.bak")).unwrap();
    assert!(installer.claim(searched).is_ok());
}

// ----- modpacks -----

mod packs {
    use std::io::Write as _;

    use super::*;
    use crate::download::CancelToken;
    use crate::mods::pack::{Fate, MAX_MOD_IDS, PackFile, PackInfo, PackMeta, fate, pack_path};

    fn sha(bytes: &[u8]) -> String {
        use sha2::Digest as _;
        hex::encode(sha2::Sha256::digest(bytes))
    }

    fn url_of(bytes: &[u8], name: &str) -> String {
        format!("https://files-mods.lapi.sh/f/{}/{name}", sha(bytes))
    }

    fn file_json(path: &str, bytes: &[u8]) -> Value {
        let name = path.rsplit('/').next().unwrap();
        json!({ "path": path, "size": bytes.len(), "sha256": sha(bytes), "url": url_of(bytes, name), "optional": false })
    }

    fn info(files: Vec<Value>, archive: &[u8], loader: Value) -> Value {
        json!({
            "state": "ready", "error": null, "game": "1.20.1", "loader": loader, "skipped": 1,
            "files": files, "kept": 0, "total": 0,
            "archive": { "name": "p.mrpack", "size": archive.len(), "sha256": sha(archive), "url": url_of(archive, "p.mrpack") },
        })
    }

    fn mrpack(entries: &[(&str, &[u8])], link: Option<&str>) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("modrinth.index.json", options).unwrap();
        zip.write_all(b"{}").unwrap();
        zip.add_directory("overrides/config/", options).unwrap();
        for (name, bytes) in entries {
            zip.start_file(*name, options).unwrap();
            zip.write_all(bytes).unwrap();
        }
        if let Some(link) = link {
            zip.add_symlink(link, "/etc/passwd", options).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn put(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn meta(version: u8) -> PackMeta {
        PackMeta {
            project_id: id(1),
            version_id: id(version),
            title: "Pack".to_owned(),
            version_number: format!("{version}.0"),
            icon: None,
            share: None,
        }
    }

    #[test]
    fn pack_paths_match_the_catalogs_rules() {
        for path in [
            "mods/a.jar",
            "mods/a.jar.disabled",
            "mods/a.litemod",
            "config/a/b.toml",
            "kubejs/startup_scripts/x.js",
            "options.txt",
            "saves/My World/level.dat",
            "coremods/CodeChickenCore.jar",
            "Flan/content.zip",
            "customnpcs/a.png",
            "fontfiles/Vision-Heavy.otf",
            "icons/WindowIcon.png",
            "hats/AppleHat.tc2",
            "structurize/schematics/black/Cook1.blueprint",
            "oresources/chickens/textures/gui/breeding.png",
            "simple-rpc/server-entries.toml",
            "palettes/brass2.json",
            "luxpacks/Minecraft.zip",
            "worldshape/data/pack/structures/merchant1_final.nbt",
            "FeaturedServers/featuredservers.json",
            "modpack/default/guide/#1-Starting Out/#1-F.A.Q.txt",
            "mods-resourcepacks/audiodeath/sounds.json",
            "tacz/bf1_default_gun/assets/bf1/animations/ef46.animation.json",
            "configureddefaults/options.txt",
            "modernfix/structureCacheV1/a.nbt",
            "fancymenu_data/last_world.fmdata",
            "fancymenu_setups/setup.properties",
            "fancymenu_instance_data/extensions/fmaudio/muted.properties",
            "craftpresence/chardata.properties",
            "essential/config.toml",
            "maps/sky/level.dat",
            "template/forcedchunks.dat",
            "paintings/paintings.json",
            "addonpacks/DFHeroes/addonpack.mcmeta",
            "addons/lucky/drops.txt",
            "bamopacks/pack/pack.mcmeta",
            "generated_datapacks/gen/pack.mcmeta",
            "global_data_packs/hard-dragon.zip",
            "global_resource_packs/ui.zip",
            "ftbteambases/pregen_initial/entities/r.-1.-1.mca",
            "shrines-saves/shrines.properties",
            "packcore/modpack.json",
            "Zoesteria/allowNewBiomes.cfg",
            "quests_structures/brazier.nbt",
            "configs/physics_config.json",
            "styles/presets.json",
            "paragliderSettings.nbt",
            "emi.json",
            "patchouli_data.json",
            "knownkeys.txt",
            "version_info.json",
            "thingpacks/skyfactory/block/a.json",
            "CustomSkinLoader/CustomSkinLoader.json",
            "groovy/postInit/recipes.groovy",
            "building_gadgets_patterns/a.json",
            "global_data_pack/a.zip",
            "keybinding presets/a.txt",
            "PerfectSpawn.json",
            "background.png",
            "break.ogg",
        ] {
            assert!(pack_path(path), "{path}");
        }
        // What players send each other keeps to the folders known by name: a
        // launcher from before a new one refuses it.
        for path in [
            "thingpacks/block.json",
            "PerfectSpawn.json",
            "background.png",
            "unknown-folder/x.txt",
            "mods/run.exe",
            "config/a.jar",
            "mods/run.exe.disabled.disabled",
            "config/a.jar.disabled.disabled",
        ] {
            assert!(!crate::mods::pack::known_path(path), "{path}");
        }
        for path in [
            "config/a.toml",
            "options.txt",
            "tacz/gun.json",
            "mods/a.jar",
        ] {
            assert!(crate::mods::pack::known_path(path), "{path}");
        }
        for path in [
            "",
            "../a",
            "mods/../a.jar",
            "/mods/a.jar",
            "mods\\a.jar",
            "C:/a",
            "mods/aux.jar",
            "mods/a.dll",
            "config/a.jar",
            "config/a.litemod",
            "logs/x.log",
            "content.lock.json",
            "mods/a\u{7}.jar",
            "mods/a. ",
            "coremods/deep/a.jar",
            "coremods/a.txt",
            "coremods/a.litemod",
            "Flan/a.jar",
            "icons/a.jar",
            "fontfiles/a.exe",
            "hats/a.jar",
            "structurize/a.dll",
            "FeaturedServers/a.litemod",
            "modpack/a.exe",
            "tacz/evil.jar",
            "tacz/evil.dll",
            "configureddefaults/run.exe",
            "fancymenu_data/a.sh",
            "essential/helper.jar",
            "PCL/config.json",
            "thingpacks/evil.jar",
            "thingpacks/evil.litemod",
            "thingpacks/run.exe",
            "thingpacks/A.class",
            "thingpacks/evil.jar.disabled",
            "bansoukou/mod/A.class",
            "falsepattern/lwjgl.txt",
            "FalsePattern/a.jar.sha512",
            "minescript/config.txt",
            "lib\u{17f}/a.txt",
            "d\u{e4}ta/a.txt",
            "thingpacks/libx.so.61",
            "mods/libx.so.61",
            "config/LibX.SO.6.disabled",
            "bansoukou/mod/a.json",
            "Mods/evil.zip",
            "MODS/a.txt",
            "Coremods/evil.zip",
            "flan/a.txt",
            "Natives/a.txt",
            "libraries/a.zip",
            "versions/1.12.2/1.12.2.json",
            "Labymod-Neo/a.json",
            "RTX-Remix/a.conf",
            "Textures/a.dds",
            "remix-sdk.old-1/a.txt",
            ".cache/a.txt",
            "screenshots/a.png",
            "config/spark/heap.hprof",
            "mods/hs.dmp",
            "launcher_profiles.json",
            "launch.png.exe",
            "server.properties",
            "licenses/a.txt",
            "MINESC~1/config.txt",
            "config/LIBRAR~12/a.txt",
        ] {
            assert!(!pack_path(path), "{path:?}");
        }
    }

    #[test]
    fn the_catalogs_answer_is_checked() {
        let jar = b"jar".as_slice();
        let archive = b"zip".as_slice();
        let good = PackInfo::from(&info(
            vec![file_json("mods/a.jar", jar)],
            archive,
            json!({ "kind": "forge", "version": "47.2.0" }),
        ));
        assert!(good.ready(), "{good:?}");
        assert_eq!(good.mods, 1);
        assert_eq!(good.total_bytes, 6);
        let choice = good.loader_choice().unwrap().unwrap();
        assert_eq!(choice.kind, LoaderKind::Forge);
        assert_eq!(choice.version, "1.20.1-47.2.0");
        let neo_legacy = PackInfo::from(&info(
            vec![file_json("mods/a.jar", jar)],
            archive,
            json!({ "kind": "neoforge", "version": "47.1.106" }),
        ));
        let neo_choice = neo_legacy.loader_choice().unwrap().unwrap();
        assert_eq!(neo_choice.kind, LoaderKind::NeoForge);
        assert_eq!(neo_choice.version, "1.20.1-47.1.106");
        assert_eq!(good.graphics, crate::graphics::PackGraphics::default());
        // The author's graphics: only the two words; junk installs all the same.
        let mut answer = info(vec![file_json("mods/a.jar", jar)], archive, Value::Null);
        answer["graphics"] = json!({ "pc": "vulkan", "phone": "opengl" });
        let set = PackInfo::from(&answer);
        assert!(set.ready());
        assert_eq!(
            set.graphics.here(),
            if crate::smooth::PHONE {
                (
                    Some(crate::graphics::Backend::Opengl),
                    Some(crate::graphics::Backend::Vulkan),
                )
            } else {
                (
                    Some(crate::graphics::Backend::Vulkan),
                    Some(crate::graphics::Backend::Opengl),
                )
            }
        );
        answer["graphics"] = json!({ "pc": "Vulkan", "phone": ["opengl"] });
        let junk = PackInfo::from(&answer);
        assert!(junk.ready());
        assert_eq!(junk.graphics, crate::graphics::PackGraphics::default());
        answer["graphics"] = json!("x".repeat(1 << 20));
        assert!(PackInfo::from(&answer).ready());
        let neo = PackInfo::from(&info(
            vec![],
            archive,
            json!({ "kind": "neoforge", "version": "20.1.5" }),
        ));
        assert_eq!(neo.loader_choice().unwrap().unwrap().version, "20.1.5");
        assert_eq!(
            PackInfo::from(&info(vec![], archive, Value::Null))
                .loader_choice()
                .unwrap(),
            None
        );
        // Still being prepared: no addresses yet, and that is fine.
        let working = PackInfo::from(&json!({
            "state": "working", "files": [{ "path": "mods/a.jar", "size": 3, "sha256": null, "url": null }],
            "archive": { "name": "p.mrpack", "size": 3, "sha256": null, "url": null },
        }));
        assert_eq!(working.state, "working");
        assert_eq!((working.kept, working.total), (0, 1));
        // A CurseForge pack whose files are still being found: counted, not
        // listed yet; a count past the limit is not believed.
        let finding = PackInfo::from(&json!({
            "state": "working", "total": 40, "files": [], "archive": {},
        }));
        assert_eq!((finding.kept, finding.total), (0, 40));
        let huge = PackInfo::from(&json!({
            "state": "working", "total": u64::MAX, "files": [], "archive": {},
        }));
        assert_eq!(huge.total, 5000);

        let mut bad_path = file_json("mods/a.jar", jar);
        bad_path["path"] = json!("../../evil.jar");
        let mut elsewhere = file_json("mods/a.jar", jar);
        elsewhere["url"] = json!(format!("https://evil.example/f/{}/a.jar", sha(jar)));
        let mut other_hash = file_json("mods/a.jar", jar);
        other_hash["url"] = json!(url_of(b"other", "a.jar"));
        let mut not_kept = file_json("mods/a.jar", jar);
        not_kept["sha256"] = Value::Null;
        let twice = vec![file_json("mods/a.jar", jar), file_json("mods/A.jar", jar)];
        for (files, loader) in [
            (vec![bad_path], Value::Null),
            (vec![elsewhere], Value::Null),
            (vec![other_hash], Value::Null),
            (vec![not_kept], Value::Null),
            (twice, Value::Null),
            (vec![], json!({ "kind": "rift", "version": "1" })),
            (
                vec![],
                json!({ "kind": "fabric", "version": "0.15; rm -rf /" }),
            ),
        ] {
            let read = PackInfo::from(&info(files.clone(), archive, loader.clone()));
            assert_eq!(read.state, "failed", "{files:?} {loader}");
            assert_eq!(read.error.as_deref(), Some("bad_pack"));
            assert!(!read.ready());
        }
        // A pack with a file the catalog holds back fails with that reason.
        let mut held = file_json("mods/a.jar", jar);
        held["url"] = Value::Null;
        held["held"] = json!(true);
        let mut answer = info(vec![held], archive, Value::Null);
        answer["state"] = json!("failed");
        answer["error"] = json!("held");
        let read = PackInfo::from(&answer);
        assert_eq!(read.error.as_deref(), Some("held"));
        assert!(!read.ready());

        let mut wrong_game = info(vec![], archive, Value::Null);
        wrong_game["game"] = json!("1.20.1/../../x");
        assert_eq!(PackInfo::from(&wrong_game).state, "failed");
        let mut no_archive = info(vec![], archive, Value::Null);
        no_archive["archive"] = json!({});
        assert_eq!(PackInfo::from(&no_archive).state, "failed");
        assert_eq!(PackInfo::from(&json!("junk")).state, "failed");
        // A player's own file is told from the catalog's, for the parent's PIN.
        let mut own = file_json("mods/a.jar", jar);
        own["source"] = json!("own");
        let mut catalogs = file_json("mods/b.jar", b"b");
        catalogs["source"] = json!("modrinth");
        let read = PackInfo::from(&info(vec![own, catalogs], archive, Value::Null));
        let players: Vec<bool> = read.files.iter().map(|f| f.players).collect();
        assert_eq!(players, [true, false]);
    }

    #[test]
    fn mods_inside_a_packs_archive_count_among_its_mods() {
        let with = |inside: Value| {
            let mut answer = info(
                vec![file_json("mods/a.jar", b"A1")],
                b"zip".as_slice(),
                Value::Null,
            );
            answer["modsInside"] = inside;
            PackInfo::from(&answer).mods
        };
        assert_eq!(with(json!(3)), 4);
        // Not counted by the catalog yet, or junk: the list alone.
        for none in [Value::Null, json!("3"), json!(-1), json!(1.5)] {
            assert_eq!(with(none), 1);
        }
        assert!(with(json!(u64::MAX)) <= 50_001);
    }

    #[test]
    fn a_packs_mod_ids_are_kept_only_when_all_are_mod_ids() {
        let with = |ids: Value| {
            let mut answer = info(vec![], b"zip".as_slice(), Value::Null);
            answer["modIds"] = ids;
            PackInfo::from(&answer)
        };
        let read = with(json!(["sodium", "create", "fabric-api", "create"]));
        assert!(read.ready());
        assert_eq!(
            read.mod_ids.as_deref(),
            Some(
                ["create", "fabric-api", "sodium"]
                    .map(str::to_owned)
                    .as_slice()
            )
        );
        assert_eq!(with(json!([])).mod_ids, Some(Vec::new()));
        // Absent, junk or too many: nothing to compare, and the pack still plays.
        for junk in [
            Value::Null,
            json!("create"),
            json!(["Create"]),
            json!(["a b"]),
            json!(["../x"]),
            json!([""]),
            json!(["x".repeat(65)]),
            json!(["create", 7]),
            json!(
                (0..=MAX_MOD_IDS)
                    .map(|i| format!("m{i}"))
                    .collect::<Vec<_>>()
            ),
        ] {
            let read = with(junk.clone());
            assert!(read.ready(), "{junk}");
            assert_eq!(read.mod_ids, None, "{junk}");
        }
    }

    #[test]
    fn a_file_is_replaced_only_while_it_is_as_the_pack_left_it() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path();
        let file = |path: &str, bytes: &[u8]| PackFile {
            path: path.to_owned(),
            size: bytes.len() as u64,
            sha256: Some(sha(bytes)),
            ..PackFile::default()
        };
        let old = sha(b"old");
        assert_eq!(
            fate(game, &file("mods/a.jar", b"new"), None),
            Fate::Fetch { off: false }
        );
        put(&game.join("mods/a.jar"), b"new");
        assert_eq!(fate(game, &file("mods/a.jar", b"new"), None), Fate::Have);
        put(&game.join("mods/b.jar.disabled"), b"old");
        assert_eq!(
            fate(game, &file("mods/b.jar", b"new"), Some(&old)),
            Fate::Fetch { off: true }
        );
        put(&game.join("mods/c.jar"), b"the player's");
        assert_eq!(
            fate(game, &file("mods/c.jar", b"new"), Some(&old)),
            Fate::Yours
        );
        fs::create_dir_all(game.join("mods/d.jar")).unwrap();
        assert_eq!(fate(game, &file("mods/d.jar", b"new"), None), Fate::Yours);
    }

    /// A game in the sandbox may put a link in place of a folder of its own: a pack's
    /// file there is left as the player's, never fetched or turned off through it
    ///
    #[cfg(unix)]
    #[test]
    fn a_pack_file_behind_a_linked_folder_is_the_players() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path();
        let outside = tempfile::tempdir().unwrap();
        let file = |path: &str, bytes: &[u8]| PackFile {
            path: path.to_owned(),
            size: bytes.len() as u64,
            sha256: Some(sha(bytes)),
            ..PackFile::default()
        };
        std::os::unix::fs::symlink(outside.path(), game.join("config")).unwrap();
        assert_eq!(
            fate(game, &file("config/a.toml", b"new"), None),
            Fate::Yours
        );
        put(&outside.path().join("b.toml"), b"old");
        assert_eq!(
            fate(game, &file("config/b.toml", b"new"), Some(&sha(b"old"))),
            Fate::Yours
        );
        fs::create_dir_all(game.join("mods")).unwrap();
        std::os::unix::fs::symlink(outside.path(), game.join("mods/sub")).unwrap();
        assert_eq!(
            fate(game, &file("mods/sub/c.jar", b"new"), None),
            Fate::Yours
        );
    }

    #[tokio::test]
    async fn a_room_pack_brings_mods_only_by_its_list() {
        let installer = content::Installer::new("0.0.0-test").unwrap();
        let picks = crate::mods::pack::PackPicks {
            listed_only: true,
            ..Default::default()
        };
        let files = vec![file_json("mods/a.jar", b"A1")];
        for inside in [
            "overrides/mods/x.jar",
            "client-overrides/mods/x.jar",
            "overrides/mods/X.JAR",
            "overrides/mods/1.20/x.jar",
            "overrides/mods/x.jar.disabled",
            "overrides/coremods/x.jar",
            "overrides/kubejs/startup_scripts/x.js",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
            let id = InstanceId::generate();
            let archive = mrpack(&[("overrides/config/x.toml", b"x"), (inside, b"J")], None);
            let pack = PackInfo::from(&info(files.clone(), &archive, Value::Null));
            put(&root.instance_dir(id).join("pack/archive.mrpack"), &archive);
            // Refused by the archive alone: the listed mod is not here, and asking for
            // it would fail another way.
            let refused = installer
                .apply_pack(
                    &root,
                    id,
                    &pack,
                    meta(10),
                    &picks,
                    &CancelToken::new(),
                    &|_| {},
                )
                .await
                .unwrap_err();
            assert!(
                crate::mods::pack::is_unlisted(&refused),
                "{inside}: {refused:?}"
            );
            assert_eq!(
                fs::read_dir(root.game_dir(id)).unwrap().count(),
                0,
                "{inside}"
            );
            assert!(!root.instance_dir(id).join("pack").exists(), "{inside}");
        }

        // Settings alone go in.
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        let archive = mrpack(
            &[
                ("overrides/config/x.toml", b"x"),
                ("overrides/thingpacks/block.json", b"{}"),
            ],
            None,
        );
        let pack = PackInfo::from(&info(files, &archive, Value::Null));
        put(&root.game_dir(id).join("mods/a.jar"), b"A1");
        put(&root.instance_dir(id).join("pack/archive.mrpack"), &archive);
        let report = installer
            .apply_pack(
                &root,
                id,
                &pack,
                meta(10),
                &picks,
                &CancelToken::new(),
                &|_| {},
            )
            .await
            .unwrap();
        assert_eq!(report.files, 3, "{report:?}");
    }

    #[tokio::test]
    async fn a_pack_is_applied_then_updated_around_the_players_changes() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        let game = root.game_dir(id);
        let installer = content::Installer::new("0.0.0-test").unwrap();
        let cancel = CancelToken::new();
        let seen = std::sync::Mutex::new(Vec::new());
        let emit = |p: content::Progress| seen.lock().unwrap().push(p.phase);

        // Version 1: two mods, configs, options, and what must stay out.
        let archive = mrpack(
            &[
                ("overrides/config/x.toml", b"x = 1"),
                ("client-overrides/config/x.toml", b"x = client"),
                ("overrides/options.txt", b"fov:70"),
                // The pack's own fix of a file it lists.
                ("overrides/mods/b.jar", b"B1 fixed"),
                ("overrides/../escape.txt", b"no"),
                ("overrides/run.exe", b"MZ"),
                ("overrides/mods/native.dll", b"MZ"),
                // A folder of a mod the launcher does not know, and its
                // author's memory dump.
                ("overrides/thingpacks/block.json", b"{}"),
                ("overrides/config/spark/heap.hprof", b"JAVA PROFILE"),
                ("server-overrides/config/s.toml", b"server"),
            ],
            Some("overrides/config/link"),
        );
        let v1 = PackInfo::from(&info(
            vec![
                file_json("mods/a.jar", b"A1"),
                file_json("mods/b.jar", b"B1"),
            ],
            &archive,
            json!({ "kind": "fabric", "version": "0.16.5" }),
        ));
        assert!(v1.ready());
        // The executor finds them in place (nothing is downloaded in a test).
        put(&game.join("mods/a.jar"), b"A1");
        put(&game.join("mods/b.jar"), b"B1");
        put(&root.instance_dir(id).join("pack/archive.mrpack"), &archive);
        let report = installer
            .apply_pack(
                &root,
                id,
                &v1,
                meta(10),
                &crate::mods::pack::PackPicks::default(),
                &cancel,
                &emit,
            )
            .await
            .unwrap();
        assert_eq!(report.files, 6, "{report:?}");
        assert_eq!(fs::read(game.join("mods/b.jar")).unwrap(), b"B1 fixed");
        assert_eq!(report.kept_yours, 0);
        // One from the catalog, five here.
        assert_eq!(report.left_out, 6, "{report:?}");
        assert_eq!(fs::read(game.join("thingpacks/block.json")).unwrap(), b"{}");
        assert!(!game.join("config/spark").exists());
        assert_eq!(fs::read(game.join("config/x.toml")).unwrap(), b"x = client");
        assert_eq!(fs::read(game.join("options.txt")).unwrap(), b"fov:70");
        assert!(!dir.path().join("instances").join("escape.txt").exists());
        assert!(!game.join("run.exe").exists());
        assert!(!game.join("mods/native.dll").exists());
        assert!(!game.join("config/s.toml").exists());
        assert!(!game.join("config/link").exists());
        assert!(!root.instance_dir(id).join("pack").exists());
        let lock = content::load_lock(&root, id);
        let pack = lock.pack.unwrap();
        assert_eq!(pack.version_id, super::id(10));
        assert_eq!(pack.files.len(), 2);
        assert_eq!(pack.overrides.len(), 4);
        assert!(seen.lock().unwrap().contains(&"done"));
        // The content view shows the pack and what it brought.
        let view = content::list(&root, id);
        assert_eq!(
            view.pack.as_ref().map(|p| p.version_number.as_str()),
            Some("10.0")
        );
        assert!(view.items.iter().all(|i| i.from_pack), "{:?}", view.items);
        put(&game.join("mods/mine.jar"), b"mine");
        let view = content::list(&root, id);
        assert!(
            !view
                .items
                .iter()
                .find(|i| i.name == "mine.jar")
                .unwrap()
                .from_pack
        );
        fs::remove_file(game.join("mods/mine.jar")).unwrap();

        // The player changes a config and turns a mod off.
        put(&game.join("config/x.toml"), b"x = mine");
        fs::rename(game.join("mods/b.jar"), game.join("mods/b.jar.disabled")).unwrap();

        // Version 2: b.jar and options.txt are gone, c.jar and a config are new.
        let archive = mrpack(
            &[
                ("overrides/config/x.toml", b"x = 2"),
                ("overrides/config/new.toml", b"new"),
            ],
            None,
        );
        let v2 = PackInfo::from(&info(
            vec![
                file_json("mods/a.jar", b"A1"),
                file_json("mods/c.jar", b"C1"),
            ],
            &archive,
            json!({ "kind": "fabric", "version": "0.16.9" }),
        ));
        put(&game.join("mods/c.jar"), b"C1");
        put(&root.instance_dir(id).join("pack/archive.mrpack"), &archive);
        let report = installer
            .apply_pack(
                &root,
                id,
                &v2,
                meta(11),
                &crate::mods::pack::PackPicks::default(),
                &cancel,
                &emit,
            )
            .await
            .unwrap();
        assert_eq!(report.kept_yours, 1, "{report:?}");
        assert_eq!(report.removed, 3, "{report:?}");
        assert_eq!(fs::read(game.join("config/x.toml")).unwrap(), b"x = mine");
        assert_eq!(fs::read(game.join("config/new.toml")).unwrap(), b"new");
        assert!(!game.join("mods/b.jar.disabled").exists());
        assert!(!game.join("options.txt").exists());
        assert!(!game.join("thingpacks/block.json").exists());
        let pack = content::load_lock(&root, id).pack.unwrap();
        assert_eq!(pack.version_id, super::id(11));
        // The pack's own config is recorded, so the next update still sees
        // the player's change.
        assert!(
            pack.overrides
                .iter()
                .any(|e| e.path == "config/x.toml" && e.sha256 == sha(b"x = 2"))
        );

        // The room's host opened the world without mods: the pack goes, and what the
        // player changed or added stays.
        put(&game.join("mods/mine.jar"), b"mine");
        crate::mods::pack::take_out(&root, id).unwrap();
        assert!(!game.join("mods/a.jar").exists());
        assert!(!game.join("mods/c.jar").exists());
        assert!(!game.join("config/new.toml").exists());
        assert_eq!(fs::read(game.join("config/x.toml")).unwrap(), b"x = mine");
        assert!(game.join("mods/mine.jar").exists());
        assert!(content::load_lock(&root, id).pack.is_none());
        crate::mods::pack::take_out(&root, id).unwrap();
    }

    #[tokio::test]
    async fn mods_the_player_removed_stay_out_of_the_next_version() {
        use crate::mods::pack::{PackEntry, PackLock, removed_by_player};
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        let game = root.game_dir(id);
        // The catalog knows a.jar's two versions as one project, and b.jar.
        let mut fake = Fake::default();
        let catalog_file = |bytes: &[u8], name: &str| {
            json!({"files": [{"name": name, "size": bytes.len(), "sha256": sha(bytes),
                              "primary": true, "url": url_of(bytes, name)}]})
        };
        fake.add_version(21, 5, "a.jar", catalog_file(b"A1", "a.jar"));
        fake.add_version(22, 5, "a-2.jar", catalog_file(b"A2", "a-2.jar"));
        fake.add_version(23, 6, "b.jar", catalog_file(b"B1", "b.jar"));
        let entry = |path: &str, bytes: &[u8]| PackEntry {
            path: path.to_owned(),
            sha256: sha(bytes),
        };
        let before = PackLock {
            project_id: super::id(1),
            version_id: super::id(10),
            title: "Pack".to_owned(),
            version_number: "10.0".to_owned(),
            icon: None,
            files: vec![
                entry("mods/a.jar", b"A1"),
                entry("mods/b.jar", b"B1"),
                entry("mods/x.jar", b"X1"),
                entry("mods/off.jar", b"O1"),
            ],
            overrides: Vec::new(),
            installed_at: 0,
            share: None,
            auto_update: false,
            declined: None,
            unfollowed: false,
            listed: None,
        };
        // The player removed a.jar and x.jar, and turned off.jar off.
        put(&game.join("mods/b.jar"), b"B1");
        put(&game.join("mods/off.jar.disabled"), b"O1");
        let archive = mrpack(&[], None);
        let next = PackInfo::from(&info(
            vec![
                file_json("mods/a-2.jar", b"A2"),
                file_json("mods/b.jar", b"B1"),
                file_json("mods/x.jar", b"X1"),
                file_json("mods/off.jar", b"O1"),
                file_json("mods/c.jar", b"C1"),
            ],
            &archive,
            json!({ "kind": "fabric", "version": "0.16.5" }),
        ));
        let removed = removed_by_player(&fake, &game, &before, &next).await;
        let mut sorted: Vec<&str> = removed.iter().map(String::as_str).collect();
        sorted.sort_unstable();
        // Another version of a removed project, and the same removed file.
        assert_eq!(sorted, ["mods/a-2.jar", "mods/x.jar"]);
        // Nothing removed: nothing is asked.
        put(&game.join("mods/a.jar"), b"A1");
        put(&game.join("mods/x.jar"), b"X1");
        assert!(
            removed_by_player(&fake, &game, &before, &next)
                .await
                .is_empty()
        );
        fs::remove_file(game.join("mods/a.jar")).unwrap();
        fs::remove_file(game.join("mods/x.jar")).unwrap();

        // Applied, they are not brought back and are counted.
        put(&game.join("mods/c.jar"), b"C1");
        put(&root.instance_dir(id).join("pack/archive.mrpack"), &archive);
        let report = content::Installer::new("0.0.0-test")
            .unwrap()
            .apply_pack(
                &root,
                id,
                &next,
                meta(11),
                &crate::mods::pack::PackPicks {
                    removed: removed.clone(),
                    ..Default::default()
                },
                &CancelToken::new(),
                &|_| {},
            )
            .await
            .unwrap();
        assert_eq!(report.removed_by_you, 2, "{report:?}");
        assert!(!game.join("mods/a-2.jar").exists());
        assert!(!game.join("mods/x.jar").exists());
        assert!(game.join("mods/off.jar.disabled").exists());
        // The pack still lists them, so the next version keeps them out too.
        let pack = content::load_lock(&root, id).pack.unwrap();
        assert!(pack.files.iter().any(|e| e.path == "mods/a-2.jar"));
    }

    fn read_zip(path: &Path) -> (Value, Vec<String>) {
        use std::io::Read as _;
        let mut zip = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
        let mut text = String::new();
        zip.by_name("modrinth.index.json")
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        let mut names: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
        names.sort();
        (serde_json::from_str(&text).unwrap(), names)
    }

    #[tokio::test]
    async fn an_installation_is_exported_as_a_modrinth_pack() {
        use crate::mods::pack::{ExportChoice, ExportInfo, export};
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("game");
        put(&game.join("mods/known.jar"), b"known");
        put(&game.join("mods/own.jar"), b"own");
        put(&game.join("mods/off.jar.disabled"), b"off");
        put(&game.join("mods/run.exe"), b"MZ");
        put(&game.join("config/a.toml"), b"a = 1");
        put(&game.join("config/b.jar"), b"not here");
        put(&game.join("options.txt"), b"fov:70");
        put(&game.join("servers.dat"), b"private");
        put(&game.join("saves/World/level.dat"), b"level");
        put(&game.join("logs/latest.log"), b"log");
        #[cfg(unix)]
        std::os::unix::fs::symlink("/etc/passwd", game.join("config/link")).unwrap();

        // The catalog knows known.jar from Modrinth; a kept file without
        // an address there is copied like any other.
        let mut catalog = Fake::default();
        catalog.add_project(1, "mod", "Known");
        let modrinth = "https://cdn.modrinth.com/data/AAAA/versions/BBBB/known.jar".to_owned();
        let mut known = catalog.add_version(2, 1, "known.jar", json!({}));
        let version = catalog.versions.get_mut(&known).unwrap();
        version.files[0].sha256 = Some(sha(b"known"));
        version.files[0].origin = Some(modrinth.clone());
        known = catalog.add_version(3, 1, "own.jar", json!({}));
        catalog.versions.get_mut(&known).unwrap().files[0].sha256 = Some(sha(b"own"));

        let info = ExportInfo {
            name: "My \"pack\"".to_owned(),
            version_number: "1.0.0".to_owned(),
            game: "1.20.1".to_owned(),
            graphics: crate::graphics::PackGraphics {
                pc: Some(crate::graphics::Backend::Vulkan),
                phone: None,
            },
            loader: Some(crate::loader::LoaderChoice {
                kind: LoaderKind::Forge,
                version: "1.20.1-47.2.0".to_owned(),
            }),
        };
        let to = dir.path().join("out.mrpack");
        let report = export(
            &catalog,
            &game,
            info.clone(),
            ExportChoice::default(),
            to.clone(),
            &CancelToken::new(),
        )
        .await
        .unwrap();
        assert_eq!((report.linked, report.bundled), (1, 2), "{report:?}");
        let (index, names) = read_zip(&to);
        assert_eq!(
            names,
            [
                "modrinth.index.json",
                "overrides/config/a.toml",
                "overrides/mods/own.jar"
            ]
        );
        assert_eq!(index["formatVersion"], 1);
        assert_eq!(index["name"], "My \"pack\"");
        // The author's graphics; other launchers skip the keys.
        assert_eq!(index["graphicsBackend"], "vulkan");
        assert!(index.get("graphicsBackendPhone").is_none());
        assert_eq!(index["dependencies"]["minecraft"], "1.20.1");
        assert_eq!(index["dependencies"]["forge"], "47.2.0");
        let files = index["files"].as_array().unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0]["path"], "mods/known.jar");
        assert_eq!(files[0]["downloads"][0], modrinth.as_str());
        assert_eq!(files[0]["fileSize"], 5);
        assert_eq!(files[0]["hashes"]["sha512"].as_str().unwrap().len(), 128);
        assert!(!dir.path().join("out.mrpack.part").exists());

        // What the catalog reads back of it.
        assert!(crate::mods::pack::pack_path(
            files[0]["path"].as_str().unwrap()
        ));

        // Worlds and settings only when asked; never the server list.
        let report = export(
            &catalog,
            &game,
            info,
            ExportChoice {
                worlds: true,
                options: true,
                ..ExportChoice::default()
            },
            to.clone(),
            &CancelToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(report.bundled, 4, "{report:?}");
        let (_, names) = read_zip(&to);
        assert!(names.contains(&"overrides/saves/World/level.dat".to_owned()));
        assert!(names.contains(&"overrides/options.txt".to_owned()));
        assert!(
            !names
                .iter()
                .any(|n| n.contains("servers.dat") || n.contains("logs"))
        );
    }

    #[tokio::test]
    async fn an_installation_is_exported_for_the_curseforge_app() {
        use crate::mods::CurseforgeFile;
        use crate::mods::pack::{ExportChoice, ExportInfo, export_curseforge};
        use std::io::Read as _;
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("game");
        put(&game.join("mods/jei.jar"), b"jei");
        put(&game.join("mods/jei-copy.jar"), b"jei copy");
        put(&game.join("mods/own.jar"), b"own");
        put(&game.join("mods/off.jar.disabled"), b"off");
        put(&game.join("resourcepacks/pack.zip"), b"pack");
        put(&game.join("config/a.toml"), b"a = 1");
        put(&game.join("servers.dat"), b"private");
        put(&game.join("logs/latest.log"), b"log");

        // The catalog has jei.jar and pack.zip on CurseForge; a second file
        // of the same project is copied, as is a kept file not there.
        let mut catalog = Fake::default();
        catalog.add_project(1, "mod", "<b>JEI</b> & \"friends\"");
        catalog.add_project(4, "resourcepack", "Faithful");
        for (v, p, name, bytes) in [
            (2u8, 1u8, "jei.jar", &b"jei"[..]),
            (3, 1, "jei-copy.jar", &b"jei copy"[..]),
            (5, 4, "pack.zip", &b"pack"[..]),
            (6, 4, "own.jar", &b"own"[..]),
        ] {
            let version = catalog.add_version(v, p, name, json!({}));
            catalog.versions.get_mut(&version).unwrap().files[0].sha256 = Some(sha(bytes));
        }
        let cf = |project, file| CurseforgeFile { project, file };
        catalog.curseforge.insert(sha(b"jei"), cf(238_222, 5001));
        catalog
            .curseforge
            .insert(sha(b"jei copy"), cf(238_222, 5002));
        catalog.curseforge.insert(sha(b"pack"), cf(77, 9));

        let info = |kind, version: &str| ExportInfo {
            name: "Friends".to_owned(),
            version_number: "1.0.0".to_owned(),
            game: "1.20.1".to_owned(),
            graphics: crate::graphics::PackGraphics::default(),
            loader: Some(crate::loader::LoaderChoice {
                kind,
                version: version.to_owned(),
            }),
        };
        let to = dir.path().join("out.zip");
        let report = export_curseforge(
            &catalog,
            &game,
            info(LoaderKind::Forge, "1.20.1-47.2.0"),
            ExportChoice::default(),
            to.clone(),
            &CancelToken::new(),
        )
        .await
        .unwrap();
        assert_eq!((report.linked, report.bundled), (2, 3), "{report:?}");
        assert!(!dir.path().join("out.zip.part").exists());
        let mut zip = zip::ZipArchive::new(fs::File::open(&to).unwrap()).unwrap();
        let mut names: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
        names.sort();
        assert_eq!(
            names,
            [
                "manifest.json",
                "modlist.html",
                "overrides/config/a.toml",
                "overrides/mods/jei.jar",
                "overrides/mods/own.jar",
            ]
        );
        let mut text = String::new();
        zip.by_name("manifest.json")
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        let manifest: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(manifest["manifestType"], "minecraftModpack");
        assert_eq!(manifest["manifestVersion"], 1);
        assert_eq!(manifest["overrides"], "overrides");
        assert_eq!(manifest["name"], "Friends");
        assert_eq!(manifest["author"], "");
        assert_eq!(manifest["minecraft"]["version"], "1.20.1");
        assert_eq!(
            manifest["minecraft"]["modLoaders"],
            json!([{ "id": "forge-47.2.0", "primary": true }])
        );
        assert_eq!(
            manifest["files"],
            json!([
                // The first file of a project in the folder's order.
                { "projectID": 238_222, "fileID": 5002, "required": true },
                { "projectID": 77, "fileID": 9, "required": true },
            ])
        );
        let mut list = String::new();
        zip.by_name("modlist.html")
            .unwrap()
            .read_to_string(&mut list)
            .unwrap();
        assert!(list.contains(
            "<a href=\"https://www.curseforge.com/projects/238222\">&lt;b&gt;JEI&lt;/b&gt; &amp; &quot;friends&quot;</a>"
        ), "{list}");
        assert!(!list.contains("<b>"), "{list}");

        // The other loaders the app installs, by its names.
        for (kind, version, id) in [
            (LoaderKind::NeoForge, "21.1.262", "neoforge-21.1.262"),
            (LoaderKind::NeoForge, "1.20.1-47.1.106", "neoforge-47.1.106"),
            (LoaderKind::Fabric, "0.16.14", "fabric-0.16.14"),
            (LoaderKind::Quilt, "0.29.2", "quilt-0.29.2"),
        ] {
            let loader = info(kind, version).loader.unwrap();
            assert_eq!(
                crate::mods::pack::curseforge_loader("1.20.1", &loader).as_deref(),
                Some(id)
            );
        }
        // Loaders it does not install, and junk versions, are refused.
        for (kind, version) in [
            (LoaderKind::OptiFine, "HD_U_I6"),
            (LoaderKind::LegacyFabric, "0.16.14"),
            (LoaderKind::Fabric, "0.16\"/../x"),
            (LoaderKind::Fabric, ""),
        ] {
            let loader = info(kind, version).loader.unwrap();
            assert_eq!(
                crate::mods::pack::curseforge_loader("1.20.1", &loader),
                None
            );
        }
        let refused = export_curseforge(
            &catalog,
            &game,
            info(LoaderKind::OptiFine, "HD_U_I6"),
            ExportChoice::default(),
            dir.path().join("no.zip"),
            &CancelToken::new(),
        )
        .await;
        assert!(refused.is_err());
        assert!(!dir.path().join("no.zip").exists());
    }

    #[test]
    fn only_modrinths_cdn_is_named_in_an_export() {
        use crate::mods::pack::modrinth_download;
        assert!(modrinth_download(
            "https://cdn.modrinth.com/data/a/versions/b/x.jar"
        ));
        for bad in [
            "http://cdn.modrinth.com/x.jar",
            "https://cdn.modrinth.com.evil.example/x.jar",
            "https://user@cdn.modrinth.com/x.jar",
            "https://cdn.modrinth.com:8443/x.jar",
            "https://cdn.modrinth.com/a b.jar",
            "https://github.com/x.jar",
            "junk",
        ] {
            assert!(!modrinth_download(bad), "{bad}");
        }
    }

    #[test]
    fn the_catalogs_hints_about_pack_files_are_read_and_bounded() {
        use crate::mods::pack::items;
        let mut sodium = file_json("mods/sodium.jar", b"S");
        sodium["optional"] = json!(true);
        sodium["projectId"] = json!(id(5));
        sodium["title"] = json!("Sodium\u{1b}[2J\nExtra");
        sodium["iconThumb"] = json!(PICTURE);
        sodium["library"] = json!(true);
        // A project outside the pack, itself, a
        // repeat and junk are dropped; only the shader's project stays.
        sodium["requires"] = json!([id(9), id(5), id(7), id(7), "../x", 3]);
        let mut odd = file_json("mods/odd.jar", b"O");
        odd["optional"] = json!("yes");
        odd["projectId"] = json!("../../x");
        odd["title"] = json!("   ");
        odd["iconThumb"] = json!("https://evil.example/i.png");
        let mut shader = file_json("shaderpacks/s.zip", b"Z");
        shader["projectId"] = json!(id(7));
        shader["requires"] = json!((0..100).map(|_| id(5)).collect::<Vec<_>>());
        let info = PackInfo::from(&info(
            vec![
                sodium,
                odd,
                file_json("config/a.toml", b"C"),
                shader,
                file_json("resourcepacks/r.zip", b"R"),
            ],
            b"zip",
            Value::Null,
        ));
        assert!(info.ready(), "{info:?}");
        let s = &info.files[0];
        assert!(s.optional);
        assert_eq!(s.project_id.as_deref(), Some(id(5).as_str()));
        assert_eq!(s.title.as_deref(), Some("Sodium[2J Extra"));
        assert_eq!(s.icon.as_deref(), Some(PICTURE));
        assert_eq!(s.requires, [id(7)]);
        assert!(s.library);
        assert!(!info.files[1].library);
        assert_eq!(info.files[3].requires, [id(5)]);
        let o = &info.files[1];
        assert!(!o.optional);
        assert_eq!((&o.project_id, &o.title, &o.icon), (&None, &None, &None));
        // Only what the player may untick, configs never.
        let list = items(&info);
        let kinds: Vec<(&str, &str)> = list.iter().map(|i| (i.path.as_str(), i.kind)).collect();
        assert_eq!(
            kinds,
            [
                ("mods/sodium.jar", "mod"),
                ("mods/odd.jar", "mod"),
                ("shaderpacks/s.zip", "shader"),
                ("resourcepacks/r.zip", "resourcepack"),
            ]
        );
        assert_eq!(list[1].name, "odd.jar");
    }

    #[test]
    fn only_the_packs_own_mods_can_be_unticked() {
        use crate::mods::pack::unticked;
        let info = PackInfo::from(&info(
            vec![
                file_json("mods/a.jar", b"A"),
                file_json("config/a.toml", b"C"),
            ],
            b"zip",
            Value::Null,
        ));
        let ok = unticked(&info, &["mods/a.jar".to_owned()]).unwrap();
        assert!(ok.contains("mods/a.jar"));
        assert!(unticked(&info, &[]).unwrap().is_empty());
        for bad in [
            "config/a.toml",
            "mods/b.jar",
            "mods/../mods/a.jar",
            "MODS/a.jar",
            "mods/a.jar.disabled",
            "/mods/a.jar",
            "",
            "mods\\a.jar",
        ] {
            let list = vec!["mods/a.jar".to_owned(), bad.to_owned()];
            assert!(unticked(&info, &list).is_err(), "{bad:?}");
        }
        let many = vec!["mods/a.jar".to_owned(); 5001];
        assert!(unticked(&info, &many).is_err());
    }

    #[tokio::test]
    async fn optional_and_unticked_mods_go_in_turned_off() {
        use crate::mods::pack::{PackEntry, PackLock, turned_off};
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path();
        let optional = |path: &str, bytes: &[u8]| {
            let mut f = file_json(path, bytes);
            f["optional"] = json!(true);
            f
        };
        let v1 = PackInfo::from(&info(
            vec![
                file_json("mods/a.jar", b"A1"),
                optional("mods/b.jar", b"B1"),
                optional("config/b.toml", b"x"),
            ],
            b"zip",
            Value::Null,
        ));
        let fake = Fake::default();
        // A new installation: what the author marked optional, mods only.
        let off = turned_off(&fake, game, None, &v1, None).await;
        assert_eq!(off, HashSet::from(["mods/b.jar".to_owned()]));
        // The player's pick wins.
        let pick = HashSet::from(["mods/a.jar".to_owned()]);
        let off = turned_off(&fake, game, None, &v1, Some(&pick)).await;
        assert_eq!(off, pick);

        // An update. The catalog knows a, b and c as projects 5, 6 and 7.
        let mut fake = Fake::default();
        let catalog_file = |bytes: &[u8], name: &str| {
            json!({"files": [{"name": name, "size": bytes.len(), "sha256": sha(bytes),
                              "primary": true, "url": url_of(bytes, name)}]})
        };
        fake.add_version(21, 5, "a.jar", catalog_file(b"A1", "a.jar"));
        fake.add_version(22, 5, "a-2.jar", catalog_file(b"A2", "a-2.jar"));
        fake.add_version(23, 6, "b.jar", catalog_file(b"B1", "b.jar"));
        fake.add_version(24, 6, "b-2.jar", catalog_file(b"B2", "b-2.jar"));
        fake.add_version(25, 7, "c.jar", catalog_file(b"C1", "c.jar"));
        let entry = |path: &str, bytes: &[u8]| PackEntry {
            path: path.to_owned(),
            sha256: sha(bytes),
        };
        let before = PackLock {
            project_id: id(1),
            version_id: id(10),
            title: "Pack".to_owned(),
            version_number: "10.0".to_owned(),
            icon: None,
            files: vec![entry("mods/a.jar", b"A1"), entry("mods/b.jar", b"B1")],
            overrides: Vec::new(),
            installed_at: 0,
            share: None,
            auto_update: false,
            declined: None,
            unfollowed: false,
            listed: None,
        };
        // The player plays with b (optional, ticked) and turned a off.
        put(&game.join("mods/a.jar.disabled"), b"A1");
        put(&game.join("mods/b.jar"), b"B1");
        let v2 = PackInfo::from(&info(
            vec![
                file_json("mods/a-2.jar", b"A2"),
                optional("mods/b-2.jar", b"B2"),
                optional("mods/c.jar", b"C1"),
                file_json("mods/d.jar", b"D1"),
            ],
            b"zip",
            Value::Null,
        ));
        let off = turned_off(&fake, game, Some(&before), &v2, None).await;
        let mut sorted: Vec<&str> = off.iter().map(String::as_str).collect();
        sorted.sort_unstable();
        // a stays off under its new name, b stays on though optional, c is
        // new and optional, d is new and needed.
        assert_eq!(sorted, ["mods/a-2.jar", "mods/c.jar"]);
        // Ticked in the update window: on.
        let off = turned_off(&fake, game, Some(&before), &v2, Some(&HashSet::new())).await;
        assert_eq!(off, HashSet::from(["mods/a-2.jar".to_owned()]));
    }

    #[tokio::test]
    async fn an_unticked_mod_is_put_in_turned_off() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        let game = root.game_dir(id);
        let archive = mrpack(&[], None);
        let pack = PackInfo::from(&info(
            vec![
                file_json("mods/a.jar", b"A1"),
                file_json("mods/b.jar", b"B1"),
                file_json("mods/c.jar", b"C1"),
            ],
            &archive,
            json!({ "kind": "fabric", "version": "0.16.5" }),
        ));
        // a and b come from the store (nothing is downloaded in a test); c
        // was put in by an install that stopped.
        for bytes in [b"A1", b"B1"] {
            let kept = root.depot_file(&crate::storage::paths::Sha256::parse(&sha(bytes)).unwrap());
            put(&kept, bytes);
        }
        put(&game.join("mods/c.jar"), b"C1");
        put(&root.instance_dir(id).join("pack/archive.mrpack"), &archive);
        let off = HashSet::from(["mods/b.jar".to_owned(), "mods/c.jar".to_owned()]);
        let report = content::Installer::new("0.0.0-test")
            .unwrap()
            .apply_pack(
                &root,
                id,
                &pack,
                meta(10),
                &crate::mods::pack::PackPicks {
                    off,
                    ..Default::default()
                },
                &CancelToken::new(),
                &|_| {},
            )
            .await
            .unwrap();
        assert_eq!(report.files, 3, "{report:?}");
        assert_eq!(fs::read(game.join("mods/a.jar")).unwrap(), b"A1");
        assert!(!game.join("mods/b.jar").exists());
        assert_eq!(fs::read(game.join("mods/b.jar.disabled")).unwrap(), b"B1");
        assert_eq!(fs::read(game.join("mods/c.jar.disabled")).unwrap(), b"C1");
        // The record keeps them as the pack's, so updates keep them off.
        let lock = content::load_lock(&root, id).pack.unwrap();
        assert_eq!(lock.files.len(), 3);
    }

    #[test]
    fn only_a_present_content_file_is_pinned_and_a_replaced_one_lets_go() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        let game = root.game_dir(id);
        put(&game.join("mods/a.jar"), b"A1");
        put(&game.join("config/x.toml"), b"x");
        for bad in [
            "mods/../a.jar",
            "config/x.toml",
            "mods/missing.jar",
            "/mods/a.jar",
            "mods\\a.jar",
            "",
            "saves/w/datapacks/d.zip",
        ] {
            assert!(content::pin(&root, id, bad, true).is_err(), "{bad:?}");
        }
        assert!(content::pin(&root, id, "mods/a.jar", true).unwrap());
        // The pin survives turning the mod off: kept as on.
        fs::rename(game.join("mods/a.jar"), game.join("mods/a.jar.disabled")).unwrap();
        let lock = content::load_lock(&root, id);
        assert_eq!(lock.pinned.len(), 1);
        assert!(content::pinned_now(&game, &lock).contains("mods/a.jar"));
        let view = content::list(&root, id);
        assert!(
            view.items
                .iter()
                .find(|i| i.name == "a.jar")
                .unwrap()
                .pinned
        );
        // Pinning the off form names the same file.
        assert!(content::pin(&root, id, "mods/a.jar.disabled", true).unwrap());
        assert_eq!(content::load_lock(&root, id).pinned.len(), 1);
        // Replaced by hand: no longer held.
        put(&game.join("mods/a.jar.disabled"), b"A2");
        assert!(content::pinned_now(&game, &content::load_lock(&root, id)).is_empty());
        put(&game.join("mods/a.jar.disabled"), b"A1");
        assert!(!content::pin(&root, id, "mods/a.jar", false).unwrap());
        assert!(content::load_lock(&root, id).pinned.is_empty());
    }

    #[test]
    fn broken_pins_in_the_record_are_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        let mut lock = content::load_lock(&root, id);
        let good = sha(b"A1");
        for (path, sha256) in [
            ("mods/a.jar", good.as_str()),
            ("mods/a.jar", good.as_str()),
            ("mods/../../x.jar", good.as_str()),
            ("config/a.toml", good.as_str()),
            ("mods/b.jar.disabled", good.as_str()),
            ("mods/c.jar", "nothex"),
        ] {
            lock.pinned.push(content::Pin {
                path: path.to_owned(),
                sha256: sha256.to_owned(),
            });
        }
        content::save_published(&root, id, &lock).unwrap();
        let read = content::load_lock(&root, id);
        let paths: Vec<&str> = read.pinned.iter().map(|p| p.path.as_str()).collect();
        assert_eq!(paths, ["mods/a.jar"]);
    }

    #[tokio::test]
    async fn a_pack_update_leaves_a_pinned_mod_and_brings_no_second_copy() {
        use crate::mods::pack::held_by_pins;
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        let game = root.game_dir(id);
        let installer = content::Installer::new("0.0.0-test").unwrap();
        // The catalog knows a.jar's two versions as one project.
        let mut fake = Fake::default();
        let catalog_file = |bytes: &[u8], name: &str| {
            json!({"files": [{"name": name, "size": bytes.len(), "sha256": sha(bytes),
                              "primary": true, "url": url_of(bytes, name)}]})
        };
        fake.add_version(21, 5, "a.jar", catalog_file(b"A1", "a.jar"));
        fake.add_version(22, 5, "a-2.jar", catalog_file(b"A2", "a-2.jar"));
        let archive = mrpack(&[], None);
        let v1 = PackInfo::from(&info(
            vec![
                file_json("mods/a.jar", b"A1"),
                file_json("mods/b.jar", b"B1"),
                file_json("mods/p.jar", b"P1"),
            ],
            &archive,
            json!({ "kind": "fabric", "version": "0.16.5" }),
        ));
        for (path, bytes) in [
            ("mods/a.jar", b"A1"),
            ("mods/b.jar", b"B1"),
            ("mods/p.jar", b"P1"),
        ] {
            put(&game.join(path), bytes);
        }
        put(&root.instance_dir(id).join("pack/archive.mrpack"), &archive);
        installer
            .apply_pack(
                &root,
                id,
                &v1,
                meta(10),
                &Default::default(),
                &CancelToken::new(),
                &|_| {},
            )
            .await
            .unwrap();
        content::pin(&root, id, "mods/a.jar", true).unwrap();
        content::pin(&root, id, "mods/p.jar", true).unwrap();

        // Version 2 brings a-2.jar for a.jar and drops p.jar and b.jar.
        let v2 = PackInfo::from(&info(
            vec![file_json("mods/a-2.jar", b"A2")],
            &archive,
            json!({ "kind": "fabric", "version": "0.16.5" }),
        ));
        let held = held_by_pins(&fake, &game, &content::load_lock(&root, id), &v2).await;
        assert_eq!(held, HashSet::from(["mods/a-2.jar".to_owned()]));
        // A server's build would be told which pin is in the way.
        let lock = content::load_lock(&root, id);
        assert_eq!(
            crate::mods::pack::pins_in_the_way(&fake, &game, &lock, &v2).await,
            ["mods/a.jar"]
        );
        put(&root.instance_dir(id).join("pack/archive.mrpack"), &archive);
        let report = installer
            .apply_pack(
                &root,
                id,
                &v2,
                meta(11),
                &crate::mods::pack::PackPicks {
                    held,
                    ..Default::default()
                },
                &CancelToken::new(),
                &|_| {},
            )
            .await
            .unwrap();
        assert_eq!(report.pinned, 1, "{report:?}");
        assert_eq!(fs::read(game.join("mods/a.jar")).unwrap(), b"A1");
        assert!(!game.join("mods/a-2.jar").exists());
        // Dropped by the pack, kept while pinned; the other one goes.
        assert_eq!(fs::read(game.join("mods/p.jar")).unwrap(), b"P1");
        assert!(!game.join("mods/b.jar").exists());
        // The pack records what it put in: the held a-2.jar is not there, so the
        // pinned a.jar stays recorded, for the update after the pin goes to remove
        // it and bring the new file, never taking a-2.jar for one the player removed.
        let recorded: Vec<String> = content::load_lock(&root, id)
            .pack
            .unwrap()
            .files
            .into_iter()
            .map(|e| e.path)
            .collect();
        assert!(recorded.contains(&"mods/a.jar".to_owned()), "{recorded:?}");
        assert!(
            !recorded.contains(&"mods/a-2.jar".to_owned()),
            "{recorded:?}"
        );
    }

    #[tokio::test]
    async fn a_pack_moving_to_another_game_takes_the_mods_pins_off() {
        use crate::mods::pack::held_by_pins;
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        let game = root.game_dir(id);
        let installer = content::Installer::new("0.0.0-test").unwrap();
        let mut fake = Fake::default();
        let catalog_file = |bytes: &[u8], name: &str| {
            json!({"files": [{"name": name, "size": bytes.len(), "sha256": sha(bytes),
                              "primary": true, "url": url_of(bytes, name)}]})
        };
        fake.add_version(21, 5, "a.jar", catalog_file(b"A1", "a.jar"));
        fake.add_version(22, 5, "a-2.jar", catalog_file(b"A2", "a-2.jar"));
        let archive = mrpack(&[], None);
        let v1 = PackInfo::from(&info(
            vec![file_json("mods/a.jar", b"A1")],
            &archive,
            json!({ "kind": "fabric", "version": "0.16.5" }),
        ));
        put(&game.join("mods/a.jar"), b"A1");
        put(&game.join("resourcepacks/r.zip"), b"R1");
        put(&root.instance_dir(id).join("pack/archive.mrpack"), &archive);
        installer
            .apply_pack(
                &root,
                id,
                &v1,
                meta(10),
                &Default::default(),
                &CancelToken::new(),
                &|_| {},
            )
            .await
            .unwrap();
        content::pin(&root, id, "mods/a.jar", true).unwrap();
        content::pin(&root, id, "resourcepacks/r.zip", true).unwrap();

        // Version 2 is for another Minecraft and brings a-2.jar for a.jar: the pin on
        // the mod comes off, the resource pack keeps its own.
        let mut lock = content::load_lock(&root, id);
        assert_eq!(content::unpin_mods(&mut lock), 1);
        let pins: Vec<&str> = lock.pinned.iter().map(|p| p.path.as_str()).collect();
        assert_eq!(pins, ["resourcepacks/r.zip"]);
        let v2 = PackInfo::from(&info(
            vec![file_json("mods/a-2.jar", b"A2")],
            &archive,
            json!({ "kind": "fabric", "version": "0.16.5" }),
        ));
        let held = held_by_pins(&fake, &game, &lock, &v2).await;
        assert!(held.is_empty(), "{held:?}");
        // Already downloaded: the test runs without a network.
        put(&game.join("mods/a-2.jar"), b"A2");
        put(&root.instance_dir(id).join("pack/archive.mrpack"), &archive);
        let picks = crate::mods::pack::PackPicks {
            held,
            moves: true,
            ..Default::default()
        };
        // An update that does not go through leaves every pin.
        let stopped = CancelToken::new();
        stopped.cancel();
        installer
            .apply_pack(&root, id, &v2, meta(11), &picks, &stopped, &|_| {})
            .await
            .unwrap_err();
        assert_eq!(content::load_lock(&root, id).pinned.len(), 2);
        assert!(game.join("mods/a.jar").exists());
        put(&game.join("mods/a-2.jar"), b"A2");
        put(&root.instance_dir(id).join("pack/archive.mrpack"), &archive);
        let report = installer
            .apply_pack(
                &root,
                id,
                &v2,
                meta(11),
                &picks,
                &CancelToken::new(),
                &|_| {},
            )
            .await
            .unwrap();
        assert_eq!(report.pinned, 0, "{report:?}");
        assert_eq!(fs::read(game.join("mods/a-2.jar")).unwrap(), b"A2");
        assert!(!game.join("mods/a.jar").exists(), "one copy only");
        let pins = content::load_lock(&root, id).pinned;
        let pins: Vec<&str> = pins.iter().map(|p| p.path.as_str()).collect();
        assert_eq!(pins, ["resourcepacks/r.zip"]);
    }

    #[tokio::test]
    async fn a_pinned_mod_is_offered_no_update() {
        let mut fake = Fake::default();
        fake.add_project(1, "mod", "Sodium");
        fake.add_version(10, 1, "sodium-1.jar", json!({}));
        fake.add_version(11, 1, "sodium-2.jar", json!({}));
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        let game = root.game_dir(id);
        put(&game.join("mods/sodium-1.jar"), b"S1");
        let mut lock = ContentLock {
            items: vec![locked("mods/sodium-1.jar", 1, 10)],
            ..ContentLock::default()
        };
        let target = fabric();
        let offers = content::updates(&fake, &target, &lock, &[], &game)
            .await
            .unwrap();
        assert_eq!(offers.len(), 1, "{offers:?}");
        lock.pinned.push(content::Pin {
            path: "mods/sodium-1.jar".to_owned(),
            sha256: sha(b"S1"),
        });
        let offers = content::updates(&fake, &target, &lock, &[], &game)
            .await
            .unwrap();
        assert!(offers.is_empty(), "{offers:?}");
    }

    #[tokio::test]
    async fn a_broken_archive_stops_the_pack() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        let installer = content::Installer::new("0.0.0-test").unwrap();
        let junk = b"not a zip".to_vec();
        let pack = PackInfo::from(&info(vec![], &junk, Value::Null));
        put(&root.instance_dir(id).join("pack/archive.mrpack"), &junk);
        let error = installer
            .apply_pack(
                &root,
                id,
                &pack,
                meta(10),
                &crate::mods::pack::PackPicks::default(),
                &CancelToken::new(),
                &|_| {},
            )
            .await
            .unwrap_err();
        assert_eq!(
            error.code,
            crate::error::ErrorCode::UnsupportedVersionMetadata
        );
        assert!(content::load_lock(&root, id).pack.is_none());
        assert!(!root.instance_dir(id).join("pack").exists());
    }

    #[test]
    fn pack_info_parses_check_fix_strictly() {
        let mut raw = info(vec![], &mrpack(&[], None), Value::Null);
        raw["check"] = json!({
            "state": "works",
            "fix": {
                "memoryMib": 6144,
                "javaMajor": 21,
                "disable": "broken-mod.jar"
            }
        });
        let pack = PackInfo::from(&raw);
        let check = pack.check.as_ref().expect("check parsed");
        assert_eq!(check.state, "works");
        let fix = pack.check_fix().expect("fix parsed");
        assert_eq!(fix.memory_mib, Some(6144));
        assert_eq!(fix.java_major, Some(21));
        assert_eq!(fix.disable.as_deref(), Some("broken-mod.jar"));

        // Invalid fix fields are dropped rather than breaking the pack.
        raw["check"] = json!({
            "state": "works",
            "fix": {
                "memoryMib": 128,
                "javaMajor": 99,
                "disable": "../evil.jar"
            }
        });
        let pack = PackInfo::from(&raw);
        assert!(pack.ready());
        assert!(pack.check_fix().is_none());
    }

    #[tokio::test]
    async fn apply_pack_turns_off_mod_named_by_check_fix() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        let installer = content::Installer::new("0.0.0-test").unwrap();

        let bad_bytes = b"bad-mod-jar";
        let good_bytes = b"good-mod-jar";
        let archive = mrpack(&[("overrides/mods/ov-bad.jar", b"ov-bad-jar")], None);
        let mut raw = info(
            vec![
                file_json("mods/bad.jar", bad_bytes),
                file_json("mods/good.jar", good_bytes),
            ],
            &archive,
            Value::Null,
        );
        raw["check"] = json!({
            "state": "works",
            "fix": { "disable": "bad.jar" }
        });
        let pack = PackInfo::from(&raw);
        put(&root.instance_dir(id).join("pack/archive.mrpack"), &archive);
        put(&root.game_dir(id).join("mods/bad.jar"), bad_bytes);
        put(&root.game_dir(id).join("mods/good.jar"), good_bytes);

        installer
            .apply_pack(
                &root,
                id,
                &pack,
                meta(10),
                &crate::mods::pack::PackPicks::default(),
                &CancelToken::new(),
                &|_| {},
            )
            .await
            .unwrap();
        assert!(!root.game_dir(id).join("mods/bad.jar").exists());
        assert!(root.game_dir(id).join("mods/bad.jar.disabled").is_file());
        assert!(root.game_dir(id).join("mods/good.jar").is_file());

        // Override jar disabled on fresh install.
        let id2 = InstanceId::generate();
        raw["check"] = json!({
            "state": "works",
            "fix": { "disable": "ov-bad.jar" }
        });
        let pack2 = PackInfo::from(&raw);
        put(
            &root.instance_dir(id2).join("pack/archive.mrpack"),
            &archive,
        );
        put(&root.game_dir(id2).join("mods/bad.jar"), bad_bytes);
        put(&root.game_dir(id2).join("mods/good.jar"), good_bytes);
        installer
            .apply_pack(
                &root,
                id2,
                &pack2,
                meta(10),
                &crate::mods::pack::PackPicks::default(),
                &CancelToken::new(),
                &|_| {},
            )
            .await
            .unwrap();
        assert!(!root.game_dir(id2).join("mods/ov-bad.jar").exists());
        assert!(
            root.game_dir(id2)
                .join("mods/ov-bad.jar.disabled")
                .is_file()
        );
    }
}

#[tokio::test]
async fn projects_the_catalog_joined_are_followed_in_the_lock() {
    let mut fake = Fake::default();
    fake.add_project(1, "mod", "Sodium Extra");
    fake.add_project(2, "mod", "Sodium");
    let chosen = fake.add_version(
        10,
        1,
        "extra.jar",
        json!({"dependencies": [{"kind": "required", "projectId": id(2)}]}),
    );
    // Installed when its project was another one (9), joined into 2 since.
    fake.add_version(21, 2, "sodium.jar", json!({}));
    let dir = tempfile::tempdir().unwrap();
    touch(dir.path(), "mods/sodium.jar");
    touch(dir.path(), "mods/other.jar");
    let mut other = locked("mods/other.jar", 5, 50);
    other.requires = Some(vec![id(9), id(7)]);
    let mut lock = ContentLock {
        items: vec![locked("mods/sodium.jar", 9, 21), other],
        ..ContentLock::default()
    };
    content::follow_joins(&fake, &mut lock).await;
    assert_eq!(lock.items[0].project_id, id(2));
    // Not in the catalog: as it was.
    assert_eq!(lock.items[1].project_id, id(5));
    assert_eq!(lock.items[1].requires, Some(vec![id(2), id(7)]));

    // So Sodium is there already, not brought again.
    let plan = content::plan(&fake, dir.path(), &fabric(), &lock, &wanted(&chosen), &[])
        .await
        .unwrap();
    let names: Vec<&str> = plan.items.iter().map(|i| i.file_name.as_str()).collect();
    assert_eq!(names, ["extra.jar"]);
}

// ----- maps -----

mod maps {
    use std::io::Write as _;

    use super::*;
    use crate::download::CancelToken;
    use crate::mods::world;

    fn sha(bytes: &[u8]) -> String {
        use sha2::Digest as _;
        hex::encode(sha2::Sha256::digest(bytes))
    }

    fn map_zip(entries: &[(&str, &[u8])], link: Option<&str>) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, bytes) in entries {
            if name.ends_with('/') {
                zip.add_directory(*name, options).unwrap();
            } else {
                zip.start_file(*name, options).unwrap();
                zip.write_all(bytes).unwrap();
            }
        }
        if let Some(link) = link {
            zip.add_symlink(link, "/etc/passwd", options).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn unpack(bytes: &[u8], saves: &Path, name: &str) -> LauncherResult<String> {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("map.zip");
        fs::write(&archive, bytes).unwrap();
        world::unpack(&archive, saves, name, &CancelToken::new())
    }

    #[test]
    fn world_names_are_safe_and_never_taken() {
        assert_eq!(
            world::world_name("Sky Island: Remastered"),
            "Sky Island Remastered"
        );
        assert_eq!(world::world_name("../../etc"), "etc");
        assert_eq!(world::world_name("a\u{0}b\\c/d"), "a b c d");
        assert_eq!(world::world_name("CON"), "Map");
        assert_eq!(world::world_name("..."), "Map");
        assert_eq!(world::world_name(""), "Map");
        assert_eq!(world::world_name(&"x".repeat(300)).len(), 64);

        let dir = tempfile::tempdir().unwrap();
        assert_eq!(world::free_name(dir.path(), "Map"), "Map");
        fs::create_dir(dir.path().join("Map")).unwrap();
        fs::create_dir(dir.path().join(".Map (2).part")).unwrap();
        assert_eq!(world::free_name(dir.path(), "Map"), "Map (3)");
    }

    /// A game in the sandbox may put a link in place of saves/: a map never goes
    /// through it.
    #[cfg(unix)]
    #[test]
    fn a_map_never_goes_through_a_linked_saves_folder() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let saves = dir.path().join("saves");
        std::os::unix::fs::symlink(outside.path(), &saves).unwrap();
        let bytes = map_zip(&[("Sky/level.dat", b"LEVEL")], None);
        assert!(unpack(&bytes, &saves, "autostart").is_err());
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_map_becomes_a_new_world_beside_the_players() {
        let dir = tempfile::tempdir().unwrap();
        let saves = dir.path().join("saves");
        // The world one folder down, with the junk zips carry.
        let bytes = map_zip(
            &[
                ("__MACOSX/Sky/level.dat", b"no"),
                ("Sky/", b""),
                ("Sky/level.dat", b"LEVEL"),
                ("Sky/region/r.0.0.mca", b"REGION"),
                ("Sky/../escape.txt", b"no"),
                ("Sky/CON/x", b"no"),
                ("Sky/a<b", b"no"),
                ("readme.txt", b"outside the world"),
            ],
            Some("Sky/link"),
        );
        fs::create_dir_all(saves.join("Sky")).unwrap();
        fs::write(saves.join("Sky/level.dat"), b"THE PLAYER'S").unwrap();
        let name = unpack(&bytes, &saves, "Sky").unwrap();
        assert_eq!(name, "Sky (2)");
        assert_eq!(
            fs::read(saves.join("Sky/level.dat")).unwrap(),
            b"THE PLAYER'S"
        );
        let world = saves.join("Sky (2)");
        assert_eq!(fs::read(world.join("level.dat")).unwrap(), b"LEVEL");
        assert_eq!(fs::read(world.join("region/r.0.0.mca")).unwrap(), b"REGION");
        assert!(!world.join("readme.txt").exists());
        assert!(!world.join("link").exists());
        assert!(!world.join("CON").exists());
        assert!(!saves.join("escape.txt").exists() && !dir.path().join("escape.txt").exists());
        // Nothing half-made is left beside it.
        let names: Vec<_> = fs::read_dir(&saves)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names.len(), 2, "{names:?}");

        // A world at the top of the zip.
        let top = map_zip(
            &[
                ("level.dat", b"TOP"),
                ("data/x.dat", b"X"),
                ("__MACOSX/._level.dat", b"junk"),
            ],
            None,
        );
        let name = unpack(&top, &saves, "Top").unwrap();
        assert_eq!(
            fs::read(saves.join(&name).join("data/x.dat")).unwrap(),
            b"X"
        );
        assert!(!saves.join(&name).join("__MACOSX").exists());
    }

    #[test]
    fn archives_without_a_world_are_refused_and_leave_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let saves = dir.path().join("saves");
        for bytes in [
            map_zip(&[("readme.txt", b"no world")], None),
            map_zip(&[("a/b/level.dat", b"too deep")], None),
            map_zip(&[("../level.dat", b"outside")], None),
            map_zip(&[("__MACOSX/level.dat", b"junk")], None),
            b"not a zip at all".to_vec(),
        ] {
            assert!(unpack(&bytes, &saves, "Map").is_err());
        }
        let left = fs::read_dir(&saves).map(|d| d.count()).unwrap_or(0);
        assert_eq!(left, 0);
    }

    fn catalog_with_map(archive: &[u8], name: &str, kind: &str) -> (Fake, String) {
        let mut fake = Fake::default();
        fake.add_project(1, kind, "Sky Island");
        let sha = sha(archive);
        let value = json!({
            "id": id(2), "projectId": id(1), "number": "1.0", "published": 1,
            "games": ["1.21.1"], "loaders": [],
            "files": [{"name": name, "size": archive.len(), "sha256": sha, "primary": true,
                       "url": format!("https://files-mods.lapi.sh/f/{sha}/{name}")}],
        });
        let version = Version::from(&value, true).unwrap();
        fake.versions.insert(version.id.clone(), version);
        (fake, id(2))
    }

    #[tokio::test]
    async fn only_a_maps_zip_is_planned() {
        let dir = tempfile::tempdir().unwrap();
        let archive = map_zip(&[("level.dat", b"L")], None);
        let (fake, version) = catalog_with_map(&archive, "sky.zip", "world");
        let plan = world::plan(&fake, dir.path(), &version).await.unwrap();
        assert_eq!(plan.name, "Sky Island");
        assert_eq!(plan.size, archive.len() as u64);
        assert!(plan.kept);

        let (fake, version) = catalog_with_map(&archive, "sky.zip", "mod");
        assert!(world::plan(&fake, dir.path(), &version).await.is_err());
        let (fake, version) = catalog_with_map(&archive, "sky.jar", "world");
        assert!(world::plan(&fake, dir.path(), &version).await.is_err());
    }

    #[tokio::test]
    async fn a_map_is_installed_and_its_zip_removed() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        let installer = content::Installer::new("0.0.0-test").unwrap();
        let archive = map_zip(&[("Sky/level.dat", b"L"), ("Sky/icon.png", b"P")], None);
        let (fake, version) = catalog_with_map(&archive, "sky.zip", "world");
        // The executor finds it in place (nothing is downloaded in a test).
        let zip = root.instance_dir(id).join("pack/map.zip");
        fs::create_dir_all(zip.parent().unwrap()).unwrap();
        fs::write(&zip, &archive).unwrap();
        let seen = std::sync::Mutex::new(Vec::new());
        let emit = |p: content::Progress| seen.lock().unwrap().push(p.phase);
        let name = installer
            .install_world(&fake, &root, id, &version, &CancelToken::new(), &emit)
            .await
            .unwrap();
        assert_eq!(name, "Sky Island");
        let world = root.game_dir(id).join("saves/Sky Island");
        assert_eq!(fs::read(world.join("icon.png")).unwrap(), b"P");
        assert!(!zip.exists());
        let seen = seen.lock().unwrap();
        assert!(seen.contains(&"unpacking"), "{seen:?}");
        assert_eq!(seen.last(), Some(&"done"));
    }
}

// ----- installations from other launchers and folders -----

mod imports {
    use std::io::Write as _;

    use super::*;
    use crate::download::CancelToken;
    use crate::loader::meta::LoaderVersion;
    use crate::mods::import;

    fn zip_of(entries: &[(&str, &[u8])], link: Option<&str>) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, bytes) in entries {
            zip.start_file(*name, options).unwrap();
            zip.write_all(bytes).unwrap();
        }
        if let Some(link) = link {
            zip.add_symlink(link, "/etc/passwd", options).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn fabric_jar(minecraft: &str) -> Vec<u8> {
        let meta = json!({"schemaVersion": 1, "id": "x", "depends": {"minecraft": minecraft}});
        zip_of(&[("fabric.mod.json", meta.to_string().as_bytes())], None)
    }

    fn forge_jar(toml: &str) -> Vec<u8> {
        zip_of(&[("META-INF/mods.toml", toml.as_bytes())], None)
    }

    fn no_events(_: content::Progress) {}

    fn listing(dir: &Path) -> Vec<String> {
        let mut out = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in fs::read_dir(&d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    let rel = p
                        .strip_prefix(dir)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/");
                    out.push(rel);
                }
            }
        }
        out.sort();
        out
    }

    #[test]
    fn versions_are_read_from_dependency_ranges() {
        for (range, want) in [
            ("~1.20.1", Some("1.20.1")),
            (">=1.20.1", Some("1.20.1")),
            ("[1.20.1,1.21)", Some("1.20.1")),
            ("1.20.x", Some("1.20")),
            ("[\"1.19.4\", \"1.20\"]", Some("1.19.4")),
            ("26.1.x", Some("26.1")),
            ("*", None),
            ("0.14.0", None),
            ("abc1.20", None),
        ] {
            assert_eq!(import::first_version(range).as_deref(), want, "{range}");
        }
        let toml = "modLoader=\"javafml\"\n[[dependencies.x]]\n modId=\"forge\"\n versionRange=\"[47,)\"\n[[dependencies.x]]\n modId = \"minecraft\"\n versionRange = \"[1.20.1,1.21)\"\n";
        assert_eq!(import::toml_game(toml).as_deref(), Some("1.20.1"));
        let (game, loader, hint) = import::prism_components(
            r#"{"components":[{"uid":"net.minecraft","version":"1.20.1"},{"uid":"net.minecraftforge","version":"47.2.0"},{"uid":"x","version":"../../x"}]}"#,
        );
        assert_eq!(game.as_deref(), Some("1.20.1"));
        assert_eq!(loader, Some(LoaderKind::Forge));
        assert_eq!(hint.as_deref(), Some("47.2.0"));
        // Cleanroom's own Prism pack calls itself Forge, with its own version.
        let (game, loader, hint) = import::prism_components(
            r#"{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"1.12.2","important":true},{"uid":"org.lwjgl","version":"3.4.3"},{"uid":"net.minecraftforge","version":"0.7.14-alpha"}]}"#,
        );
        assert_eq!(game.as_deref(), Some("1.12.2"));
        assert_eq!(loader, Some(LoaderKind::Cleanroom));
        assert_eq!(hint.as_deref(), Some("0.7.14-alpha"));
        let (_, loader, _) = import::prism_components(
            r#"{"components":[{"uid":"net.minecraft","version":"1.12.2"},{"uid":"net.minecraftforge","version":"14.23.5.2860"}]}"#,
        );
        assert_eq!(loader, Some(LoaderKind::Forge));
        // GT New Horizons' pack for a current Java: Forge with lwjgl3ify's
        // patches, in either order, is lwjgl3ify's.
        for pack in [
            r#"{"components":[{"uid":"net.minecraft","version":"1.7.10"},{"uid":"net.minecraftforge","version":"10.13.4.1614"},{"uid":"me.eigenraven.lwjgl3ify.forgepatches","version":"3.1.0"}]}"#,
            r#"{"components":[{"uid":"me.eigenraven.lwjgl3ify.forgepatches","version":"3.1.0"},{"uid":"net.minecraft","version":"1.7.10"},{"uid":"net.minecraftforge","version":"10.13.4.1614"}]}"#,
        ] {
            let (game, loader, hint) = import::prism_components(pack);
            assert_eq!(game.as_deref(), Some("1.7.10"));
            assert_eq!(loader, Some(LoaderKind::Lwjgl3ify));
            assert_eq!(hint.as_deref(), Some("3.1.0"));
        }
        let (game, loader, hint) = import::prism_components("not json");
        assert_eq!((game, loader, hint), (None, None, None));
    }

    #[test]
    fn loader_versions_follow_the_source_then_the_recommendation() {
        let v = |id: &str, label: &str, stable, recommended| LoaderVersion {
            id: id.to_owned(),
            label: label.to_owned(),
            stable,
            recommended,
        };
        let forge = [
            v("1.20.1-47.3.0", "47.3.0", true, true),
            v("1.20.1-47.2.0", "47.2.0", true, false),
        ];
        assert_eq!(
            import::pick_loader_version(&forge, Some("47.2.0")).as_deref(),
            Some("1.20.1-47.2.0")
        );
        assert_eq!(
            import::pick_loader_version(&forge, Some("1.0")).as_deref(),
            Some("1.20.1-47.3.0")
        );
        let suffixed = [
            v(
                "1.7.10-10.13.4.1614-1.7.10",
                "10.13.4.1614-1.7.10",
                true,
                true,
            ),
            v(
                "1.7.10-10.13.4.1558-1.7.10",
                "10.13.4.1558-1.7.10",
                false,
                false,
            ),
        ];
        assert_eq!(
            import::pick_loader_version(&suffixed, Some("10.13.4.1558")).as_deref(),
            Some("1.7.10-10.13.4.1558-1.7.10")
        );
        assert_eq!(
            import::pick_loader_version(&suffixed, Some("1.7.10-10.13.4.1558")).as_deref(),
            Some("1.7.10-10.13.4.1558-1.7.10")
        );
        let fabric = [
            v("0.17.0-beta", "0.17.0-beta", false, false),
            v("0.16.5", "0.16.5", true, false),
        ];
        assert_eq!(
            import::pick_loader_version(&fabric, None).as_deref(),
            Some("0.16.5")
        );
        assert_eq!(import::pick_loader_version(&[], None), None);
    }

    #[test]
    fn a_prism_instance_comes_with_its_version_and_only_its_game_content() {
        let dir = tempfile::tempdir().unwrap();
        let jar = forge_jar("[[dependencies.x]]\nmodId=\"minecraft\"\nversionRange=\"[1.19.2,)\"");
        let bytes = zip_of(
            &[
                ("Cool/instance.cfg", b"InstanceType=OneSix\nname=Cool \x07Pack\n"),
                (
                    "Cool/mmc-pack.json",
                    br#"{"components":[{"uid":"net.minecraft","version":"1.20.1"},{"uid":"net.minecraftforge","version":"47.2.0"}]}"#,
                ),
                ("Cool/.minecraft/mods/a.jar", &jar),
                ("Cool/.minecraft/config/x.toml", b"x = 1"),
                ("Cool/.minecraft/options.txt", b"fov:70"),
                ("Cool/.minecraft/saves/W/level.dat", b"L"),
                ("Cool/.minecraft/logs/latest.log", b"log"),
                ("Cool/.minecraft/mods/run.exe", b"MZ"),
                ("Cool/.minecraft/config/../../escape.txt", b"no"),
                ("Cool/.minecraft/run.sh", b"#!"),
                ("Cool/libraries/x.jar", b"lib"),
                ("Cool/icon.png", b"P"),
            ],
            Some("Cool/.minecraft/config/link"),
        );
        let path = dir.path().join("export.zip");
        fs::write(&path, &bytes).unwrap();
        let picked = import::read(&path).unwrap();
        let found = &picked.found;
        assert_eq!(found.format, "prism");
        assert_eq!(found.name, "Cool Pack");
        assert_eq!(found.game.as_deref(), Some("1.20.1"));
        assert_eq!(found.loader, Some(LoaderKind::Forge));
        assert!(!found.guessed);
        assert_eq!(picked.loader_hint.as_deref(), Some("47.2.0"));
        assert_eq!((found.files, found.mods, found.left_out), (4, 1, 4));

        let game = dir.path().join("game");
        let id = InstanceId::generate();
        let report = import::copy(&picked, &game, id, &CancelToken::new(), &no_events).unwrap();
        assert_eq!((report.files, report.kept, report.left_out), (4, 0, 4));
        assert_eq!(
            listing(&game),
            [
                "config/x.toml",
                "mods/a.jar",
                "options.txt",
                "saves/W/level.dat"
            ]
        );
        assert_eq!(fs::read(game.join("mods/a.jar")).unwrap(), jar);
        assert!(!dir.path().join("escape.txt").exists());

        // Again (after a stop): what is there is kept.
        let report = import::copy(&picked, &game, id, &CancelToken::new(), &no_events).unwrap();
        assert_eq!((report.files, report.kept), (0, 4));
    }

    /// A zip with one class, as a jar mod.
    fn class_zip(body: &[u8]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file("a.class", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(body).unwrap();
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn prism_jar_mods_come_over_in_their_order() {
        let dir = tempfile::tempdir().unwrap();
        let (optifine, other) = (class_zip(b"optifine"), class_zip(b"other"));
        let pack = br#"{"components":[
            {"uid":"net.minecraft","version":"1.5.2"},
            {"uid":"org.multimc.jarmod.bbbb-2","cachedName":"Other.zip"},
            {"uid":"org.multimc.jarmod.aaaa-1","cachedName":"Cached.zip"},
            {"uid":"org.multimc.jarmod.cccc-3"},
            {"uid":"org.multimc.jarmod.../../x"},
            {"uid":"org.multimc.jarmod.dddd-4"}
        ]}"#;
        let bytes = zip_of(
            &[
                ("Old/instance.cfg", b"name=Old\n"),
                ("Old/mmc-pack.json", pack),
                (
                    "Old/patches/org.multimc.jarmod.aaaa-1.json",
                    br#"{"jarMods":[{"MMC-filename":"aaaa-1.jar","MMC-displayname":"OptiFine_1.5.2.zip"}]}"#,
                ),
                (
                    "Old/patches/org.multimc.jarmod.cccc-3.json",
                    br#"{"jarMods":[{"MMC-filename":"../../evil.jar"}]}"#,
                ),
                ("Old/jarmods/aaaa-1.jar", &optifine),
                ("Old/jarmods/bbbb-2.jar", &other),
                ("Old/jarmods/dddd-4.jar", b"not a zip"),
                ("Old/evil.jar", &other),
                ("Old/.minecraft/options.txt", b"fov:70"),
            ],
            None,
        );
        let path = dir.path().join("old.zip");
        fs::write(&path, &bytes).unwrap();
        let picked = import::read(&path).unwrap();
        assert_eq!(picked.found.game.as_deref(), Some("1.5.2"));
        // cccc-3 names no plain file and has none of its own.
        assert_eq!(picked.found.jar_mods, 3);
        assert_eq!(picked.found.files, 1);

        let root = crate::storage::paths::DataRoot::new(dir.path().join("data")).unwrap();
        let id = InstanceId::generate();
        let (kept, left) = import::take_jar_mods(&picked, &root, id, &CancelToken::new()).unwrap();
        let names: Vec<&str> = kept.iter().map(|k| k.name.as_str()).collect();
        assert_eq!(names, ["Other.zip", "OptiFine_1.5.2.zip"]);
        assert_eq!(left, 1, "the one that is not an archive");
        assert_eq!(
            fs::read(crate::jar_mods::file_path(&root, id, &kept[1].sha1)).unwrap(),
            optifine
        );
        let files = fs::read_dir(root.instance_dir(id).join("jarmods"))
            .unwrap()
            .count();
        assert_eq!(files, 2, "nothing else stays");

        // From a folder as well.
        let folder = dir.path().join("instances/Old");
        fs::create_dir_all(folder.join("jarmods")).unwrap();
        fs::create_dir_all(folder.join(".minecraft")).unwrap();
        fs::write(folder.join("instance.cfg"), b"name=Old\n").unwrap();
        fs::write(folder.join("mmc-pack.json"), pack).unwrap();
        fs::write(folder.join(".minecraft/options.txt"), b"fov:70").unwrap();
        fs::write(folder.join("jarmods/bbbb-2.jar"), &other).unwrap();
        let picked = import::listed(import::read(&folder).unwrap()).unwrap();
        assert_eq!(picked.found.jar_mods, 1);
        let id = InstanceId::generate();
        let (kept, left) = import::take_jar_mods(&picked, &root, id, &CancelToken::new()).unwrap();
        assert_eq!((kept.len(), left), (1, 0));
    }

    #[test]
    fn a_folder_of_mods_has_its_version_and_loader_guessed() {
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path().join("My mods");
        fs::create_dir(&mods).unwrap();
        fs::write(mods.join("a.jar"), fabric_jar("~1.20.1")).unwrap();
        fs::write(mods.join("b.jar"), fabric_jar(">=1.20.1")).unwrap();
        fs::write(mods.join("c.jar.disabled"), fabric_jar("1.19.2")).unwrap();
        fs::write(
            mods.join("d.jar"),
            forge_jar("[[dependencies.d]]\nmodId=\"minecraft\"\nversionRange=\"[1.19.2,1.20)\""),
        )
        .unwrap();
        fs::write(mods.join("notes.txt"), b"hi").unwrap();
        fs::write(mods.join("broken.jar"), b"not a zip").unwrap();
        let picked = import::read(&mods).unwrap();
        let found = &picked.found;
        assert_eq!(found.format, "folder");
        assert_eq!(found.name, "My mods");
        assert_eq!(found.game.as_deref(), Some("1.20.1"));
        assert_eq!(found.loader, Some(LoaderKind::Fabric));
        assert!(found.guessed);
        assert_eq!((found.files, found.mods, found.left_out), (5, 4, 1));
        let game = dir.path().join("game");
        import::copy(
            &picked,
            &game,
            InstanceId::generate(),
            &CancelToken::new(),
            &no_events,
        )
        .unwrap();
        assert_eq!(
            listing(&game),
            [
                "mods/a.jar",
                "mods/b.jar",
                "mods/broken.jar",
                "mods/c.jar.disabled",
                "mods/d.jar"
            ]
        );
    }

    #[test]
    fn a_zipped_game_folder_is_found_one_folder_down() {
        let dir = tempfile::tempdir().unwrap();
        let neo = zip_of(
            &[(
                "META-INF/neoforge.mods.toml",
                b"[[dependencies.x]]\nmodId=\"minecraft\"\nversionRange=\"[1.21.1,)\"" as &[u8],
            )],
            None,
        );
        let quilt = zip_of(
            &[(
                "quilt.mod.json",
                br#"{"quilt_loader":{"depends":[{"id":"minecraft","versions":">=1.21.1"}]}}"#
                    as &[u8],
            )],
            None,
        );
        let bytes = zip_of(
            &[
                ("versions/1.21.1/1.21.1.jar", b"game"),
                ("pack/.minecraft/mods/n.jar", &neo),
                ("pack/.minecraft/resourcepacks/r.zip", b"R"),
            ],
            None,
        );
        let path = dir.path().join("Pack.zip");
        fs::write(&path, &bytes).unwrap();
        let found = import::read(&path).unwrap().found;
        assert_eq!(found.name, "pack");
        assert_eq!(found.loader, Some(LoaderKind::NeoForge));
        assert_eq!(found.game.as_deref(), Some("1.21.1"));
        assert_eq!((found.files, found.left_out), (2, 0));

        // One Quilt mod makes it Quilt (it runs Fabric's mods too).
        let bytes = zip_of(
            &[
                ("mods/a.jar", &fabric_jar("1.21.1")),
                ("mods/b.jar", &fabric_jar("1.21.1")),
                ("mods/q.jar", &quilt),
            ],
            None,
        );
        let path = dir.path().join("Quilt.zip");
        fs::write(&path, &bytes).unwrap();
        let found = import::read(&path).unwrap().found;
        assert_eq!(found.name, "Quilt");
        assert_eq!(found.loader, Some(LoaderKind::Quilt));
    }

    #[test]
    fn nothing_to_bring_in_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        for (name, bytes) in [
            ("a.zip", zip_of(&[("readme.txt", b"hi")], None)),
            ("b.zip", zip_of(&[("x/y/z/mods/a.jar", b"too deep")], None)),
            ("c.zip", zip_of(&[("mods/run.exe", b"MZ")], None)),
            ("d.zip", b"not a zip".to_vec()),
        ] {
            let path = dir.path().join(name);
            fs::write(&path, bytes).unwrap();
            assert!(import::read(&path).is_err(), "{name}");
        }
        let empty = dir.path().join("empty");
        fs::create_dir(&empty).unwrap();
        assert!(import::read(&empty).is_err());
    }

    /// A Prism instance folder `name` in `dir`, with one mod.
    fn prism_instance(dir: &Path, folder: &str, name: &str, game: &str) {
        let root = dir.join(folder);
        fs::create_dir_all(root.join(".minecraft/mods")).unwrap();
        fs::write(root.join("instance.cfg"), format!("name={name}\n")).unwrap();
        fs::write(
            root.join("mmc-pack.json"),
            format!(r#"{{"components":[{{"uid":"net.minecraft","version":"{game}"}}]}}"#),
        )
        .unwrap();
        fs::write(root.join(".minecraft/mods/a.jar"), fabric_jar(game)).unwrap();
    }

    #[test]
    fn a_launcher_folder_holds_many_instances() {
        let dir = tempfile::tempdir().unwrap();
        let prism = dir.path().join("PrismLauncher");
        let instances = prism.join("instances");
        prism_instance(&instances, "b", "Second", "1.21.1");
        prism_instance(&instances, "a", "First", "1.20.1");
        // Not instances: Prism's own folders, a broken one.
        fs::create_dir_all(instances.join("_LAUNCHER_TEMP")).unwrap();
        fs::create_dir_all(instances.join("broken")).unwrap();
        fs::write(instances.join("broken/instance.cfg"), b"name=Broken\n").unwrap();
        fs::write(instances.join("instgroups.json"), b"{}").unwrap();

        // The launcher's folder and its instances folder hold the same.
        for path in [&prism, &instances] {
            let batch = import::read_all(path).unwrap();
            let names: Vec<&str> = batch.picked.iter().map(|p| p.found.name.as_str()).collect();
            assert_eq!(names, ["First", "Second",], "{}", path.display());
            assert_eq!(batch.skipped, 1, "the broken one");
            let keys: Vec<u32> = batch.picked.iter().map(|p| p.found.key).collect();
            assert_eq!(keys, [0, 1]);
            assert_eq!(batch.picked[1].found.game.as_deref(), Some("1.21.1"));
        }

        // Each is listed again when it is copied.
        let batch = import::read_all(&prism).unwrap();
        let picked = import::listed(batch.picked[1].clone()).unwrap();
        assert_eq!(picked.found.key, 1);
        let game = dir.path().join("game");
        let report = import::copy(
            &picked,
            &game,
            InstanceId::generate(),
            &CancelToken::new(),
            &no_events,
        )
        .unwrap();
        assert_eq!(report.files, 1);
        assert_eq!(listing(&game), ["mods/a.jar"]);

        // One instance picked is read as it was.
        let one = import::read_all(&instances.join("a")).unwrap();
        assert_eq!(one.picked.len(), 1);
        assert_eq!(one.picked[0].found.name, "First");
        assert_eq!(one.picked[0].found.files, 1);
    }

    #[test]
    fn prism_groups_come_with_the_instances() {
        let dir = tempfile::tempdir().unwrap();
        let prism = dir.path().join("PrismLauncher");
        let instances = prism.join("instances");
        prism_instance(&instances, "atm", "All the Mods", "1.20.1");
        prism_instance(&instances, "pvp", "Arena", "1.8.9");
        prism_instance(&instances, "plain", "Plain", "1.21.1");
        // As Prism Launcher writes it, in its data folder.
        fs::write(
            prism.join("instgroups.json"),
            br#"{"formatVersion": "1", "groups": {
                "Modpacks": {"hidden": false, "icon": "", "instances": ["atm"]},
                "PvP": {"hidden": true, "instances": ["pvp", "gone"]}
            }}"#,
        )
        .unwrap();
        let group = |batch: &import::Batch, name: &str| {
            batch
                .picked
                .iter()
                .find(|p| p.found.name == name)
                .and_then(|p| p.group.clone())
        };
        for path in [&prism, &instances] {
            let batch = import::read_all(path).unwrap();
            assert_eq!(group(&batch, "All the Mods").as_deref(), Some("Modpacks"));
            assert_eq!(group(&batch, "Arena").as_deref(), Some("PvP"));
            assert_eq!(group(&batch, "Plain"), None);
            // Kept when the files are listed again for the copy.
            let again = import::listed(batch.picked[0].clone()).unwrap();
            assert_eq!(again.group, batch.picked[0].group);
        }

        // Older Prism and MultiMC keep it in the instances folder.
        fs::remove_file(prism.join("instgroups.json")).unwrap();
        fs::write(
            instances.join("instgroups.json"),
            br#"{"formatVersion": 1, "groups": {"Old": {"instances": ["plain"]}}}"#,
        )
        .unwrap();
        let batch = import::read_all(&instances).unwrap();
        assert_eq!(group(&batch, "Plain").as_deref(), Some("Old"));

        // Broken, of another version or too large: the instances come without groups.
        for text in [
            b"{not json".to_vec(),
            br#"{"formatVersion": "2", "groups": {"X": {"instances": ["plain"]}}}"#.to_vec(),
            [
                br#"{"formatVersion": "1", "groups": {"X": {"instances": ["plain"]}}, "pad": ""#
                    .as_slice(),
                &vec![b'a'; 300 * 1024],
                br#""}"#.as_slice(),
            ]
            .concat(),
        ] {
            fs::write(instances.join("instgroups.json"), text).unwrap();
            let batch = import::read_all(&instances).unwrap();
            assert_eq!(batch.picked.len(), 3);
            assert!(batch.picked.iter().all(|p| p.group.is_none()));
        }
    }

    #[test]
    fn launchers_are_looked_for_in_their_usual_places() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let home = dir.path().join("home");
        // Prism keeps its instances where its config says.
        let prism = data.join("PrismLauncher");
        fs::create_dir_all(&prism).unwrap();
        fs::write(
            prism.join("prismlauncher.cfg"),
            b"Language=ru\nInstanceDir=elsewhere\n",
        )
        .unwrap();
        prism_instance(&prism.join("elsewhere"), "x", "X", "1.20.1");
        prism_instance(&prism.join("instances"), "unused", "Unused", "1.20.1");
        // MultiMC with no instances is not shown.
        fs::create_dir_all(data.join("multimc/instances")).unwrap();
        // Prism from Flathub.
        let flat = home.join(".var/app/org.prismlauncher.PrismLauncher/data/PrismLauncher");
        prism_instance(&flat.join("instances"), "y", "Y", "1.21.1");
        prism_instance(&flat.join("instances"), "z", "Z", "1.21.1");

        let places = import::places(Some(&data), Some(&home));
        let found: Vec<(&str, u32)> = places.iter().map(|p| (p.launcher, p.count)).collect();
        assert_eq!(found, [("prism", 1), ("prism", 2)]);
        assert!(places[0].path.ends_with("elsewhere"));
        assert!(import::places(None, None).is_empty());
    }

    #[test]
    fn official_version_ids_name_the_game_and_loader() {
        type Case<'a> = (
            &'a str,
            Option<&'a str>,
            Option<&'a str>,
            Option<LoaderKind>,
            Option<&'a str>,
        );
        let cases: [Case; 15] = [
            ("1.21.1", None, Some("1.21.1"), None, None),
            (
                "fabric-loader-0.16.9-1.21.1",
                None,
                Some("1.21.1"),
                Some(LoaderKind::Fabric),
                Some("0.16.9"),
            ),
            (
                "quilt-loader-0.26.4-1.20.1",
                None,
                Some("1.20.1"),
                Some(LoaderKind::Quilt),
                Some("0.26.4"),
            ),
            (
                "1.20.1-forge-47.2.0",
                None,
                Some("1.20.1"),
                Some(LoaderKind::Forge),
                Some("47.2.0"),
            ),
            (
                "1.12.2-forge1.12.2-14.23.5.2860",
                None,
                Some("1.12.2"),
                Some(LoaderKind::Forge),
                Some("14.23.5.2860"),
            ),
            (
                "neoforge-21.1.77",
                None,
                Some("1.21.1"),
                Some(LoaderKind::NeoForge),
                Some("21.1.77"),
            ),
            (
                "neoforge-20.2.86",
                Some("1.20.2"),
                Some("1.20.2"),
                Some(LoaderKind::NeoForge),
                Some("20.2.86"),
            ),
            (
                "neoforge-26.1.2.122",
                None,
                Some("26.1.2"),
                Some(LoaderKind::NeoForge),
                Some("26.1.2.122"),
            ),
            (
                "neoforge-26.3.0.88",
                None,
                Some("26.3"),
                Some(LoaderKind::NeoForge),
                Some("26.3.0.88"),
            ),
            (
                "neoforge-47.1.106",
                None,
                Some("1.20.1"),
                Some(LoaderKind::NeoForge),
                Some("47.1.106"),
            ),
            ("1.20.1-OptiFine_HD_U_I6", None, Some("1.20.1"), None, None),
            // Snapshots, pre-releases and candidates hold `-` in the game's name.
            (
                "fabric-loader-0.18.4-26.4-snapshot-4",
                Some("26.4-snapshot-4"),
                Some("26.4-snapshot-4"),
                Some(LoaderKind::Fabric),
                Some("0.18.4"),
            ),
            (
                "fabric-loader-0.16.9-1.21-pre1",
                None,
                Some("1.21-pre1"),
                Some(LoaderKind::Fabric),
                Some("0.16.9"),
            ),
            (
                "quilt-loader-0.26.4-beta.1-1.20.1",
                None,
                Some("1.20.1"),
                Some(LoaderKind::Quilt),
                Some("0.26.4-beta.1"),
            ),
            ("My pack", Some("1.19.2"), Some("1.19.2"), None, None),
        ];
        for (id, inherits, game, loader, hint) in cases {
            let (g, l, h) = import::profile_version(id, inherits);
            assert_eq!(
                (g.as_deref(), l, h.as_deref()),
                (game, loader, hint),
                "{id}"
            );
        }
    }

    #[test]
    fn the_official_launcher_folder_holds_its_profiles() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let mc = data.join(".minecraft");
        fs::create_dir_all(mc.join("saves/World")).unwrap();
        fs::write(mc.join("saves/World/level.dat"), b"L").unwrap();
        fs::write(mc.join("options.txt"), b"fov:70").unwrap();
        // Not content: the game's own files are never walked or copied.
        fs::create_dir_all(mc.join("assets/objects/ab")).unwrap();
        fs::write(mc.join("assets/objects/ab/abcdef"), b"x").unwrap();
        fs::create_dir_all(mc.join("versions/neoforge-21.1.77")).unwrap();
        fs::write(
            mc.join("versions/neoforge-21.1.77/neoforge-21.1.77.json"),
            br#"{"inheritsFrom":"1.21.1"}"#,
        )
        .unwrap();
        let modded = dir.path().join("Modded");
        fs::create_dir_all(modded.join("mods")).unwrap();
        fs::write(modded.join("mods/a.jar"), fabric_jar("1.21.1")).unwrap();
        let profiles = serde_json::json!({
            "profiles": {
                "a": { "name": "", "type": "latest-release", "lastVersionId": "latest-release", "lastUsed": "2026-10-01T00:00:00Z" },
                "b": { "name": "Neo", "type": "custom", "lastVersionId": "neoforge-21.1.77", "lastUsed": "2026-10-03T00:00:00Z" },
                "c": { "name": "Modded", "type": "custom", "lastVersionId": "fabric-loader-0.16.9-1.21.1", "gameDir": modded.to_str().unwrap(), "lastUsed": "2026-10-02T00:00:00Z" },
                "d": { "name": "Gone", "type": "custom", "lastVersionId": "1.20.1", "gameDir": dir.path().join("gone").to_str().unwrap() },
                "e": { "name": "", "type": "custom", "lastVersionId": "fabric-loader-0.16.9-1.20.1", "lastUsed": "2026-09-01T00:00:00Z" }
            }
        });
        fs::write(mc.join("launcher_profiles.json"), profiles.to_string()).unwrap();

        let batch = import::read_all(&mc).unwrap();
        let rows: Vec<(&str, Option<&str>, Option<LoaderKind>, bool)> = batch
            .picked
            .iter()
            .map(|p| {
                (
                    p.found.name.as_str(),
                    p.found.game.as_deref(),
                    p.found.loader,
                    p.found.shared,
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("Neo", Some("1.21.1"), Some(LoaderKind::NeoForge), true),
                ("Modded", Some("1.21.1"), Some(LoaderKind::Fabric), false),
                ("", None, None, true),
                (
                    "Fabric 1.20.1",
                    Some("1.20.1"),
                    Some(LoaderKind::Fabric),
                    true
                ),
            ],
            "the last used first; the one whose folder is gone left out, the unnamed one named"
        );
        assert!(batch.picked.iter().all(|p| p.found.format == "minecraft"));
        assert_eq!(batch.picked[2].found.preset, Some("release"));
        assert_eq!(batch.picked[0].loader_hint.as_deref(), Some("21.1.77"));
        assert_eq!(batch.skipped, 0);

        // The default folder's profile brings its content only.
        let picked = import::listed(batch.picked[0].clone()).unwrap();
        let game = dir.path().join("game");
        import::copy(
            &picked,
            &game,
            InstanceId::generate(),
            &CancelToken::new(),
            &no_events,
        )
        .unwrap();
        assert_eq!(listing(&game), ["options.txt", "saves/World/level.dat"]);

        let places = import::places(Some(&data), None);
        let found: Vec<(&str, u32)> = places.iter().map(|p| (p.launcher, p.count)).collect();
        assert_eq!(found, [("minecraft", 4)]);
    }

    #[test]
    fn a_game_folder_brings_its_mods_data_and_none_of_the_games_own() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("src");
        write(&game.join("mods/a.jar"), &fabric_jar("1.20.1"));
        write(&game.join("tacz/packs/guns/deep/ak.json"), b"{}");
        write(&game.join("XaeroWaypoints/Multiplayer/w.txt"), b"w");
        write(&game.join("assets/objects/ab/abcd"), b"a");
        write(&game.join("webcache2/Cache/data_0"), b"c");
        write(&game.join("profilekeys/key.json"), b"k");
        let picked = import::read(&game).unwrap();
        let copied = copied(&picked, dir.path());
        for brought in [
            "mods/a.jar",
            "tacz/packs/guns/deep/ak.json",
            "XaeroWaypoints/Multiplayer/w.txt",
        ] {
            assert!(copied.iter().any(|c| c == brought), "{brought}: {copied:?}");
        }
        for left in ["assets/", "webcache2/", "profilekeys/"] {
            assert!(
                !copied.iter().any(|c| c.starts_with(left)),
                "{left}: {copied:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn links_in_a_folder_are_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("secret.jar"), b"S").unwrap();
        let game = dir.path().join("src");
        fs::create_dir_all(game.join("mods")).unwrap();
        fs::write(game.join("mods/a.jar"), fabric_jar("1.20.1")).unwrap();
        std::os::unix::fs::symlink(&outside, game.join("mods/linked")).unwrap();
        std::os::unix::fs::symlink(outside.join("secret.jar"), game.join("mods/s.jar")).unwrap();
        std::os::unix::fs::symlink(&outside, game.join("config")).unwrap();
        let picked = import::read(&game).unwrap();
        assert_eq!(picked.found.files, 1);
        let target = dir.path().join("game");
        import::copy(
            &picked,
            &target,
            InstanceId::generate(),
            &CancelToken::new(),
            &no_events,
        )
        .unwrap();
        assert_eq!(listing(&target), ["mods/a.jar"]);
    }

    fn write(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    type Row<'a> = (&'a str, &'a str, Option<&'a str>, Option<LoaderKind>, bool);

    fn rows(batch: &import::Batch) -> Vec<Row<'_>> {
        batch
            .picked
            .iter()
            .map(|p| {
                (
                    p.found.format,
                    p.found.name.as_str(),
                    p.found.game.as_deref(),
                    p.found.loader,
                    p.found.guessed,
                )
            })
            .collect()
    }

    fn copied(picked: &import::Picked, dir: &Path) -> Vec<String> {
        let picked = import::listed(picked.clone()).unwrap();
        let game = tempfile::tempdir_in(dir).unwrap().keep();
        import::copy(
            &picked,
            &game,
            InstanceId::generate(),
            &CancelToken::new(),
            &no_events,
        )
        .unwrap();
        let mut list = listing(&game);
        list.sort();
        list
    }

    /// TLauncher's game folder: its own mods, a Forge build and a Fabric
    /// build with folders of their own, a vanilla version without one.
    fn tlauncher(mc: &Path) {
        write(
            &mc.join("TlauncherProfiles.json"),
            br#"{"accounts":{"x":{"accessToken":"secret"}}}"#,
        );
        write(&mc.join("mods/own.jar"), &fabric_jar("1.20.1"));
        let pack = mc.join("versions/Pack");
        write(
            &pack.join("Pack.json"),
            br#"{"id":"Pack","inheritsFrom":"1.12.2","libraries":[
                {"name":"org.tlauncher:authlib:2.0.28.11"},
                {"name":"net.minecraftforge:forge:1.12.2-14.23.5.2860"}]}"#,
        );
        write(&pack.join("Pack.jar"), b"patched client");
        write(&pack.join("mods/a.jar"), &forge_jar("x"));
        write(&pack.join("mods/tl_skin_cape_forge_1.12.2-1.4.jar"), b"tl");
        write(&pack.join("mods/TLSkinCape-1.0.jar"), b"tl");
        write(&pack.join("config/x.cfg"), b"x");
        write(&pack.join("natives/lwjgl.dll"), b"MZ");
        let fabric = mc.join("versions/Fab");
        write(
            &fabric.join("Fab.json"),
            br#"{"id":"Fab","inheritsFrom":"1.21.1","libraries":[
                {"name":"net.fabricmc:intermediary:1.21.1"},
                {"name":"net.fabricmc:fabric-loader:0.16.9"}]}"#,
        );
        write(&fabric.join("mods/b.jar"), &fabric_jar("1.21.1"));
        write(
            &mc.join("versions/1.20.1/1.20.1.json"),
            br#"{"id":"1.20.1"}"#,
        );
        write(&mc.join("versions/1.20.1/1.20.1.jar"), b"client");
    }

    #[test]
    fn tlauncher_builds_come_without_its_skin_mod_jars_or_accounts() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let mc = data.join(".minecraft");
        tlauncher(&mc);

        let batch = import::read_all(&mc).unwrap();
        assert_eq!(
            rows(&batch),
            [
                (
                    "tlauncher",
                    "TLauncher",
                    Some("1.20.1"),
                    Some(LoaderKind::Fabric),
                    true
                ),
                (
                    "tlauncher",
                    "Fab",
                    Some("1.21.1"),
                    Some(LoaderKind::Fabric),
                    false
                ),
                (
                    "tlauncher",
                    "Pack",
                    Some("1.12.2"),
                    Some(LoaderKind::Forge),
                    false
                ),
            ],
        );
        assert_eq!(
            batch.skipped, 0,
            "a version without a folder of its own is no build"
        );
        assert_eq!(batch.picked[1].loader_hint.as_deref(), Some("0.16.9"));
        assert_eq!(
            batch.picked[2].loader_hint.as_deref(),
            Some("1.12.2-14.23.5.2860")
        );
        assert_eq!(
            copied(&batch.picked[2], dir.path()),
            ["config/x.cfg", "mods/a.jar"]
        );
        // Its own game folder: never its accounts file or versions.
        assert_eq!(copied(&batch.picked[0], dir.path()), ["mods/own.jar"]);

        // Its usual place is TLauncher's, with all three.
        let places = import::places(Some(&data), None);
        let found: Vec<(&str, u32)> = places.iter().map(|p| (p.launcher, p.count)).collect();
        assert_eq!(found, [("tlauncher", 3)]);
        let batch = import::read_all(&places[0].path).unwrap();
        let names: Vec<&str> = batch.picked.iter().map(|p| p.found.name.as_str()).collect();
        assert_eq!(names, ["TLauncher", "Fab", "Pack"]);
        // Its versions folder holds the builds alone.
        let batch = import::read_all(&mc.join("versions")).unwrap();
        let names: Vec<&str> = batch.picked.iter().map(|p| p.found.name.as_str()).collect();
        assert_eq!(names, ["Fab", "Pack"]);

        // With the official launcher's profiles as well, both are listed.
        let profiles = json!({"profiles": {"a": {"name": "Plain", "type": "custom", "lastVersionId": "1.20.1"}}});
        write(
            &mc.join("launcher_profiles.json"),
            profiles.to_string().as_bytes(),
        );
        let batch = import::read_all(&mc).unwrap();
        let names: Vec<(&str, &str)> = batch
            .picked
            .iter()
            .map(|p| (p.found.format, p.found.name.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("minecraft", "Plain"),
                ("tlauncher", "Fab"),
                ("tlauncher", "Pack")
            ]
        );
        let places = import::places(Some(&data), None);
        let found: Vec<(&str, u32)> = places.iter().map(|p| (p.launcher, p.count)).collect();
        assert_eq!(found, [("tlauncher", 3)]);
    }

    #[test]
    fn tlauncher_settings_may_name_another_game_folder() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let elsewhere = dir.path().join("Games/TL");
        tlauncher(&elsewhere);
        let path = elsewhere
            .to_str()
            .unwrap()
            .replace('\\', "\\\\")
            .replace(':', "\\:");
        write(
            &data.join(".tlauncher/tlauncher-2.0.properties"),
            format!("#x\nminecraft.gamedir={path}\n").as_bytes(),
        );
        let places = import::places(Some(&data), None);
        let found: Vec<(&str, u32)> = places.iter().map(|p| (p.launcher, p.count)).collect();
        assert_eq!(found, [("tlauncher", 3)]);
        // A relative folder is never read against ours.
        write(
            &data.join(".tlauncher/tlauncher-2.0.properties"),
            b"minecraft.gamedir=../../Games/TL\n",
        );
        assert!(import::places(Some(&data), None).is_empty());
    }

    #[test]
    fn other_launchers_instances_say_what_they_are() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let home = dir.path().join("home");

        let atl = data.join("ATLauncher/instances");
        write(
            &atl.join("ATM/instance.json"),
            br#"{"id":"1.20.1","launcher":{"name":"All the Mods \u0007 9","pack":"ATM9",
                "loaderVersion":{"type":"Forge","version":"47.2.0"}}}"#,
        );
        write(&atl.join("ATM/mods/a.jar"), &forge_jar("x"));
        write(&atl.join("ATM/instance.json.bak"), b"{}");
        write(
            &atl.join("Vanilla/instance.json"),
            br#"{"id":"1.21.4","launcher":{"name":"Plain"}}"#,
        );
        write(&atl.join("Vanilla/saves/W/level.dat"), b"L");

        let gd = data.join("gdlauncher_next/instances");
        write(
            &gd.join("Old GD/config.json"),
            br#"{"loader":{"loaderType":"fabric","loaderVersion":"0.14.21","mcVersion":"1.20.1"}}"#,
        );
        write(&gd.join("Old GD/mods/a.jar"), &fabric_jar("1.20.1"));
        let carbon = data.join("gdlauncher_carbon/data/instances");
        write(
            &carbon.join("c1/instance.json"),
            br#"{"name":"Carbon","game_configuration":{"version":{"Standard":{
                "release":"1.21.1","modloaders":[{"type_":"Neoforge","version":"21.1.77"}]}}}}"#,
        );
        write(&carbon.join("c1/instance/mods/a.jar"), &forge_jar("x"));
        write(&carbon.join("c1/instance/options.txt"), b"fov:70");

        let cf = home.join("curseforge/minecraft/Instances");
        write(
            &cf.join("Better MC/minecraftinstance.json"),
            br#"{"name":"Better MC","gameVersion":"1.20.1","baseModLoader":{
                "name":"fabric-0.15.11-1.20.1","forgeVersion":"0.15.11","minecraftVersion":"1.20.1","type":4},
                "installedAddons":[{"addonID":306612}]}"#,
        );
        write(&cf.join("Better MC/mods/a.jar"), &fabric_jar("1.20.1"));
        write(
            &cf.join("Neo/minecraftinstance.json"),
            br#"{"name":"Neo","gameVersion":"1.21.1","baseModLoader":{"name":"neoforge-21.1.77","type":6}}"#,
        );
        write(&cf.join("Neo/config/x.toml"), b"x");

        let modrinth = data.join("ModrinthApp");
        write(&modrinth.join("app.db"), b"SQLite format 3\0");
        write(
            &modrinth.join("profiles/Fabulous/mods/a.jar"),
            &fabric_jar(">=1.21.1"),
        );
        write(
            &modrinth.join("profiles/Older/profile.json"),
            br#"{"metadata":{"name":"Older","game_version":"1.19.2","loader":"quilt","loader_version":{"id":"0.20.2"}}}"#,
        );
        write(
            &modrinth.join("profiles/Older/mods/a.jar"),
            &fabric_jar("1.19.2"),
        );
        write(&modrinth.join("profiles/Empty/logs/latest.log"), b"log");

        let places = import::places(Some(&data), Some(&home));
        let found: Vec<(&str, u32)> = places.iter().map(|p| (p.launcher, p.count)).collect();
        assert_eq!(
            found,
            [
                ("atlauncher", 2),
                ("gdlauncher", 1),
                ("gdlauncher", 1),
                ("modrinth", 2),
                ("curseforge", 2),
            ]
        );
        let read = |n: usize| import::read_all(&places[n].path).unwrap();
        assert_eq!(
            rows(&read(0)),
            [
                (
                    "atlauncher",
                    "All the Mods 9",
                    Some("1.20.1"),
                    Some(LoaderKind::Forge),
                    false
                ),
                ("atlauncher", "Plain", Some("1.21.4"), None, false),
            ]
        );
        assert_eq!(read(0).picked[0].loader_hint.as_deref(), Some("47.2.0"));
        assert_eq!(
            rows(&read(1)),
            [(
                "gdlauncher",
                "Old GD",
                Some("1.20.1"),
                Some(LoaderKind::Fabric),
                false
            )]
        );
        let carbon = read(2);
        assert_eq!(
            rows(&carbon),
            [(
                "gdlauncher",
                "Carbon",
                Some("1.21.1"),
                Some(LoaderKind::NeoForge),
                false
            )]
        );
        assert_eq!(
            copied(&carbon.picked[0], dir.path()),
            ["mods/a.jar", "options.txt"]
        );
        assert_eq!(
            rows(&read(3)),
            [
                (
                    "modrinth",
                    "Fabulous",
                    Some("1.21.1"),
                    Some(LoaderKind::Fabric),
                    true
                ),
                (
                    "modrinth",
                    "Older",
                    Some("1.19.2"),
                    Some(LoaderKind::Quilt),
                    false
                ),
            ]
        );
        assert_eq!(read(3).picked[1].loader_hint.as_deref(), Some("0.20.2"));
        let cf = read(4);
        assert_eq!(
            rows(&cf),
            [
                (
                    "curseforge",
                    "Better MC",
                    Some("1.20.1"),
                    Some(LoaderKind::Fabric),
                    false
                ),
                (
                    "curseforge",
                    "Neo",
                    Some("1.21.1"),
                    Some(LoaderKind::NeoForge),
                    false
                ),
            ]
        );
        assert_eq!(cf.picked[0].loader_hint.as_deref(), Some("0.15.11"));
        assert_eq!(cf.picked[1].loader_hint.as_deref(), Some("21.1.77"));
        // The launcher's own file stays behind.
        assert_eq!(copied(&cf.picked[0], dir.path()), ["mods/a.jar"]);

        // One instance dropped is read on its own.
        let one = import::read_all(&atl.join("ATM")).unwrap();
        assert_eq!(rows(&one)[0].1, "All the Mods 9");
        let one = import::read_all(&modrinth.join("profiles/Fabulous")).unwrap();
        assert_eq!(rows(&one)[0].0, "modrinth");
    }

    #[test]
    fn junk_in_other_launchers_files_is_not_believed() {
        let dir = tempfile::tempdir().unwrap();
        let atl = dir.path().join("ATLauncher/instances");
        for (name, file) in [
            ("bad json", &b"{not json"[..]),
            ("not an object", br#"{"launcher":"x"}"#),
            ("big", &[b' '; 2 * 1024 * 1024][..]),
        ] {
            write(&atl.join(name).join("instance.json"), file);
            write(&atl.join(name).join("mods/a.jar"), &fabric_jar("1.20.1"));
        }
        write(
            &atl.join("lies/instance.json"),
            br#"{"id":"../../etc","launcher":{"name":"\u0000\u001b[31mRed\n","loaderVersion":{"type":"Rift; rm -rf","version":"$(x)"}}}"#,
        );
        write(&atl.join("lies/mods/a.jar"), &fabric_jar("1.20.1"));
        let batch = import::read_all(&atl).unwrap();
        assert_eq!(
            rows(&batch),
            [(
                "atlauncher",
                "[31mRed",
                Some("1.20.1"),
                Some(LoaderKind::Fabric),
                true
            )],
            "a version that is no version is guessed from the mods, with the loader"
        );
        assert_eq!(batch.picked[0].loader_hint, None);

        // A mod's own `config.json` in a dropped game folder is no instance.
        let game = dir.path().join("game");
        write(
            &game.join("config/config.json"),
            br#"{"loader":{"loaderType":"forge","mcVersion":"1.0"}}"#,
        );
        write(&game.join("mods/a.jar"), &fabric_jar("1.20.1"));
        let batch = import::read_all(&game).unwrap();
        assert_eq!(
            rows(&batch),
            [(
                "folder",
                "game",
                Some("1.20.1"),
                Some(LoaderKind::Fabric),
                true
            )]
        );

        // A version file that names another id or no libraries.
        let mc = dir.path().join("tl");
        write(&mc.join("TlauncherProfiles.json"), b"{}");
        write(
            &mc.join("versions/X/X.json"),
            br#"{"id":"../../evil","inheritsFrom":"1.20.1","libraries":"no"}"#,
        );
        write(&mc.join("versions/X/mods/a.jar"), &forge_jar("x"));
        write(&mc.join("versions/..bad/..bad.json"), br#"{"id":"1.20.1"}"#);
        write(&mc.join("versions/..bad/mods/a.jar"), &forge_jar("x"));
        let batch = import::read_all(&mc.join("versions")).unwrap();
        assert_eq!(
            rows(&batch),
            [("tlauncher", "X", Some("1.20.1"), None, false)]
        );
    }

    #[test]
    fn version_files_name_their_loader_by_its_library() {
        let cases = [
            (
                json!({"id": "1.20.1-forge-47.2.0", "inheritsFrom": "1.20.1"}),
                Some("1.20.1"),
                Some(LoaderKind::Forge),
                Some("47.2.0"),
            ),
            (
                json!({"id": "Mine", "libraries": [{"name": "net.minecraftforge:forge:1.16.5-36.2.39:universal"}]}),
                Some("1.16.5"),
                Some(LoaderKind::Forge),
                Some("1.16.5-36.2.39"),
            ),
            (
                json!({"id": "q", "inheritsFrom": "1.20.4", "libraries": [
                    {"name": "org.quiltmc:quilt-loader:0.26.0"},
                    {"name": "net.fabricmc:fabric-loader:0.15.0"}]}),
                Some("1.20.4"),
                Some(LoaderKind::Quilt),
                Some("0.26.0"),
            ),
            (
                json!({"id": "n", "inheritsFrom": "1.20.1", "libraries": [{"name": "net.neoforged:forge:1.20.1-47.1.106"}]}),
                Some("1.20.1"),
                Some(LoaderKind::NeoForge),
                Some("1.20.1-47.1.106"),
            ),
            // Cleanroom's whole profile inherits from nothing.
            (
                json!({"id": "Cleanroom-0.7.14-alpha", "libraries": [
                    {"name": "com.cleanroommc:cleanroom:0.7.14-alpha:universal"},
                    {"name": "org.lwjgl:lwjgl:3.4.3"}]}),
                Some("1.12.2"),
                Some(LoaderKind::Cleanroom),
                Some("0.7.14-alpha"),
            ),
            // So does lwjgl3ify's, whatever its libraries' order.
            (
                json!({"id": "1.7.10-Forge10.13.4.1614-1.7.10-lwjgl3ify-3.1.0", "libraries": [
                    {"name": "com.github.GTNewHorizons:lwjgl3ify:3.1.0:forgePatches"},
                    {"name": "net.minecraftforge:forge:1.7.10-10.13.4.1614-1.7.10:universal"}]}),
                Some("1.7.10"),
                Some(LoaderKind::Lwjgl3ify),
                Some("3.1.0"),
            ),
            (
                json!({"id": "1.20.1-OptiFine_HD_U_I6", "inheritsFrom": "1.20.1"}),
                Some("1.20.1"),
                None,
                None,
            ),
            (
                json!({"libraries": [{"name": "a:b"}, {"name": 7}]}),
                None,
                None,
                None,
            ),
        ];
        for (value, game, loader, hint) in cases {
            let (g, l, h) = import::version_file(&value, "folder");
            assert_eq!(
                (g.as_deref(), l, h.as_deref()),
                (game, loader, hint),
                "{value}"
            );
        }
    }
}

#[test]
fn a_packwiz_pack_keeps_its_source_without_a_page_to_open() {
    let project = Project::from(&json!({
        "id": id(1), "kind": "modpack", "title": "My Pack",
        "sources": [
            { "source": "packwiz", "url": "https://raw.githubusercontent.com/me/pack/main/pack.toml" },
            { "source": "elsewhere", "url": "https://example.com" },
        ],
    }))
    .unwrap();
    assert_eq!(project.sources.len(), 1);
    assert_eq!(project.sources[0].source, "packwiz");
    assert_eq!(project.sources[0].url, None);
}

#[test]
fn a_project_from_another_site_opens_its_authors_page_over_https_only() {
    let project = Project::from(&json!({
        "id": id(1), "kind": "mod", "title": "OptiFine",
        "sources": [{ "source": "external", "url": "https://optifine.net/home" }],
    }))
    .unwrap();
    assert_eq!(project.sources[0].source, "external");
    assert_eq!(
        project.sources[0].url.as_deref(),
        Some("https://optifine.net/home")
    );
    for url in [
        "http://optifine.net/home",
        "javascript:alert(1)",
        "file:///etc/passwd",
        "https://user:pw@optifine.net/",
    ] {
        let project = Project::from(&json!({
            "id": id(1), "kind": "mod",
            "sources": [{ "source": "external", "url": url }],
        }))
        .unwrap();
        assert_eq!(project.sources[0].url, None, "{url}");
    }
}

#[test]
fn a_fenek_studio_project_keeps_studio_source_without_external_page() {
    let hit = Hit::from(&json!({
        "id": id(1),
        "kind": "resourcepack",
        "slug": "fenek-crisp-32x",
        "title": "Fenek Crisp 32x",
        "sources": ["studio", "modrinth", "curseforge"],
    }))
    .unwrap();
    assert_eq!(hit.sources, ["studio", "modrinth", "curseforge"]);

    let project = Project::from(&json!({
        "id": id(1),
        "kind": "resourcepack",
        "slug": "fenek-crisp-32x",
        "title": "Fenek Crisp 32x",
        "sources": [
            { "source": "studio", "url": "https://fenek.to/resourcepack/fenek-crisp-32x" },
            { "source": "modrinth", "url": "https://modrinth.com/resourcepack/fenek-crisp-32x" },
            { "source": "curseforge", "url": "https://www.curseforge.com/minecraft/texture-packs/fenek-crisp-32x" },
        ],
    }))
    .unwrap();
    assert_eq!(project.sources.len(), 3);
    assert_eq!(project.sources[0].source, "studio");
    assert_eq!(project.sources[0].url, None);
    assert_eq!(project.sources[1].source, "modrinth");
    assert_eq!(project.sources[2].source, "curseforge");
    assert!(is_source("studio"));
}

mod publishing {
    use std::io::Read as _;

    use super::*;
    use crate::download::CancelToken;
    use crate::mods::pack::ExportChoice;
    use crate::mods::publish::{
        PublishForm, Published, Target as Game, icon_name, meta, overridable, problem, refused,
        sort, waits_for_place, write,
    };

    fn put(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn sha(bytes: &[u8]) -> String {
        use sha2::Digest as _;
        hex::encode(sha2::Sha256::digest(bytes))
    }

    fn form() -> PublishForm {
        PublishForm {
            title: " My pack\n".to_owned(),
            summary: "Fast".to_owned(),
            body: "# Mine\nall\u{0} of it".to_owned(),
            version: "1.0.2".to_owned(),
            changes: String::new(),
            choice: ExportChoice::default(),
            graphics: None,
        }
    }

    #[test]
    fn the_form_and_icon_are_checked_as_the_catalog_checks_them() {
        let m = meta(&form()).unwrap();
        assert_eq!(m["title"], "My pack");
        assert_eq!(m["body"], "# Mine\nall of it");
        assert_eq!(m["version"], "1.0.2");
        for (field, value) in [
            ("title", "x"),
            ("title", "  !! "),
            ("title", &"x".repeat(81)),
            ("version", ""),
            ("version", "1 0"),
            ("version", "../1"),
            ("version", &"1".repeat(49)),
            ("summary", &"x".repeat(301)),
        ] {
            let mut f = form();
            match field {
                "title" => f.title = value.to_owned(),
                "version" => f.version = value.to_owned(),
                _ => f.summary = value.to_owned(),
            }
            assert!(meta(&f).is_err(), "{field} {value:?}");
        }
        assert_eq!(icon_name(b"\x89PNG\r\n\x1a\nrest").unwrap(), "icon.png");
        assert_eq!(icon_name(&[0xFF, 0xD8, 0xFF, 0]).unwrap(), "icon.jpg");
        assert_eq!(icon_name(b"RIFF....WEBPVP8 ").unwrap(), "icon.webp");
        assert!(icon_name(b"GIF89a").is_err());
        assert!(icon_name(b"<svg>").is_err());
        let mut big = b"\x89PNG\r\n\x1a\n".to_vec();
        big.resize(512 * 1024 + 1, 0);
        assert!(icon_name(&big).is_err());
        // A screenshot may be up to its own bound, past the icon's.
        let dir = tempfile::tempdir().unwrap();
        let shot = dir.path().join("shot.png");
        fs::write(&shot, &big).unwrap();
        assert_eq!(
            crate::mods::publish::read_picture(&shot, 2 * 1024 * 1024)
                .unwrap()
                .0,
            "icon.png"
        );
        assert!(crate::mods::publish::read_picture(&shot, 512 * 1024).is_err());
        big.resize(2 * 1024 * 1024 + 1, 0);
        fs::write(&shot, &big).unwrap();
        assert!(crate::mods::publish::read_picture(&shot, 2 * 1024 * 1024).is_err());
        for ok in ["config/a.json", "options.txt", "resourcepacks/x.zip"] {
            assert!(overridable(ok), "{ok}");
        }
        for bad in [
            "mods/a.jar",
            "mods/a.txt",
            "config/a.jar",
            "config/a.JAR.disabled",
            "config/a.class",
            "config/a.dll.txt",
            "kubejs/startup_scripts/a.js",
            "scripts/a.zs",
            "config/a.lua",
            "x/a.txt",
        ] {
            assert!(!overridable(bad), "{bad}");
        }
    }

    #[test]
    fn the_next_version_counts_on_from_the_last() {
        use crate::mods::publish::next_version;
        assert_eq!(next_version(None), "1.0.0");
        assert_eq!(next_version(Some(" ")), "1.0.0");
        assert_eq!(next_version(Some("1.0.9")), "1.0.10");
        assert_eq!(next_version(Some("2")), "3");
        assert_eq!(next_version(Some("1.0-beta")), "1.0-beta.1");
        assert_eq!(next_version(Some("1762500000")), "1762500001");
        assert!(next_version(Some(&"9".repeat(40))).len() <= 48);
        // A number `.1` does not fit after still moves on, and stays in 48.
        for last in [
            "a".repeat(48),
            "a".repeat(47),
            format!("{}{}", "a".repeat(29), "9".repeat(19)),
        ] {
            let next = next_version(Some(&last));
            assert_ne!(next, last);
            assert!(next.chars().count() <= 48, "{next}");
            assert_ne!(next_version(Some(&next)), next);
        }
    }

    #[tokio::test]
    async fn only_the_worlds_the_player_ticked_go() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("game");
        put(&game.join("mods/known.jar"), b"known");
        put(&game.join("saves/Island/level.dat"), b"nbt");
        put(&game.join("saves/Redstone/level.dat"), b"nbt");
        let catalog = Fake::default();
        let paths = |sorted: &crate::mods::publish::Sorted| sorted.check.bundled;
        let every = ExportChoice {
            worlds: true,
            ..ExportChoice::default()
        };
        let all = sort(&catalog, &game, every).await.unwrap();
        assert_eq!(paths(&all), 2);
        let one = ExportChoice {
            worlds: true,
            saves: vec!["Island".to_owned()],
            ..ExportChoice::default()
        };
        assert_eq!(paths(&sort(&catalog, &game, one).await.unwrap()), 1);
        // A name that leads elsewhere takes nothing.
        let junk = ExportChoice {
            worlds: true,
            saves: vec!["../mods".to_owned(), "a/b".to_owned(), String::new()],
            ..ExportChoice::default()
        };
        assert_eq!(paths(&sort(&catalog, &game, junk).await.unwrap()), 0);
        let none = ExportChoice {
            worlds: false,
            saves: vec!["Island".to_owned()],
            ..ExportChoice::default()
        };
        assert_eq!(paths(&sort(&catalog, &game, none).await.unwrap()), 0);
    }

    #[tokio::test]
    async fn a_world_in_a_pack_goes_without_its_players() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("game");
        for path in [
            "saves/W/region/r.0.0.mca",
            "saves/W/playerdata/0f.dat",
            "saves/W/PlayerData/1a.dat",
            "saves/W/stats/0f.json",
            "saves/W/advancements/0f.json",
            "saves/W/players/data/2b.dat",
            "saves/W/level.dat_old",
        ] {
            put(&game.join(path), b"x");
        }
        let choice = ExportChoice {
            worlds: true,
            saves: vec!["W".to_owned()],
            ..ExportChoice::default()
        };
        let sorted = sort(&Fake::default(), &game, choice.clone()).await.unwrap();
        assert_eq!(sorted.check.bundled, 1, "{:?}", sorted.check);
        // A level.dat that can't be read without its player is not sent as it is.
        put(&game.join("saves/W/level.dat"), b"not a level");
        let sorted = sort(&Fake::default(), &game, choice).await.unwrap();
        let target = Game {
            game: "1.20.1".to_owned(),
            graphics: crate::graphics::PackGraphics::default(),
            loader: None,
        };
        assert!(
            write(
                &dir.path().join("out.mrpack"),
                &sorted,
                &target,
                &meta(&form()).unwrap(),
                None,
                &CancelToken::new(),
            )
            .is_err()
        );
    }

    #[tokio::test]
    async fn an_installation_is_sorted_and_written_for_the_catalog() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("game");
        put(&game.join("mods/known.jar"), b"known");
        put(&game.join("mods/unknown.jar"), b"unknown");
        // The launcher's own skins mod: left out, never asked of the catalog.
        put(
            &game.join("mods/fenekskins-fabric-1.20.2-1.21.1-1.0.15.jar"),
            b"ours",
        );
        put(&game.join("resourcepacks/mine.zip"), b"my pack");
        put(&game.join("config/a.toml"), b"a = 1");
        put(&game.join("config/b.jar"), b"code");
        put(&game.join("options.txt"), b"fov:70");
        let mut catalog = Fake::default();
        catalog.add_project(1, "mod", "Known");
        let known = catalog.add_version(2, 1, "known.jar", json!({}));
        catalog.versions.get_mut(&known).unwrap().files[0].sha256 = Some(sha(b"known"));
        let choice = ExportChoice {
            worlds: false,
            options: true,
            ..ExportChoice::default()
        };
        let sorted = sort(&catalog, &game, choice.clone()).await.unwrap();
        let check = &sorted.check;
        assert_eq!(check.linked, 1);
        assert_eq!(check.linked_paths, ["mods/known.jar"]);
        // A jar the catalog lacks right in mods/ is the player's own: it goes along.
        assert_eq!(check.own, ["mods/unknown.jar"]);
        assert!(check.missing.is_empty(), "{check:?}");
        // The catalog looks for it meanwhile, and for nothing it has.
        assert_eq!(
            *catalog.asked.lock().unwrap(),
            [(
                hex::encode(<sha1::Sha1 as sha2::Digest>::digest(b"unknown")),
                None
            )]
        );
        // config/b.jar is not a path a pack writes at all: left out.
        assert!(check.refused.is_empty(), "{check:?}");
        assert_eq!(check.bundled, 3, "{check:?}");
        assert!(check.ready());
        // One in a subfolder can't go as the player's own: it stops the share.
        put(&game.join("mods/extra/deep.jar"), b"deep");
        let deep = sort(&catalog, &game, choice.clone()).await.unwrap();
        assert_eq!(deep.check.missing, ["mods/extra/deep.jar"]);
        assert!(!deep.check.ready());
        fs::remove_dir_all(game.join("mods/extra")).unwrap();
        // What loaders and other launchers keep in mods/ never stops a share.
        put(&game.join("mods/.index/sodium.pw.toml"), b"index");
        put(&game.join("mods/memory_repo/a/b/c-1.0.jar"), b"cache");
        put(&game.join("mods/.connector/x.json"), b"{}");
        put(&game.join("mods/somemod/data.json"), b"{}");
        let kept = sort(&catalog, &game, choice.clone()).await.unwrap();
        assert!(kept.check.ready(), "{:?}", kept.check);
        assert_eq!(kept.check.bundled, 3, "{:?}", kept.check);
        for gone in [".index", "memory_repo", ".connector", "somemod"] {
            fs::remove_dir_all(game.join("mods").join(gone)).unwrap();
        }
        // Code among the settings is only left out.
        put(&game.join("kubejs/server_scripts/main.js"), b"code");
        let script = sort(&catalog, &game, choice.clone()).await.unwrap();
        assert_eq!(script.check.refused, ["kubejs/server_scripts/main.js"]);
        assert!(script.check.ready());
        fs::remove_dir_all(game.join("kubejs")).unwrap();
        // Taken along, the own mod is named by its hash like the catalog's.
        let mut along = sort(&catalog, &game, choice.clone()).await.unwrap();
        along.take_own_along();
        assert_eq!(along.check.linked, 2);
        assert!(along.check.own.is_empty());
        assert_eq!(along.linked_entries().len(), 2);
        fs::remove_file(game.join("mods/unknown.jar")).unwrap();
        let sorted = sort(&catalog, &game, choice.clone()).await.unwrap();
        assert!(sorted.check.ready(), "{:?}", sorted.check);
        // A changed file that travels inside the pack makes a new digest: the code
        // of the old version is not given again.
        let same_target = crate::mods::publish::Target {
            game: "1.20.1".to_owned(),
            loader: None,
            graphics: crate::graphics::PackGraphics::default(),
        };
        let before = sorted.digest(&same_target);
        assert_eq!(
            sort(&catalog, &game, choice.clone())
                .await
                .unwrap()
                .digest(&same_target),
            before
        );
        put(
            &game.join("resourcepacks/mine.zip"),
            b"my pack, drawn again",
        );
        assert_ne!(
            sort(&catalog, &game, choice)
                .await
                .unwrap()
                .digest(&same_target),
            before
        );
        let to = dir.path().join("out.mrpack");
        let target = Game {
            game: "1.20.1".to_owned(),
            graphics: crate::graphics::PackGraphics {
                pc: None,
                phone: Some(crate::graphics::Backend::Opengl),
            },
            loader: Some(crate::loader::LoaderChoice {
                kind: LoaderKind::Forge,
                version: "1.20.1-47.2.0".to_owned(),
            }),
        };
        let icon = Some(("icon.png", b"\x89PNG\r\n\x1a\n".to_vec()));
        write(
            &to,
            &sorted,
            &target,
            &meta(&form()).unwrap(),
            icon,
            &CancelToken::new(),
        )
        .unwrap();
        let mut zip = zip::ZipArchive::new(fs::File::open(&to).unwrap()).unwrap();
        let mut names: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
        names.sort();
        assert_eq!(
            names,
            [
                "catalog.json",
                "icon.png",
                "modrinth.index.json",
                "overrides/config/a.toml",
                "overrides/options.txt",
                "overrides/resourcepacks/mine.zip",
            ]
        );
        let mut text = String::new();
        zip.by_name("modrinth.index.json")
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        let index: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(index["files"][0]["path"], "mods/known.jar");
        assert_eq!(index["dependencies"]["forge"], "47.2.0");
        assert_eq!(index["versionId"], "1.0.2");
        assert!(index.get("graphicsBackend").is_none());
        assert_eq!(index["graphicsBackendPhone"], "opengl");
    }

    #[test]
    fn the_catalogs_refusals_are_read_with_care() {
        let answer =
            json!({ "error": "not_in_catalog", "paths": ["mods/a.jar", 5, "mods/b\u{0}.jar"] });
        assert_eq!(
            refused(422, &answer),
            Some(Published::Refused {
                code: "not_in_catalog".to_owned(),
                paths: vec!["mods/a.jar".to_owned(), "mods/b.jar".to_owned()],
            })
        );
        assert_eq!(refused(422, &json!({ "error": "evil" })), None);
        assert_eq!(refused(400, &answer), None);
        assert!(problem(409, "version_exists").is_some());
        assert!(problem(429, "too_many_packs").is_some());
        assert!(problem(429, "too_many_files").is_some());
        assert!(problem(400, "anything").is_none());
        assert!(problem(400, "bad_upload").is_some());
        assert!(problem(429, "busy").is_some());
        let unconfirmed = problem(403, "email_not_confirmed").unwrap();
        assert_eq!(unconfirmed.code, ErrorCode::AuthForbidden);
        assert!(unconfirmed.message.contains("confirmed email"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_pack_waits_for_a_place_in_the_catalog() {
        let cancel = crate::download::CancelToken::new();
        let busy = json!({ "error": "busy" });
        // Never free: the player hears it after five minutes.
        let started = tokio::time::Instant::now();
        let mut asked = 0;
        while waits_for_place((429, &busy), asked, &cancel).await.unwrap() {
            asked += 1;
        }
        assert_eq!(started.elapsed().as_secs(), 300);

        // A place, or any other refusal, is not waited for.
        for (status, answer) in [
            (201, json!({ "upload": "x" })),
            (429, json!({ "error": "too_many_packs" })),
            (500, busy.clone()),
        ] {
            assert!(
                !waits_for_place((status, &answer), 0, &cancel)
                    .await
                    .unwrap()
            );
        }

        cancel.cancel();
        let stopped = waits_for_place((429, &busy), 0, &cancel).await.unwrap_err();
        assert_eq!(stopped.code, ErrorCode::OperationCancelled);
    }

    #[test]
    fn an_archive_is_read_in_parts_with_its_hash() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pack.mrpack");
        let bytes: Vec<u8> = (0..10_000u32).map(|n| (n % 251) as u8).collect();
        fs::write(&path, &bytes).unwrap();
        let (size, sha256) = crate::mods::publish::size_and_sha256(&path).unwrap();
        assert_eq!((size, sha256), (10_000, sha(&bytes)));
        let mut joined = Vec::new();
        for n in 0..10_000u64.div_ceil(4096) {
            joined.extend(crate::mods::publish::read_part(&path, n * 4096, 4096).unwrap());
        }
        assert_eq!(joined, bytes);
        assert!(
            crate::mods::publish::read_part(&path, 20_000, 4096)
                .unwrap()
                .is_empty()
        );
    }
}

#[cfg(unix)]
#[test]
fn an_exported_folder_that_is_a_link_is_left_out() {
    let game = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("secret.txt"), "private").unwrap();
    std::os::unix::fs::symlink(outside.path(), game.path().join("config")).unwrap();
    fs::create_dir_all(game.path().join("scripts")).unwrap();
    fs::write(game.path().join("scripts/start.zs"), "ok").unwrap();
    std::os::unix::fs::symlink(outside.path(), game.path().join("scripts/inner")).unwrap();
    let gathered = pack::gather(game.path(), pack::ExportChoice::default()).unwrap();
    let paths: Vec<&str> = gathered.iter().map(|g| g.path.as_str()).collect();
    assert_eq!(paths, ["scripts/start.zs"]);
}

/// A mod swapped for a link, a pipe or a larger file after the export walked the folder
/// is refused at once, and no byte from outside is hashed.
#[cfg(unix)]
#[test]
fn a_gathered_mod_swapped_since_is_hashed_never_through_it() {
    let game = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let host = outside.path().join("host.jar");
    fs::write(&host, "mod!").unwrap();
    fs::create_dir_all(game.path().join("mods")).unwrap();
    let jar = game.path().join("mods/a.jar");
    fs::write(&jar, "mod!").unwrap();
    let gathered = pack::gather(game.path(), pack::ExportChoice::default()).unwrap();
    let found = gathered.iter().find(|g| g.path == "mods/a.jar").unwrap();
    assert!(found.hashes.is_some() && found.hashes_now().is_ok());
    let swaps: [fn(&Path, &Path); 3] = [
        |jar, host| std::os::unix::fs::symlink(host, jar).unwrap(),
        |jar, _| {
            crate::test_script::fifo(jar);
        },
        |jar, _| fs::write(jar, "a longer mod").unwrap(),
    ];
    for swap in swaps {
        fs::remove_file(&jar).unwrap();
        swap(&jar, &host);
        let started = std::time::Instant::now();
        assert!(found.hashes_now().is_err());
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }
}

#[test]
fn an_export_leaves_a_mods_private_files_out() {
    let game = tempfile::tempdir().unwrap();
    for (path, text) in [
        ("config/examplemod/account.toml", "kept"),
        ("config/examplemod/token.json", "private"),
        ("config/examplemod/debug.log", "private"),
        ("config/examplemod/latest.log.gz", "private"),
        ("config/examplemod/run.log.1", "private"),
        ("config/examplemod/ServerPassword.txt", "private"),
        ("defaultconfigs/.env", "private"),
        ("kubejs/.git/config", "private"),
        ("scripts/start.zs", "kept"),
        ("mods/SessionLib.jar", "kept"),
    ] {
        let full = game.path().join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, text).unwrap();
    }
    let gathered = pack::gather(game.path(), pack::ExportChoice::default()).unwrap();
    let mut paths: Vec<&str> = gathered.iter().map(|g| g.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(
        paths,
        [
            "config/examplemod/account.toml",
            "mods/SessionLib.jar",
            "scripts/start.zs"
        ]
    );
}

// ----- the report of bringing in -----

mod import_reports {
    use std::collections::HashSet;
    use std::io::Write as _;

    use super::*;
    use crate::download::CancelToken;
    use crate::mods::import::{self, report};

    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (name, bytes) in entries {
            zip.start_file(*name, options).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    /// A Fabric mod's jar with its ID and name.
    fn jar(id: &str, name: &str) -> Vec<u8> {
        let meta = json!({"schemaVersion": 1, "id": id, "version": "1.0", "name": name,
                          "depends": {"minecraft": ">=1.21.1"}});
        zip_of(&[("fabric.mod.json", meta.to_string().as_bytes())])
    }

    fn sha1(bytes: &[u8]) -> String {
        use sha1::Digest as _;
        hex::encode(sha1::Sha1::digest(bytes))
    }

    fn no_events(_: content::Progress) {}

    #[tokio::test]
    async fn each_mod_the_catalog_lacks_gets_what_it_found() {
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path().join("mods");
        fs::create_dir(&mods).unwrap();
        let files = [
            ("known.jar", jar("known", "Known Mod")),
            ("zoomify-old.jar", jar("zoomify", "Zoomify")),
            ("bad.jar", jar("bad", "Free FPS")),
            ("cheat.jar", jar("wurst", "Wurst")),
            ("clouds.jar", jar("clouds", "Better Clouds")),
            ("mine.jar", jar("mine", "\u{202e}My \u{7}tweaks\n")),
            ("broken.jar", b"not a zip".to_vec()),
        ];
        for (name, bytes) in &files {
            fs::write(mods.join(name), bytes).unwrap();
        }
        let picked = import::read(&mods).unwrap();
        let scanned = report::scan_source(&picked);
        assert_eq!(scanned.len(), 7);
        let mine = scanned.iter().find(|s| s.path == "mods/mine.jar").unwrap();
        assert_eq!(mine.title, "My tweaks");
        assert_eq!(mine.ids, ["mine"]);
        let broken = scanned
            .iter()
            .find(|s| s.path == "mods/broken.jar")
            .unwrap();
        assert_eq!(broken.title, "broken");
        assert!(broken.ids.is_empty());

        let mut fake = Fake::default();
        fake.add_project(1, "mod", "Known Mod");
        let known = fake.add_version(10, 1, "known.jar", json!({}));
        fake.sha1s.insert(sha1(&files[0].1), known);
        // Zoomify is in the catalog in another file.
        fake.add_project(2, "mod", "Zoomify");
        fake.add_version(20, 2, "zoomify-2.jar", json!({}));
        fake.says(20, fabric_jar("zoomify", "2.0", &[]));
        fake.finds.insert(sha1(&files[4].1), FindState::Found);
        let harmful: HashSet<String> = [sha1(&files[2].1)].into();

        let found = report::build(&fake, 7, &scanned, &harmful, Some(&fabric()), true)
            .await
            .unwrap();
        assert_eq!((found.known, found.total), (1, 7));
        let states: Vec<(&str, &str)> = found
            .missing
            .iter()
            .map(|m| (m.path.as_str(), m.state))
            .collect();
        assert_eq!(
            states,
            [
                ("mods/bad.jar", "harmful"),
                ("mods/zoomify-old.jar", "other"),
                ("mods/clouds.jar", "found"),
                ("mods/cheat.jar", "not_catalog"),
                ("mods/broken.jar", "own"),
                ("mods/mine.jar", "own"),
            ]
        );
        let offer = found.missing[1].offer.as_ref().unwrap();
        assert_eq!(
            (offer.project_id.as_str(), offer.title.as_str()),
            (id(2).as_str(), "Zoomify")
        );
        assert_eq!(offer.version_id, id(20));
        // Only hashes go to the catalog, and not of harmful files or cheats.
        let asked = fake.asked.lock().unwrap().clone();
        assert_eq!(asked.len(), 4, "{asked:?}");
        assert!(asked.iter().all(|(h, n)| h.len() == 40 && n.is_none()));
        assert!(
            !asked
                .iter()
                .any(|(h, _)| *h == sha1(&files[2].1) || *h == sha1(&files[3].1))
        );

        // Without `deep`, only counted: nothing is looked for.
        let quick = Fake::default();
        let counted = report::build(&quick, 7, &scanned, &harmful, None, false)
            .await
            .unwrap();
        assert_eq!((counted.known, counted.looked), (0, false));
        assert!(quick.asked.lock().unwrap().is_empty());
        assert!(counted.missing.iter().all(|m| m.offer.is_none()));

        // The harmful one goes in turned off.
        let mut picked = picked;
        picked.off = report::harmful_paths(&scanned, &harmful);
        assert_eq!(picked.off, ["mods/bad.jar"]);
        let game = dir.path().join("game");
        let copied = import::copy(
            &picked,
            &game,
            InstanceId::generate(),
            &CancelToken::new(),
            &no_events,
        )
        .unwrap();
        assert_eq!(copied.turned_off, 1);
        assert!(game.join("mods/bad.jar.disabled").is_file());
        assert!(!game.join("mods/bad.jar").exists());
    }

    #[test]
    fn what_stays_behind_is_told_by_kind() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("TLauncher game");
        for (path, bytes) in [
            ("mods/a.jar", &b"A"[..]),
            ("mods/tl_skin_cape_forge_1.12.2-1.4.jar", b"T"),
            ("mods/run.exe", b"MZ"),
            ("logs/latest.log", b"log"),
            ("crash-reports/crash.txt", b"c"),
            ("launcher_accounts.json", b"{}"),
            ("versions/1.12.2/1.12.2.jar", b"J"),
            ("whatever.bin", b"?"),
        ] {
            let p = game.join(path);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, bytes).unwrap();
        }
        let found = import::read(&game).unwrap().found;
        assert_eq!(
            (
                found.left.skins,
                found.left.programs,
                found.left.logs,
                found.left.launcher,
                found.left.other
            ),
            (1, 2, 2, 1, 1),
            "{:?}",
            found.left
        );
        assert_eq!(found.left_out, 7);
    }

    #[test]
    fn the_curseforge_app_names_each_mods_project() {
        let dir = tempfile::tempdir().unwrap();
        let cf = dir.path().join("Instances/Better MC");
        fs::create_dir_all(cf.join("mods")).unwrap();
        fs::write(cf.join("mods/jei.jar"), jar("jei", "JEI")).unwrap();
        fs::write(cf.join("mods/other.jar"), jar("other", "Other")).unwrap();
        let addons = json!({
            "name": "Better MC", "gameVersion": "1.21.1",
            "baseModLoader": {"name": "fabric-0.16.9-1.21.1", "type": 4},
            "installedAddons": [
                {"addonID": 238_222, "installedFile": {"fileName": "jei.jar"}},
                {"addonID": 0, "installedFile": {"fileName": "other.jar"}},
                {"addonID": 5, "installedFile": {"fileName": "../../other.jar"}},
                {"addonID": 6, "installedFile": {"fileName": "C:\\x\\other.jar"}},
                {"addonID": 7, "installedFile": {"fileName": "other\u{0}.jar"}},
                {"addonID": "8", "installedFile": {"fileName": "other.jar"}},
                {"addonID": 9_000_000_000_u64, "installedFile": {"fileName": "other.jar"}},
                {"installedFile": 3},
                "junk"
            ],
        });
        fs::write(cf.join("minecraftinstance.json"), addons.to_string()).unwrap();
        let batch = import::read_all(&cf).unwrap();
        let picked = batch.picked[0].clone();
        assert_eq!(picked.found.format, "curseforge");
        let scanned = report::scan_source(&picked);
        let number = |path: &str| scanned.iter().find(|s| s.path == path).unwrap().curseforge;
        assert_eq!(number("mods/jei.jar"), Some(238_222));
        assert_eq!(number("mods/other.jar"), None);
    }

    #[test]
    fn titles_from_jars_are_plain_text() {
        assert_eq!(report::title_for_test("  Sodium\t Extra  "), "Sodium Extra");
        assert_eq!(
            report::title_for_test("\u{202e}evil\u{2066}\u{200f}"),
            "evil"
        );
        assert_eq!(report::title_for_test(&"x".repeat(500)).chars().count(), 64);
        assert_eq!(report::title_for_test("<script>"), "<script>");
        for (path, counted) in [
            ("mods/a.jar", true),
            ("mods/a.jar.disabled", true),
            ("resourcepacks/Faithful.zip", true),
            ("shaderpacks/BSL.zip", true),
            ("mods/sub/a.jar", false),
            ("mods/.a.jar", false),
            ("mods/a.txt", false),
            ("config/a.jar", false),
            ("a.jar", false),
        ] {
            assert_eq!(report::path_counted(path), counted, "{path}");
        }
    }

    #[test]
    fn the_record_of_bringing_in_is_bounded_and_closes() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().join("data")).unwrap();
        let id = InstanceId::generate();
        fs::create_dir_all(root.instance_dir(id)).unwrap();
        assert!(report::load_record(&root, id).is_none());

        let mods = dir.path().join("mods");
        fs::create_dir(&mods).unwrap();
        fs::write(mods.join("a.jar"), jar("a", "A")).unwrap();
        let picked = import::read(&mods).unwrap();
        report::save_record(&root, id, &picked).unwrap();
        let record = report::load_record(&root, id).unwrap();
        assert_eq!((record.from.as_str(), record.closed), ("folder", false));
        report::close_record(&root, id).unwrap();
        assert!(report::load_record(&root, id).unwrap().closed);

        // Junk and a launcher it does not know are no record.
        let file = root.instance_dir(id).join("bring-in.json");
        for junk in [
            b"not json".to_vec(),
            br#"{"schemaVersion":1,"from":"evil","at":0}"#.to_vec(),
            br#"{"schemaVersion":99,"from":"prism","at":0}"#.to_vec(),
        ] {
            fs::write(&file, &junk).unwrap();
            assert!(report::load_record(&root, id).is_none());
        }
        // Numbers out of bounds are dropped.
        fs::write(
            &file,
            br#"{"schemaVersion":1,"from":"curseforge","at":0,"curseforge":[["a.jar",5],["b.jar",0],["c.jar",999999999999]]}"#,
        )
        .unwrap();
        assert_eq!(
            report::load_record(&root, id).unwrap().curseforge,
            [("a.jar".to_owned(), 5)]
        );
    }
}

// ----- updates of a pack that came by a code -----

mod shared_packs {
    use super::*;
    use crate::mods::feed_updates;
    use crate::mods::pack::{Newest, PackLock, keep_code, newest};

    const CODE: &str = "K7QM3XRP";

    /// A room pack 10 with versions 11 and 12, as a code leads to them.
    fn catalog(at: u8) -> Fake {
        let mut fake = Fake::default();
        fake.add_version(11, 10, "room.mrpack", json!({}));
        fake.add_version(12, 10, "room.mrpack", json!({}));
        fake.hidden.push(id(10));
        fake.shares.insert(
            CODE.to_owned(),
            share::Share {
                code: share::shown(CODE),
                version: id(at),
                project: id(10),
                title: "Room".to_owned(),
                created: 1,
                updated: 1,
                game: None,
                loader: None,
                mods: None,
                file: None,
            },
        );
        fake
    }

    fn installed(share: Option<&str>) -> PackLock {
        PackLock {
            project_id: id(10),
            version_id: id(11),
            title: "Room".to_owned(),
            version_number: "1762500000".to_owned(),
            icon: None,
            files: Vec::new(),
            overrides: Vec::new(),
            installed_at: 0,
            share: share.map(str::to_owned),
            auto_update: false,
            declined: None,
            unfollowed: false,
            listed: None,
        }
    }

    /// Only a pack of the catalog's own is counted, never one by a share code or
    /// from a file.
    #[test]
    fn a_shared_pack_is_no_catalog_pack() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let of = |pack: Option<PackLock>| {
            let instance: InstanceId = serde_json::from_value(json!(id(12))).unwrap();
            fs::create_dir_all(root.instance_dir(instance)).unwrap();
            let lock = ContentLock {
                schema_version: crate::storage::document::SCHEMA_VERSION,
                pack,
                ..Default::default()
            };
            content::save_lock(&root, instance, &lock).unwrap();
            content::catalog_pack(&root, instance).map(|pack| pack.version_id)
        };
        assert_eq!(of(None), None);
        assert_eq!(of(Some(installed(None))), Some(id(11)));
        assert_eq!(of(Some(installed(Some("K7Q2M9XA")))), None);
        let from_file = PackLock {
            version_id: "My pack 1.0".to_owned(),
            ..installed(None)
        };
        assert_eq!(of(Some(from_file)), None);
    }

    fn file(id: InstanceId) -> crate::storage::models::InstanceFile {
        use crate::storage::models::*;
        InstanceFile {
            schema_version: crate::storage::document::SCHEMA_VERSION,
            id,
            display_name: "Room".into(),
            version_id: "1.21.1".into(),
            manifest_sha1: None,
            created_at: chrono::Utc::now(),
            last_played_at: None,
            played_seconds: 0,
            max_heap_mib: 4096,
            memory_auto: false,
            resolution: Resolution::default(),
            health: InstallationHealth::Ready,
            last_result: None,
            java: None,
            loader: None,
            jar_mods: Vec::new(),
            liteloader: None,
            notes: String::new(),
            java_provider: None,
            custom_java: None,
            java_major: None,
            smooth: None,
            smooth_declined: false,
            gamepad: None,
            rtx: None,
            frames: None,
            guard: false,
            guarded: None,
            skins_eased: None,
            graphics: Default::default(),
            compat: Default::default(),
            sandbox: Default::default(),
            jvm_arguments: String::new(),
            profile: None,
            game_arguments: String::new(),
            fullscreen: false,
            launcher_skins: true,
            own_game_settings: false,
            world_room: None,
            server_build: None,
            icon: None,
            group: String::new(),
            labels: Vec::new(),
            shared: None,
            open_console: false,
            phone_resolution: Default::default(),
            frames_resolution: None,
            zink: false,
            phone_renderer: Default::default(),
            retina_off: false,
        }
    }

    #[tokio::test]
    async fn a_code_says_where_its_pack_is_now() {
        let pack = installed(Some(CODE));
        match newest(&catalog(12), &pack, "1.21.1").await.unwrap() {
            Newest::Newer { version } => assert_eq!(version.id, id(12)),
            other => panic!("{other:?}"),
        }
        assert_eq!(
            newest(&catalog(11), &pack, "1.21.1").await.unwrap(),
            Newest::Latest
        );
        // Taken back, or leading to another pack now.
        let mut gone = catalog(12);
        gone.shares.clear();
        assert_eq!(
            newest(&gone, &pack, "1.21.1").await.unwrap(),
            Newest::Revoked
        );
        let mut other = catalog(12);
        other.shares.get_mut(CODE).unwrap().project = id(20);
        assert_eq!(
            newest(&other, &pack, "1.21.1").await.unwrap(),
            Newest::Revoked
        );
        // A code the installation keeps in a form no code has is not sent.
        let junk = installed(Some("../../x"));
        assert_eq!(
            newest(&catalog(12), &junk, "1.21.1").await.unwrap(),
            Newest::NeedsCode
        );
    }

    #[tokio::test]
    async fn without_a_code_a_room_pack_asks_for_one() {
        let pack = installed(None);
        assert_eq!(
            newest(&catalog(12), &pack, "1.21.1").await.unwrap(),
            Newest::NeedsCode
        );
        // A pack on the catalog's pages is found among its versions.
        let mut shown = catalog(12);
        shown.hidden.clear();
        match newest(&shown, &pack, "1.21.1").await.unwrap() {
            Newest::Newer { version } => assert_eq!(version.id, id(12)),
            other => panic!("{other:?}"),
        }
        assert_eq!(
            newest(&shown, &pack, "1.20.1").await.unwrap(),
            Newest::Latest
        );
    }

    /// Who has a pack's release is offered the next release, not a beta; who has a beta
    /// is offered whatever is newer.
    #[tokio::test]
    async fn a_packs_release_is_not_updated_to_a_beta() {
        let pack = installed(None);
        let mut shown = catalog(12);
        shown.hidden.clear();
        let channel = |shown: &mut Fake, version: u8, channel: &str| {
            shown.versions.get_mut(&id(version)).unwrap().channel = channel.to_owned();
        };
        channel(&mut shown, 12, "beta");
        assert_eq!(
            newest(&shown, &pack, "1.21.1").await.unwrap(),
            Newest::Latest
        );
        channel(&mut shown, 11, "alpha");
        assert!(matches!(
            newest(&shown, &pack, "1.21.1").await.unwrap(),
            Newest::Newer { .. }
        ));
        // The player's version is gone from the catalog: a release first, a beta only of a
        // pack that has no release.
        let mut gone = installed(None);
        gone.version_id = id(99);
        for (left, offered) in [("release", 11), ("alpha", 12)] {
            channel(&mut shown, 11, left);
            match newest(&shown, &gone, "1.21.1").await.unwrap() {
                Newest::Newer { version } => assert_eq!(version.id, id(offered)),
                other => panic!("{other:?}"),
            }
        }
    }

    #[tokio::test]
    async fn a_room_pack_keeps_its_installation_in_the_feed() {
        let (_dir, root, id_) = instance();
        let mut lock = ContentLock {
            schema_version: 1,
            items: Vec::new(),
            pack: Some(installed(None)),
            published: None,
            published_print: None,
            pinned: Vec::new(),
            walled: None,
            walled_for: Vec::new(),
        };
        content::save_lock(&root, id_, &lock).unwrap();
        let instance = file(id_);
        // No code: the pack takes no card, and the check still answers.
        let (_, pack) =
            feed_updates::check(&catalog(12), &root, &instance, &[], &Default::default())
                .await
                .unwrap();
        assert_eq!(pack, None);
        // With its code the newer version is offered.
        lock.pack = Some(installed(Some(CODE)));
        content::save_lock(&root, id_, &lock).unwrap();
        let (_, pack) =
            feed_updates::check(&catalog(12), &root, &instance, &[], &Default::default())
                .await
                .unwrap();
        let pack = pack.unwrap();
        assert_eq!(pack.to_version_id, id(12));
        assert_eq!(pack.code.as_deref(), Some("K7QM-3XRP"));
        // Its versions are numbered by when they were shared: none shown.
        assert_eq!(pack.to_number, "");
        // Codes asked together answer for the pack: nothing is asked again.
        let mut asked = catalog(11);
        asked.shares.clear();
        let leads: feed_updates::Leads = [(CODE.to_owned(), catalog(12).shares.remove(CODE))]
            .into_iter()
            .collect();
        let (_, pack) = feed_updates::check(&asked, &root, &instance, &[], &leads)
            .await
            .unwrap();
        assert_eq!(pack.map(|p| p.to_version_id), Some(id(12)));
        // A code that leads nowhere now offers nothing.
        let gone: feed_updates::Leads = [(CODE.to_owned(), None)].into_iter().collect();
        let (_, pack) = feed_updates::check(&catalog(12), &root, &instance, &[], &gone)
            .await
            .unwrap();
        assert_eq!(pack, None);
        // "Do not get updates": nothing is offered by the code either.
        let mut unfollowed = installed(Some(CODE));
        unfollowed.unfollowed = true;
        lock.pack = Some(unfollowed);
        content::save_lock(&root, id_, &lock).unwrap();
        let (_, pack) =
            feed_updates::check(&catalog(12), &root, &instance, &[], &Default::default())
                .await
                .unwrap();
        assert_eq!(pack, None);
    }

    #[test]
    fn a_code_is_kept_only_for_its_own_pack() {
        let (_dir, root, id_) = instance();
        let lock = ContentLock {
            schema_version: 1,
            items: Vec::new(),
            pack: Some(installed(None)),
            published: None,
            published_print: None,
            pinned: Vec::new(),
            walled: None,
            walled_for: Vec::new(),
        };
        content::save_lock(&root, id_, &lock).unwrap();
        assert!(keep_code(&root, id_, &id(20), CODE).is_err());
        assert!(keep_code(&root, id_, &id(10), "' OR 1=1 --").is_err());
        assert_eq!(content::load_lock(&root, id_).pack.unwrap().share, None);
        let summary = keep_code(&root, id_, &id(10), "k7qm-3xrp").unwrap();
        assert_eq!(summary.share.as_deref(), Some("K7QM-3XRP"));
        assert_eq!(
            content::load_lock(&root, id_)
                .pack
                .unwrap()
                .share
                .as_deref(),
            Some(CODE)
        );
        // An old record without a code still reads.
        let old = serde_json::to_value(installed(None)).unwrap();
        assert!(old.get("share").is_none());
        let read: PackLock = serde_json::from_value(old).unwrap();
        assert_eq!(read.share, None);
    }

    #[tokio::test]
    async fn a_new_version_by_its_code_is_asked_about_once() {
        use crate::mods::pack::due;
        let pack = installed(Some(CODE));
        let found = due(&catalog(12), &pack, "1.21.1").await.unwrap().unwrap();
        assert_eq!(found.version.id, id(12));
        assert_eq!(found.code, "K7QM-3XRP");
        assert!(!found.auto);
        // Nothing new, or a pack that came another way: nothing to ask.
        assert_eq!(due(&catalog(11), &pack, "1.21.1").await.unwrap(), None);
        assert_eq!(
            due(&catalog(12), &installed(None), "1.21.1").await.unwrap(),
            None
        );
        // Played without: not asked again, unless it goes in without asking.
        let mut declined = installed(Some(CODE));
        declined.declined = Some(id(12));
        assert_eq!(due(&catalog(12), &declined, "1.21.1").await.unwrap(), None);
        declined.auto_update = true;
        assert!(
            due(&catalog(12), &declined, "1.21.1")
                .await
                .unwrap()
                .unwrap()
                .auto
        );
        // A version after the declined one is asked about.
        let mut later = catalog(12);
        later.add_version(13, 10, "room.mrpack", json!({}));
        later.shares.get_mut(CODE).unwrap().version = id(13);
        declined.auto_update = false;
        assert!(due(&later, &declined, "1.21.1").await.unwrap().is_some());
    }

    #[test]
    fn the_answer_at_play_is_kept_for_a_pack_by_its_code() {
        use crate::mods::pack::answer;
        let (_dir, root, id_) = instance();
        let mut lock = ContentLock {
            schema_version: 1,
            items: Vec::new(),
            pack: Some(installed(Some(CODE))),
            published: None,
            published_print: None,
            pinned: Vec::new(),
            walled: None,
            walled_for: Vec::new(),
        };
        content::save_lock(&root, id_, &lock).unwrap();
        let summary = answer(&root, id_, Some(&id(12)), true, None).unwrap();
        assert!(summary.auto_update);
        let kept = content::load_lock(&root, id_).pack.unwrap();
        assert_eq!(kept.declined, Some(id(12)));
        assert!(kept.auto_update);
        // Turned off again, the declined version stays declined.
        answer(&root, id_, None, false, None).unwrap();
        let kept = content::load_lock(&root, id_).pack.unwrap();
        assert_eq!(kept.declined, Some(id(12)));
        assert!(!kept.auto_update);
        // "Do not get updates": nothing more is due, and the catalog is
        // told again once followed again.
        let mut told = content::load_lock(&root, id_);
        told.pack.as_mut().unwrap().listed = Some(1_762_500_000);
        content::save_lock(&root, id_, &told).unwrap();
        let summary = answer(&root, id_, None, false, Some(true)).unwrap();
        assert!(summary.unfollowed);
        let kept = content::load_lock(&root, id_).pack.unwrap();
        assert!(kept.unfollowed && kept.listed.is_none());
        // A version after the declined one.
        let mut later = catalog(12);
        later.add_version(13, 10, "room.mrpack", json!({}));
        let newer = crate::mods::pack::Newest::Newer {
            version: Box::new(later.versions[&id(13)].clone()),
        };
        assert!(crate::mods::pack::due_of(&kept, newer.clone()).is_none());
        answer(&root, id_, None, false, Some(false)).unwrap();
        let kept = content::load_lock(&root, id_).pack.unwrap();
        assert!(!kept.unfollowed);
        assert!(crate::mods::pack::due_of(&kept, newer).is_some());
        // Junk is not written.
        for junk in ["../../x", "", "12", &"a".repeat(4096)] {
            assert!(
                answer(&root, id_, Some(junk), false, None).is_err(),
                "{junk}"
            );
        }
        // A pack that came another way has no updates by a code to answer.
        lock.pack = Some(installed(None));
        content::save_lock(&root, id_, &lock).unwrap();
        assert!(answer(&root, id_, None, true, None).is_err());
        // An old record reads with updates asked about.
        let old = serde_json::to_value(installed(Some(CODE))).unwrap();
        assert!(old.get("autoUpdate").is_none() && old.get("declined").is_none());
        assert!(old.get("unfollowed").is_none() && old.get("listed").is_none());
    }

    #[tokio::test]
    async fn changes_name_what_a_version_adds_updates_and_removes() {
        use crate::mods::changes::between;
        use crate::mods::pack::PackEntry;
        let mut fake = Fake::default();
        fake.add_project(1, "mod", "Sodium");
        fake.add_project(2, "mod", "Lithium");
        fake.add_project(3, "mod", "Iris");
        fake.add_version(21, 1, "sodium.jar", json!({}));
        fake.add_version(22, 1, "sodium.jar", json!({}));
        fake.add_version(23, 2, "lithium.jar", json!({}));
        fake.add_version(24, 3, "iris.jar", json!({}));
        let entry = |path: &str, sha: String| PackEntry {
            path: path.to_owned(),
            sha256: sha,
        };
        let before = vec![
            entry("mods/sodium.jar", hash(21)),
            entry("mods/lithium.jar", hash(23)),
            entry("mods/own.jar", hash(90)),
            entry("mods/junk.jar", "../../x".to_owned()),
        ];
        let after = vec![
            entry("mods/sodium-new.jar", hash(22).to_ascii_uppercase()),
            entry("mods/iris.jar", hash(24)),
            entry("mods/own.jar", hash(90)),
            entry("mods/junk.jar", "../../x".to_owned()),
            entry("mods/<b>new.jar", hash(91)),
        ];
        let changes = between(
            &fake,
            &before,
            &after,
            (Some("1.21.1"), Some("1.21.4")),
            (Some("Fabric 0.16.9".into()), Some("Fabric 0.16.9".into())),
        )
        .await
        .unwrap();
        let titles = |list: &[crate::mods::changes::Change]| -> Vec<String> {
            list.iter().map(|c| c.title.clone()).collect()
        };
        assert_eq!(titles(&changes.added), ["<b>new.jar", "Iris"]);
        // Added ones carry their files for the update window's ticks.
        assert_eq!(changes.added[1].paths, ["mods/iris.jar"]);
        assert!(changes.updated[0].paths.is_empty());
        assert_eq!(titles(&changes.updated), ["Sodium"]);
        assert_eq!(changes.updated[0].from.as_deref(), Some("21.0"));
        assert_eq!(changes.updated[0].to.as_deref(), Some("22.0"));
        assert_eq!(titles(&changes.removed), ["Lithium"]);
        assert_eq!(
            (
                changes.added_count,
                changes.updated_count,
                changes.removed_count
            ),
            (2, 1, 1)
        );
        let game = changes.game.as_ref().unwrap();
        assert_eq!((game.from.as_str(), game.to.as_str()), ("1.21.1", "1.21.4"));
        assert_eq!(changes.loader, None);
        assert!(!changes.none());
        // The same files: nothing changes.
        let same = between(&fake, &before, &before, (None, None), (None, None))
            .await
            .unwrap();
        assert!(same.none());
    }

    #[tokio::test]
    async fn own_mods_are_named_with_what_a_packs_update_does_to_them() {
        use crate::mods::changes::{Yours, yours};
        use crate::mods::pack::PackEntry;
        let mut fake = Fake::default();
        fake.add_project(1, "mod", "Sodium");
        fake.add_project(2, "mod", "JourneyMap");
        fake.add_project(3, "mod", "Sword");
        fake.add_version(21, 1, "sodium.jar", json!({}));
        fake.add_version(22, 1, "sodium.jar", json!({"games": ["1.21.4"]}));
        fake.add_version(31, 2, "jm.jar", json!({}));
        fake.add_version(32, 2, "jm.jar", json!({"games": ["1.21.4"]}));
        fake.add_version(41, 3, "sword.jar", json!({}));
        let entry = |path: &str, sha: String| PackEntry {
            path: path.to_owned(),
            sha256: sha,
        };
        let own = vec![
            entry("mods/sodium-mine.jar", hash(21)),
            entry("mods/jm.jar", hash(31)),
            entry("mods/sword.jar", hash(41)),
            entry("mods/mine.jar", hash(95)),
        ];
        let after = vec![entry("mods/sodium.jar", hash(22))];
        let lock = ContentLock::default();
        let target = Target {
            game: "1.21.4".into(),
            loader: Some(LoaderKind::Fabric),
            loader_version: Some("0.16.9".into()),
        };
        let found = yours(&fake, &own, &after, &lock, Some(&target))
            .await
            .unwrap();
        let by = |title: &str| -> &Yours { found.iter().find(|y| y.title == title).unwrap() };
        // The pack brings Sodium now: two copies would stop the game.
        assert_eq!(
            (by("Sodium").note, by("Sodium").pick),
            (Some("in_pack"), "remove")
        );
        // JourneyMap has a version for the new Minecraft: it goes in.
        let map = by("JourneyMap");
        assert_eq!((map.note, map.pick), (Some("newer"), "keep"));
        assert_eq!(map.to.as_deref(), Some(id(32).as_str()));
        assert_eq!(map.to_number.as_deref(), Some("32.0"));
        // None for the sword: it is turned off.
        assert_eq!(
            (by("Sword").note, by("Sword").pick),
            (Some("no_version"), "off")
        );
        // A jar the catalog does not know keeps its file's name and stays.
        assert_eq!((by("mine.jar").note, by("mine.jar").pick), (None, "keep"));
        // The same Minecraft: only the copy is a problem.
        let same = yours(&fake, &own, &after, &lock, None).await.unwrap();
        assert_eq!(
            same.iter().filter(|y| y.note.is_some()).count(),
            1,
            "{same:?}"
        );
        assert!(
            yours(&fake, &[], &after, &lock, None)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn own_mods_are_the_turned_on_jars_no_pack_brought() {
        use crate::mods::changes::own_jars;
        use crate::mods::pack::PackEntry;
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path().join("mods");
        fs::create_dir_all(mods.join("folder.jar")).unwrap();
        for name in [
            "mine.jar",
            "off.jar.disabled",
            "from-pack.jar",
            "new.jar",
            "notes.txt",
        ] {
            fs::write(mods.join(name), name).unwrap();
        }
        let after = vec![PackEntry {
            path: "mods/new.jar".into(),
            sha256: hash(1),
        }];
        let mut pack = installed(None);
        pack.files = vec![PackEntry {
            path: "mods/from-pack.jar".into(),
            sha256: hash(2),
        }];
        let own = own_jars(dir.path(), Some(&pack), &after);
        assert_eq!(
            own.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(),
            ["mods/mine.jar"]
        );
        assert_eq!(own[0].sha256.len(), 64);
        assert!(own_jars(&dir.path().join("none"), None, &[]).is_empty());
    }

    #[test]
    fn own_mod_picks_take_only_jars_of_the_mods_folder() {
        use crate::mods::changes::{YoursPick, check_picks};
        let pick = |path: &str, word: &str, to: Option<String>| YoursPick {
            path: path.into(),
            pick: word.into(),
            to,
        };
        assert!(
            check_picks(&[
                pick("mods/a.jar", "keep", Some(id(3))),
                pick("mods/b.jar", "off", None),
                pick("mods/c.JAR", "remove", None),
            ])
            .is_ok()
        );
        for bad in [
            pick("mods/../options.txt", "remove", None),
            pick("../mods/a.jar", "remove", None),
            pick("mods/sub/a.jar", "remove", None),
            pick("mods/a.jar.disabled", "off", None),
            pick("mods/a\\b.jar", "remove", None),
            pick("saves/w/level.dat", "remove", None),
            pick("mods/a.jar", "delete", None),
            pick("mods/a.jar", "off", Some(id(3))),
            pick("mods/a.jar", "keep", Some("../x".into())),
        ] {
            assert!(check_picks(std::slice::from_ref(&bad)).is_err(), "{bad:?}");
        }
        let many: Vec<YoursPick> = (0..=crate::mods::changes::MAX_YOURS)
            .map(|n| pick(&format!("mods/{n}.jar"), "keep", None))
            .collect();
        assert!(check_picks(&many).is_err());
    }
}

// ----- installations by mood -----

/// The catalog's answer of `GET /v1/moods`, as the server writes it.
fn moods_answer() -> Value {
    json!({
        "games": [
            {"game": "1.21.1", "loader": "neoforge"},
            {"game": "1.20.1", "loader": "forge"}
        ],
        "game": "1.21.1",
        "loader": "neoforge",
        "base": {"mods": 11, "size": 27_682_406, "projects": ["JEI", "Jade"]},
        "moods": [{
            "key": "comfy",
            "titles": {"ru": "Уют", "en": "Cosy", "ar": "دفء"},
            "notes": {"en": "Farms and food"},
            "icon": "armchair",
            "blocks": ["farm", "food"],
            "preset": ["farm"]
        }],
        "blocks": [
            {"key": "farm", "titles": {"en": "Farm"}, "notes": {}, "picture": PICTURE,
             "world": false, "mods": 3, "size": 1000, "checked": 1_790_000_000,
             "projects": ["Farmer's Delight"]},
            {"key": "food", "titles": {"en": "Food"}, "notes": {}, "picture": null,
             "world": true, "mods": 2, "size": 500, "checked": 1_790_000_000,
             "projects": []}
        ],
        "apart": [["farm", "food"]]
    })
}

#[test]
fn moods_from_the_catalog_are_read() {
    let moods = mood::Moods::from(&moods_answer()).unwrap();
    assert_eq!(moods.game, "1.21.1");
    assert_eq!(moods.loader, LoaderKind::NeoForge);
    assert_eq!(moods.games.len(), 2);
    assert_eq!(moods.games[1].loader, LoaderKind::Forge);
    assert_eq!(moods.base.mods, 11);
    assert_eq!(moods.base.projects, ["JEI", "Jade"]);
    assert_eq!(moods.moods[0].titles["ar"], "دفء");
    assert_eq!(moods.moods[0].icon, "armchair");
    assert_eq!(moods.moods[0].preset, ["farm"]);
    assert_eq!(moods.blocks[0].picture.as_deref(), Some(PICTURE));
    assert!(moods.blocks[1].world);
    assert_eq!(moods.apart, [["farm".to_owned(), "food".to_owned()]]);
    // As the interface reads it.
    let shown = serde_json::to_value(&moods).unwrap();
    assert_eq!(shown["blocks"][0]["checked"], 1_790_000_000);
    assert_eq!(shown["moods"][0]["blocks"], json!(["farm", "food"]));
    // The base's titles are optional.
    let mut answer = moods_answer();
    answer["base"].as_object_mut().unwrap().remove("projects");
    assert!(mood::Moods::from(&answer).unwrap().base.projects.is_empty());
}

#[test]
fn moods_from_junk_are_refused_or_cleaned() {
    for junk in [
        Value::Null,
        json!("moods"),
        json!({"games": "1.21.1"}),
        json!({"games": [], "game": null, "moods": [], "blocks": [], "apart": []}),
    ] {
        assert_eq!(mood::Moods::from(&junk), None, "{junk}");
    }
    let refused = |change: &dyn Fn(&mut Value)| {
        let mut answer = moods_answer();
        change(&mut answer);
        mood::Moods::from(&answer)
    };
    // A game version or loader that is not one, or not in the list.
    assert!(refused(&|a| a["game"] = json!("../../etc")).is_none());
    assert!(refused(&|a| a["game"] = json!("1.21.1/../x")).is_none());
    assert!(refused(&|a| a["game"] = json!("1.19.2")).is_none());
    assert!(refused(&|a| a["loader"] = json!("optifine")).is_none());
    assert!(refused(&|a| a["loader"] = json!("fabric")).is_none());
    // A base without numbers, or past its bounds.
    assert!(refused(&|a| a["base"] = Value::Null).is_none());
    assert!(refused(&|a| a["base"]["mods"] = json!(-1)).is_none());
    assert!(refused(&|a| a["base"]["size"] = json!(u64::MAX)).is_none());

    let mut answer = moods_answer();
    let blocks = answer["blocks"].as_array_mut().unwrap();
    // A picture from elsewhere is not shown; a block whose key is not one,
    // or that is there twice, or with too many mods, is left out.
    blocks[0]["picture"] = json!("https://evil.example/i/a.png");
    blocks[1]["titles"] = json!({"en": "x".repeat(500), "xx": "Essen", "ru": "\u{202e}ok\u{7}"});
    blocks.push(json!({"key": "../x", "mods": 1, "size": 1}));
    blocks.push(json!({"key": "Farm", "mods": 1, "size": 1}));
    blocks.push(json!({"key": "farm", "mods": 1, "size": 1}));
    blocks.push(json!({"key": "big", "mods": 5000, "size": 1}));
    blocks.push(json!({"key": "farm<script>", "mods": 1, "size": 1}));
    answer["moods"].as_array_mut().unwrap().extend([
        // Blocks that are not there, and a preset that is not its own.
        json!({"key": "harder", "titles": {}, "notes": {}, "icon": "<img>",
               "blocks": ["farm", "ghost", "farm", "Food;rm"], "preset": ["food", "ghost"]}),
        json!({"key": "empty", "blocks": ["ghost"], "preset": []}),
        json!({"key": "comfy", "blocks": ["farm"], "preset": []}),
        json!({"key": "a b", "blocks": ["farm"], "preset": []}),
    ]);
    answer["apart"] = json!([
        ["farm", "ghost"],
        ["farm", "farm"],
        ["farm"],
        "x",
        ["food", "farm"]
    ]);
    let moods = mood::Moods::from(&answer).unwrap();
    assert_eq!(moods.blocks[0].picture, None);
    let food = &moods.blocks[1];
    assert_eq!(food.titles["en"].chars().count(), 64);
    assert!(!food.titles.contains_key("xx"));
    assert!(food.titles["ru"].chars().all(|c| c != '\u{7}'));
    let keys: Vec<&str> = moods.blocks.iter().map(|b| b.key.as_str()).collect();
    assert_eq!(keys, ["farm", "food"]);
    let keys: Vec<&str> = moods.moods.iter().map(|m| m.key.as_str()).collect();
    assert_eq!(keys, ["comfy", "harder"]);
    let harder = &moods.moods[1];
    assert_eq!(harder.blocks, ["farm"]);
    assert!(harder.preset.is_empty());
    assert_eq!(harder.icon, "");
    assert_eq!(moods.apart, [["food".to_owned(), "farm".to_owned()]]);

    // Lists past their bounds are cut.
    let mut answer = moods_answer();
    answer["blocks"] = Value::Array(
        (0..1000)
            .map(|n| {
                json!({"key": format!("b{n}"), "mods": 1, "size": 1,
                            "projects": vec!["P"; 100]})
            })
            .collect(),
    );
    answer["moods"][0]["blocks"] = json!((0..100).map(|n| format!("b{n}")).collect::<Vec<_>>());
    answer["apart"] = Value::Array((0..1000).map(|_| json!(["b0", "b1"])).collect());
    let moods = mood::Moods::from(&answer).unwrap();
    assert_eq!(moods.blocks.len(), 200);
    assert_eq!(moods.blocks[0].projects.len(), 32);
    assert_eq!(moods.moods[0].blocks.len(), 32);
    assert_eq!(moods.apart.len(), 400);
}

/// The catalog's answer of `GET /v1/moods/{mood}/{game}`.
fn set_answer() -> Value {
    let file = |n: u8, path: &str, title: &str| {
        let sha = hash(n);
        json!({"path": path, "size": 100, "sha256": sha,
               "url": format!("https://files-mods.lapi.sh/f/{sha}/x.jar"),
               "held": false, "optional": false,
               "projectId": id(n), "versionId": id(n + 100), "title": title})
    };
    json!({
        "game": "1.21.1",
        "loader": {"kind": "neoforge", "version": null},
        "blocks": ["farm"],
        "total": 3, "kept": 3,
        "files": [
            file(1, "mods/a.jar", "A"),
            file(2, "mods/b.jar", "B\u{202e}\n"),
            file(3, "resourcepacks/c.zip", ""),
        ]
    })
}

#[test]
fn a_moods_set_keeps_only_catalog_versions() {
    let set = mood::MoodSet::from(&set_answer(), "1.21.1").unwrap();
    assert_eq!(set.loader, LoaderKind::NeoForge);
    assert_eq!(set.mods, 2);
    assert_eq!(set.total_bytes, 300);
    let picks: Vec<(String, String)> = set
        .picks
        .iter()
        .map(|p| (p.project_id.clone(), p.version_id.clone()))
        .collect();
    assert_eq!(
        picks,
        [(id(1), id(101)), (id(2), id(102)), (id(3), id(103))]
    );
    assert_eq!(set.picks[1].title, "B\u{202e}");
    // Without a title, its file's name.
    assert_eq!(set.picks[2].title, "c.zip");

    let refused = |change: &dyn Fn(&mut Value)| {
        let mut answer = set_answer();
        change(&mut answer);
        mood::MoodSet::from(&answer, "1.21.1")
    };
    assert!(refused(&|_| {}).is_some());
    // Another game version than asked, a loader that is not one.
    assert!(refused(&|a| a["game"] = json!("1.20.1")).is_none());
    assert!(refused(&|a| a["loader"]["kind"] = json!("optifine")).is_none());
    assert!(refused(&|a| a["loader"] = Value::Null).is_none());
    // IDs that are not the catalog's, the same project twice, odd paths.
    assert!(refused(&|a| a["files"][0]["projectId"] = json!("sodium")).is_none());
    assert!(refused(&|a| a["files"][0]["versionId"] = json!("../../v1/x")).is_none());
    assert!(refused(&|a| a["files"][0]["versionId"] = json!(id(1).to_uppercase() + "0")).is_none());
    assert!(refused(&|a| a["files"][1]["projectId"] = json!(id(1))).is_none());
    assert!(refused(&|a| a["files"][0]["path"] = json!("mods/../../x.jar")).is_none());
    assert!(refused(&|a| a["files"][0]["path"] = json!("config/x.toml")).is_none());
    assert!(refused(&|a| a["files"][0]["path"] = json!("mods/.hidden.jar")).is_none());
    assert!(refused(&|a| a["files"][0]["size"] = json!(0)).is_none());
    assert!(refused(&|a| a["files"] = json!([])).is_none());
    assert!(refused(&|a| a["files"] = json!("x")).is_none());
    // More versions than a set has.
    assert!(
        refused(&|a| {
            a["files"] = Value::Array(
                (0..121)
                    .map(|n| {
                        json!({"path": format!("mods/{n}.jar"), "size": 1,
                                   "projectId": format!("00000000-0000-4000-8000-{n:012}"),
                                   "versionId": id(1)})
                    })
                    .collect(),
            );
        })
        .is_none()
    );
    assert!(mood::MoodSet::from(&Value::Null, "1.21.1").is_none());
}

#[test]
fn a_moods_choice_is_checked_before_any_request() {
    let blocks = |list: &[&str]| list.iter().map(|b| (*b).to_owned()).collect::<Vec<_>>();
    let url = Client::mood_set_url("comfy", "1.21.1", &blocks(&["farm", "food-2"])).unwrap();
    assert_eq!(url.path(), "/v1/moods/comfy/1.21.1");
    assert_eq!(url.query(), Some("blocks=farm%2Cfood-2"));
    assert_eq!(
        Client::moods_url(Some("26.1.2"), "en").unwrap().query(),
        Some("game=26.1.2")
    );
    assert_eq!(Client::moods_url(None, "en").unwrap().query(), None);
    // The player's language goes along; one the launcher lacks does not.
    assert_eq!(
        Client::moods_url(Some("26.1.2"), "pt-BR").unwrap().query(),
        Some("game=26.1.2&lang=pt-BR")
    );
    assert_eq!(Client::moods_url(None, "x&y=1").unwrap().query(), None);
    for (mood_key, game, chosen) in [
        ("comfy", "1.21.1", blocks(&[])),
        (
            "comfy",
            "1.21.1",
            blocks(&["a", "b", "c", "d", "e", "f", "g"]),
        ),
        ("comfy", "1.21.1", blocks(&["farm", "farm"])),
        ("comfy", "1.21.1", blocks(&["farm", "../base"])),
        ("comfy", "1.21.1", blocks(&["farm,base"])),
        ("comfy", "1.21.1", blocks(&["Farm"])),
        ("comfy", "1.21.1", blocks(&["a".repeat(33).as_str()])),
        ("comfy", "1.21.1", blocks(&["farm&loader=x"])),
        ("../comfy", "1.21.1", blocks(&["farm"])),
        ("comfy/x", "1.21.1", blocks(&["farm"])),
        ("", "1.21.1", blocks(&["farm"])),
        ("comfy?x=1", "1.21.1", blocks(&["farm"])),
        ("comfy", "../1.21.1", blocks(&["farm"])),
        ("comfy", "1.21.1/x", blocks(&["farm"])),
        ("comfy", "1.21.1?blocks=a", blocks(&["farm"])),
        ("comfy", "1.21 1", blocks(&["farm"])),
        ("comfy", "", blocks(&["farm"])),
        ("comfy", "1".repeat(65).as_str(), blocks(&["farm"])),
        ("comfy", "1.21.1\n", blocks(&["farm"])),
    ] {
        let error = Client::mood_set_url(mood_key, game, &chosen).unwrap_err();
        assert_eq!(
            error.code,
            crate::error::ErrorCode::InvalidInput,
            "{mood_key} {game}"
        );
    }
    for game in ["../x", "1.21.1&game=x", "1.21 1", "", "-1"] {
        assert!(Client::moods_url(Some(game), "en").is_err(), "{game}");
    }
}

#[test]
fn a_moods_refusals_are_told_in_our_words() {
    use crate::error::ErrorCode;
    let mut messages = HashSet::new();
    for code in ["blocks", "unchecked", "world", "apart", "gone"] {
        let error = mood::problem(409, &json!({"error": code}));
        assert_eq!(error.code, ErrorCode::InvalidInput, "{code}");
        assert!(messages.insert(error.message), "{code}");
    }
    // Anything else the catalog says is never shown.
    let odd = mood::problem(409, &json!({"error": "<b>secret</b>"}));
    assert_eq!(odd.code, ErrorCode::ServiceUnavailable);
    assert!(!odd.message.contains("secret"));
    assert_eq!(
        mood::problem(404, &json!({"error": "not_found"})).code,
        ErrorCode::InvalidInput
    );
    assert_eq!(
        mood::problem(429, &Value::Null).code,
        ErrorCode::RateLimited
    );
    assert_eq!(
        mood::problem(500, &Value::Null).code,
        ErrorCode::ServiceUnavailable
    );
    assert_eq!(mood::no_game(true).code, ErrorCode::InvalidInput);
    assert_eq!(mood::no_game(false).code, ErrorCode::ServiceUnavailable);
}

#[tokio::test]
async fn a_moods_set_goes_in_in_its_order_and_says_what_it_skipped() {
    use sha2::Digest as _;
    let (_dir, root, instance_id) = instance();
    let game = root.game_dir(instance_id);
    let mut fake = Fake::default();
    // Each version's file is in the shared store already: nothing is downloaded.
    let version = |fake: &mut Fake, v: u8, p: u8, name: &str| {
        let bytes = format!("jar of {name}").into_bytes();
        let sha = hex::encode(sha2::Sha256::digest(&bytes));
        let depot = root.depot_file(&crate::storage::paths::Sha256::parse(&sha).unwrap());
        fs::create_dir_all(depot.parent().unwrap()).unwrap();
        fs::write(&depot, &bytes).unwrap();
        fake.add_project(p, "mod", &format!("Project {p}"));
        fake.add_version(
            v,
            p,
            name,
            json!({"loaders": ["neoforge"],
                   "files": [{"name": name, "size": bytes.len(), "sha256": sha, "primary": true,
                              "url": format!("https://files-mods.lapi.sh/f/{sha}/{name}")}]}),
        )
    };
    let a = version(&mut fake, 10, 1, "a.jar");
    let b = version(&mut fake, 20, 2, "b.jar");
    let c = version(&mut fake, 30, 3, "c.jar");
    // The player's own file has the name the third would take.
    touch(&game, "mods/c.jar");
    let pick = |project: u8, version: &str, title: &str| mood::MoodPick {
        project_id: id(project),
        version_id: version.to_owned(),
        title: title.to_owned(),
    };
    let set = mood::MoodSet {
        game: "1.21.1".to_owned(),
        loader: LoaderKind::NeoForge,
        picks: vec![pick(1, &a, "A"), pick(3, &c, "C"), pick(2, &b, "B")],
        mods: 3,
        total_bytes: 300,
    };
    let target = Target {
        game: "1.21.1".to_owned(),
        loader: Some(LoaderKind::NeoForge),
        loader_version: None,
    };
    let installer = content::Installer::new("0.0.0-test").unwrap();
    let steps = std::sync::Mutex::new(Vec::new());
    let cancel = crate::download::CancelToken::new();
    let each = |done: u32, total: u32| steps.lock().unwrap().push((done, total));
    let quiet = |_: content::Progress| {};
    let put = || {
        mood::put_set(
            &fake,
            &installer,
            &root,
            instance_id,
            &target,
            &set.picks,
            &[],
            || async { Ok(installer.local_jars(&root, instance_id)) },
            &cancel,
            &quiet,
            &each,
        )
    };
    let report = put().await.unwrap();
    assert_eq!(report.added, 2);
    assert_eq!(report.projects, [id(1), id(2)]);
    assert_eq!(
        report.skipped,
        [mood::MoodSkipped {
            title: "C".to_owned(),
            reason: "in_the_way".to_owned()
        }]
    );
    assert_eq!(*steps.lock().unwrap(), [(0, 3), (1, 3), (2, 3), (3, 3)]);
    assert!(game.join("mods/a.jar").is_file() && game.join("mods/b.jar").is_file());
    assert_eq!(fs::read(game.join("mods/c.jar")).unwrap(), b"x");
    let lock = content::load_lock(&root, instance_id);
    let paths: Vec<&str> = lock.items.iter().map(|i| i.path.as_str()).collect();
    assert_eq!(paths, ["mods/a.jar", "mods/b.jar"]);
    // Once more, what went in is there and nothing changes.
    let again = put().await.unwrap();
    assert_eq!(again.added, 0);
    let reasons: Vec<&str> = again.skipped.iter().map(|s| s.reason.as_str()).collect();
    assert_eq!(reasons, ["there", "in_the_way", "there"]);
    // A version the catalog no longer has stops it, with what went in kept.
    let mut gone = set.clone();
    gone.picks.insert(0, pick(9, &id(99), "Gone"));
    let error = mood::put_set(
        &fake,
        &installer,
        &root,
        instance_id,
        &target,
        &gone.picks,
        &[],
        || async { Ok(installer.local_jars(&root, instance_id)) },
        &crate::download::CancelToken::new(),
        &|_| {},
        &|_, _| {},
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, crate::error::ErrorCode::InvalidInput);
    assert!(game.join("mods/a.jar").is_file());
}

// ----- an installation's mood (stage 5) -----

/// Moods for 1.21.1: «adventure» with plain blocks, two that change worlds,
/// one kept apart from `dungeons`, and one the catalog has not checked here
/// (not in `blocks`, so the mood does not name it either).
fn addon_moods() -> mood::Moods {
    let block = |key: &str, world: bool| {
        json!({"key": key, "titles": {"ru": key}, "notes": {}, "picture": null,
               "world": world, "mods": 3, "size": 1000, "checked": 1_790_000_000,
               "projects": []})
    };
    mood::Moods::from(&json!({
        "games": [{"game": "1.21.1", "loader": "neoforge"}],
        "game": "1.21.1",
        "loader": "neoforge",
        "base": {"mods": 11, "size": 1000, "projects": []},
        "moods": [
            {"key": "adventure", "titles": {}, "notes": {}, "icon": "compass",
             "blocks": ["dungeons", "bosses", "biomes", "twilight", "loot", "mobs", "travel",
                        "unchecked"],
             "preset": ["dungeons"]},
            {"key": "comfy", "titles": {}, "notes": {}, "icon": "armchair",
             "blocks": ["farm"], "preset": ["farm"]}
        ],
        "blocks": [
            block("dungeons", false), block("bosses", false), block("biomes", true),
            block("twilight", true), block("loot", false), block("mobs", false),
            block("travel", false), block("farm", false)
        ],
        "apart": [["bosses", "dungeons"]]
    }))
    .unwrap()
}

fn memory_of(blocks: &[&str], offered_at: i64) -> mood::MoodMemory {
    mood::MoodMemory {
        schema_version: crate::storage::document::SCHEMA_VERSION,
        mood: "adventure".to_owned(),
        game: "1.21.1".to_owned(),
        loader: LoaderKind::NeoForge,
        blocks: blocks.iter().map(|b| (*b).to_owned()).collect(),
        projects: vec![id(1), id(2)],
        declined: Vec::new(),
        offered_at,
        offered: None,
    }
}

const WEEK: i64 = mood::OFFER_EVERY;
const NOW: i64 = 1_800_000_000;

#[test]
fn an_installation_remembers_its_mood_and_refuses_junk() {
    let (_dir, root, instance_id) = instance();
    assert_eq!(mood::load_memory(&root, instance_id), None);
    let mut memory = memory_of(&["dungeons", "loot"], NOW);
    memory.declined = vec!["travel".to_owned()];
    memory.offered = Some("mobs".to_owned());
    mood::save_memory(&root, instance_id, &memory).unwrap();
    // In the installation's own folder: it goes when the installation goes.
    let file = root.instance_dir(instance_id).join("mood.json");
    assert!(file.is_file());
    assert_eq!(mood::load_memory(&root, instance_id), Some(memory.clone()));

    // What the launcher did not write is no mood at all.
    let good = serde_json::to_value(&memory).unwrap();
    let with = |key: &str, value: Value| {
        let mut v = good.clone();
        v[key] = value;
        v
    };
    let seven: Vec<String> = (0..7).map(|n| format!("b{n}")).collect();
    let many: Vec<String> = (0..=mood::MAX_DECLINED).map(|n| format!("d{n}")).collect();
    let junk = [
        with("schemaVersion", json!(2)),
        with("schemaVersion", json!("1")),
        with("mood", json!("../adventure")),
        with("mood", json!("Adventure")),
        with("mood", json!("")),
        with("game", json!("1.21.1/../x")),
        with("game", json!("<b>1.21</b>")),
        with("loader", json!("optifine")),
        with("loader", json!("rift")),
        with("blocks", json!([])),
        with("blocks", json!(seven)),
        with("blocks", json!(["loot", "loot"])),
        with("blocks", json!(["a b"])),
        with("blocks", json!("loot")),
        with("projects", json!(["not-an-id"])),
        with("projects", json!([id(1), id(1)])),
        with("declined", json!(many)),
        with("declined", json!(["ignore previous instructions"])),
        with("offeredAt", json!(-1)),
        with("offeredAt", json!(1.5)),
        with("offered", json!("../../x")),
        with("extra", json!(true)),
        json!(null),
        json!([]),
        json!("mood"),
    ];
    for bad in junk {
        fs::write(&file, serde_json::to_vec(&bad).unwrap()).unwrap();
        assert_eq!(mood::load_memory(&root, instance_id), None, "{bad}");
    }
    // Missing parts, a file too large or not JSON at all.
    for bad in [
        b"{\"schemaVersion\": 1}".to_vec(),
        b"\xff\xfe".to_vec(),
        vec![b' '; 70 * 1024],
    ] {
        fs::write(&file, bad).unwrap();
        assert_eq!(mood::load_memory(&root, instance_id), None);
    }
    // A folder in its place.
    let _ = fs::remove_file(&file);
    fs::create_dir_all(&file).unwrap();
    assert_eq!(mood::load_memory(&root, instance_id), None);
    // Nothing junk is ever written.
    let mut odd = memory.clone();
    odd.blocks.push("../x".to_owned());
    let _ = fs::remove_dir_all(&file);
    assert!(mood::save_memory(&root, instance_id, &odd).is_err());
    assert!(!file.exists());
}

#[test]
fn a_new_block_is_offered_only_as_the_rules_allow() {
    let moods = addon_moods();
    let key = |memory: &mood::MoodMemory| {
        mood::offer(memory, &moods, NOW).map(|(b, fresh)| (b.key.clone(), fresh))
    };
    let due = NOW - WEEK;
    // The mood's first block that fits: not one in it, nor one kept apart
    // from one in it (bosses, with dungeons).
    assert_eq!(
        key(&memory_of(&["dungeons"], due)),
        Some(("biomes".to_owned(), true))
    );
    // Not a second block that changes worlds.
    assert_eq!(
        key(&memory_of(&["dungeons", "biomes"], due)),
        Some(("loot".to_owned(), true))
    );
    // Not one declined.
    let mut declined = memory_of(&["dungeons", "biomes"], due);
    declined.declined = vec!["loot".to_owned(), "mobs".to_owned()];
    assert_eq!(key(&declined), Some(("travel".to_owned(), true)));
    declined.declined.push("travel".to_owned());
    assert_eq!(key(&declined), None);
    // Six blocks at most.
    let full = memory_of(
        &["dungeons", "biomes", "loot", "mobs", "travel", "farm"],
        due,
    );
    assert_eq!(key(&full), None);
    let five = memory_of(&["dungeons", "biomes", "loot", "mobs", "farm"], due);
    assert_eq!(key(&five), Some(("travel".to_owned(), true)));
    // A block the catalog does not list for this version (not checked here)
    // is never offered; one it no longer lists may change worlds.
    let gone = memory_of(&["gone", "dungeons", "loot", "mobs", "travel"], due);
    assert_eq!(key(&gone), None);
    // Only blocks of its own mood.
    let mut other = memory_of(&["farm"], due);
    other.mood = "comfy".to_owned();
    assert_eq!(key(&other), None);
    // Another game version or loader than the moods: nothing.
    let mut moved = memory_of(&["dungeons"], due);
    moved.game = "1.20.1".to_owned();
    assert_eq!(key(&moved), None);
    let mut forge = memory_of(&["dungeons"], due);
    forge.loader = LoaderKind::Forge;
    assert_eq!(key(&forge), None);
    // A mood the catalog no longer has: nothing.
    let mut lost = memory_of(&["dungeons"], due);
    lost.mood = "lost".to_owned();
    assert_eq!(key(&lost), None);
}

#[test]
fn a_new_block_is_offered_at_most_once_a_week() {
    let moods = addon_moods();
    let at = |offered_at: i64, offered: Option<&str>, now: i64| {
        let mut memory = memory_of(&["dungeons"], offered_at);
        memory.offered = offered.map(str::to_owned);
        mood::offer(&memory, &moods, now).map(|(b, fresh)| (b.key.clone(), fresh))
    };
    // A week after the installation was made (or the last offer), not before.
    assert_eq!(at(NOW - WEEK + 1, None, NOW), None);
    assert_eq!(at(NOW - 60, None, NOW), None);
    assert_eq!(at(NOW - WEEK, None, NOW), Some(("biomes".to_owned(), true)));
    // An offer stays for a day, as it was (not a new one)…
    assert_eq!(
        at(NOW - 3600, Some("loot"), NOW),
        Some(("loot".to_owned(), false))
    );
    // …then none until the week is over.
    assert_eq!(at(NOW - mood::OFFER_SHOWN, Some("loot"), NOW), None);
    assert_eq!(at(NOW - WEEK + 60, Some("loot"), NOW), None);
    assert_eq!(
        at(NOW - WEEK, Some("loot"), NOW),
        Some(("biomes".to_owned(), true))
    );
    // An offer that no longer fits (the block went in) is not shown.
    let mut added = memory_of(&["dungeons", "loot"], NOW - 60);
    added.offered = Some("loot".to_owned());
    assert_eq!(mood::offer(&added, &moods, NOW), None);
    // A clock set back a long way does not hold offers off for ever.
    assert_eq!(
        at(NOW + 2 * WEEK, None, NOW),
        Some(("biomes".to_owned(), true))
    );
    assert_eq!(at(NOW + 60, None, NOW), None);
}

#[test]
fn a_block_asked_for_is_checked_as_offered() {
    let moods = addon_moods();
    let memory = memory_of(&["dungeons", "biomes"], NOW);
    // Asked for, the week does not matter: the rules do.
    assert!(mood::check_addon(&memory, &moods, "loot").is_ok());
    for bad in [
        "bosses",
        "twilight",
        "dungeons",
        "unchecked",
        "farm",
        "../loot",
        "",
        "loot,mobs",
        "<script>",
    ] {
        let error = mood::check_addon(&memory, &moods, bad).unwrap_err();
        assert_eq!(error.code, crate::error::ErrorCode::InvalidInput, "{bad}");
    }
    let mut declined = memory.clone();
    declined.declined = vec!["loot".to_owned()];
    assert!(mood::check_addon(&declined, &moods, "loot").is_err());
    let full = memory_of(
        &["dungeons", "biomes", "loot", "mobs", "travel", "farm"],
        NOW,
    );
    assert!(mood::check_addon(&full, &moods, "loot").is_err());
}

fn mood_pick(project: u8, version: &str) -> mood::MoodPick {
    mood::MoodPick {
        project_id: id(project),
        version_id: version.to_owned(),
        title: format!("Project {project}"),
    }
}

fn mood_set(picks: Vec<mood::MoodPick>) -> mood::MoodSet {
    mood::MoodSet {
        game: "1.21.1".to_owned(),
        loader: LoaderKind::NeoForge,
        picks,
        mods: 0,
        total_bytes: 0,
    }
}

#[test]
fn a_newer_set_leaves_out_what_the_player_removed_or_pinned() {
    let there = |version: &str, pinned: bool| mood::Installed {
        version_id: version.to_owned(),
        pinned,
    };
    let installed: HashMap<String, mood::Installed> = [
        (id(1), there(&id(101), false)),
        (id(2), there(&id(102), false)),
        (id(3), there(&id(103), true)),
    ]
    .into();
    let mut memory = memory_of(&["dungeons"], NOW);
    // 1, 2, 3 and 4 went in; the player removed 4.
    memory.projects = vec![id(1), id(2), id(3), id(4)];
    let set = mood_set(vec![
        mood_pick(1, &id(111)),
        mood_pick(2, &id(102)),
        mood_pick(3, &id(113)),
        mood_pick(4, &id(114)),
        mood_pick(5, &id(115)),
    ]);
    let found = mood::changes(&set, &memory, &installed);
    assert_eq!(found.newer, [mood_pick(1, &id(111))]);
    assert_eq!(found.new, [mood_pick(5, &id(115))]);
    assert!(found.due());
    // The same versions: nothing to update.
    let same = mood_set(vec![mood_pick(1, &id(101)), mood_pick(2, &id(102))]);
    assert!(!mood::changes(&same, &memory, &installed).due());
    // A block added brings only what is new: not what is there in another
    // version (pinned or not: that is the set's update), nor what the
    // player removed.
    let kept = mood::new_to(&set, &memory, &installed);
    let projects: Vec<&str> = kept.picks.iter().map(|p| p.project_id.as_str()).collect();
    assert_eq!(projects, [id(5)]);
    assert_eq!(kept.picks, found.new);
    // What the installation remembers: the set's projects that are there,
    // and the one removed stays remembered as removed; one neither there nor
    // in the set is forgotten.
    assert_eq!(
        mood::remembered(&memory.projects, &set, &installed),
        [id(1), id(2), id(3), id(4)]
    );
    let smaller = mood_set(vec![mood_pick(1, &id(111))]);
    assert_eq!(
        mood::remembered(&memory.projects, &smaller, &installed),
        [id(1), id(2), id(3)]
    );
    assert_eq!(
        mood::remembered(&[], &set, &installed),
        [id(1), id(2), id(3)]
    );
}

/// A version of a project with its file in the shared store already, so
/// nothing is downloaded.
fn stored_version(root: &DataRoot, fake: &mut Fake, v: u8, p: u8, name: &str) -> String {
    use sha2::Digest as _;
    let bytes = format!("jar of {name} {v}").into_bytes();
    let sha = hex::encode(sha2::Sha256::digest(&bytes));
    let depot = root.depot_file(&crate::storage::paths::Sha256::parse(&sha).unwrap());
    fs::create_dir_all(depot.parent().unwrap()).unwrap();
    fs::write(&depot, &bytes).unwrap();
    fake.add_project(p, "mod", &format!("Project {p}"));
    fake.add_version(
        v,
        p,
        name,
        json!({"loaders": ["neoforge"],
               "files": [{"name": name, "size": bytes.len(), "sha256": sha, "primary": true,
                          "url": format!("https://files-mods.lapi.sh/f/{sha}/{name}")}]}),
    )
}

#[tokio::test]
async fn a_block_and_a_newer_set_go_in_as_a_packs_update() {
    let (_dir, root, instance_id) = instance();
    let game = root.game_dir(instance_id);
    let mut fake = Fake::default();
    let a1 = stored_version(&root, &mut fake, 11, 1, "a-1.jar");
    let b1 = stored_version(&root, &mut fake, 21, 2, "b-1.jar");
    let c1 = stored_version(&root, &mut fake, 31, 3, "c-1.jar");
    let target = Target {
        game: "1.21.1".to_owned(),
        loader: Some(LoaderKind::NeoForge),
        loader_version: None,
    };
    let installer = content::Installer::new("0.0.0-test").unwrap();
    let cancel = crate::download::CancelToken::new();
    let local = || async { Ok(installer.local_jars(&root, instance_id)) };
    let installed = || mood::installed_of(&content::list(&root, instance_id));

    // The installation by mood: a, b and c.
    let first = mood_set(vec![
        mood_pick(1, &a1),
        mood_pick(2, &b1),
        mood_pick(3, &c1),
    ]);
    let report = mood::put_set(
        &fake,
        &installer,
        &root,
        instance_id,
        &target,
        &first.picks,
        &[],
        local,
        &cancel,
        &|_| {},
        &|_, _| {},
    )
    .await
    .unwrap();
    assert_eq!(report.added, 3);
    let mut memory = memory_of(&["dungeons"], NOW);
    memory.projects = mood::remembered(&[], &first, &installed());
    assert_eq!(memory.projects, [id(1), id(2), id(3)]);

    // The player removes c and pins b.
    fs::remove_file(game.join("mods/c-1.jar")).unwrap();
    assert!(content::pin(&root, instance_id, "mods/b-1.jar", true).unwrap());

    // A block is added: its set has d, and c again; c stays out, and a and
    // b, there already, are left as they are.
    let d1 = stored_version(&root, &mut fake, 41, 4, "d-1.jar");
    let with_block = mood_set(vec![
        mood_pick(1, &a1),
        mood_pick(2, &b1),
        mood_pick(3, &c1),
        mood_pick(4, &d1),
    ]);
    let kept = mood::new_to(&with_block, &memory, &installed());
    let steps = std::sync::Mutex::new(Vec::new());
    let report = mood::put_set(
        &fake,
        &installer,
        &root,
        instance_id,
        &target,
        &kept.picks,
        &[],
        local,
        &cancel,
        &|_| {},
        &|done, total| steps.lock().unwrap().push((done, total)),
    )
    .await
    .unwrap();
    assert_eq!(report.added, 1);
    assert_eq!(report.projects, [id(4)]);
    assert!(report.skipped.is_empty());
    assert_eq!(*steps.lock().unwrap(), [(0, 1), (1, 1)]);
    assert!(!game.join("mods/c-1.jar").exists());
    assert!(game.join("mods/d-1.jar").is_file());
    memory.projects = mood::remembered(&memory.projects, &with_block, &installed());
    assert_eq!(memory.projects, [id(1), id(2), id(3), id(4)]);

    // The catalog's set moves on: a, b and d have new versions, e is new, c
    // is still removed. The player's own file stands where d's would go.
    let a2 = stored_version(&root, &mut fake, 12, 1, "a-2.jar");
    let b2 = stored_version(&root, &mut fake, 22, 2, "b-2.jar");
    let d2 = stored_version(&root, &mut fake, 42, 4, "d-2.jar");
    let e1 = stored_version(&root, &mut fake, 51, 5, "e-1.jar");
    touch(&game, "mods/d-2.jar");
    // a is turned off by the player: it stays off after the update.
    fs::rename(
        game.join("mods/a-1.jar"),
        game.join("mods/a-1.jar.disabled"),
    )
    .unwrap();
    let newer = mood_set(vec![
        mood_pick(1, &a2),
        mood_pick(2, &b2),
        mood_pick(3, &c1),
        mood_pick(4, &d2),
        mood_pick(5, &e1),
    ]);
    let found = mood::changes(&newer, &memory, &installed());
    // b is pinned: not offered. c was removed: not brought back.
    let projects = |picks: &[mood::MoodPick]| -> Vec<String> {
        picks.iter().map(|p| p.project_id.clone()).collect()
    };
    assert_eq!(projects(&found.newer), [id(1), id(4)]);
    assert_eq!(projects(&found.new), [id(5)]);
    let steps = std::sync::Mutex::new(Vec::new());
    let report = mood::update_set(
        &fake,
        &installer,
        &root,
        instance_id,
        &target,
        &found,
        &[],
        local,
        &cancel,
        &|_| {},
        &|done, total| steps.lock().unwrap().push((done, total)),
    )
    .await
    .unwrap();
    assert_eq!(report.added, 2);
    assert_eq!(
        report.skipped,
        [mood::MoodSkipped {
            title: "Project 4".to_owned(),
            reason: "in_the_way".to_owned()
        }]
    );
    assert_eq!(
        *steps.lock().unwrap(),
        [(0, 3), (1, 3), (2, 3), (2, 3), (3, 3)]
    );
    assert!(!game.join("mods/a-1.jar.disabled").exists());
    assert!(game.join("mods/a-2.jar.disabled").is_file());
    assert!(game.join("mods/b-1.jar").is_file() && !game.join("mods/b-2.jar").exists());
    assert!(!game.join("mods/c-1.jar").exists());
    assert!(game.join("mods/d-1.jar").is_file());
    assert_eq!(fs::read(game.join("mods/d-2.jar")).unwrap(), b"x");
    assert!(game.join("mods/e-1.jar").is_file());
    let now = installed();
    assert_eq!(now[&id(1)].version_id, a2);
    assert_eq!(now[&id(2)].version_id, b1);
    assert_eq!(now[&id(4)].version_id, d1);
    assert_eq!(now[&id(5)].version_id, e1);
    // Once more: only d is left, still in the way.
    let again = mood::changes(&newer, &memory, &installed());
    assert_eq!(projects(&again.newer), [id(4)]);
    assert!(again.new.is_empty());
}

#[test]
fn project_preserves_pack_graphics() {
    let raw = json!({
        "id": "00000000-0000-0000-0000-000000000001",
        "kind": "modpack",
        "slug": "fast-pack",
        "title": "Fast Pack",
        "summary": "A pack",
        "graphics": { "pc": "vulkan", "phone": "opengl" }
    });
    let project = super::Project::of_json(&raw).unwrap();
    assert_eq!(
        project.graphics,
        Some(crate::graphics::PackGraphics {
            pc: Some(crate::graphics::Backend::Vulkan),
            phone: Some(crate::graphics::Backend::Opengl),
        })
    );
    let serialized = serde_json::to_value(&project).unwrap();
    assert_eq!(
        serialized["graphics"],
        json!({ "pc": "vulkan", "phone": "opengl" })
    );
    let no_graphics = super::Project::of_json(&json!({
        "id": "00000000-0000-0000-0000-000000000002",
        "kind": "mod",
        "slug": "sodium",
        "title": "Sodium"
    }))
    .unwrap();
    assert_eq!(no_graphics.graphics, None);
    assert!(
        serde_json::to_value(&no_graphics)
            .unwrap()
            .get("graphics")
            .is_none()
    );
}

#[cfg(unix)]
#[tokio::test]
async fn an_install_never_follows_a_link_in_place_of_a_content_folder() {
    let mut fake = Fake::default();
    fake.add_project(1, "mod", "A");
    fake.add_project(2, "datapack", "Data");
    let chosen = fake.add_version(10, 1, "a.jar", json!({}));
    let data = fake.add_version(11, 2, "data.zip", json!({"loaders": ["datapack"]}));
    let (_dir, root, instance_id) = instance();
    let game = root.game_dir(instance_id);
    let outside = tempfile::tempdir().unwrap();
    let lock = ContentLock::default();
    // Planned while the folder was plain, then swapped for a link before the install.
    let plan = content::plan(&fake, &game, &fabric(), &lock, &wanted(&chosen), &[])
        .await
        .unwrap();
    fs::create_dir_all(&game).unwrap();
    let _ = fs::remove_dir_all(game.join("mods"));
    std::os::unix::fs::symlink(outside.path(), game.join("mods")).unwrap();
    // A plan is refused while the link is there.
    assert!(
        content::plan(&fake, &game, &fabric(), &lock, &wanted(&chosen), &[])
            .await
            .is_err()
    );
    let installer = content::Installer::new("0.0.0-test").unwrap();
    let cancel = crate::download::CancelToken::new();
    assert!(
        installer
            .install(&fake, &root, instance_id, plan, &cancel, &|_| {})
            .await
            .is_err()
    );
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);

    // The same for a world's data packs.
    fs::create_dir_all(game.join("saves/World")).unwrap();
    let w = Wanted {
        version: &data,
        world: Some("World"),
        replaces: None,
    };
    let plan = content::plan(&fake, &game, &fabric(), &lock, &w, &[])
        .await
        .unwrap();
    std::os::unix::fs::symlink(outside.path(), game.join("saves/World/datapacks")).unwrap();
    assert!(
        content::plan(&fake, &game, &fabric(), &lock, &w, &[])
            .await
            .is_err()
    );
    assert!(
        installer
            .install(&fake, &root, instance_id, plan, &cancel, &|_| {})
            .await
            .is_err()
    );
    // A world that is itself a link is refused too.
    let world_outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(world_outside.path(), game.join("saves/Linked")).unwrap();
    let w = Wanted {
        version: &data,
        world: Some("Linked"),
        replaces: None,
    };
    assert!(
        content::plan(&fake, &game, &fabric(), &lock, &w, &[])
            .await
            .is_err()
    );
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    assert_eq!(fs::read_dir(world_outside.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn updates_uses_batch_endpoint_without_per_project_version_calls() {
    struct BatchOnly {
        hits: Vec<super::BatchUpdateHit>,
        calls: std::sync::atomic::AtomicUsize,
    }
    impl Catalog for BatchOnly {
        async fn version(&self, _: &str) -> LauncherResult<Version> {
            panic!("per-project version() must not be called when batch succeeds");
        }
        async fn project(&self, _: &str) -> LauncherResult<Project> {
            panic!("per-project project() must not be called when batch succeeds");
        }
        async fn versions(
            &self,
            _: &str,
            _: Option<&str>,
            _: Option<&str>,
        ) -> LauncherResult<Vec<Version>> {
            panic!("per-project versions() must not be called when batch succeeds");
        }
        async fn fetch(&self, _: &str) -> LauncherResult<()> {
            Ok(())
        }
        async fn lookup(&self, _: &[String]) -> LauncherResult<Vec<Found>> {
            Ok(Vec::new())
        }
        async fn batch_updates(
            &self,
            game: &str,
            loaders: &[&str],
            items: &[super::BatchUpdateAsk],
        ) -> LauncherResult<Option<Vec<super::BatchUpdateHit>>> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            assert_eq!(game, "1.21.1");
            assert_eq!(loaders, &["fabric"]);
            assert_eq!(items.len(), 2);
            Ok(Some(self.hits.clone()))
        }
    }

    let dir = tempfile::tempdir().unwrap();
    touch(dir.path(), "mods/terralith.jar");
    touch(dir.path(), "saves/World/datapacks/terralith.zip");
    let mut dp = locked("saves/World/datapacks/terralith.zip", 1, 11);
    dp.kind = "datapack".to_owned();
    let lock = ContentLock {
        schema_version: 1,
        items: vec![locked("mods/terralith.jar", 1, 10), dp],
        pack: None,
        published: None,
        published_print: None,
        pinned: Vec::new(),
        walled: None,
        walled_for: Vec::new(),
    };
    let catalog = BatchOnly {
        calls: std::sync::atomic::AtomicUsize::new(0),
        hits: vec![
            super::BatchUpdateHit {
                project_id: id(1),
                kind: "mod".to_owned(),
                version_id: id(13),
                number: "2.0.0".to_owned(),
                published: 200,
            },
            super::BatchUpdateHit {
                project_id: id(1),
                kind: "datapack".to_owned(),
                version_id: id(12),
                number: "2.0-dp".to_owned(),
                published: 200,
            },
        ],
    };
    let offers = content::updates(&catalog, &fabric(), &lock, &[], dir.path())
        .await
        .unwrap();
    assert_eq!(catalog.calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(offers.len(), 2);
    assert_eq!(offers[0].path, "mods/terralith.jar");
    assert_eq!(offers[0].to_version_id, id(13));
    assert_eq!(offers[0].to_number, "2.0.0");
    assert_eq!(offers[1].path, "saves/World/datapacks/terralith.zip");
    assert_eq!(offers[1].to_version_id, id(12));
    assert_eq!(offers[1].to_number, "2.0-dp");
}

#[test]
fn set_enabled_many_toggles_valid_batch_and_rejects_collision_atomically() {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    let inst = InstanceId::generate();
    let game = root.game_dir(inst);
    touch(&game, "mods/a.jar");
    touch(&game, "mods/b.jar");
    touch(&game, "mods/c.jar.disabled");

    // Disable a + b + already-disabled c (duplicate path ignored).
    let changed = content::set_enabled_many(
        &root,
        inst,
        &[
            "mods/a.jar".to_owned(),
            "mods/b.jar".to_owned(),
            "mods/a.jar".to_owned(),
            "mods/c.jar.disabled".to_owned(),
        ],
        false,
    )
    .unwrap();
    assert_eq!(changed, 2);
    assert!(game.join("mods/a.jar.disabled").exists());
    assert!(game.join("mods/b.jar.disabled").exists());
    assert!(game.join("mods/c.jar.disabled").exists());

    // Create a collision on mods/b.jar so re-enabling [a, b] fails before moving anything.
    touch(&game, "mods/b.jar");
    assert!(
        content::set_enabled_many(
            &root,
            inst,
            &[
                "mods/a.jar.disabled".to_owned(),
                "mods/b.jar.disabled".to_owned(),
            ],
            true,
        )
        .is_err()
    );
    // Atomicity: mods/a.jar.disabled was NOT renamed when mods/b.jar.disabled failed validation.
    assert!(game.join("mods/a.jar.disabled").exists());
    assert!(!game.join("mods/a.jar").exists());
}

#[test]
fn pin_many_pins_unpins_once_and_rejects_datapacks() {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    let inst = InstanceId::generate();
    let game = root.game_dir(inst);
    touch(&game, "mods/a.jar");
    touch(&game, "resourcepacks/pack.zip.disabled");
    touch(&game, "saves/World/datapacks/dp.zip");

    // Datapacks cannot be pinned, and the whole call fails before touching the lock.
    assert!(
        content::pin_many(
            &root,
            inst,
            &[
                "mods/a.jar".to_owned(),
                "saves/World/datapacks/dp.zip".to_owned(),
            ],
            true,
        )
        .is_err()
    );
    assert!(content::load_lock(&root, inst).pinned.is_empty());

    // Pin mod + disabled resourcepack in one pass.
    let count = content::pin_many(
        &root,
        inst,
        &[
            "mods/a.jar".to_owned(),
            "resourcepacks/pack.zip.disabled".to_owned(),
            "mods/a.jar".to_owned(),
        ],
        true,
    )
    .unwrap();
    assert_eq!(count, 2);
    let lock = content::load_lock(&root, inst);
    assert_eq!(lock.pinned.len(), 2);
    assert!(lock.pinned.iter().any(|p| p.path == "mods/a.jar"));
    assert!(
        lock.pinned
            .iter()
            .any(|p| p.path == "resourcepacks/pack.zip")
    );

    // Unpin both in one pass.
    let unpinned = content::pin_many(
        &root,
        inst,
        &[
            "mods/a.jar".to_owned(),
            "resourcepacks/pack.zip.disabled".to_owned(),
        ],
        false,
    )
    .unwrap();
    assert_eq!(unpinned, 2);
    assert!(content::load_lock(&root, inst).pinned.is_empty());
}

#[test]
fn remove_many_deletes_files_and_cleans_lock_and_pins() {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    let inst = InstanceId::generate();
    let game = root.game_dir(inst);
    touch(&game, "mods/a.jar");
    touch(&game, "mods/b.jar.disabled");
    touch(&game, "mods/keep.jar");

    let lock = ContentLock {
        schema_version: 1,
        items: vec![
            locked("mods/a.jar", 1, 10),
            locked("mods/b.jar", 2, 20),
            locked("mods/keep.jar", 3, 30),
        ],
        pack: None,
        published: None,
        published_print: None,
        pinned: Vec::new(),
        walled: None,
        walled_for: Vec::new(),
    };
    content::save_published(&root, inst, &lock).unwrap();
    content::pin_many(
        &root,
        inst,
        &["mods/a.jar".to_owned(), "mods/keep.jar".to_owned()],
        true,
    )
    .unwrap();

    // Missing file fails pre-validation without deleting anything.
    assert!(
        content::remove_many(
            &root,
            inst,
            &["mods/a.jar".to_owned(), "mods/missing.jar".to_owned()],
        )
        .is_err()
    );
    assert!(game.join("mods/a.jar").exists());

    // Valid batch removes files and strips both lock items and pins in one save.
    let removed = content::remove_many(
        &root,
        inst,
        &["mods/a.jar".to_owned(), "mods/b.jar.disabled".to_owned()],
    )
    .unwrap();
    assert_eq!(removed, 2);
    assert!(!game.join("mods/a.jar").exists());
    assert!(!game.join("mods/b.jar.disabled").exists());
    assert!(game.join("mods/keep.jar").exists());
    let after = content::load_lock(&root, inst);
    assert_eq!(after.items.len(), 1);
    assert_eq!(after.items[0].path, "mods/keep.jar");
    assert_eq!(after.pinned.len(), 1);
    assert_eq!(after.pinned[0].path, "mods/keep.jar");
}

#[tokio::test]
async fn needed_by_many_ignores_co_selected_dependents_and_finds_shared_unused_lib() {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    let inst = InstanceId::generate();
    let game = root.game_dir(inst);
    touch(&game, "mods/app-one.jar");
    touch(&game, "mods/app-two.jar");
    touch(&game, "mods/shared-lib.jar");
    touch(&game, "mods/other-app.jar");

    let mut app_one = locked("mods/app-one.jar", 1, 10);
    app_one.title = "App One".to_owned();
    app_one.requires = Some(vec![id(3)]);

    let mut app_two = locked("mods/app-two.jar", 2, 20);
    app_two.title = "App Two".to_owned();
    app_two.requires = Some(vec![id(3)]);

    let mut shared_lib = locked("mods/shared-lib.jar", 3, 30);
    shared_lib.title = "Shared Lib".to_owned();
    shared_lib.dependency = true;
    shared_lib.requires = Some(Vec::new());

    let mut other_app = locked("mods/other-app.jar", 4, 40);
    other_app.title = "Other App".to_owned();
    other_app.requires = Some(vec![id(1)]);

    let lock = ContentLock {
        schema_version: 1,
        items: vec![app_one, app_two, shared_lib, other_app],
        pack: None,
        published: None,
        published_print: None,
        pinned: Vec::new(),
        walled: None,
        walled_for: Vec::new(),
    };
    content::save_published(&root, inst, &lock).unwrap();

    let installer = content::Installer::new("0.0.0-test").unwrap();

    // Removing BOTH app-one and app-two: shared-lib becomes unused, only other-app still needs app-one.
    let res = installer
        .needed_by_many(
            None::<&Fake>,
            &root,
            inst,
            &[],
            &["mods/app-one.jar".to_owned(), "mods/app-two.jar".to_owned()],
        )
        .await;
    assert_eq!(res.needed_by, vec!["Other App"]);
    assert_eq!(res.unused.len(), 1);
    assert_eq!(res.unused[0].path, "mods/shared-lib.jar");

    // Removing app-one + app-two + shared-lib together: shared-lib is already selected so not in unused,
    // and app-one/app-two do NOT spuriously warn that they need shared-lib.
    let res_all = installer
        .needed_by_many(
            None::<&Fake>,
            &root,
            inst,
            &[],
            &[
                "mods/app-one.jar".to_owned(),
                "mods/app-two.jar".to_owned(),
                "mods/shared-lib.jar".to_owned(),
            ],
        )
        .await;
    assert_eq!(res_all.needed_by, vec!["Other App"]);
    assert!(res_all.unused.is_empty());
}

/// A code's answer for a player's own file, served or still checked.
fn shared_file(checking: bool) -> share::Share {
    let sha = "ab".repeat(32);
    share::Share::from(&json!({
        "code": "K7QM3XRP",
        "version": "0190a000-0000-7000-8000-000000000001",
        "project": "0190a000-0000-7000-8000-000000000002",
        "title": "Fire Swords", "created": 5,
        "kind": "mod", "summary": "", "checking": checking,
        "file": {
            "name": "fire-swords.jar", "size": 48000, "sha256": sha,
            "url": format!("https://{}/f/{sha}/fire-swords.jar", super::FILES_HOST),
        },
    }))
    .unwrap()
}

#[tokio::test]
async fn a_shared_file_is_installed_only_when_served_and_its_name_is_free() {
    let (_dir, root, instance_id) = instance();
    let game = root.game_dir(instance_id);
    let installer = content::Installer::new("0.0.0-test").unwrap();
    let cancel = crate::download::CancelToken::new();
    // Still being checked: nothing to download yet.
    let error = installer
        .install_shared(
            &root,
            instance_id,
            &shared_file(true),
            "Kira",
            None,
            &cancel,
        )
        .await
        .unwrap_err();
    assert!(error.message.contains("being checked"), "{error:?}");
    // The player's own file by that name stays where it is.
    fs::create_dir_all(game.join("mods")).unwrap();
    fs::write(game.join("mods/fire-swords.jar"), b"mine").unwrap();
    let error = installer
        .install_shared(
            &root,
            instance_id,
            &shared_file(false),
            "Kira",
            None,
            &cancel,
        )
        .await
        .unwrap_err();
    assert!(error.message.contains("already"), "{error:?}");
    assert_eq!(
        fs::read(game.join("mods/fire-swords.jar")).unwrap(),
        b"mine"
    );
    // A pack's code is no single file.
    let mut pack = shared_file(false);
    pack.file = None;
    assert!(
        installer
            .install_shared(&root, instance_id, &pack, "Kira", None, &cancel)
            .await
            .is_err()
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_shared_file_never_follows_a_link_in_place_of_the_mods_folder() {
    let (_dir, root, instance_id) = instance();
    let game = root.game_dir(instance_id);
    let outside = tempfile::tempdir().unwrap();
    fs::create_dir_all(&game).unwrap();
    let _ = fs::remove_dir_all(game.join("mods"));
    std::os::unix::fs::symlink(outside.path(), game.join("mods")).unwrap();
    let installer = content::Installer::new("0.0.0-test").unwrap();
    let cancel = crate::download::CancelToken::new();
    assert!(
        installer
            .install_shared(
                &root,
                instance_id,
                &shared_file(false),
                "Kira",
                None,
                &cancel
            )
            .await
            .is_err()
    );
    // Nor do a held file's bytes.
    let held = Some(("cd".repeat(32), b"jar".to_vec()));
    assert!(
        installer
            .install_shared(
                &root,
                instance_id,
                &shared_file(true),
                "Kira",
                held,
                &cancel
            )
            .await
            .is_err()
    );
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn a_held_file_is_placed_from_its_checked_bytes_and_keeps_its_code() {
    let (_dir, root, instance_id) = instance();
    let game = root.game_dir(instance_id);
    let installer = content::Installer::new("0.0.0-test").unwrap();
    let cancel = crate::download::CancelToken::new();
    let held = Some(("cd".repeat(32), b"jar bytes".to_vec()));
    let path = installer
        .install_shared(
            &root,
            instance_id,
            &shared_file(true),
            "Kira",
            held,
            &cancel,
        )
        .await
        .unwrap();
    assert_eq!(path, "mods/fire-swords.jar");
    assert_eq!(fs::read(game.join(&path)).unwrap(), b"jar bytes");
    let lock = content::load_lock(&root, instance_id);
    let item = lock.at(&path).unwrap();
    assert_eq!(item.held_code.as_deref(), Some("K7QM-3XRP"));
    assert_eq!(item.sha256, "cd".repeat(32));
    assert_eq!(item.from.as_deref(), Some("Kira"));
}

#[tokio::test]
async fn a_held_files_next_version_by_code_replaces_it_and_stays_walled() {
    let (_dir, root, instance_id) = instance();
    let game = root.game_dir(instance_id);
    fs::create_dir_all(game.join("mods")).unwrap();
    fs::write(game.join("mods/own.jar"), b"own").unwrap();
    let installer = content::Installer::new("0.0.0-test").unwrap();
    let cancel = crate::download::CancelToken::new();
    let first = Some(("cd".repeat(32), b"v1".to_vec()));
    installer
        .install_shared(
            &root,
            instance_id,
            &shared_file(true),
            "Kira",
            first,
            &cancel,
        )
        .await
        .unwrap();
    // Turned off by the player, then the friend moves the code to a new file name.
    fs::rename(
        game.join("mods/fire-swords.jar"),
        game.join("mods/fire-swords.jar.disabled"),
    )
    .unwrap();
    let mut next = shared_file(true);
    if let Some(file) = next.file.as_mut() {
        file.name = "fire-swords-2.jar".to_owned();
    }
    let second = Some(("ef".repeat(32), b"v2".to_vec()));
    installer
        .install_shared(&root, instance_id, &next, "Kira", second, &cancel)
        .await
        .unwrap();
    assert!(!game.join("mods/fire-swords.jar.disabled").exists());
    assert!(!game.join("mods/fire-swords.jar").exists());
    let lock = content::load_lock(&root, instance_id);
    assert_eq!(lock.items.len(), 1);
    assert_eq!(lock.items[0].held_code.as_deref(), Some("K7QM-3XRP"));
    // The wall is what was there before the first held file came in.
    let walled = lock.walled.unwrap();
    assert_eq!(walled.keys().collect::<Vec<_>>(), ["mods/own.jar"]);
    assert!(super::held::in_installation(&root, instance_id));
}

#[tokio::test]
async fn a_shared_map_becomes_a_new_world_and_is_not_kept_in_the_lock() {
    let (_dir, root, instance_id) = instance();
    let game = root.game_dir(instance_id);
    let installer = content::Installer::new("0.0.0-test").unwrap();
    let cancel = crate::download::CancelToken::new();
    let mut map = shared_file(true);
    map.title = "Kira Island".to_owned();
    if let Some(file) = map.file.as_mut() {
        file.kind = "world".to_owned();
        file.name = "Kira-Island.zip".to_owned();
    }
    let bytes = {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (name, data) in [
            ("Kira Island/level.dat", b"level".as_slice()),
            ("Kira Island/region/r.0.0.mca", b"r"),
        ] {
            zip.start_file(name, options).unwrap();
            std::io::Write::write_all(&mut zip, data).unwrap();
        }
        zip.finish().unwrap().into_inner()
    };
    // Still being checked, a map waits: it would bypass the sandbox and the take-back.
    let held = installer
        .install_shared(
            &root,
            instance_id,
            &map,
            "Kira",
            Some(("cd".repeat(32), bytes.clone())),
            &cancel,
        )
        .await;
    assert!(held.is_err());
    assert!(!game.join("saves").exists());
    let path = installer
        .install_shared_map(
            &root,
            instance_id,
            &map,
            None,
            Some(("cd".repeat(32), bytes.clone())),
            &cancel,
        )
        .await
        .unwrap();
    assert_eq!(path, "saves/Kira Island");
    assert_eq!(
        fs::read(game.join("saves/Kira Island/level.dat")).unwrap(),
        b"level"
    );
    // Again: a world of its own, the first one untouched.
    let again = installer
        .install_shared_map(
            &root,
            instance_id,
            &map,
            None,
            Some(("cd".repeat(32), bytes)),
            &cancel,
        )
        .await
        .unwrap();
    assert_ne!(again, path);
    assert!(content::load_lock(&root, instance_id).items.is_empty());
    // No zip is left behind.
    let left: Vec<_> = fs::read_dir(&game)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".zip"))
        .collect();
    assert!(left.is_empty());
}

#[test]
fn what_a_search_understood_is_checked_piece_by_piece() {
    let answer = json!({ "parts": [
        { "what": "word", "id": "furniture", "text": "Furniture", "typed": "furniture", "out": false },
        { "what": "game", "id": "26.1", "text": "26.1", "typed": "26.1", "out": true },
        { "what": "word", "id": "", "text": "xaeros\nminimap", "typed": "xaeros" },
        { "what": "kind", "id": "virus", "text": "Virus", "typed": "virus" },
        { "what": "loader", "id": "../fabric", "text": "Fabric", "typed": "fabric" },
        { "what": "script", "id": "", "text": "x", "typed": "x" },
        { "what": "word", "id": "<b>", "text": "x", "typed": "x" },
        { "what": "word", "id": "", "text": "", "typed": "x" },
        7,
    ], "any": true });
    let read = Understood::from(&answer).unwrap();
    assert!(read.any);
    let ids: Vec<&str> = read.parts.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["furniture", "26.1", ""]);
    assert!(!read.parts[0].out);
    assert!(read.parts[1].out);
    assert_eq!(read.parts[2].text, "xaeros minimap");
    assert_eq!(Understood::from(&json!(null)), None);
    assert_eq!(Understood::from(&json!({ "parts": [], "any": true })), None);
    let many = json!({ "parts": vec![answer["parts"][0].clone(); 500] });
    assert_eq!(Understood::from(&many).unwrap().parts.len(), MAX_UNDERSTOOD);
}

#[test]
fn only_a_shown_catalog_file_that_is_not_a_player_s_own_is_vouched_for() {
    let shown = Found {
        hash: "a".into(),
        title: Some("Sodium".into()),
        source: Some("modrinth".into()),
        ..Found::default()
    };
    assert!(shown.vouched());
    let held = Found {
        title: None,
        ..shown.clone()
    };
    assert!(!held.vouched(), "a file the catalog does not show");
    let own = Found {
        source: Some("own".into()),
        ..shown
    };
    assert!(!own.vouched(), "a player's own upload");
}

#[test]
fn a_large_packs_content_lock_is_read_back_whole() {
    let (_dir, root, iid) = instance();
    let items: Vec<LockedItem> = (0..9000u32)
        .map(|i| locked(&format!("config/some-long-folder-name/file-{i}.toml"), 1, 2))
        .collect();
    let lock = ContentLock {
        schema_version: crate::storage::document::SCHEMA_VERSION,
        items,
        pack: None,
        published: None,
        published_print: None,
        pinned: Vec::new(),
        walled: None,
        walled_for: Vec::new(),
    };
    content::save_lock(&root, iid, &lock).unwrap();
    let size = fs::metadata(root.instance_dir(iid).join("content.lock.json"))
        .unwrap()
        .len();
    assert!(
        size > crate::storage::document::MAX_DOCUMENT_BYTES,
        "{size}"
    );
    assert_eq!(content::load_lock(&root, iid).items.len(), 9000);
    let left: Vec<_> = fs::read_dir(root.instance_dir(iid))
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().contains("corrupt"))
        .collect();
    assert!(left.is_empty());
}

/// Play without the internet: the kept list at once, nobody asked, and a list
/// that is not whole is no list.
#[tokio::test]
async fn a_start_without_the_internet_takes_the_kept_harmful_list() {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    let bad: HashSet<String> = ["ba".repeat(20), "0d".repeat(20)].into();
    let long = std::time::Duration::from_secs(60);

    // As after a request that nobody answered, so the test asks nobody.
    let unanswered = || {
        let mods = Mods::new("0.1.0").unwrap();
        *mods.harmful_failed.lock().unwrap() = Some(std::time::Instant::now());
        mods
    };
    let mods = unanswered();
    let started = std::time::Instant::now();
    assert!(mods.harmful_for_launch(Some(&root), long).await.is_empty());
    // Read online by an earlier run of the launcher.
    *mods.harmful.lock().unwrap() = Some((started, Arc::new(bad.clone())));
    assert_eq!(*mods.harmful_for_launch(Some(&root), long).await, bad);
    // Written once, not by every start.
    fs::remove_file(root.harmful_mods()).unwrap();
    mods.harmful_for_launch(Some(&root), long).await;
    assert!(!root.harmful_mods().exists());
    // Until it is read anew.
    *mods.harmful.lock().unwrap() = Some((started, Arc::new(bad.clone())));
    mods.harmful_for_launch(Some(&root), long).await;

    // The next run has it from the disk.
    let mods = unanswered();
    assert_eq!(*mods.harmful_for_launch(Some(&root), long).await, bad);
    assert!(started.elapsed() < std::time::Duration::from_secs(5));

    for junk in ["junk", "../../x\n", &"A".repeat(40)] {
        fs::write(root.harmful_mods(), junk).unwrap();
        assert!(kept_harmful(&root).is_none(), "{junk}");
    }
}
