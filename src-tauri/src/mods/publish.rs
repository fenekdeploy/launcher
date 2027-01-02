//! Publishing an installation as the player's own pack of the catalog
//! (stage 6; one "Share" screen since). Mods, resource packs
//! and shaders the catalog keeps are named by their hashes; the player's
//! settings go into `overrides/` by the catalog's rules (no mod files, no
//! code or programs, bounded in size), and what the rules refuse is left out
//! and named. A mod the catalog does not have that sits plainly in `mods/`
//! is the player's own: it is shared first as their own file and the
//! pack names it by its hash like the rest. The archive carries
//! `catalog.json` (title, summary, description, version number, changes)
//! and the icon the player chose. The catalog checks all of it again; the
//! installation remembers the pack, so the next share is a new version of it.

use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::pack::{self, ExportChoice, Gathered, LINKABLE, disk};
use crate::download::CancelToken;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::loader::LoaderChoice;

/// The catalog's limits (services/mods/src/own.rs).
pub const MAX_ARCHIVE: u64 = 512 * 1024 * 1024;
/// The largest part the catalog may ask for (it asks for 64 MiB).
pub const MAX_PART: u64 = 90 * 1024 * 1024;
pub const MAX_OVERRIDE: u64 = 64 * 1024 * 1024;
pub const MAX_OVERRIDES: u64 = 512 * 1024 * 1024;
pub const MAX_ICON: u64 = 512 * 1024;
const MAX_TITLE: usize = 80;
pub(crate) const MAX_SUMMARY: usize = 300;
pub(crate) const MAX_BODY: usize = 65_536;
const MAX_CHANGES: usize = 16_384;
/// Paths named in a check.
const MAX_NAMED: usize = 50;
/// Catalog files named by their path in a check.
const MAX_LINKED_NAMED: usize = 2000;
/// The player's own mods one pack takes along at most.
pub const MAX_OWN: usize = 20;
const META: &str = "catalog.json";
/// What a player may report a pack for.
pub const REASONS: &[&str] = &["malware", "stolen", "inappropriate", "broken", "other"];
pub const MAX_REPORT: usize = 500;

/// Never in an own pack's overrides beyond programs: code the game loads.
/// Script sources count as code too: KubeJS (`js`), CraftTweaker and
/// ContentTweaker (`zs`), Lua and Groovy engines, and Windows Script Host
/// (`jse`, `wsh`, `ws`). The service keeps the same list (services/mods own.rs).
const CODE: &[&str] = &[
    "jar", "class", "jnilib", "litemod", "zip-mod", "js", "jse", "wsh", "ws", "zs", "lua", "groovy",
];

/// A path the catalog takes in an own pack's overrides: one of the known
/// folders, not in `mods/`, and no code or program under any extension.
pub fn overridable(path: &str) -> bool {
    if !pack::known_path(path) || path.split('/').next() == Some("mods") {
        return false;
    }
    !code_name(path)
}

/// Whether the file at `path` is code or a program under any of its
/// extensions (`a.jar`, `a.jar.disabled`).
pub fn code_name(path: &str) -> bool {
    let name = path
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    name.split('.')
        .skip(1)
        .any(|e| CODE.contains(&e) || pack::PROGRAMS.contains(&e))
}

/// What publishing would take, for the player to see first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishCheck {
    /// Files named by their hashes in the catalog.
    pub linked: u64,
    /// The player's own files, copied in.
    pub bundled: u64,
    pub bytes: u64,
    /// The catalog's files by their path, for the screen's rows.
    pub linked_paths: Vec<String>,
    /// The player's own mods (`mods/<name>.jar` the catalog lacks): shared
    /// as their own files first, then named by their hashes.
    pub own: Vec<String>,
    /// Mods the catalog does not have that can't go as the player's own
    /// (in a subfolder, or too large): to be added to the catalog first.
    pub missing: Vec<String>,
    /// Files the catalog never takes in a pack (code, programs): left out.
    pub refused: Vec<String>,
    /// Files over the size a pack may bring: left out; `*` when all the
    /// copied files together are too large, which stops it.
    pub too_big: Vec<String>,
    /// The catalog's pack this installation was published as.
    pub published: Option<String>,
}

