//! Unauthenticated HTTPS access to public metadata and artifact sources
//!
//!
//! - HTTPS only; every request URL and every redirect hop must match the exact host
//!   allowlist of its source category; at most five redirects.
//! - Names on the allowlist must resolve to public addresses: the client's DNS
//!   resolver rejects loopback, private, link-local and other special-purpose ranges
//!   for them. Requests can only target allowlisted names, so any other lookup is the
//!   user's configured proxy, which is resolved normally (the proxy then resolves the
//!   destination itself).
//! - Never carries credentials; it is a separate client from the auth client.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use url::Url;

use crate::error::{ErrorCode, LauncherError, LauncherResult, SafeValue};

/// Source categories with their exact allowed hosts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourcePolicy {
    /// Version catalog, descriptors and asset indexes.
    MojangMetadata,
    /// Client JARs, libraries, logging configs and asset objects.
    MojangArtifacts,
    /// Adoptium API and runtime archives (including the GitHub release redirect).
    Adoptium,
    /// Mod loader metadata, installers and libraries: Fabric, Quilt, Forge and
    /// NeoForge.
    ModLoaders,
    /// Our crash report service; reports leave only when the player sends them
    ///
    CrashReports,
    /// Game log links: the player's own scrubbed logs, sent only when they
    /// press "Make a link", and their deletes. Not on the mirror.
    LogShare,
    /// Files of the catalog of mods, checked against the SHA-256 the
    /// catalog gives. Not on the download mirror.
    ModsCatalog,
    /// The start page feed: our service only, nothing of Mojang,
    /// YouTube or Twitch.
    Feed,
    /// Ads for Minecraft servers: our service only; the advertised
    /// servers are asked nothing until the player presses Play.
    ServerAds,
    /// The catalog of servers players add: our service only; the
    /// servers in it are asked nothing until the player presses Play.
    Monitor,
    /// Reviews the player sends: our service only, asked only when the
    /// player sends a review or opens their reviews.
    Reviews,
    /// Anonymous statistics without IDs: our service only, a ping a
    /// day and ad counts an hour; never while the player turned them off.
    Stats,
    /// The creator program: our service only, asked when the
    /// launcher starts and when the player opens Earn.
    Earn,
    /// Sync between the player's devices: our service only, with the
    /// launcher account, while the player has sync on.
    Sync,
    /// The player's own OneDrive: the launcher's app folder there,
    /// through Microsoft Graph, with the player's token, for their worlds and
    /// screenshots. Not on the mirror.
    OneDrive,
    /// The player's own Google Drive: the launcher's app data folder
    /// there, with the player's token, for their worlds and screenshots. Not
    /// on the mirror.
    GoogleDrive,
    /// The Fenek Skins jars on this repository's GitHub releases,
    /// with the hosts GitHub redirects release downloads to.
    SkinsMod,
    /// NVIDIA's RTX Remix for Minecraft: the release archive the launcher
    /// pins, from its GitHub releases (and the hosts GitHub redirects them to), or
    /// from the download mirror.
    RtxRemix,
    /// The signed list of those jars on the update server: one small
    /// file, no player data, not on the mirror.
    SkinsModList,
    /// The skins of the player's own Microsoft accounts, for their heads
    /// Mojang's public session server and texture host, asked by
    /// profile ID without any token. Not on the mirror.
    MojangSkins,
    /// The versions Mojang's list does not have: our signed list, their
    /// version files and game jars under `/versions/` on the update server
    /// only. Not on the mirror.
    ExtraVersions,
    /// The signed list of the ways to our servers: one small file on
    /// the update server, no player data, not on the mirror.
    Routes,
    /// The Javas 8, 17 and 21 for a phone: our own builds, under
    /// `/phone-java/` on the update server only, checked against the SHA-256 the
    /// app has built in (`shared/phone-runtimes.json`). Not on the mirror.
    PhoneJava,
    /// Mesa for zink on Adreno phones (stage 8): our own build, under
    /// `/phone-mesa/` on the update server only, checked against the sums of
    /// `shared/phone-mesa.json`. Not on the mirror.
    PhoneMesa,
    /// Native libraries a phone's game needs that its APK lacks: our own
    /// builds, under `/phone-natives/` on the update server only, checked against the
    /// sums of `shared/phone-natives.json`. Not on the mirror.
    PhoneNatives,
    /// LWJGL 2 for desktop Linux on ARM: our own build, under `/linux-arm/` on
    /// the update server only, checked against the sums of
    /// `shared/linux-arm-natives.json`. Not on the mirror.
    LinuxArm,
    /// Filming worlds of Fenek Studio's mods: files of our site's build under
    /// `/assets/film-` only, checked against the SHA-256 of the signed list. Not on the
    /// mirror.
    Filming,
}

// `launchermeta` is Mojang's previous metadata host; older descriptors still
// point their asset indexes there.
const MOJANG_METADATA_HOSTS: &[&str] = &["piston-meta.mojang.com", "launchermeta.mojang.com"];
const MOJANG_ARTIFACT_HOSTS: &[&str] = &[
    "piston-data.mojang.com",
    "launchermeta.mojang.com",
    // Mojang's previous artifact host; descriptors of older versions still use it.
    "launcher.mojang.com",
    "piston-meta.mojang.com",
    "libraries.minecraft.net",
    "resources.download.minecraft.net",
];
const ADOPTIUM_HOSTS: &[&str] = &[
    "api.adoptium.net",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];
const MOD_LOADER_HOSTS: &[&str] = &[
    "meta.fabricmc.net",
    "maven.fabricmc.net",
    "meta.quiltmc.org",
    "maven.quiltmc.org",
    "maven.minecraftforge.net",
    "files.minecraftforge.net",
    "maven.neoforged.net",
    // Legacy Fabric: its meta, its Maven and the repository that Maven
    // redirects to.
    "meta.legacyfabric.net",
    "maven.legacyfabric.net",
    "repo.legacyfabric.net",
    // LiteLoader: its releases, its snapshot Maven, and Maven Central
    // for the one library Mojang does not host (asm-all 5.2). Every file from
    // them is pinned in `shared/liteloader.json`.
    "dl.liteloader.com",
    "repo.mumfrey.com",
    "repo.maven.apache.org",
    // Cleanroom: its installers (checked by `.sha1` and `.sha256`) and
    // the Maven of its own libraries, which its profile pins by SHA-1; builds
    // before 0.6 take their Mixin from the Maven its developers named
    // in their build, also pinned by SHA-1.
    "repo.cleanroommc.com",
    "maven.cleanroommc.com",
    "maven.arcseekers.com",
    // Ornithe: its meta and its Maven (intermediary mappings and its
    // own libraries, each with a `.sha1` beside it).
    "meta.ornithemc.net",
    "maven.ornithemc.net",
    // Babric: its meta and its Maven (mappings and its logging setup, each
    // with a `.sha1` beside it; its LWJGL has none and is pinned by the SHA-1 the
    // launcher keeps).
    "meta.babric.glass-launcher.net",
    "maven.glass-launcher.net",
    // FML's libraries before 1.6: Forge's own host for them is gone; Prism
    // Launcher keeps the files, pinned by the SHA-1s FML checks.
    "files.prismlauncher.org",
    // ModLoader: Minecraft Mod Archive's originals, each named by its
    // SHA-256, and for builds published only as RAR our mirror's copies under
    // one path ([`crate::loader::modloader::MIRROR_COPIES`]); all pinned in
    // `shared/modloader.json`.
    "b2.mcarchive.net",
    // lwjgl3ify (stage 6): GT New Horizons' Maven, for its releases (each
    // checked by the `.sha1` and `.sha256` beside it), its `forgePatches`, which
    // the release's own profile pins by SHA-1, and the mods it needs, pinned in
    // `shared/lwjgl3ify-mods.json`.
    "nexus.gtnewhorizons.com",
    // LabyMod: its file host, its addon store and the repositories its
    // addons name. Every file from them is pinned by SHA-1 and SHA-256 in
    // `shared/labymod.json`.
    crate::loader::labymod::HOST,
    "flintmc.net",
    "maven.laby.net",
    "jitpack.io",
    "repo.spongepowered.org",
    // ChickenBones' and ProjectRed's Mavens for legacy Forge 1.7/1.8 DepLoader jars
    // (CodeChickenLib, ForgeMultipart, MrTJPCore, ForgeRelocation) whose embedded
    // `files.minecraftforge.net/maven` URLs now return 301/404; every downloaded jar
    // is verified against its `.sha1`.
    "chickenbones.net",
    "files.projectredwiki.com",
    crate::mirror::MIRROR_HOST,
];

