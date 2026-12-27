//! A server pack: an installation, or a world with friends, as a
//! server of the player's own, for a hosting or another computer.
//!
//! The pack is a zip or a folder in the layout the loader's own installer
//! leaves ([`layout`]), with only the server side of the mods, each found in
//! the catalog by SHA-256 as a world's are ([`super::pack`]), the settings
//! by the catalog's rules for own packs, a world when the player chose one,
//! start scripts from fixed templates ([`texts`]) and a read-me. The server
//! checks licenses (`online-mode=true`) on port 25565 and has no remote
//! console; its EULA is accepted only when the player ticked it. Nothing of
//! the launcher goes in: no token, no address of our services, no room or
//! account ID.
//!
//! Who may enter: everyone with a license, or the whitelist. The player's own
//! Minecraft account goes into `whitelist.json` and `ops.json` by its UUID;
//! the friends of a world, whose license UUIDs the launcher does not know,
//! into `white-list.txt` by name, which the server looks up at Mojang and
//! turns into its `whitelist.json` at its first start. A friend's things in
//! a world with friends are kept under the offline UUID of their nick; they
//! go into `players/<nick>.dat`, which the server moves to the license UUID
//! at the same first start.
//!
//! [`check`] then starts the pack once on this computer, from a copy on
//! loopback, and names the mod a failed start blames.

pub mod check;
pub mod layout;
pub mod run;
pub mod texts;

use std::collections::BTreeSet;
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use self::layout::{Body, Entry, ServerFiles};
use self::texts::{JavaNeed, Start};
use super::identity::Nick;
use super::properties::WorldSettings;
use super::tuple::WorldVersion;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::loader::{LoaderChoice, LoaderKind};

/// Who may enter the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// Everyone with a license.
    Everyone,
    /// The whitelist only.
    Listed,
    /// Without license checks (`online-mode=false`), for friends who have no
    /// license: anyone could take a name, so the whitelist, by name, stays on.
    Offline,
}

impl Access {
    /// Whether the server checks licenses.
    pub fn online(self) -> bool {
        self != Self::Offline
    }

    /// Whether only the listed players may join.
    pub fn listed(self) -> bool {
        self != Self::Everyone
    }
}

/// A player of the whitelist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Player {
    pub name: Nick,
    /// The license's UUID, when the launcher knows it (the player's own).
    pub uuid: Option<Uuid>,
    pub operator: bool,
}

/// A save to put in the pack as `world/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Save {
    pub dir: PathBuf,
    /// Files of the save that go under another name: player files kept by
    /// offline UUIDs.
    pub renamed: Vec<(String, String)>,
}

/// What goes in, besides the server.
#[derive(Debug, Clone)]
pub struct Contents {
    pub minecraft: String,
    pub version: WorldVersion,
    pub loader: Option<LoaderChoice>,
    /// Mods and settings of the server side: their path in the pack and the
    /// file on this computer, checked by its SHA-256 when it was found.
    pub files: Vec<(String, PathBuf)>,
    pub save: Option<Save>,
    pub settings: WorldSettings,
    /// The server's description in the game's list.
    pub motd: String,
}

/// What the player chose in the window.
#[derive(Debug, Clone)]
pub struct Choices {
    pub heap_mib: u32,
    pub eula: bool,
    pub access: Access,
    pub players: Vec<Player>,
    pub readme: String,
    /// The read-me's part for [`left_behind`] players.
    pub readme_friends: String,
}

/// Files and bytes one pack holds at most, its world included.
pub const MAX_FILES: usize = 250_000;
pub const MAX_BYTES: u64 = 64 * 1024 * 1024 * 1024;

/// The read-me's name: Latin letters, so a hosting panel shows it as is.
pub const README: &str = "README.txt";

fn invalid_name() -> LauncherError {
    LauncherError::invalid_input("A file in the world has a name that can’t go into a server pack.")
}

/// The Java a pack's server needs: the version's, and only that one for a
/// Forge that runs on Java 8.
pub fn java_need(java_major: u16, loader: Option<&LoaderChoice>) -> JavaNeed {
    JavaNeed {
        major: java_major,
        exact: java_major == 8 && loader.is_some_and(|l| l.kind == LoaderKind::Forge),
    }
}

/// The folders a world keeps a player's files in, by suffix: the save's own
/// folders before 26.1, `players/` since (as `worlds::players` reads them).
const PLAYER_FOLDERS: [(&str, &str); 6] = [
    ("playerdata", ".dat"),
    ("advancements", ".json"),
    ("stats", ".json"),
    ("players/data", ".dat"),
    ("players/advancements", ".json"),
    ("players/stats", ".json"),
];