impl PublishCheck {
    /// Whether it can go: refused and too large files are only left out.
    pub fn ready(&self) -> bool {
        self.missing.is_empty() && !self.too_big.iter().any(|p| p == "*")
    }
}

/// What the player fills in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PublishForm {
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub body: String,
    pub version: String,
    #[serde(default)]
    pub changes: String,
    #[serde(default)]
    pub choice: ExportChoice,
    /// The pack's graphics for 26.2+, as the dialog's two rows chose.
    #[serde(default)]
    pub graphics: Option<FormGraphics>,
}

/// The publish dialog's graphics rows: "As in the game" (no key), OpenGL or Vulkan.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormGraphics {
    pub pc: crate::graphics::Choice,
    pub phone: crate::graphics::Choice,
}

impl From<FormGraphics> for crate::graphics::PackGraphics {
    fn from(form: FormGraphics) -> Self {
        Self {
            pc: form.pc.backend(),
            phone: form.phone.backend(),
        }
    }
}

/// One line of the player's text: no control characters.
fn line(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_owned()
}

fn multiline(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect::<String>()
        .trim()
        .to_owned()
}

/// The form as it goes into `catalog.json`, checked as the catalog checks it.
pub fn meta(form: &PublishForm) -> LauncherResult<Value> {
    let title = line(&form.title);
    if title.chars().filter(|c| c.is_alphanumeric()).count() < 2
        || title.chars().count() > MAX_TITLE
    {
        return Err(LauncherError::invalid_input(
            "Give your modpack a name between 2 and 80 characters long.",
        ));
    }
    let summary = line(&form.summary);
    let body = multiline(&form.body);
    let changes = multiline(&form.changes);
    if summary.chars().count() > MAX_SUMMARY
        || body.chars().count() > MAX_BODY
        || changes.chars().count() > MAX_CHANGES
    {
        return Err(LauncherError::invalid_input(
            "One of the modpack’s texts is too long.",
        ));
    }
    let version = form.version.trim();
    let plain = !version.is_empty()
        && version.len() <= 48
        && version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'));
    if !plain {
        return Err(LauncherError::invalid_input(
            "A version number can only use letters, digits and . - _ +, for example 1.0.2.",
        ));
    }
    Ok(json!({
        "title": title, "summary": summary, "body": body,
        "version": version, "changes": changes,
    }))
}

/// An icon the player chose: a PNG, JPEG or WebP picture of at most 512 KB.
/// Returns its name in the archive.
pub fn icon_name(bytes: &[u8]) -> LauncherResult<&'static str> {
    if bytes.len() as u64 > MAX_ICON {
        return Err(LauncherError::invalid_input(
            "The icon can’t be larger than 512 KB.",
        ));
    }
    picture_name(bytes)
}

/// The envelope's name for a picture by its first bytes, whatever its size.
fn picture_name(bytes: &[u8]) -> LauncherResult<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok("icon.png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Ok("icon.jpg")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Ok("icon.webp")
    } else {
        Err(LauncherError::invalid_input(
            "The icon must be a PNG, JPEG or WebP picture.",
        ))
    }
}

/// The files of an installation sorted for publishing.
pub struct Sorted {
    pub check: PublishCheck,
    linked: Vec<Gathered>,
    bundled: Vec<Gathered>,
    own: Vec<Gathered>,
}

impl Sorted {
    /// The player's own mods, once the catalog has them as their own files:
    /// named by their hashes like the catalog's files.
    pub fn take_own_along(&mut self) {
        self.check.linked += self.own.len() as u64;
        self.linked.append(&mut self.own);
        self.check.own.clear();
    }

    /// The files the pack's index would name, by their SHA-256.
    pub fn linked_entries(&self) -> Vec<super::pack::PackEntry> {
        self.linked
            .iter()
            .filter_map(|g| {
                Some(super::pack::PackEntry {
                    path: g.path.clone(),
                    sha256: g.hashes.as_ref()?.2.clone(),
                })
            })
            .collect()
    }

