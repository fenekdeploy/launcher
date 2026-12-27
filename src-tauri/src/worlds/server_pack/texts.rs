//! The fixed texts of a server pack: start scripts, `server.properties`,
//! `eula.txt`, the logging configuration and the read-me.
//!
//! Scripts are fixed templates. Nothing of the installation, its mods or the
//! player reaches them: only a heap size checked against [`HEAP_MIB`], a Java
//! major version from Mojang's descriptor and file names the launcher chose
//! from [`SAFE_NAME`] characters.

use std::ops::RangeInclusive;

use crate::error::{LauncherError, LauncherResult};
use crate::worlds::properties::{self, WorldSettings};
use crate::worlds::tuple::WorldVersion;

/// The server's heap a pack may ask for, in MiB: 2 to 16 GiB.
pub const HEAP_MIB: RangeInclusive<u32> = 2048..=16384;
/// Bound for the read-me the window wrote.
pub const MAX_README_BYTES: usize = 16 * 1024;
/// Characters of a file name a script may name.
const SAFE_NAME: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._-+/";
/// The port a public server listens on, as `server.properties` names it.
pub const PORT: u16 = 25565;
/// The logging configuration every start names, beside the scripts.
pub const LOG_CONFIG: &str = "log4j2-server.xml";

/// How the server starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    /// `java <memory> <flags> -jar <jar> nogui`: Mojang's server, a Fabric or
    /// Quilt launch jar, an old Forge's launch jar.
    Jar(String),
    /// `java @user_jvm_args.txt @<unix> nogui` (Forge from 1.17, NeoForge):
    /// the installer's argument files, by their paths in the pack.
    ArgFiles { unix: String, windows: String },
}

impl Start {
    /// The Java arguments of one start, after the memory and logging flags.
    pub fn tail(&self, windows: bool) -> Vec<String> {
        match self {
            Self::Jar(jar) => vec!["-jar".to_owned(), jar.clone(), "nogui".to_owned()],
            Self::ArgFiles { unix, windows: win } => vec![
                format!("@{USER_JVM_ARGS}"),
                format!("@{}", if windows { win } else { unix }),
                "nogui".to_owned(),
            ],
        }
    }
}

/// Where a Forge-style server's own JVM options go.
pub const USER_JVM_ARGS: &str = "user_jvm_args.txt";

/// Which Java a server pack runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JavaNeed {
    pub major: u16,
    /// Only this major version: Forge before 1.17 stops on a newer Java.
    pub exact: bool,
}

/// Whether a file name may appear in a script.
pub fn script_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 240
        && name.bytes().all(|b| SAFE_NAME.contains(&b))
        && !name
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..")
}

fn check_heap(heap_mib: u32) -> LauncherResult<()> {
    if HEAP_MIB.contains(&heap_mib) {
        Ok(())
    } else {
        Err(LauncherError::invalid_input(
            "A server needs 2 to 16 GB of memory.",
        ))
    }
}

/// The JVM's memory and logging flags.
pub fn jvm_flags(heap_mib: u32) -> Vec<String> {
    vec![
        format!("-Xms{}M", heap_mib.min(1024)),
        format!("-Xmx{heap_mib}M"),
        // No lookups in messages (Log4Shell) where Log4j reads this (2.10
        // on); the configuration's filter covers the older ones.
        "-Dlog4j2.formatMsgNoLookups=true".to_owned(),
        format!("-Dlog4j.configurationFile={LOG_CONFIG}"),
    ]
}

fn checked(start: &Start, heap_mib: u32) -> LauncherResult<()> {
    check_heap(heap_mib)?;
    let fine = match start {
        Start::Jar(jar) => script_name(jar),
        Start::ArgFiles { unix, windows } => script_name(unix) && script_name(windows),
    };
    if fine {
        Ok(())
    } else {
        Err(LauncherError::internal(
            "A server pack's start file has an unexpected name.",
        ))
    }
}

