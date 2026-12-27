//! The shared server list: one list of multiplayer servers for every
//! installation. `servers.dat` is the game's own uncompressed NBT file:
//! `{servers: [{name, ip, icon?, acceptTextures?, hidden?}]}`, the same in every
//! version that has it.
//!
//! Before a launch the launcher takes in what the player changed in the game since
//! it last wrote this installation (servers added, renamed or removed) and writes
//! the shared list: the installation's own order first, servers added elsewhere
//! after. The first time an installation is written, its servers join the shared
//! list. Hidden entries (a server joined by a link, which the game keeps out of the
//! list) stay the installation's own. Nothing of the list is logged or sent.
//!
//! A server with a connection code or parameters (Minecraft 26.4) goes to an
//! older installation as its host and port only, which that game understands; the
//! shared list keeps the whole address, so the code is there again in 26.4.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::storage::document::{self, Loaded};
use crate::storage::paths::{DataRoot, InstanceId};

const SERVERS: &str = "servers.dat";
/// The largest `servers.dat` read: icons are a few kilobytes each.
const MAX_FILE: u64 = 4 * 1024 * 1024;
/// The most servers kept in the shared list.
const MAX_SERVERS: usize = 500;
/// The most servers in one installation's file: the shared list and, on the first
/// contact, its own servers the full list could not take.
const MAX_IN_FILE: usize = 2 * MAX_SERVERS;
const MAX_NAME: usize = 256;
/// A whole 26.4 address with its code and parameters (`launch::server`).
const MAX_ADDRESS: usize = 512;
/// A server's picture: a 64×64 PNG in Base64.
const MAX_ICON: usize = 64 * 1024;
/// How deep a file may nest, and how many tags it may have.
const MAX_DEPTH: usize = 16;
const MAX_TAGS: usize = 100_000;

/// One server of the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Server {
    pub name: String,
    pub ip: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The server's resource pack: 1 take, 0 refuse, none ask.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accept_textures: Option<i8>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

impl Server {
    fn key(&self) -> String {
        self.ip.trim().to_ascii_lowercase()
    }

    /// The server as a game that takes no code (`full` false) sees it: a 26.4
    /// address as its host and port.
    fn for_game(&self, full: bool) -> Server {
        match crate::launch::server::parse(&self.ip) {
            Some(address) if !full && !address.is_plain() => Server {
                ip: address.host_port(),
                ..self.clone()
            },
            _ => self.clone(),
        }
    }

    /// Its key as such a game sees it.
    fn game_key(&self, full: bool) -> String {
        self.for_game(full).key()
    }