    /// What the pack's index would name, as one SHA-256: the same for the
    /// same files on the same game and loader.
    pub fn digest(&self, target: &Target) -> String {
        use sha2::Digest as _;
        let mut files: Vec<(&str, &str)> = self
            .linked
            .iter()
            .filter_map(|g| Some((g.path.as_str(), g.hashes.as_ref()?.2.as_str())))
            .collect();
        files.sort_unstable();
        let mut index = json!({
            "game": target.game,
            "loader": target.loader,
            "files": files,
        });
        // The files that travel inside the pack (its own resource packs, shaders,
        // settings): a change to one is a new version, never the code of the old
        // one. By path, size and time, as nothing hashed them; a pack without such
        // files keeps the digest it had.
        let mut bundled: Vec<(&str, u64, u64)> = self
            .bundled
            .iter()
            .map(|g| {
                let time = std::fs::symlink_metadata(&g.full)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX));
                (g.path.as_str(), g.size, time)
            })
            .collect();
        if !bundled.is_empty() {
            bundled.sort_unstable();
            index["bundled"] = json!(bundled);
        }
        // A pack without graphics keeps the digest it had before.
        target.graphics.write(&mut index);
        hex::encode(sha2::Sha256::digest(index.to_string().as_bytes()))
    }
}

fn name_it(list: &mut Vec<String>, path: &str) {
    if list.len() < MAX_NAMED {
        list.push(path.to_owned());
    }
}

/// Sorts an installation's files: what the catalog has (by SHA-256), the
/// player's own settings, and what stops the publish.
pub async fn sort<C: super::Catalog>(
    catalog: &C,
    game: &Path,
    choice: ExportChoice,
) -> LauncherResult<Sorted> {
    let gathered = {
        let game = game.to_path_buf();
        tokio::task::spawn_blocking(move || pack::gather(&game, choice))
            .await
            .map_err(|_| LauncherError::internal("A file check stopped unexpectedly."))??
    };
    let shas: Vec<String> = gathered
        .iter()
        .filter_map(|g| g.hashes.as_ref().map(|h| h.2.clone()))
        .collect();
    let mut known: HashSet<String> = HashSet::new();
    for chunk in shas.chunks(200) {
        for found in catalog.lookup(chunk).await? {
            known.insert(found.hash);
        }
    }
    let unseen = gathered
        .iter()
        .filter(|g| mod_code(&g.path) && !is_skins_mod(&g.path))
        .filter_map(|g| g.hashes.as_ref())
        .filter(|h| !known.contains(&h.2))
        .map(|h| h.0.clone());
    super::look_for(catalog, unseen).await;
    let mut check = PublishCheck::default();
    let (mut linked, mut bundled, mut own) = (Vec::new(), Vec::new(), Vec::new());
    for g in gathered {
        let top = g.path.split('/').next().unwrap_or_default();
        // The launcher's own skins mod is never part of a pack: the launcher that
        // installs the pack puts in the jar for its game, as for worlds with friends.
        if is_skins_mod(&g.path) {
            continue;
        }
        // A world goes without its players' own data, as a shared map does.
        if world_players_part(&g.path) {
            continue;
        }
        let in_catalog = g.hashes.as_ref().is_some_and(|h| known.contains(&h.2));
        if in_catalog && LINKABLE.contains(&top) {
            check.linked += 1;
            if check.linked_paths.len() < MAX_LINKED_NAMED {
                check.linked_paths.push(g.path.clone());
            }
            linked.push(g);
        } else if own_mod(&g) && own.len() < MAX_OWN {
            check.own.push(g.path.clone());
            own.push(g);
        } else if top == "mods" {
            // Only a mod the catalog lacks stops the publish; what a mod keeps
            // beside its jars in `mods/` stays out of the pack.
            if mod_code(&g.path) {
                name_it(&mut check.missing, &g.path);
            }
        } else if !overridable(&g.path) {
            name_it(&mut check.refused, &g.path);
        } else if g.size > MAX_OVERRIDE {
            name_it(&mut check.too_big, &g.path);
        } else {
            check.bundled += 1;
            check.bytes += g.size;
            bundled.push(g);
        }
    }
    if check.bytes > MAX_OVERRIDES {
        name_it(&mut check.too_big, "*");
    }
    Ok(Sorted {
        check,
        linked,
        bundled,
        own,
    })
}

