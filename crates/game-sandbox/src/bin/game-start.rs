//! The starter on its own, for the Game test's harness, which is not the launcher's
//! program: the launcher itself starts games through its own
//! program with the same arguments, and makes the accounts the same way.

fn main() {
    #[cfg(windows)]
    {
        let argv: Vec<std::ffi::OsString> = std::env::args_os().collect();
        let code = game_sandbox::windows::start_main(&argv)
            .or_else(|| game_sandbox::windows::low_main(&argv))
            .or_else(|| game_sandbox::windows::accounts_main(&argv))
            .unwrap_or(2);
        std::process::exit(code);
    }
}
