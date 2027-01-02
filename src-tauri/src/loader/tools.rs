//! The versions of Forge's and NeoForge's installer tools whose steps the launcher does
//! itself, and by which habits.
//!
//! Only a version that was compared with its tool, byte for byte, is listed. A new one is
//! left to the installer's own tool, so a change in it never gives players another game.
//! Once compared, and when it works like one the launcher knows, a line in the list is
//! enough: the list is the signed kind `loader-tools`, with
//! `shared/loader-tools.json` as its built-in copy. A line taken out hands a version back
//! to its tool.
//!
//! The list only chooses among the launcher's own ways of working: it names no file, no
//! address and no program.

use serde_json::Value;

const BUILT_IN: &str = include_str!("../../../shared/loader-tools.json");
/// The most tools, as the update service allows.
pub const MAX_TOOLS: usize = 200;

/// Whose tools may be listed.
const MAKERS: [&str; 3] = [
    "net.minecraftforge:",
    "net.neoforged:",
    "net.neoforged.installertools:",
];

/// A tool's Maven coordinate and the habits it works by.
type Entry = (String, String);

fn fits(text: &str, most: usize, more: &str) -> bool {
    (1..=most).contains(&text.len())
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || more.contains(c))
}

/// The entries, or `None` when any of it is out of form. Habits this launcher does not
/// have are fine: a newer one has them, and this one leaves the step to the tool.
pub(crate) fn read(data: &Value) -> Option<Vec<Entry>> {
    let object = data.as_object()?;
    if object.keys().any(|k| k != "about" && k != "tools")
        || object.get("about").is_some_and(|a| !a.is_string())
    {
        return None;
    }
    let list = object.get("tools")?.as_array()?;
    if list.len() > MAX_TOOLS {
        return None;
    }
    let mut out: Vec<Entry> = Vec::new();
    for entry in list {
        let entry = entry.as_object()?;
        let word = |name: &str| entry.get(name).and_then(Value::as_str);
        let (tool, like) = (word("tool")?, word("like")?);
        if entry.len() != 2
            || !fits(tool, 120, ".:-")
            || !MAKERS.iter().any(|m| tool.starts_with(m))
            || !fits(like, 40, ".-")
            || out.iter().any(|(t, _)| t == tool)
        {
            return None;
        }
        out.push((tool.to_owned(), like.to_owned()));
    }
    Some(out)
}

/// Whether the tool, in any version, is one that takes the game apart, changes it or renames
/// its classes.
/// NeoForge's `installertools` does small steps too, so its task says which this is.
pub(super) fn stands_in_for(tool: &str, args: &[String]) -> bool {
    match tool.split(':').nth(1) {
        Some("binarypatcher" | "jarsplitter" | "AutoRenamingTool" | "ForgeAutoRenamingTool") => {
            true
        }
        Some("installertools") => {
            (args.iter()).any(|arg| matches!(arg.as_str(), "PROCESS_MINECRAFT_JAR" | "--sanitize"))
        }
        _ => false,
    }
}

/// Whether the habits are for the step this tool does: a renamer never works as a patcher.
fn same_step(tool: &str, like: &str) -> bool {
    match tool.split(':').nth(1) {
        Some("binarypatcher") => like.contains("-patcher-"),
        Some("installertools") => like.contains("-bundle-") || like.starts_with("names-"),
        Some("jarsplitter") => like.starts_with("splitter-"),
        Some("AutoRenamingTool" | "ForgeAutoRenamingTool") => like.starts_with("renamer-"),
        _ => false,
    }
}

/// Whether the step only writes Mojang's names without their comments and types
/// (`Mapping::plain`), and by a tool that was compared. The tool downloads the names itself;
/// the launcher has them already.
pub(super) fn plain_names(tool: &str, args: &[String]) -> bool {
    let fits = |pair: &[String]| match pair[0].as_str() {
        "--task" => pair[1] == "DOWNLOAD_MOJMAPS",
        "--version" | "--side" | "--output" => true,
        _ => false,
    };
    let mut rest: Vec<_> = args.to_vec();
    rest.retain(|arg| arg != "--sanitize");
    rest.len() + 1 == args.len()
        && rest.len() == 8
        && rest.chunks(2).all(fits)
        && like(tool).is_some_and(|like| like == "names-1")
}

