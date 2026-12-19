//! Mod versions known to break the game: the signed kind `broken-mods`, which
//! the crash service keeps from crash groups, the pack launch check and the Game test
//! once a person confirmed each entry in the owner's panel. The launcher downloads the
//! whole list and matches it against an installation's jars here, so nothing about the
//! player's mods leaves the computer for it. Without a signed list that holds, nothing
//! is known broken.
//!
//! A list with one entry out of form is refused whole, as the update service refuses
//! it: another field, an ID or version not of the form, too many of anything.

use serde_json::Value;

/// The most entries, as the update service allows.
pub const MAX_ENTRIES: usize = 2000;
/// The most versions of one entry, and of the game versions it names.
pub const MAX_VERSIONS: usize = 16;
pub const MAX_GAMES: usize = 32;
/// The longest version, in characters.
pub const MAX_VERSION_CHARS: usize = 64;
/// The loaders an entry may name.
pub const LOADERS: [&str; 4] = ["fabric", "quilt", "forge", "neoforge"];
/// What puts it right: a newer version, an older one, or turning the mod off.
pub const FIXES: [&str; 3] = ["newer", "older", "off"];

/// One mod version the game breaks with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The mod's ID, as the loader names it.
    pub id: String,
    /// The versions that break, as the mod's own jar names them.
    pub versions: Vec<String>,
    /// The game versions it breaks on; none: every one.
    pub games: Vec<String>,
    pub loader: mod_meta::Loader,
    /// `newer`, `older` or `off`.
    pub fix: String,
    /// The version that works, for `newer` and `older`.
    pub to: Option<String>,
}

/// The signed list now, or none.
pub fn current() -> Vec<Entry> {
    crate::signed_data::current(crate::signed_data::BROKEN_MODS)
        .and_then(|data| read(&data))
        .unwrap_or_default()
}

/// A version as a mod names itself: printable, without spaces.
pub(crate) fn version(text: &str) -> bool {
    (1..=MAX_VERSION_CHARS).contains(&text.chars().count())
        && text.bytes().all(|b| b.is_ascii_graphic())
}

fn texts(value: Option<&Value>, max: usize, empty: bool) -> Option<Vec<String>> {
    let list = value?.as_array()?;
    if list.len() > max || (!empty && list.is_empty()) {
        return None;
    }
    list.iter()
        .map(|v| v.as_str().filter(|s| version(s)).map(str::to_owned))
        .collect()
}

fn loader(name: &str) -> Option<mod_meta::Loader> {
    Some(match name {
        "fabric" => mod_meta::Loader::Fabric,
        "quilt" => mod_meta::Loader::Quilt,
        "forge" => mod_meta::Loader::Forge,
        "neoforge" => mod_meta::Loader::NeoForge,
        _ => return None,
    })
}

/// The entries, or `None` when any of it is out of form.
pub(crate) fn read(data: &Value) -> Option<Vec<Entry>> {
    let object = data.as_object()?;
    if object.len() != 1 {
        return None;
    }
    let list = object.get("mods")?.as_array()?;
    if list.len() > MAX_ENTRIES {
        return None;
    }
    list.iter()
        .map(|item| {
            let item = item.as_object()?;
            if item.keys().any(|k| {
                !matches!(
                    k.as_str(),
                    "id" | "versions" | "games" | "loader" | "fix" | "to"
                )
            }) {
                return None;
            }
            let id = item.get("id")?.as_str()?;
            if !super::content::mod_id(id) {
                return None;
            }
            let fix = item.get("fix")?.as_str()?;
            if !FIXES.contains(&fix) {
                return None;
            }
            let to = match item.get("to") {
                None => None,
                Some(v) => Some(v.as_str().filter(|s| version(s))?.to_owned()),
            };
            // A version to go to exactly when the fix is one.
            if to.is_some() == (fix == "off") {
                return None;
            }
            Some(Entry {
                id: id.to_owned(),
                versions: texts(item.get("versions"), MAX_VERSIONS, false)?,
                games: match item.get("games") {
                    None => Vec::new(),
                    games => texts(games, MAX_GAMES, true)?,
                },
                loader: loader(item.get("loader")?.as_str()?)?,
                fix: fix.to_owned(),
                to,
            })
        })
        .collect()
}

/// A jar of the installation that is a version the list names: its path, its own
/// version and the entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found<'a> {
    pub path: &'a str,
    pub version: &'a str,
    pub entry: &'a Entry,
}