/// Every host any policy allows; these names must resolve to public addresses.
const ALL_SOURCE_HOSTS: &[&str] = &[
    "piston-meta.mojang.com",
    "piston-data.mojang.com",
    "launcher.mojang.com",
    "launchermeta.mojang.com",
    "libraries.minecraft.net",
    "resources.download.minecraft.net",
    "api.adoptium.net",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "meta.fabricmc.net",
    "maven.fabricmc.net",
    "meta.quiltmc.org",
    "maven.quiltmc.org",
    "maven.minecraftforge.net",
    "files.minecraftforge.net",
    "maven.neoforged.net",
    "meta.legacyfabric.net",
    "maven.legacyfabric.net",
    "repo.legacyfabric.net",
    "dl.liteloader.com",
    "repo.mumfrey.com",
    "repo.maven.apache.org",
    "repo.cleanroommc.com",
    "maven.cleanroommc.com",
    "maven.arcseekers.com",
    "meta.ornithemc.net",
    "maven.ornithemc.net",
    "meta.babric.glass-launcher.net",
    "maven.glass-launcher.net",
    "files.prismlauncher.org",
    "b2.mcarchive.net",
    "nexus.gtnewhorizons.com",
    crate::loader::labymod::HOST,
    "flintmc.net",
    "maven.laby.net",
    "jitpack.io",
    "repo.spongepowered.org",
    "chickenbones.net",
    "files.projectredwiki.com",
    crate::mirror::MIRROR_HOST,
    "crash.lapi.sh",
    LOG_SHARE_HOST,
    crate::mods::FILES_HOST,
    crate::mods::CDN_HOST,
    "feed.lapi.sh",
    "servers.lapi.sh",
    "monitor.lapi.sh",
    "reviews.lapi.sh",
    "stats.lapi.sh",
    "earn.lapi.sh",
    "sync.lapi.sh",
    ONEDRIVE_API_HOST,
    "api.onedrive.com",
    GOOGLE_API_HOST,
    "upd.lapi.sh",
    "fenek.to",
    "mediafilez.forgecdn.net",
    "sessionserver.mojang.com",
    "textures.minecraft.net",
];

const CRASH_REPORT_HOSTS: &[&str] = &["crash.lapi.sh"];
/// The log link service, on a domain of its own.
pub const LOG_SHARE_HOST: &str = "crashlog.dev";
const LOG_SHARE_HOSTS: &[&str] = &[LOG_SHARE_HOST];
const MODS_CATALOG_HOSTS: &[&str] = &[crate::mods::FILES_HOST, crate::mods::CDN_HOST];
const FEED_HOSTS: &[&str] = &["feed.lapi.sh"];
const SERVER_ADS_HOSTS: &[&str] = &["servers.lapi.sh"];
const MONITOR_HOSTS: &[&str] = &["monitor.lapi.sh"];
const REVIEWS_HOSTS: &[&str] = &["reviews.lapi.sh"];
const STATS_HOSTS: &[&str] = &["stats.lapi.sh"];
const EARN_HOSTS: &[&str] = &["earn.lapi.sh"];
const SYNC_HOSTS: &[&str] = &["sync.lapi.sh"];
/// Microsoft Graph, where the launcher's OneDrive app folder is reached.
pub const ONEDRIVE_API_HOST: &str = "graph.microsoft.com";
/// Graph, and the host of upload sessions of personal accounts.
const ONEDRIVE_HOSTS: &[&str] = &[ONEDRIVE_API_HOST, "api.onedrive.com"];
/// Where OneDrive sends a file's bytes and takes them in upload sessions:
/// names under these, never these alone. The Graph token never goes there;
/// such URLs carry their own short-lived rights.
const ONEDRIVE_CONTENT_SUFFIXES: &[&str] = &[".1drv.com", ".microsoftpersonalcontent.com"];
/// Google's API host, which serves Drive's lists, uploads and downloads.
pub const GOOGLE_API_HOST: &str = "www.googleapis.com";
const GOOGLE_DRIVE_HOSTS: &[&str] = &[GOOGLE_API_HOST];
const SKINS_MOD_LIST_HOSTS: &[&str] = &["upd.lapi.sh"];
/// Players get the skins mod from our update server only, never from GitHub
///
const SKINS_MOD_HOSTS: &[&str] = &["upd.lapi.sh"];
const RTX_REMIX_HOSTS: &[&str] = &[
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    // NVIDIA's resource pack and world for 0.1.0, which only CurseForge has.
    "mediafilez.forgecdn.net",
];
const MOJANG_SKINS_HOSTS: &[&str] = &["sessionserver.mojang.com", "textures.minecraft.net"];
/// Players get these versions from our update server only.
const EXTRA_VERSIONS_HOSTS: &[&str] = &["upd.lapi.sh"];
const ROUTES_HOSTS: &[&str] = &["upd.lapi.sh"];
const PHONE_JAVA_HOSTS: &[&str] = &["upd.lapi.sh"];
const PHONE_MESA_HOSTS: &[&str] = &["upd.lapi.sh"];
/// The only path [`SourcePolicy::PhoneMesa`] reaches there.
pub const PHONE_MESA_PATH: &str = "/phone-mesa/";
const PHONE_NATIVES_HOSTS: &[&str] = &["upd.lapi.sh"];
/// The only path [`SourcePolicy::PhoneNatives`] reaches there.
pub const PHONE_NATIVES_PATH: &str = "/phone-natives/";
const LINUX_ARM_HOSTS: &[&str] = &["upd.lapi.sh"];
/// The only path [`SourcePolicy::LinuxArm`] reaches there.
pub const LINUX_ARM_PATH: &str = "/linux-arm/";
const FILMING_HOSTS: &[&str] = &["fenek.to"];
/// The only files [`SourcePolicy::Filming`] reaches there.
const FILMING_PATH: &str = "/assets/film-";
/// The only path [`SourcePolicy::PhoneJava`] reaches there.
pub const PHONE_JAVA_PATH: &str = "/phone-java/";
/// The only path [`SourcePolicy::ExtraVersions`] reaches there.
const EXTRA_VERSIONS_PATH: &str = "/versions/";

pub const MAX_REDIRECTS: usize = 5;

