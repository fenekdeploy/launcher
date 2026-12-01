//! The versioned authentication contract.
//!
//! These values come from the specification's source review (Prism Launcher at
//! commit 60bcc2694d7433e2d2a657fbf62b0d022f9116e0) and Microsoft documentation.
//! They have not yet been accepted with this project's own client ID; gate G0 must
//! confirm them. Changing any value is a contract change that needs a decision
//! record and positive/negative account tests. There is no fallback chain.

/// This contract revision, as names it.
pub const CONTRACT_VERSION: &str = "2026-10-candidate-1";

pub const AUTHORIZE_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize";
pub const TOKEN_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
/// Device authorization (sign-in from a phone).
pub const DEVICE_CODE_URL: &str =
    "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode";
pub const XBOX_USER_URL: &str = "https://user.auth.xboxlive.com/user/authenticate";
pub const XSTS_URL: &str = "https://xsts.auth.xboxlive.com/xsts/authorize";
/// The Minecraft services API that friends, skins and nick calls go to.
pub const MINECRAFT_SERVICES: &str = "https://api.minecraftservices.com";
pub const MINECRAFT_LOGIN_URL: &str = "https://api.minecraftservices.com/launcher/login";
pub const ENTITLEMENTS_URL: &str = "https://api.minecraftservices.com/entitlements/license";
pub const PROFILE_URL: &str = "https://api.minecraftservices.com/minecraft/profile";
/// The account's privileges: a Microsoft family can close online play and chat.
pub const ATTRIBUTES_URL: &str = "https://api.minecraftservices.com/player/attributes";

/// Scopes requested at authorization. Candidate from the reviewed source; the
/// alternative `XboxLive.signin offline_access` is recorded in AUTH-CONTRACT.md.
pub const SCOPES: &str = "XboxLive.SignIn XboxLive.offline_access";

/// Scopes of the player's OneDrive for sync: the launcher's app folder
/// only, asked for in a sign-in of its own, never with the game's.
pub const ONEDRIVE_SCOPES: &str = "Files.ReadWrite.AppFolder offline_access";

/// Google's sign-in for the player's Google Drive: the launcher's own
/// Desktop app in the owner's Google Cloud project.
pub const GOOGLE_AUTHORIZE_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
/// The scope of the player's Google Drive for sync: the hidden app data folder
/// only, which no other app and no file of the player's shares.
pub const GOOGLE_DRIVE_SCOPES: &str = "https://www.googleapis.com/auth/drive.appdata";

/// Loopback redirect host. The registered native redirect is `http://localhost`;
/// Microsoft ignores the port for loopback redirects of public clients.
pub const REDIRECT_HOST: &str = "localhost";
/// Path the browser is redirected to. Must match the registration exactly.
pub const REDIRECT_PATH: &str = "/";

pub const XBOX_SITE_NAME: &str = "user.auth.xboxlive.com";
pub const XBOX_USER_RELYING_PARTY: &str = "http://auth.xboxlive.com";
pub const MINECRAFT_RELYING_PARTY: &str = "rp://api.minecraftservices.com/";
pub const SANDBOX: &str = "RETAIL";
pub const MINECRAFT_PLATFORM: &str = "PC_LAUNCHER";

/// Entitlement item meaning current Java Edition play access (owned or subscription).
pub const PLAY_ENTITLEMENT: &str = "game_minecraft";
/// Entitlement item meaning permanent ownership. Not required for play.
pub const OWNERSHIP_ENTITLEMENT: &str = "product_minecraft";

/// Minecraft services response text that identifies a client ID without Minecraft
/// API approval. Only this recognized diagnostic maps to `AUTH_APP_NOT_APPROVED`.
pub const APP_NOT_APPROVED_MARKER: &str = "Invalid app registration";

/// Seconds subtracted from token expiry to absorb clock skew.
pub const EXPIRY_SKEW_SECONDS: i64 = 300;

/// How long a browser sign-in may take before the attempt expires.
pub const LOGIN_TIMEOUT_SECONDS: u64 = 300;

/// The device-code grant type (RFC 8628).
pub const DEVICE_CODE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";

/// The only verification page a QR code may point at. Microsoft does not support
/// `verification_uri_complete`; `?otc=<code>` is the page's own way of filling the
/// code in (as HMCL uses it), so the QR is built from this constant, never from the
/// response.
pub const DEVICE_LINK_URL: &str = "https://www.microsoft.com/link";

/// Hosts a device-code `verification_uri` may name. Any other host is a protocol
/// error: the launcher never sends a player to a page Microsoft does not own.
pub const DEVICE_PAGE_HOSTS: &[&str] = &[
    "www.microsoft.com",
    "microsoft.com",
    "login.microsoftonline.com",
    "login.microsoft.com",
    "login.live.com",
];

/// Bounds for the server's device-code answer: lifetime and polling interval.
pub const DEVICE_MIN_LIFETIME_SECONDS: u64 = 60;
pub const DEVICE_MAX_LIFETIME_SECONDS: u64 = 30 * 60;
pub const DEVICE_DEFAULT_INTERVAL_SECONDS: u64 = 5;
pub const DEVICE_MAX_INTERVAL_SECONDS: u64 = 60;
/// Added to the interval on each `slow_down` (RFC 8628 section 3.5).
pub const DEVICE_SLOW_DOWN_SECONDS: u64 = 5;
