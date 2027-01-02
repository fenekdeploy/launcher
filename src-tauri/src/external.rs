//! Opening external HTTPS pages in the system browser through a Rust allowlist
//! The webview never receives a generic opener
//! permission; it can only ask for one of a few fixed destinations.

use serde::{Deserialize, Serialize};
use url::Url;

use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::launch::crash::CrashKind;

/// Fixed official destinations the UI may open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExternalLink {
    BuyMinecraft,
    CreateProfile,
    XboxProfile,
    FamilySettings,
    /// Where a Microsoft account's Java skin is changed.
    MinecraftSkin,
    MinecraftHelp,
    MinecraftEula,
    /// This project's source repository.
    SourceCode,
    /// The launcher's terms and privacy policy on the project's site.
    Terms,
    Privacy,
    /// The page of the public mirror of game files the downloads may use
    /// named where it serves them.
    PublicMirror,
    /// Our community Discord server: the site's short link to its invite.
    Discord,
    /// Our official subreddit (r/FenekLauncher): the site's short link.
    Reddit,
    /// The site's page for writing to us, when the launcher cannot send a report itself.
    Contact,
}

impl ExternalLink {
    pub fn key(self) -> &'static str {
        match self {
            Self::BuyMinecraft => "buy_minecraft",
            Self::CreateProfile => "create_profile",
            Self::XboxProfile => "xbox_profile",
            Self::FamilySettings => "family_settings",
            Self::MinecraftSkin => "minecraft_skin",
            Self::MinecraftHelp => "minecraft_help",
            Self::MinecraftEula => "minecraft_eula",
            Self::SourceCode => "source_code",
            Self::Terms => "terms",
            Self::Privacy => "privacy",
            Self::PublicMirror => "public_mirror",
            Self::Discord => "discord",
            Self::Reddit => "reddit",
            Self::Contact => "contact",
        }
    }

    pub fn url(self) -> &'static str {
        match self {
            Self::BuyMinecraft => {
                "https://www.minecraft.net/en-us/store/minecraft-java-bedrock-edition-pc"
            }
            Self::CreateProfile => "https://www.minecraft.net/en-us/msaprofile",
            Self::XboxProfile => "https://www.xbox.com/en-US/live",
            Self::FamilySettings => "https://account.microsoft.com/family",
            Self::MinecraftSkin => "https://www.minecraft.net/en-us/msaprofile/mygames/editskin",
            Self::MinecraftHelp => "https://help.minecraft.net/",
            Self::MinecraftEula => "https://www.minecraft.net/en-us/eula",
            Self::SourceCode => "https://github.com/fenekdeploy/launcher",
            Self::Terms => "https://fenek.to/terms/",
            Self::Privacy => "https://fenek.to/privacy/",
            Self::PublicMirror => crate::public_mirror::ABOUT,
            Self::Discord => "https://fenek.to/ds/",
            Self::Reddit => "https://fenek.to/rd/",
            Self::Contact => "https://fenek.to/contact/?about=launcher",
        }
    }

    /// Destination URL for this link: takes a signed override (`external-links`)
    /// only when it stays strictly on the built-in host and passes [`check_allowed`].
    pub fn resolve(self) -> String {
        let data = crate::signed_data::current(crate::signed_data::EXTERNAL_LINKS);
        self.resolve_in(data.as_deref())
    }

    pub(crate) fn resolve_in(self, data: Option<&serde_json::Value>) -> String {
        let built_in = self.url();
        let Some(expected_host) = Url::parse(built_in)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
        else {
            return built_in.to_owned();
        };
        if let Some(candidate) = data
            .and_then(|d| d.get("links"))
            .and_then(|l| l.get(self.key()))
            .and_then(serde_json::Value::as_str)
            .filter(|u| {
                u.len() <= 256
                    && !u.contains('\\')
                    && !u.contains("..")
                    && u.bytes().all(|b| b.is_ascii_graphic())
            })
            && let Ok(parsed) = check_allowed(candidate)
            && parsed.host_str() == Some(expected_host.as_str())
        {
            return candidate.to_owned();
        }
        built_in.to_owned()
    }
}

