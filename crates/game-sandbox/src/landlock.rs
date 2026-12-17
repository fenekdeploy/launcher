//! Landlock (Linux 5.13 on; TCP from 6.7, signals from 6.12).
//!
//! [`prepare`] makes the ruleset in the launcher's process: it opens each allowed path
//! and adds a rule for it. [`Prepared::apply_to`] has the child process take it before
//! `exec`, with two system calls and no allocation, as `pre_exec` requires. What the
//! kernel does not know stays open: the ruleset asks only for the rights of the ABI the
//! kernel reports.

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;

use crate::{Access, Rules};

const CREATE_RULESET_VERSION: u32 = 1;
const RULE_PATH_BENEATH: u32 = 1;

const EXECUTE: u64 = 1 << 0;
const WRITE_FILE: u64 = 1 << 1;
const READ_FILE: u64 = 1 << 2;
const READ_DIR: u64 = 1 << 3;
const REMOVE_DIR: u64 = 1 << 4;
const REMOVE_FILE: u64 = 1 << 5;
const MAKE_CHAR: u64 = 1 << 6;
const MAKE_DIR: u64 = 1 << 7;
const MAKE_REG: u64 = 1 << 8;
const MAKE_SOCK: u64 = 1 << 9;
const MAKE_FIFO: u64 = 1 << 10;
const MAKE_BLOCK: u64 = 1 << 11;
const MAKE_SYM: u64 = 1 << 12;
/// ABI 2.
const REFER: u64 = 1 << 13;
/// ABI 3.
const TRUNCATE: u64 = 1 << 14;
/// ABI 5.
const IOCTL_DEV: u64 = 1 << 15;

/// ABI 4.
const NET_BIND_TCP: u64 = 1 << 0;
const NET_CONNECT_TCP: u64 = 1 << 1;
/// ABI 6: no signals to processes outside the sandbox (the launcher, the desktop).
/// Abstract unix sockets are not scoped: X11's library tries the server's abstract
/// socket first and gives up, without its socket file, when refused (real game,
/// 2026-11-17).
const SCOPE_SIGNAL: u64 = 1 << 1;

/// The rights a file (not a folder) can carry in a rule.
const FILE_RIGHTS: u64 = EXECUTE | WRITE_FILE | READ_FILE | TRUNCATE | IOCTL_DEV;

#[repr(C)]
struct RulesetAttr {
    handled_access_fs: u64,
    handled_access_net: u64,
    scoped: u64,
}

#[repr(C, packed)]
struct PathBeneathAttr {
    allowed_access: u64,
    parent_fd: i32,
}

/// The file rights this ABI knows.
fn fs_rights(abi: u32) -> u64 {
    let mut rights = EXECUTE
        | WRITE_FILE
        | READ_FILE
        | READ_DIR
        | REMOVE_DIR
        | REMOVE_FILE
        | MAKE_CHAR
        | MAKE_DIR
        | MAKE_REG
        | MAKE_SOCK
        | MAKE_FIFO
        | MAKE_BLOCK
        | MAKE_SYM;
    if abi >= 2 {
        rights |= REFER;
    }
    if abi >= 3 {
        rights |= TRUNCATE;
    }
    if abi >= 5 {
        rights |= IOCTL_DEV;
    }
    rights
}

fn wanted(access: Access) -> u64 {
    match access {
        Access::Read => READ_FILE | READ_DIR,
        Access::ReadExec => READ_FILE | READ_DIR | EXECUTE,
        Access::ReadWrite => u64::MAX,
        Access::Device => READ_FILE | READ_DIR | WRITE_FILE | TRUNCATE | IOCTL_DEV,
    }
}

/// The Landlock ABI of this kernel; `None` where it has none or it is turned off.
pub fn abi() -> Option<u32> {
    // SAFETY: the version query takes no attribute (a null pointer, size 0) and returns
    // a number, never a descriptor.
    #[allow(unsafe_code)]
    let version = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            std::ptr::null::<RulesetAttr>(),
            0usize,
            CREATE_RULESET_VERSION,
        )
    };
    u32::try_from(version).ok().filter(|v| *v >= 1)
}

