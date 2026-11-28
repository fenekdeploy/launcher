//! Forge before 1.6 (stage 5): a jar mod, not an installer. Forge's Maven keeps
//! each build as one archive laid over the game's jar ([`super::jarmods`]): the
//! `client` zip up to 1.2.5, the `universal` zip from 1.3.2. From 1.3.2 FML also
//! needs a few libraries in the game folder's `lib/`, which it once downloaded from
//! Forge's own file host; that host is gone, so the launcher places them before each
//! start, pinned by the SHA-1s FML itself checks (read from `CoreFMLLibraries` and
//! `fmlversion.properties` of every build, 15 November 2026).

use super::{LoaderKind, valid_version};
use crate::error::LauncherResult;
use crate::storage::paths::Sha1;

/// The games Forge's Maven has jar-mod builds for.
const GAMES: &[&str] = &[
    "1.1", "1.2.3", "1.2.4", "1.2.5", "1.3.2", "1.4.0", "1.4.1", "1.4.2", "1.4.3", "1.4.4",
    "1.4.5", "1.4.6", "1.4.7", "1.5", "1.5.1", "1.5.2",
];

/// Builds Forge's Maven lists that the launcher does not offer: nine `1.3.2-4.0.0.*`
/// builds are FML for 1.3.1 (their `fmlversion.properties` says so, and they have no
/// universal zip), and ten early 1.5 builds check deobfuscation data no host keeps.
const NOT_OFFERED: &[&str] = &[
    "1.3.2-4.0.0.172",
    "1.3.2-4.0.0.173",
    "1.3.2-4.0.0.176",
    "1.3.2-4.0.0.177",
    "1.3.2-4.0.0.178",
    "1.3.2-4.0.0.179",
    "1.3.2-4.0.0.180",
    "1.3.2-4.0.0.181",
    "1.3.2-4.0.0.182",
    "1.5-7.7.0.559",
    "1.5-7.7.0.560",
    "1.5-7.7.0.561",
    "1.5-7.7.0.562",
    "1.5-7.7.0.563",
    "1.5-7.7.0.565",
    "1.5-7.7.0.566",
    "1.5-7.7.0.567",
    "1.5-7.7.0.568",
    "1.5-7.7.0.569",
];

/// Whether Forge for this game is a jar mod.
pub fn jar_mod_game(game: &str) -> bool {
    GAMES.contains(&game)
}

/// Games whose Forge is a ModLoader mod (`mod_MinecraftForge`): without ModLoader the
/// game starts as vanilla and Forge never loads, so ModLoader's build for the game is
/// laid first ([`super::modloader`]). Forge for 1.2.5 brings FML, which stands in for
/// ModLoader.
const NEEDS_MODLOADER: &[&str] = &["1.1", "1.2.3", "1.2.4"];

/// Whether this game's Forge runs on ModLoader.
pub fn needs_modloader(game: &str) -> bool {
    NEEDS_MODLOADER.contains(&game)
}

/// Whether the launcher installs this Forge build as a jar mod.
pub fn supported(game: &str, build: &str) -> bool {
    jar_mod_game(game)
        && (!needs_modloader(game) || super::modloader::recommended(game).is_some())
        && build
            .strip_prefix(&format!("{game}-"))
            .is_some_and(|v| valid_version(v) && v.split('.').count() == 4)
        && !NOT_OFFERED.contains(&build)
}

/// The archive's Maven classifier: `client` up to 1.2.5, `universal` after.
fn classifier(game: &str) -> &'static str {
    if matches!(game, "1.1" | "1.2.3" | "1.2.4" | "1.2.5") {
        "client"
    } else {
        "universal"
    }
}

/// The archive's path in Forge's Maven tree.
pub fn archive_path(game: &str, build: &str) -> LauncherResult<String> {
    if !supported(game, build) {
        return Err(super::manifest::not_for_game(LoaderKind::Forge));
    }
    let classifier = classifier(game);
    Ok(format!(
        "net/minecraftforge/forge/{build}/forge-{build}-{classifier}.zip"
    ))
}