/// Hosts the launcher may open. The sign-in host is allowed only for the
/// authorization endpoint path. The feed links to Minecraft's
/// articles, to YouTube and Twitch, and to its own pages.
const ALLOWED_HOSTS: &[&str] = &[
    "www.minecraft.net",
    "help.minecraft.net",
    "www.xbox.com",
    "account.microsoft.com",
    "feed.lapi.sh",
    "www.youtube.com",
    "youtu.be",
    "www.twitch.tv",
    // A creator's VK videos.
    "vkvideo.ru",
];
/// The public mirror's own page, at its root only.
const PUBLIC_MIRROR_PAGE: (&str, &str) = ("bmclapidoc.bangbang93.com", "/");
const SIGN_IN_HOST: &str = "login.microsoftonline.com";
const SIGN_IN_PATH: &str = "/consumers/oauth2/v2.0/authorize";
/// Google's sign-in for connecting the worlds' cloud, only at its
/// authorization path.
const GOOGLE_SIGN_IN: (&str, &str) = ("accounts.google.com", "/o/oauth2/v2/auth");
/// Block explorers, where a creator's payout is seen (stage 3): each
/// host only under its transaction path (tronscan keeps the ID after `#`).
const EXPLORERS: &[(&str, &str)] = &[
    ("tronscan.org", "/"),
    ("tonviewer.com", "/transaction/"),
    ("bscscan.com", "/tx/"),
    ("etherscan.io", "/tx/"),
    ("solscan.io", "/tx/"),
    ("mempool.space", "/tx/"),
    ("litecoinspace.org", "/tx/"),
];
/// The project's site is allowed only for its terms and privacy pages, as the
/// installer links them; the site sends each to the reader's language.
const SITE_HOST: &str = "fenek.to";
/// A creator's Telegram post: t.me only at `/<channel>/<post>`.
const TELEGRAM_HOST: &str = "t.me";
/// A creator's VK post, Rutube video and Twitch clip, each host only at
/// that path.
const VK_HOST: &str = "vk.com";
const RUTUBE_HOST: &str = "rutube.ru";
const CLIPS_HOST: &str = "clips.twitch.tv";
/// The site's pages a fixed link opens: the terms, the privacy notice and the short links
/// to our Discord server and official subreddit, and the contact page.
const SITE_PAGES: &[&str] = &["/terms/", "/privacy/", "/ds/", "/rd/", "/contact/"];
/// The site's languages the launcher knows (`shared/help-errors.json`, as the site's
/// addresses write them): a help page opens in the launcher's language when the site has
/// it, else in the source language.
static SITE_LANGUAGES: std::sync::LazyLock<Vec<String>> = std::sync::LazyLock::new(|| {
    serde_json::from_str(include_str!("../../shared/help-errors.json"))
        .map(|data| crate::signed_data::help_pages::languages_in(&data))
        .unwrap_or_default()
});
/// github.com is allowed only for this project's repository.
const SOURCE_HOST: &str = "github.com";
const SOURCE_PATH: &str = "/fenekdeploy/launcher";