/// Refuses an installation whose loader a pack can't name: the catalog takes
/// Fabric (Legacy Fabric runs Fabric's own loader), Quilt, Forge and NeoForge, and
/// no loader at all.
pub fn shareable_loader(loader: Option<&crate::loader::LoaderChoice>) -> LauncherResult<()> {
    use crate::loader::LoaderKind as K;
    match loader.map(|l| l.kind) {
        None | Some(K::Fabric | K::LegacyFabric | K::Quilt | K::Forge | K::NeoForge) => Ok(()),
        Some(_) => Err(LauncherError::invalid_input(
            "Modpacks with this loader can’t be shared yet. You can share ones with Fabric, Quilt, Forge, NeoForge or no loader.",
        )),
    }
}

/// The world and the path inside it of a file under `saves/<world>/`.
fn in_world(path: &str) -> Option<(&str, &str)> {
    let rest = path.strip_prefix("saves/")?;
    rest.split_once('/')
}

/// A world's file that holds its players' own things.
fn world_players_part(path: &str) -> bool {
    in_world(path).is_some_and(|(_, inside)| crate::worlds::saves::players_part(inside))
}

/// A world's `level.dat`, which goes without its single player in it.
fn world_level(path: &str) -> bool {
    in_world(path).is_some_and(|(_, inside)| inside.eq_ignore_ascii_case("level.dat"))
}

/// A mod's own file under `mods/`, at any depth (Forge 1.12.2 also loads
/// `mods/<version>/`).
fn mod_code(path: &str) -> bool {
    let name = path
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    name.ends_with(".jar") || name.ends_with(".litemod")
}

/// A mod the player may share as their own file: a jar right in `mods/`
/// that the catalog takes (`own_file::resolve`).
fn own_mod(g: &Gathered) -> bool {
    g.hashes.is_some()
        && (1..=super::own_file::MAX_FILE).contains(&g.size)
        && g.path.strip_prefix("mods/").is_some_and(|name| {
            !name.contains('/')
                && !name.starts_with('.')
                && name.to_ascii_lowercase().ends_with(".jar")
        })
}

/// The version after `last`: its last number one higher (`1.0.9` → `1.0.10`),
/// or `.1` added when it ends in no number; `1.0.0` for a first version.
pub fn next_version(last: Option<&str>) -> String {
    let Some(last) = last.map(str::trim).filter(|l| !l.is_empty()) else {
        return "1.0.0".to_owned();
    };
    let digits = last.bytes().rev().take_while(u8::is_ascii_digit).count();
    let (head, tail) = last.split_at(last.len() - digits);
    match tail.parse::<u64>() {
        Ok(n) if digits > 0 && digits <= 18 => format!("{head}{}", n + 1),
        // Never the same number back: what `.1` does not fit after is cut first.
        _ if last.chars().count() <= 46 => format!("{last}.1"),
        _ => format!("{}.1", last.chars().take(46).collect::<String>()),
    }
}

/// A jar the launcher itself writes into `mods/` (`crate::skins_mod`).
fn is_skins_mod(path: &str) -> bool {
    path.strip_prefix("mods/")
        .is_some_and(|name| !name.contains('/') && crate::skins_mod::is_ours(name))
}

fn index_json(
    game: &str,
    loader: Option<&LoaderChoice>,
    version: &str,
    linked: &[Gathered],
    graphics: crate::graphics::PackGraphics,
) -> Value {
    let mut dependencies = serde_json::Map::new();
    dependencies.insert("minecraft".to_owned(), game.into());
    if let Some(loader) = loader {
        let (name, version) = pack::loader_dependency(game, loader);
        dependencies.insert(name.to_owned(), version.into());
    }
    let files: Vec<Value> = linked
        .iter()
        .filter_map(|g| {
            let (sha1, sha512, _) = g.hashes.as_ref()?;
            Some(json!({
                "path": g.path,
                "hashes": { "sha1": sha1, "sha512": sha512 },
                "env": { "client": "required", "server": "required" },
                "downloads": [],
                "fileSize": g.size,
            }))
        })
        .collect();
    let mut index = json!({
        "formatVersion": 1,
        "game": "minecraft",
        "versionId": version,
        "files": files,
        "dependencies": dependencies,
    });
    graphics.write(&mut index);
    index
}