    fn sound(&self) -> bool {
        !self.ip.trim().is_empty()
            && self.ip.len() <= MAX_ADDRESS
            && self.name.len() <= MAX_NAME
            && self.icon.as_ref().is_none_or(|i| i.len() <= MAX_ICON)
            && !self.ip.chars().any(char::is_control)
            && !self.name.chars().any(|c| c.is_control())
            && self.icon.as_ref().is_none_or(|i| {
                i.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
            })
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct List {
    schema_version: u64,
    #[serde(default)]
    servers: Vec<Server>,
}

impl List {
    fn new(servers: Vec<Server>) -> Self {
        Self {
            schema_version: document::SCHEMA_VERSION,
            servers,
        }
    }
}

fn kept_path(root: &DataRoot) -> PathBuf {
    root.path().join("game-servers.json")
}

fn written_path(root: &DataRoot, id: InstanceId) -> PathBuf {
    root.instance_dir(id).join("game-servers.json")
}

/// Forgets what the launcher last wrote into the installation's list: done while
/// it keeps a list of its own, so its return to the shared one only adds its
/// servers and never reads what it dropped meanwhile as removed for everyone.
pub fn forget_written(root: &DataRoot, id: InstanceId) {
    let _ = std::fs::remove_file(written_path(root, id));
}

fn load(path: &Path) -> Option<Vec<Server>> {
    match document::load_limited::<List>(path, None, 2 * MAX_FILE) {
        Ok(Loaded::Valid(list) | Loaded::RecoveredFromBackup { value: list, .. }) => Some(
            list.servers
                .into_iter()
                .filter(Server::sound)
                .take(MAX_SERVERS)
                .collect(),
        ),
        _ => None,
    }
}

fn save(path: &Path, servers: &[Server]) -> io::Result<()> {
    document::save(path, &List::new(servers.to_vec()), None)
}

/// The installation's servers: `Ok(None)` without a file, an error for one not to
/// be touched.
/// The game in the sandbox may swap the file at any time: it is opened once,
/// without following a link or waiting on a pipe, and read from that handle up to a
/// bound.
pub fn read(game: &Path) -> io::Result<Option<Vec<Server>>> {
    let Some(bytes) = crate::storage::plain::read_bytes(game, Path::new(SERVERS), MAX_FILE)
        .map_err(|_| io::Error::other("servers.dat is not a plain file"))?
    else {
        return Ok(None);
    };
    parse(&bytes)
        .map(Some)
        .ok_or_else(|| io::Error::other("servers.dat is not understood"))
}

fn write(game: &Path, servers: &[Server]) -> io::Result<()> {
    std::fs::create_dir_all(game)?;
    crate::storage::atomic::write(&game.join(SERVERS), &encode(servers))
}

/// Takes in what changed in the installation since the launcher wrote it. `full`:
/// the installation's game takes whole 26.4 addresses; an older one's entries are
/// matched to the shared list by host and port, and a renamed one keeps its code.
fn take_back(root: &DataRoot, id: InstanceId, kept: &mut Vec<Server>, full: bool) -> bool {
    let path = written_path(root, id);
    let Some(written) = load(&path) else {
        return false;
    };
    let Ok(Some(now)) = read(&root.game_dir(id)) else {
        return false;
    };
    let now: Vec<Server> = now.into_iter().filter(|s| !s.hidden).collect();
    let mut changed = false;
    // Removed in the game.
    for gone in written
        .iter()
        .filter(|w| !now.iter().any(|n| n.key() == w.key()))
    {
        let before = kept.len();
        kept.retain(|k| k.game_key(full) != gone.key());
        changed |= kept.len() != before;
    }
    for server in &now {
        match written.iter().find(|w| w.key() == server.key()) {
            // Renamed, or its resource pack answered, in the game.
            Some(was) if was != server => {
                if let Some(k) = kept.iter_mut().find(|k| k.game_key(full) == server.key()) {
                    *k = Server {
                        ip: if k.key() == server.key() {
                            server.ip.clone()
                        } else {
                            k.ip.clone()
                        },
                        ..server.clone()
                    };
                    changed = true;
                }
            }
            Some(_) => {}
            // Added in the game.
            None => {
                if !kept.iter().any(|k| k.game_key(full) == server.key())
                    && kept.len() < MAX_SERVERS
                {
                    kept.push(server.clone());
                    changed = true;
                }
            }
        }
    }
    // Moved in the game: the servers it has keep their places in the shared list
    // and take its order there.
    let order: Vec<&Server> = now
        .iter()
        .filter(|n| written.iter().any(|w| w.key() == n.key()))
        .collect();
    let was: Vec<&Server> = written
        .iter()
        .filter(|w| order.iter().any(|n| n.key() == w.key()))
        .collect();
    if order
        .iter()
        .map(|n| n.key())
        .ne(was.iter().map(|w| w.key()))
    {
        let places: Vec<usize> = kept
            .iter()
            .enumerate()
            .filter(|(_, k)| order.iter().any(|n| n.key() == k.game_key(full)))
            .map(|(index, _)| index)
            .collect();
        let mut moved: Vec<Server> = Vec::with_capacity(places.len());
        for n in &order {
            if let Some(k) = kept.iter().find(|k| k.game_key(full) == n.key())
                && !moved.iter().any(|m| m.key() == k.key())
            {
                moved.push(k.clone());
            }
        }
        if moved.len() == places.len() {
            for (place, server) in places.into_iter().zip(moved) {
                kept[place] = server;
            }
            changed = true;
        }
    }
    let _ = save(&path, &now);
    changed
}

/// The list the installation gets. On the first contact (`keep_own`): its own
/// servers in its order and with the shared names, its hidden ones, then the shared
/// ones it lacks, and none of its own is dropped, even one the full shared list
/// could not take. Later: the shared list in its order, with the
/// installation's hidden servers where they were.
fn merged(own: &[Server], kept: &[Server], keep_own: bool) -> Vec<Server> {
    let mut out: Vec<Server> = Vec::new();
    if !keep_own {
        for k in kept {
            if !out.iter().any(|o| o.key() == k.key()) {
                out.push(k.clone());
            }
        }
        for (index, server) in own.iter().enumerate().filter(|(_, s)| s.hidden) {
            out.insert(index.min(out.len()), server.clone());
        }
        return out;
    }
    for server in own {
        if server.hidden || !kept.iter().any(|k| k.key() == server.key()) {
            out.push(server.clone());
        } else if let Some(k) = kept.iter().find(|k| k.key() == server.key())
            && !out.iter().any(|o| o.key() == k.key() && !o.hidden)
        {
            out.push(k.clone());
        }
    }
    for k in kept {
        if !out.iter().any(|o| o.key() == k.key() && !o.hidden) {
            out.push(k.clone());
        }
    }
    out
}

/// Writes the shared list into the installation's `servers.dat` before it starts.
/// `full`: its game takes whole 26.4 addresses (`launch::server::takes_params`).
pub fn before_launch(
    root: &DataRoot,
    id: InstanceId,
    seed: &[InstanceId],
    full: bool,
) -> io::Result<bool> {
    let _one = crate::sync::lock(&super::KEPT);
    let path = kept_path(root);
    let loaded = load(&path);
    let mut changed = loaded.is_none();
    let mut kept = loaded.unwrap_or_default();
    if changed {
        // The first time: the most recently played installation's list.
        for from in seed.iter().filter(|from| **from != id) {
            if let Ok(Some(list)) = read(&root.game_dir(*from)) {
                kept = list
                    .into_iter()
                    .filter(|s| !s.hidden && s.sound())
                    .collect();
                kept.truncate(MAX_SERVERS);
                break;
            }
        }
    }
    let first = !written_path(root, id).is_file();
    changed |= take_back(root, id, &mut kept, full);
    let game = root.game_dir(id);
    let own = read(&game)?.unwrap_or_default();
    if first {
        // Its servers join the shared list.
        for server in own.iter().filter(|s| !s.hidden && s.sound()) {
            if !kept.iter().any(|k| k.game_key(full) == server.key()) && kept.len() < MAX_SERVERS {
                kept.push(server.clone());
                changed = true;
            }
        }
    }
    if changed {
        save(&path, &kept)?;
    }
    let given: Vec<Server> = kept.iter().map(|k| k.for_game(full)).collect();
    let list = merged(&own, &given, first);
    let wrote = list != own;
    if wrote {
        write(&game, &list)?;
    }
    let shown: Vec<Server> = list.into_iter().filter(|s| !s.hidden).collect();
    save(&written_path(root, id), &shown)?;
    Ok(wrote)
}

/// After the game: servers added, renamed or removed there go to the shared list.
pub fn after_exit(root: &DataRoot, id: InstanceId, full: bool) {
    let _one = crate::sync::lock(&super::KEPT);
    let path = kept_path(root);
    let Some(mut kept) = load(&path) else {
        return;
    };
    if take_back(root, id, &mut kept, full) {
        let _ = save(&path, &kept);
    }
}

/// The most characters of a name the launcher gives a server, as the game's own
/// "Add a server" screen.
const MAX_GIVEN_NAME: usize = 64;

/// A server of the shared list as "Favourites" show it: the address whole, the
/// picture only when it is a 64×64 PNG.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    pub name: String,
    pub address: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

impl Shown {
    fn of(server: &Server) -> Self {
        Self {
            name: server.name.clone(),
            address: server.ip.clone(),
            icon: server.icon.clone().filter(|icon| picture(icon)),
        }
    }
}

/// A server's picture as the game takes it: a PNG of 64×64 in Base64.
pub fn picture(icon: &str) -> bool {
    use base64::Engine as _;
    if icon.len() > MAX_ICON {
        return false;
    }
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(icon) else {
        return false;
    };
    // The signature, then the IHDR chunk with its width and height.
    bytes.len() > 24
        && bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        && &bytes[12..16] == b"IHDR"
        && bytes[16..20] == 64u32.to_be_bytes()
        && bytes[20..24] == 64u32.to_be_bytes()
}

/// The kept list, or while there is none the one `before_launch` would begin with:
/// the most recently played installation's. `bool`: it came from there.
fn kept_or_first(root: &DataRoot, seed: &[InstanceId]) -> (Vec<Server>, bool) {
    if let Some(kept) = load(&kept_path(root)) {
        return (kept, false);
    }
    for from in seed {
        if let Ok(Some(list)) = read(&root.game_dir(*from)) {
            let mut kept: Vec<Server> = list
                .into_iter()
                .filter(|s| !s.hidden && s.sound())
                .collect();
            kept.truncate(MAX_SERVERS);
            return (kept, true);
        }
    }
    (Vec::new(), true)
}

/// The shared list for "Favourites", in its order. `seed`: the installations
/// played most recently first, for the list there is not yet.
pub fn shown(root: &DataRoot, seed: &[InstanceId]) -> Vec<Shown> {
    let _one = crate::sync::lock(&super::KEPT);
    kept_or_first(root, seed).0.iter().map(Shown::of).collect()
}

/// A change of a server list from the launcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    /// A server at the end, unless one at the same address is there.
    Add { name: String, address: String },
    /// The server at this address.
    Remove { address: String, row: Option<usize> },
    /// A new name for the server at this address; none is the game's own.
    Rename {
        address: String,
        name: String,
        row: Option<usize>,
    },
    /// The server at this address to place `to` among the shown ones, counted from 0
    /// after it is taken out; past the end is the end.
    Move {
        address: String,
        to: usize,
        row: Option<usize>,
    },
}

// `row`: the server's place among those the list shows, counted from 0, when the
// player picked one row: a list can hold one address twice, and the row picked is
// the one changed. A row that no longer holds the address falls back to the first.

/// What [`edit`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edited {
    Changed,
    /// Already so: the server was there, or was not.
    Same,
    /// The list holds [`MAX_SERVERS`]; nothing was added.
    Full,
}