/// Validates a URL against the allowlist: HTTPS, exact host, default port, no
/// credentials.
pub fn check_allowed(raw: &str) -> LauncherResult<Url> {
    let refuse = || {
        LauncherError::new(
            ErrorCode::PermissionDenied,
            "This link is not on the launcher's list of allowed destinations.",
        )
    };
    let url = Url::parse(raw).map_err(|_| refuse())?;
    let host = url.host_str().ok_or_else(refuse)?;
    let source_ok = host == SOURCE_HOST
        && (url.path() == SOURCE_PATH || url.path().starts_with(&format!("{SOURCE_PATH}/")));
    let host_ok = ALLOWED_HOSTS.contains(&host)
        || (host == SIGN_IN_HOST && url.path() == SIGN_IN_PATH)
        || (host, url.path()) == GOOGLE_SIGN_IN
        || EXPLORERS.iter().any(|(h, path)| {
            host == *h && (url.path() == *path || (path.len() > 1 && url.path().starts_with(path)))
        })
        || (host == SITE_HOST && SITE_PAGES.contains(&url.path()))
        || (host == SITE_HOST
            && url.query().is_none()
            && url.fragment().is_none()
            && help_page(url.path()))
        || (host == TELEGRAM_HOST && url.query().is_none() && telegram_post(url.path()))
        || (url.query().is_none()
            && ((host == VK_HOST && vk_post(url.path()))
                || (host == RUTUBE_HOST && rutube_video(url.path()))
                || (host == CLIPS_HOST && twitch_clip(url.path()))))
        || (host == PUBLIC_MIRROR_PAGE.0
            && url.path() == PUBLIC_MIRROR_PAGE.1
            && url.query().is_none()
            && url.fragment().is_none())
        || source_ok;
    if url.scheme() != "https"
        || !host_ok
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(refuse());
    }
    Ok(url)
}

/// The help's own pages the launcher links by name (shared/help-pages.json): the phone's
/// touch controls from "Touch controls" (stage 5).
const HELP_PAGES: &[&str] = &["touch-controls"];

/// A page of the site in a language, as the site links it: the source language at the root, the
/// other languages under theirs, a slash at the end (`https://fenek.to/<tag>/help/x/`).
/// `rest` is the page's path without slashes at its ends, empty for the home page.
pub fn site_page(lang: &str, rest: &str) -> String {
    let lang = lang.to_ascii_lowercase();
    let head = if lang == "en" {
        String::new()
    } else {
        format!("/{lang}")
    };
    if rest.is_empty() {
        format!("https://{SITE_HOST}{head}/")
    } else {
        format!("https://{SITE_HOST}{head}/{rest}/")
    }
}

/// `[/<lang>]/help/crash-<cause>/` or `[/<lang>]/help/error-<code>/`: the help's page of
/// a crash's cause or of an error message's code, or one of [`HELP_PAGES`] or
/// pages added by signed `help-pages`; a source-language page has no language in its
/// address.
fn help_page(path: &str) -> bool {
    help_page_with(path, &crate::signed_data::help_pages::pages())
}

fn help_page_with(path: &str, added_pages: &[String]) -> bool {
    let Some(path) = path.strip_prefix('/').and_then(|p| p.strip_suffix('/')) else {
        return false;
    };
    let rest = match path.split_once('/') {
        Some((lang, rest)) if lang != "en" && is_site_language(lang) => rest,
        _ => path,
    };
    if rest
        .strip_prefix("help/")
        .is_some_and(|name| HELP_PAGES.contains(&name) || added_pages.iter().any(|p| p == name))
    {
        return true;
    }
    let Some(name) = rest
        .strip_prefix("help/crash-")
        .or_else(|| rest.strip_prefix("help/error-"))
    else {
        return false;
    };
    (1..=40).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
        && !name.starts_with('-')
        && !name.ends_with('-')
}

/// The site's language for the launcher's `language`, else the source one.
pub(crate) fn site_language(language: &str) -> String {
    site_language_of(language, &crate::signed_data::help_pages::languages())
}

/// All site languages in lowercase URL-segment form (`pt-br`): built-in languages
/// (`shared/help-errors.json`) plus any added by the update server (`help-pages`).
pub fn site_languages() -> Vec<String> {
    site_languages_of(&crate::signed_data::help_pages::languages())
}

fn site_languages_of(added: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for lang in SITE_LANGUAGES.iter().chain(added) {
        if !out.iter().any(|existing| existing == lang) {
            out.push(lang.clone());
        }
    }
    out
}

