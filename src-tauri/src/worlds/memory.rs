//! Memory budget shown before a server starts (PLAN W3).
//!
//! The host usually plays in the same world, so the game's heap and the
//! server's heap share the computer with the launcher and the operating
//! system. The reserve is the one the game's own heap check uses
//! (`validation::MemoryPolicy`): at least 2 GiB or a fifth of the memory.

use serde::Serialize;

use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::signed_data::tuning::Knob;

const MIB: u64 = 1024 * 1024;
pub const MIN_SERVER_HEAP_MIB: u32 = 1024;
pub const DEFAULT_SERVER_HEAP_MIB: u32 = 2048;
/// A server with mods loads more classes and keeps more per chunk (W12).
pub const DEFAULT_MODDED_SERVER_HEAP_MIB: u32 = 3072;
pub const MAX_SERVER_HEAP_MIB: u32 = 16 * 1024;

/// The least a world's server is started with where the computer has no room for the
/// default, without mods and with them.
pub const LEAST_SERVER_HEAP: Knob = Knob {
    name: "worldServerLeastMib",
    built_in: 1536,
    min: MIN_SERVER_HEAP_MIB as u64,
    max: DEFAULT_SERVER_HEAP_MIB as u64,
};
pub const LEAST_MODDED_SERVER_HEAP: Knob = Knob {
    name: "worldModdedServerLeastMib",
    built_in: 2048,
    min: MIN_SERVER_HEAP_MIB as u64,
    max: DEFAULT_MODDED_SERVER_HEAP_MIB as u64,
};
/// The least the host's own game keeps beside the server; a game that asked for less
/// keeps what it asked for.
pub const LEAST_GAME_HEAP: Knob = Knob {
    name: "worldGameLeastMib",
    built_in: 2048,
    min: 1024,
    max: 4096,
};
pub const LEAST_MODDED_GAME_HEAP: Knob = Knob {
    name: "worldModdedGameLeastMib",
    built_in: 3072,
    min: 1024,
    max: 8192,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Budget {
    pub physical_mib: u64,
    /// The launcher and the operating system.
    pub reserve_mib: u64,
    /// Zero when the host does not play on this computer.
    pub game_heap_mib: u32,
    pub server_heap_mib: u32,
    /// Memory left after all of the above; negative when it does not fit.
    pub headroom_mib: i64,
}

impl Budget {
    pub fn fits(&self) -> bool {
        self.headroom_mib >= 0
    }
}

/// The budget for a server heap beside a game heap on this much memory.
pub fn budget(physical_bytes: u64, game_heap_mib: u32, server_heap_mib: u32) -> Budget {
    let physical_mib = physical_bytes / MIB;
    let reserve_mib = (physical_mib / 5).max(2048);
    let used = i128::from(reserve_mib) + i128::from(game_heap_mib) + i128::from(server_heap_mib);
    let headroom = i128::from(physical_mib) - used;
    Budget {
        physical_mib,
        reserve_mib,
        game_heap_mib,
        server_heap_mib,
        headroom_mib: i64::try_from(headroom).unwrap_or(i64::MIN),
    }
}

/// The memory of a world's server and of the host's game beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Share {
    pub game_heap_mib: u32,
    pub server_heap_mib: u32,
}

