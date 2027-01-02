//! Worlds with Friends: worlds hosted by this launcher's core
//!
//!
//! A world is a directory `worlds/<worldId>/` with its `world.json` and the
//! server's working directory. The server is Mojang's own JAR of a version
//! [`tuple::version`] accepts, or of a version of our own list that
//! [`tuple::of_entry`] takes, from our update server; it runs in
//! offline mode on 127.0.0.1, and who may enter is decided by the tunnel, not
//! by the server (ADAPTATION A2, A3).

pub mod app;
pub mod blocks;
pub mod console;
pub mod datapacks;
pub mod failure;
#[cfg(test)]
pub(crate) mod fake_service;
pub mod fml_toml;
pub mod forge_cfg;
pub mod handoff;
pub mod health;
pub mod host;
pub mod hosting;
pub mod identity;
pub mod install;
pub mod joining;
pub mod level_rules;
pub mod map;
pub mod memory;
pub mod ops;
pub mod output;
pub mod pack;
mod pass;
pub mod ping;
pub mod players;
pub mod properties;
pub mod protocol;
pub mod quests;
pub mod rcon;
pub mod receipt;
pub mod rejoin;
pub mod relays;
pub mod safety;
pub mod saves;
pub mod server_pack;
pub mod service;
pub mod solo;
pub mod staged;
// The map reviews' survey: only the game test's review bot reads it, so it stays in the
// development repository (publish/allow.txt).
#[cfg(dev_tree)]
pub mod survey;
pub mod tuple;
pub mod update;
pub mod waiting;
pub mod watch;
pub mod world;