/// A name the launcher gives a server: without control characters and marks that
/// turn text, at most [`MAX_GIVEN_NAME`] characters; none is the game's own.
fn given_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(
                    c,
                    '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
                )
        })
        .collect();
    let clean: String = clean.trim().chars().take(MAX_GIVEN_NAME).collect();
    if clean.is_empty() {
        "Minecraft Server".to_owned()
    } else {
        clean
    }
}

fn refused(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, why.to_owned())
}

/// Applies `change` to `list`. Hidden entries (the game's own, such as quick play)
/// are never touched or counted as places, and keep where they are.
fn apply(list: &mut Vec<Server>, change: &Edit) -> io::Result<Edited> {
    let at = |list: &[Server], address: &str, row: &Option<usize>| {
        let key = address.trim().to_ascii_lowercase();
        let picked = row.and_then(|row| {
            list.iter()
                .enumerate()
                .filter(|(_, k)| !k.hidden && k.sound())
                .nth(row)
                .filter(|(_, k)| k.key() == key)
                .map(|(index, _)| index)
        });
        picked.or_else(|| list.iter().position(|k| !k.hidden && k.key() == key))
    };
    Ok(match change {
        Edit::Add { name, address } => {
            let address = address.trim();
            if crate::launch::server::parse(address).is_none() {
                return Err(refused("not a server address"));
            }
            let server = Server {
                name: given_name(name),
                ip: address.to_owned(),
                icon: None,
                accept_textures: None,
                hidden: false,
            };
            if !server.sound() {
                return Err(refused("not a server"));
            }
            if list.iter().any(|k| k.key() == server.key()) {
                Edited::Same
            } else if list.len() >= MAX_SERVERS {
                Edited::Full
            } else {
                list.push(server);
                Edited::Changed
            }
        }
        Edit::Remove { address, row } => match at(list, address, row) {
            Some(index) => {
                list.remove(index);
                Edited::Changed
            }
            None => Edited::Same,
        },
        Edit::Rename { address, name, row } => {
            let name = given_name(name);
            match at(list, address, row) {
                Some(index) if list[index].name != name => {
                    list[index].name = name;
                    Edited::Changed
                }
                _ => Edited::Same,
            }
        }
        Edit::Move { address, to, row } => {
            let Some(from) = at(list, address, row) else {
                return Ok(Edited::Same);
            };
            let shown_before = list[..from].iter().filter(|k| !k.hidden).count();
            if shown_before == *to {
                return Ok(Edited::Same);
            }
            let server = list.remove(from);
            // The place of the shown server now `to`-th, or after the last shown one.
            let mut seen = 0;
            let mut place = None;
            for (index, k) in list.iter().enumerate() {
                if k.hidden {
                    continue;
                }
                if seen == *to {
                    place = Some(index);
                    break;
                }
                seen += 1;
            }
            let place = place.unwrap_or_else(|| {
                list.iter()
                    .rposition(|k| !k.hidden)
                    .map_or(list.len(), |last| last + 1)
            });
            if place == from {
                list.insert(from, server);
                return Ok(Edited::Same);
            }
            list.insert(place, server);
            Edited::Changed
        }
    })
}