/// The walls mount a new procfs on `/proc` in the game ([`crate::walls`]): a rule on the
/// launcher's `/proc` does not reach into it, so the child adds the same rule again on
/// what it then finds there.
const PROC: &[u8] = b"/proc\0";

/// A ruleset ready for one child process.
#[derive(Debug)]
pub struct Prepared {
    ruleset: OwnedFd,
    abi: u32,
    network_closed: bool,
    /// The rights of the rule on `/proc`, added again in the child; 0 for none.
    proc_rights: u64,
}

impl Prepared {
    /// The kernel's Landlock ABI the rules were made for.
    pub fn abi(&self) -> u32 {
        self.abi
    }

    /// Whether TCP is closed: asked for, and the kernel can (ABI 4 on).
    pub fn network_closed(&self) -> bool {
        self.network_closed
    }

    /// The child takes the rules before `exec`; they hold for everything it starts.
    pub fn apply_to(self, command: &mut Command) {
        let ruleset = self.ruleset;
        let proc_rights = self.proc_rights;
        let take = move || {
            // SAFETY: plain system calls on integers, a static C string and a descriptor
            // this closure owns; failure is reported by -1. Nothing is allocated.
            #[allow(unsafe_code)]
            let done = unsafe {
                if proc_rights != 0 {
                    // The rule on the launcher's /proc stays: where the child found no
                    // new one, the same rule is only added twice.
                    let fd = libc::open(PROC.as_ptr().cast(), libc::O_PATH | libc::O_CLOEXEC);
                    if fd >= 0 {
                        let attr = PathBeneathAttr {
                            allowed_access: proc_rights,
                            parent_fd: fd,
                        };
                        libc::syscall(
                            libc::SYS_landlock_add_rule,
                            ruleset.as_raw_fd(),
                            RULE_PATH_BENEATH,
                            &raw const attr,
                            0u32,
                        );
                        libc::close(fd);
                    }
                }
                libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0
                    && libc::syscall(libc::SYS_landlock_restrict_self, ruleset.as_raw_fd(), 0u32)
                        == 0
            };
            if done {
                Ok(())
            } else {
                Err(io::Error::last_os_error())
            }
        };
        // SAFETY: `take` runs in the child between fork and exec and is safe there: two
        // system calls, no allocation, no lock.
        #[allow(unsafe_code)]
        unsafe {
            command.pre_exec(take);
        }
    }
}

/// Makes the ruleset for `rules`. `Ok(None)`: this kernel has no Landlock. A path that
/// does not exist or cannot be opened is left out; a file gets only the rights a file can carry.
pub fn prepare(rules: &Rules) -> io::Result<Option<Prepared>> {
    let Some(abi) = abi() else {
        return Ok(None);
    };
    let handled = fs_rights(abi);
    let network_closed = !rules.network && abi >= 4;
    let attr = RulesetAttr {
        handled_access_fs: handled,
        handled_access_net: if network_closed {
            NET_BIND_TCP | NET_CONNECT_TCP
        } else {
            0
        },
        scoped: if abi >= 6 { SCOPE_SIGNAL } else { 0 },
    };
    // Older ABIs take the attribute without the fields they do not know.
    let size = match abi {
        1..=3 => 8,
        4 | 5 => 16,
        _ => std::mem::size_of::<RulesetAttr>(),
    };
    // SAFETY: `attr` lives across the call and `size` is no more than its size.
    #[allow(unsafe_code)]
    let fd = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            &attr as *const RulesetAttr,
            size,
            0u32,
        )
    };
    let fd = i32::try_from(fd)
        .ok()
        .filter(|fd| *fd >= 0)
        .ok_or_else(io::Error::last_os_error)?;
    // SAFETY: the kernel just returned this descriptor and nothing else owns it.
    #[allow(unsafe_code)]
    let ruleset = unsafe { OwnedFd::from_raw_fd(fd) };
    let mut proc_rights = 0;
    for (path, access) in &rules.paths {
        add_path(&ruleset, path, wanted(*access) & handled)?;
        if path.as_os_str().as_encoded_bytes() == &PROC[..PROC.len() - 1] {
            proc_rights |= wanted(*access) & handled;
        }
    }
    Ok(Some(Prepared {
        ruleset,
        abi,
        network_closed,
        proc_rights,
    }))
}

