//! The system clipboard, written and never read: a screenshot copied from the
//! gallery ("Copy").
//!
//! One clipboard handle lives as long as the launcher. On Linux the copying
//! program serves what it copied for as long as it runs, so a handle dropped
//! right after copying could take the picture with it.

use crate::error::{LauncherError, LauncherResult};

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod desktop {
    use std::borrow::Cow;
    use std::sync::{Mutex, OnceLock};

    use super::{LauncherResult, failed};

    static BOARD: OnceLock<Mutex<Option<arboard::Clipboard>>> = OnceLock::new();

    pub fn put_image(width: usize, height: usize, rgba: Vec<u8>) -> LauncherResult<()> {
        let mut board = BOARD
            .get_or_init(|| Mutex::new(None))
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if board.is_none() {
            *board = Some(arboard::Clipboard::new().map_err(|_| failed())?);
        }
        let image = arboard::ImageData {
            width,
            height,
            bytes: Cow::Owned(rgba),
        };
        let result = board.as_mut().map(|b| b.set_image(image));
        match result {
            Some(Ok(())) => Ok(()),
            _ => {
                // A clipboard that failed once (the desktop session went away,
                // say) is opened afresh next time.
                *board = None;
                Err(failed())
            }
        }
    }
}

fn failed() -> LauncherError {
    LauncherError::internal("Couldn’t copy the picture to the clipboard.")
}

/// Puts an RGBA picture on the clipboard, replacing what was there.
pub fn put_image(width: usize, height: usize, rgba: Vec<u8>) -> LauncherResult<()> {
    if width == 0 || height == 0 || rgba.len() != width * height * 4 {
        return Err(LauncherError::invalid_input("This picture is empty."));
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        desktop::put_image(width, height, rgba)
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        Err(failed())
    }
}