/// Changes the shared list. A game that runs now gets it with its next start: its
/// file is never written here, and [`take_back`] compares that game's file with what
/// the launcher wrote into it, not with this list, so the change outlives its exit.
pub fn edit(root: &DataRoot, seed: &[InstanceId], change: &Edit) -> io::Result<Edited> {
    let _one = crate::sync::lock(&super::KEPT);
    let (mut kept, first) = kept_or_first(root, seed);
    let done = apply(&mut kept, change)?;
    if done == Edited::Changed || first && done != Edited::Full {
        save(&kept_path(root), &kept)?;
    }
    Ok(done)
}

/// The installation's own servers (stage 5), for one that does not take the
/// shared list: its `servers.dat` as the game's menu shows it, without the hidden ones.
pub fn own_shown(game: &Path) -> io::Result<Vec<Shown>> {
    Ok(read(game)?
        .unwrap_or_default()
        .iter()
        .filter(|s| !s.hidden && s.sound())
        .take(MAX_SERVERS)
        .map(Shown::of)
        .collect())
}

/// Changes the installation's own `servers.dat`, only while its game does not run (the
/// game writes the file itself). A file the launcher does not understand is left alone.
pub fn edit_own(game: &Path, change: &Edit) -> io::Result<Edited> {
    let mut list = read(game)?.unwrap_or_default();
    let done = apply(&mut list, change)?;
    if done == Edited::Changed {
        write(game, &list)?;
    }
    Ok(done)
}

