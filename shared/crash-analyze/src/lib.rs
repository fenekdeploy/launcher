//! Shared Minecraft crash analyzer, metadata extractor, and log scrubber.
//!
//! Single source of truth used by:
//! - Fenek Launcher (`src-tauri/src/launch/crash.rs`)
//! - `crashlog.dev` server (`services/logs`)
//! - Browser WASM Zero-Upload analyzer (`shared/crash-analyze-wasm`)

#![forbid(unsafe_code)]

pub mod kinds;
pub mod meta;
pub mod rules;
pub mod scrub;
pub mod server;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use kinds::{
    ANALYZER_VERSION, CLOSED_BY_PLAYER, CONSOLE_QUESTION_LIMIT, CoreDiagnosis, CrashAction,
    CrashInput, CrashKind, CrashNote, ExitInfo, RunFile, SkinsFault, closed_by_its_window,
    compute_signature, is_console_question,
};
pub use meta::{GameMeta, LogLevel, ModEntry, count_levels, game_of, level, unwrapped};
pub use rules::{
    CrashPattern, MAX_EVIDENCE, MAX_EVIDENCE_CHARS, SIGNED_KINDS, SIGNED_MOD_KINDS,
    SIGNED_NEEDS_KINDS, bundled_patterns, diagnose_text, diagnose_text_with, diagnose_with,
    driver_vendor, heap_options,
};
pub use scrub::{
    MAX_LINE_CHARS, MAX_NAME_CHARS, Refused, ScrubSummary, file_name, looks_like_log, prepare,
    prepare_with_summary, scrub_text,
};
pub use server::{ServerCause, ServerDiagnosis, diagnose_server};

/// Unified diagnosis produced by [`analyze_log`] for `crashlog.dev` and browser WASM.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnifiedDiagnosis {
    /// Canonical `snake_case` identifier (`CrashKind::as_str` or `ServerCause::as_str`).
    pub kind: String,
    /// `true` when `kind` is a dedicated-server [`ServerCause`]; `false` for [`CrashKind`].
    pub server_cause: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub details: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<String>,
    /// 1-based line numbers in the log where each evidence snippet appears.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence_lines: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suspects: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

/// Structured insights extracted from a raw or scrubbed log file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogInsights {
    pub analyzer_version: u32,
    pub lines: usize,
    pub errors: usize,
    pub warnings: usize,
    pub game: GameMeta,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnosis: Option<UnifiedDiagnosis>,
}

/// Finds 1-based line numbers in `text` corresponding to `evidence` lines.
pub fn evidence_line_numbers(text: &str, evidence: &[String]) -> Vec<u32> {
    if evidence.is_empty() {
        return Vec::new();
    }
    let needles: Vec<&str> = evidence
        .iter()
        .map(|e| e.trim().trim_end_matches('…'))
        .filter(|e| !e.is_empty())
        .collect();
    if needles.is_empty() {
        return Vec::new();
    }
    let mut found = Vec::new();
    for needle in needles {
        for (idx, line) in text.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed == needle || trimmed.contains(needle) {
                let line_no = u32::try_from(idx + 1).unwrap_or(u32::MAX);
                if !found.contains(&line_no) {
                    found.push(line_no);
                }
                break;
            }
        }
        if found.len() >= 5 {
            break;
        }
    }
    found
}

/// Runs metadata extraction, level counting, and unified client + server crash diagnosis.
pub fn analyze_log(text: &str) -> LogInsights {
    let lines = text.lines().count();
    let (errors, warnings) = count_levels(text);
    let game = game_of(text);
    let client = diagnose_text(text);
    let server = diagnose_server(text);

    let diagnosis = match (client, server) {
        (Some(c), Some(s))
            if matches!(
                c.kind,
                CrashKind::GameCrash | CrashKind::Unknown | CrashKind::ServerHang
            ) =>
        {
            Some(from_server(text, s))
        }
        (Some(c), _) => Some(from_client(text, c)),
        (None, Some(s)) => Some(from_server(text, s)),
        (None, None) => None,
    };

    LogInsights {
        analyzer_version: ANALYZER_VERSION,
        lines,
        errors,
        warnings,
        game,
        diagnosis,
    }
}

fn from_client(text: &str, d: CoreDiagnosis) -> UnifiedDiagnosis {
    let evidence_lines = evidence_line_numbers(text, &d.evidence);
    UnifiedDiagnosis {
        kind: d.kind.as_str().to_owned(),
        server_cause: false,
        details: d.details,
        evidence: d.evidence,
        evidence_lines,
        suspects: d.suspects,
        signature: (!d.signature.is_empty()).then_some(d.signature),
    }
}