/// The host FML's libraries come from now (Prism Launcher keeps Forge's old files);
/// the launcher's mirror keeps them too.
pub const FML_LIBRARY_HOST: &str = "https://files.prismlauncher.org/fmllibs";

/// One file FML checks in the game folder's `lib/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FmlLibrary {
    pub name: &'static str,
    pub sha1: &'static str,
    pub size: u64,
}

const ARGO_2_25: FmlLibrary = FmlLibrary {
    name: "argo-2.25.jar",
    sha1: "bb672829fde76cb163004752b86b0484bd0a7f4b",
    size: 123_642,
};
const GUAVA_12: FmlLibrary = FmlLibrary {
    name: "guava-12.0.1.jar",
    sha1: "b8e78b9af7bf45900e14c6f958486b6ca682195f",
    size: 1_795_932,
};
const ASM_ALL_4_0: FmlLibrary = FmlLibrary {
    name: "asm-all-4.0.jar",
    sha1: "98308890597acb64047f7e896638e0d98753ae82",
    size: 212_767,
};
/// From 1.4.5 build 6.4.2.444 on; the builds before do not ask for it and leave it be.
const BCPROV_147: FmlLibrary = FmlLibrary {
    name: "bcprov-jdk15on-147.jar",
    sha1: "b6f5d9926b0afbde9f4dbe3db88c5247be7794bb",
    size: 1_997_327,
};
const ARGO_SMALL_3_2: FmlLibrary = FmlLibrary {
    name: "argo-small-3.2.jar",
    sha1: "58912ea2858d168c50781f956fa5b59f0f7c6b51",
    size: 91_333,
};
const GUAVA_14: FmlLibrary = FmlLibrary {
    name: "guava-14.0-rc3.jar",
    sha1: "931ae21fa8014c3ce686aaa621eae565fefb1a6a",
    size: 2_189_140,
};
const ASM_ALL_4_1: FmlLibrary = FmlLibrary {
    name: "asm-all-4.1.jar",
    sha1: "054986e962b88d8660ae4566475658469595ef58",
    size: 214_592,
};
const BCPROV_148: FmlLibrary = FmlLibrary {
    name: "bcprov-jdk15on-148.jar",
    sha1: "960dea7c9181ba0b17e8bab0c06a43f0a5f04e65",
    size: 2_318_161,
};
const SCALA_LIBRARY: FmlLibrary = FmlLibrary {
    name: "scala-library.jar",
    sha1: "458d046151ad179c85429ed7420ffb1eaf6ddf85",
    size: 7_114_640,
};

const FML_1_3: &[FmlLibrary] = &[ARGO_2_25, GUAVA_12, ASM_ALL_4_0];
const FML_1_4: &[FmlLibrary] = &[ARGO_2_25, GUAVA_12, ASM_ALL_4_0, BCPROV_147];
const FML_1_5: &[FmlLibrary] = &[
    ARGO_SMALL_3_2,
    GUAVA_14,
    ASM_ALL_4_1,
    BCPROV_148,
    SCALA_LIBRARY,
];

/// From 1.5 FML also checks the game's deobfuscation data, one file per game.
const DEOBFUSCATION_DATA: &[(&str, FmlLibrary)] = &[
    (
        "1.5",
        FmlLibrary {
            name: "deobfuscation_data_1.5.zip",
            sha1: "5f7c142d53776f16304c0bbe10542014abad6af8",
            size: 200_547,
        },
    ),
    (
        "1.5.1",
        FmlLibrary {
            name: "deobfuscation_data_1.5.1.zip",
            sha1: "22e221a0d89516c1f721d6cab056a7e37471d0a6",
            size: 200_886,
        },
    ),
    (
        "1.5.2",
        FmlLibrary {
            name: "deobfuscation_data_1.5.2.zip",
            sha1: "446e55cd986582c70fcf12cb27bc00114c5adfd9",
            size: 201_404,
        },
    ),
];

