//! Launch argument compiler, argument files, output redaction, run logs and the
//! launch service.

pub mod advanced;
#[cfg(target_os = "android")]
pub mod android;
pub mod argfile;
pub mod arguments;
pub mod compile;
pub mod crash;
pub mod deploader;
pub mod encoding;
pub mod fingerprint;
pub mod game_language;
pub mod hang;
pub mod legacy;
pub mod logs;
pub mod notoken;
pub mod onboarding;
pub mod orphan;
pub mod phone;
pub mod redact;
pub mod server;
pub mod service;
pub mod startup;
pub mod stop;
pub mod trust;
pub mod unsigned_client;
pub mod vulkan;

/// A computer's sign-in code the phone was opened with (stage 6,
/// `android::wanted_link`); None on a computer.
pub async fn wanted_link() -> Option<String> {
    #[cfg(target_os = "android")]
    {
        tokio::task::spawn_blocking(android::wanted_link)
            .await
            .ok()
            .flatten()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

/// A computer's QR code for an installation the phone was opened with
/// (`android::wanted_take`); None on a computer.
pub async fn wanted_take() -> Option<String> {
    #[cfg(target_os = "android")]
    {
        tokio::task::spawn_blocking(android::wanted_take)
            .await
            .ok()
            .flatten()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

/// A server's page on our site or a player's invite the phone was opened with
/// (`android::wanted_site`), as a `fenek://` link; a server may still be a short
/// name. None on a computer.
pub async fn wanted_site() -> Option<String> {
    #[cfg(target_os = "android")]
    {
        tokio::task::spawn_blocking(android::wanted_site)
            .await
            .ok()
            .flatten()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

/// Brings the phone's game screen to the front (`android::back_to_game`), off the main
/// thread; false on a computer.
pub async fn back_to_game() -> bool {
    #[cfg(target_os = "android")]
    {
        tokio::task::spawn_blocking(android::back_to_game)
            .await
            .unwrap_or(false)
    }
    #[cfg(not(target_os = "android"))]
    {
        false
    }
}

/// The launcher's tab the phone's game screen asked for when it brought the launcher back
/// (stage 15, `android::wanted_screen`), asked once off the main thread (the
/// plugin's answer comes from Android's); None on a computer.
pub async fn wanted_screen() -> Option<&'static str> {
    #[cfg(target_os = "android")]
    {
        tokio::task::spawn_blocking(android::wanted_screen)
            .await
            .ok()
            .flatten()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}