/// `start.sh`, for Linux and macOS.
pub fn start_sh(start: &Start, java: JavaNeed, heap_mib: u32) -> LauncherResult<String> {
    checked(start, heap_mib)?;
    let (test, need) = if java.exact {
        ("-ne", format!("Java {}", java.major))
    } else {
        ("-lt", format!("Java {} or newer", java.major))
    };
    let flags = match start {
        Start::Jar(_) => jvm_flags(heap_mib).join(" ") + " ",
        Start::ArgFiles { .. } => String::new(),
    };
    let tail = start.tail(false).join(" ");
    Ok(format!(
        r#"#!/usr/bin/env sh
# Starts this Minecraft server. Written by the launcher from a fixed template.
# Set JAVA to the java program to use another Java than the one on PATH.
cd "$(dirname "$0")" || exit 1
JAVA="${{JAVA:-java}}"
FOUND=$("$JAVA" -version 2>&1 | sed -n 's/.* version "\([^"]*\)".*/\1/p' | head -n 1)
MAJOR=${{FOUND%%.*}}
if [ "$MAJOR" = "1" ]; then MAJOR=$(echo "$FOUND" | cut -d. -f2); fi
MAJOR=${{MAJOR%%[!0-9]*}}
case "$MAJOR" in ''|*[!0-9]*) MAJOR=0 ;; esac
if [ "$MAJOR" {test} {major} ]; then
  echo "This server needs {need}. Found: ${{FOUND:-no Java}}." >&2
  echo "Install it, or set JAVA to its java program." >&2
  exit 1
fi
exec "$JAVA" {flags}{tail}
"#,
        major = java.major,
    ))
}

/// `start.bat`, for Windows, with Windows line ends.
pub fn start_bat(start: &Start, java: JavaNeed, heap_mib: u32) -> LauncherResult<String> {
    checked(start, heap_mib)?;
    let (test, need) = if java.exact {
        ("NEQ", format!("Java {}", java.major))
    } else {
        ("LSS", format!("Java {} or newer", java.major))
    };
    let flags = match start {
        Start::Jar(_) => jvm_flags(heap_mib).join(" ") + " ",
        Start::ArgFiles { .. } => String::new(),
    };
    let tail = start.tail(true).join(" ").replace('/', "\\");
    let text = format!(
        r#"@echo off
rem Starts this Minecraft server. Written by the launcher from a fixed template.
rem Set JAVA to the java program to use another Java than the one on PATH.
setlocal
cd /d "%~dp0"
if not defined JAVA set "JAVA=java"
set "FOUND="
for /f "tokens=3" %%v in ('call "%JAVA%" -version 2^>^&1 ^| findstr /i /c:" version "') do if not defined FOUND set "FOUND=%%~v"
set "MAJOR=0"
set "MINOR=0"
for /f "tokens=1,2 delims=.-_+" %%a in ("%FOUND%") do (
  set "MAJOR=%%a"
  set "MINOR=%%b"
)
if "%MAJOR%"=="1" set "MAJOR=%MINOR%"
set /a MAJOR=%MAJOR% 2>nul
if %MAJOR% {test} {major} (
  echo This server needs {need}. Found: %FOUND%.
  echo Install it, or set JAVA to its java program.
  pause
  exit /b 1
)
"%JAVA%" {flags}{tail}
pause
"#,
        major = java.major,
    );
    Ok(text.replace('\n', "\r\n"))
}

/// `user_jvm_args.txt` of a Forge-style server: its memory and logging
/// flags, as its installer leaves the file for them.
pub fn user_jvm_args(heap_mib: u32) -> LauncherResult<String> {
    check_heap(heap_mib)?;
    let mut text = String::from(
        "# JVM options of this server, one or more per line. Written by the launcher.\n",
    );
    for flag in jvm_flags(heap_mib) {
        text.push_str(&flag);
        text.push('\n');
    }
    Ok(text)
}

