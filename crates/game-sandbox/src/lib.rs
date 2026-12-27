//! Closes the game's process in before it starts: the mod sandbox.
//!
//! The launcher's core forbids unsafe code; this crate holds the system calls. On Linux
//! that is Landlock ([`landlock`]): the rules are made in the launcher's process and the
//! child takes them between `fork` and `exec`, so a mod cannot leave them. On Windows it
//! is a hidden account of the player's own ([`windows`]).

pub mod accounts;
pub mod grants;
#[cfg(target_os = "linux")]
pub mod landlock;
#[cfg(target_os = "linux")]
pub mod walls;
pub mod winargs;
#[cfg(windows)]
pub mod windows;

/// Has `command`'s child lead a session of its own, and so a group of its own, with no
/// terminal: a game started from a terminal cannot type into it. It is the group a kill
/// of the whole tree ends, as `process_group(0)` would make.
#[cfg(target_os = "linux")]
pub fn own_session(command: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;
    // SAFETY: one system call, which allocates nothing, between `fork` and `exec`.
    #[allow(unsafe_code)]
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                Err(std::io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
}

/// What the game may do in one folder or file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Read files and list folders.
    Read,
    /// Read, and start programs.
    ReadExec,
    /// Everything: read, write, make, remove, start programs.
    ReadWrite,
    /// Devices: read, write and their control calls (graphics card, sound), no new files.
    Device,
}

/// The game's allow-list: everything not named is closed.
#[derive(Debug, Clone, Default)]
pub struct Rules {
    pub paths: Vec<(std::path::PathBuf, Access)>,
    /// False closes TCP, both ways ("No network"); where the system cannot, the caller
    /// is told by [`landlock::Prepared::network_closed`].
    pub network: bool,
}