/// The files FML of this game checks in `lib/`; none before 1.3.2.
pub fn fml_libraries(game: &str) -> Vec<FmlLibrary> {
    let mut list = match game {
        "1.3.2" => FML_1_3.to_vec(),
        g if g.starts_with("1.4.") => FML_1_4.to_vec(),
        "1.5" | "1.5.1" | "1.5.2" => FML_1_5.to_vec(),
        _ => Vec::new(),
    };
    list.extend(
        DEOBFUSCATION_DATA
            .iter()
            .filter(|(g, _)| *g == game)
            .map(|(_, file)| *file),
    );
    list
}

impl FmlLibrary {
    pub fn url(&self) -> String {
        format!("{FML_LIBRARY_HOST}/{}", self.name)
    }

    pub fn sha1(&self) -> LauncherResult<Sha1> {
        Sha1::parse(self.sha1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jar_mod_builds_are_the_ones_forge_kept_whole() {
        assert!(supported("1.5.2", "1.5.2-7.8.1.738"));
        assert!(supported("1.4.7", "1.4.7-6.6.2.534"));
        assert!(supported("1.3.2", "1.3.2-4.3.5.318"));
        assert!(supported("1.2.5", "1.2.5-3.4.9.171"));
        assert!(supported("1.5", "1.5-7.7.0.598"));
        // Forge before 1.2.5 runs on ModLoader.
        assert!(supported("1.1", "1.1-1.3.4.29"));
        assert!(supported("1.2.4", "1.2.4-2.0.0.68"));
        assert!(supported("1.2.3", "1.2.3-1.4.1.64"));
        for game in NEEDS_MODLOADER {
            assert!(needs_modloader(game));
            assert!(super::super::modloader::recommended(game).is_some());
        }
        assert!(!needs_modloader("1.2.5"));
        // FML for 1.3.1, and 1.5 builds whose deobfuscation data is lost.
        assert!(!supported("1.3.2", "1.3.2-4.0.0.182"));
        assert!(!supported("1.5", "1.5-7.7.0.569"));
        // From 1.6 Forge has an installer; and junk.
        assert!(!supported("1.6.4", "1.6.4-9.11.1.1345"));
        assert!(!supported("1.5.2", "1.4.7-6.6.2.534"));
        assert!(!supported("1.5.2", "1.5.2-../../x"));
        assert!(!supported("1.5.2", "1.5.2-7.8"));
        assert!(!supported("1.5.2", "1.5.2-"));
        assert_eq!(
            archive_path("1.2.5", "1.2.5-3.4.9.171").unwrap(),
            "net/minecraftforge/forge/1.2.5-3.4.9.171/forge-1.2.5-3.4.9.171-client.zip"
        );
        assert_eq!(
            archive_path("1.3.2", "1.3.2-4.3.5.318").unwrap(),
            "net/minecraftforge/forge/1.3.2-4.3.5.318/forge-1.3.2-4.3.5.318-universal.zip"
        );
        assert!(archive_path("1.6.4", "1.6.4-9.11.1.1345").is_err());
    }

    #[test]
    fn fml_takes_the_libraries_of_its_game() {
        let names =
            |game: &str| -> Vec<&str> { fml_libraries(game).iter().map(|l| l.name).collect() };
        assert!(names("1.2.5").is_empty());
        assert!(names("1.1").is_empty());
        assert_eq!(
            names("1.3.2"),
            ["argo-2.25.jar", "guava-12.0.1.jar", "asm-all-4.0.jar"]
        );
        assert_eq!(names("1.4.0"), names("1.4.7"));
        assert!(names("1.4.2").contains(&"bcprov-jdk15on-147.jar"));
        assert_eq!(names("1.5.2").len(), 6);
        assert!(names("1.5.1").contains(&"deobfuscation_data_1.5.1.zip"));
        assert!(names("1.5").contains(&"deobfuscation_data_1.5.zip"));
        for game in GAMES {
            for library in fml_libraries(game) {
                library.sha1().unwrap();
                assert!(
                    library
                        .url()
                        .starts_with("https://files.prismlauncher.org/fmllibs/")
                );
                assert!(!library.name.contains('/'));
            }
        }
    }
}