/// The turned-on jars that are a broken version for this game and loader. A mod
/// carried inside another jar is the other mod's business and is left out.
pub fn find<'a>(
    entries: &'a [Entry],
    setup: &mod_meta::Setup<'_>,
    local: &'a [super::content::LocalJar],
) -> Vec<Found<'a>> {
    let mut out = Vec::new();
    if entries.is_empty() {
        return out;
    }
    for jar in local
        .iter()
        .filter(|j| !j.path.ends_with(super::content::DISABLED))
    {
        let Some(manifest) = mod_meta::for_loader(&jar.manifests, setup.loader, setup.game) else {
            continue;
        };
        for provided in manifest.mods.iter().filter(|p| !p.nested) {
            let Some(version) = provided.version.as_deref() else {
                continue;
            };
            if let Some(entry) = entries.iter().find(|e| {
                e.id == provided.id
                    && e.loader == setup.loader
                    && (e.games.is_empty() || e.games.iter().any(|g| g == setup.game))
                    && e.versions.iter().any(|v| v == version)
            }) {
                out.push(Found {
                    path: &jar.path,
                    version,
                    entry,
                });
            }
        }
    }
    out
}

/// The versions the catalog's version must be for the fix, in the loader's own words:
/// the working one or newer, or exactly the working one.
pub fn wanted(entry: &Entry) -> Option<Vec<String>> {
    let to = entry.to.as_deref()?;
    let maven = entry.loader.maven();
    Some(vec![match (entry.fix.as_str(), maven) {
        ("newer", false) => format!(">={to}"),
        ("newer", true) => format!("[{to},)"),
        ("older", false) => format!("={to}"),
        ("older", true) => format!("[{to}]"),
        _ => return None,
    }])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn one(item: Value) -> Option<Vec<Entry>> {
        read(&json!({ "mods": [item] }))
    }

    #[test]
    fn reads_an_entry() {
        let got = one(json!({
            "id": "sodium", "versions": ["0.6.2"], "games": ["1.21.1"],
            "loader": "fabric", "fix": "newer", "to": "0.6.3"
        }))
        .unwrap();
        assert_eq!(got[0].id, "sodium");
        assert_eq!(got[0].to.as_deref(), Some("0.6.3"));
        assert_eq!(wanted(&got[0]).unwrap(), vec![">=0.6.3".to_owned()]);
    }

    #[test]
    fn empty_list_is_fine() {
        assert_eq!(read(&json!({ "mods": [] })), Some(Vec::new()));
    }

    #[test]
    fn refuses_junk() {
        let good = json!({"id": "a", "versions": ["1"], "loader": "forge", "fix": "off"});
        assert!(one(good.clone()).is_some());
        for bad in [
            json!({"id": "A b", "versions": ["1"], "loader": "forge", "fix": "off"}),
            json!({"id": "a", "versions": [], "loader": "forge", "fix": "off"}),
            json!({"id": "a", "versions": ["1 2"], "loader": "forge", "fix": "off"}),
            json!({"id": "a", "versions": ["1"], "loader": "rift", "fix": "off"}),
            json!({"id": "a", "versions": ["1"], "loader": "forge", "fix": "delete"}),
            json!({"id": "a", "versions": ["1"], "loader": "forge", "fix": "off", "to": "2"}),
            json!({"id": "a", "versions": ["1"], "loader": "forge", "fix": "newer"}),
            json!({"id": "a", "versions": ["1"], "loader": "forge", "fix": "off", "note": "x"}),
            json!({"id": "a", "versions": ["1"], "loader": "forge", "fix": "off", "games": "1.21"}),
            json!("a"),
        ] {
            assert!(one(bad).is_none());
        }
        assert!(read(&json!({ "mods": [], "more": 1 })).is_none());
        let many: Vec<Value> = (0..=MAX_ENTRIES).map(|_| good.clone()).collect();
        assert!(read(&json!({ "mods": many })).is_none());
    }

    #[test]
    fn older_on_forge_is_exact() {
        let got = one(json!({
            "id": "create", "versions": ["6.0.1"], "loader": "neoforge", "fix": "older", "to": "6.0.0"
        }))
        .unwrap();
        assert_eq!(wanted(&got[0]).unwrap(), vec!["[6.0.0]".to_owned()]);
        let off =
            one(json!({"id": "a", "versions": ["1"], "loader": "fabric", "fix": "off"})).unwrap();
        assert!(wanted(&off[0]).is_none());
    }
}
