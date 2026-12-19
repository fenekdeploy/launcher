//! The skin and cape of a Microsoft account in Minecraft itself
//! changed from the Skins section.
//!
//! Any skin the launcher has (a wardrobe item, a catalog entry, a file, one
//! made in "Create" or taken by nick) can be put on in Minecraft, where every
//! player on every server sees it, and the account's capes can be worn or
//! hidden. Only api.minecraftservices.com is asked, with the account's
//! Minecraft token ([`api`]); textures come from textures.minecraft.net.
//!
//! - The interface never sends a picture: it names what the core already
//!   has (the picked file, a texture's hash at our service, a kept skin), and
//!   the core makes the 64-wide PNG Mojang takes ([`picture`]).
//! - Before a change the skin worn is kept on this computer, the last ten
//!   per account ([`history`]), so it can be put back.
//! - The texture the launcher last put on is noted, so a change made on
//!   minecraft.net shows.
//! - Nothing from Mojang is logged or sent to our servers; the statistics
//! count only that a change was made.

pub mod api;
pub mod history;
pub mod picture;
pub mod wire;

#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::Serialize;

use crate::install::service::BoxFuture;
use crate::mc_friends::TokenProblem;
use crate::mc_friends::wire::Person;
use crate::secrets::SecretString;
use crate::sync::lock;
use api::{Api, Fault};
use wire::{Profile, Variant};

/// Mojang textures kept as `data:` URLs (skins and capes of a few accounts).
const TEXTURES_KEPT: usize = 48;

/// What the skin needs from the rest of the launcher.
pub trait Host: Send + Sync {
    /// The Minecraft token of a saved account; `fresh` after a refusal.
    fn token(
        &self,
        profile_id: &str,
        fresh: bool,
    ) -> BoxFuture<'_, Result<SecretString, TokenProblem>>;
    /// The saved Microsoft accounts.
    fn accounts(&self) -> Vec<Person>;
    /// The account the launcher plays as, if it is a Microsoft one.
    fn selected(&self) -> Option<String>;
    /// The launcher's data folder, when it has one.
    fn root(&self) -> Option<PathBuf>;
    /// A texture's PNG at textures.minecraft.net; none when it cannot be had.
    fn texture(&self, id: &str) -> BoxFuture<'_, Option<Vec<u8>>>;
    fn now(&self) -> i64;
}

/// Why a request gave nothing, for the interface to say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    /// No Microsoft account is saved (or not the one asked for).
    NoAccount,
    /// The account must sign in again.
    SignIn,
    Network,
    /// The account has no Minecraft (no profile).
    NoMinecraft,
    /// Mojang takes a few changes a minute.
    RateLimited,
    /// Mojang did not take the skin.
    Refused,
    /// What was named is not a skin Minecraft can wear, or nothing is picked.
    NotASkin,
    /// The cape or kept skin named is not there any more.
    Gone,
    Server,
}

fn problem_of(fault: Fault) -> Problem {
    match fault {
        Fault::Unauthorized => Problem::SignIn,
        Fault::NoProfile => Problem::NoMinecraft,
        Fault::RateLimited => Problem::RateLimited,
        Fault::Refused => Problem::Refused,
        Fault::Network => Problem::Network,
        Fault::Unavailable | Fault::Junk => Problem::Server,
    }
}

/// The skin worn in Minecraft.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Worn {
    /// The texture as a `data:` URL; none when it could not be fetched now.
    pub src: Option<String>,
    pub slim: bool,
}

/// One of the account's capes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CapeView {
    pub id: String,
    /// Mojang's name for it (Migrator, Minecon 2016), shown as a name.
    pub name: String,
    pub src: Option<String>,
    pub worn: bool,
}

/// A skin worn before, kept on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Kept {
    pub key: String,
    pub src: String,
    pub slim: bool,
    /// When it was put away (seconds since 1970).
    pub at: i64,
}

/// What the "Minecraft" tab shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub accounts: Vec<Person>,
    pub account: Person,
    /// None while Minecraft draws a default skin.
    pub skin: Option<Worn>,
    pub capes: Vec<CapeView>,
    /// Newest first, without the one worn now.
    pub history: Vec<Kept>,
    /// The skin was changed elsewhere since the launcher last put one on.
    pub changed_elsewhere: bool,
}

