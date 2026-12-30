//! Java launcher argument files (`java @file`) for long, non-secret JVM
//! arguments.
//!
//! Every argument is written on its own line inside double quotes; within quotes
//! the Java launcher treats `\` as an escape, so `\` and `"` are escaped. Quoting
//! also neutralizes `#` comment markers and whitespace. Argument files are read in
//! the platform's native encoding; on Windows that is the ANSI code page, so
//! non-ASCII content is refused there with `UNSUPPORTED_PATH_ENCODING` instead of
//! being silently corrupted. Tokens are never written to an argument file.
//!
//! The main class and game arguments, the access token among them, never go
//! on the command line, which other users of the computer can read: Java
//! starts our small entry class (`entry/Main.java`, built for Java 8 by
//! `scripts/build-launch-entry.sh`) from the boot class path, and it reads
//! them from standard input.

use std::path::Path;
use std::process::Command;

use super::compile::CompiledLaunch;
use crate::error::{ErrorCode, LauncherError, LauncherResult};

/// Windows `CreateProcess` accepts at most 32,767 UTF-16 units; leave headroom.
pub const MAX_DIRECT_COMMAND_CHARS: usize = 30_000;

/// The entry class (`entry/Main.java`, compiled for Java 8).
pub const ENTRY_CLASS: &[u8] = include_bytes!("entry/Main.class");
pub const ENTRY_MAIN: &str = "launcher.entry.Main";
/// After a crash macOS asks at Java's next start whether to open its windows again, and
/// a game on LWJGL 2 opens nothing until that is answered. AppKit takes this answer from
/// the process's own arguments.
const MAC_NO_RESTORE: [&str; 2] = ["-ApplePersistenceIgnoreState", "YES"];

/// Main classes in a named module on the module path whose package that module
/// does not export, with the `module/package` to export to the entry class. The
/// `java` launcher calls `main` without an access check, the entry class calls it
/// by reflection, which Java checks: Forge 1.17 and 1.18 (their BootstrapLauncher)
/// ended at once without it.
const MODULE_MAINS: &[(&str, &str)] = &[(
    "cpw.mods.bootstraplauncher.BootstrapLauncher",
    "cpw.mods.bootstraplauncher/cpw.mods.bootstraplauncher",
)];

/// The `--add-exports` the entry class needs to call this launch's main class, if any.
fn entry_exports(launch: &CompiledLaunch) -> Option<String> {
    let module_path = launch
        .jvm_args
        .iter()
        .any(|a| a == "-p" || a == "--module-path" || a.starts_with("--module-path="));
    MODULE_MAINS
        .iter()
        .find(|(main, _)| module_path && launch.main_class == *main)
        .map(|(_, export)| format!("--add-exports={export}=ALL-UNNAMED"))
}

/// What the entry class reads: the main class and each game argument, each
/// ended by NUL.
pub fn entry_input(launch: &CompiledLaunch) -> LauncherResult<Vec<u8>> {
    let mut out = Vec::new();
    for part in std::iter::once(&launch.main_class).chain(launch.game_args.iter()) {
        if part.contains('\0') {
            return Err(LauncherError::new(
                ErrorCode::UnsupportedPathEncoding,
                "A launch argument is invalid.",
            ));
        }
        out.extend_from_slice(part.as_bytes());
        out.push(0);
    }
    Ok(out)
}

