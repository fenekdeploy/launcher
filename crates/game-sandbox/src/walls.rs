//! Linux: the game's own view of `/run` and `/tmp`.
//!
//! Landlock closes files, but not a `connect` to a socket that has a path: the session
//! bus (`/run/user/<uid>/bus`, through which `systemd-run --user` starts anything), the
//! SSH and GPG agents, Docker's socket. So the child takes a user and mount namespace of
//! its own before Landlock, with an empty `/run` and `/tmp` (tmpfs), and only what a game
//! needs put back in them: the display's and the sound's sockets, the system's resolver
//! and, where they live there, the X11 cookie and NixOS' graphics drivers.
//!
//! Everything is prepared in the launcher's process: the paths as C strings, the maps
//! written as bytes. The child, between `fork` and `exec`, only makes system calls on
//! them and allocates nothing: it clones each kept place (`open_tree`, kernel 5.2) in its
//! new namespace before covering `/run` and `/tmp`, and moves the clones back in after.

use std::ffi::{CString, OsStr};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// What a kept place is.
#[derive(Debug)]
enum Kind {
    /// A folder, put back whole.
    Folder,
    /// A file or a socket.
    File,
    /// A link, made again with the same target.
    Link(CString),
}

#[derive(Debug)]
struct Kept {
    /// The place, the same path inside the walls.
    target: CString,
    kind: Kind,
}

/// At most this many places are kept (the child keeps their clones in an array).
const MAX_KEPT: usize = 64;

// From `linux/mount.h`; the `libc` crate does not name them.
const OPEN_TREE_CLONE: libc::c_uint = 1;
const AT_RECURSIVE: libc::c_uint = 0x8000;
const MOVE_MOUNT_F_EMPTY_PATH: libc::c_uint = 0x4;

/// The walls of one child, ready to take.
#[derive(Debug)]
pub struct Walls {
    uid_map: Vec<u8>,
    gid_map: Vec<u8>,
    /// Folders to make in the new `/run` and `/tmp`, parents first.
    folders: Vec<CString>,
    kept: Vec<Kept>,
    /// The folder that becomes `/tmp` (the run's own, which Landlock lets the game
    /// write), or `None` for an empty tmpfs.
    tmp: Option<CString>,
    /// The folder to stand in again inside the walls: the one taken before them is
    /// out of the new root's reach (Java's `user.dir` would be unreachable).
    cwd: Option<CString>,
}

const SETGROUPS: &[u8] = b"/proc/self/setgroups\0";
const UID_MAP: &[u8] = b"/proc/self/uid_map\0";
const GID_MAP: &[u8] = b"/proc/self/gid_map\0";
const ROOT: &[u8] = b"/\0";
const RUN: &[u8] = b"/run\0";
const TMP: &[u8] = b"/tmp\0";
const TMPFS: &[u8] = b"tmpfs\0";
const RUN_MODE: &[u8] = b"mode=755\0";
const TMP_MODE: &[u8] = b"mode=1777\0";
const DENY: &[u8] = b"deny";

fn c_path(path: &Path) -> io::Result<CString> {
    CString::new(path.as_os_str().as_bytes()).map_err(|_| io::ErrorKind::InvalidInput.into())
}

/// The places a game needs under `/run` and `/tmp`, for the user `uid` with the
/// session's variables as they are now.
pub fn places(uid: u32) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = [
        "/run/systemd/resolve",
        "/run/udev",
        "/run/opengl-driver",
        "/run/opengl-driver-32",
        "/run/current-system",
        "/tmp/.X11-unix",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(format!("/run/user/{uid}")));
    if let Some(display) = std::env::var_os("WAYLAND_DISPLAY") {
        let display = PathBuf::from(display);
        out.push(if display.is_absolute() {
            display
        } else {
            runtime.join(display)
        });
    }
    out.push(runtime.join("pulse/native"));
    out.push(runtime.join("pipewire-0"));
    if let Some(cookie) = std::env::var_os("XAUTHORITY") {
        out.push(PathBuf::from(cookie));
    }
    out.retain(|p| p.starts_with("/run") || p.starts_with("/tmp"));
    out
}