// The NBT the file holds. Only what `servers.dat` needs is read; any other tag is
// stepped over within the limits.

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    tags: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(n)?;
        let part = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(part)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }

    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_be_bytes([b[0], b[1]]))
    }

    fn len(&mut self) -> Option<usize> {
        let b = self.take(4)?;
        usize::try_from(i32::from_be_bytes([b[0], b[1], b[2], b[3]])).ok()
    }

    fn text(&mut self) -> Option<String> {
        let n = usize::from(self.u16()?);
        from_java(self.take(n)?)
    }

    fn count(&mut self) -> Option<()> {
        self.tags += 1;
        (self.tags <= MAX_TAGS).then_some(())
    }

    /// Steps over one payload of `kind`.
    fn skip(&mut self, kind: u8, depth: usize) -> Option<()> {
        self.count()?;
        if depth > MAX_DEPTH {
            return None;
        }
        match kind {
            1 => self.take(1).map(drop),
            2 => self.take(2).map(drop),
            3 | 5 => self.take(4).map(drop),
            4 | 6 => self.take(8).map(drop),
            7 => {
                let n = self.len()?;
                self.take(n).map(drop)
            }
            8 => {
                let n = usize::from(self.u16()?);
                self.take(n).map(drop)
            }
            9 => {
                let inner = self.u8()?;
                let n = self.len()?;
                if n > 0 && inner == 0 || n > MAX_TAGS {
                    return None;
                }
                for _ in 0..n {
                    self.skip(inner, depth + 1)?;
                }
                Some(())
            }
            10 => loop {
                let inner = self.u8()?;
                if inner == 0 {
                    return Some(());
                }
                let n = usize::from(self.u16()?);
                self.take(n)?;
                self.skip(inner, depth + 1)?;
            },
            11 => {
                let n = self.len()?;
                self.take(n.checked_mul(4)?).map(drop)
            }
            12 => {
                let n = self.len()?;
                self.take(n.checked_mul(8)?).map(drop)
            }
            _ => None,
        }
    }

    fn server(&mut self) -> Option<Server> {
        let mut server = Server {
            name: String::new(),
            ip: String::new(),
            icon: None,
            accept_textures: None,
            hidden: false,
        };
        loop {
            self.count()?;
            let kind = self.u8()?;
            if kind == 0 {
                return Some(server);
            }
            let name = self.text()?;
            match (kind, name.as_str()) {
                (8, "name") => server.name = self.text()?,
                (8, "ip") => server.ip = self.text()?,
                (8, "icon") => server.icon = Some(self.text()?),
                (1, "acceptTextures") => server.accept_textures = Some(self.u8()?.cast_signed()),
                (1, "hidden") => server.hidden = self.u8()? != 0,
                _ => self.skip(kind, 2)?,
            }
        }
    }
}