impl SourcePolicy {
    pub fn hosts(self) -> &'static [&'static str] {
        match self {
            Self::MojangMetadata => MOJANG_METADATA_HOSTS,
            Self::MojangArtifacts => MOJANG_ARTIFACT_HOSTS,
            Self::Adoptium => ADOPTIUM_HOSTS,
            Self::ModLoaders => MOD_LOADER_HOSTS,
            Self::CrashReports => CRASH_REPORT_HOSTS,
            Self::LogShare => LOG_SHARE_HOSTS,
            Self::ModsCatalog => MODS_CATALOG_HOSTS,
            Self::Feed => FEED_HOSTS,
            Self::ServerAds => SERVER_ADS_HOSTS,
            Self::Monitor => MONITOR_HOSTS,
            Self::Reviews => REVIEWS_HOSTS,
            Self::Stats => STATS_HOSTS,
            Self::Earn => EARN_HOSTS,
            Self::Sync => SYNC_HOSTS,
            Self::OneDrive => ONEDRIVE_HOSTS,
            Self::GoogleDrive => GOOGLE_DRIVE_HOSTS,
            Self::SkinsMod => SKINS_MOD_HOSTS,
            Self::SkinsModList => SKINS_MOD_LIST_HOSTS,
            Self::RtxRemix => RTX_REMIX_HOSTS,
            Self::MojangSkins => MOJANG_SKINS_HOSTS,
            Self::ExtraVersions => EXTRA_VERSIONS_HOSTS,
            Self::Routes => ROUTES_HOSTS,
            Self::PhoneJava => PHONE_JAVA_HOSTS,
            Self::PhoneMesa => PHONE_MESA_HOSTS,
            Self::PhoneNatives => PHONE_NATIVES_HOSTS,
            Self::LinuxArm => LINUX_ARM_HOSTS,
            Self::Filming => FILMING_HOSTS,
        }
    }

    /// The service of ours this source is, whose names on the edges of the
    /// list in use it also reaches.
    fn service(self) -> Option<crate::routes::Service> {
        use crate::routes::Service;
        match self {
            Self::CrashReports => Some(Service::Crash),
            Self::Feed => Some(Service::Feed),
            Self::ServerAds => Some(Service::Servers),
            Self::Monitor => Some(Service::Monitor),
            Self::Reviews => Some(Service::Reviews),
            Self::Stats => Some(Service::Stats),
            Self::Earn => Some(Service::Earn),
            Self::SkinsMod
            | Self::SkinsModList
            | Self::ExtraVersions
            | Self::Routes
            | Self::PhoneJava
            | Self::PhoneMesa
            | Self::PhoneNatives
            | Self::LinuxArm => Some(Service::Upd),
            _ => None,
        }
    }

    /// Whether the download mirror copies this source's files.
    pub fn mirrored(self) -> bool {
        !matches!(
            self,
            Self::CrashReports
                | Self::LogShare
                | Self::ModsCatalog
                | Self::Feed
                | Self::ServerAds
                | Self::Monitor
                | Self::Reviews
                | Self::Stats
                | Self::Earn
                | Self::Sync
                | Self::OneDrive
                | Self::GoogleDrive
                | Self::SkinsMod
                | Self::SkinsModList
                | Self::MojangSkins
                | Self::ExtraVersions
                | Self::Routes
                | Self::PhoneJava
                | Self::PhoneMesa
                | Self::PhoneNatives
                | Self::LinuxArm
                | Self::Filming
        )
    }

    /// The artifact source whose allowlist names this URL's host: Mojang's
    /// artifact hosts or a mod loader's. Loader profiles list both; OptiFine's
    /// builds come from the mods catalog, the jars of versions Mojang's list does
    /// not have from our update server.
    pub fn for_artifact(raw: &str) -> LauncherResult<(Self, Url)> {
        let url = Url::parse(raw).map_err(|_| untrusted_url())?;
        match [
            Self::MojangArtifacts,
            Self::ModLoaders,
            Self::ModsCatalog,
            Self::ExtraVersions,
            // Our natives for desktop Linux ARM, under their own path.
            Self::LinuxArm,
        ]
        .into_iter()
        .find(|policy| policy.allows(&url))
        {
            Some(policy) => Ok((policy, url)),
            None => {
                Err(untrusted_url().with_detail("host", url.host_str().unwrap_or("").to_owned()))
            }
        }
    }

    /// Exact-host check: HTTPS, default port, no credentials, host on the list
    /// or, for a service of ours, its name on an edge of the list in use
    /// for our versions, the routes list and its probe, their path
    /// there.
    pub fn allows(self, url: &Url) -> bool {
        url.scheme() == "https"
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && url.host_str().is_some_and(|host| {
                self.hosts().contains(&host)
                    || self
                        .service()
                        .is_some_and(|service| crate::routes::allows(service, host))
                    || (self == Self::OneDrive && is_onedrive_content_host(host))
            })
            && (self != Self::ExtraVersions || url.path().starts_with(EXTRA_VERSIONS_PATH))
            // On GitHub itself, NVIDIA's RTX Remix releases only.
            && (self != Self::RtxRemix
                || url.host_str() != Some("github.com")
                || url.path().starts_with(crate::rtx::RELEASES_PATH))
            // On CurseForge's file host, its files only.
            && (self != Self::RtxRemix
                || url.host_str() != Some("mediafilez.forgecdn.net")
                || url.path().starts_with(crate::rtx::CURSEFORGE_PATH))
            && (self != Self::PhoneJava || url.path().starts_with(PHONE_JAVA_PATH))
            && (self != Self::PhoneMesa || url.path().starts_with(PHONE_MESA_PATH))
            && (self != Self::PhoneNatives || url.path().starts_with(PHONE_NATIVES_PATH))
            && (self != Self::LinuxArm || url.path().starts_with(LINUX_ARM_PATH))
            && (self != Self::Filming
                || (url.path().starts_with(FILMING_PATH) && url.query().is_none()))
            // Our mirror as a loader source: ModLoader's copies only.
            && (self != Self::ModLoaders
                || url.host_str() != Some(crate::mirror::MIRROR_HOST)
                || (url.path().starts_with(crate::loader::modloader::MIRROR_COPIES)
                    && url.query().is_none()))
            && (self != Self::Routes
                || url.path() == crate::routes::PATH
                || url.path() == crate::rtx::list::PATH
                || url.path() == crate::switches::PATH
                || url.path() == crate::public_mirror::COUNTRY_PATH
                || url.path() == crate::signed_data::INDEX_PATH
                || crate::signed_data::is_path(url.path())
                || url.path() == crate::routes::probe::PROBE_PATH)
    }

    /// Parses and checks a URL that came from metadata.
    pub fn check(self, raw: &str) -> LauncherResult<Url> {
        let url = Url::parse(raw).map_err(|_| untrusted_url())?;
        if self.allows(&url) {
            Ok(url)
        } else {
            Err(untrusted_url().with_detail("host", url.host_str().unwrap_or("").to_owned()))
        }
    }
}

/// A name under one of OneDrive's content hosts, such as
/// `public.am.files.1drv.com`.
fn is_onedrive_content_host(host: &str) -> bool {
    ONEDRIVE_CONTENT_SUFFIXES.iter().any(|suffix| {
        host.len() > suffix.len()
            && host.ends_with(suffix)
            && host
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.')
            && !host.contains("..")
    })
}

pub(crate) fn untrusted_url() -> LauncherError {
    LauncherError::new(
        ErrorCode::UnsupportedVersionMetadata,
        "The version data points to a download address the launcher does not trust.",
    )
    .with_detail("metadata", "untrusted_host")
}

/// True for globally routable unicast addresses.
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public_v4(v4);
            }
            let s = v6.segments();
            // NAT64: how a network with IPv6 alone reaches an IPv4 host. The address is
            // as public as the IPv4 one it carries.
            if let [0x0064, 0xff9b, 0, 0, 0, 0, high, low] = s {
                return is_public_v4(Ipv4Addr::from((u32::from(high) << 16) | u32::from(low)));
            }
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00 // unique local fc00::/7
                || (s[0] & 0xffc0) == 0xfe80 // link-local fe80::/10
                || (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
                || (s[0] == 0x0064 && s[1] == 0xff9b) // NAT64 of a network's own (64:ff9b:1::/48)
                || v6 == Ipv6Addr::new(0, 0, 0, 0, 0, 0, 0, 1))
        }
    }
}

fn is_public_v4(v4: Ipv4Addr) -> bool {
    let [a, b, c, _] = v4.octets();
    !(v4.is_private()
        || v4.is_loopback()
        || v4.is_link_local()
        || v4.is_unspecified()
        || v4.is_broadcast()
        || v4.is_multicast()
        || v4.is_documentation()
        || a == 0
        || (a == 100 && (64..128).contains(&b)) // CGNAT 100.64/10
        || (a == 192 && b == 0 && c == 0) // IETF protocol assignments
        || (a == 198 && (b == 18 || b == 19)) // benchmarking
        || a >= 240) // reserved
}

/// True for an address in `198.18.0.0/15`, where a VPN in fake-IP mode (Clash,
/// sing-box, Xray, Surge) answers every name and then carries the connection to
/// the real host by its name. The range is for benchmarking and is never a home
/// or company network, so it reaches nothing but such a VPN.
fn is_fake_ip(ip: IpAddr) -> bool {
    let v4 = match ip {
        IpAddr::V4(v4) => v4,
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => v4,
            None => return false,
        },
    };
    let [a, b, _, _] = v4.octets();
    a == 198 && (b == 18 || b == 19)
}

/// An address a source host's name may lead to: a public one, or a fake-IP
/// VPN's. The client is HTTPS only and checks the host's certificate, so a
/// fake-IP answer still reaches only the named host.
fn source_host_address_allowed(ip: IpAddr) -> bool {
    is_public_ip(ip) || is_fake_ip(ip)
}

/// DNS resolver that refuses non-public answers for source hosts (a fake-IP
/// VPN's answers are taken: [`source_host_address_allowed`]).
#[derive(Debug, Default)]
struct PublicOnlyResolver;

impl Resolve for PublicOnlyResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let addrs: Vec<SocketAddr> =
                tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            let addrs: Vec<SocketAddr> = if ALL_SOURCE_HOSTS.contains(&host.as_str())
                || is_onedrive_content_host(&host)
                || crate::routes::is_edge_host(&host)
            {
                addrs
                    .into_iter()
                    .filter(|a| source_host_address_allowed(a.ip()))
                    .collect()
            } else {
                addrs
            };
            if addrs.is_empty() {
                return Err(Box::new(std::io::Error::new(
                    std::io::ErrorKind::AddrNotAvailable,
                    "no public address",
                ))
                    as Box<dyn std::error::Error + Send + Sync>);
            }
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

/// DNS resolver for the public mirror's redirects: any name, public
/// addresses only.
#[derive(Debug, Default)]
struct AnyPublicResolver;

impl Resolve for AnyPublicResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await?
                .filter(|a| is_public_ip(a.ip()))
                .collect();
            if addrs.is_empty() {
                return Err(Box::new(std::io::Error::new(
                    std::io::ErrorKind::AddrNotAvailable,
                    "no public address",
                ))
                    as Box<dyn std::error::Error + Send + Sync>);
            }
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

/// The client for the public mirror of game files
/// ([`crate::public_mirror`]): HTTPS, at most [`MAX_REDIRECTS`] hops, each to a
/// name [`crate::public_mirror::hop_allowed`] takes, public addresses only,
/// no cookies, no credentials. Never through a system proxy: there the proxy
/// would resolve the names, past the public-only check, so a redirect could
/// reach a name inside a company's network. Behind a proxy that is the only
/// way out, it fails and the file comes from the next source.
pub fn public_mirror_client(app_version: &str) -> LauncherResult<reqwest::Client> {
    reqwest::Client::builder()
        .no_gzip()
        .no_proxy()
        .https_only(true)
        .redirect(redirect_policy(crate::public_mirror::hop_allowed))
        .dns_resolver(Arc::new(AnyPublicResolver))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .user_agent(format!("Launcher/{app_version}"))
        .build()
        .map_err(|_| {
            LauncherError::internal(
                "Couldn’t create the HTTPS client. Check that your system’s CA certificates are installed.",
            )
        })
}