/// Prepares the walls for user `uid` and group `gid`, keeping `places` that exist. `tmp`,
/// a folder, is the game's `/tmp`: Landlock's rules name the real `/tmp`, so a new tmpfs
/// there could not be written. A file under the mount reaches no rule of the folders
/// above `tmp` either, so the ruleset needs a rule on `tmp` itself.
pub fn prepare(uid: u32, gid: u32, places: &[PathBuf], tmp: Option<&Path>) -> io::Result<Walls> {
    let tmp = match tmp {
        Some(tmp) if std::fs::symlink_metadata(tmp)?.is_dir() => Some(c_path(tmp)?),
        Some(_) => return Err(io::ErrorKind::InvalidInput.into()),
        None => None,
    };
    let mut folders: Vec<CString> = Vec::new();
    let mut kept = Vec::new();
    // A place inside another kept place comes with it.
    let existing: Vec<&PathBuf> = places
        .iter()
        .filter(|p| std::fs::symlink_metadata(p).is_ok())
        .collect();
    let inside_another = |place: &&PathBuf| {
        existing
            .iter()
            .any(|other| other != place && place.starts_with(other))
    };
    for place in existing.iter().filter(|p| !inside_another(p)) {
        if !(place.starts_with("/run") || place.starts_with("/tmp"))
            || place.as_path() == Path::new("/run")
            || place.as_path() == Path::new("/tmp")
        {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(place) else {
            continue;
        };
        // Its parents, made empty in the new tmpfs.
        let mut parents: Vec<&Path> = place
            .ancestors()
            .skip(1)
            .take_while(|p| *p != Path::new("/run") && *p != Path::new("/tmp"))
            .collect();
        parents.reverse();
        for parent in parents {
            let parent = c_path(parent)?;
            if !folders.contains(&parent) {
                folders.push(parent);
            }
        }
        if kept
            .iter()
            .any(|k: &Kept| k.target.as_bytes() == place.as_os_str().as_bytes())
        {
            continue;
        }
        if kept.len() == MAX_KEPT {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let target = c_path(place)?;
        let kind = if meta.file_type().is_symlink() {
            Kind::Link(c_path(&std::fs::read_link(place)?)?)
        } else if meta.is_dir() {
            Kind::Folder
        } else {
            Kind::File
        };
        kept.push(Kept { target, kind });
    }
    Ok(Walls {
        uid_map: format!("{uid} {uid} 1\n").into_bytes(),
        gid_map: format!("{gid} {gid} 1\n").into_bytes(),
        folders,
        kept,
        tmp,
        cwd: None,
    })
}

/// The current user and group.
pub fn ids() -> (u32, u32) {
    // SAFETY: plain system calls that cannot fail.
    #[allow(unsafe_code)]
    unsafe {
        (libc::getuid(), libc::getgid())
    }
}

fn check(result: libc::c_int) -> io::Result<()> {
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Writes all of `bytes` to the file at `path` (a C string with its zero).
///
/// # Safety
/// Only system calls; `path` ends with a zero.
#[allow(unsafe_code)]
unsafe fn write_file(path: &[u8], bytes: &[u8]) -> io::Result<()> {
    // SAFETY: as the function says.
    unsafe {
        let fd = libc::open(path.as_ptr().cast(), libc::O_WRONLY | libc::O_CLOEXEC);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let written = libc::write(fd, bytes.as_ptr().cast(), bytes.len());
        libc::close(fd);
        if usize::try_from(written).ok() == Some(bytes.len()) {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

/// A detached copy of the mounts at `path`, for [`move_onto`].
///
/// # Safety
/// As [`Walls::take`].
#[allow(unsafe_code)]
unsafe fn clone_tree(path: &CString) -> io::Result<libc::c_int> {
    // SAFETY: a C string the caller owns.
    let fd = unsafe {
        libc::syscall(
            libc::SYS_open_tree,
            libc::AT_FDCWD,
            path.as_ptr(),
            OPEN_TREE_CLONE
                | libc::O_CLOEXEC as libc::c_uint
                | AT_RECURSIVE
                | libc::AT_SYMLINK_NOFOLLOW as libc::c_uint,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    libc::c_int::try_from(fd).map_err(|_| io::Error::from_raw_os_error(libc::EBADF))
}

/// Moves the clone `fd` onto `target` (a C string with its zero), and closes it.
///
/// # Safety
/// As [`Walls::take`].
#[allow(unsafe_code)]
unsafe fn move_onto(fd: libc::c_int, target: *const libc::c_char) -> io::Result<()> {
    // SAFETY: `target` and an empty string; `fd` is the child's own.
    unsafe {
        let moved = libc::syscall(
            libc::SYS_move_mount,
            fd,
            c"".as_ptr(),
            libc::AT_FDCWD,
            target,
            MOVE_MOUNT_F_EMPTY_PATH,
        );
        let error = io::Error::last_os_error();
        libc::close(fd);
        if moved == 0 { Ok(()) } else { Err(error) }
    }
}

/// Moves the clone `fd` of a kept place onto its target, and closes it.
///
/// # Safety
/// As [`Walls::take`].
#[allow(unsafe_code)]
unsafe fn put_back(fd: libc::c_int, kept: &Kept) -> io::Result<()> {
    // SAFETY: a C string owned by `kept`.
    unsafe { move_onto(fd, kept.target.as_ptr()) }
}

impl Walls {
    /// Takes the walls, in the child between `fork` and `exec`: system calls only, each
    /// checked; the first that fails ends the start with its error.
    ///
    /// # Safety
    /// Call only in the child after `fork`, before `exec`.
    #[allow(unsafe_code)]
    pub unsafe fn take(&self) -> io::Result<()> {
        // SAFETY: every pointer is a C string or a buffer owned by `self`, which lives
        // across the calls, or the array on this stack; nothing is allocated.
        unsafe {
            let mut clones: [libc::c_int; MAX_KEPT] = [-1; MAX_KEPT];
            check(libc::unshare(libc::CLONE_NEWUSER | libc::CLONE_NEWNS))?;
            write_file(SETGROUPS, DENY)?;
            write_file(UID_MAP, &self.uid_map)?;
            write_file(GID_MAP, &self.gid_map)?;
            check(libc::mount(
                std::ptr::null(),
                ROOT.as_ptr().cast(),
                std::ptr::null(),
                libc::MS_REC | libc::MS_PRIVATE,
                std::ptr::null(),
            ))?;
            // Each kept place, cloned while `/run` and `/tmp` still show it.
            for (kept, clone) in self.kept.iter().zip(clones.iter_mut()) {
                if matches!(kept.kind, Kind::Link(_)) {
                    continue;
                }
                *clone = clone_tree(&kept.target)?;
            }
            let tmp_clone = match &self.tmp {
                Some(tmp) => Some(clone_tree(tmp)?),
                None => None,
            };
            for (dir, mode) in [(RUN, RUN_MODE), (TMP, TMP_MODE)] {
                check(libc::mount(
                    TMPFS.as_ptr().cast(),
                    dir.as_ptr().cast(),
                    TMPFS.as_ptr().cast(),
                    libc::MS_NOSUID | libc::MS_NODEV,
                    mode.as_ptr().cast(),
                ))?;
            }
            // The run's own folder over the empty /tmp.
            if let Some(clone) = tmp_clone {
                move_onto(clone, TMP.as_ptr().cast())?;
            }
            for folder in &self.folders {
                check(libc::mkdir(folder.as_ptr(), 0o755))?;
            }
            for (kept, clone) in self.kept.iter().zip(clones) {
                match &kept.kind {
                    Kind::Link(to) => check(libc::symlink(to.as_ptr(), kept.target.as_ptr()))?,
                    Kind::Folder => {
                        check(libc::mkdir(kept.target.as_ptr(), 0o755))?;
                        put_back(clone, kept)?;
                    }
                    Kind::File => {
                        let fd = libc::open(
                            kept.target.as_ptr(),
                            libc::O_CREAT
                                | libc::O_EXCL
                                | libc::O_NOFOLLOW
                                | libc::O_WRONLY
                                | libc::O_CLOEXEC,
                            0o600,
                        );
                        if fd < 0 {
                            return Err(io::Error::last_os_error());
                        }
                        libc::close(fd);
                        put_back(clone, kept)?;
                    }
                }
            }
            if let Some(cwd) = &self.cwd {
                check(libc::chdir(cwd.as_ptr()))?;
            }
        }
        Ok(())
    }

    /// The child stands in `folder` again once inside the walls (`Command::current_dir`
    /// takes it before them).
    pub fn stand_in(mut self, folder: &Path) -> io::Result<Self> {
        self.cwd = Some(c_path(folder)?);
        Ok(self)
    }

    /// The places kept, for the console's words and tests.
    pub fn kept(&self) -> impl Iterator<Item = &OsStr> {
        self.kept
            .iter()
            .map(|k| OsStr::from_bytes(k.target.as_bytes()))
    }
}

/// Whether this system lets a user make the walls (some distributions keep user
/// namespaces from programs without a profile of their own): asked once, with a child
/// that takes them and ends.
pub fn work() -> bool {
    static WORK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *WORK.get_or_init(|| {
        let (uid, gid) = ids();
        let Ok(walls) = prepare(uid, gid, &places(uid), None) else {
            return false;
        };
        let walls = std::sync::Arc::new(walls);
        let mut command = std::process::Command::new("/bin/sh");
        command
            .args(["-c", "true"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        install(&mut command, walls);
        command.status().is_ok_and(|s| s.success())
    })
}

/// Has `command`'s child take `walls` first.
pub fn install(command: &mut std::process::Command, walls: std::sync::Arc<Walls>) {
    use std::os::unix::process::CommandExt;
    // SAFETY: `take` makes only system calls on what `walls` holds, which the closure
    // keeps alive.
    #[allow(unsafe_code)]
    unsafe {
        command.pre_exec(move || walls.take());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bus_and_agents_are_gone_and_the_display_stays() {
        if !work() {
            eprintln!("no user namespaces here: skipped");
            return;
        }
        let (uid, gid) = ids();
        let x11 = Path::new("/tmp/.X11-unix").exists();
        let walls = std::sync::Arc::new(prepare(uid, gid, &places(uid), None).expect("walls"));
        let marker = format!("/tmp/launcher-walls-test-{}", std::process::id());
        std::fs::write(&marker, "x").expect("marker");
        let mut command = std::process::Command::new("/bin/sh");
        let script = format!(
            "test ! -e {marker} && test ! -e /run/user/{uid}/bus && \
             test -w /tmp && {x11}",
            x11 = if x11 {
                "test -d /tmp/.X11-unix"
            } else {
                "true"
            }
        );
        command.args(["-c", &script]);
        install(&mut command, walls);
        let ok = command.status().expect("sh").success();
        let _ = std::fs::remove_file(&marker);
        assert!(ok);
    }

    #[test]
    fn the_runs_own_folder_is_the_tmp() {
        if !work() {
            eprintln!("no user namespaces here: skipped");
            return;
        }
        let (uid, gid) = ids();
        let own = std::env::temp_dir().join(format!("launcher-walls-tmp-{}", std::process::id()));
        std::fs::create_dir_all(&own).expect("folder");
        let walls = std::sync::Arc::new(
            prepare(uid, gid, &places(uid), Some(&own))
                .and_then(|w| w.stand_in(Path::new("/tmp")))
                .expect("walls"),
        );
        let mut command = std::process::Command::new("/bin/sh");
        command
            .args([
                "-c",
                "echo x > /tmp/made-inside && test \"$(/bin/pwd -P)\" = /tmp",
            ])
            .current_dir("/tmp");
        install(&mut command, walls);
        let ok = command.status().expect("sh").success();
        let made = own.join("made-inside").is_file();
        let _ = std::fs::remove_dir_all(&own);
        assert!(ok && made);
    }

    #[test]
    fn a_place_inside_another_comes_with_it() {
        let base = std::env::temp_dir().join(format!("launcher-walls-in-{}", std::process::id()));
        let inner = base.join("game");
        std::fs::create_dir_all(&inner).expect("folders");
        let walls = prepare(
            0,
            0,
            &[inner.clone(), base.clone(), PathBuf::from("/home")],
            None,
        )
        .expect("walls");
        let kept: Vec<_> = walls.kept().map(PathBuf::from).collect();
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(kept, vec![base]);
    }

    #[test]
    fn only_run_and_tmp_places_are_kept() {
        for place in places(1000) {
            assert!(
                place.starts_with("/run") || place.starts_with("/tmp"),
                "{place:?}"
            );
        }
    }
}
