//! A file another app opened in the launcher on a phone («Open with» and «Share
//! to»): what it is, told by its content and never by its name or the type the other app
//! gave it.
//!
//! The Kotlin side (`to.fenek.launcher.files.OpenActivity`) copied it into the app's cache
//! within [`crate::commands::IMPORT_ZIP_MAX`]; the page asks for it when it comes to the
//! front and shows one short sheet. Nothing happens without the player's press: a
//! modpack is found in the catalog by its hash and opened there, a world goes in as a zip
//! picked in the world list does, a mod into the installation's `mods` folder only when
//! the catalog does not hold it back as harmful, a resource pack into `resourcepacks`, and
//! a skin into the wardrobe, which checks it as a picked one. Anything else is said to be
//! a file the launcher does not open, and its copy goes at once.

use std::fs::File;
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;

use crate::file_dialog::PickedGuard;

/// Entries of a zip looked at to tell what it is.
const MAX_ENTRIES: usize = 65_536;
/// The largest CurseForge `manifest.json` read.
const MAX_MANIFEST: u64 = 1024 * 1024;

/// What an opened file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// A Modrinth (`modrinth.index.json`) or CurseForge (`manifest.json`) modpack.
    Pack,
    /// A world: `level.dat` at the top or in the one folder at the top.
    World,
    /// A world of Minecraft Bedrock, which Java Edition can't open.
    BedrockWorld,
    /// A mod of a loader.
    Mod,
    /// A shader pack (`shaders/` with shader files or `shaders.properties`).
    ShaderPack,
    /// A resource pack (`pack.mcmeta`, and no mod or shader pack).
    ResourcePack,
    /// A PNG of 64×64 or 64×32: a skin.
    Skin,
    /// Anything else.
    Unknown,
}

/// The loader a mod is made for, from its own file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Loader {
    Fabric,
    Quilt,
    Forge,
    Neoforge,
}

impl Loader {
    /// Whether an installation with `instance` can run a mod built for `self`.
    pub fn matches_instance(self, instance: Option<crate::loader::LoaderKind>) -> bool {
        use crate::loader::LoaderKind;
        matches!(
            (self, instance),
            (
                Self::Fabric,
                Some(LoaderKind::Fabric | LoaderKind::LegacyFabric | LoaderKind::Quilt),
            ) | (Self::Quilt, Some(LoaderKind::Quilt))
                | (Self::Forge, Some(LoaderKind::Forge))
                | (Self::Neoforge, Some(LoaderKind::NeoForge))
        )
    }
}

/// What the content says: the kind, and a mod's loader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sniffed {
    pub kind: Kind,
    pub loader: Option<Loader>,
}

impl Sniffed {
    const fn of(kind: Kind) -> Self {
        Self { kind, loader: None }
    }
}

/// Tells what a file is by its first bytes and, for a zip, its entries' names.
pub fn sniff(path: &Path) -> Sniffed {
    let Ok(mut file) = File::open(path) else {
        return Sniffed::of(Kind::Unknown);
    };
    let mut head = [0u8; 24];
    if file.read_exact(&mut head).is_err() {
        return Sniffed::of(Kind::Unknown);
    }
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Sniffed::of(png_kind(&head));
    }
    if !head.starts_with(b"PK\x03\x04") || file.rewind().is_err() {
        return Sniffed::of(Kind::Unknown);
    }
    zip_kind(file)
}

/// A skin's PNG: 64 wide, 64 or 32 high (the header's IHDR).
fn png_kind(head: &[u8; 24]) -> Kind {
    if &head[12..16] != b"IHDR" {
        return Kind::Unknown;
    }
    let width = u32::from_be_bytes([head[16], head[17], head[18], head[19]]);
    let height = u32::from_be_bytes([head[20], head[21], head[22], head[23]]);
    if width == 64 && (height == 64 || height == 32) {
        Kind::Skin
    } else {
        Kind::Unknown
    }
}

