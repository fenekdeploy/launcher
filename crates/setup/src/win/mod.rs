//! The installer's window on Windows.
#![allow(unsafe_code)]

mod http;
mod render;
pub(crate) mod shell;
mod trust;
mod uia;
mod unwork;
pub mod updating;
mod window;
mod work;

pub use window::{hold_silent, run};
pub use work::check_webview;