/// Follows at most [`MAX_REDIRECTS`] hops, each of which must pass `allows`.
pub fn redirect_policy(
    allows: impl Fn(&Url) -> bool + Send + Sync + 'static,
) -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(move |attempt| {
        // `previous` includes the original request, as in reqwest's own limit.
        if attempt.previous().len() > MAX_REDIRECTS {
            attempt.error("too many redirects")
        } else if allows(attempt.url()) {
            attempt.follow()
        } else {
            attempt.error("redirect to an untrusted host")
        }
    })
}

/// A public-source HTTPS client bound to one source policy, with the
/// download mirror as the fallback.
#[derive(Clone)]
pub struct PublicClient {
    client: reqwest::Client,
    /// As `client`, but taking gzip: only for the documents of
    /// [`Self::fetch_bounded`] from their origin (version lists, version and
    /// asset indexes, loaders' metadata, Java's list), which arrive several
    /// times smaller packed (Mojang's asset index 465 KB, 143 KB packed).
    /// What it unpacks is bounded by `read_bounded`, which counts the unpacked
    /// bytes. Files never come through it: their sizes, ranges and hashes are
    /// of the bytes as stored, and jars and archives are packed already.
    ///
    /// Wrapped in an `RwLock` so a wedged HTTP/2 connection pool on mobile can
    /// be replaced cleanly on transport failure without restarting the app.
    documents: Arc<std::sync::RwLock<reqwest::Client>>,
    app_version: String,
    policy: SourcePolicy,
    /// HTTPS to mirror.lapi.sh only, no redirects.
    mirror: reqwest::Client,
    routing: Arc<crate::mirror::Routing>,
}

/// Logs a safe, URL-free transport failure summary and notifies the route probe.
pub fn log_transport_failure(service: &str, error: &reqwest::Error) {
    crate::console::global_warn(format!(
        "net [{service}] failed on route={} cause={} chain={}",
        crate::routes::active_way(),
        transport_cause(error),
        transport_chain(error),
    ));
    if error.is_timeout() {
        crate::routes::probe::timed_out();
    } else {
        crate::routes::probe::failed();
    }
}

/// Logs a safe, URL-free transport failure already mapped into a [`LauncherError`]
/// and notifies the route probe.
pub fn log_mapped_transport_failure(service: &str, error: &LauncherError) {
    let detail = |key: &str| {
        error
            .safe_details
            .as_ref()
            .and_then(|d| d.get(key))
            .and_then(|v| match v {
                SafeValue::Text(t) => Some(t.as_str()),
                _ => None,
            })
            .unwrap_or("unknown")
    };
    crate::console::global_warn(format!(
        "net [{service}] failed on route={} transport={} cause={} chain={}",
        crate::routes::active_way(),
        detail("transport"),
        detail("cause"),
        detail("chain"),
    ));
    if detail("transport") == "timeout" || detail("cause") == "timed_out" {
        crate::routes::probe::timed_out();
    } else {
        crate::routes::probe::failed();
    }
}

/// Worth asking again or asking the mirror: the request did not get an answer
/// that means anything about the document.
fn unanswered(
    result: &LauncherResult<(reqwest::StatusCode, reqwest::header::HeaderMap, Vec<u8>)>,
) -> bool {
    match result {
        Ok((status, ..)) => matches!(status.as_u16(), 408 | 429 | 500..=599),
        Err(error) => error.code == ErrorCode::NetworkError,
    }
}

fn missing(
    result: &LauncherResult<(reqwest::StatusCode, reqwest::header::HeaderMap, Vec<u8>)>,
) -> bool {
    matches!(result, Ok((status, ..)) if matches!(status.as_u16(), 404 | 410))
}

/// The origin sent the body very slowly: asking it again would not help.
fn very_slow(
    result: &LauncherResult<(reqwest::StatusCode, reqwest::header::HeaderMap, Vec<u8>)>,
) -> bool {
    matches!(result, Err(error) if error
        .safe_details
        .as_ref()
        .and_then(|d| d.get("transport"))
        .is_some_and(|v| matches!(v, SafeValue::Text(t) if t == "slow")))
}

/// Network errors with a stable classification and no URLs in the message.
pub fn map_transport_error(error: &reqwest::Error) -> LauncherError {
    let kind = if error.is_timeout() {
        "timeout"
    } else if error.is_connect() {
        "connect"
    } else if error.is_redirect() {
        "redirect"
    } else if error.is_body() || error.is_decode() {
        "body"
    } else {
        "request"
    };
    if error.is_redirect() {
        return LauncherError::new(
            ErrorCode::NetworkError,
            "A download was redirected to an address the launcher doesn’t trust.",
        )
        .with_detail("transport", kind);
    }
    LauncherError::new(
        ErrorCode::NetworkError,
        "Couldn’t reach a download source. Check your internet connection and try again.",
    )
    .with_detail("transport", kind)
    .with_detail("cause", transport_cause(error))
    .with_detail("chain", transport_chain(error))
}