fn zip_kind<R: Read + Seek>(reader: R) -> Sniffed {
    let Ok(mut archive) = zip::ZipArchive::new(reader) else {
        return Sniffed::of(Kind::Unknown);
    };
    if archive.len() > MAX_ENTRIES {
        return Sniffed::of(Kind::Unknown);
    }
    let names: Vec<String> = archive
        .file_names()
        .filter_map(Result::ok)
        .map(|n| n.into_owned())
        .collect();
    let has = |name: &str| names.iter().any(|n| n == name);
    // A mod first: mods carry a pack.mcmeta too.
    let loader = if has("fabric.mod.json") {
        Some(Loader::Fabric)
    } else if has("quilt.mod.json") {
        Some(Loader::Quilt)
    } else if has("META-INF/neoforge.mods.toml") {
        Some(Loader::Neoforge)
    } else if has("META-INF/mods.toml") || has("mcmod.info") {
        Some(Loader::Forge)
    } else {
        None
    };
    if loader.is_some() {
        return Sniffed {
            kind: Kind::Mod,
            loader,
        };
    }
    if has("modrinth.index.json") || curseforge_manifest(&mut archive) {
        return Sniffed::of(Kind::Pack);
    }
    if has("level.dat") || world_in_one_folder(&names) {
        return Sniffed::of(if crate::mods::world::is_bedrock(&names) {
            Kind::BedrockWorld
        } else {
            Kind::World
        });
    }
    if is_shader_pack(&names) {
        return Sniffed::of(Kind::ShaderPack);
    }
    if has("pack.mcmeta") {
        return Sniffed::of(Kind::ResourcePack);
    }
    Sniffed::of(Kind::Unknown)
}

/// A shader pack: `shaders/shaders.properties` or shader programs (`.fsh`, `.vsh`,
/// `.glsl`, `.csh`) under `shaders/` at the root or inside the archive's one top folder.
fn is_shader_pack(names: &[String]) -> bool {
    let shader_entry = |rel: &str| {
        let lower = rel.to_ascii_lowercase();
        lower == "shaders/shaders.properties"
            || (lower.starts_with("shaders/")
                && (lower.ends_with(".fsh")
                    || lower.ends_with(".vsh")
                    || lower.ends_with(".glsl")
                    || lower.ends_with(".csh")))
    };
    if names.iter().any(|n| shader_entry(n)) {
        return true;
    }
    let Some(first) = names.first().and_then(|n| n.split('/').next()) else {
        return false;
    };
    if first.is_empty() || !names.iter().all(|n| n.split('/').next() == Some(first)) {
        return false;
    }
    let prefix = format!("{first}/");
    names
        .iter()
        .filter_map(|n| n.strip_prefix(&prefix))
        .any(shader_entry)
}

/// A CurseForge modpack's `manifest.json`: `"manifestType": "minecraftModpack"`.
fn curseforge_manifest<R: Read + Seek>(archive: &mut zip::ZipArchive<R>) -> bool {
    let Ok(entry) = archive.by_name("manifest.json") else {
        return false;
    };
    if entry.size() > MAX_MANIFEST {
        return false;
    }
    let mut text = String::new();
    if entry.take(MAX_MANIFEST).read_to_string(&mut text).is_err() {
        return false;
    }
    serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .is_some_and(|v| v["manifestType"] == "minecraftModpack")
}

/// `<folder>/level.dat` where every entry is in that one folder.
fn world_in_one_folder(names: &[String]) -> bool {
    let Some(first) = names.first().and_then(|n| n.split('/').next()) else {
        return false;
    };
    !first.is_empty()
        && names.iter().all(|n| n.split('/').next() == Some(first))
        && names.iter().any(|n| *n == format!("{first}/level.dat"))
}

/// The file waiting for the player's press, with its copy.
#[derive(Debug)]
pub struct OpenedFile {
    pub path: PathBuf,
    pub name: String,
    pub sniffed: Sniffed,
    pub sha1: String,
    _copy: PickedGuard,
}