pub fn quote(arg: &str) -> String {
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    for c in arg.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// Encodes arguments for an argfile. `ascii_only` is required where the native
/// encoding cannot be relied on (Windows).
pub fn encode(args: &[String], ascii_only: bool) -> LauncherResult<Vec<u8>> {
    let mut text = String::new();
    for arg in args {
        if ascii_only && !arg.is_ascii() {
            return Err(LauncherError::new(
                ErrorCode::UnsupportedPathEncoding,
                "A game path contains characters that Java on this system cannot read from an \
                 argument file. Move the launcher data to a folder whose path uses only Latin \
                 characters.",
            ));
        }
        if arg.contains('\0') {
            return Err(LauncherError::new(
                ErrorCode::UnsupportedPathEncoding,
                "A launch argument is invalid.",
            ));
        }
        text.push_str(&quote(arg));
        text.push('\n');
    }
    Ok(text.into_bytes())
}

fn direct_length(java: &Path, jvm_args: &[String]) -> usize {
    let java_len = java.as_os_str().len() + 3;
    java_len
        + jvm_args
            .iter()
            .chain(std::iter::once(&ENTRY_MAIN.to_owned()))
            .map(|a| a.chars().count() + 3)
            .sum::<usize>()
}

/// Builds the process command and what goes to its standard input. The entry
/// class is written under `entry_dir`. JVM arguments go to `argfile` when
/// forced or when the direct command would be too long for Windows; the main
/// class and game arguments (including the token) always go to standard
/// input.
pub fn build_command(
    java: &Path,
    launch: &CompiledLaunch,
    (argfile, entry_dir): (&Path, &Path),
    force_argfile: bool,
) -> LauncherResult<(Command, bool, Vec<u8>)> {
    let input = entry_input(launch)?;
    let entry = entry_dir.to_str().ok_or_else(|| {
        LauncherError::new(
            ErrorCode::UnsupportedPathEncoding,
            "The run folder path isn’t valid.",
        )
    })?;
    let class_dir = entry_dir.join("launcher").join("entry");
    std::fs::create_dir_all(&class_dir)
        .map_err(|e| LauncherError::from_io(&e, "Preparing the launch"))?;
    write_private(&class_dir.join("Main.class"), ENTRY_CLASS)?;
    let mut jvm_args = launch.jvm_args.clone();
    jvm_args.push(format!("-Xbootclasspath/a:{entry}"));
    jvm_args.extend(entry_exports(launch));
    let mut command = crate::runtime::probe::sanitized_command(java);
    command.current_dir(&launch.working_dir);
    let use_argfile = force_argfile
        || (cfg!(windows) && direct_length(java, &jvm_args) > MAX_DIRECT_COMMAND_CHARS);
    if use_argfile {
        let bytes = encode(&jvm_args, cfg!(windows))?;
        write_private(argfile, &bytes)?;
        let path = argfile.to_str().ok_or_else(|| {
            LauncherError::new(
                ErrorCode::UnsupportedPathEncoding,
                "The run folder path isn’t valid.",
            )
        })?;
        command.arg(format!("@{path}"));
    } else {
        command.args(&jvm_args);
    }
    command.arg(ENTRY_MAIN);
    // The entry class reads no arguments: these are macOS's own.
    if cfg!(target_os = "macos") {
        command.args(MAC_NO_RESTORE);
    }
    Ok((command, use_argfile, input))
}

fn write_private(path: &Path, bytes: &[u8]) -> LauncherResult<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|e| LauncherError::from_io(&e, "Preparing the launch"))?;
    file.write_all(bytes)
        .map_err(|e| LauncherError::from_io(&e, "Preparing the launch"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entry_class_runs_on_java_8() {
        // A class file: magic, minor, then major 52 (Java 8).
        assert_eq!(ENTRY_CLASS[..4], [0xCA, 0xFE, 0xBA, 0xBE]);
        assert_eq!(ENTRY_CLASS[6..8], [0, 52]);
    }

    #[test]
    fn a_main_class_in_a_closed_module_is_exported_to_the_entry_class() {
        let launch = |jvm: &[&str], main: &str| {
            CompiledLaunch::for_test(
                std::path::PathBuf::from("/g"),
                jvm.iter().map(|s| (*s).to_owned()).collect(),
                main.to_owned(),
                Vec::new(),
            )
        };
        let forge = "cpw.mods.bootstraplauncher.BootstrapLauncher";
        let exports =
            "--add-exports=cpw.mods.bootstraplauncher/cpw.mods.bootstraplauncher=ALL-UNNAMED";
        for jvm in [
            &["-p", "/l/a.jar", "--add-modules", "ALL-MODULE-PATH"][..],
            &["--module-path", "/l/a.jar"][..],
            &["--module-path=/l/a.jar"][..],
        ] {
            assert_eq!(entry_exports(&launch(jvm, forge)).as_deref(), Some(exports));
        }
        // No module path: nothing to export to; another main class: nothing at all.
        assert_eq!(entry_exports(&launch(&["-cp", "/l/a.jar"], forge)), None);
        assert_eq!(
            entry_exports(&launch(
                &["-p", "/l/a.jar"],
                "net.minecraft.client.main.Main"
            )),
            None
        );
    }

    #[test]
    fn quoting_escapes_what_the_java_launcher_interprets() {
        assert_eq!(quote(r"C:\Users\A B\x.jar"), r#""C:\\Users\\A B\\x.jar""#);
        assert_eq!(quote(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(quote("#not-a-comment"), "\"#not-a-comment\"");
        assert_eq!(quote("@literal"), "\"@literal\"");
        assert_eq!(quote("a\tb"), "\"a\\tb\"");
    }

    #[test]
    fn an_agent_path_with_spaces_stays_one_argument() {
        // Fenek Skins' agent in a Windows profile folder with a space.
        let agent = r"-javaagent:C:\Users\A B\AppData\Roaming\launcher\shared\fenekskins\fenekskins-agent-26.3-0.1.0.jar";
        let bytes = encode(&[agent.to_owned(), "-Xmx2G".to_owned()], true).unwrap();
        assert_eq!(
            String::from_utf8(bytes).unwrap(),
            concat!(
                r#""-javaagent:C:\\Users\\A B\\AppData\\Roaming\\launcher\\shared\\fenekskins\\fenekskins-agent-26.3-0.1.0.jar""#,
                "\n",
                r#""-Xmx2G""#,
                "\n"
            )
        );
        assert_eq!(
            quote("-javaagent:/home/A B/.local/share/launcher/x.jar"),
            r#""-javaagent:/home/A B/.local/share/launcher/x.jar""#
        );
    }

    #[test]
    fn non_ascii_is_refused_only_where_required() {
        let args = vec!["-Dp=/home/Jürgen/игры".to_owned()];
        assert_eq!(
            encode(&args, true).unwrap_err().code,
            ErrorCode::UnsupportedPathEncoding
        );
        let bytes = encode(&args, false).unwrap();
        assert_eq!(
            String::from_utf8(bytes).unwrap(),
            "\"-Dp=/home/Jürgen/игры\"\n"
        );
        assert!(encode(&["a\0b".to_owned()], false).is_err());
    }
}