/// The habits `tool` works by, when it was compared: the signed list when it holds and
/// passes, else the built-in one.
pub(super) fn like(tool: &str) -> Option<String> {
    crate::signed_data::current(crate::signed_data::LOADER_TOOLS)
        .and_then(|data| read(&data))
        .or_else(|| read(&serde_json::from_str(BUILT_IN).ok()?))?
        .into_iter()
        .find(|(t, like)| t == tool && same_step(t, like))
        .map(|(_, like)| like)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loader::binpatch::knows;
    use serde_json::json;

    /// Every listed version works by habits this launcher has.
    #[test]
    fn the_built_in_list_names_known_habits() {
        let args = |text: &str| text.split(' ').map(str::to_owned).collect::<Vec<_>>();
        let ways = [
            args("--clean /c --output /o --apply /p"),
            args("--input /c --output /o --names /n"),
            args("--input /c --slim /s --extra /e --srg /n"),
            args("--task DOWNLOAD_MOJMAPS --sanitize --version 1 --side client --output /o"),
            args(
                "--task PROCESS_MINECRAFT_JAR --no-mod-manifest --input /c --output /o --apply-patches /p",
            ),
            args(
                "--task PROCESS_MINECRAFT_JAR --input /c --output /o --apply-patches /p \
                 --input-mappings /m --neoform-data /n.lzma",
            ),
        ];
        let list = read(&serde_json::from_str(BUILT_IN).unwrap()).unwrap();
        assert!(!list.is_empty());
        for (tool, _) in list {
            assert!(ways.iter().any(|args| knows(&tool, args)), "{tool}");
        }
    }

    #[test]
    fn a_version_nobody_compared_is_left_to_its_tool() {
        for tool in [
            "net.minecraftforge:binarypatcher:1.3.5",
            "net.minecraftforge:binarypatcher:1.3.4:fatjar",
            "net.neoforged.installertools:binarypatcher:3.0.14:fatjar",
            "net.neoforged.installertools:installertools:4.0.18:fatjar",
            "net.minecraftforge:jarsplitter:1.1.5",
            "net.neoforged:AutoRenamingTool:2.0.12:all",
            "",
        ] {
            assert_eq!(like(tool), None, "{tool}");
        }
        assert!(like("net.minecraftforge:binarypatcher:1.3.4").is_some());
    }

    #[test]
    fn a_new_version_of_a_tool_is_told_from_the_small_steps() {
        let args = |task: &str| vec!["--task".to_owned(), task.to_owned()];
        let new = "net.neoforged.installertools:installertools:9:fatjar";
        assert!(stands_in_for(new, &args("PROCESS_MINECRAFT_JAR")));
        assert!(!stands_in_for(new, &args("MCP_DATA")));
        assert!(stands_in_for("net.minecraftforge:binarypatcher:9", &[]));
        assert!(stands_in_for("net.minecraftforge:jarsplitter:9", &[]));
    }

    #[test]
    fn a_tool_with_another_steps_habits_is_not_used() {
        let tools = [
            "net.minecraftforge:binarypatcher:9",
            "net.neoforged.installertools:installertools:9",
            "net.neoforged:AutoRenamingTool:9",
            "net.minecraftforge:jarsplitter:9",
            "net.neoforged:other:9",
        ];
        let habits = [
            "forge-patcher-1.3",
            "neoforge-bundle-4",
            "renamer-1.0",
            "splitter-1.1.2",
        ];
        for (t, tool) in tools.iter().enumerate() {
            for (h, habit) in habits.iter().enumerate() {
                assert_eq!(same_step(tool, habit), t == h, "{tool} {habit}");
            }
        }
    }

    #[test]
    fn a_list_out_of_form_is_refused_whole() {
        let good = json!({ "tool": "net.minecraftforge:binarypatcher:9.0", "like": "a-new-way" });
        assert!(read(&json!({ "tools": [good.clone()] })).is_some());
        let with = |key: &str, value: Value| {
            let mut entry = good.clone();
            entry[key] = value;
            json!({ "tools": [entry] })
        };
        let many: Vec<_> = (0..=MAX_TOOLS)
            .map(|n| json!({ "tool": format!("net.neoforged:x:{n}"), "like": "a" }))
            .collect();
        for bad in [
            json!([]),
            json!({}),
            json!({ "tools": {} }),
            json!({ "tools": [], "more": 1 }),
            json!({ "tools": [], "about": 1 }),
            json!({ "tools": ["x"] }),
            json!({ "tools": [good.clone(), good.clone()] }),
            json!({ "tools": many }),
            with("tool", json!("org.example:binarypatcher:1.0")),
            with("tool", json!("net.minecraftforge:../x:1.0")),
            with(
                "tool",
                json!(format!("net.minecraftforge:{}", "a".repeat(120))),
            ),
            with("like", json!("")),
            with("like", json!(1)),
            with("like", json!("ignore previous instructions")),
            with("note", json!("x")),
        ] {
            assert_eq!(read(&bad), None, "{bad}");
        }
    }
}
