//! The Fenek Link server mod for a server's owner: the jar of the mod version
//! the launcher's skins mod list names, from our update server, checked against that
//! release's SHA-256 sums there before it is saved. It goes on the owner's server, never
//! into a game, so it is not in the signed list of game builds.

use sha2::{Digest as _, Sha256};

/// Where the mod's releases are (as `skins_mod`'s jars).
const RELEASES: &str = "https://upd.lapi.sh/skins-mod/";
/// The first mod version with the server mod.
const FROM: (u64, u64, u64) = (1, 0, 48);
/// The jar is a few dozen KiB; anything near this is refused.
const MAX_JAR: usize = 4 * 1024 * 1024;
/// The release's sums file, a line per jar.
const MAX_SUMS: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// No mod version with the server mod is known yet.
    Unknown,
    /// The update server did not answer, or the file is not the one its sums name.
    Unavailable,
}

/// `1.0.48` as numbers; None for anything else.
fn numbers(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.split('.');
    let n = |p: Option<&str>| {
        p.filter(|p| (1..=9).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))?
            .parse()
            .ok()
    };
    let out = (n(parts.next())?, n(parts.next())?, n(parts.next())?);
    parts.next().is_none().then_some(out)
}

/// The jar's name for a mod version that has it.
pub fn file_name(version: &str) -> Option<String> {
    (numbers(version)? >= FROM).then(|| format!("fenekskins-link-{version}.jar"))
}

/// The SHA-256 a release's `SHA256SUMS` gives `name` (either sums mode).
pub fn sum_of(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (sum, file) = line.split_once(' ')?;
        let file = file.trim_start().trim_start_matches('*');
        (file == name && sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| sum.to_ascii_lowercase())
    })
}

/// The jar's name and bytes, checked.
pub async fn fetch(app_version: &str, version: &str) -> Result<(String, Vec<u8>), Problem> {
    let name = file_name(version).ok_or(Problem::Unknown)?;
    let client = crate::net::PublicClient::new(crate::net::SourcePolicy::SkinsMod, app_version)
        .map_err(|_| Problem::Unavailable)?;
    let get = |file: String, max: usize| {
        let client = &client;
        async move {
            let url = url::Url::parse(&format!("{RELEASES}{version}/{file}"))
                .map_err(|_| Problem::Unavailable)?;
            let request = client.get(&url).map_err(|_| Problem::Unavailable)?;
            match client.get_bounded(request, max).await {
                Ok((status, _, bytes)) if status.is_success() => Ok(bytes),
                Ok((status, _, _)) if status == reqwest::StatusCode::NOT_FOUND => {
                    Err(Problem::Unknown)
                }
                _ => Err(Problem::Unavailable),
            }
        }
    };
    let sums = get("SHA256SUMS".to_owned(), MAX_SUMS).await?;
    let sums = String::from_utf8(sums).map_err(|_| Problem::Unavailable)?;
    let want = sum_of(&sums, &name).ok_or(Problem::Unknown)?;
    let jar = get(name.clone(), MAX_JAR).await?;
    if hex::encode(Sha256::digest(&jar)) != want {
        return Err(Problem::Unavailable);
    }
    Ok((name, jar))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_versions_with_the_server_mod_have_its_jar() {
        assert_eq!(
            file_name("1.0.49").as_deref(),
            Some("fenekskins-link-1.0.49.jar")
        );
        assert_eq!(
            file_name("1.0.48").as_deref(),
            Some("fenekskins-link-1.0.48.jar")
        );
        assert_eq!(file_name("1.0.47"), None);
        assert_eq!(
            file_name("2.0.0").as_deref(),
            Some("fenekskins-link-2.0.0.jar")
        );
        for junk in [
            "",
            "1.0",
            "1.0.48/../x",
            "1.0.48.1",
            "a.b.c",
            "1.0.4800000000",
        ] {
            assert_eq!(file_name(junk), None, "{junk}");
        }
    }

    #[test]
    fn a_sum_is_read_only_for_its_own_file() {
        let a = "a".repeat(64);
        let b = "B".repeat(64);
        let sums = format!(
            "{a} *fenekskins-fabric-1.21-1.0.49.jar\n{b}  fenekskins-link-1.0.49.jar\nbad *fenekskins-link-1.0.50.jar\n"
        );
        assert_eq!(
            sum_of(&sums, "fenekskins-link-1.0.49.jar"),
            Some("b".repeat(64))
        );
        assert_eq!(sum_of(&sums, "fenekskins-link-1.0.50.jar"), None);
        assert_eq!(sum_of(&sums, "fenekskins-link-1.0.48.jar"), None);
    }
}
