//! Whether the disks have room for an update, asked before its package is
//! downloaded and again before it is put in: a full disk must stop it before it begins.

use std::path::Path;

use data_place::room::{Ask, Needs, first_short};
use serde::Serialize;

/// The room an update waits for, on the disk that is short of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSpace {
    pub need: u64,
    pub free: u64,
    /// The launcher's data is on that disk: clearing or moving it makes room.
    pub data_disk: bool,
    /// The disk as a player knows it; only Windows has such names.
    pub disk: Option<String>,
    /// The package's size, to ask again.
    #[serde(skip)]
    pub package: u64,
}

/// What putting a package in writes: into the temporary folder, and beside the launcher.
fn install_needs(package: u64) -> (u64, u64) {
    if cfg!(target_os = "android") {
        // Android's own copy of the APK and what it unpacks from it.
        (0, package.saturating_mul(2))
    } else if cfg!(target_os = "linux") {
        // An AppImage is one file, never unpacked.
        (0, package)
    } else {
        (package, Needs::of(package, package).programs)
    }
}

/// `data`, `temp` and `program`: the disk of each folder and its free bytes. `coming`:
/// the bytes still to be downloaded into the data folder.
fn short_on<D: PartialEq + Clone>(
    package: u64,
    coming: u64,
    data: Option<&(D, u64)>,
    temp: Option<&(D, u64)>,
    program: Option<&(D, u64)>,
) -> Option<Ask<D>> {
    let (unpacking, programs) = install_needs(package);
    let ask = |place: Option<&(D, u64)>, bytes| {
        place.map(|(disk, free)| Ask {
            disk: disk.clone(),
            free: *free,
            bytes,
        })
    };
    let asks: Vec<Ask<D>> = [
        ask(program, programs),
        ask(temp, unpacking),
        ask(data, coming),
    ]
    .into_iter()
    .flatten()
    .collect();
    first_short(&asks)
}

/// The disk that is short of room for a package of `package` bytes, `coming` of them
/// still to be downloaded into the data folder `root`.
pub fn short(root: &Path, package: u64, coming: u64) -> Option<UpdateSpace> {
    let data = disk_of(root);
    let program = if cfg!(target_os = "android") {
        disk_of(root)
    } else {
        program_folder().and_then(|dir| disk_of(&dir))
    };
    let temp = disk_of(&std::env::temp_dir());
    let ask = short_on(
        package,
        coming,
        data.as_ref(),
        temp.as_ref(),
        program.as_ref(),
    )?;
    Some(UpdateSpace {
        need: ask.need(),
        free: ask.free,
        data_disk: data.is_some_and(|(disk, _)| disk == ask.disk),
        disk: name_of(&ask.disk),
        package,
    })
}

/// Which disk holds `path` and its free bytes.
#[cfg(not(feature = "fulltest"))]
use crate::download::disk_of;

/// The same, with the free space a test names (lifecycle/fulltest.rs).
#[cfg(feature = "fulltest")]
fn disk_of(path: &Path) -> Option<(Disk, u64)> {
    let (disk, free) = crate::download::disk_of(path)?;
    Some((
        disk,
        crate::lifecycle::fulltest::free_space().unwrap_or(free),
    ))
}

#[cfg(all(feature = "fulltest", unix))]
type Disk = u64;
#[cfg(all(feature = "fulltest", not(unix)))]
type Disk = std::path::PathBuf;

/// The folder an update writes the launcher into.
fn program_folder() -> Option<std::path::PathBuf> {
    // An AppImage runs from where it is mounted; its file is what is replaced.
    #[cfg(target_os = "linux")]
    if let Some(file) = std::env::var_os("APPIMAGE") {
        return Path::new(&file).parent().map(Path::to_path_buf);
    }
    std::env::current_exe()
        .ok()?
        .parent()
        .map(Path::to_path_buf)
}

#[cfg(windows)]
fn name_of(disk: &Path) -> Option<String> {
    let name = disk.to_string_lossy();
    Some(name.trim_end_matches(['\\', '/']).to_owned())
}

#[cfg(not(windows))]
fn name_of(_disk: &u64) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1024 * 1024;

    #[test]
    fn one_disk_is_asked_for_everything_at_once() {
        let (unpacking, programs) = install_needs(35 * MB);
        let all = 35 * MB + unpacking + programs;
        let on = |free| {
            let c = Some(&('C', free));
            short_on(35 * MB, 35 * MB, c, c, c)
        };
        assert_eq!(on(900 * MB), None);
        let short = on(10 * MB).unwrap();
        assert_eq!((short.bytes, short.free), (all, 10 * MB));
        assert!(short.need() > all, "a margin stays free");
        // The very room it needs is enough, a byte less is not.
        assert_eq!(on(short.need()), None);
        assert!(on(short.need() - 1).is_some());
        // Downloaded already, it needs that much less.
        let c = Some(&('C', 10 * MB));
        let ready = short_on(35 * MB, 0, c, c, c).unwrap();
        assert_eq!(ready.bytes, all - 35 * MB);
    }

    #[test]
    fn each_disk_is_asked_for_its_own_part() {
        let full = Some(&('D', MB));
        let roomy = Some(&('C', 900 * MB));
        // The data folder's disk is full: only the download needs it.
        let short = short_on(35 * MB, 35 * MB, full, roomy, roomy).unwrap();
        assert_eq!((short.disk, short.bytes), ('D', 35 * MB));
        assert_eq!(short_on(35 * MB, 0, full, roomy, roomy), None);
        // The launcher's own disk is full.
        let short = short_on(35 * MB, 0, roomy, roomy, full).unwrap();
        assert_eq!(short.disk, 'D');
    }

    #[test]
    fn a_disk_that_does_not_say_stops_nothing() {
        assert_eq!(short_on::<char>(35 * MB, 35 * MB, None, None, None), None);
    }

    #[test]
    fn this_computer_is_asked() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(short(dir.path(), 1, 1), None);
        let short = short(dir.path(), u64::MAX / 8, 0).unwrap();
        assert!(short.need > short.free);
        #[cfg(windows)]
        {
            let disk = short.disk.unwrap();
            assert!(disk.len() == 2 && disk.ends_with(':'), "{disk}");
        }
    }
}