fn add_path(ruleset: &OwnedFd, path: &Path, rights: u64) -> io::Result<()> {
    let file = match std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_CLOEXEC)
        .open(path)
    {
        Ok(file) => file,
        // A place that cannot be opened (missing, a folder above it closed to the
        // player, a file where a folder was named, a loop of links) gets no rule: the
        // ruleset only allows, so one rule fewer never opens more.
        Err(_) => return Ok(()),
    };
    let rights = if file.metadata()?.is_dir() {
        rights
    } else {
        rights & FILE_RIGHTS
    };
    if rights == 0 {
        return Ok(());
    }
    let attr = PathBeneathAttr {
        allowed_access: rights,
        parent_fd: file.as_raw_fd(),
    };
    // SAFETY: both descriptors are open for the call and `attr` lives across it.
    #[allow(unsafe_code)]
    let done = unsafe {
        libc::syscall(
            libc::SYS_landlock_add_rule,
            ruleset.as_raw_fd(),
            RULE_PATH_BENEATH,
            &attr as *const PathBeneathAttr,
            0u32,
        )
    };
    if done == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;

    fn sh(rules: &Rules, script: &str) -> Option<bool> {
        let prepared = prepare(rules).expect("ruleset")?;
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", script])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        prepared.apply_to(&mut command);
        Some(command.status().expect("sh starts").success())
    }

    fn system() -> Vec<(std::path::PathBuf, Access)> {
        ["/bin", "/usr", "/lib", "/lib64", "/etc"]
            .iter()
            .map(|p| (p.into(), Access::ReadExec))
            .chain([("/dev".into(), Access::Device)])
            .collect()
    }

    #[test]
    fn a_place_that_cannot_be_opened_is_left_out() {
        let Some(_) = abi() else {
            eprintln!("no Landlock here: skipped");
            return;
        };
        let own = tempfile::tempdir().expect("own");
        let file = own.path().join("file");
        std::fs::write(&file, "x").expect("file");
        let mut paths = system();
        // A file where a folder is named, a loop of links, and a place that is gone.
        paths.push((file.join("below"), Access::ReadWrite));
        let a = own.path().join("a");
        std::os::unix::fs::symlink(own.path().join("b"), &a).expect("link");
        std::os::unix::fs::symlink(&a, own.path().join("b")).expect("link");
        paths.push((a, Access::ReadWrite));
        paths.push((own.path().join("gone"), Access::ReadWrite));
        let rules = Rules {
            paths,
            network: true,
        };
        assert_eq!(sh(&rules, "true"), Some(true));
        assert_eq!(
            sh(&rules, &format!("read x < {}", file.display())),
            Some(false)
        );
    }

    #[test]
    fn only_the_allowed_folders_are_reached() {
        eprintln!("Landlock ABI here: {:?}", abi());
        let Some(_) = abi() else {
            eprintln!("no Landlock here: skipped");
            return;
        };
        let own = tempfile::tempdir().expect("own");
        let other = tempfile::tempdir().expect("other");
        std::fs::write(other.path().join("secret"), "x").expect("secret");
        std::fs::write(own.path().join("mine"), "x").expect("mine");
        let mut paths = system();
        paths.push((own.path().into(), Access::ReadWrite));
        let rules = Rules {
            paths,
            network: true,
        };
        let own_dir = own.path().display();
        let other_dir = other.path().display();
        assert_eq!(sh(&rules, &format!("cat {own_dir}/mine")), Some(true));
        assert_eq!(sh(&rules, &format!("echo y > {own_dir}/new")), Some(true));
        assert_eq!(sh(&rules, &format!("cat {other_dir}/secret")), Some(false));
        assert_eq!(sh(&rules, &format!("ls {other_dir}")), Some(false));
        assert_eq!(
            sh(&rules, &format!("echo y > {other_dir}/evil.jar")),
            Some(false)
        );
        assert!(!other.path().join("evil.jar").exists());
        // A program the game starts is held too.
        assert_eq!(
            sh(&rules, &format!("/bin/sh -c 'cat {other_dir}/secret'")),
            Some(false)
        );
    }

    #[test]
    fn read_only_folders_take_no_writes() {
        let Some(_) = abi() else { return };
        let shared = tempfile::tempdir().expect("shared");
        std::fs::write(shared.path().join("lib.jar"), "x").expect("jar");
        let mut paths = system();
        paths.push((shared.path().into(), Access::Read));
        let rules = Rules {
            paths,
            network: true,
        };
        let dir = shared.path().display();
        assert_eq!(sh(&rules, &format!("cat {dir}/lib.jar")), Some(true));
        assert_eq!(sh(&rules, &format!("echo y >> {dir}/lib.jar")), Some(false));
        assert_eq!(sh(&rules, &format!("rm {dir}/lib.jar")), Some(false));
        assert!(shared.path().join("lib.jar").exists());
    }

    #[test]
    fn a_read_only_file_cannot_be_linked_into_the_writable_folder() {
        let Some(_) = abi() else { return };
        let shared = tempfile::tempdir().expect("shared");
        let own = tempfile::tempdir().expect("own");
        std::fs::write(shared.path().join("lib.jar"), "x").expect("jar");
        std::fs::create_dir(own.path().join("sub")).expect("sub");
        std::fs::write(own.path().join("mine"), "x").expect("mine");
        let mut paths = system();
        paths.push((shared.path().into(), Access::Read));
        paths.push((own.path().into(), Access::ReadWrite));
        let rules = Rules {
            paths,
            network: true,
        };
        let (store, game) = (shared.path().display(), own.path().display());
        // A link from the store would let the game write the store's file through it.
        assert_eq!(
            sh(&rules, &format!("ln {store}/lib.jar {game}/x.jar")),
            Some(false)
        );
        assert_eq!(
            sh(&rules, &format!("mv {store}/lib.jar {game}/x.jar")),
            Some(false)
        );
        assert!(!own.path().join("x.jar").exists());
        assert_eq!(
            std::fs::read(shared.path().join("lib.jar")).expect("jar"),
            b"x"
        );
        // Within the game's folder files still move between folders.
        assert_eq!(
            sh(&rules, &format!("mv {game}/mine {game}/sub/mine")),
            Some(true)
        );
        assert_eq!(
            sh(&rules, &format!("ln {game}/sub/mine {game}/again")),
            Some(true)
        );
    }

    #[test]
    fn a_missing_path_is_left_out() {
        let Some(_) = abi() else { return };
        let mut paths = system();
        paths.push(("/no/such/folder".into(), Access::ReadWrite));
        let rules = Rules {
            paths,
            network: true,
        };
        assert_eq!(sh(&rules, "true"), Some(true));
    }

    #[test]
    fn no_network_closes_tcp_where_the_kernel_can() {
        let Some(abi) = abi() else { return };
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listener");
        let port = listener.local_addr().expect("port").port();
        let rules = Rules {
            paths: system(),
            network: false,
        };
        let prepared = prepare(&rules).expect("ruleset").expect("landlock");
        assert_eq!(prepared.network_closed(), abi >= 4);
        // bash's /dev/tcp makes a plain TCP connection.
        let script = format!("exec 3<>/dev/tcp/127.0.0.1/{port}");
        if std::path::Path::new("/bin/bash").exists() {
            let mut command = Command::new("/bin/bash");
            command
                .args(["-c", &script])
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            prepared.apply_to(&mut command);
            let connected = command.status().expect("bash").success();
            assert_eq!(connected, abi < 4);
            let open = Rules {
                paths: system(),
                network: true,
            };
            let mut command = Command::new("/bin/bash");
            command
                .args(["-c", &script])
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            prepare(&open)
                .expect("ruleset")
                .expect("landlock")
                .apply_to(&mut command);
            assert!(command.status().expect("bash").success());
        }
    }
}
