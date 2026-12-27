//! One round of sync: read what the account's other devices wrote,
//! take it here, and send what changed here since the last round.
//!
//! What "here" is comes through [`Local`], so the order of the round and its
//! choices are tested without the app. A setting changed on this device since
//! the last round wins over the same setting changed elsewhere: it is the newer
//! write the player made where they are.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::NaiveDate;
use serde_json::Value;

use super::installs::{self, Item, Links, Recipe};
use super::{
    Change, Client, DeviceId, Kind, MAX_SETTINGS, Mirror, Problem, game_changes, play_change,
    value_ok,
};

/// What the player chose to sync on this device. Playtime for parental
/// control always goes, so a limit counts every device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Parts {
    /// Game settings and the launcher's own settings.
    pub settings: bool,
    /// Installations as recipes.
    pub installs: bool,
    /// The worlds of the synced installations, through the player's cloud
    /// ([`super::saves`]); off until the player connects one.
    pub worlds: bool,
}

impl Default for Parts {
    fn default() -> Self {
        Self {
            settings: true,
            installs: true,
            worlds: false,
        }
    }
}

/// What sync reads and changes on this device.
pub trait Local: Send {
    /// What goes between devices from here.
    fn parts(&self) -> Parts {
        Parts::default()
    }
    /// The game settings kept for every installation.
    fn game_values(&self) -> BTreeMap<String, String>;
    /// Takes game settings from other devices; the number that changed.
    fn take_game_values(&mut self, values: &BTreeMap<String, String>) -> usize;
    /// The launcher's own settings that sync carries ([`LAUNCHER_SETTINGS`]),
    /// by name, as the settings file writes them.
    fn launcher_values(&self) -> BTreeMap<String, Value> {
        BTreeMap::new()
    }
    /// Takes launcher settings from other devices; the number that changed.
    fn take_launcher_values(&mut self, _values: &BTreeMap<String, Value>) -> usize {
        0
    }
    /// This device's installations as recipes, by installation ID.
    fn recipes(&self) -> BTreeMap<String, Recipe> {
        BTreeMap::new()
    }
    /// Makes an installation from another device's recipe and starts adding
    /// its catalog versions; the new installation's ID.
    fn make_install(&mut self, _recipe: &Recipe) -> Option<String> {
        None
    }
    /// Starts adding catalog versions another device added to an
    /// installation here.
    fn add_items(&mut self, _local: &str, _items: &[Item]) {}
    /// Today, and the minutes played today on this device.
    fn played_here(&self) -> (NaiveDate, u64);
    /// The minutes played on `day` on the account's other devices.
    fn played_elsewhere(&mut self, day: NaiveDate, minutes: u64);
}

/// What a round did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// Items read from the service.
    pub read: usize,
    /// Settings taken here from other devices.
    pub taken: usize,
    /// Changes sent from here.
    pub sent: usize,
    /// Installations made here from other devices' recipes.
    pub made: usize,
    /// Worlds currently open on another device: world key to device name.
    pub open: BTreeMap<String, String>,
}

/// How many times a round retries pull -> merge -> push on `409 stale_rev`.
const MAX_CAS_RETRIES: usize = 3;

/// The launcher's settings that go between devices, by their name in the
/// settings file. Only these are ever sent or taken: anything that starts code
/// (Java arguments, wrapper commands), picks hardware (memory, Java, window
/// size), reaches the network (mirrors, routes, relays) or is a privacy choice
/// (statistics, Discord) stays on each device.
pub const LAUNCHER_SETTINGS: [&str; 10] = [
    "language",
    "appearance",
    "chatSound",
    "chatNotifications",
    "wakeNotifications",
    "startView",
    "feed",
    "skipAccessibilityScreen",
    "backupAfterPlay",
    "backupKeep",
];

/// Launcher settings are `setting` items under this prefix.
pub const LAUNCHER_PREFIX: &str = "launcher/";

fn launcher_in(mirror: &Mirror) -> BTreeMap<String, Value> {
    let prefix = format!("setting/{LAUNCHER_PREFIX}");
    mirror
        .items
        .iter()
        .filter_map(|(key, value)| {
            let name = key.strip_prefix(&prefix)?;
            LAUNCHER_SETTINGS
                .contains(&name)
                .then(|| (name.to_owned(), value.clone()))
        })
        .collect()
}