/// A player's files of a world with friends kept by `id`, in both layouts:
/// inventory and place first, then advancements and statistics, before 26.1
/// and since.
pub fn player_files(id: Uuid) -> [String; 6] {
    let id = id.hyphenated().to_string();
    PLAYER_FOLDERS.map(|(folder, suffix)| format!("{folder}/{id}{suffix}"))
}

/// The player whose world it is: the nick their files are under, and the
/// Microsoft account that gets them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owner {
    pub nick: Nick,
    pub license: Nick,
    pub uuid: Uuid,
}

/// Where the player files of the owner and of `players` go. The owner's go under
/// their license UUID, whatever their nick is. Without a known owner, so do those
/// of each account under its own name. A friend's license is not known: a world
/// before 26.1 gives the inventory and place as `players/<nick>.dat` for the
/// server to move at its first start (its advancements and statistics stay); a
/// newer world's `players/` is the game's own, so there the files stay under the
/// offline UUID.
pub fn renamed_player_files(owner: Option<&Owner>, players: &[Player]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some(owner) = owner {
        let from = player_files(owner.nick.offline_uuid());
        out.extend(from.into_iter().zip(player_files(owner.uuid)));
    }
    for player in players {
        // Files under a license's name are a friend's who has that nick here; by
        // name the server would give them to the owner, over the owner's own.
        if owner.is_some_and(|o| {
            player.uuid.is_some() || player.name.same(&o.nick) || player.name.same(&o.license)
        }) {
            continue;
        }
        let from = player_files(player.name.offline_uuid());
        match player.uuid {
            Some(uuid) => out.extend(from.into_iter().zip(player_files(uuid))),
            None => {
                let [data, ..] = from;
                out.push((data, format!("players/{}.dat", player.name.as_str())));
            }
        }
    }
    out
}

/// The listed players whose files in a world since 26.1 stay under their offline
/// UUID, because their license is not known: `<nick>: <UUID>` lines for the
/// read-me, which says how to move them. `paths` are the world's files in the pack.
fn left_behind(paths: &BTreeSet<String>, players: &[Player]) -> Vec<String> {
    players
        .iter()
        .filter(|p| p.uuid.is_none())
        .filter_map(|p| {
            let id = p.name.offline_uuid();
            let [_, _, _, since @ ..] = player_files(id);
            since
                .iter()
                .any(|file| paths.contains(&format!("world/{file}")))
                .then(|| format!("{}: {}", p.name.as_str(), id.hyphenated()))
        })
        .collect()
}

/// A mod's or setting's name in the pack: as in the installation, its
/// characters outside a safe set replaced.
fn pack_name(path: &str) -> String {
    path.split('/')
        .map(|part| {
            part.chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || "._-+ ()[]".contains(c) {
                        c
                    } else {
                        '_'
                    }
                })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("/")
}

#[derive(Serialize)]
struct ListEntry<'a> {
    uuid: String,
    name: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OpEntry<'a> {
    uuid: String,
    name: &'a str,
    level: u8,
    bypasses_player_limit: bool,
}

/// `whitelist.json`, `ops.json`, `white-list.txt` and `ops.txt` for the
/// players: by UUID where it is known, by name for the server to look up.
fn lists(access: Access, players: &[Player]) -> LauncherResult<Vec<Entry>> {
    let mut seen = BTreeSet::new();
    let players: Vec<&Player> = players
        .iter()
        .filter(|p| seen.insert(p.name.as_str().to_ascii_lowercase()))
        .collect();
    // An offline server knows players by the UUID their name makes; one that
    // checks licenses by the license's, or by name for it to look up.
    let uuid = |p: &Player| -> Option<Uuid> {
        if access.online() {
            p.uuid
        } else {
            Some(p.name.offline_uuid())
        }
    };
    let mut out = Vec::new();
    if access.listed() {
        let known: Vec<ListEntry<'_>> = players
            .iter()
            .filter_map(|p| {
                Some(ListEntry {
                    uuid: uuid(p)?.hyphenated().to_string(),
                    name: p.name.as_str(),
                })
            })
            .collect();
        out.push(Entry::bytes("whitelist.json", json(&known)?));
        let names: String = players
            .iter()
            .filter(|p| uuid(p).is_none())
            .map(|p| format!("{}\n", p.name.as_str()))
            .collect();
        if !names.is_empty() {
            out.push(Entry::bytes("white-list.txt", names));
        }
    }
    let ops: Vec<OpEntry<'_>> = players
        .iter()
        .filter(|p| p.operator)
        .filter_map(|p| {
            Some(OpEntry {
                uuid: uuid(p)?.hyphenated().to_string(),
                name: p.name.as_str(),
                level: 4,
                bypasses_player_limit: false,
            })
        })
        .collect();
    out.push(Entry::bytes("ops.json", json(&ops)?));
    let names: String = players
        .iter()
        .filter(|p| p.operator && uuid(p).is_none())
        .map(|p| format!("{}\n", p.name.as_str()))
        .collect();
    if !names.is_empty() {
        out.push(Entry::bytes("ops.txt", names));
    }
    Ok(out)
}

