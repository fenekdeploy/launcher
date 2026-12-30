//! The installer's window on Windows.
#![allow(unsafe_code)]

mod ask;
mod http;
mod mend;
mod render;
mod scan;
pub(crate) mod shell;
pub mod trust;
mod uia;
mod unwork;
pub mod updating;
mod window;
mod work;

pub use window::{hold_silent, run};
pub use work::check_webview;