/// The servers of a `servers.dat`; `None` for a file that is not one.
pub fn parse(bytes: &[u8]) -> Option<Vec<Server>> {
    let mut r = Reader {
        bytes,
        at: 0,
        tags: 0,
    };
    if r.u8()? != 10 {
        return None;
    }
    r.text()?;
    let mut servers = Vec::new();
    loop {
        r.count()?;
        let kind = r.u8()?;
        if kind == 0 {
            break;
        }
        let name = r.text()?;
        if kind == 9 && name == "servers" {
            let inner = r.u8()?;
            let n = r.len()?;
            if n > 0 && inner != 10 || n > MAX_TAGS {
                return None;
            }
            for _ in 0..n {
                let server = r.server()?;
                if server.sound() && servers.len() < MAX_IN_FILE {
                    servers.push(server);
                }
            }
        } else {
            r.skip(kind, 1)?;
        }
    }
    Some(servers)
}

/// The file the game reads.
pub fn encode(servers: &[Server]) -> Vec<u8> {
    let mut out = vec![10, 0, 0, 9];
    put_text(&mut out, "servers");
    out.push(10);
    let servers = &servers[..servers.len().min(MAX_IN_FILE)];
    let n = i32::try_from(servers.len()).unwrap_or(i32::MAX);
    out.extend_from_slice(&n.to_be_bytes());
    for server in servers {
        put_string(&mut out, "name", &server.name);
        put_string(&mut out, "ip", &server.ip);
        if let Some(icon) = &server.icon {
            put_string(&mut out, "icon", icon);
        }
        if let Some(accept) = server.accept_textures {
            out.push(1);
            put_text(&mut out, "acceptTextures");
            out.push(accept.cast_unsigned());
        }
        if server.hidden {
            out.push(1);
            put_text(&mut out, "hidden");
            out.push(1);
        }
        out.push(0);
    }
    out.push(0);
    out
}

fn put_string(out: &mut Vec<u8>, name: &str, value: &str) {
    out.push(8);
    put_text(out, name);
    put_text(out, value);
}

/// A string as Java writes it: its length, then "modified UTF-8".
fn put_text(out: &mut Vec<u8>, text: &str) {
    let java = to_java(text);
    // Every kept string is far shorter than 65535 bytes.
    let n = u16::try_from(java.len()).unwrap_or(u16::MAX);
    out.extend_from_slice(&n.to_be_bytes());
    out.extend_from_slice(&java[..usize::from(n)]);
}

/// Java's "modified UTF-8": NUL as two bytes, characters beyond U+FFFF as two
/// three-byte halves.
fn to_java(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for unit in text.encode_utf16() {
        match unit {
            0x0001..=0x007f => out.push(unit as u8),
            0x0000 | 0x0080..=0x07ff => {
                out.push(0xc0 | (unit >> 6) as u8);
                out.push(0x80 | (unit & 0x3f) as u8);
            }
            _ => {
                out.push(0xe0 | (unit >> 12) as u8);
                out.push(0x80 | ((unit >> 6) & 0x3f) as u8);
                out.push(0x80 | (unit & 0x3f) as u8);
            }
        }
    }
    out
}

fn from_java(bytes: &[u8]) -> Option<String> {
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let a = bytes[i];
        if a & 0x80 == 0 {
            units.push(u16::from(a));
            i += 1;
        } else if a & 0xe0 == 0xc0 {
            let b = *bytes.get(i + 1)?;
            if b & 0xc0 != 0x80 {
                return None;
            }
            units.push((u16::from(a & 0x1f) << 6) | u16::from(b & 0x3f));
            i += 2;
        } else if a & 0xf0 == 0xe0 {
            let (b, c) = (*bytes.get(i + 1)?, *bytes.get(i + 2)?);
            if b & 0xc0 != 0x80 || c & 0xc0 != 0x80 {
                return None;
            }
            units.push(
                (u16::from(a & 0x0f) << 12) | (u16::from(b & 0x3f) << 6) | u16::from(c & 0x3f),
            );
            i += 3;
        } else {
            return None;
        }
    }
    String::from_utf16(&units).ok()
}