fn from_server(text: &str, d: ServerDiagnosis) -> UnifiedDiagnosis {
    let evidence_lines = evidence_line_numbers(text, &d.evidence);
    let sig = format!("server:{}", d.kind.as_str());
    UnifiedDiagnosis {
        kind: d.kind.as_str().to_owned(),
        server_cause: true,
        details: d.details,
        evidence: d.evidence,
        evidence_lines,
        suspects: Vec::new(),
        signature: Some(sig),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_temporary_file_number_leaves_the_signature() {
        let one = |module: &str| {
            let details = std::collections::BTreeMap::from([
                ("modId".to_owned(), "zstd".to_owned()),
                ("module".to_owned(), module.to_owned()),
                ("library".to_owned(), "libpthread.so.0".to_owned()),
            ]);
            compute_signature(CrashKind::ModFailedToLoad, false, &details, &[])
        };
        let first = one("libzstd-jni_dh-1.5.7-1214623715671477172038.so");
        assert_eq!(first, one("libzstd-jni_dh-1.5.7-122100607405362566828.so"));
        assert_eq!(
            first,
            "mod_failed_to_load:modId=zstd,module=libzstd-jni_dh-1.5.7-#.so,library=libpthread.so.0"
        );
        // Versions and short numbers stay as they were.
        assert!(one("ig9icd64.dll").contains("module=ig9icd64.dll"));
        assert!(one("lwjgl-20250101.so").contains("module=lwjgl-#.so"));
        assert!(one("lwjgl-12345.so").contains("module=lwjgl-12345.so"));
    }

    #[test]
    fn patterns_are_read_and_compiled_once() {
        assert!(std::ptr::eq(bundled_patterns(), bundled_patterns()));
        let entry = |kind: &str, pattern: &str| CrashPattern {
            kind: kind.to_owned(),
            pattern: pattern.to_owned(),
            ..CrashPattern::default()
        };
        let entries = vec![
            entry("graphics_driver", "("),
            entry("disk_full", r"No space left on (\w+)"),
        ];
        let text = "[12:00:00] [main/ERROR]: No space left on device\n";
        for _ in 0..3 {
            let found = diagnose_text_with(text, &entries).map(|d| d.kind);
            assert_eq!(found, diagnose_text_with(text, &entries).map(|d| d.kind));
        }
        // Many distinct patterns keep the cache within its bound and still work.
        let many: Vec<CrashPattern> = (0..600)
            .map(|i| entry("disk_full", &format!("never-{i}-here")))
            .collect();
        assert_eq!(
            diagnose_text_with(text, &many).map(|d| d.kind),
            diagnose_text_with(text, &[]).map(|d| d.kind)
        );
        assert!(rules::compiled_count() <= 256);
    }

    #[test]
    fn crash_kind_as_str_matches_serde() {
        for &kind in CrashKind::ALL {
            let serialized = serde_json::to_string(&kind).expect("serialize");
            assert_eq!(serialized, format!("\"{}\"", kind.as_str()));
            assert_eq!(CrashKind::from_str_name(kind.as_str()), Some(kind));
        }
    }

    #[test]
    fn server_cause_as_str_matches_serde() {
        for &cause in ServerCause::ALL {
            let serialized = serde_json::to_string(&cause).expect("serialize");
            assert_eq!(serialized, format!("\"{}\"", cause.as_str()));
        }
    }

    #[test]
    fn analyze_fabric_missing_dependency_with_evidence_lines() {
        let log = "\
[12:00:00] [main/INFO]: Loading Minecraft 1.21.4 with Fabric Loader 0.16.10
[12:00:00] [main/INFO]: Loading 42 mods:
\t- fabric-api 0.114.0+1.21.4
\t- sodium 0.6.5
[12:00:01] [main/ERROR]: Incompatible mods found!
net.fabricmc.loader.impl.FormattedException: Some of your mods are incompatible with the game or each other!
\t- Mod 'Iris' (iris) 1.8.0 requires version 0.6.0 or later of fabric-api, which is missing!
";
        let insights = analyze_log(log);
        assert_eq!(insights.game.version.as_deref(), Some("1.21.4"));
        assert_eq!(
            insights.game.loader.as_deref(),
            Some("Fabric Loader 0.16.10")
        );
        assert_eq!(insights.game.mods, Some(42));
        assert!(insights.game.mod_list.iter().any(|m| m.id == "sodium"));
        let diag = insights.diagnosis.expect("diagnosis");
        assert_eq!(diag.kind, "missing_dependency");
        assert!(!diag.server_cause);
        assert_eq!(diag.details.get("mod").map(String::as_str), Some("Iris"));
        assert_eq!(
            diag.details.get("dependencyId").map(String::as_str),
            Some("fabric-api")
        );
        assert_eq!(diag.evidence_lines, vec![7]);
    }

    #[test]
    fn analyze_paper_server_causes() {
        let eula = "\
[10:00:00 INFO]: Starting minecraft server version 1.21.4
[10:00:01 INFO]: This server is running Paper version 1.21.4-180-main
[10:00:01 WARN]: Failed to load eula.txt
[10:00:01 INFO]: You need to agree to the EULA in order to run the server. Go to eula.txt for more info.
";
        let res = analyze_log(eula);
        assert_eq!(res.game.environment.as_deref(), Some("server"));
        assert_eq!(
            res.diagnosis.as_ref().map(|d| d.kind.as_str()),
            Some("server_eula")
        );
        assert!(res.diagnosis.as_ref().is_some_and(|d| d.server_cause));

        let port = "\
[10:00:00 INFO]: Starting Minecraft server on *:25565
[10:00:01 WARN]: **** FAILED TO BIND TO PORT!
[10:00:01 WARN]: The exception was: java.net.BindException: Address already in use
";
        let res = analyze_log(port);
        let diag = res.diagnosis.expect("port diagnosis");
        assert_eq!(diag.kind, "server_bind_port");
        assert_eq!(diag.details.get("port").map(String::as_str), Some("25565"));

        let watchdog = "\
[10:00:00 INFO]: Starting minecraft server version 1.21.4
[10:00:01 ERROR]: --- DO NOT REPORT THIS TO PAPER - THIS IS NOT A BUG OR A CRASH ---
[10:00:01 ERROR]: The server has not responded for 60 seconds! Creating thread dump
";
        let res = analyze_log(watchdog);
        let diag = res.diagnosis.expect("watchdog diagnosis");
        assert_eq!(diag.kind, "server_watchdog");
        assert_eq!(diag.details.get("seconds").map(String::as_str), Some("60"));

        let plugin_dep = "\
[10:00:01 ERROR]: Could not load 'plugins/EssentialsChat.jar' in folder 'plugins'
org.bukkit.plugin.UnknownDependencyException: Unknown/missing dependency plugins: [Essentials]. Please download and install these plugins to run 'EssentialsChat'.
";
        let res = analyze_log(plugin_dep);
        let diag = res.diagnosis.expect("plugin dep");
        assert_eq!(diag.kind, "plugin_dependency");
        assert_eq!(
            diag.details.get("dependency").map(String::as_str),
            Some("Essentials")
        );
    }

    #[test]
    fn analyze_hs_err_pid_graphics_driver() {
        let hs = "\
#
# A fatal error has been detected by the Java Runtime Environment:
#
#  EXCEPTION_ACCESS_VIOLATION (0xc0000005) at pc=0x00007ffb12345678, pid=1234, tid=5678
#
# JRE version: OpenJDK Runtime Environment (21.0.5+11) (build 21.0.5+11-LTS)
# Problematic frame:
# C  [nvoglv64.dll+0x123456]
#
Native frames: (J=compiled Java code, j=interpreted, Vv=VM code, C=native code)
C  [nvoglv64.dll+0x123456]
";
        assert!(looks_like_log(hs));
        let res = analyze_log(hs);
        let diag = res.diagnosis.expect("hs_err diagnosis");
        assert_eq!(diag.kind, "graphics_driver");
        assert_eq!(
            diag.details.get("vendor").map(String::as_str),
            Some("nvidia")
        );
        assert_eq!(
            diag.details.get("module").map(String::as_str),
            Some("nvoglv64.dll")
        );
    }

    #[test]
    fn healthy_log_has_no_diagnosis() {
        let ok = "\
[12:00:00] [main/INFO]: Loading Minecraft 1.21.4 with Fabric Loader 0.16.10
[12:00:02] [Render thread/INFO]: Environment: Environment[sessionHost=https://sessionserver.mojang.com]
[12:00:05] [Render thread/INFO]: Created: 1024x512x4 minecraft:textures/atlas/blocks.png-atlas
[12:01:00] [Render thread/INFO]: Stopping!
";
        let res = analyze_log(ok);
        assert!(res.diagnosis.is_none());
        assert_eq!(res.errors, 0);
        assert_eq!(res.warnings, 0);
    }

    #[test]
    fn scrub_counts_and_redacts_secrets() {
        let raw = "\
[12:00:00] [main/INFO]: Setting user: StevePlayer
[12:00:01] [main/INFO]: Connecting to play.secret-server.net, 25565
[12:00:02] [main/INFO]: Token --accessToken eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcdefghijk
[12:00:03] [main/INFO]: Home C:\\Users\\Alice\\AppData\\Roaming\\.minecraft
[12:00:04] [main/INFO]: Contact alice@example.com from 203.0.113.42
[12:00:05] [Render thread/INFO]: [CHAT] <StevePlayer> my password is 123
";
        let (clean, lines, summary) = prepare_with_summary(raw, 1024 * 1024).expect("valid log");
        assert_eq!(lines, 6);
        assert!(!clean.contains("StevePlayer"));
        assert!(!clean.contains("play.secret-server.net"));
        assert!(!clean.contains("eyJhbGciOiJIUzI1NiJ9"));
        assert!(!clean.contains("Alice"));
        assert!(!clean.contains("alice@example.com"));
        assert!(!clean.contains("203.0.113.42"));
        assert!(!clean.contains("my password is 123"));
        assert_eq!(summary.chat, 1);
        assert!(summary.tokens >= 1);
        assert_eq!(summary.emails, 1);
        assert_eq!(summary.ips, 1);
        assert_eq!(summary.homes, 1);
        assert_eq!(summary.nicks, 1);
        assert_eq!(summary.servers, 1);
    }

    #[test]
    fn scrub_redacts_external_urls_and_invites_while_keeping_ecosystem_hosts() {
        let raw = "\
[12:00:00] [main/INFO]: Loading Minecraft 1.21.4 with Fabric Loader 0.16.10
[12:00:01] [Render thread/INFO]: Environment[sessionHost=https://sessionserver.mojang.com]
[12:00:02] [main/INFO]: Mod homepage https://modrinth.com/mod/sodium and https://github.com/CaffeineMC/sodium/issues.
[12:00:03] [main/INFO]: Download https://cdn.modrinth.com/f.jar?token=s3cr3t&v=2
[12:00:04] [main/INFO]: Visit https://evil.example/free-nitro, http://198.51.100.4/drop.exe, and www.aпривет.рф/claim.
[12:00:05] [main/INFO]: Phish https://modrinth.com@evil.example/steal and https://modrinth.com\\@evil.example/x
[12:00:06] [main/INFO]: Join t.me/scam_group or discord.gg/fake-nitro or bit.ly/3abcXYZ!
[12:00:07] [main/INFO]: Normal package net.minecraft.client.Minecraft and file:///tmp/a.jar
[12:00:08] [main/INFO]: Line 9
[12:00:09] [main/INFO]: Line 10
[12:00:10] [main/INFO]: Line 11
[12:00:11] [main/INFO]: Line 12
[12:00:12] [main/INFO]: Line 13
[12:00:13] [main/INFO]: Line 14
[12:00:14] [main/INFO]: Line 15
[12:00:15] [main/INFO]: Line 16
[12:00:16] [main/INFO]: Line 17
[12:00:17] [main/INFO]: Line 18
[12:00:18] [main/INFO]: Line 19
[12:00:19] [main/INFO]: Line 20
[12:00:20] [main/INFO]: Line 21
[12:00:21] [main/INFO]: Line 22
[12:00:22] [main/INFO]: Line 23
[12:00:23] [main/INFO]: Line 24
[12:00:24] [main/INFO]: Line 25
[12:00:25] [main/INFO]: Line 26
[12:00:26] [main/INFO]: Line 27
[12:00:27] [main/INFO]: Line 28
[12:00:28] [main/INFO]: Line 29
[12:00:29] [main/INFO]: Line 30
[12:00:30] [main/INFO]: Line 31
[12:00:31] [main/INFO]: Line 32
[12:00:32] [main/INFO]: Line 33
";
        let (clean, _, summary) = prepare_with_summary(raw, 1024 * 1024).expect("valid log");
        // Allowlisted hosts survive, with query secrets still redacted.
        assert!(clean.contains("https://sessionserver.mojang.com"));
        assert!(clean.contains("https://modrinth.com/mod/sodium"));
        assert!(clean.contains("https://github.com/CaffeineMC/sodium/issues."));
        assert!(clean.contains("https://cdn.modrinth.com/f.jar?token=<hidden>&v=2"));
        assert!(clean.contains("net.minecraft.client.Minecraft"));

        // External scam URLs, userinfo tricks, IP URLs, and chat invites are scrubbed.
        for gone in [
            "evil.example",
            "198.51.100.4",
            "drop.exe",
            "привет",
            "t.me/scam_group",
            "discord.gg/fake-nitro",
            "bit.ly/3abcXYZ",
        ] {
            assert!(!clean.contains(gone), "{gone} stayed in:\n{clean}");
        }
        assert!(clean.contains("Visit <url>, <url>, and <url>."));
        assert!(clean.contains("Join <url> or <url> or <url>!"));
        assert_eq!(summary.urls, 8);
    }

    #[test]
    fn rejects_timestamp_stuffed_spam_and_high_density_link_dumps() {
        let fake_timestamps = "\
[12:00:00] Buy crypto now https://scam.example/1
[12:00:01] Free nitro at t.me/scammer
[12:00:02] Click here discord.gg/fake
[12:00:03] Claim bonus www.phish.example
";
        assert!(!looks_like_log(fake_timestamps));
        assert_eq!(
            prepare_with_summary(fake_timestamps, 1024 * 1024),
            Err(Refused::NotALog)
        );

        let spoofed_header_spam = "\
[12:00:00] [main/INFO]: Loading Minecraft 1.21.4 with Fabric Loader 0.16.10
[12:00:01] [main/INFO]: Free skin https://scam1.example/a
[12:00:02] [main/INFO]: Free cape https://scam2.example/b
[12:00:03] [main/INFO]: Join t.me/scam3
[12:00:04] [main/INFO]: Join discord.gg/scam4
[12:00:05] [main/INFO]: Claim bit.ly/scam5
";
        assert_eq!(
            prepare_with_summary(spoofed_header_spam, 1024 * 1024),
            Err(Refused::NotALog)
        );
    }

    #[test]
    fn a_java_that_never_started_is_a_log() {
        for log in [
            "Error opening zip file or JAR manifest missing : C:\\Data\\agent.jar\n\
             Error occurred during initialization of VM\n\
             agent library failed Agent_OnLoad: instrument",
            "Error occurred during initialization of VM\n\
             Could not reserve enough space for 8388608KB object heap",
            "Unrecognized option: -Xfoo\n\
             Error: Could not create the Java Virtual Machine.\n\
             Error: A fatal exception has occurred. Program will exit.",
        ] {
            assert!(looks_like_log(log), "{log}");
            assert!(prepare(log, 1024 * 1024).is_ok(), "{log}");
        }
        // One such line doesn't carry a page of other text.
        let essay = format!(
            "Error occurred during initialization of VM\n{}",
            "Buy cheap gold today\n".repeat(5)
        );
        assert!(!looks_like_log(&essay));
        assert!(!looks_like_log(
            "Error occurred during initialization of VM"
        ));
    }

    #[test]
    fn glsl_es100_shader_is_opengl_unsupported() {
        let log = "\
[12:00:00] [Render thread/ERROR]: Couldn't compile vertex program (vanilla, blit_screen) : 0:8: L0001: Storage qualifier not allowed in GLSL ES version 100
java.lang.RuntimeException: Could not preload blit shader
\tat net.minecraft.class_757.<init>(class_757.java:320)
";
        let res = analyze_log(log);
        let d = res.diagnosis.expect("should diagnose GLSL ES 100 failure");
        assert_eq!(d.kind, "opengl_unsupported");
    }

    #[test]
    fn an_old_games_window_without_a_pixel_format_is_opengl_unsupported() {
        // Minecraft 1.4.5 on LWJGL 2 (a player's report, 2026-12-21).
        let log = "\
LWJGL Version: 2.9.0
org.lwjgl.LWJGLException: Failed to choose pixel format
\tat org.lwjgl.opengl.WindowsPeerInfo.nChoosePixelFormat(Native Method)
\tat org.lwjgl.opengl.Display.create(Display.java:739)
\tat net.minecraft.client.Minecraft.run(SourceFile:515)
---- Minecraft Crash Report ----
Description: Failed to start game

org.lwjgl.LWJGLException: Failed to choose pixel format
";
        let d = analyze_log(log).diagnosis.expect("a window without OpenGL");
        assert_eq!(d.kind, "opengl_unsupported");
    }

    #[test]
    fn no_opengl_context_while_the_game_makes_its_device_is_opengl_unsupported() {
        let log = "\
[Render thread/ERROR] net.minecraft.client.Minecraft: Failed to create backend Vulkan
com.mojang.renderpearl.api.device.BackendCreationException: Vulkan is not supported: Installed Vulkan doesn't implement the VK_KHR_surface extension
FATAL ERROR in native method: [LWJGL] Thread[#3,Render thread,5,main]: No context is current or a function that is not available in the current context was called. The JVM will abort execution.
\tat org.lwjgl.opengl.GL30C.nglGenFramebuffers(Native Method)
\tat com.mojang.renderpearl.backend.opengl.DirectStateAccess$Emulated.createFrameBufferObject(DirectStateAccess.java:228)
\tat com.mojang.renderpearl.backend.opengl.GlDevice.<init>(GlDevice.java:160)
\tat com.mojang.renderpearl.backend.opengl.GlBackend.createDevice(GlBackend.java:73)
\tat net.minecraft.client.Minecraft.<init>(Minecraft.java:525)
";
        let d = analyze_log(log)
            .diagnosis
            .expect("a graphics card without OpenGL");
        assert_eq!(d.kind, "opengl_unsupported");
        assert_eq!(d.details.get("api").map(String::as_str), Some("vulkan"));

        // The same words from a mod's own thread, with the game's device made, are not it.
        let modded = "\
FATAL ERROR in native method: [LWJGL] Thread[#40,Worker,5,main]: No context is current or a function that is not available in the current context was called. The JVM will abort execution.
\tat org.lwjgl.opengl.GL30C.nglGenFramebuffers(Native Method)
\tat some.mod.Renderer.draw(Renderer.java:12)
";
        assert_ne!(
            analyze_log(modded).diagnosis.map(|d| d.kind),
            Some("opengl_unsupported".to_owned())
        );
    }

    #[test]
    fn a_stopped_start_screen_is_signed_by_its_renderer() {
        let log = "\
[Render thread/INFO] fuu: Created: 128x128x0 minecraft:textures/atlas/mob_effects.png-atlas

[launcher] start-screen-stop: renderer=mobileglues surfaceValid=true surfaceSize=1554x756 frames=0
[launcher] thread \"main\" state=RUNNABLE
";
        let d = analyze_log(log)
            .diagnosis
            .expect("the launcher's line is evidence");
        assert_eq!(d.kind, "unknown");
        assert_eq!(
            d.signature.as_deref(),
            Some("unknown:module=mobileglues,area=start_screen")
        );
        assert!(d.evidence.iter().any(|line| line.contains("frames=0")));
        // A renderer that is not a plain word is not taken.
        let junk = "[launcher] start-screen-stop: renderer=Mobile/Glues surfaceValid=true";
        assert!(analyze_log(junk).diagnosis.is_none());
    }

    #[test]
    fn a_java_that_cannot_read_our_helper_is_a_broken_installation() {
        let log = "\
Exception in thread \"main\" java.lang.ClassNotFoundException: to.fenek.compat.Agent
\tat java.base/jdk.internal.loader.BuiltinClassLoader.loadClass(BuiltinClassLoader.java:641)
FATAL ERROR in native method: processing of -javaagent failed, processJavaStart failed
";
        let d = analyze_log(log).diagnosis.expect("a known cause");
        assert_eq!(d.kind, "broken_installation");
        assert_eq!(d.details["file"], "to.fenek.compat.Agent");
        // A mod's own missing class is not this.
        let other = "java.lang.ClassNotFoundException: to.fenek.compat.AgentOfAMod";
        assert!(
            analyze_log(other)
                .diagnosis
                .is_none_or(|d| d.kind != "broken_installation")
        );
    }

    #[test]
    fn a_damaged_class_of_java_itself_is_a_broken_installation() {
        let log = "\
Exception in thread \"Minecraft main thread\" java.lang.ClassFormatError: Truncated class file
\tat java.lang.ClassLoader.findBootstrapClass(Native Method)
\tat java.lang.ClassLoader.findBootstrapClassOrNull(ClassLoader.java:1012)
\tat atx.<init>(SourceFile:88)
";
        let d = analyze_log(log).diagnosis.expect("a known cause");
        assert_eq!(d.kind, "broken_installation");
        assert_eq!(d.details["area"], "java_class");
        // A mod's own damaged class is not Java's.
        let other = "\
java.lang.ClassFormatError: Truncated class file
\tat java.lang.ClassLoader.defineClass1(Native Method)
";
        assert!(
            analyze_log(other)
                .diagnosis
                .is_none_or(|d| d.kind != "broken_installation")
        );
    }

    #[test]
    fn memory_lwjgl_could_not_take_is_memory_not_the_mod() {
        let report = "\
---- Minecraft Crash Report ----
Description: Mod loading error has occurred
-- MOD watermedia --
Details:
\tFailure message: WaterMedia (watermedia) has failed to load correctly
\tException message: java.lang.OutOfMemoryError
Stacktrace:
\tat org.lwjgl.system.MemoryUtil.nmemAlignedAllocChecked(MemoryUtil.java:750) ~[lwjgl.jar%2391!/:SNAPSHOT] {re:mixin}
";
        let d = analyze_log(report).diagnosis.expect("a known cause");
        assert_eq!(d.kind, "system_memory");
        let other = report.replace("OutOfMemoryError", "IllegalStateException");
        let d = analyze_log(&other).diagnosis.expect("a known cause");
        assert_eq!(d.kind, "mod_failed_to_load");
        // Forge's module before the class: more memory for the game would take the
        // computer's last (a player's 1.20.1, 2026-12-31).
        let forge = "\
[Chunk Render Task Executor #2/ERROR] ChunkBuilder: Chunk build failed
java.lang.OutOfMemoryError
\tat MC-BOOTSTRAP/org.lwjgl@3.3.1+7/org.lwjgl.system.MemoryUtil.nmemReallocChecked(MemoryUtil.java:496)
Process exited with code -805306369
";
        let d = analyze_log(forge).diagnosis.expect("a known cause");
        assert_eq!(d.kind, "system_memory");
        // The error and its frame are all there is.
        let short: Vec<&str> = forge.lines().skip(1).take(2).collect();
        let d = analyze_log(&short.join("\n"))
            .diagnosis
            .expect("a known cause");
        assert_eq!(d.kind, "system_memory");
    }

    /// Windows' own code for a window that stopped responding: not the game's memory.
    #[test]
    fn a_window_closed_as_not_responding_is_not_memory() {
        let diagnose = |loading, max_heap_mib, recommended, options: &[String]| {
            let output =
                ["[Render thread/INFO]: Created: 16x16 minecraft:textures/atlas".to_owned()];
            diagnose_with(
                &CrashInput {
                    exit: ExitInfo {
                        code: Some(-805_306_369),
                        signal: None,
                    },
                    output: &output,
                    crash_report: None,
                    jvm_error: None,
                    max_heap_mib,
                    recommended_heap_mib: recommended,
                    console_question: false,
                    loading,
                    jvm_options: options,
                    sandbox: None,
                },
                &[],
            )
            .expect("a known cause")
        };
        // Before the menu: only the player's patience was short.
        let early = diagnose(true, 4096, Some(8192), &[]);
        assert_eq!(early.kind, CrashKind::NotResponding);
        assert_eq!(early.signature, "not_responding:area=loading");
        assert!(early.actions.is_empty());
        assert!(!early.details.contains_key("suggested"));
        // Later: more memory where the installation has less than it should.
        let played = diagnose(false, 4096, Some(6144), &[]);
        assert_eq!(played.kind, CrashKind::NotResponding);
        assert!(!played.details.contains_key("area"));
        assert_eq!(played.details["suggested"], "6144");
        assert_eq!(played.actions, [CrashAction::MemorySettings]);
        let enough = diagnose(false, 6144, Some(6144), &[]);
        assert!(!enough.details.contains_key("suggested"));
        assert!(enough.actions.is_empty());
        // The player's own Java options hold the memory: it is changed there.
        let own = diagnose(false, 4096, Some(6144), &["-Xmx3G".to_owned()]);
        assert_eq!(own.details["memory"], "3072");
        assert_eq!(own.actions, [CrashAction::JavaSettings]);
        let large = diagnose(false, 4096, Some(6144), &["-Xmx8G".to_owned()]);
        assert!(large.actions.is_empty());
        // A log given to read says the same, without the numbers it does not know.
        let log = analyze_log("[main/INFO]: Hello\nProcess exited with code -805306369\n");
        let d = log.diagnosis.expect("a known cause");
        assert_eq!(d.kind, "not_responding");
        assert!(!d.details.contains_key("memory"));
    }

    #[test]
    fn a_library_a_mod_goes_on_without_is_not_the_cause() {
        let line = "java.lang.UnsatisfiedLinkError: /data/data/to.fenek.launcher/cache/libtmp1libjunixsocket-native-2.6.2.so: dlopen failed: library \"libc.so.6\" not found: needed by it";
        let alone = analyze_log(line).diagnosis.expect("a known cause");
        assert_eq!(alone.kind, "mod_failed_to_load");
        let suppressed = format!("\tSuppressed: {line}\n[Render thread/INFO] the game goes on\n");
        assert!(
            analyze_log(&suppressed)
                .diagnosis
                .is_none_or(|d| d.kind != "mod_failed_to_load")
        );
    }

    #[test]
    fn a_second_game_host_has_its_own_signature() {
        let log = "\
[Render thread/INFO] fuu: Created: 128x128x0 minecraft:textures/atlas/mob_effects.png-atlas
host: a second copy of the game host
glfw: window 0 at change 0, 0 0

[launcher] start-screen-stop: renderer=mobileglues surfaceValid=true surfaceSize=1554x756 frames=0
";
        let d = analyze_log(log)
            .diagnosis
            .expect("the host's line is evidence");
        assert_eq!(d.kind, "unknown");
        assert_eq!(
            d.signature.as_deref(),
            Some("unknown:module=gamehost,area=second_host")
        );
        assert!(d.evidence.iter().any(|line| line.contains("second copy")));
        // Only the host's own whole line counts.
        let quoted = "[Render thread/INFO] chat: host: a second copy of the game host!";
        assert!(analyze_log(quoted).diagnosis.is_none());
    }

    #[test]
    fn mixin_mod_strips_arrow_annotation() {
        let log = "\
[12:00:00] [main/ERROR]: org.spongepowered.asm.mixin.transformer.throwables.MixinTransformerError: An unexpected critical error was encountered
Caused by: org.spongepowered.asm.mixin.injection.throwables.InvalidInjectionException: Critical injection failure in net/minecraft/class_123 from mod wthit->@Accessor[FIELD_GETTER]
";
        let res = analyze_log(log);
        let d = res.diagnosis.expect("should diagnose mixin_failed");
        assert_eq!(d.kind, "mixin_failed");
        assert_eq!(d.details.get("modId").map(String::as_str), Some("wthit"));
    }

    #[test]
    fn unreadable_mixin_config_names_its_mod() {
        // A mod made for another game version: its mixin config cannot be read.
        let log = "\
[12:00:00] [main/INFO]: Mixin config othermod.mixins.json from jar loaded
[12:00:01] [main/ERROR]: org.spongepowered.asm.mixin.transformer.throwables.MixinInitialisationError: Error initialising mixin config somemod.mixins.json
Caused by: java.lang.IllegalArgumentException: The specified resource 'somemod.mixins.json' was invalid or could not be read
";
        let d = analyze_log(log)
            .diagnosis
            .expect("should diagnose mixin_failed");
        assert_eq!(d.kind, "mixin_failed");
        assert_eq!(d.details.get("modId").map(String::as_str), Some("somemod"));
    }

    #[test]
    fn a_mixin_config_in_parts_names_its_mod() {
        for (config, mod_id) in [
            ("somemod.client.mixins.json", "somemod"),
            ("mixins.somemod.compat.json", "somemod"),
            ("mixins.somemod.mixins.json", "somemod"),
            ("com.example.somemod.mixins.json", "somemod"),
            ("fenekskins.guard.mixins.json", "fenekskins"),
        ] {
            let d = analyze_log(&format!(
                "[12:00:01] [main/ERROR]: org.spongepowered.asm.mixin.transformer.throwables.MixinInitialisationError: Error initialising mixin config {config}\n"
            ))
            .diagnosis
            .expect("should diagnose mixin_failed");
            assert_eq!(d.details.get("modId").map(String::as_str), Some(mod_id));
        }
    }

    #[test]
    fn optifine_reflector_notes_are_no_conflict() {
        let log = "\
[12:00:00] [main/INFO] net.optifine.Log: [OptiFine] (Reflector) Class not present: net.neoforged.neoforge.common.NeoForge
[12:00:01] [Render thread/WARN] net.optifine.Config: [OptiFine] (Reflector) java.lang.ClassNotFoundException: sun.misc.SharedSecrets
";
        let kind = analyze_log(log).diagnosis.map(|d| d.kind);
        assert_ne!(kind.as_deref(), Some("optifine_conflict"));
    }
}
