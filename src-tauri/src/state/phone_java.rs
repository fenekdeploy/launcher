//! Settings → Java on a phone: the phone's four Javas, which installations run on
//! each, and removing a downloaded one, which those installations download again with
//! their next repair.

use serde::{Deserialize, Serialize};

use super::AppState;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::runtime::app;
use crate::storage::models::{InstallationHealth, InstanceFile};

/// Where one of the phone's Javas is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PhoneJavaState {
    /// Inside the APK: always there.
    Builtin,
    /// Downloaded and kept.
    Downloaded,
    /// Listed: downloaded the first time an installation needs it.
    Offered,
    /// Not in this version of the app yet: its installations run on 25 where they can.
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneJava {
    pub major: u16,
    pub state: PhoneJavaState,
    /// What the Java says it is (`1.8.0_482`); None for one not listed.
    pub java_version: Option<String>,
    /// Bytes on the phone when downloaded, else the download's size.
    pub bytes: Option<u64>,
    /// How many installations run on it now.
    pub installations: u32,
}

/// What "Java on the phone" of one installation offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneJavaChoice {
    /// The Java the version asks for.
    pub asks: u16,
    /// What Auto takes: the one asked for or the nearest newer the phone has.
    pub auto: Option<u16>,
    /// The ones that may be chosen instead: newer than the one asked for.
    pub newer: Vec<u16>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RemovePhoneJavaPayload {
    pub major: u16,
}

fn uses(instance: &InstanceFile, major: u16) -> bool {
    instance
        .java
        .as_ref()
        .is_some_and(|java| java.phone && java.major == major)
}

fn not_a_phone() -> LauncherError {
    LauncherError::new(
        ErrorCode::UnsupportedPlatform,
        "Only phones have their own Java versions.",
    )
}

impl AppState {
    /// The phone's four Javas, 8 to 25; empty on a computer.
    pub fn phone_javas(&self) -> Vec<PhoneJava> {
        let (Some(arch), Some(root)) = (app::this_arch(), self.data_root()) else {
            return Vec::new();
        };
        if !cfg!(target_os = "android") {
            return Vec::new();
        }
        let listed = app::listed(arch);
        let instances: Vec<InstanceFile> = self
            .instance_ids()
            .into_iter()
            .filter_map(|id| self.instance(id))
            .collect();
        app::MAJORS
            .iter()
            .map(|&major| {
                let entry = listed.iter().find(|e| e.major == major);
                let kept = (major != app::MAJOR)
                    .then(|| app::kept_bytes(&root, arch, major))
                    .flatten();
                let state = match (major == app::MAJOR, kept, entry) {
                    (true, _, _) => PhoneJavaState::Builtin,
                    (false, Some(_), _) => PhoneJavaState::Downloaded,
                    (false, None, Some(_)) => PhoneJavaState::Offered,
                    (false, None, None) => PhoneJavaState::Unavailable,
                };
                PhoneJava {
                    major,
                    state,
                    java_version: entry.map(|e| e.java_version.clone()),
                    bytes: kept.or(entry.map(|e| e.size)),
                    installations: instances
                        .iter()
                        .filter(|i| uses(i, major))
                        .count()
                        .try_into()
                        .unwrap_or(u32::MAX),
                }
            })
            .collect()
    }

    /// "Java on the phone" for an installed installation; None before its first install
    /// or on a computer.
    pub fn phone_java_choice(
        &self,
        id: crate::storage::paths::InstanceId,
    ) -> Option<PhoneJavaChoice> {
        if !cfg!(target_os = "android") {
            return None;
        }
        let arch = app::this_arch()?;
        let (asks, _) = self.required_java(id).ok()?;
        let own = crate::install::plan::runtime_major(asks);
        Some(PhoneJavaChoice {
            asks,
            auto: app::choose(asks, &app::available(&app::listed(arch))),
            newer: app::MAJORS.iter().copied().filter(|m| *m > own).collect(),
        })
    }

    /// Removes a downloaded Java while nothing runs; the installations on it need a
    /// repair, which downloads it again.
    pub fn remove_phone_java(
        &self,
        payload: &RemovePhoneJavaPayload,
    ) -> LauncherResult<Vec<PhoneJava>> {
        if !cfg!(target_os = "android") {
            return Err(not_a_phone());
        }
        let (Some(arch), Some(root)) = (app::this_arch(), self.data_root()) else {
            return Err(not_a_phone());
        };
        // Held while the Java goes, so no launch or install starts on it meanwhile; as a
        // repair, nothing of a world server either.
        let _permit = self
            .activity()
            .try_acquire(
                crate::storage::models::OperationKind::Repair,
                None,
                format!("remove-phone-java-{}", payload.major),
            )
            .map_err(|_| {
                LauncherError::new(
                    ErrorCode::AppBusy,
                    "Wait for the game or the download to finish, then remove Java.",
                )
            })?;
        app::remove_kept(&root, arch, payload.major)?;
        for id in self.instance_ids() {
            if self.instance(id).is_some_and(|i| uses(&i, payload.major)) {
                self.update_instance(id, |instance| {
                    instance.health = InstallationHealth::RepairRequired;
                })?;
            }
        }
        Ok(self.phone_javas())
    }
}