/// A request to the profile service.
enum Call<'a> {
    Profile,
    Upload(&'a [u8], Variant),
    Cape(Option<&'a str>),
}

pub struct McSkin {
    api: Api,
    host: Arc<dyn Host>,
    /// Mojang textures as `data:` URLs, by texture id; the last used last.
    textures: Mutex<VecDeque<(String, String)>>,
    /// One change at a time: each keeps the skin worn before it.
    changing: tokio::sync::Mutex<()>,
}

impl McSkin {
    pub fn new(api: Api, host: Arc<dyn Host>) -> Self {
        Self {
            api,
            host,
            textures: Mutex::new(VecDeque::new()),
            changing: tokio::sync::Mutex::new(()),
        }
    }

    /// The account asked for, or the one played as, or the first; only a
    /// saved one.
    fn account(&self, asked: Option<&str>) -> Result<(Vec<Person>, Person), Problem> {
        let accounts = self.host.accounts();
        let find = |id: &str| accounts.iter().find(|a| a.id == id).cloned();
        let account = match asked {
            Some(id) => find(id),
            None => self
                .host
                .selected()
                .and_then(|id| find(&id))
                .or_else(|| accounts.first().cloned()),
        }
        .ok_or(Problem::NoAccount)?;
        Ok((accounts, account))
    }

    fn folder(&self, account: &Person) -> Option<PathBuf> {
        self.host
            .root()
            .and_then(|root| history::folder(&root, &account.id))
    }

    async fn token(&self, id: &str, fresh: bool) -> Result<SecretString, Problem> {
        self.host.token(id, fresh).await.map_err(|p| match p {
            TokenProblem::Network => Problem::Network,
            TokenProblem::SignIn => Problem::SignIn,
        })
    }

    async fn send(&self, token: &SecretString, call: &Call<'_>) -> Result<Profile, Fault> {
        match call {
            Call::Profile => self.api.profile(token.expose()).await,
            Call::Upload(png, variant) => self.api.upload(token.expose(), png, *variant).await,
            Call::Cape(id) => self.api.cape(token.expose(), *id).await,
        }
    }

    /// Calls the service with the account's token, once more with a fresh
    /// token when the first was refused.
    async fn call(&self, id: &str, call: Call<'_>) -> Result<Profile, Problem> {
        let token = self.token(id, false).await?;
        match self.send(&token, &call).await {
            Err(Fault::Unauthorized) => {
                let token = self.token(id, true).await?;
                self.send(&token, &call).await.map_err(problem_of)
            }
            other => other.map_err(problem_of),
        }
    }

    async fn profile(&self, id: &str) -> Result<Profile, Problem> {
        self.call(id, Call::Profile).await
    }

    /// A Mojang texture's PNG (not kept).
    async fn texture_png(&self, id: &str) -> Option<Vec<u8>> {
        if !wire::is_texture(id) {
            return None;
        }
        let png = self.host.texture(id).await?;
        (png.len() <= history::MAX_PNG_BYTES && png.starts_with(crate::skins::PNG_SIGNATURE))
            .then_some(png)
    }

    /// A Mojang texture as a `data:` URL, kept for the next view.
    async fn texture_url(&self, id: &str) -> Option<String> {
        {
            let mut kept = lock(&self.textures);
            if let Some(at) = kept.iter().position(|(t, _)| t == id) {
                let entry = kept.remove(at).expect("found above");
                let url = entry.1.clone();
                kept.push_back(entry);
                return Some(url);
            }
        }
        let url = crate::skins::data_url(&self.texture_png(id).await?);
        let mut kept = lock(&self.textures);
        if kept.len() >= TEXTURES_KEPT {
            kept.pop_front();
        }
        kept.push_back((id.to_owned(), url.clone()));
        Some(url)
    }

    async fn view_of(&self, accounts: Vec<Person>, account: Person, profile: Profile) -> View {
        let skin = match &profile.skin {
            Some(skin) => Some(Worn {
                src: self.texture_url(&skin.texture).await,
                slim: skin.variant.slim(),
            }),
            None => None,
        };
        // One after another: an account has a handful, and they are kept after the first view.
        let mut srcs = Vec::with_capacity(profile.capes.len());
        for cape in &profile.capes {
            srcs.push(self.texture_url(&cape.texture).await);
        }
        let capes = profile
            .capes
            .iter()
            .zip(srcs)
            .map(|(cape, src)| CapeView {
                id: cape.id.clone(),
                name: cape.name.clone(),
                src,
                worn: cape.active,
            })
            .collect();
        let worn_texture = profile.skin.as_ref().map(|s| s.texture.as_str());
        let (history, changed_elsewhere) = match self.folder(&account) {
            Some(dir) => {
                let kept = history::load(&dir);
                let changed = kept
                    .set
                    .as_deref()
                    .is_some_and(|set| Some(set) != worn_texture);
                let shown = kept
                    .skins
                    .iter()
                    .filter(|e| e.texture.is_none() || e.texture.as_deref() != worn_texture)
                    .filter_map(|e| {
                        Some(Kept {
                            key: e.key.clone(),
                            src: crate::skins::data_url(&history::png(&dir, &e.key)?),
                            slim: e.variant.slim(),
                            at: e.at,
                        })
                    })
                    .collect();
                (shown, changed)
            }
            None => (Vec::new(), false),
        };
        View {
            accounts,
            account,
            skin,
            capes,
            history,
            changed_elsewhere,
        }
    }

    /// What the account wears in Minecraft now.
    pub async fn view(&self, asked: Option<&str>) -> Result<View, Problem> {
        let (accounts, account) = self.account(asked)?;
        let profile = self.profile(&account.id).await?;
        Ok(self.view_of(accounts, account, profile).await)
    }

    /// Puts a skin on in Minecraft: `png` is any skin the launcher takes, made
    /// the 64-wide one Mojang takes. The skin worn before is kept first.
    pub async fn wear(&self, asked: &str, png: &[u8], slim: bool) -> Result<View, Problem> {
        let skin = picture::for_minecraft(png).map_err(|_| Problem::NotASkin)?;
        let (accounts, account) = self.account(Some(asked))?;
        let _one = self.changing.lock().await;
        let before = self.profile(&account.id).await?;
        let dir = self.folder(&account);
        if let (Some(dir), Some(worn)) = (&dir, &before.skin)
            && let Some(old) = self.texture_png(&worn.texture).await
        {
            // A skin that cannot be kept is no reason to refuse the change.
            let _ = history::remember(
                dir,
                &old,
                Some(&worn.texture),
                worn.variant,
                self.host.now(),
            );
        }
        let after = self
            .call(&account.id, Call::Upload(&skin, Variant::of(slim)))
            .await?;
        if let Some(dir) = &dir {
            let _ = history::set(dir, after.skin.as_ref().map(|s| s.texture.as_str()));
        }
        Ok(self.view_of(accounts, account, after).await)
    }

    /// Puts back a skin kept on this computer.
    pub async fn restore(&self, asked: &str, key: &str) -> Result<View, Problem> {
        let (_, account) = self.account(Some(asked))?;
        let dir = self.folder(&account).ok_or(Problem::Gone)?;
        let entry = history::load(&dir)
            .skins
            .into_iter()
            .find(|e| e.key == key)
            .ok_or(Problem::Gone)?;
        let png = history::png(&dir, &entry.key).ok_or(Problem::Gone)?;
        self.wear(asked, &png, entry.variant.slim()).await
    }

    /// Wears one of the account's capes (by the id the profile gave), or none.
    pub async fn cape(&self, asked: &str, id: Option<&str>) -> Result<View, Problem> {
        let id = match id {
            Some(raw) => Some(wire::item_id(raw).ok_or(Problem::Gone)?),
            None => None,
        };
        let (accounts, account) = self.account(Some(asked))?;
        let _one = self.changing.lock().await;
        let profile = self.profile(&account.id).await?;
        if let Some(id) = &id
            && !profile.capes.iter().any(|c| &c.id == id)
        {
            return Err(Problem::Gone);
        }
        let after = self.call(&account.id, Call::Cape(id.as_deref())).await?;
        Ok(self.view_of(accounts, account, after).await)
    }

    /// The change made elsewhere was seen: the skin worn now counts as the
    /// launcher's.
    pub async fn seen(&self, asked: &str) -> Result<View, Problem> {
        let (accounts, account) = self.account(Some(asked))?;
        // One change of the history at a time: a wear or a restore going on
        // would otherwise lose its own write to this one.
        let _one = self.changing.lock().await;
        let profile = self.profile(&account.id).await?;
        if let Some(dir) = self.folder(&account) {
            let _ = history::set(&dir, profile.skin.as_ref().map(|s| s.texture.as_str()));
        }
        Ok(self.view_of(accounts, account, profile).await)
    }
}