/// A list as the server writes it.
fn json<T: Serialize>(value: &T) -> LauncherResult<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(value)
        .map_err(|_| LauncherError::internal("Couldn’t save a server list."))?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// Every file of a pack, in the order it is written.
pub fn entries(
    contents: &Contents,
    server: ServerFiles,
    choices: &Choices,
    java: JavaNeed,
) -> LauncherResult<(Vec<Entry>, Start)> {
    contents.settings.validate()?;
    let ServerFiles {
        mut entries,
        start,
        run_scripts,
    } = server;
    for (path, full) in &contents.files {
        entries.push(Entry::file(pack_name(path), full.clone()));
    }
    if let Some(save) = &contents.save {
        let (files, _) = super::safety::files_of(&save.dir)?;
        let files: Vec<_> = files
            .into_iter()
            .map(|(relative, full, _)| (relative.replace('\\', "/"), full))
            .collect();
        let there: BTreeSet<&str> = files
            .iter()
            .map(|(relative, _)| relative.as_str())
            .collect();
        // An offline server keeps the offline UUIDs the files have.
        let renamed: Vec<&(String, String)> = save
            .renamed
            .iter()
            .filter(|(from, _)| choices.access.online() && there.contains(from.as_str()))
            .collect();
        for (relative, full) in &files {
            // A single-player save brought here has files under the license from
            // before: what was played in this world since takes their place.
            if relative == "session.lock" || renamed.iter().any(|(_, to)| to == relative) {
                continue;
            }
            let named = renamed
                .iter()
                .find(|(from, _)| from == relative)
                .map_or(relative, |(_, to)| to);
            entries.push(Entry::file(
                format!("world/{named}"),
                full.path().to_path_buf(),
            ));
        }
    }
    let modded = contents.loader.is_some();
    entries.push(Entry::bytes(
        "server.properties",
        texts::server_properties(
            &contents.settings,
            contents.version,
            &contents.motd,
            choices.access,
            modded,
        ),
    ));
    entries.push(Entry::bytes("eula.txt", texts::eula(choices.eula)));
    entries.extend(lists(choices.access, &choices.players)?);
    entries.push(Entry::bytes(texts::LOG_CONFIG, texts::LOG4J_CONFIG));
    entries.push(Entry::script(
        "start.sh",
        texts::start_sh(&start, java, choices.heap_mib)?,
    ));
    entries.push(Entry::script(
        "start.bat",
        texts::start_bat(&start, java, choices.heap_mib)?,
    ));
    if let Start::ArgFiles { .. } = &start {
        entries.push(Entry::bytes(
            texts::USER_JVM_ARGS,
            texts::user_jvm_args(choices.heap_mib)?,
        ));
    }
    if let Some((sh, bat)) = run_scripts {
        entries.push(Entry::script("run.sh", sh));
        entries.push(Entry::script("run.bat", bat));
    }
    let mut readme = choices.readme.clone();
    if choices.access.online() {
        let world = entries.iter().map(|e| e.path.clone()).collect();
        let friends = left_behind(&world, &choices.players);
        if !friends.is_empty() {
            readme.push_str("\n\n");
            readme.push_str(
                &choices
                    .readme_friends
                    .replace("{friends}", &friends.join("\n")),
            );
        }
    }
    entries.push(Entry::bytes(README, texts::readme(&readme, java.major)?));

    let mut paths = BTreeSet::new();
    for entry in &entries {
        if !layout::valid_path(&entry.path) {
            return Err(invalid_name());
        }
        // Windows and macOS see one file where names differ in case only.
        if !paths.insert(entry.path.to_lowercase()) {
            return Err(LauncherError::invalid_input(
                "Two files in the server pack have the same name. Rename one of them in the installation.",
            ));
        }
    }
    if entries.len() > MAX_FILES {
        return Err(LauncherError::invalid_input(
            "The server pack would have too many files.",
        ));
    }
    Ok((entries, start))
}

/// The bytes of the files of `entries`.
pub fn size(entries: &[Entry]) -> LauncherResult<u64> {
    let mut total = 0u64;
    for entry in entries {
        total = total.saturating_add(match &entry.body {
            Body::Bytes(bytes) => bytes.len() as u64,
            Body::File(path) => fs::symlink_metadata(path)
                .ok()
                .filter(fs::Metadata::is_file)
                .ok_or_else(changed)?
                .len(),
        });
    }
    if total > MAX_BYTES {
        return Err(LauncherError::invalid_input(
            "The server pack would be too large.",
        ));
    }
    Ok(total)
}

fn changed() -> LauncherError {
    LauncherError::new(
        ErrorCode::InvalidInput,
        "A file changed while the server pack was being made. Try again.",
    )
}