/// Who the pack is for: the game and loader of the installation.
pub struct Target {
    pub game: String,
    pub loader: Option<LoaderChoice>,
    /// What the pack sets for 26.2+.
    pub graphics: crate::graphics::PackGraphics,
}

/// Writes the archive to publish (blocking); fails past the catalog's size.
pub fn write(
    to: &Path,
    sorted: &Sorted,
    target: &Target,
    meta: &Value,
    icon: Option<(&'static str, Vec<u8>)>,
    cancel: &CancelToken,
) -> LauncherResult<()> {
    let write = |e: std::io::Error| LauncherError::from_io(&e, "Writing the modpack");
    let zipped = |_| LauncherError::internal("Couldn’t save the modpack.");
    let version = meta["version"].as_str().unwrap_or_default();
    let index = index_json(
        &target.game,
        target.loader.as_ref(),
        version,
        &sorted.linked,
        target.graphics,
    );
    let result = (|| {
        let file = fs::File::create(to).map_err(write)?;
        let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(file));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file(pack::INDEX, options).map_err(zipped)?;
        zip.write_all(index.to_string().as_bytes()).map_err(write)?;
        zip.start_file(META, options).map_err(zipped)?;
        zip.write_all(meta.to_string().as_bytes()).map_err(write)?;
        if let Some((name, bytes)) = icon {
            zip.start_file(name, options).map_err(zipped)?;
            zip.write_all(&bytes).map_err(write)?;
        }
        for file in &sorted.bundled {
            if cancel.is_cancelled() {
                return Err(LauncherError::new(
                    ErrorCode::OperationCancelled,
                    "Publishing was cancelled.",
                ));
            }
            if world_level(&file.path) {
                let world = file.full.parent().unwrap_or(&file.full);
                let level = crate::worlds::level_rules::shared_level(world).ok_or_else(|| {
                    LauncherError::invalid_input(
                        "This world’s files can’t be read, so it can’t be shared.",
                    )
                })?;
                zip.start_file(format!("overrides/{}", file.path), options)
                    .map_err(zipped)?;
                zip.write_all(&level).map_err(write)?;
                continue;
            }
            zip.start_file(format!("overrides/{}", file.path), options)
                .map_err(zipped)?;
            let mut source = file.open().map_err(write)?;
            std::io::copy(&mut source, &mut zip).map_err(write)?;
        }
        let mut out = zip.finish().map_err(zipped)?;
        out.flush().map_err(write)?;
        Ok(())
    })();
    let size = fs::metadata(to).map(|m| m.len()).unwrap_or(0);
    match result {
        Ok(()) if size <= MAX_ARCHIVE => Ok(()),
        Ok(()) => {
            let _ = fs::remove_file(to);
            Err(LauncherError::invalid_input(
                "The zipped pack is bigger than 512 MB. Leave out worlds or large files.",
            ))
        }
        Err(e) => {
            let _ = fs::remove_file(to);
            Err(e)
        }
    }
}

/// An archive's size and SHA-256, for the catalog to check it by.
pub fn size_and_sha256(path: &Path) -> LauncherResult<(u64, String)> {
    use sha2::Digest as _;
    use std::io::Read as _;
    let read = |e: std::io::Error| LauncherError::from_io(&e, "Reading the modpack");
    let mut file = fs::File::open(path).map_err(read)?;
    let mut hasher = sha2::Sha256::new();
    let mut buffer = vec![0u8; 256 * 1024];
    let mut size = 0u64;
    loop {
        let n = file.read(&mut buffer).map_err(read)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        hasher.update(&buffer[..n]);
    }
    Ok((size, hex::encode(hasher.finalize())))
}