impl OpenedFile {
    pub fn new(path: PathBuf, copy: PickedGuard, sniffed: Sniffed, sha1: String) -> Self {
        let name = path
            .file_name()
            .map(|n| crate::file_dialog::clean_name(&n.to_string_lossy()))
            .unwrap_or_else(|| "file".to_owned());
        Self {
            path,
            name,
            sniffed,
            sha1,
            _copy: copy,
        }
    }
}

/// The one opened file the launcher keeps; a newer open takes its place.
#[derive(Default)]
pub struct Opened(Mutex<Option<OpenedFile>>, Mutex<Option<HandedFile>>);

/// A file picked elsewhere in the launcher, with its copy.
type HandedFile = (PathBuf, PickedGuard);

impl Opened {
    /// Gives the sheet a file the import dialog was given, when it is no installation but
    /// a file the sheet knows; else its copy goes. Whether the sheet has it.
    pub fn hand_over(&self, path: PathBuf, copy: PickedGuard) -> bool {
        let known = !matches!(sniff(&path).kind, Kind::Unknown | Kind::Pack);
        if known {
            *self
                .1
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((path, copy));
        }
        known
    }

    /// The file handed over last, once.
    pub fn take_handed(&self) -> Option<HandedFile> {
        self.1
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }

    pub fn put(&self, file: Option<OpenedFile>) {
        *self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = file;
    }

    /// A file taken for a step that failed waits again, so the player can try once
    /// more; unless a newer open took its place meanwhile.
    pub fn put_back(&self, file: OpenedFile) {
        let mut kept = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if kept.is_none() {
            *kept = Some(file);
        }
    }

    pub fn take(&self) -> Option<OpenedFile> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }

    /// Whether the waiting file has this hash: a press names what it saw.
    pub fn take_if(&self, sha1: &str) -> Option<OpenedFile> {
        let mut kept = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if kept.as_ref().is_some_and(|f| f.sha1 == sha1) {
            kept.take()
        } else {
            None
        }
    }
}

/// Copies `source` into the game's `folder` (`mods`, a packs folder) under a free name
/// from [`free_name`], and gives that name back. The game may have left a link or a
/// junction for the folder or a file in it: the folder must be a real one, and
/// the copy is written into it as it was opened, never through a link.
pub fn put_in_game(
    game: &Path,
    folder: &str,
    source: &Path,
    name: &str,
) -> crate::error::LauncherResult<PathBuf> {
    use crate::error::LauncherError;
    // The same words as a failed write: a planted link is not the player's doing.
    let refused = || {
        LauncherError::from_io(
            &std::io::Error::other("not a plain folder"),
            "Adding the file to the installation",
        )
    };
    if !crate::sandbox::plain_way(game, &Path::new(folder).join("x")) {
        return Err(refused());
    }
    let dir = game.join(folder);
    std::fs::create_dir_all(&dir)
        .map_err(|e| LauncherError::from_io(&e, "Creating the folder for the file"))?;
    if !std::fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
        return Err(refused());
    }
    let target = free_name(&dir, name).ok_or_else(|| {
        LauncherError::invalid_input("This folder has too many files with that name.")
    })?;
    let leaf = target
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(refused)?
        .to_owned();
    let mut from = std::fs::File::open(source)
        .map_err(|e| LauncherError::from_io(&e, "Adding the file to the installation"))?;
    crate::storage::plain::replace_from(&dir, &leaf, &mut from, false)
        .map_err(|e| LauncherError::from_io(&e, "Adding the file to the installation"))?;
    Ok(target)
}

