//! Resource packs turned on in an installation's `options.txt`: an add-on the
//! launcher installed with the base pack it lies on goes in on top of it, so the
//! player has nothing to switch on or order in the game.

use std::io;

use crate::storage::paths::{DataRoot, InstanceId};

use super::options::Lines;

const KEY: &str = "resourcePacks";
/// The most packs a list keeps; a longer one is left as it is.
const MAX_PACKS: usize = 256;
/// The data version of 1.13, whose list names a folder's pack `file/<name>`; older
/// games name it by its file alone.
const FILE_PREFIX_FROM: u32 = 1519;

/// `text` (the file, `None` when there is none yet) with `names` turned on: taken
/// out of the list where they were and put on top of it, the first lowest. `data`
/// is the game's data version, for a new file. `None` when nothing is to be written.
pub fn turned_on(text: Option<&str>, data: Option<u32>, names: &[String]) -> Option<String> {
    if names.is_empty()
        || names.len() > MAX_PACKS
        || !names
            .iter()
            .all(|n| crate::mods::content::plain_name(n) && n.ends_with(".zip"))
    {
        return None;
    }
    let (mut lines, list, data) = match text {
        Some(text) => {
            let lines = Lines::parse(text);
            let list = match lines.get(KEY) {
                Some(value) => serde_json::from_str::<Vec<String>>(value)
                    .ok()
                    .filter(|l| l.len() <= MAX_PACKS)?,
                None => Vec::new(),
            };
            let data = lines.data_version();
            (lines, list, data)
        }
        None => {
            let data = data?;
            let mut lines = Lines::empty();
            if data > 0 {
                lines.set_data_version(data);
            }
            (lines, Vec::new(), data)
        }
    };
    let prefixed = data >= FILE_PREFIX_FROM || list.iter().any(|p| p == "vanilla");
    let entry = |name: &String| {
        if prefixed {
            format!("file/{name}")
        } else {
            name.clone()
        }
    };
    let wanted: Vec<String> = names.iter().map(entry).collect();
    let mut packs: Vec<String> = list
        .iter()
        .filter(|p| !wanted.contains(p))
        .cloned()
        .collect();
    if prefixed && !packs.iter().any(|p| p == "vanilla") {
        packs.insert(0, "vanilla".to_owned());
    }
    packs.extend(wanted);
    if text.is_some() && packs == list {
        return None;
    }
    lines.set(KEY, &serde_json::to_string(&packs).ok()?);
    Some(lines.text())
}

/// Turns `names` (files in `resourcepacks/`) on in the installation's
/// `options.txt`, the first lowest; a file not there is left out. `data` is the
/// game's data version, without which no new file is made. Whether it was written.
pub fn turn_on(
    root: &DataRoot,
    id: InstanceId,
    data: Option<u32>,
    names: &[String],
) -> io::Result<bool> {
    let _one = crate::sync::lock(&super::KEPT);
    let game = root.game_dir(id);
    let there: Vec<String> = names
        .iter()
        .filter(|n| {
            crate::mods::content::content_path(&game, &format!("resourcepacks/{n}"))
                .is_ok_and(|p| p.is_file())
        })
        .cloned()
        .collect();
    if there.len() != names.len() {
        return Ok(false);
    }
    let text = super::read_options(&game)?;
    let Some(out) = turned_on(text.as_deref(), data, &there) else {
        return Ok(false);
    };
    crate::storage::atomic::write(&game.join(super::OPTIONS), out.as_bytes())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn the_base_goes_under_the_add_on_on_top_of_the_rest() {
        let text = "version:4189\nfov:0.0\nresourcePacks:[\"vanilla\",\"fabric\",\"file/golden-alpha.zip\",\"file/other.zip\"]\nlang:en_us\n";
        let out = turned_on(
            Some(text),
            None,
            &names(&["golden-base.zip", "golden-alpha.zip"]),
        )
        .unwrap();
        assert_eq!(
            out,
            "version:4189\nfov:0.0\nresourcePacks:[\"vanilla\",\"fabric\",\"file/other.zip\",\"file/golden-base.zip\",\"file/golden-alpha.zip\"]\nlang:en_us\n"
        );
        // Already so: nothing to write.
        assert_eq!(
            turned_on(
                Some(&out),
                None,
                &names(&["golden-base.zip", "golden-alpha.zip"])
            ),
            None
        );
    }

    #[test]
    fn a_new_file_carries_the_game_s_data_version() {
        let out = turned_on(None, Some(4189), &names(&["b.zip", "a.zip"])).unwrap();
        let end = if cfg!(windows) { "\r\n" } else { "\n" };
        assert_eq!(
            out,
            format!(
                "version:4189{end}resourcePacks:[\"vanilla\",\"file/b.zip\",\"file/a.zip\"]{end}"
            )
        );
        // An unknown game: no file is made.
        assert_eq!(turned_on(None, None, &names(&["a.zip"])), None);
    }

    #[test]
    fn games_before_1_13_name_packs_by_file() {
        let text = "version:1343\nresourcePacks:[\"x.zip\"]\n";
        let out = turned_on(Some(text), None, &names(&["b.zip", "a.zip"])).unwrap();
        assert_eq!(
            out,
            "version:1343\nresourcePacks:[\"x.zip\",\"b.zip\",\"a.zip\"]\n"
        );
        let out = turned_on(None, Some(0), &names(&["a.zip"])).unwrap();
        assert!(out.starts_with("resourcePacks:[\"a.zip\"]"), "{out}");
    }

    #[test]
    fn junk_is_left_as_it_is() {
        let text = "resourcePacks:not json\n";
        assert_eq!(turned_on(Some(text), None, &names(&["a.zip"])), None);
        let long = format!(
            "resourcePacks:{}\n",
            serde_json::to_string(&vec!["p"; MAX_PACKS + 1]).unwrap()
        );
        assert_eq!(turned_on(Some(&long), None, &names(&["a.zip"])), None);
        for bad in ["../a.zip", "a/b.zip", "a.jar", ""] {
            assert_eq!(turned_on(Some("x:1\n"), Some(4189), &names(&[bad])), None);
        }
        assert_eq!(turned_on(Some("x:1\n"), Some(4189), &[]), None);
    }
}