/// [`site_language`] with the languages the update server added.
fn site_language_of(language: &str, added: &[String]) -> String {
    // A language tag is short; anything longer is no language the site has. The site
    // writes a tag in lower case with `-` (`pt-br`): the whole tag is tried first, then
    // its first part (`de-AT` → `de`).
    let tag = if language.len() > 35 {
        String::new()
    } else {
        language.to_ascii_lowercase().replace('_', "-")
    };
    let primary = tag.split('-').next().unwrap_or_default();
    let known = || SITE_LANGUAGES.iter().chain(added).map(String::as_str);
    known()
        .find(|l| *l == tag)
        .or_else(|| known().find(|l| *l == primary))
        .unwrap_or("en")
        .to_owned()
}

/// Whether `lang` is one of the site's languages: built in or added by the update server.
fn is_site_language(lang: &str) -> bool {
    SITE_LANGUAGES.iter().any(|l| l == lang)
        || crate::signed_data::help_pages::languages()
            .iter()
            .any(|l| l == lang)
}

/// The error codes the site has a page for: the launcher's list (`shared/help-errors.json`)
/// and the known codes the update server added since.
pub fn help_error_codes() -> Vec<ErrorCode> {
    help_error_codes_of(&crate::signed_data::help_pages::codes())
}

fn help_error_codes_of(added: &[String]) -> Vec<ErrorCode> {
    let built_in: serde_json::Value =
        serde_json::from_str(include_str!("../../shared/help-errors.json")).unwrap_or_default();
    let mut codes: Vec<ErrorCode> = Vec::new();
    for name in crate::signed_data::help_pages::codes_in(&built_in)
        .iter()
        .chain(added)
    {
        if let Ok(code) =
            serde_json::from_value::<ErrorCode>(serde_json::Value::String(name.clone()))
            && !codes.contains(&code)
        {
            codes.push(code);
        }
    }
    codes
}

/// A help page's name from a value's serde name: `out_of_memory` and `DISK_FULL` become
/// `out-of-memory` and `disk-full`.
fn help_name(value: impl Serialize) -> LauncherResult<String> {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(|s| s.to_ascii_lowercase().replace('_', "-")))
        .ok_or_else(|| {
            LauncherError::new(
                ErrorCode::PermissionDenied,
                "This link is not on the launcher's list of allowed destinations.",
            )
        })
}

/// The help's page of a crash's cause on the site, in `language` when the site
/// has it, else in the source language: `https://fenek.to/<tag>/help/crash-out-of-memory/`.
pub fn crash_help_url(kind: CrashKind, language: &str) -> LauncherResult<Url> {
    let lang = site_language(language);
    let name = help_name(kind)?;
    check_allowed(&site_page(&lang, &format!("help/crash-{name}")))
}

/// The help's page of an error message's code on the site (stage 2), in `language`
/// when the site has it, else in the source language: `https://fenek.to/<tag>/help/error-disk-full/`.
pub fn error_help_url(code: ErrorCode, language: &str) -> LauncherResult<Url> {
    let lang = site_language(language);
    let name = help_name(code)?;
    check_allowed(&site_page(&lang, &format!("help/error-{name}")))
}

/// The help's page on the phone's touch controls (stage 5), in `language` when the
/// site has it, else in the source language: `https://fenek.to/<tag>/help/touch-controls/`.
pub fn touch_help_url(language: &str) -> LauncherResult<Url> {
    let lang = site_language(language);
    check_allowed(&site_page(&lang, "help/touch-controls"))
}

/// `/<channel>/<post>`: a public channel's name and a post's number.
fn telegram_post(path: &str) -> bool {
    let Some((channel, post)) = path.strip_prefix('/').and_then(|p| p.split_once('/')) else {
        return false;
    };
    (5..=32).contains(&channel.len())
        && channel
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic())
        && channel
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && (1..=10).contains(&post.len())
        && !post.starts_with('0')
        && post.bytes().all(|b| b.is_ascii_digit())
}