/// A name for a file put in a folder of the game, never over another one: `name`, or
/// `stem (2).ext` and so on.
pub fn free_name(dir: &Path, name: &str) -> Option<PathBuf> {
    let name = crate::file_dialog::clean_name(name);
    let first = dir.join(&name);
    if !first.exists() {
        return Some(first);
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem.to_owned(), format!(".{ext}")),
        _ => (name.clone(), String::new()),
    };
    (2..100)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    fn zip(entries: &[(&str, &[u8])]) -> tempfile::NamedTempFile {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        {
            let mut writer = zip::ZipWriter::new(file.as_file_mut());
            for (name, bytes) in entries {
                writer
                    .start_file(*name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                writer.write_all(bytes).unwrap();
            }
            writer.finish().unwrap();
        }
        file
    }

    fn kind(entries: &[(&str, &[u8])]) -> Sniffed {
        sniff(zip(entries).path())
    }

    #[test]
    fn the_import_hands_over_only_what_the_sheet_knows() {
        let opened = Opened::default();
        let give = |entries: &[(&str, &[u8])]| {
            let file = zip(entries);
            let known = opened.hand_over(file.path().to_path_buf(), PickedGuard::none());
            assert_eq!(opened.take_handed().is_some(), known);
            assert!(opened.take_handed().is_none(), "once");
            known
        };
        // The import finds no installation in them, so they come here.
        let files: [&[(&str, &[u8])]; 5] = [
            &[
                ("Home/level.dat", b"x"),
                ("Home/region/r.0.0.mca", b""),
                ("Home/datapacks/a.zip", b""),
            ],
            &[("level.dat", b"x"), ("db/CURRENT", b"")],
            &[
                ("fabric.mod.json", b"{}"),
                ("assets/a/lang/en_us.json", b"{}"),
                ("META-INF/jars/b.jar", b""),
            ],
            &[("pack.mcmeta", b"{}"), ("assets/minecraft/a.png", b"")],
            &[
                ("shaders/final.fsh", b""),
                ("shaders/shaders.properties", b""),
            ],
        ];
        for entries in files {
            let error = crate::mods::import::read_all(zip(entries).path()).unwrap_err();
            assert_eq!(
                error.code,
                crate::error::ErrorCode::InvalidInput,
                "{entries:?}"
            );
            assert!(give(entries), "{entries:?}");
        }
        assert!(!give(&[("modrinth.index.json", b"junk")]));
        assert!(!give(&[("readme.txt", b"hi")]));
    }

    #[test]
    fn an_opened_zip_is_told_by_its_entries() {
        assert_eq!(kind(&[("modrinth.index.json", b"{}")]).kind, Kind::Pack);
        let cf = br#"{"manifestType":"minecraftModpack","files":[]}"#;
        assert_eq!(kind(&[("manifest.json", cf)]).kind, Kind::Pack);
        assert_eq!(kind(&[("manifest.json", b"{}")]).kind, Kind::Unknown);
        assert_eq!(
            kind(&[("level.dat", b"x"), ("region/r.0.0.mca", b"")]).kind,
            Kind::World
        );
        assert_eq!(
            kind(&[("Home/level.dat", b"x"), ("Home/region/r.0.0.mca", b"")]).kind,
            Kind::World
        );
        // Bedrock keeps its land in a database, not in regions.
        for names in [
            ["level.dat", "db/CURRENT"],
            ["Home/level.dat", "Home/db/CURRENT"],
        ] {
            assert_eq!(
                kind(&[(names[0], b"x"), (names[1], b"")]).kind,
                Kind::BedrockWorld
            );
        }
        // Two folders at the top are no one world.
        assert_eq!(
            kind(&[("A/level.dat", b"x"), ("B/level.dat", b"x")]).kind,
            Kind::Unknown
        );
        let fabric = kind(&[("fabric.mod.json", b"{}"), ("pack.mcmeta", b"{}")]);
        assert_eq!(
            (fabric.kind, fabric.loader),
            (Kind::Mod, Some(Loader::Fabric))
        );
        assert_eq!(
            kind(&[("quilt.mod.json", b"{}")]).loader,
            Some(Loader::Quilt)
        );
        assert_eq!(
            kind(&[("META-INF/mods.toml", b"")]).loader,
            Some(Loader::Forge)
        );
        assert_eq!(kind(&[("mcmod.info", b"[]")]).loader, Some(Loader::Forge));
        assert_eq!(
            kind(&[
                ("META-INF/neoforge.mods.toml", b""),
                ("META-INF/mods.toml", b"")
            ])
            .loader,
            Some(Loader::Neoforge)
        );
        assert_eq!(kind(&[("pack.mcmeta", b"{}")]).kind, Kind::ResourcePack);
        assert_eq!(
            kind(&[("shaders/final.fsh", b"void main(){}")]).kind,
            Kind::ShaderPack
        );
        assert_eq!(
            kind(&[
                ("shaders/shaders.properties", b"shadow=true"),
                ("pack.mcmeta", b"{}")
            ])
            .kind,
            Kind::ShaderPack
        );
        assert_eq!(
            kind(&[("Complementary/shaders/gbuffers_terrain.vsh", b"")]).kind,
            Kind::ShaderPack
        );
        // A mod that ships shader files is still a mod.
        assert_eq!(
            kind(&[("fabric.mod.json", b"{}"), ("shaders/final.fsh", b"")]).kind,
            Kind::Mod
        );
        assert_eq!(kind(&[("readme.txt", b"hi")]).kind, Kind::Unknown);
        assert_eq!(kind(&[]).kind, Kind::Unknown);
        assert!(Loader::Fabric.matches_instance(Some(crate::loader::LoaderKind::Fabric)));
        assert!(Loader::Fabric.matches_instance(Some(crate::loader::LoaderKind::LegacyFabric)));
        assert!(Loader::Fabric.matches_instance(Some(crate::loader::LoaderKind::Quilt)));
        assert!(!Loader::Forge.matches_instance(Some(crate::loader::LoaderKind::Fabric)));
        assert!(!Loader::Fabric.matches_instance(None));
    }

    #[test]
    fn a_skin_is_a_png_of_a_skins_size_and_junk_is_nothing() {
        let png = |w: u32, h: u32| {
            let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
            bytes.extend_from_slice(&w.to_be_bytes());
            bytes.extend_from_slice(&h.to_be_bytes());
            bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
            let mut file = tempfile::NamedTempFile::new().unwrap();
            file.write_all(&bytes).unwrap();
            sniff(file.path()).kind
        };
        assert_eq!(png(64, 64), Kind::Skin);
        assert_eq!(png(64, 32), Kind::Skin);
        assert_eq!(png(128, 128), Kind::Unknown);
        assert_eq!(png(1920, 1080), Kind::Unknown);
        for junk in [
            &b""[..],
            b"PK",
            b"PK\x03\x04 not a zip at all, only bytes",
            b"MZ\x90\0",
        ] {
            let mut file = tempfile::NamedTempFile::new().unwrap();
            file.write_all(junk).unwrap();
            assert_eq!(sniff(file.path()).kind, Kind::Unknown);
        }
        assert_eq!(sniff(Path::new("/no/such/file")).kind, Kind::Unknown);
    }

    #[test]
    fn a_file_put_in_the_game_never_replaces_another() {
        let dir = tempfile::tempdir().unwrap();
        let first = free_name(dir.path(), "../../sodium.jar").unwrap();
        assert_eq!(first, dir.path().join("sodium.jar"));
        std::fs::write(&first, b"x").unwrap();
        assert_eq!(
            free_name(dir.path(), "sodium.jar").unwrap(),
            dir.path().join("sodium (2).jar")
        );
    }

    #[test]
    fn a_file_put_back_waits_again_unless_a_newer_one_came() {
        let file = |sha1: &str| {
            OpenedFile::new(
                PathBuf::from("/x/world.zip"),
                crate::file_dialog::PickedGuard::none(),
                Sniffed::of(Kind::World),
                sha1.to_owned(),
            )
        };
        let opened = Opened::default();
        opened.put(Some(file("a")));
        let taken = opened.take_if("a").unwrap();
        // The step failed: the same press works again.
        opened.put_back(taken);
        let taken = opened.take_if("a").unwrap();
        // A newer open meanwhile keeps its place.
        opened.put(Some(file("b")));
        opened.put_back(taken);
        assert!(opened.take_if("a").is_none());
        assert!(opened.take_if("b").is_some());
    }
}
