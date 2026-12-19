//! Whose program is at the other end of a loopback connection. Loopback is
//! shared by every user of a computer: a world's ports must take only the
//! player's own programs (their game, this launcher), not another user's
//! process that knows a member's nick.
//!
//! The answer comes from what the system shows any program about its own
//! connections, with no unsafe code: `/proc/net/tcp` on Linux, `lsof` on
//! macOS, `netstat` and `tasklist` on Windows. When it cannot tell (a tool
//! missing or a connection already gone) it says so, and the caller lets the
//! connection be as before.

/// The owner of the program at `peer_port` connected to our `local_port`,
/// both on 127.0.0.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    Ours,
    Other,
    Unknown,
}

/// Blocking: reads system tables or runs a small system tool.
pub fn owner(peer_port: u16, local_port: u16) -> Owner {
    imp::owner(peer_port, local_port)
}

/// The owner in `/proc/net/tcp` or `tcp6` text: the line of the connected
/// socket at 127.0.0.1:`peer_port` whose other end is 127.0.0.1:`local_port`.
/// A socket on another loopback address with the same ports is not it.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn owner_in_proc(table: &str, peer_port: u16, local_port: u16, our_uid: u32) -> Option<Owner> {
    /// 127.0.0.1 as the tables write it, plain and mapped into IPv6.
    const LOOPBACK: [&str; 2] = ["0100007F", "0000000000000000FFFF00000100007F"];
    /// The states of a connection whose program still holds it: established,
    /// and closing from either end (FIN_WAIT1, FIN_WAIT2, CLOSE_WAIT). One
    /// half-closed by its program is still that program's.
    const HELD: [&str; 4] = ["01", "04", "05", "08"];
    let port_at = |field: &str, want: u16| {
        field.rsplit_once(':').is_some_and(|(addr, port)| {
            LOOPBACK.iter().any(|l| addr.eq_ignore_ascii_case(l))
                && u16::from_str_radix(port, 16).ok() == Some(want)
        })
    };
    table.lines().skip(1).find_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let (local, remote, state, uid) = (
            fields.get(1)?,
            fields.get(2)?,
            fields.get(3)?,
            fields.get(7)?,
        );
        if !port_at(local, peer_port) || !port_at(remote, local_port) || !HELD.contains(state) {
            return None;
        }
        let uid: u32 = uid.parse().ok()?;
        Some(if uid == our_uid {
            Owner::Ours
        } else {
            Owner::Other
        })
    })
}

/// The owner in `lsof -F pun` output, which lists only processes this user
/// may see: the socket at `peer_port` connected to `local_port`, or, when only
/// our own end is listed, another user's.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn owner_in_lsof(out: &str, peer_port: u16, local_port: u16, our_uid: u32) -> Owner {
    let theirs = format!("127.0.0.1:{peer_port}->127.0.0.1:{local_port}");
    let ours = format!("127.0.0.1:{local_port}->127.0.0.1:{peer_port}");
    let (mut uid, mut seen_ours) = (None, false);
    for line in out.lines() {
        if let Some(value) = line.strip_prefix('u') {
            uid = value.parse::<u32>().ok();
        } else if let Some(name) = line.strip_prefix('n') {
            if name == theirs {
                return match uid {
                    Some(uid) if uid == our_uid => Owner::Ours,
                    Some(_) => Owner::Other,
                    None => Owner::Unknown,
                };
            }
            seen_ours |= name == ours;
        }
    }
    if seen_ours {
        Owner::Other
    } else {
        Owner::Unknown
    }
}

