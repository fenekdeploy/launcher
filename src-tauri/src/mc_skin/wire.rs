//! What Minecraft's profile service sends, read strictly.
//!
//! `GET /minecraft/profile`, and the answers to a skin upload and a cape
//! change, are the profile: its skins and capes, each with an id, a state and
//! a texture URL. Everything in it is untrusted: an id is a UUID or 32 hex
//! digits, a texture is only one at `textures.minecraft.net/texture/<hex>`,
//! a cape's name is short plain text. An entry that breaks a rule is dropped,
//! and nothing here is ever logged.

use serde::Serialize;
use serde_json::Value;

/// The longest answer read; a longer one is refused before it is parsed.
pub const MAX_BYTES: usize = 64 * 1024;
/// Capes kept at most (an account has a handful).
pub const MAX_CAPES: usize = 64;
/// Skins looked at at most.
const MAX_SKINS: usize = 64;
/// The longest cape name shown, in characters.
pub const CAPE_NAME_CHARS: usize = 64;

/// A skin's arms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Variant {
    Classic,
    Slim,
}

impl Variant {
    pub fn of(slim: bool) -> Self {
        if slim { Self::Slim } else { Self::Classic }
    }

    pub fn slim(self) -> bool {
        self == Self::Slim
    }

    /// The word an upload names it by.
    pub fn word(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Slim => "slim",
        }
    }
}

/// The skin the profile wears.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skin {
    /// The texture's id at textures.minecraft.net.
    pub texture: String,
    pub variant: Variant,
}

/// One of the account's capes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cape {
    /// The id the service takes back to wear it.
    pub id: String,
    pub name: String,
    pub texture: String,
    pub active: bool,
}

/// A profile, as far as the launcher uses it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub id: String,
    /// None while the profile wears none of its own (Mojang draws a default).
    pub skin: Option<Skin>,
    pub capes: Vec<Cape>,
}

/// An id of the service's: a UUID (with or without dashes), kept as it came
/// when it is one, lowercase.
pub fn item_id(raw: &str) -> Option<String> {
    let plain: String = if raw.len() == 36 {
        let bytes = raw.as_bytes();
        if [8, 13, 18, 23].iter().any(|&i| bytes[i] != b'-') {
            return None;
        }
        raw.chars().filter(|&c| c != '-').collect()
    } else {
        raw.to_owned()
    };
    (plain.len() == 32 && plain.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| raw.to_ascii_lowercase())
}

/// The texture id in a URL: only `http(s)://textures.minecraft.net/texture/<hex>`
/// with nothing after it.
pub fn texture_id(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    let id = url.path().strip_prefix("/texture/")?;
    let plain = matches!(url.scheme(), "http" | "https")
        && url.host_str() == Some("textures.minecraft.net")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && is_texture(id);
    plain.then(|| id.to_ascii_lowercase())
}

/// A texture id as the launcher keeps it: 1 to 64 hex digits.
pub fn is_texture(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A cape's name as shown: plain text without control or hidden marks, at
/// most [`CAPE_NAME_CHARS`]; none when nothing is left.
fn cape_name(raw: &str) -> Option<String> {
    let name: String = raw
        .chars()
        .filter(|c| !c.is_control() && !crate::skins::is_hidden_mark(*c))
        .take(CAPE_NAME_CHARS)
        .collect();
    let name = name.trim().to_owned();
    (!name.is_empty()).then_some(name)
}

fn active(entry: &Value) -> bool {
    entry.get("state").and_then(Value::as_str) == Some("ACTIVE")
}

/// Reads a profile answer; none for one that is not a profile.
pub fn profile(body: &[u8]) -> Option<Profile> {
    if body.len() > MAX_BYTES {
        return None;
    }
    let value: Value = serde_json::from_slice(body).ok()?;
    let id = crate::mc_friends::wire::profile_id(value.get("id")?.as_str()?)?;
    let skin = value
        .get("skins")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(MAX_SKINS)
        .filter(|entry| active(entry))
        .find_map(|entry| {
            let texture = texture_id(entry.get("url")?.as_str()?)?;
            let variant = match entry.get("variant").and_then(Value::as_str) {
                Some(v) if v.eq_ignore_ascii_case("slim") => Variant::Slim,
                _ => Variant::Classic,
            };
            Some(Skin { texture, variant })
        });
    let mut capes: Vec<Cape> = Vec::new();
    for entry in value
        .get("capes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if capes.len() == MAX_CAPES {
            break;
        }
        let parts = (
            entry.get("id").and_then(Value::as_str).and_then(item_id),
            entry
                .get("url")
                .and_then(Value::as_str)
                .and_then(texture_id),
            entry
                .get("alias")
                .and_then(Value::as_str)
                .and_then(cape_name),
        );
        let (Some(cape_id), Some(texture), Some(name)) = parts else {
            continue;
        };
        if capes.iter().any(|c| c.id == cape_id) {
            continue;
        }
        let worn = active(entry) && !capes.iter().any(|c| c.active);
        capes.push(Cape {
            id: cape_id,
            name,
            texture,
            active: worn,
        });
    }
    Some(Profile { id, skin, capes })
}

/// The body of `PUT /minecraft/profile/capes/active`.
pub fn cape_body(id: &str) -> Value {
    serde_json::json!({ "capeId": id })
}

/// A `multipart/form-data` upload of a skin: the variant and the PNG, with a
/// boundary that is not in the PNG. Built here: the launcher's HTTP client
/// has no multipart support, and the form is two fields.
pub fn upload_body(png: &[u8], variant: Variant) -> (String, Vec<u8>) {
    let mut boundary = String::from("----LauncherSkinUpload7d3f9a1c");
    let mut n = 0u32;
    while png
        .windows(boundary.len())
        .any(|w| w == boundary.as_bytes())
    {
        n += 1;
        boundary = format!("----LauncherSkinUpload7d3f9a1c{n:08x}");
    }
    let mut body = Vec::with_capacity(png.len() + 512);
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"variant\"\r\n\r\n{}\r\n",
            variant.word()
        )
        .as_bytes(),
    );
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"skin.png\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(png);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}