/// `/wall-123_456`.
fn vk_post(path: &str) -> bool {
    path.strip_prefix("/wall")
        .and_then(|rest| rest.split_once('_'))
        .is_some_and(|(owner, id)| {
            let bare = owner.strip_prefix('-').unwrap_or(owner);
            let number = |t: &str| {
                (1..=19).contains(&t.len())
                    && !t.starts_with('0')
                    && t.bytes().all(|b| b.is_ascii_digit())
            };
            number(bare) && number(id)
        })
}

/// `/video/<32 hexadecimal digits>/`.
fn rutube_video(path: &str) -> bool {
    path.strip_prefix("/video/")
        .and_then(|rest| rest.strip_suffix('/'))
        .is_some_and(|id| {
            id.len() == 32
                && id
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}

/// `/<slug>`.
fn twitch_clip(path: &str) -> bool {
    path.strip_prefix('/').is_some_and(|slug| {
        (1..=100).contains(&slug.len())
            && slug
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_links_are_allowed() {
        for link in [
            ExternalLink::BuyMinecraft,
            ExternalLink::CreateProfile,
            ExternalLink::XboxProfile,
            ExternalLink::FamilySettings,
            ExternalLink::MinecraftSkin,
            ExternalLink::MinecraftHelp,
            ExternalLink::MinecraftEula,
            ExternalLink::SourceCode,
            ExternalLink::Terms,
            ExternalLink::Privacy,
            ExternalLink::PublicMirror,
            ExternalLink::Discord,
            ExternalLink::Reddit,
            ExternalLink::Contact,
        ] {
            assert!(check_allowed(link.url()).is_ok(), "{link:?}");
        }
        assert!(
            check_allowed(
                "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize?client_id=x"
            )
            .is_ok()
        );
    }

    #[test]
    fn feed_destinations_are_allowed() {
        for good in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtu.be/dQw4w9WgXcQ",
            "https://www.twitch.tv/some_streamer",
            "https://feed.lapi.sh/play/yt/dQw4w9WgXcQ?lang=ru",
            "https://www.minecraft.net/en-us/article/minecraft-java-edition-1-21",
            "https://vkvideo.ru/video-1_2",
            "https://t.me/annplays/42",
            "https://vk.com/wall-123_456",
            "https://rutube.ru/video/9ae8e8a6dc58bdad66190475f9872ecd/",
            "https://clips.twitch.tv/BraveTenderOwl-x_Y1",
            "https://accounts.google.com/o/oauth2/v2/auth?client_id=x",
        ] {
            assert!(check_allowed(good).is_ok(), "{good}");
        }
        for bad in [
            "https://accounts.google.com/",
            "https://accounts.google.com/signin/v2/identifier",
            // The video platforms' sign-ins are not opened (the creator
            // program links channels by the link in a video).
            "https://id.vk.com/authorize?client_id=x",
            "https://id.twitch.tv/oauth2/authorize?client_id=x",
            "https://t.me/annplays",
            "https://t.me/c/1234567890/5",
            "https://t.me/annplays/42/1",
            "https://t.me/annplays/42?start=x",
            "https://t.me/joinchat/abc",
            "https://t.me/addstickers/abc",
            "http://t.me/annplays/42",
            "https://vk.com/",
            "https://vk.com/id1",
            "https://vk.com/wall-0123_4",
            "https://vk.com/wall-1_2?w=x",
            "https://vk.com/away.php",
            "https://rutube.ru/",
            "https://rutube.ru/video/9AE8E8A6DC58BDAD66190475F9872ECD/",
            "https://rutube.ru/channel/1/",
            "https://clips.twitch.tv/",
            "https://clips.twitch.tv/a/b",
        ] {
            assert!(check_allowed(bad).is_err(), "{bad}");
        }
        for bad in [
            "http://www.youtube.com/watch?v=x",
            "https://youtube.com.evil.example/",
            "https://m.youtube.com/watch?v=x",
            "https://twitch.tv.evil.example/",
            "https://www.twitch.tv:444/x",
            "https://user@www.twitch.tv/x",
            "https://evil.lapi.sh/",
            "https://feed.lapi.sh.evil.example/",
            "javascript://www.youtube.com/%0aalert(1)",
            "data:text/html,<script>alert(1)</script>",
        ] {
            assert!(check_allowed(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn everything_else_is_refused() {
        for bad in [
            "http://www.minecraft.net/",
            "https://www.minecraft.net.evil.example/",
            "https://evil.example/?u=https://www.minecraft.net",
            "https://user:pass@www.minecraft.net/",
            "https://www.minecraft.net:8443/",
            "https://login.microsoftonline.com/common/oauth2/v2.0/logout",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "minecraft://launch",
            "https://github.com/other/repo",
            "https://bmclapidoc.bangbang93.com/other",
            "https://bmclapidoc.bangbang93.com/?u=x",
            "https://bmclapi2.bangbang93.com/",
            "https://github.com/fenekdeploy/launcher-evil",
            "https://fenek.to/",
            "https://fenek.to/terms",
            "https://fenek.to/terms/../admin/",
            "https://fenek.to/termsx/",
            "https://fenek.to:8443/terms/",
            "https://evil.lapi.sh/terms/",
            "https://fenek.to.evil.example/terms/",
            "http://fenek.to/terms/",
            "https://fenek.to/ru/help/not-starting/",
            "https://fenek.to/de/help/crash-out-of-memory/",
            "https://fenek.to/en/help/crash-out-of-memory/",
            "https://fenek.to/pt-BR/help/crash-out-of-memory/",
            "https://fenek.to/ru/help/crash-out-of-memory",
            "https://fenek.to/ru/help/crash-/",
            "https://fenek.to/ru/help/crash--x/",
            "https://fenek.to/ru/help/crash-out_of_memory/",
            "https://fenek.to/ru/help/crash-out-of-memory/x/",
            "https://fenek.to/ru/help/crash-out-of-memory//",
            "https://fenek.to/ru/help/crash-out-of-memory/?q=1",
            "https://fenek.to/ru/help/crash-out-of-memory/#x",
            "https://fenek.to/ru/help/crash-OUT/",
            "https://fenek.to/ru/help/crash-x/../../admin/",
            "https://fenek.to/ru/help/crash-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/",
            "https://fenek.to/ru/ru/help/crash-out-of-memory/",
            "https://evil.lapi.sh/ru/help/crash-out-of-memory/",
            "https://fenek.to/ru/help/error-/",
            "https://fenek.to/ru/help/error-DISK_FULL/",
            "https://fenek.to/ru/help/error-disk_full/",
            "https://fenek.to/ru/help/error-disk-full/x/",
            "https://fenek.to/help/error-disk-full/?q=1",
            "https://fenek.to/de/help/error-disk-full/",
            "https://fenek.to/ru/help/errors-disk-full/",
            "https://fenek.to/ru/help/exit-1/",
            "",
        ] {
            assert!(check_allowed(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_update_server_only_adds_help_languages_and_known_codes() {
        let added = vec!["de".to_owned()];
        assert_eq!(site_language_of("de-AT", &added), "de");
        assert_eq!(site_language_of("de-AT", &[]), "en");
        assert_eq!(site_language_of("ru", &added), "ru");
        let added = vec!["pt-br".to_owned(), "es".to_owned()];
        assert_eq!(site_language_of("pt-BR", &added), "pt-br");
        assert_eq!(site_language_of("pt_BR", &added), "pt-br");
        assert_eq!(site_language_of("pt-PT", &added), "en");
        assert_eq!(site_language_of("es-419", &added), "es");
        assert_eq!(site_language_of("RU", &added), "ru");

        let built_in = help_error_codes_of(&[]);
        assert!(built_in.contains(&ErrorCode::DiskFull));
        assert!(!built_in.contains(&ErrorCode::OperationCancelled));
        let more = help_error_codes_of(&[
            "OPERATION_CANCELLED".to_owned(),
            "NO_SUCH_CODE".to_owned(),
            "DISK_FULL".to_owned(),
        ]);
        assert_eq!(more.len(), built_in.len() + 1);
        assert!(more.contains(&ErrorCode::OperationCancelled));
    }

    #[test]
    fn every_error_code_with_a_help_page_opens_in_the_launchers_language() {
        // The site's list of codes with a page (shared with site/src/help/errors.ts).
        let shared: serde_json::Value =
            serde_json::from_str(include_str!("../../shared/help-errors.json")).expect("json");
        let codes = shared["codes"].as_array().expect("codes");
        assert!(codes.len() >= 24);
        for code in codes {
            let name = code.as_str().expect("name");
            let code: ErrorCode = serde_json::from_value(code.clone()).expect("a known code");
            let slug = name.to_ascii_lowercase().replace('_', "-");
            for (language, head) in [("ru", "/ru"), ("en-US", ""), ("ar-EG", "/ar"), ("fr", "")] {
                let url = error_help_url(code, language).expect("allowed");
                assert_eq!(
                    url.as_str(),
                    format!("https://fenek.to{head}/help/error-{slug}/")
                );
            }
        }
        assert_eq!(
            error_help_url(ErrorCode::DiskFull, "ru-RU")
                .expect("allowed")
                .as_str(),
            "https://fenek.to/ru/help/error-disk-full/"
        );
    }

    #[cfg(dev_tree)] // its shared/ file stays in the development repository
    #[test]
    fn the_touch_controls_help_opens_in_the_launchers_language_and_no_other_page() {
        let shared: serde_json::Value =
            serde_json::from_str(include_str!("../../shared/help-pages.json")).expect("json");
        let pages = shared["pages"].as_array().expect("pages");
        for page in HELP_PAGES {
            assert!(pages.iter().any(|p| p == page), "{page} is not a help page");
        }
        for (language, head) in [("ru", "/ru"), ("ar-SA", "/ar"), ("en", ""), ("ja", "")] {
            assert_eq!(
                touch_help_url(language).expect("allowed").as_str(),
                format!("https://fenek.to{head}/help/touch-controls/")
            );
        }
        for refused in [
            "https://fenek.to/ru/help/touch-controls/?x=1",
            "https://fenek.to/ru/help/touch-controls/#a",
            "https://fenek.to/fr/help/touch-controls/",
            "https://fenek.to/ru/help/touch-controls",
            "https://fenek.to/ru/help/first-run/",
            "https://fenek.to/en/help/touch-controls/",
            "https://fenek.to/ru/help/touch-controls-x/",
            "http://fenek.to/ru/help/touch-controls/",
        ] {
            assert!(check_allowed(refused).is_err(), "{refused}");
        }
    }

    #[cfg(dev_tree)] // its shared/ file stays in the development repository
    #[test]
    fn every_crash_cause_with_a_help_page_opens_in_the_launchers_language() {
        // The site's list of causes with a page (shared with site/src/help/crash.ts): one
        // for every cause the analyzer knows, no more and no fewer.
        let shared: serde_json::Value =
            serde_json::from_str(include_str!("../../shared/help-crash.json")).expect("json");
        let kinds = shared["kinds"].as_array().expect("kinds");
        let listed: std::collections::BTreeSet<&str> =
            kinds.iter().map(|k| k.as_str().expect("name")).collect();
        let known: std::collections::BTreeSet<&str> =
            CrashKind::ALL.iter().map(|k| k.as_str()).collect();
        assert_eq!(listed, known);
        for kind in kinds {
            let name = kind.as_str().expect("name");
            let kind: CrashKind = serde_json::from_value(kind.clone()).expect("a known cause");
            let slug = name.replace('_', "-");
            for (language, head) in [
                ("ru", "/ru"),
                ("en-GB", ""),
                ("ar", "/ar"),
                ("pt-BR", "/pt-br"),
                ("pt-PT", ""),
                ("es-MX", "/es"),
                ("de", ""),
                ("", ""),
            ] {
                let url = crash_help_url(kind, language).expect("allowed");
                assert_eq!(
                    url.as_str(),
                    format!("https://fenek.to{head}/help/crash-{slug}/")
                );
            }
        }
        assert_eq!(
            crash_help_url(CrashKind::OutOfMemory, "RU-ru")
                .expect("allowed")
                .as_str(),
            "https://fenek.to/ru/help/crash-out-of-memory/"
        );
        assert_eq!(
            crash_help_url(CrashKind::OutOfMemory, &format!("ru-{}", "x".repeat(100)))
                .expect("allowed")
                .as_str(),
            "https://fenek.to/help/crash-out-of-memory/"
        );
    }

    #[cfg(dev_tree)] // its shared/ file stays in the development repository
    #[test]
    fn external_links_override_stays_strictly_on_the_built_in_host() {
        let shared: serde_json::Value =
            serde_json::from_str(include_str!("../../shared/external-links.json")).expect("json");
        let all = [
            ExternalLink::BuyMinecraft,
            ExternalLink::CreateProfile,
            ExternalLink::XboxProfile,
            ExternalLink::FamilySettings,
            ExternalLink::MinecraftSkin,
            ExternalLink::MinecraftHelp,
            ExternalLink::MinecraftEula,
            ExternalLink::SourceCode,
            ExternalLink::Terms,
            ExternalLink::Privacy,
            ExternalLink::PublicMirror,
            ExternalLink::Discord,
            ExternalLink::Reddit,
            ExternalLink::Contact,
        ];
        for link in all {
            assert_eq!(
                shared["links"][link.key()].as_str(),
                Some(link.url()),
                "{link:?}"
            );
            assert_eq!(link.resolve_in(Some(&shared)), link.url());
        }
        // Same-host path update is accepted.
        let moved = serde_json::json!({
            "links": {
                "buy_minecraft": "https://www.minecraft.net/en-us/store/minecraft-deluxe-collection-pc",
                "source_code": "https://github.com/fenekdeploy/launcher/releases",
            }
        });
        assert_eq!(
            ExternalLink::BuyMinecraft.resolve_in(Some(&moved)),
            "https://www.minecraft.net/en-us/store/minecraft-deluxe-collection-pc"
        );
        assert_eq!(
            ExternalLink::SourceCode.resolve_in(Some(&moved)),
            "https://github.com/fenekdeploy/launcher/releases"
        );
        // Host switch, allowlist bypass, scheme downgrade or traversal falls back to built-in.
        for bad in [
            serde_json::json!({"links": {"buy_minecraft": "https://help.minecraft.net/store"}}),
            serde_json::json!({"links": {"buy_minecraft": "https://evil.example/store"}}),
            serde_json::json!({"links": {"buy_minecraft": "http://www.minecraft.net/store"}}),
            serde_json::json!({"links": {"buy_minecraft": "https://www.minecraft.net/../evil"}}),
            serde_json::json!({"links": {"source_code": "https://github.com/evil/launcher"}}),
            serde_json::json!({"links": {"terms": "https://fenek.to/other/"}}),
            serde_json::json!({"links": {"public_mirror": "https://bmclapidoc.bangbang93.com/x"}}),
        ] {
            for link in all {
                assert_eq!(link.resolve_in(Some(&bad)), link.url(), "{link:?} {bad}");
            }
        }
    }

    #[test]
    fn signed_help_pages_and_site_languages_extend_without_duplicating() {
        assert!(!help_page_with("/ru/help/gamepad-guide/", &[]));
        assert!(help_page_with(
            "/ru/help/gamepad-guide/",
            &["gamepad-guide".to_owned()]
        ));
        let langs = site_languages_of(&["ru".to_owned(), "de".to_owned()]);
        assert!(langs.contains(&"de".to_owned()));
        assert_eq!(langs.iter().filter(|l| l.as_str() == "ru").count(), 1);
    }
}