/// `len` bytes of an archive from `offset`, fewer at its end.
pub fn read_part(path: &Path, offset: u64, len: u64) -> LauncherResult<Vec<u8>> {
    use std::io::{Read as _, Seek as _};
    let read = |e: std::io::Error| LauncherError::from_io(&e, "Reading the modpack");
    let mut file = fs::File::open(path).map_err(read)?;
    file.seek(std::io::SeekFrom::Start(offset)).map_err(read)?;
    let mut bytes = Vec::new();
    file.take(len).read_to_end(&mut bytes).map_err(read)?;
    Ok(bytes)
}

/// Reads the icon the player chose.
pub fn read_icon(path: &Path) -> LauncherResult<(&'static str, Vec<u8>)> {
    read_picture(path, MAX_ICON)
}

/// A picture of at most `most` bytes: an icon, or a screenshot for the page
/// and the name it goes under.
pub fn read_picture(path: &Path, most: u64) -> LauncherResult<(&'static str, Vec<u8>)> {
    let too_large = || {
        if most == MAX_ICON {
            LauncherError::invalid_input("The icon can’t be larger than 512 KB.")
        } else {
            LauncherError::invalid_input("This picture can’t be larger than 2 MB.")
        }
    };
    // Opened once and read to one byte past the bound, so a file that grows
    // after a look at its size is still refused.
    let file = fs::File::open(path).map_err(|e| disk(&e))?;
    if !file.metadata().map_err(|e| disk(&e))?.is_file() {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(file, most + 1), &mut bytes)
        .map_err(|e| disk(&e))?;
    if bytes.len() as u64 > most {
        return Err(too_large());
    }
    Ok((picture_name(&bytes)?, bytes))
}

/// What the catalog answered to a publish.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "outcome")]
pub enum Published {
    /// The pack is in the catalog.
    Published {
        project_id: String,
        slug: String,
        version_id: String,
        /// The code friends install it by, for a pack not in the catalog's lists.
        code: Option<String>,
    },
    /// One of the player's own mods was refused: `file` is its path, `title`
    /// its name, `code` and `paths` the catalog's words (own_file `Refused`).
    OwnRefused {
        file: String,
        title: String,
        code: String,
        paths: Vec<String>,
    },
    /// Some files stopped it: `code` says why (`not_in_catalog`, `held`,
    /// `not_allowed`, `too_big`), `paths` which.
    Refused { code: String, paths: Vec<String> },
    /// A co-author's update came after someone else's: `version` is
    /// the one the code leads to now; nothing moved.
    Behind { version: String },
}

/// A refusal the catalog names files in.
pub fn refused(status: u16, value: &Value) -> Option<Published> {
    let code = value["error"].as_str()?;
    (status == 422 && matches!(code, "not_in_catalog" | "held" | "not_allowed" | "too_big")).then(
        || Published::Refused {
            code: code.to_owned(),
            paths: value["paths"]
                .as_array()
                .into_iter()
                .flatten()
                .take(MAX_NAMED)
                .filter_map(Value::as_str)
                .map(|p| line(p).chars().take(400).collect())
                .collect(),
        },
    )
}

/// What a refused publish means, for the codes that name no files.
/// The catalog lost or refused the parts of an archive.
pub fn lost() -> LauncherError {
    LauncherError::new(
        ErrorCode::NetworkError,
        "Only part of the modpack made it to the catalog. Publish it again.",
    )
}

/// How often the catalog is asked again for a place while it takes in other players'
/// packs, and how many times: five minutes in all, then the player is told.
const PLACE_EVERY: std::time::Duration = std::time::Duration::from_secs(15);
const PLACE_ASKS: u32 = 20;

