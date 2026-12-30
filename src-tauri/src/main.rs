// Prevents an additional console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Debug builds can act as the harmless lifecycle test child (P03 harness).
    #[cfg(debug_assertions)]
    {
        let args: Vec<String> = std::env::args().collect();
        if let Some(code) = launcher_lib::lifecycle::harness::child_main(&args) {
            std::process::exit(code);
        }
    }
    // The Windows uninstaller's call before it removes the program.
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = launcher_lib::leave::from_command_line(&args) {
        std::process::exit(code);
    }
    // Its call for the logs the player may send with the removal.
    if let Some(code) = launcher_lib::reports::uninstall::from_command_line(&args) {
        std::process::exit(code);
    }
    // Its look at what the launcher knows, before it asks what happened.
    if let Some(code) = launcher_lib::uninstall_help::from_command_line(&args) {
        std::process::exit(code);
    }
    // Its question to Fenek about what went wrong.
    if let Some(code) = launcher_lib::uninstall_ask::from_command_line(&args) {
        std::process::exit(code);
    }
    // A game started as its sandbox account, and the administrator's run that makes or
    // removes those accounts (Windows).
    if let Some(code) = launcher_lib::sandbox::from_command_line(&args) {
        std::process::exit(code);
    }
    // Linux: WebKitGTK settings that must be set before GTK starts.
    launcher_lib::webkit_env::prepare();
    launcher_lib::run();
}