/// Shares this computer's memory between a world's server and the host's game, which asks
/// for `game_mib` (zero when it does not play here). Where both do not fit, the server
/// gives way first and then the game, each down to its least; an error when even those
/// do not fit.
pub fn share(physical_bytes: u64, game_mib: u32, modded: bool) -> LauncherResult<Share> {
    let (server_wanted, server_least, game_least) = if modded {
        (
            DEFAULT_MODDED_SERVER_HEAP_MIB,
            LEAST_MODDED_SERVER_HEAP.get(),
            LEAST_MODDED_GAME_HEAP.get(),
        )
    } else {
        (
            DEFAULT_SERVER_HEAP_MIB,
            LEAST_SERVER_HEAP.get(),
            LEAST_GAME_HEAP.get(),
        )
    };
    let mib = |value: u64| u32::try_from(value).unwrap_or(u32::MAX);
    let (server_least, game_least) = (mib(server_least), mib(game_least).min(game_mib));
    let least = budget(physical_bytes, game_least, server_least);
    check(&least)?;
    // What is left over the least of both: the game's wish first, then the server's.
    let spare = mib(u64::try_from(least.headroom_mib).unwrap_or(0));
    let game_heap_mib = game_mib.min(game_least.saturating_add(spare));
    let spare = spare - (game_heap_mib - game_least);
    Ok(Share {
        game_heap_mib,
        server_heap_mib: server_wanted.min(server_least.saturating_add(spare)),
    })
}

/// What a server that runs leaves on this computer to a game in somebody else's world.
pub fn left_for_game(physical_bytes: u64, server_heap_mib: u32) -> u32 {
    let left = budget(physical_bytes, 0, server_heap_mib).headroom_mib;
    u32::try_from(left.max(0)).unwrap_or(u32::MAX)
}

/// Whether that is enough for a game, without mods and with them.
pub fn enough_for_game(left_mib: u32, modded: bool) -> bool {
    let least = if modded {
        &LEAST_MODDED_GAME_HEAP
    } else {
        &LEAST_GAME_HEAP
    };
    u64::from(left_mib) >= least.get()
}

/// The memory of a world's server beside a game that already has its `game_mib`, such as
/// one in a friend's world: the game keeps them, so only the server gives way.
pub fn server_beside(physical_bytes: u64, game_mib: u32, modded: bool) -> LauncherResult<u32> {
    let (wanted, least) = if modded {
        (
            DEFAULT_MODDED_SERVER_HEAP_MIB,
            LEAST_MODDED_SERVER_HEAP.get(),
        )
    } else {
        (DEFAULT_SERVER_HEAP_MIB, LEAST_SERVER_HEAP.get())
    };
    let least = u32::try_from(least).unwrap_or(u32::MAX);
    let tight = budget(physical_bytes, game_mib, least);
    check(&tight)?;
    let spare = u32::try_from(tight.headroom_mib).unwrap_or(u32::MAX);
    Ok(wanted.min(least.saturating_add(spare)))
}

/// The farthest a server with this heap may see, in chunks: with mods and less than the
/// default, a big set of them ran out of memory at 10 chunks with three players apart and
/// kept to it at 6. `None` leaves the world's own setting.
pub fn most_view_distance(server_heap_mib: u32, modded: bool) -> Option<u8> {
    (modded && server_heap_mib < DEFAULT_MODDED_SERVER_HEAP_MIB).then_some(6)
}

/// Validates a server heap the player chose.
pub fn validate_server_heap(mib: u32) -> LauncherResult<()> {
    if (MIN_SERVER_HEAP_MIB..=MAX_SERVER_HEAP_MIB).contains(&mib) {
        Ok(())
    } else {
        Err(LauncherError::invalid_input(
            "A world server needs 1024 to 16384 MiB of memory.",
        ))
    }
}