/// Why a request did not reach its source, in fixed words from the error's chain:
/// what a report or the phone lab needs to tell a certificate the phone does not trust
/// from a connection that was cut. Never the error's text, which may hold a URL.
pub fn transport_cause(error: &(dyn std::error::Error + 'static)) -> &'static str {
    // The connector's step that failed, from its own fixed messages (hyper-util's
    // `ConnectError`); compared, never printed.
    let mut step = None;
    let mut next: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(current) = next {
        if let Some(tls) = current.downcast_ref::<rustls::Error>() {
            return tls_cause(tls);
        }
        if let Some(io) = current.downcast_ref::<std::io::Error>() {
            if let Some(tls) = io.get_ref().and_then(|e| e.downcast_ref::<rustls::Error>()) {
                return tls_cause(tls);
            }
            match io.kind() {
                std::io::ErrorKind::ConnectionRefused => return "refused",
                std::io::ErrorKind::ConnectionReset
                | std::io::ErrorKind::ConnectionAborted
                | std::io::ErrorKind::BrokenPipe => return "reset",
                std::io::ErrorKind::TimedOut => return "timed_out",
                // PublicOnlyResolver: the name led only to addresses that are not public.
                std::io::ErrorKind::AddrNotAvailable => return "no_public_address",
                std::io::ErrorKind::UnexpectedEof => return "closed",
                std::io::ErrorKind::NetworkUnreachable | std::io::ErrorKind::NotConnected => {
                    return "network_unreachable";
                }
                std::io::ErrorKind::HostUnreachable => return "host_unreachable",
                std::io::ErrorKind::PermissionDenied => return "not_permitted",
                _ => {}
            }
        }
        if step.is_none() {
            step = match current.to_string().as_str() {
                "dns error" => Some("dns"),
                "tcp connect error" => Some("tcp"),
                text if text.starts_with("tcp ") && text.ends_with(" error") => Some("tcp_setup"),
                _ => None,
            };
        }
        next = deeper(current);
    }
    step.unwrap_or("other")
}

/// The error's chain as words, outermost first, for a cause [`transport_cause`] does not
/// name: each level's text cut at its first `: ` and kept only when it is a few plain
/// lowercase words (no digits, dots or slashes, so never a host, an address or a URL),
/// an I/O error as its kind's name.
pub fn transport_chain(error: &(dyn std::error::Error + 'static)) -> String {
    let mut words = Vec::new();
    let mut next: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(current) = next {
        if words.len() >= 8 {
            break;
        }
        if let Some(io) = current.downcast_ref::<std::io::Error>() {
            words.push(format!("io {:?}", io.kind()).to_lowercase());
        } else if let Some(tls) = current.downcast_ref::<rustls::Error>() {
            words.push(tls_cause(tls).to_owned());
        } else {
            let text = current.to_string();
            let head = text.split(": ").next().unwrap_or("").trim();
            let plain = (3..=60).contains(&head.len())
                && head.bytes().all(|b| {
                    b.is_ascii_alphabetic() || matches!(b, b' ' | b'(' | b')' | b'_' | b'-')
                });
            words.push(if plain {
                head.to_lowercase()
            } else {
                "?".to_owned()
            });
        }
        next = deeper(current);
    }
    words.join(" > ")
}

/// The next error down the chain. An I/O error that wraps another hands over the wrapped
/// one itself: its own `source` skips it (hyper-rustls wraps the TLS stream's I/O error,
/// which holds the rustls error, in a second one).
fn deeper<'a>(
    current: &'a (dyn std::error::Error + 'static),
) -> Option<&'a (dyn std::error::Error + 'static)> {
    match current
        .downcast_ref::<std::io::Error>()
        .and_then(|io| io.get_ref())
    {
        Some(inner) => Some(inner as &(dyn std::error::Error + 'static)),
        None => current.source(),
    }
}

fn tls_cause(error: &rustls::Error) -> &'static str {
    use rustls::CertificateError as C;
    match error {
        rustls::Error::InvalidCertificate(c) => match c {
            C::UnknownIssuer => "tls_unknown_issuer",
            C::Revoked => "tls_revoked",
            C::UnknownRevocationStatus => "tls_revocation_unknown",
            C::Expired | C::ExpiredContext { .. } => "tls_expired",
            C::NotValidYet | C::NotValidYetContext { .. } => "tls_not_yet_valid",
            C::NotValidForName | C::NotValidForNameContext { .. } => "tls_wrong_name",
            C::BadSignature => "tls_bad_signature",
            _ => "tls_certificate",
        },
        rustls::Error::AlertReceived(_) => "tls_alert",
        rustls::Error::NoCertificatesPresented => "tls_no_certificate",
        _ => "tls",
    }
}

impl PublicClient {
    pub fn new(policy: SourcePolicy, app_version: &str) -> LauncherResult<Self> {
        Self::with_routing(policy, app_version, crate::mirror::shared())
    }

    pub fn with_routing(
        policy: SourcePolicy,
        app_version: &str,
        routing: Arc<crate::mirror::Routing>,
    ) -> LauncherResult<Self> {
        let failed = |_| {
            LauncherError::internal(
                "Couldn’t create the HTTPS client. Check that your system’s CA certificates are installed.",
            )
        };
        let mirror = reqwest::Client::builder()
            .no_gzip()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .dns_resolver(Arc::new(PublicOnlyResolver))
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .tcp_keepalive(Duration::from_secs(30))
            .http2_keep_alive_interval(Duration::from_secs(30))
            .http2_keep_alive_timeout(Duration::from_secs(15))
            .pool_idle_timeout(Duration::from_secs(45))
            .user_agent(format!("Launcher/{app_version}"))
            .build()
            .map_err(failed)?;
        let client = reqwest::Client::builder()
            .no_gzip()
            .https_only(true)
            .redirect(redirect_policy(move |url| policy.allows(url)))
            .dns_resolver(Arc::new(PublicOnlyResolver))
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .tcp_keepalive(Duration::from_secs(30))
            .http2_keep_alive_interval(Duration::from_secs(30))
            .http2_keep_alive_timeout(Duration::from_secs(15))
            .pool_idle_timeout(Duration::from_secs(45))
            .user_agent(format!("Launcher/{app_version}"))
            .build()
            .map_err(failed)?;
        let documents = documents_builder(policy, app_version)
            .https_only(true)
            .build()
            .map_err(failed)?;
        Ok(Self {
            client,
            documents: Arc::new(std::sync::RwLock::new(documents)),
            app_version: app_version.to_owned(),
            policy,
            mirror,
            routing,
        })
    }

    /// Replaces the document HTTP client so any stale or wedged HTTP/2 pool
    /// (for example after an Android radio/network hiccup) is dropped.
    pub fn reset_documents(&self) {
        if let Ok(fresh) = documents_builder(self.policy, &self.app_version)
            .https_only(true)
            .build()
            && let Ok(mut guard) = self.documents.write()
        {
            *guard = fresh;
        }
    }

    pub fn routing(&self) -> &Arc<crate::mirror::Routing> {
        &self.routing
    }

    /// Starts a GET of `url`'s copy on the mirror, on the way in use.
    /// With `cache`, for a file whose hash the caller checks, from the cache
    /// of the edge in use when there is one.
    pub fn mirror_get(&self, url: &Url, cache: bool) -> LauncherResult<reqwest::RequestBuilder> {
        if !self.policy.allows(url) {
            return Err(untrusted_url());
        }
        let copy = self.routing.mirror_url(url).ok_or_else(untrusted_url)?;
        let target = cache
            .then(|| crate::routes::cache_url(&copy))
            .flatten()
            .unwrap_or_else(|| crate::routes::on_way(crate::routes::Service::Mirror, &copy));
        Ok(self.mirror.get(target))
    }

    /// Starts a GET of `url`, a file whose hash the caller checks: with
    /// `cache`, from the cache of the edge in use when it keeps `url`'s host
    /// ([`crate::routes::cache_url`]), otherwise from `url` itself.
    pub fn cached_get(&self, url: &Url, cache: bool) -> LauncherResult<reqwest::RequestBuilder> {
        if !self.policy.allows(url) {
            return Err(untrusted_url());
        }
        match cache.then(|| crate::routes::cache_url(url)).flatten() {
            Some(target) => Ok(self.mirror.get(target)),
            None => Ok(self.client.get(url.clone())),
        }
    }

    /// A document or file with the mirror as the fallback: the origin
    /// (twice when unanswered), then the mirror when the origin did not
    /// answer, does not have it or sends it very slowly; in "mirror first" the
    /// other way round. `prepare` adds headers to each request.
    pub async fn fetch_bounded(
        &self,
        url: &Url,
        prepare: impl Fn(reqwest::RequestBuilder) -> reqwest::RequestBuilder,
        max_bytes: usize,
    ) -> LauncherResult<(reqwest::StatusCode, reqwest::header::HeaderMap, Vec<u8>)> {
        use crate::mirror::{ORIGIN_ATTEMPTS, Route};
        let host = url.host_str().unwrap_or_default().to_owned();
        let prepare = &prepare;
        // A very slow origin goes to the mirror at once, as files do in the
        // executor, unless the mirror was already asked.
        let from_origin = |watch_slow: bool| async move {
            let mut result = self
                .read_bounded(prepare(self.document_get(url)?), max_bytes, watch_slow)
                .await;
            for _ in 1..ORIGIN_ATTEMPTS {
                if !unanswered(&result) || very_slow(&result) || crate::connectivity::offline() {
                    break;
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
                result = self
                    .read_bounded(prepare(self.document_get(url)?), max_bytes, watch_slow)
                    .await;
            }
            result
        };
        let from_mirror = || async {
            self.get_bounded(prepare(self.mirror_get(url, false)?), max_bytes)
                .await
        };
        // A source the mirror does not keep (our versions list) asks its own server
        // alone, and its silence never marks the host as gone to the mirror.
        if !self.policy.mirrored() {
            return from_origin(false).await;
        }
        match self.routing.first(&host) {
            Route::Origin => {
                let result =
                    from_origin(self.policy.mirrored() && self.routing.mirror_allowed()).await;
                if !(unanswered(&result) || missing(&result)) {
                    self.routing.origin_worked(&host);
                    return result;
                }
                if !self.routing.mirror_allowed() {
                    return result;
                }
                self.routing.origin_failed(&host);
                let copy = from_mirror().await;
                if !(unanswered(&copy) || missing(&copy)) {
                    copy
                } else if very_slow(&result) {
                    // A very slow origin still brings it when the mirror cannot.
                    from_origin(false).await
                } else {
                    result
                }
            }
            // Documents never come from a public mirror.
            Route::Mirror | Route::Public => {
                let copy = from_mirror().await;
                if !(unanswered(&copy) || missing(&copy)) {
                    return copy;
                }
                let result = from_origin(false).await;
                if !(unanswered(&result) || missing(&result)) {
                    self.routing.origin_worked(&host);
                }
                result
            }
        }
    }

    pub fn policy(&self) -> SourcePolicy {
        self.policy
    }

    pub fn inner(&self) -> &reqwest::Client {
        &self.client
    }

    /// A document's GET from its origin, taking gzip (see `documents`).
    fn document_get(&self, url: &Url) -> LauncherResult<reqwest::RequestBuilder> {
        if !self.policy.allows(url) {
            return Err(untrusted_url());
        }
        let client = self
            .documents
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        Ok(client.get(url.clone()))
    }

    /// Starts a GET after checking the URL against the policy.
    pub fn get(&self, url: &Url) -> LauncherResult<reqwest::RequestBuilder> {
        if !self.policy.allows(url) {
            return Err(untrusted_url());
        }
        Ok(self.client.get(url.clone()))
    }

    /// Starts a POST after checking the URL against the policy.
    pub fn post(&self, url: &Url) -> LauncherResult<reqwest::RequestBuilder> {
        if !self.policy.allows(url) {
            return Err(untrusted_url());
        }
        Ok(self.client.post(url.clone()))
    }

    /// Starts a request of any method after checking the URL against the policy.
    pub fn request(
        &self,
        method: reqwest::Method,
        url: &Url,
    ) -> LauncherResult<reqwest::RequestBuilder> {
        if !self.policy.allows(url) {
            return Err(untrusted_url());
        }
        Ok(self.client.request(method, url.clone()))
    }

    /// Starts a DELETE after checking the URL against the policy.
    pub fn delete(&self, url: &Url) -> LauncherResult<reqwest::RequestBuilder> {
        if !self.policy.allows(url) {
            return Err(untrusted_url());
        }
        Ok(self.client.delete(url.clone()))
    }

    /// Starts a HEAD request (headers only) after checking the URL against the policy.
    pub fn head(&self, url: &Url) -> LauncherResult<reqwest::RequestBuilder> {
        if !self.policy.allows(url) {
            return Err(untrusted_url());
        }
        Ok(self.client.head(url.clone()))
    }

    /// Fetches a small document fully into memory with a hard size limit.
    pub async fn get_bounded(
        &self,
        request: reqwest::RequestBuilder,
        max_bytes: usize,
    ) -> LauncherResult<(reqwest::StatusCode, reqwest::header::HeaderMap, Vec<u8>)> {
        self.read_bounded(request, max_bytes, false).await
    }

    /// Fetches a small document from its origin with gzip enabled and a hard
    /// decompressed size limit (`documents` client + [`Self::read_bounded`]).
    /// Retries once with a freshly rebuilt client pool on a transport error so
    /// a wedged HTTP/2 connection cannot keep requests failing until restart.
    pub async fn fetch_document(
        &self,
        url: &Url,
        prepare: impl Fn(reqwest::RequestBuilder) -> reqwest::RequestBuilder,
        max_bytes: usize,
    ) -> LauncherResult<(reqwest::StatusCode, reqwest::header::HeaderMap, Vec<u8>)> {
        let request = prepare(self.document_get(url)?);
        let first = self.read_bounded(request, max_bytes, false).await;
        if let Err(ref error) = first
            && error.code == ErrorCode::NetworkError
            && !crate::connectivity::offline()
        {
            self.reset_documents();
            // One of our services that timed out: the way may be down or throttled, so
            // the ways are measured first and the retry takes the one chosen.
            // The same two signs as the measuring of ways reads: our transport's own
            // timeout, or the system's (`cause` timed_out).
            let detail_is = |key: &str, word: &str| {
                error
                    .safe_details
                    .as_ref()
                    .and_then(|d| d.get(key))
                    .is_some_and(|v| matches!(v, SafeValue::Text(t) if t == word))
            };
            let timed_out = detail_is("transport", "timeout") || detail_is("cause", "timed_out");
            let retry_url = match crate::routes::rerouted(url) {
                Some(_) if timed_out => {
                    crate::routes::probe::measure_now(crate::routes::probe::MEASURE_WAIT).await;
                    crate::routes::rerouted(url).unwrap_or_else(|| url.clone())
                }
                _ => {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    url.clone()
                }
            };
            let retry = prepare(self.document_get(&retry_url)?);
            return self.read_bounded(retry, max_bytes, false).await;
        }
        first
    }

    /// Reads an `ETag` header when it is short plain visible ASCII (`1..=128` bytes).
    pub fn etag_header(headers: &reqwest::header::HeaderMap) -> Option<String> {
        headers
            .get(reqwest::header::ETAG)
            .and_then(|v| v.to_str().ok())
            .filter(|s| {
                !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| (0x21..=0x7e).contains(&b))
            })
            .map(str::to_owned)
    }

    /// As [`Self::get_bounded`]; with `watch_slow`, a body that stops for
    /// [`crate::mirror::SLOW_AFTER`] or crawls is given up as very slow.
    async fn read_bounded(
        &self,
        request: reqwest::RequestBuilder,
        max_bytes: usize,
        watch_slow: bool,
    ) -> LauncherResult<(reqwest::StatusCode, reqwest::header::HeaderMap, Vec<u8>)> {
        let mut response = if self.policy == SourcePolicy::Routes {
            // The signed list of the ways finds the connection: asked offline too.
            request.send().await.map_err(|e| map_transport_error(&e))?
        } else {
            crate::connectivity::send(request)
                .await
                .map_err(|e| e.launcher_error())?
        };
        let status = response.status();
        let headers = response.headers().clone();
        let length = response.content_length();
        // A refusal's page is only as good as its status: a long "Not found" page is still
        // a 404, not a document over the bound.
        let refused = !status.is_success();
        if length.is_some_and(|l| l > max_bytes as u64) {
            return if refused {
                Ok((status, headers, Vec::new()))
            } else {
                Err(too_large())
            };
        }
        let started = std::time::Instant::now();
        let mut body = Vec::new();
        loop {
            let chunk = if watch_slow {
                tokio::time::timeout(crate::mirror::SLOW_AFTER, response.chunk())
                    .await
                    .map_err(|_| crate::download::slow())?
            } else {
                response.chunk().await
            };
            let Some(chunk) = chunk.map_err(|e| map_transport_error(&e))? else {
                break;
            };
            crate::traffic::record(self.policy, chunk.len() as u64);
            if body.len() + chunk.len() > max_bytes {
                return if refused {
                    Ok((status, headers, Vec::new()))
                } else {
                    Err(too_large())
                };
            }
            body.extend_from_slice(&chunk);
            let received = body.len() as u64;
            if watch_slow
                && let Some(length) = length
                && crate::mirror::very_slow(
                    started.elapsed(),
                    received,
                    length.saturating_sub(received),
                )
            {
                return Err(crate::download::slow());
            }
        }
        Ok((status, headers, body))
    }
}

/// The documents' client (see `PublicClient::documents`): the public client's
/// rules, and gzip.
fn documents_builder(policy: SourcePolicy, app_version: &str) -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .gzip(true)
        .redirect(redirect_policy(move |url| policy.allows(url)))
        .dns_resolver(Arc::new(PublicOnlyResolver))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .tcp_keepalive(Duration::from_secs(30))
        .http2_keep_alive_interval(Duration::from_secs(30))
        .http2_keep_alive_timeout(Duration::from_secs(15))
        .pool_idle_timeout(Duration::from_secs(45))
        .user_agent(format!("Launcher/{app_version}"))
}