fn io(error: &std::io::Error) -> LauncherError {
    LauncherError::from_io(error, "Saving the server pack")
}

/// Copies one file in bounded chunks; it must still be a regular file.
fn copy_into(from: &Path, to: &mut dyn std::io::Write, buffer: &mut [u8]) -> LauncherResult<()> {
    if !fs::symlink_metadata(from).is_ok_and(|m| m.is_file()) {
        return Err(changed());
    }
    let mut input = fs::File::open(from).map_err(|_| changed())?;
    loop {
        let read = input.read(buffer).map_err(|_| changed())?;
        if read == 0 {
            return Ok(());
        }
        to.write_all(&buffer[..read]).map_err(|e| io(&e))?;
    }
}

/// Writes `entries` as a zip at `destination`, through a file beside it that
/// replaces it once complete. Its size.
pub fn write_zip(entries: &[Entry], destination: &Path) -> LauncherResult<u64> {
    use zip::write::SimpleFileOptions;
    let folder = destination
        .parent()
        .filter(|p| p.is_dir())
        .ok_or_else(|| LauncherError::invalid_input("Choose a folder that exists."))?;
    super::safety::ensure_space(folder, size(entries)?)?;
    let name = destination
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("server.zip");
    let temp = folder.join(format!(".{name}.tmp-{}", Uuid::new_v4().simple()));
    let result = (|| -> LauncherResult<()> {
        let file = fs::File::create_new(&temp).map_err(|e| io(&e))?;
        let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(file));
        let zipped =
            |_: zip::result::ZipError| LauncherError::internal("Couldn’t save the server pack.");
        let mut buffer = vec![0u8; 256 * 1024];
        for entry in entries {
            let large = match &entry.body {
                Body::File(path) => fs::metadata(path).is_ok_and(|m| m.len() > u64::from(u32::MAX)),
                Body::Bytes(_) => false,
            };
            let options = SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated)
                // Marked as made on Unix wherever it is made: a zip from a
                // Windows computer keeps start.sh executable on a Linux hosting.
                .system(zip::System::Unix)
                .unix_permissions(if entry.executable { 0o755 } else { 0o644 })
                .large_file(large);
            zip.start_file(entry.path.as_str(), options)
                .map_err(zipped)?;
            match &entry.body {
                Body::Bytes(bytes) => zip.write_all(bytes).map_err(|e| io(&e))?,
                Body::File(path) => copy_into(path, &mut zip, &mut buffer)?,
            }
        }
        let writer = zip.finish().map_err(zipped)?;
        let file = writer.into_inner().map_err(|e| io(e.error()))?;
        file.sync_all().map_err(|e| io(&e))?;
        crate::storage::atomic::rename(&temp, destination).map_err(|e| io(&e))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map(|()| fs::metadata(destination).map_or(0, |m| m.len()))
}

/// Writes `entries` into a new folder `destination`, through a folder beside
/// it that is renamed once complete. Its bytes.
pub fn write_folder(entries: &[Entry], destination: &Path) -> LauncherResult<u64> {
    let parent = destination
        .parent()
        .filter(|p| p.is_dir())
        .ok_or_else(|| LauncherError::invalid_input("Choose a folder that exists."))?;
    if fs::symlink_metadata(destination).is_ok() {
        return Err(LauncherError::invalid_input(
            "A folder with this name already exists.",
        ));
    }
    let bytes = size(entries)?;
    super::safety::ensure_space(parent, bytes)?;
    let name = destination
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("server");
    let temp = parent.join(format!(".{name}.tmp-{}", Uuid::new_v4().simple()));
    let result = write_tree(entries, &temp)
        .and_then(|()| crate::storage::atomic::rename(&temp, destination).map_err(|e| io(&e)));
    if result.is_err() {
        let _ = fs::remove_dir_all(&temp);
    }
    result.map(|()| bytes)
}

/// Writes `entries` under `root`, which must not exist yet.
pub(crate) fn write_tree(entries: &[Entry], root: &Path) -> LauncherResult<()> {
    fs::create_dir(root).map_err(|e| io(&e))?;
    let mut buffer = vec![0u8; 256 * 1024];
    for entry in entries {
        if !layout::valid_path(&entry.path) {
            return Err(invalid_name());
        }
        let target = root.join(&entry.path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| io(&e))?;
        }
        let mut file = fs::File::create_new(&target).map_err(|e| io(&e))?;
        match &entry.body {
            Body::Bytes(bytes) => file.write_all(bytes).map_err(|e| io(&e))?,
            Body::File(path) => copy_into(path, &mut file, &mut buffer)?,
        }
        file.sync_all().map_err(|e| io(&e))?;
        #[cfg(unix)]
        if entry.executable {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).map_err(|e| io(&e))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