/// Refuses a start whose budget cannot fit.
pub fn check(budget: &Budget) -> LauncherResult<()> {
    if budget.fits() {
        return Ok(());
    }
    Err(LauncherError::templated(
        ErrorCode::InsufficientMemory,
        "This computer has {physicalMib} MiB of memory. An open world needs at least \
         {neededMib} MiB: {gameMib} for the game, {serverMib} for the world and {reserveMib} \
         for the system.",
        crate::error::params([
            ("physicalMib", budget.physical_mib.into()),
            (
                "neededMib",
                (budget.reserve_mib
                    + u64::from(budget.game_heap_mib)
                    + u64::from(budget.server_heap_mib))
                .into(),
            ),
            ("gameMib", u64::from(budget.game_heap_mib).into()),
            ("serverMib", u64::from(budget.server_heap_mib).into()),
            ("reserveMib", budget.reserve_mib.into()),
        ]),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1024 * MIB;

    #[test]
    fn a_game_and_a_server_fit_on_sixteen_gigabytes() {
        let b = budget(16 * GIB, 4096, DEFAULT_SERVER_HEAP_MIB);
        assert_eq!(b.reserve_mib, 3276);
        assert!(b.fits());
        assert!(check(&b).is_ok());
    }

    #[test]
    fn an_impossible_budget_is_refused() {
        let b = budget(8 * GIB, 6144, DEFAULT_SERVER_HEAP_MIB);
        assert!(!b.fits());
        let error = check(&b).unwrap_err();
        assert_eq!(error.code, ErrorCode::InsufficientMemory);
        assert!(budget(4 * GIB, 0, 2048).fits(), "server alone on 4 GiB");
        assert!(!budget(0, 0, 1024).fits());
    }

    #[test]
    fn a_weak_computer_shares_its_memory_between_the_game_and_the_world() {
        let of = |mib: u64, game, modded| {
            let got = share(mib * MIB, game, modded).ok()?;
            assert!(budget(mib * MIB, got.game_heap_mib, got.server_heap_mib).fits());
            Some((got.game_heap_mib, got.server_heap_mib))
        };
        // Room for both: as asked.
        assert_eq!(of(16 * 1024, 4096, true), Some((4096, 3072)));
        assert_eq!(of(8192, 3072, false), Some((3072, 2048)));
        // An 8 GB computer reports a little less; with mods both give way.
        assert_eq!(of(7988, 4096, true), Some((3892, 2048)));
        assert_eq!(of(8192, 4096, true), Some((4096, 2048)));
        // A game set to more than fits gets less while its world is open.
        assert_eq!(of(8192, 6144, true), Some((4096, 2048)));
        assert_eq!(of(5988, 3072, false), Some((2404, 1536)));
        // An old version's game that asked for little keeps it.
        assert_eq!(of(5120, 1024, false), Some((1024, 2048)));
        assert_eq!(of(16 * 1024, 0, true), Some((0, 3072)));
        // With mods, a server below the default sees less far.
        assert_eq!(most_view_distance(2048, true), Some(6));
        assert_eq!(most_view_distance(3072, true), None);
        assert_eq!(most_view_distance(1536, false), None);
        // No room even for the least of both.
        assert_eq!(of(5988, 3072, true), None);
        assert_eq!(of(4096, 2048, false), None);
        assert_eq!(of(0, 0, false), None);
    }

    #[test]
    fn a_world_stays_open_beside_a_game_in_a_friends_world() {
        // An 8 GB computer has room for a game beside a small server, not with mods
        // beside a full one.
        assert_eq!(left_for_game(8192 * MIB, 2048), 4096);
        assert!(enough_for_game(left_for_game(8192 * MIB, 2048), true));
        assert!(enough_for_game(left_for_game(7168 * MIB, 3072), false));
        assert!(!enough_for_game(left_for_game(7168 * MIB, 3072), true));
        assert_eq!(left_for_game(4096 * MIB, 3072), 0);
        assert_eq!(left_for_game(0, u32::MAX), 0);
        // A server that wakes beside such a game leaves the game its memory.
        assert_eq!(server_beside(16 * GIB, 4096, true).unwrap(), 3072);
        assert_eq!(server_beside(8 * GIB, 4096, true).unwrap(), 2048);
        assert_eq!(
            server_beside(8 * GIB, 5000, false).unwrap_err().code,
            ErrorCode::InsufficientMemory
        );
    }

    #[test]
    fn server_heap_is_bounded() {
        assert!(validate_server_heap(DEFAULT_SERVER_HEAP_MIB).is_ok());
        for bad in [0, 1023, 16 * 1024 + 1, u32::MAX] {
            assert!(validate_server_heap(bad).is_err());
        }
    }
}