/// Whether to ask the catalog once more to take a pack in, after `asked` waits: every
/// place there is taken now (`busy`), so the launcher waits in the player's stead. Then
/// it returns once the wait is over.
pub async fn waits_for_place(
    (status, answer): (u16, &Value),
    asked: u32,
    cancel: &CancelToken,
) -> LauncherResult<bool> {
    if status != 429 || answer["error"] != "busy" || asked >= PLACE_ASKS {
        return Ok(false);
    }
    tokio::select! {
        () = tokio::time::sleep(PLACE_EVERY) => Ok(true),
        () = cancel.cancelled() => Err(LauncherError::new(
            ErrorCode::OperationCancelled,
            "Publishing was cancelled.",
        )),
    }
}

pub fn problem(status: u16, code: &str) -> Option<LauncherError> {
    let error = match (status, code) {
        (409, "version_exists") => LauncherError::invalid_input(
            "A version with this number has already been published. Use a higher number.",
        ),
        // The detail lets the dialog show the confirm block with this text.
        (403, "email_not_confirmed") => LauncherError::new(
            ErrorCode::AuthForbidden,
            "You need a confirmed email to publish modpacks. Open the email we sent you, or send it again in Accounts.",
        )
        .with_detail("refusal", "email_not_confirmed"),
        (410, _) => LauncherError::invalid_input(
            "The catalog removed this pack, so it can no longer get new versions.",
        ),
        (413, _) => LauncherError::invalid_input(
            "The zipped pack is bigger than 512 MB. Leave out worlds or large files.",
        ),
        (429, "too_many_packs") => LauncherError::new(
            ErrorCode::RateLimited,
            "Your account has already published 5 new modpacks today. Try again tomorrow.",
        ),
        (429, "too_many_files") => LauncherError::new(
            ErrorCode::RateLimited,
            "Your account has already shared 15 new files today. Try again tomorrow.",
        ),
        (429, "too_many_versions") => LauncherError::new(
            ErrorCode::RateLimited,
            "Your account has already published 20 versions today. Try again tomorrow.",
        ),
        (429, "too_much") => LauncherError::new(
            ErrorCode::RateLimited,
            "Your modpacks take up 2 GB in the catalog, which is the most one account can use.",
        ),
        (400, "bad_title") => LauncherError::invalid_input(
            "Give your modpack a name between 2 and 80 characters long.",
        ),
        (400, "bad_version") => LauncherError::invalid_input(
            "A version number can only use letters, digits and . - _ +, for example 1.0.2.",
        ),
        (400, "too_long") => {
            LauncherError::invalid_input("One of the modpack’s texts is too long.")
        }
        (400, "words") => LauncherError::invalid_input(
            "The modpack’s name or description has words or a link that can’t be shown to everyone. Change them and publish again.",
        ),
        (400, "bad_icon") => LauncherError::invalid_input(
            "The icon must be a PNG, JPEG or WebP picture no larger than 2048 pixels.",
        ),
        (429, "busy") => LauncherError::new(
            ErrorCode::RateLimited,
            "The catalog is receiving a lot of packs right now. Try again in a few minutes.",
        ),
        (400, "bad_upload" | "bad_part" | "not_complete") => lost(),
        (400, "refused_by_scanner") => LauncherError::invalid_input(
            "The catalog’s check found something that isn’t allowed in the pack, so the pack was refused.",
        ),
        _ => return None,
    };
    Some(error)
}

/// The archive's place while it is made and sent.
pub fn part_path(instance_dir: &Path) -> PathBuf {
    instance_dir.join("publish.mrpack.part")
}

#[cfg(test)]
#[test]
fn only_loaders_a_pack_can_name_are_shared() {
    use crate::loader::{LoaderChoice, LoaderKind as K};
    let with = |kind| LoaderChoice {
        kind,
        version: "1".to_owned(),
    };
    assert!(shareable_loader(None).is_ok());
    for kind in [K::Fabric, K::LegacyFabric, K::Quilt, K::Forge, K::NeoForge] {
        assert!(shareable_loader(Some(&with(kind))).is_ok(), "{kind:?}");
    }
    for kind in [
        K::OptiFine,
        K::LiteLoader,
        K::Cleanroom,
        K::Ornithe,
        K::Babric,
        K::LabyMod,
    ] {
        assert!(shareable_loader(Some(&with(kind))).is_err(), "{kind:?}");
    }
}
