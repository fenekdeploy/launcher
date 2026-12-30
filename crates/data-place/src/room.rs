//! How much free disk space an update of the launcher needs, on the disk its package is
//! downloaded to and on the disk the launcher is on. The launcher asks before it downloads
//! an update, and the Windows uninstaller before it repairs a broken launcher.

/// The launcher's programs unpacked are about twice their package (1.2.9: a package of
/// 35 MB, about 72 MB of programs); three times leaves room for them to grow.
const PROGRAMS_PER_PACKAGE: u64 = 3;
/// Kept free on each disk beside that: Windows and the launcher write there meanwhile.
const MARGIN: u64 = 32 * 1024 * 1024;

/// What an update takes while it is put in: the new programs lie beside the old ones
/// until they take their place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Needs {
    /// On the disk with the temporary folder: what is still to be downloaded.
    pub download: u64,
    /// On the launcher's disk.
    pub programs: u64,
}

impl Needs {
    /// For a package of `package` bytes, `downloaded` of them already here.
    pub fn of(package: u64, downloaded: u64) -> Self {
        Self {
            download: package.saturating_sub(downloaded),
            programs: package.saturating_mul(PROGRAMS_PER_PACKAGE),
        }
    }
}

/// A disk without enough room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Short<D> {
    pub disk: D,
    /// Bytes to free there.
    pub missing: u64,
}

/// What is to be written to one disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ask<D> {
    pub disk: D,
    /// Bytes free there now.
    pub free: u64,
    pub bytes: u64,
}

impl<D> Ask<D> {
    /// The free bytes the disk is to have: what is written and the margin.
    pub fn need(&self) -> u64 {
        self.bytes.saturating_add(MARGIN)
    }
}

/// The first disk of `asks` that is short of room, asked for all that goes there: several
/// asks may name the same disk.
pub fn first_short<D: PartialEq + Clone>(asks: &[Ask<D>]) -> Option<Ask<D>> {
    asks.iter().find_map(|ask| {
        let bytes = asks
            .iter()
            .filter(|other| other.disk == ask.disk)
            .fold(0, |sum: u64, other| sum.saturating_add(other.bytes));
        let whole = Ask {
            disk: ask.disk.clone(),
            free: ask.free,
            bytes,
        };
        (bytes > 0 && whole.need() > whole.free).then_some(whole)
    })
}

/// The disk that is short of room, if one is: `temp` and `program` name each disk and its
/// free bytes, and may be the same one. A disk whose free space is not known is not
/// asked about.
pub fn short<D: PartialEq + Copy>(
    needs: Needs,
    temp: Option<(D, u64)>,
    program: Option<(D, u64)>,
) -> Option<Short<D>> {
    let ask = |place: Option<(D, u64)>, bytes| place.map(|(disk, free)| Ask { disk, free, bytes });
    let asks: Vec<Ask<D>> = [ask(program, needs.programs), ask(temp, needs.download)]
        .into_iter()
        .flatten()
        .collect();
    first_short(&asks).map(|ask| Short {
        disk: ask.disk,
        missing: ask.need() - ask.free,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1024 * 1024;

    #[test]
    fn one_disk_holds_the_package_and_the_programs() {
        let needs = Needs::of(35 * MB, 0);
        let on = |free| short(needs, Some(('C', free)), Some(('C', free)));
        assert_eq!(on(172 * MB), None);
        assert_eq!(
            on(100 * MB),
            Some(Short {
                disk: 'C',
                missing: 72 * MB
            })
        );
        // What is downloaded already takes no more room.
        let needs = Needs::of(35 * MB, 35 * MB);
        assert_eq!(
            short(needs, Some(('C', 137 * MB)), Some(('C', 137 * MB))),
            None
        );
    }

    #[test]
    fn two_disks_are_asked_apart() {
        let needs = Needs::of(35 * MB, 0);
        let roomy = 900 * MB;
        assert_eq!(short(needs, Some(('C', 67 * MB)), Some(('D', roomy))), None);
        let temp = short(needs, Some(('C', 60 * MB)), Some(('D', roomy)));
        assert_eq!(temp.map(|s| (s.disk, s.missing)), Some(('C', 7 * MB)));
        let program = short(needs, Some(('C', 0)), Some(('D', 0)));
        assert_eq!(program.map(|s| (s.disk, s.missing)), Some(('D', 137 * MB)));
    }

    #[test]
    fn an_unknown_disk_stops_nothing() {
        let needs = Needs::of(u64::MAX, 0);
        assert_eq!(short::<char>(needs, None, None), None);
        assert!(short(needs, None, Some(('C', 5))).is_some());
    }
}