/// What changed here since `before`, and what came that was not changed here.
///
/// On a `fresh` read of the account (this device's first, or one of everything
/// again) there may be no last round to tell changes from. A setting this device
/// never had in common with the account is then the account's, so a new device
/// takes the player's settings instead of putting its own over them everywhere;
/// one the account does not have, or no longer has, is sent.
fn sides<V: PartialEq + Clone>(
    before: &BTreeMap<String, V>,
    here: &BTreeMap<String, V>,
    after: &BTreeMap<String, V>,
    fresh: bool,
) -> (BTreeMap<String, V>, BTreeMap<String, V>) {
    let changed_here: BTreeMap<String, V> = here
        .iter()
        .filter(
            |(key, value)| match (before.get(*key), after.contains_key(*key)) {
                (None, true) if fresh => false,
                (Some(_), false) if fresh => true,
                (known, _) => known != Some(*value),
            },
        )
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let incoming = after
        .iter()
        .filter(|(key, value)| {
            before.get(*key) != Some(*value)
                && !changed_here.contains_key(*key)
                && here.get(*key) != Some(*value)
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    (changed_here, incoming)
}

fn game_in(mirror: &Mirror) -> BTreeMap<String, String> {
    super::game_values(mirror.items.iter().filter_map(|(key, value)| {
        let rest = key.strip_prefix("setting/")?;
        Some((Kind::Setting, rest, Some(value)))
    }))
}

/// One round with `dir` holding what the last round left (`items.json`).
pub async fn round(
    client: &Client,
    token: &str,
    me: &DeviceId,
    dir: &Path,
    local: &mut (dyn Local + Send),
) -> Result<Report, Problem> {
    let parts = local.parts();
    let mut mirror = Mirror::load(dir);
    let mut links = Links::load(dir);
    let mut total_read = 0;
    let mut total_taken = 0;
    let mut total_made = 0;
    let mut total_sent = 0;
    let mut open = BTreeMap::new();
    let mut day = local.played_here().0;

    let mut failed = None;
    // Whether the recipes as they are here now are what the account was told.
    let mut told = false;
    'round: for attempt in 0..MAX_CAS_RETRIES {
        // What the account had at the last round, and what is here now. A part
        // the player turned off reads nothing here, so it sends and takes
        // nothing; the mirror still follows the account.
        let before = game_in(&mirror);
        let recipes_before = installs::in_mirror(&mirror);
        let recipes_here = if parts.installs {
            local.recipes()
        } else {
            BTreeMap::new()
        };
        let here = if parts.settings {
            local.game_values()
        } else {
            BTreeMap::new()
        };
        let launcher_before = launcher_in(&mirror);
        let launcher_here: BTreeMap<String, Value> = if parts.settings {
            local
                .launcher_values()
                .into_iter()
                .filter(|(name, _)| LAUNCHER_SETTINGS.contains(&name.as_str()))
                .collect()
        } else {
            BTreeMap::new()
        };

        let pulled = client.pull(token, me, mirror.rev).await?;
        let fresh = mirror.rev == 0 || pulled.full;
        total_read += pulled.items.len();
        open = pulled
            .open
            .iter()
            .map(|o| (o.world.clone(), o.name.clone()))
            .collect();
        // Which device wrote each recipe this pull brought.
        let writers: BTreeMap<String, String> = pulled
            .items
            .iter()
            .filter(|i| i.kind == Kind::Install && super::device_id_ok(&i.device))
            .map(|i| (i.key.clone(), i.device.clone()))
            .collect();
        mirror.take(pulled);

        // Taken here: what another device changed, unless changed here as well.
        let (changed_here, incoming) = sides(&before, &here, &game_in(&mirror), fresh);
        let (launcher_changed, launcher_incoming) = sides(
            &launcher_before,
            &launcher_here,
            &launcher_in(&mirror),
            fresh,
        );
        if parts.settings && !incoming.is_empty() {
            total_taken += local.take_game_values(&incoming);
        }
        if parts.settings && !launcher_incoming.is_empty() {
            total_taken += local.take_launcher_values(&launcher_incoming);
        }

        let recipes_after = installs::in_mirror(&mirror);
        if fresh {
            // What the account no longer has (its data was erased, or this device
            // was away for longer than removals are remembered) goes there again.
            links.last.retain(|key, _| recipes_after.contains_key(key));
            super::saves::send_again(dir, &mirror);
        }
        let plan = if parts.installs {
            installs::plan(&links, &recipes_here, &recipes_before, &recipes_after)
        } else {
            installs::Plan::default()
        };
        let mut made = Vec::new();
        for (key, recipe) in &plan.make {
            if let Some(new) = local.make_install(recipe) {
                if let Some(device) = writers.get(key) {
                    links.from.insert(new.clone(), device.clone());
                }
                links.keys.insert(key.clone(), new.clone());
                made.push((key, new));
            }
        }
        if !made.is_empty() {
            total_made += made.len();
            // Kept before anything is sent: a round that stops there must not
            // make them once more.
            let mut now_here = local.recipes();
            for (key, new) in made {
                if let Some(recipe) = now_here.remove(&new) {
                    links.last.insert(key.clone(), recipe);
                }
            }
            let _ = links.save(dir);
        }
        for (installation, items) in &plan.add {
            local.add_items(installation, items);
        }

        let mut settings = Vec::new();
        for (name, value) in launcher_changed {
            let key = format!("{LAUNCHER_PREFIX}{name}");
            if value_ok(Kind::Setting, &key, &value) {
                settings.push(Change {
                    kind: Kind::Setting,
                    key,
                    value: Some(value),
                });
            }
        }
        settings.extend(game_changes(&changed_here, &mirror));
        within_settings(&mut settings, &mirror);
        let mut first = plan.changes;
        let (today, minutes) = local.played_here();
        day = today;
        let play = play_change(me, day, minutes);
        let kept_minutes = mirror.get(Kind::Play, &play.key).and_then(|v| v.as_u64());
        // Minutes only grow within a day; nothing played yet sends nothing.
        if minutes > 0 && kept_minutes.is_none_or(|kept| kept < minutes.min(1440)) {
            first.push(play);
        }
        // Minutes and installations go first, in a call of their own: whatever
        // is wrong with the settings does not hold them back.
        let mut base = mirror.rev;
        for (changes, installs) in [(first, true), (settings, false)] {
            if !changes.is_empty() {
                match client.push(token, me, &changes, Some(base)).await {
                    Ok(rev) => {
                        // One revision on proves no other device wrote in
                        // between; otherwise the next pull reads on from
                        // before, so it does not skip the other write.
                        if mirror.rev == base && rev == base + 1 {
                            mirror.rev = rev;
                        }
                        base = rev;
                        total_sent += changes.len();
                        // The next pull brings these back as well; until then
                        // the mirror already holds them, so the next round
                        // does not send them again.
                        for change in changes {
                            mirror_put(&mut mirror, change);
                        }
                    }
                    Err(Problem::Stale(_)) if attempt + 1 < MAX_CAS_RETRIES => {
                        continue 'round;
                    }
                    Err(problem) => {
                        failed = Some(match problem {
                            Problem::Stale(_) => Problem::Later,
                            other => other,
                        });
                        break 'round;
                    }
                }
            }
            told |= installs;
        }
        break;
    }

    local.played_elsewhere(day, mirror.minutes_elsewhere(me, day));
    // What is here now is what the next round tells changes from; a change the
    // account was not told of stays one. Links to installations that are gone
    // are dropped.
    if parts.installs && told {
        let now_here = local.recipes();
        links.keys.retain(|_, l| now_here.contains_key(l));
        links.from.retain(|l, _| now_here.contains_key(l));
        links.last = installs::by_key(&links, &now_here);
        let _ = links.save(dir);
    }
    mirror.forget_old_play(day);
    // A mirror that could not be kept is read again in full next time.
    let _ = mirror.save(dir);
    if let Some(problem) = failed {
        return Err(problem);
    }
    Ok(Report {
        read: total_read,
        taken: total_taken,
        sent: total_sent,
        made: total_made,
        open,
    })
}

/// Leaves out the settings that would bring the account over what the service
/// keeps ([`MAX_SETTINGS`]), which would refuse the whole call: hundreds of mods
/// can each add keys.
fn within_settings(settings: &mut Vec<Change>, mirror: &Mirror) {
    let kept = mirror
        .items
        .keys()
        .filter(|key| key.starts_with("setting/"))
        .count();
    let mut room = MAX_SETTINGS.saturating_sub(kept);
    settings.retain(|change| {
        if mirror.get(change.kind, &change.key).is_some() {
            return true;
        }
        let fits = room > 0;
        room = room.saturating_sub(1);
        fits
    });
}

pub(super) fn mirror_put(mirror: &mut Mirror, change: Change) {
    let key = format!("{}/{}", change.kind.name(), change.key);
    match change.value {
        Some(value) => {
            mirror.items.insert(key, value);
        }
        None => {
            mirror.items.remove(&key);
        }
    }
}
