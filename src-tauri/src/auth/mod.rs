//! Microsoft OAuth, Xbox and Minecraft service exchange, entitlement decision and
//! secret storage.

pub mod client_id;
pub mod contract;
pub mod decision;
pub mod device;
pub mod flow;
pub mod http;
pub mod loopback;
#[cfg(target_os = "android")]
pub mod phone;
pub mod pkce;
pub mod protocol;
pub mod qr;
pub mod service;
#[cfg(test)]
pub mod test_server;
pub mod vault;