/// The process ID in `netstat -ano -p TCP` output of the socket at
/// `peer_port` connected to `local_port`.
#[cfg_attr(not(windows), allow(dead_code))]
fn pid_in_netstat(out: &str, peer_port: u16, local_port: u16) -> Option<u32> {
    let (theirs, ours) = (
        format!("127.0.0.1:{peer_port}"),
        format!("127.0.0.1:{local_port}"),
    );
    out.lines().find_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        (fields.len() >= 5
            && fields[0].eq_ignore_ascii_case("TCP")
            && fields[1] == theirs
            && fields[2] == ours)
            .then(|| fields.last()?.parse().ok())
            .flatten()
    })
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{Owner, owner_in_proc};

    pub fn owner(peer_port: u16, local_port: u16) -> Owner {
        let our_uid = rustix::process::getuid().as_raw();
        ["/proc/net/tcp", "/proc/net/tcp6"]
            .iter()
            .filter_map(|path| std::fs::read_to_string(path).ok())
            .find_map(|table| owner_in_proc(&table, peer_port, local_port, our_uid))
            .unwrap_or(Owner::Unknown)
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{Owner, owner_in_lsof};

    pub fn owner(peer_port: u16, local_port: u16) -> Owner {
        let our_uid = rustix::process::getuid().as_raw();
        let out = std::process::Command::new("/usr/sbin/lsof")
            .args(["-nP", "-F", "pun"])
            .arg(format!("-iTCP@127.0.0.1:{peer_port}"))
            .stdin(std::process::Stdio::null())
            .output();
        match out {
            // 1: nothing found, or only some of it.
            Ok(out) if out.status.code().is_some_and(|c| c <= 1) => owner_in_lsof(
                &String::from_utf8_lossy(&out.stdout),
                peer_port,
                local_port,
                our_uid,
            ),
            _ => Owner::Unknown,
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    use super::{Owner, pid_in_netstat};

    fn run(program: &str, args: &[&str]) -> Option<String> {
        let out = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .creation_flags(crate::lifecycle::child::WINDOWS_NO_WINDOW)
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    pub fn owner(peer_port: u16, local_port: u16) -> Owner {
        let Some(table) = run("netstat", &["-ano", "-p", "TCP"]) else {
            return Owner::Unknown;
        };
        let Some(pid) = pid_in_netstat(&table, peer_port, local_port) else {
            return Owner::Unknown;
        };
        if pid == std::process::id() {
            return Owner::Ours;
        }
        let Ok(user) = std::env::var("USERNAME") else {
            return Owner::Unknown;
        };
        // tasklist cannot read another user's processes' owner without
        // administrator rights, so the filter leaves them out.
        let pid_filter = format!("PID eq {pid}");
        let user_filter = format!("USERNAME eq {user}");
        match run(
            "tasklist",
            &[
                "/FI",
                pid_filter.as_str(),
                "/FI",
                user_filter.as_str(),
                "/FO",
                "CSV",
                "/NH",
            ],
        ) {
            Some(out) if out.contains(&format!("\"{pid}\"")) => Owner::Ours,
            // The player's own game in the mod sandbox runs as one of their
            // game accounts.
            Some(_) if crate::sandbox::players_game(pid) => Owner::Ours,
            Some(_) => Owner::Other,
            None => Owner::Unknown,
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod imp {
    use super::Owner;

    pub fn owner(_: u16, _: u16) -> Owner {
        Owner::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_tables_name_the_owner_of_the_peer_socket() {
        let table = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n\
           0: 0100007F:63DD 0100007F:D431 01 00000000:00000000 00:00000000 00000000  1000        0 1 1 0000000000000000 20 4 30 10 -1\n\
           1: 0100007F:D431 0100007F:63DD 01 00000000:00000000 00:00000000 00000000  1001        0 2 1 0000000000000000 20 4 30 10 -1\n";
        // 0xD431 = 54321 (the peer), 0x63DD = 25565 (our listener).
        assert_eq!(owner_in_proc(table, 54321, 25565, 1001), Some(Owner::Ours));
        assert_eq!(owner_in_proc(table, 54321, 25565, 1000), Some(Owner::Other));
        assert_eq!(owner_in_proc(table, 54322, 25565, 1000), None);
        assert_eq!(owner_in_proc("junk\nmore junk here", 1, 2, 0), None);
        // Another user's socket with the same ports on 127.0.0.2, or one no
        // longer connected, listed first, is passed over for the game's own.
        let decoy = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n\
           0: 0200007F:D431 0200007F:63DD 01 00000000:00000000 00:00000000 00000000  1000        0 3 1 0000000000000000 20 4 30 10 -1\n\
           1: 0100007F:D431 0100007F:63DD 06 00000000:00000000 00:00000000 00000000  1000        0 4 1 0000000000000000 20 4 30 10 -1\n\
           2: 0100007F:D431 0100007F:63DD 01 00000000:00000000 00:00000000 00000000  1001        0 2 1 0000000000000000 20 4 30 10 -1\n";
        assert_eq!(owner_in_proc(decoy, 54321, 25565, 1001), Some(Owner::Ours));
        let mapped = "  sl  local_address rem_address\n\
           0: 0000000000000000FFFF00000100007F:D431 0000000000000000FFFF00000100007F:63DD 01 0 0 0 1001\n";
        assert_eq!(owner_in_proc(mapped, 54321, 25565, 1001), Some(Owner::Ours));
        // Another user's program that half-closed its end is still named.
        let closing = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n\
           0: 0100007F:D431 0100007F:63DD 05 00000000:00000000 00:00000000 00000000  1000        0 4 1 0000000000000000 20 4 30 10 -1\n";
        assert_eq!(
            owner_in_proc(closing, 54321, 25565, 1001),
            Some(Owner::Other)
        );
    }

    #[test]
    fn lsof_output_names_the_owner_or_says_it_is_hidden() {
        let both = "p100\nu501\nf20\nn127.0.0.1:25565->127.0.0.1:54321\np200\nu501\nf9\nn127.0.0.1:54321->127.0.0.1:25565\n";
        assert_eq!(owner_in_lsof(both, 54321, 25565, 501), Owner::Ours);
        assert_eq!(owner_in_lsof(both, 54321, 25565, 502), Owner::Other);
        // Another user's process is not listed: only our end shows.
        let hidden = "p100\nu501\nf20\nn127.0.0.1:25565->127.0.0.1:54321\n";
        assert_eq!(owner_in_lsof(hidden, 54321, 25565, 501), Owner::Other);
        assert_eq!(owner_in_lsof("", 54321, 25565, 501), Owner::Unknown);
    }

    #[test]
    fn netstat_output_names_the_process() {
        let out = "\r\nActive Connections\r\n\r\n  Proto  Local Address          Foreign Address        State           PID\r\n\
          TCP    127.0.0.1:25565        127.0.0.1:54321        ESTABLISHED     100\r\n\
          TCP    127.0.0.1:54321        127.0.0.1:25565        УСТАНОВЛЕНО     4242\r\n";
        assert_eq!(pid_in_netstat(out, 54321, 25565), Some(4242));
        assert_eq!(pid_in_netstat(out, 54322, 25565), None);
    }

    #[test]
    fn a_connection_of_our_own_is_ours() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let client = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (_accepted, peer) = listener.accept().unwrap();
        let owner = owner(peer.port(), listener.local_addr().unwrap().port());
        if cfg!(target_os = "linux") {
            assert_eq!(owner, Owner::Ours);
        } else {
            assert_ne!(owner, Owner::Other);
        }
        drop(client);
    }
}