/// `run.sh` and `run.bat` as a Forge-style installer leaves them, without
/// the Java check of the start scripts.
pub fn run_scripts(unix: &str, windows: &str) -> LauncherResult<(String, String)> {
    if !script_name(unix) || !script_name(windows) {
        return Err(LauncherError::internal(
            "A server pack's start file has an unexpected name.",
        ));
    }
    let sh = format!(
        "#!/usr/bin/env sh\n# Starts the server as its installer's run.sh does.\n\
         # JVM options go in {USER_JVM_ARGS}.\n\
         java @{USER_JVM_ARGS} @{unix} \"$@\"\n"
    );
    let bat = format!(
        "@echo off\nrem Starts the server as its installer's run.bat does.\n\
         rem JVM options go in {USER_JVM_ARGS}.\n\
         java @{USER_JVM_ARGS} @{} %*\npause\n",
        windows.replace('/', "\\")
    )
    .replace('\n', "\r\n");
    Ok((sh, bat))
}

/// `eula.txt`: accepted only when the player ticked it in the launcher.
pub fn eula(accepted: bool) -> String {
    if accepted {
        "# Accepted by the player in the launcher (https://aka.ms/MinecraftEULA).\neula=true\n"
            .to_owned()
    } else {
        "# Change to true to agree to the Minecraft EULA (https://aka.ms/MinecraftEULA).\neula=false\n"
            .to_owned()
    }
}

/// Longest server description written, as the game's list shows it.
const MAX_MOTD_CHARS: usize = 59;

/// `server.properties` of a public server: the license check on, the usual
/// port, no remote console or query. Who may enter is the whitelist's when
/// `whitelist`. `settings` must have passed [`WorldSettings::validate`].
pub fn server_properties(
    settings: &WorldSettings,
    version: WorldVersion,
    motd: &str,
    access: super::Access,
    modded: bool,
) -> String {
    let motd: String = motd
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_MOTD_CHARS)
        .collect();
    let motd = if motd.trim().is_empty() {
        "A Minecraft Server".to_owned()
    } else {
        motd.trim().to_owned()
    };
    let lines = properties::public(
        settings,
        version,
        &motd,
        access.online(),
        access.listed(),
        modded,
    );
    let mut text = String::from("# Written by the launcher for a server of your own.\n");
    for (key, value) in lines {
        text.push_str(key);
        text.push('=');
        text.push_str(&value);
        text.push('\n');
    }
    text
}

/// The logging configuration: console and `logs/latest.log` as Mojang's own,
/// and no `${...}` lookup in any message (Log4Shell): the filter for every
/// Log4j 2 from 1.7's 2.0-beta9, `{nolookups}` from 2.7 on.
pub const LOG4J_CONFIG: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Configuration status="WARN" packages="">
  <Appenders>
    <Console name="Console" target="SYSTEM_OUT">
      <PatternLayout pattern="[%d{HH:mm:ss}] [%t/%level]: %msg{nolookups}%n"/>
    </Console>
    <RollingRandomAccessFile name="File" fileName="logs/latest.log" filePattern="logs/%d{yyyy-MM-dd}-%i.log.gz">
      <PatternLayout pattern="[%d{HH:mm:ss}] [%t/%level]: %msg{nolookups}%n"/>
      <Policies>
        <TimeBasedTriggeringPolicy/>
        <OnStartupTriggeringPolicy/>
      </Policies>
    </RollingRandomAccessFile>
  </Appenders>
  <Loggers>
    <Root level="info">
      <filters>
        <RegexFilter regex="(?s).*\$\{[^}]*\}.*" onMatch="DENY" onMismatch="NEUTRAL"/>
      </filters>
      <AppenderRef ref="Console"/>
      <AppenderRef ref="File"/>
    </Root>
  </Loggers>
</Configuration>
"#;

/// The read-me the window wrote in the player's language: printable text
/// and line breaks only, bounded; Windows line ends. The window does not know
/// the Java the pack needs: its `{java}` becomes the major version here.
pub fn readme(text: &str, java_major: u16) -> LauncherResult<String> {
    if text.len() > MAX_README_BYTES {
        return Err(LauncherError::invalid_input("The read-me is too long."));
    }
    let clean: String = text
        .replace("\r\n", "\n")
        .chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .collect();
    Ok(clean
        .replace("{java}", &java_major.to_string())
        .replace('\n', "\r\n"))
}