fn too_large() -> LauncherError {
    LauncherError::new(
        ErrorCode::UnsupportedVersionMetadata,
        "A metadata file is larger than the launcher allows.",
    )
    .with_detail("metadata", "too_large")
}

/// Maps an HTTP error status from a public source.
pub fn status_error(status: reqwest::StatusCode, what: &str) -> LauncherError {
    let code = match status.as_u16() {
        429 => ErrorCode::RateLimited,
        500..=599 => ErrorCode::ServiceUnavailable,
        _ => ErrorCode::NetworkError,
    };
    LauncherError::templated(
        code,
        "Couldn’t download {what} (HTTP {status}).",
        crate::error::params([("what", what.into()), ("status", status.as_u16().into())]),
    )
    .with_detail("httpStatus", i64::from(status.as_u16()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A refusal with a long page (a Maven's "Not found") keeps its status, whether the
    /// answer names its length or not; its page is left out.
    #[tokio::test]
    async fn a_long_error_page_is_still_its_status() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let client = PublicClient::new(SourcePolicy::MojangMetadata, "test").unwrap();
        *client.documents.write().unwrap() =
            documents_builder(SourcePolicy::MojangMetadata, "test")
                .build()
                .unwrap();
        for length in ["content-length: 4096\r\n", ""] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/x.sha1", listener.local_addr().unwrap());
            tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buffer = [0u8; 4096];
                let _ = socket.read(&mut buffer).await;
                let head = format!("HTTP/1.1 404 Not Found\r\n{length}connection: close\r\n\r\n");
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(&[b' '; 4096]).await;
            });
            let req = client
                .documents
                .read()
                .unwrap()
                .get(Url::parse(&url).unwrap());
            let (status, _, body) = client.get_bounded(req, 1024).await.unwrap();
            assert_eq!(status, reqwest::StatusCode::NOT_FOUND);
            assert!(body.is_empty());
        }
    }

    /// One answer, packed: `body` gzipped, saying so. Records whether each
    /// request asked for gzip.
    async fn packing_server(body: Vec<u8>) -> (String, Arc<std::sync::Mutex<Vec<bool>>>) {
        use std::io::Write;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut packer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        packer.write_all(&body).unwrap();
        let packed = packer.finish().unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let kept = Arc::clone(&asked);
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut request = Vec::new();
                let mut buffer = [0u8; 4096];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = socket.read(&mut buffer).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    request.extend_from_slice(&buffer[..n]);
                }
                let head = String::from_utf8_lossy(&request).to_ascii_lowercase();
                kept.lock()
                    .unwrap()
                    .push(head.contains("accept-encoding: gzip"));
                let answer = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-encoding: gzip\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    packed.len()
                );
                let _ = socket.write_all(answer.as_bytes()).await;
                let _ = socket.write_all(&packed).await;
            }
        });
        (address, asked)
    }

    /// Documents arrive packed and unpacked, within the bound of the unpacked
    /// bytes: a few KB that unpack to 16 MiB are given up at the bound.
    #[tokio::test]
    async fn documents_take_gzip_within_their_bound() {
        let client = PublicClient::new(SourcePolicy::MojangMetadata, "test").unwrap();
        // The fixture is plain HTTP on 127.0.0.1: the same client otherwise.
        *client.documents.write().unwrap() =
            documents_builder(SourcePolicy::MojangMetadata, "test")
                .build()
                .unwrap();
        let json = format!("{{\"objects\":[{}]}}", vec!["{\"n\":1}"; 4000].join(","));
        let (address, asked) = packing_server(json.clone().into_bytes()).await;
        let url = Url::parse(&format!("{address}/v1/x")).unwrap();
        let req = client.documents.read().unwrap().get(url);
        let (status, _, body) = client.get_bounded(req, 1 << 20).await.unwrap();
        assert_eq!(status, reqwest::StatusCode::OK);
        assert_eq!(body, json.as_bytes());
        assert_eq!(*asked.lock().unwrap(), [true]);

        let (address, _) = packing_server(vec![b' '; 16 << 20]).await;
        let url = Url::parse(&format!("{address}/v1/x")).unwrap();
        let req = client.documents.read().unwrap().get(url);
        assert!(client.get_bounded(req, 1 << 20).await.is_err());
    }

    #[tokio::test]
    async fn the_public_mirror_s_redirects_reach_public_addresses_only() {
        use std::str::FromStr;
        for name in ["localhost", "127.0.0.1", "10.0.0.1", "192.168.0.1", "[::1]"] {
            let Ok(name) = Name::from_str(name) else {
                continue;
            };
            assert!(AnyPublicResolver.resolve(name).await.is_err());
        }
    }

    #[test]
    fn a_transport_cause_is_read_from_the_chain_in_fixed_words() {
        #[derive(Debug)]
        struct Outer(std::io::Error);
        impl std::fmt::Display for Outer {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("https://secret.example/a failed")
            }
        }
        impl std::error::Error for Outer {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                Some(&self.0)
            }
        }
        let tls = |e: rustls::Error| Outer(std::io::Error::new(std::io::ErrorKind::InvalidData, e));
        let unknown = tls(rustls::Error::InvalidCertificate(
            rustls::CertificateError::UnknownIssuer,
        ));
        assert_eq!(transport_cause(&unknown), "tls_unknown_issuer");
        let revoked = tls(rustls::Error::InvalidCertificate(
            rustls::CertificateError::Revoked,
        ));
        assert_eq!(transport_cause(&revoked), "tls_revoked");
        assert_eq!(transport_cause(&tls(rustls::Error::DecryptError)), "tls");
        let io = |kind| Outer(std::io::Error::from(kind));
        assert_eq!(
            transport_cause(&io(std::io::ErrorKind::ConnectionReset)),
            "reset"
        );
        assert_eq!(
            transport_cause(&io(std::io::ErrorKind::ConnectionRefused)),
            "refused"
        );
        assert_eq!(
            transport_cause(&io(std::io::ErrorKind::AddrNotAvailable)),
            "no_public_address"
        );
        assert_eq!(transport_cause(&io(std::io::ErrorKind::Other)), "other");
        assert_eq!(
            transport_cause(&io(std::io::ErrorKind::NetworkUnreachable)),
            "network_unreachable"
        );
        #[derive(Debug)]
        struct Step(&'static str, std::io::Error);
        impl std::fmt::Display for Step {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.0)
            }
        }
        impl std::error::Error for Step {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                Some(&self.1)
            }
        }
        let other = || std::io::Error::other("failed to lookup address information");
        assert_eq!(transport_cause(&Step("dns error", other())), "dns");
        assert_eq!(transport_cause(&Step("tcp connect error", other())), "tcp");
        assert_eq!(
            transport_cause(&Step("tcp open error", other())),
            "tcp_setup"
        );
        assert_eq!(
            transport_cause(&Step("https://a.example/ error", other())),
            "other"
        );
        assert_eq!(
            transport_chain(&Step("tcp connect error", other())),
            "tcp connect error > io other > failed to lookup address information"
        );
        assert_eq!(
            transport_chain(&Step("https://a.example/ error", other())),
            "? > io other > failed to lookup address information"
        );
        assert_eq!(
            transport_chain(&Step("client error (Connect)", other())),
            "client error (connect) > io other > failed to lookup address information"
        );
        assert_eq!(
            transport_chain(&Step("connect to 10.0.0.1 failed", other())),
            "? > io other > failed to lookup address information"
        );
        assert_eq!(
            transport_chain(&unknown),
            "? > io invaliddata > tls_unknown_issuer"
        );
        // hyper-rustls: `io::Error::other` around the TLS stream's own I/O error.
        let wrapped = Outer(std::io::Error::other(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            rustls::Error::InvalidCertificate(rustls::CertificateError::Revoked),
        )));
        assert_eq!(transport_cause(&wrapped), "tls_revoked");
        assert_eq!(
            transport_chain(&wrapped),
            "? > io other > io invaliddata > tls_revoked"
        );
    }

    #[test]
    fn exact_hosts_per_policy() {
        let ok = |p: SourcePolicy, u: &str| p.allows(&Url::parse(u).unwrap());
        assert!(ok(
            SourcePolicy::MojangMetadata,
            "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"
        ));
        assert!(!ok(
            SourcePolicy::MojangMetadata,
            "https://piston-data.mojang.com/x"
        ));
        assert!(ok(
            SourcePolicy::MojangArtifacts,
            "https://libraries.minecraft.net/a/b.jar"
        ));
        assert!(ok(
            SourcePolicy::MojangArtifacts,
            "https://resources.download.minecraft.net/ab/abcd"
        ));
        assert!(ok(
            SourcePolicy::Adoptium,
            "https://github.com/adoptium/temurin21-binaries/releases/download/x/y.zip"
        ));
        for bad in [
            "http://piston-data.mojang.com/x",
            "https://piston-data.mojang.com:8443/x",
            "https://user@piston-data.mojang.com/x",
            "https://piston-data.mojang.com.evil.example/x",
            "https://evil.example/piston-data.mojang.com",
            "https://mojang.com/x",
            "https://127.0.0.1/x",
            "file:///etc/passwd",
        ] {
            assert!(!ok(SourcePolicy::MojangArtifacts, bad), "{bad}");
        }
        assert!(!ok(
            SourcePolicy::Adoptium,
            "https://libraries.minecraft.net/x"
        ));
        assert!(ok(
            SourcePolicy::ModLoaders,
            "https://maven.neoforged.net/releases/net/neoforged/neoforge/21.1.262/x.jar"
        ));
        assert!(!ok(
            SourcePolicy::ModLoaders,
            "https://maven.fabricmc.net.evil.example/x"
        ));
        // ModLoader: the archive's originals, and our mirror's copies only
        // under their one path.
        assert!(ok(
            SourcePolicy::ModLoaders,
            "https://b2.mcarchive.net/file/mcarchive/0b14/ModLoader%201.6.2.zip"
        ));
        let copy = "https://mirror.lapi.sh/archive.org/download/risugamis-mod-loader-all-versions/ModLoader-a1.2.6.00%2Bbuild.2.jar";
        assert!(ok(SourcePolicy::ModLoaders, copy));
        assert_eq!(
            SourcePolicy::for_artifact(copy).unwrap().0,
            SourcePolicy::ModLoaders
        );
        for other in [
            "https://mirror.lapi.sh/piston-data.mojang.com/v1/objects/ab/client.jar",
            "https://mirror.lapi.sh/archive.org/download/other-item/x.jar",
            "https://mirror.lapi.sh/archive.org/download/risugamis-mod-loader-all-versions/../../x.jar",
            "https://mirror.lapi.sh/archive.org/download/risugamis-mod-loader-all-versions/%2e%2e/x.jar",
            "https://mirror.lapi.sh/archive.org/download/risugamis-mod-loader-all-versions/x.jar?y=1",
            "https://archive.org/download/risugamis-mod-loader-all-versions/x.jar",
        ] {
            assert!(!ok(SourcePolicy::ModLoaders, other), "{other}");
        }
        assert!(!ok(SourcePolicy::MojangArtifacts, copy));
        let (policy, _) =
            SourcePolicy::for_artifact("https://libraries.minecraft.net/a/b.jar").unwrap();
        assert_eq!(policy, SourcePolicy::MojangArtifacts);
        let (policy, _) = SourcePolicy::for_artifact("https://maven.fabricmc.net/a/b.jar").unwrap();
        assert_eq!(policy, SourcePolicy::ModLoaders);
        let (policy, _) = SourcePolicy::for_artifact("https://cdn-mods.lapi.sh/f/0123").unwrap();
        assert_eq!(policy, SourcePolicy::ModsCatalog);
        assert!(SourcePolicy::for_artifact("https://mods.lapi.sh/v1/x").is_err());
        assert!(SourcePolicy::for_artifact("https://api.adoptium.net/x").is_err());
        assert!(ok(
            SourcePolicy::SkinsMod,
            "https://upd.lapi.sh/skins-mod/0.1.0/a.jar"
        ));
        assert!(!ok(
            SourcePolicy::SkinsMod,
            "https://mirror.lapi.sh/github.com/fenekdeploy/launcher/releases/download/skins-mod-v0.1.0/a.jar"
        ));
        assert!(!ok(
            SourcePolicy::SkinsMod,
            "https://github.com/fenekdeploy/launcher/releases/download/skins-mod-v0.1.0/a.jar"
        ));
        assert!(!ok(
            SourcePolicy::SkinsMod,
            "https://release-assets.githubusercontent.com/x.jar"
        ));
        assert!(!ok(SourcePolicy::SkinsMod, "https://skins.lapi.sh/x.jar"));
        assert!(!SourcePolicy::SkinsMod.mirrored());
        let ours = format!("https://upd.lapi.sh/versions/files/{}.jar", "a".repeat(40));
        assert!(ok(SourcePolicy::ExtraVersions, &ours));
        assert_eq!(
            SourcePolicy::for_artifact(&ours).unwrap().0,
            SourcePolicy::ExtraVersions
        );
        assert!(ok(
            SourcePolicy::ExtraVersions,
            "https://upd.lapi.sh/versions/manifest.json"
        ));
        assert!(!ok(
            SourcePolicy::ExtraVersions,
            "https://upd.lapi.sh/skins-mod/0.1.0/a.jar"
        ));
        assert!(!ok(
            SourcePolicy::ExtraVersions,
            "https://upd.lapi.sh/v1/stable/x.json"
        ));
        assert!(!ok(
            SourcePolicy::ExtraVersions,
            "https://mirror.lapi.sh/versions/files/a.jar"
        ));
        assert!(!ok(
            SourcePolicy::ExtraVersions,
            "https://files.betacraft.uk/launcher/assets/a.jar"
        ));
        assert!(!ok(
            SourcePolicy::ExtraVersions,
            "https://upd.lapi.sh/versions/../skins-mod/0.1.0/a.jar"
        ));
        assert!(!ok(
            SourcePolicy::ExtraVersions,
            "https://upd.lapi.sh/versions/%2e%2e/v1/stable/x.json"
        ));
        assert!(SourcePolicy::for_artifact("https://upd.lapi.sh/skins-mod/0.1.0/a.jar").is_err());
        // Desktop Linux ARM's natives for LWJGL 2: their own source, which
        // the downloader must find again from the address alone.
        assert_eq!(
            SourcePolicy::for_artifact("https://upd.lapi.sh/linux-arm/lwjgl-2.9.4/a.jar")
                .unwrap()
                .0,
            SourcePolicy::LinuxArm
        );
        assert!(!SourcePolicy::ExtraVersions.mirrored());
        assert!(SourcePolicy::for_artifact("https://github.com/x/y.jar").is_err());
        assert!(SourcePolicy::MojangArtifacts.check("not a url").is_err());
    }

    /// A file that crawls is given up after [`crate::mirror::SLOW_AFTER`],
    /// so the mirror can bring it.
    #[tokio::test]
    async fn a_crawling_body_is_very_slow() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        const SIZE: usize = 2 * 1024 * 1024;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                tokio::spawn(async move {
                    let mut request = [0u8; 1024];
                    let _ = stream.read(&mut request).await;
                    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {SIZE}\r\n\r\n");
                    if stream.write_all(head.as_bytes()).await.is_err() {
                        return;
                    }
                    // 10 KiB/s, far under the slow rate.
                    for _ in 0..SIZE / 1024 {
                        if stream.write_all(&[7u8; 1024]).await.is_err() {
                            return;
                        }
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                });
            }
        });
        let client = PublicClient::new(SourcePolicy::ModLoaders, "test").unwrap();
        let plain = reqwest::Client::builder()
            .no_gzip()
            .no_proxy()
            .build()
            .unwrap();
        let url = format!("http://{address}/file.jar");
        let started = std::time::Instant::now();
        let error = client
            .read_bounded(plain.get(&url), SIZE, true)
            .await
            .expect_err("very slow");
        assert!(very_slow(&Err(error)));
        let took = started.elapsed();
        assert!(took >= crate::mirror::SLOW_AFTER, "{took:?}");
        assert!(took < crate::mirror::SLOW_AFTER * 3, "{took:?}");
    }

    #[test]
    fn special_purpose_addresses_are_not_public() {
        for private in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "0.0.0.0",
            "100.64.0.1",
            "192.0.0.8",
            "198.18.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "240.0.0.1",
            "192.0.2.1",
            "::1",
            "::",
            "fc00::1",
            "fd12::1",
            "fe80::1",
            "2001:db8::1",
            "::ffff:10.0.0.1",
            "::ffff:127.0.0.1",
            "64:ff9b::a00:1",
            "64:ff9b::7f00:1",
            "64:ff9b::a9fe:a9fe",
            "64:ff9b:1::808:808",
            "64:ff9b::1:0:808:808",
        ] {
            assert!(!is_public_ip(private.parse().unwrap()), "{private}");
        }
        for public in [
            "13.107.4.52",
            "140.82.112.3",
            "2606:4700::6810:84e5",
            "::ffff:8.8.8.8",
            "64:ff9b::808:808",
        ] {
            assert!(is_public_ip(public.parse().unwrap()), "{public}");
        }
    }

    #[test]
    fn source_hosts_take_a_fake_ip_vpn_s_answers_and_nothing_else_private() {
        for fake in ["198.18.0.1", "198.19.255.254", "::ffff:198.18.3.7"] {
            assert!(source_host_address_allowed(fake.parse().unwrap()), "{fake}");
        }
        for refused in [
            "127.0.0.1",
            "10.1.2.3",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "::1",
            "fc00::1",
            "::ffff:10.0.0.1",
        ] {
            assert!(
                !source_host_address_allowed(refused.parse().unwrap()),
                "{refused}"
            );
        }
        assert!(source_host_address_allowed("140.82.112.3".parse().unwrap()));
        // Redirects of the public mirror go to any name, so they stay public only.
        assert!(!is_public_ip("198.18.0.1".parse().unwrap()));
    }

    #[test]
    fn the_players_clouds_reach_their_own_hosts_only() {
        let allows = |policy: SourcePolicy, raw: &str| policy.allows(&Url::parse(raw).unwrap());
        let one = SourcePolicy::OneDrive;
        assert!(allows(
            one,
            "https://graph.microsoft.com/v1.0/me/drive/special/approot"
        ));
        assert!(allows(one, "https://api.onedrive.com/rup/abc"));
        assert!(allows(one, "https://public.am.files.1drv.com/y4m"));
        assert!(allows(
            one,
            "https://my.microsoftpersonalcontent.com/personal/x"
        ));
        for bad in [
            "https://1drv.com/x",
            "https://evil1drv.com/x",
            "https://files.1drv.com.example.com/x",
            "https://microsoftpersonalcontent.com/x",
            "http://public.am.files.1drv.com/x",
            "https://public.am.files.1drv.com:8443/x",
            "https://u:p@public.am.files.1drv.com/x",
            "https://www.googleapis.com/drive/v3/files",
        ] {
            assert!(!allows(one, bad), "{bad}");
        }
        let google = SourcePolicy::GoogleDrive;
        assert!(allows(
            google,
            "https://www.googleapis.com/upload/drive/v3/files"
        ));
        for bad in [
            "https://graph.microsoft.com/v1.0/me",
            "https://storage.googleapis.com/x",
            "https://public.am.files.1drv.com/x",
            "http://www.googleapis.com/drive/v3/files",
        ] {
            assert!(!allows(google, bad), "{bad}");
        }
        assert!(!one.mirrored() && !google.mirrored());
    }

    #[test]
    fn routes_policy_allows_country_endpoint_only() {
        assert!(
            SourcePolicy::Routes
                .check(crate::public_mirror::COUNTRY_URL)
                .is_ok()
        );
        for bad in [
            "https://upd.lapi.sh/v1/country/extra",
            "https://upd.lapi.sh/v1/countries",
            "https://evil.example/v1/country",
        ] {
            assert!(SourcePolicy::Routes.check(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn source_hosts_cover_all_policies() {
        let all = [
            SourcePolicy::MojangMetadata,
            SourcePolicy::MojangArtifacts,
            SourcePolicy::Adoptium,
            SourcePolicy::ModLoaders,
            SourcePolicy::CrashReports,
            SourcePolicy::LogShare,
            SourcePolicy::ModsCatalog,
            SourcePolicy::Feed,
            SourcePolicy::ServerAds,
            SourcePolicy::Monitor,
            SourcePolicy::Reviews,
            SourcePolicy::Stats,
            SourcePolicy::Earn,
            SourcePolicy::Sync,
            SourcePolicy::OneDrive,
            SourcePolicy::GoogleDrive,
            SourcePolicy::SkinsMod,
            SourcePolicy::RtxRemix,
            SourcePolicy::SkinsModList,
            SourcePolicy::MojangSkins,
            SourcePolicy::ExtraVersions,
            SourcePolicy::Routes,
            SourcePolicy::PhoneJava,
            SourcePolicy::PhoneMesa,
            SourcePolicy::PhoneNatives,
            SourcePolicy::LinuxArm,
            SourcePolicy::Filming,
        ];
        // Exhaustive match so adding a new SourcePolicy without adding it above fails to compile.
        for policy in all {
            match policy {
                SourcePolicy::MojangMetadata
                | SourcePolicy::MojangArtifacts
                | SourcePolicy::Adoptium
                | SourcePolicy::ModLoaders
                | SourcePolicy::CrashReports
                | SourcePolicy::LogShare
                | SourcePolicy::ModsCatalog
                | SourcePolicy::Feed
                | SourcePolicy::ServerAds
                | SourcePolicy::Monitor
                | SourcePolicy::Reviews
                | SourcePolicy::Stats
                | SourcePolicy::Earn
                | SourcePolicy::Sync
                | SourcePolicy::OneDrive
                | SourcePolicy::GoogleDrive
                | SourcePolicy::SkinsMod
                | SourcePolicy::RtxRemix
                | SourcePolicy::SkinsModList
                | SourcePolicy::MojangSkins
                | SourcePolicy::ExtraVersions
                | SourcePolicy::Routes
                | SourcePolicy::PhoneJava
                | SourcePolicy::PhoneMesa
                | SourcePolicy::PhoneNatives
                | SourcePolicy::LinuxArm
                | SourcePolicy::Filming => {}
            }
            for host in policy.hosts() {
                assert!(ALL_SOURCE_HOSTS.contains(host), "{host}");
            }
        }
    }
}
