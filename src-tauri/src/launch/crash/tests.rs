use super::*;

/// The run's output as the launcher keeps it: one entry per line.
fn output(text: &str) -> Vec<String> {
    text.lines().map(str::to_owned).collect()
}

fn failed(code: i32) -> ExitInfo {
    ExitInfo {
        code: Some(code),
        signal: None,
    }
}

fn input<'a>(exit: ExitInfo, lines: &'a [String]) -> CrashInput<'a> {
    CrashInput {
        exit,
        output: lines,
        crash_report: None,
        jvm_error: None,
        max_heap_mib: 4096,
        recommended_heap_mib: None,
        console_question: false,
        loading: false,
        jvm_options: &[],
        sandbox: None,
    }
}

fn run(code: i32, text: &str) -> CrashDiagnosis {
    let lines = output(text);
    diagnose(&input(failed(code), &lines)).expect("diagnosis")
}

fn detail<'a>(d: &'a CrashDiagnosis, key: &str) -> &'a str {
    d.details.get(key).map_or("", String::as_str)
}

// ------------------------------------------------- reproduced crashes ----

#[test]
fn unknown_jvm_option() {
    let d = run(1, include_str!("fixtures/jvm-option.log"));
    assert_eq!(d.kind, CrashKind::JvmOption);
    assert_eq!(detail(&d, "option"), "NoSuchFlagForTest");
    assert_eq!(detail(&d, "exitCode"), "1");
}

#[test]
fn experimental_jvm_option_without_unlock() {
    let d = run(
        2,
        "Error: VM option 'G1NewSizePercent' is experimental and must be enabled via -XX:+UnlockExperimentalVMOptions.\n\
         Error: The unlock option must precede 'G1NewSizePercent'.",
    );
    assert_eq!(d.kind, CrashKind::JvmOption);
    assert_eq!(detail(&d, "option"), "G1NewSizePercent");
    assert_eq!(detail(&d, "exitCode"), "2");
}

#[test]
fn labymods_guard_says_why_it_stopped_the_game() {
    let d = run(
        75,
        "[launcher-labymod] stopped: asset old-build.jar\n\
         java.lang.OutOfMemoryError: Java heap space",
    );
    assert_eq!(d.kind, CrashKind::BrokenInstallation);
    assert_eq!(detail(&d, "area"), "labymod_guard");
    assert_eq!(d.signature, "broken_installation:area=labymod_guard");
}

#[test]
fn without_a_report_what_ended_the_game_comes_before_a_caught_config_error() {
    let caught = "[12:00:00] [main/WARN]: Failed to load config file sodium.json\n\
                  com.google.gson.stream.MalformedJsonException: config\n";
    let d = run(
        1,
        &format!("{caught}java.lang.OutOfMemoryError: Java heap space"),
    );
    assert_eq!(d.kind, CrashKind::OutOfMemory);
    assert_eq!(run(1, caught).kind, CrashKind::CorruptConfig);
}

#[test]
fn a_module_the_loader_needs_is_missing() {
    // Forge 1.20.1 on a phone's Java 17 before 1.2.1: LWJGL's jar named a module
    // description only Java 25 reads, so its module was never there.
    let d = run(
        1,
        "Exception in thread \"main\" java.lang.module.FindException: Module org.lwjgl not found, required by org.lwjgl.vulkan\n\
         \tat java.base/java.lang.module.Resolver.findFail(Resolver.java:893)\n\
         \tat cpw.mods.bootstraplauncher@1.1.2/cpw.mods.bootstraplauncher.BootstrapLauncher.main(BootstrapLauncher.java:129)",
    );
    assert_eq!(d.kind, CrashKind::BrokenInstallation);
    assert_eq!(detail(&d, "module"), "org.lwjgl");
    assert!(
        d.signature.starts_with("broken_installation:"),
        "{}",
        d.signature
    );
    assert!(d.signature.contains("org.lwjgl"), "{}", d.signature);
    assert_eq!(d.actions, vec![CrashAction::Repair]);
}

#[test]
fn a_library_inside_a_mod_lacks_its_own() {
    // Forge 1.20.1 with a mod that carries `kotlin-stdlib-jdk7` alone, as the game wrote
    // it: a repair changes nothing, the mod is at fault.
    let d = run(
        1,
        "Exception in thread \"main\" java.lang.module.FindException: Module kotlin.stdlib not found, required by kotlin.stdlib.jdk7\n\
         \tat java.base/java.lang.module.Resolver.findFail(Resolver.java:893)\n\
         \tat java.base/java.lang.module.Configuration.resolveAndBind(Configuration.java:492)\n\
         \tat MC-BOOTSTRAP/cpw.mods.modlauncher@10.0.9/cpw.mods.modlauncher.ModuleLayerHandler.buildLayer(ModuleLayerHandler.java:75)\n\
         \tat MC-BOOTSTRAP/cpw.mods.modlauncher@10.0.9/cpw.mods.modlauncher.Launcher.main(Launcher.java:78)\n\
         \tat cpw.mods.bootstraplauncher@1.1.2/cpw.mods.bootstraplauncher.BootstrapLauncher.main(BootstrapLauncher.java:141)",
    );
    assert_eq!(d.kind, CrashKind::ModFailedToLoad);
    assert_eq!(detail(&d, "module"), "kotlin.stdlib");
    assert_eq!(detail(&d, "requiredBy"), "kotlin.stdlib.jdk7");
    assert_eq!(d.actions, vec![CrashAction::OpenMods]);
}

#[test]
fn android_glibc_mod_native_library_failure() {
    let d = run(
        1,
        "Caused by: java.lang.UnsatisfiedLinkError: /data/data/to.fenek.launcher/instances/x/game/.sable/natives/sable_rapier_aarch64_linux.so: dlopen failed: library \"libm.so.6\" not found: needed by /data/data/to.fenek.launcher/instances/x/game/.sable/natives/sable_rapier_aarch64_linux.so in namespace clns-9",
    );
    assert_eq!(d.kind, CrashKind::ModFailedToLoad);
    assert_eq!(detail(&d, "area"), "android_native");
    assert_eq!(detail(&d, "modId"), "sable");
    assert_eq!(detail(&d, "module"), "sable_rapier_aarch64_linux.so");
    assert_eq!(detail(&d, "library"), "libm.so.6");
    assert_eq!(
        d.signature,
        "mod_failed_to_load:modId=sable,module=sable_rapier_aarch64_linux.so,library=libm.so.6,area=android_native"
    );
}

#[test]
fn java_too_old_names_both_versions() {
    let d = run(1, include_str!("fixtures/java-too-old.log"));
    assert_eq!(d.kind, CrashKind::JavaTooOld);
    assert_eq!(detail(&d, "required"), "21");
    assert_eq!(detail(&d, "found"), "8");
}

#[test]
fn fabric_dependency_at_wrong_version() {
    let d = run(1, include_str!("fixtures/fabric-wrong-dependency.log"));
    assert_eq!(d.kind, CrashKind::WrongDependencyVersion);
    // 22 mods want a newer Fabric API; the first one stands for them.
    assert_eq!(detail(&d, "mod"), "Accessories");
    assert_eq!(detail(&d, "count"), "22");
    assert_eq!(detail(&d, "dependency"), "Fabric API");
    assert_eq!(detail(&d, "dependencyId"), "fabric-api");
    assert_eq!(detail(&d, "required"), "0.92.0 or later");
    assert_eq!(detail(&d, "found"), "0.83.0+1.20.1");
    assert_eq!(
        d.actions,
        vec![CrashAction::UpdateMod, CrashAction::OpenMods]
    );
    assert_eq!(d.evidence.len(), MAX_EVIDENCE);
}

#[test]
fn fabric_missing_dependency_named_by_id() {
    // Reproduced: GeckoLib for 1.20.1 without Fabric API; Fabric's error window
    // closed with Exit.
    let d = run(1, include_str!("fixtures/fabric-missing-dependency.log"));
    assert_eq!(d.kind, CrashKind::MissingDependency);
    assert_eq!(detail(&d, "mod"), "GeckoLib 4");
    assert_eq!(detail(&d, "dependency"), "fabric-api");
    assert_eq!(detail(&d, "required"), "0.92.0+1.20.1 or later");
    assert!(!d.details.contains_key("found"));
    assert_eq!(
        d.actions,
        vec![CrashAction::UpdateMod, CrashAction::OpenMods]
    );
}

#[test]
fn quilt_missing_dependency() {
    // Reproduced: Sodium Extra without Sodium on Quilt 0.30.1.
    let d = run(1, include_str!("fixtures/quilt-missing-dependency.log"));
    assert_eq!(d.kind, CrashKind::MissingDependency);
    assert_eq!(detail(&d, "mod"), "Sodium Extra");
    assert_eq!(detail(&d, "dependency"), "sodium");
    assert_eq!(detail(&d, "required"), "[0.8.13+mc1.21.1, ∞)");
    assert_eq!(
        d.actions,
        vec![CrashAction::UpdateMod, CrashAction::OpenMods]
    );
}

#[test]
fn quilt_cause_from_its_report_when_its_window_failed() {
    // Reproduced: Quilt could not open its error window; the output names only
    // the report, which holds the cause.
    let lines = output(include_str!("fixtures/quilt-error-window-failed.log"));
    let d = diagnose(&CrashInput {
        crash_report: Some(RunFile {
            name: "crash-2026-10-18_13.39.43.7208-quilt_loader.txt",
            text: include_str!("fixtures/quilt-missing-dependency-crash-report.txt"),
        }),
        ..input(failed(1), &lines)
    })
    .expect("diagnosis");
    assert_eq!(d.kind, CrashKind::MissingDependency);
    assert_eq!(detail(&d, "mod"), "Sodium Extra");
    assert_eq!(detail(&d, "dependency"), "sodium");
}

#[test]
fn a_world_file_cut_short_is_no_broken_mod() {
    for description in ["Loading NBT data", "Exception reading chunk NBT"] {
        let d = report(&format!(
            "---- Minecraft Crash Report ----\nDescription: {description}\n\n\
             java.io.EOFException: Unexpected end of ZLIB input stream\n\
             \tat java.util.zip.InflaterInputStream.fill(InflaterInputStream.java:240)\n\
             \tat net.minecraft.nbt.NbtIo.read(NbtIo.java:1)\n",
        ));
        assert_eq!(d.kind, CrashKind::WorldLoadFailed, "{description}");
    }
    // The same words while mods load still name the broken file.
    let d = report(
        "---- Minecraft Crash Report ----\nDescription: Mod loading error has occurred\n\n\
         java.util.zip.ZipException: zip END header not found: mods/broken-1.0.jar\n",
    );
    assert_eq!(d.kind, CrashKind::CorruptModFile);
}

#[test]
fn an_old_forge_names_the_jar_it_could_not_read() {
    let lines = output(
        "java.util.zip.ZipException: invalid LOC header (bad signature)\n\
         \tat java.util.zip.ZipFile.read(Native Method)\n\
         [Client thread/ERROR] FML: There was a problem reading the entry kotlin/A.class in the jar /data/instances/1/game/mods/Forgelin-1.8.4.jar - probably a corrupt zip",
    );
    let d = diagnose(&input(failed(255), &lines)).expect("diagnosis");
    assert_eq!(d.kind, CrashKind::CorruptModFile);
    assert_eq!(detail(&d, "file"), "Forgelin-1.8.4.jar");
    assert_eq!(detail(&d, "place"), "mods");
}

#[test]
fn an_old_forge_is_not_believed_about_jars_for_a_newer_java() {
    // Forge 1.7.10 on a phone's LWJGL with a cut mod (2027-01-01): its own words on the cut
    // one name it, and the lines on LWJGL come first or after.
    let lwjgl = "[Client thread/ERROR] [FML]: There was a problem reading the entry META-INF/versions/11/module-info.class in the jar /data/engine/lwjgl-egl.jar - probably a corrupt zip";
    let cut = "[main/ERROR] [FML]: Unable to read the jar file cut-1.0.jar - ignoring\n\
         java.util.zip.ZipException: error in opening zip file\n\
         \tat java.util.zip.ZipFile.open(Native Method)";
    for text in [format!("{cut}\n{lwjgl}"), format!("{lwjgl}\n{cut}")] {
        let d = diagnose(&input(failed(1), &output(&text))).expect("diagnosis");
        assert_eq!(d.kind, CrashKind::CorruptModFile);
        assert_eq!(detail(&d, "file"), "cut-1.0.jar");
        assert_eq!(detail(&d, "place"), "mods");
        assert_eq!(d.actions, [CrashAction::OpenMods]);
    }
    let d = diagnose(&input(failed(1), &output(lwjgl))).expect("diagnosis");
    assert_eq!(d.kind, CrashKind::Unknown);
}

#[test]
fn a_mod_of_another_game_version_is_named_by_fabric() {
    let lines = output(
        "Exception in thread \"main\" java.lang.RuntimeException: Failed to read classTweaker file from mod entity_model_features\n\
         \tat net.fabricmc.loader.impl.FabricLoaderImpl.loadClassTweakers(FabricLoaderImpl.java:543)\n\
         Caused by: net.fabricmc.loader.impl.lib.classtweaker.reader.ClassTweakerFormatException: line 1: Namespace (intermediary) does not match current runtime namespace (official)",
    );
    let d = diagnose(&input(failed(1), &lines)).expect("diagnosis");
    assert_eq!(d.kind, CrashKind::ModFailedToLoad);
    assert_eq!(detail(&d, "modId"), "entity_model_features");
}

#[test]
fn a_mod_that_needs_the_context_of_a_newer_forge() {
    let log = |frame: &str| {
        output(&format!(
            "[modloading-worker-0/ERROR] net.minecraftforge.fml.javafmlmod.FMLModContainer: Failed to create mod instance. ModID: sonic, class net.example.SonicMod\n\
             java.lang.NoSuchMethodException: net.example.SonicMod.<init>()\n\
             \tat java.base/java.lang.Class.getConstructor0(Class.java:3587)\n\
             \tat {frame}\n\
             \tFailure message: Sonic Craft (sonic) has failed to load correctly",
        ))
    };
    for frame in [
        "LAYER PLUGIN/javafmllanguage@1.20.1-47.3.0/net.minecraftforge.fml.javafmlmod.FMLModContainer.constructMod(FMLModContainer.java:70)",
        "net.minecraftforge.fml.javafmlmod.FMLModContainer.constructMod(FMLModContainer.java:70) ~[javafmllanguage-1.20.1-47.3.0.jar%23283!/:?] {}",
    ] {
        let d = diagnose(&input(failed(1), &log(frame))).expect("diagnosis");
        assert_eq!(d.kind, CrashKind::LoaderTooOld);
        assert_eq!(detail(&d, "mod"), "Sonic Craft");
        assert_eq!(detail(&d, "found"), "47.3.0");
        assert_eq!(detail(&d, "required"), "47.3.10+");
        assert!(d.actions.contains(&CrashAction::LoaderSettings));
    }
    // A Forge that passes the context: the mod's own fault.
    for version in ["47.3.10", "47.4.0"] {
        let frame = format!(
            "LAYER PLUGIN/javafmllanguage@1.20.1-{version}/net.minecraftforge.fml.javafmlmod.FMLModContainer.constructMod(FMLModContainer.java:70)"
        );
        let d = diagnose(&input(failed(1), &log(&frame))).expect("diagnosis");
        assert_eq!(d.kind, CrashKind::ModFailedToLoad, "{version}");
    }
}

#[test]
fn a_failure_in_the_games_vulkan_code_is_the_graphics() {
    let text = |frame: &str| {
        format!(
            "---- Minecraft Crash Report ----\nDescription: Render Frame\n\n\
             java.lang.IllegalStateException: Failed to allocate descriptor set from new pool\n\
             \tat {frame}\n\
             \tat com.mojang.renderpearl.backend.vulkan.VulkanRenderPass.draw(VulkanRenderPass.java:209)\n\
             \tat net.minecraft.client.renderer.LevelRenderer.render(LevelRenderer.java:1)\n",
        )
    };
    let d = report(&text(
        "com.mojang.renderpearl.backend.vulkan.VulkanCommandEncoder.allocateDescriptorSet(VulkanCommandEncoder.java:253)",
    ));
    assert_eq!(d.kind, CrashKind::GraphicsDriver);
    assert_eq!(detail(&d, "backend"), "vulkan");
    let phone = on_phone(Some(d), None, 1024, None).expect("diagnosis");
    assert_eq!(phone.kind, CrashKind::PhoneGraphics);
    assert_eq!(detail(&phone, "backend"), "vulkan");
    // A mod's code that failed inside a draw is not Vulkan's.
    let d = report(&text("com.example.Mod.draw(Mod.java:10)"));
    assert_eq!(d.kind, CrashKind::GameCrash);
}

/// 26.4.1 loads its files anew when the card's memory runs out, and ends at the first
/// picture it then lacks: the report's own exception names neither Vulkan nor the memory.
#[test]
fn pictures_lost_to_a_full_graphics_card_are_the_graphics() {
    let text = |reason: &str| {
        format!(
            "---- Minecraft Crash Report ----\nDescription: Render Frame\n\n\
             java.lang.IllegalStateException: Tried to lookup sprite, but atlas is not initialized\n\
             \tat net.minecraft.client.renderer.texture.TextureAtlas.getSprite(TextureAtlas.java:253)\n\n\
             A detailed walkthrough of the error, its code path and all known details is as follows:\n\n\
             -- Last reload --\nDetails:\n\tRecovery reason: {reason}\n",
        )
    };
    let d = report(&text(
        "java.util.concurrent.CompletionException: java.lang.IllegalStateException: VK_ERROR_OUT_OF_DEVICE_MEMORY: Failed to create image",
    ));
    assert_eq!(d.kind, CrashKind::GraphicsDriver);
    assert_eq!(detail(&d, "backend"), "vulkan");
    let d = report(&text("java.io.IOException: a resource pack"));
    assert_eq!(d.kind, CrashKind::GameCrash);
}

#[test]
fn a_saved_file_cut_short_in_the_log_is_no_broken_mod() {
    // 1.12.2 names no class of its own; Windows ended it as not responding.
    let saved = "[12:00:01] [Server thread/WARN]: Failed to load player data\n\
         java.io.EOFException: Unexpected end of ZLIB input stream\n\
         \tat java.util.zip.InflaterInputStream.fill(InflaterInputStream.java:240) ~[?:1.8.0_51]\n\
         \tat java.util.zip.GZIPInputStream.read(GZIPInputStream.java:117) ~[?:1.8.0_51]\n\
         \tat gi.a(SourceFile:25) ~[1.12.2.jar:?]\n";
    assert_eq!(run(-805_306_369, saved).kind, CrashKind::NotResponding);
    assert_ne!(run(1, saved).kind, CrashKind::CorruptModFile);
    // An archive's own classes in the trace, or no trace at all: a damaged jar.
    for jar in [
        "Caused by: java.io.EOFException: Unexpected end of ZLIB input stream\n\
         \tat java.util.zip.ZipFile$ZipFileInflaterInputStream.fill(ZipFile.java:401)\n",
        "Caused by: java.io.EOFException: Unexpected end of ZLIB input stream\n",
    ] {
        assert_eq!(run(1, jar).kind, CrashKind::CorruptModFile);
        // The saved file's lines before it change nothing.
        assert_eq!(
            run(1, &format!("{saved}{jar}")).kind,
            CrashKind::CorruptModFile
        );
    }
}

#[test]
fn fabric_corrupt_mod_jar() {
    let d = run(1, include_str!("fixtures/fabric-corrupt-jar.log"));
    assert_eq!(d.kind, CrashKind::CorruptModFile);
    assert_eq!(detail(&d, "file"), "geckolib-fabric-1.20.1-4.8.4.jar");
    assert_eq!(detail(&d, "place"), "mods");
    assert_eq!(d.actions, vec![CrashAction::OpenMods]);
}

#[test]
fn forge_out_of_memory_suggests_recommendation() {
    let lines = output(include_str!("fixtures/forge-oom.log"));
    let report = include_str!("fixtures/forge-oom-crash-report.txt");
    let d = diagnose(&CrashInput {
        crash_report: Some(RunFile {
            name: "crash-2026-10-18_12.21.54-client.txt",
            text: report,
        }),
        max_heap_mib: 512,
        recommended_heap_mib: Some(4096),
        console_question: false,
        ..input(failed(-1), &lines)
    })
    .expect("diagnosis");
    assert_eq!(d.kind, CrashKind::OutOfMemory);
    assert_eq!(detail(&d, "memory"), "512");
    assert_eq!(detail(&d, "suggested"), "4096");
    assert_eq!(
        d.report.as_deref(),
        Some("crash-2026-10-18_12.21.54-client.txt")
    );
    assert_eq!(
        d.actions,
        vec![CrashAction::MemorySettings, CrashAction::OpenCrashReports]
    );
    assert!(d.suspects.is_empty(), "NONE is not a suspect");
}

#[test]
fn out_of_memory_without_recommendation_adds_two_gib() {
    let d = run(1, "java.lang.OutOfMemoryError: Java heap space");
    assert_eq!(detail(&d, "suggested"), "6144");
}

#[test]
fn forge_missing_dependency_even_after_a_clean_exit() {
    // Forge shows its mod error screen; closing it exits with 0.
    let lines = output(include_str!("fixtures/forge-missing-dependency.log"));
    let report = include_str!("fixtures/forge-missing-dependency-crash-report.txt");
    let d = diagnose(&CrashInput {
        crash_report: Some(RunFile {
            name: "crash-2026-10-18_12.30.11-fml.txt",
            text: report,
        }),
        ..input(failed(0), &lines)
    })
    .expect("diagnosis");
    assert_eq!(d.kind, CrashKind::MissingDependency);
    assert_eq!(detail(&d, "mod"), "jeresources");
    assert_eq!(detail(&d, "dependency"), "jei");
    assert_eq!(detail(&d, "required"), "[15.2.0,)");
    assert!(!d.details.contains_key("found"));
    assert_eq!(
        d.actions,
        vec![
            CrashAction::UpdateMod,
            CrashAction::OpenMods,
            CrashAction::OpenCrashReports
        ]
    );
}

#[test]
fn forge_corrupt_config() {
    let lines = output(include_str!("fixtures/forge-corrupt-config.log"));
    let report = include_str!("fixtures/forge-corrupt-config-crash-report.txt");
    let d = diagnose(&CrashInput {
        crash_report: Some(RunFile {
            name: "crash-client.txt",
            text: report,
        }),
        ..input(failed(-1), &lines)
    })
    .expect("diagnosis");
    assert_eq!(d.kind, CrashKind::CorruptConfig);
    assert_eq!(detail(&d, "file"), "forge-client.toml");
    assert_eq!(detail(&d, "modId"), "forge");
    assert_eq!(d.actions[0], CrashAction::OpenConfig);
}

#[test]
fn fabric_mod_on_neoforge_is_a_note() {
    let text = format!(
        "{}\njava.lang.OutOfMemoryError: Java heap space",
        include_str!("fixtures/neoforge-fabric-mod.log")
    );
    let d = run(1, &text);
    assert_eq!(d.kind, CrashKind::OutOfMemory);
    assert_eq!(d.notes.len(), 1);
    assert_eq!(d.notes[0].kind, CrashKind::ModForOtherLoader);
    assert_eq!(
        d.notes[0].details.get("file").map(String::as_str),
        Some("sodium-fabric-0.5.13+mc1.20.1.jar")
    );
    assert_eq!(
        d.notes[0].details.get("loader").map(String::as_str),
        Some("Fabric")
    );
}

#[test]
fn native_crash_from_jvm_error_file() {
    let lines = output(include_str!("fixtures/native-crash.log"));
    let d = diagnose(&CrashInput {
        exit: ExitInfo {
            code: None,
            signal: Some(6),
        },
        jvm_error: Some(RunFile {
            name: "hs_err_pid19701.log",
            text: include_str!("fixtures/native-crash-hs_err.log"),
        }),
        ..input(ExitInfo::default(), &lines)
    })
    .expect("diagnosis");
    assert_eq!(d.kind, CrashKind::NativeCrash);
    assert_eq!(detail(&d, "module"), "libc.so.6");
    assert_eq!(detail(&d, "signal"), "SIGSEGV");
    assert_eq!(d.report.as_deref(), Some("hs_err_pid19701.log"));
    assert_eq!(d.actions, vec![CrashAction::OpenGameFolder]);
}

// ----------------------------------------- documented loader messages ----

#[test]
fn fabric_missing_mod() {
    let d = run(
        1,
        "net.fabricmc.loader.impl.FormattedException: Some of your mods are incompatible with the game or each other!\n\
         \t - Mod 'Sodium Extra' (sodium-extra) 0.5.4+mc1.20.1-build.115 requires any version of mod 'Sodium' (sodium), which is missing!\n\
         \t - Mod 'Iris' (iris) 1.7.0 requires any version of mod 'Sodium' (sodium), which is missing!",
    );
    assert_eq!(d.kind, CrashKind::MissingDependency);
    assert_eq!(detail(&d, "mod"), "Sodium Extra");
    assert_eq!(detail(&d, "dependency"), "Sodium");
    assert_eq!(detail(&d, "count"), "2");
    assert_eq!(d.evidence.len(), 2);
}

#[test]
fn a_mods_name_may_hold_an_apostrophe() {
    let d = run(
        1,
        "\t - Mod 'Reese's Sodium Options' (reeses-sodium-options) 2.2.6-beta.1+mc26.3 requires version 0.9.3-beta.1+mc26.3 of mod 'Sodium' (sodium), but only the wrong version is present: 0.9.3+mc26.3!",
    );
    assert_eq!(d.kind, CrashKind::WrongDependencyVersion);
    assert_eq!(detail(&d, "mod"), "Reese's Sodium Options");
    assert_eq!(detail(&d, "modId"), "reeses-sodium-options");
    assert_eq!(detail(&d, "dependency"), "Sodium");
    assert_eq!(detail(&d, "required"), "0.9.3-beta.1+mc26.3");
    assert_eq!(detail(&d, "found"), "0.9.3+mc26.3");
    let d = run(
        1,
        "\t - Mod 'Alex's Mobs' (alexsmobs) 1.0 is incompatible with any version of mod 'Farmer's Delight' (farmersdelight), but a matching version is present: 1.2!",
    );
    assert_eq!(detail(&d, "modId"), "alexsmobs");
}

/// What launchers from before a rule get: the repository's list alone.
#[test]
fn the_repository_s_crash_patterns_find_their_crashes() {
    let file: serde_json::Value =
        serde_json::from_str(include_str!("../../../../shared/crash-patterns.json")).unwrap();
    let list: Vec<(String, regex::Regex)> = CrashPattern::read(&file)
        .iter()
        .map(|e| (e.kind.clone(), regex::Regex::new(&e.pattern).unwrap()))
        .collect();
    let found = |line: &str| {
        let (kind, c) = list
            .iter()
            .find_map(|(kind, pattern)| Some((kind.as_str(), pattern.captures(line)?)))?;
        let group = |name| c.name(name).map_or("", |m| m.as_str()).to_owned();
        Some((kind, group("mod"), group("needs"), group("version")))
    };
    let named = |kind, by: &str, needs: &str, version: &str| {
        Some((kind, by.to_owned(), needs.to_owned(), version.to_owned()))
    };
    assert_eq!(
        found(
            "java.lang.RuntimeException: Non-unique Mixin config name a.mixins.json used by the mods zoom and zoom_smooth"
        ),
        named("mod_failed_to_load", "zoom_smooth", "", "")
    );
    assert_eq!(
        found(
            "\t - Mod 'Reese's Sodium Options' (reeses-sodium-options) 2.2.6 requires version 0.9.3-beta.1+mc26.3 of mod 'Sodium' (sodium), but only the wrong version is present: 0.9.3+mc26.3!"
        ),
        named(
            "wrong_dependency_version",
            "reeses-sodium-options",
            "sodium",
            "0.9.3-beta.1+mc26.3"
        )
    );
    // "or later" is no exact version: none is named.
    assert_eq!(
        found(
            "\t - Mod 'Alex's Mobs' (alexsmobs) 1.0 requires version 2.1 or later of citadel, which is missing!"
        ),
        named("missing_dependency", "alexsmobs", "citadel", "")
    );
    // The game and Java are no mods a player could update.
    assert_eq!(
        found(
            "\t - Mod 'Alex's Mobs' (alexsmobs) 1.0 requires version 1.20.1 of 'Minecraft' (minecraft), but only the wrong version is present: 1.20.4!"
        ),
        None
    );
    assert_eq!(
        found(
            "java.lang.IllegalStateException: VK_ERROR_OUT_OF_DEVICE_MEMORY: Failed to allocate VkBuffer"
        ),
        named("graphics_driver", "", "", "")
    );
}

#[test]
fn fabric_mod_for_other_minecraft() {
    let d = run(
        1,
        "\t - Mod 'Lithium' (lithium) 0.11.2 requires version 1.20.1 of 'Minecraft' (minecraft), but only the wrong version is present: 1.20.4!",
    );
    assert_eq!(d.kind, CrashKind::WrongMinecraftVersion);
    assert_eq!(detail(&d, "required"), "1.20.1");
    assert_eq!(detail(&d, "found"), "1.20.4");
}

#[test]
fn fabric_loader_too_old() {
    let d = run(
        1,
        "\t - Mod 'Fabric API' (fabric-api) 0.92.2+1.20.1 requires version 0.15.0 or later of 'Fabric Loader' (fabricloader), but only the wrong version is present: 0.14.21!",
    );
    assert_eq!(d.kind, CrashKind::LoaderTooOld);
    assert_eq!(
        d.actions,
        vec![CrashAction::OpenMods, CrashAction::LoaderSettings]
    );
}

#[test]
fn fabric_java_requirement() {
    let d = run(
        1,
        "\t - Mod 'Some Mod' (somemod) 1.0 requires version 21 or later of 'OpenJDK 64-Bit Server VM' (java), but only the wrong version is present: 17!",
    );
    assert_eq!(d.kind, CrashKind::JavaTooOld);
    assert_eq!(d.actions, vec![CrashAction::JavaSettings]);
}

#[test]
fn fabric_incompatible_mods() {
    let d = run(
        1,
        "\t - Mod 'Sodium' (sodium) 0.5.8 is incompatible with any version of mod 'OptiFabric' (optifabric), but it is present!",
    );
    assert_eq!(d.kind, CrashKind::IncompatibleMods);
    assert_eq!(detail(&d, "mod"), "Sodium");
    assert_eq!(detail(&d, "dependency"), "OptiFabric");
}

#[test]
fn duplicate_mods() {
    let d = run(
        1,
        "net.minecraftforge.fml.ModLoadingException: Found duplicate mods:\n\tMod ID: 'jei' from mod files: jei-1.20.1-forge-15.2.0.27.jar, jei-1.20.1-forge-15.3.0.4.jar",
    );
    assert_eq!(d.kind, CrashKind::DuplicateMods);
    assert_eq!(detail(&d, "modId"), "jei");
    assert_eq!(
        detail(&d, "files"),
        "jei-1.20.1-forge-15.2.0.27.jar, jei-1.20.1-forge-15.3.0.4.jar"
    );
    let fabric = run(
        1,
        "net.fabricmc.loader.impl.FormattedException: Mod resolution encountered an incompatible mod set!\nFound duplicate mods: sodium",
    );
    assert_eq!(fabric.kind, CrashKind::DuplicateMods);
}

#[test]
fn two_mods_with_one_package() {
    let lines = [
        "Exception in thread \"main\" java.lang.module.ResolutionException: Modules xaerominimap and xaerominimapfair export package xaero.common.minimap.element.render to module dragonseeker",
        "java.lang.module.ResolutionException: Module wizards reads package xaero.minimap.controls from both xaerominimap and xaerominimapfair",
        "java.lang.LayerInstantiationException: Package xaero.common in both module xaerominimapfair and module xaerominimap",
    ];
    for line in lines {
        let d = run(1, line);
        assert_eq!(d.kind, CrashKind::IncompatibleMods, "{line}");
        assert_eq!(detail(&d, "mod"), "xaerominimap");
        assert_eq!(detail(&d, "dependency"), "xaerominimapfair");
        // The one a button turns off.
        assert_eq!(detail(&d, "modId"), "xaerominimapfair");
    }
}

#[test]
fn forge_language_provider() {
    let d = run(
        1,
        "Mod File: /game/mods/kotlinforforge.jar needs language provider kotlinforforge:4.0 or above to load",
    );
    assert_eq!(d.kind, CrashKind::LoaderTooOld);
    assert_eq!(detail(&d, "required"), "kotlinforforge:4.0");
}

#[test]
fn mixin_names_the_mod() {
    let d = run(
        -1,
        "org.spongepowered.asm.mixin.transformer.throwables.MixinTransformerError: An unexpected critical error was encountered\n\
         Caused by: org.spongepowered.asm.mixin.injection.throwables.InvalidInjectionException: Critical injection failure: @Inject annotation on onRender could not find any targets matching 'render' in net.minecraft.class_757. [PREINJECT Applicator Phase -> examplemod.mixins.json:GameRendererMixin from mod examplemod -> Prepare Injections]",
    );
    assert_eq!(d.kind, CrashKind::MixinFailed);
    assert_eq!(detail(&d, "modId"), "examplemod");
}

#[test]
fn mixin_culprit_is_the_failing_mod_not_the_first_config_in_the_log() {
    // NeoForge 26.3 with Sodium 0.9.2 (game test, 2026-10-20): every mod's config is
    // listed at startup, Balm's kuma_api and sodium-frapi long before the failure.
    let d = run(
        -1,
        "[08:17:36] [main/INFO]: Mixin config kuma_api.mixins.json from jar(mods/balm-neoforge.jar)\n\
         [08:17:36] [main/INFO]: Mixin config sodium-frapi.mixins.json from jar(mods/sodium-neoforge-0.9.2+mc26.3.jar)\n\
         [08:17:36] [main/WARN]: Reference map 'xaerolib.refmap.json' for xaerolib.mixins.json could not be read.\n\
         [08:17:48] [Render thread/FATAL]: Mixin apply for mod sodium failed sodium-neoforge.mixins.json:platform.neoforge.LevelExtractorMixin from mod sodium -> net.minecraft.client.renderer.extract.LevelExtractor: org.spongepowered.asm.mixin.injection.throwables.InvalidInjectionException Critical injection failure",
    );
    assert_eq!(d.kind, CrashKind::MixinFailed);
    assert_eq!(detail(&d, "modId"), "sodium");
}

#[test]
fn mixin_culprit_from_the_failing_config_when_no_line_names_the_mod() {
    let d = run(
        -1,
        "[main/INFO]: Mixin config kuma_api.mixins.json from jar(mods/balm.jar)\n\
         org.spongepowered.asm.mixin.throwables.MixinApplyError: Mixin [iris.mixins.json:MixinLevelRenderer] FAILED during APPLY",
    );
    assert_eq!(d.kind, CrashKind::MixinFailed);
    assert_eq!(detail(&d, "modId"), "iris");
}

#[test]
fn forge_module_is_not_a_suspect() {
    let d = run(
        1,
        "Failed to create mod instance. ModID: journeymap, class journeymap.common.JourneymapForge\n\
         \tat TRANSFORMER/journeymap@1.21.1-6.0.9/journeymap.common.JourneymapForge.<init>(JourneymapForge.java:41)\n\
         \tat TRANSFORMER/net.minecraftforge.forge@52.1.0/net.minecraftforge.fml.ModContainer.x(ModContainer.java:1)",
    );
    assert_eq!(d.kind, CrashKind::ModFailedToLoad);
    assert_eq!(d.suspects, vec!["journeymap"]);
}

#[test]
fn fabric_entrypoint_failure() {
    let d = run(
        1,
        "java.lang.RuntimeException: Could not execute entrypoint stage 'client' due to errors, provided by 'badmod' at 'com.example.BadMod'!",
    );
    assert_eq!(d.kind, CrashKind::ModFailedToLoad);
    assert_eq!(detail(&d, "modId"), "badmod");
}

#[test]
fn forge_mod_instance_failure() {
    let d = run(
        1,
        "net.minecraftforge.fml.ModLoadingException: Failed to create mod instance. ModID: badmod, class com.example.BadMod",
    );
    assert_eq!(d.kind, CrashKind::ModFailedToLoad);
    assert_eq!(detail(&d, "modId"), "badmod");
}

#[test]
fn optifine_conflict() {
    let d = run(
        -1,
        "java.lang.NoSuchMethodError: 'void net.optifine.reflect.Reflector.callVoid(...)' OptiFine reflector failed",
    );
    assert_eq!(d.kind, CrashKind::OptifineConflict);
}

// ----------------------------------------------- graphics and natives ----

#[test]
fn no_graphics_backend_in_26() {
    // Reproduced: 26.3 on a machine whose driver gives neither OpenGL nor
    // Vulkan. The game shows its own window and exits with code 0.
    let lines = output(include_str!(
        "fixtures/vanilla-26.3-no-graphics-backend.log"
    ));
    for code in [0, 1] {
        let d = diagnose(&input(failed(code), &lines)).expect("diagnosis");
        assert_eq!(d.kind, CrashKind::OpenglUnsupported, "code {code}");
        assert_eq!(detail(&d, "api"), "vulkan");
        assert_eq!(detail(&d, "error"), "");
        assert!(!d.details.contains_key("gaveUp"));
        assert!(
            d.evidence.iter().any(|l| l.contains("GLX visual")),
            "{:?}",
            d.evidence
        );
        assert!(
            d.evidence
                .iter()
                .any(|l| l.contains("Vulkan is not supported")),
            "{:?}",
            d.evidence
        );
    }
    // Only OpenGL tried (before 26.x): no Vulkan in the words.
    let d = run(
        1,
        "Failed to create window: No supported graphics backend was found.",
    );
    assert_eq!(d.kind, CrashKind::OpenglUnsupported);
    assert_eq!(detail(&d, "api"), "");
}

#[test]
fn a_game_that_says_it_could_not_start_failed_even_with_code_0() {
    let d = run(
        0,
        "[main/FATAL]: Failed to start the minecraft client\njava.lang.IllegalStateException: x",
    );
    assert_eq!(d.kind, CrashKind::Unknown);
    assert_eq!(detail(&d, "exitCode"), "0");
    assert!(!d.details.contains_key("gaveUp"));
    // A warning the game goes on after is no failure.
    for text in [
        "[LWJGL] GLFW error 65543: WGL: OpenGL profile requested but WGL_ARB_create_context_profile is unavailable\n[Render thread/INFO]: Stopping!",
        "[Render thread/WARN]: Failed to create backend Vulkan\n[Render thread/INFO]: Stopping!",
    ] {
        let lines = output(text);
        assert_eq!(diagnose(&input(failed(0), &lines)), None, "{text}");
    }
}

#[test]
fn opengl_not_available() {
    let d = run(
        -1,
        "[LWJGL] GLFW error 65542: WGL: The driver does not appear to support OpenGL",
    );
    assert_eq!(d.kind, CrashKind::OpenglUnsupported);
    assert_eq!(detail(&d, "error"), "65542");
}

fn hs_err(frame: &str) -> String {
    format!(
        "#\n# A fatal error has been detected by the Java Runtime Environment:\n#\n\
         #  EXCEPTION_ACCESS_VIOLATION (0xc0000005) at pc=0x00007ff8, pid=4242, tid=1\n#\n\
         # Problematic frame:\n# {frame}\n#\n\
         # If you would like to submit a bug report, please visit:\n\
         #   https://bugreport.java.com/bugreport/crash.jsp\n\n\
         ---------------  S U M M A R Y ------------\n\n\
         Command Line: -Xmx4G net.minecraft.client.main.Main --accessToken SECRET-TOKEN-1234\n\n\
         Native frames: (J=compiled Java code, j=interpreted, Vv=VM code, C=native code)\n\
         {frame}\nC  [lwjgl_opengl.dll+0x1234]\n\n\
         jvm_args: -Xmx4G\njava_command: net.minecraft.client.main.Main --accessToken SECRET-TOKEN-1234\n"
    )
}

fn native(frame: &str) -> CrashDiagnosis {
    let text = hs_err(frame);
    diagnose(&CrashInput {
        jvm_error: Some(RunFile {
            name: "hs_err_pid4242.log",
            text: &text,
        }),
        ..input(failed(-1_073_741_819), &[])
    })
    .expect("diagnosis")
}

#[test]
fn graphics_driver_vendors() {
    for (frame, module, vendor) in [
        ("C  [atio6axx.dll+0x1a2b3c]", "atio6axx.dll", "amd"),
        ("C  [ig9icd64.dll+0x5f00]", "ig9icd64.dll", "intel"),
        ("C  [nvoglv64.dll+0xd0f3c1]", "nvoglv64.dll", "nvidia"),
        ("C  [radeonsi_dri.so+0x7e1c2]", "radeonsi_dri.so", "mesa"),
        // Vulkan drivers, which 26.x may draw with.
        ("C  [igvk64.dll+0x91a0]", "igvk64.dll", "intel"),
        ("C  [amdvlk64.dll+0x3c10]", "amdvlk64.dll", "amd"),
        (
            "C  [libvulkan_radeon.so+0x5d2e0]",
            "libvulkan_radeon.so",
            "mesa",
        ),
        (
            "C  [libvulkan_intel.so+0x1f00]",
            "libvulkan_intel.so",
            "mesa",
        ),
        ("C  [libIMGegl.so+0x35eb0]", "libIMGegl.so", "powervr"),
        (
            "C  [libGLESv2_mtk.so+0x8a2c4]",
            "libGLESv2_mtk.so",
            "powervr",
        ),
        // Windows' OpenGL layer, before any driver frame.
        ("C  [OPENGL32.dll+0x2c1f]", "OPENGL32.dll", "windows"),
    ] {
        let d = native(frame);
        assert_eq!(d.kind, CrashKind::GraphicsDriver, "{frame}");
        assert_eq!(detail(&d, "module"), module);
        assert_eq!(detail(&d, "vendor"), vendor);
    }
}

#[test]
fn a_crash_inside_vulkan_is_vulkans_before_the_game_says_so() {
    let backend = |d: &CrashDiagnosis| d.details.get("backend").cloned();
    for frame in [
        "C  [igvk64.dll+0x91a0]",
        "C  [amdvlk64.dll+0x3c10]",
        "C  [libvulkan_radeon.so+0x5d2e0]",
        "C  [nvoglv64.dll+0xd0f3c1]\nj  org.lwjgl.vulkan.VK10.nvkCreateDevice(JJJJ)I+0",
    ] {
        let d = native(frame);
        assert_eq!(d.kind, CrashKind::GraphicsDriver, "{frame}");
        assert_eq!(backend(&d).as_deref(), Some("vulkan"), "{frame}");
    }
    // NVIDIA's file serves both, and OpenGL's own says nothing of Vulkan.
    for frame in ["C  [nvoglv64.dll+0xd0f3c1]", "C  [atio6axx.dll+0x1a2b3c]"] {
        assert_eq!(backend(&native(frame)), None, "{frame}");
    }
    let lost = "java.lang.IllegalStateException: VK_ERROR_DEVICE_LOST: Failed to submit";
    let d = crash_analyze::diagnose_with(
        &input(failed(1), &output(lost)),
        crash_analyze::bundled_patterns(),
    )
    .expect("diagnosis");
    assert_eq!(d.kind, CrashKind::GraphicsDriver);
    assert_eq!(d.details["backend"], "vulkan");
}

#[test]
fn a_shaders_line_does_not_hide_a_crash_of_java() {
    let shader = "Invalid shaders/core/pick_color.json: Couldn't compile fragment program (mod_resources, shimmer:pick_color) : 0:1";
    let text = hs_err("C  [libc.so.6+0x1]");
    for line in [shader.to_owned(), shader.replace("shimmer:", "")] {
        let d = diagnose(&CrashInput {
            jvm_error: Some(RunFile {
                name: "hs_err_pid4242.log",
                text: &text,
            }),
            ..input(failed(-1_073_741_819), &output(&line))
        })
        .expect("diagnosis");
        assert_eq!(d.kind, CrashKind::NativeCrash, "{line}");
        // Anyone can write it in the chat.
        let chat = run(
            1,
            &format!("[Render thread/INFO]: [System] [CHAT] <Bob> {line}"),
        );
        assert_eq!(chat.kind, CrashKind::Unknown, "{line}");
    }
}

#[test]
fn a_mods_shader_that_does_not_compile_names_the_mod() {
    let line = |who: &str| {
        format!(
            "Caused by: net.minecraft.server.ChainedJsonException: Invalid shaders/core/pick_color.json: Couldn't compile fragment program ({who}) : 0:1(10): error: GLSL 4.30 is not supported."
        )
    };
    for (who, id) in [
        ("mod_resources, shimmer:pick_color", "shimmer"),
        ("some-mod, some-mod:sky/clouds", "some-mod"),
    ] {
        let d = run(1, &line(who));
        assert_eq!(d.kind, CrashKind::ModFailedToLoad, "{who}");
        assert_eq!(detail(&d, "modId"), id);
        assert_eq!(d.signature, format!("mod_failed_to_load:modId={id}"));
    }
    // A resource pack's shader under a name of its own: neither a mod nor the card.
    for who in [
        "file/Glow (2).zip, glow:bloom",
        "file/Glow.zip, glow:bloom",
        "server, glow:bloom",
    ] {
        let d = run(1, &line(who));
        assert!(
            !matches!(
                d.kind,
                CrashKind::ModFailedToLoad | CrashKind::OpenglUnsupported
            ),
            "{who}"
        );
    }
    // The game's and the loader's own shaders: the card's OpenGL.
    for who in [
        "vanilla, blit_screen",
        "mod_resources, forge:rendertype_entity_unlit_translucent",
    ] {
        assert_eq!(
            run(1, &line(who)).kind,
            CrashKind::OpenglUnsupported,
            "{who}"
        );
    }
    // An error the game went on after is not why it ended, nor the card's fault.
    let report = "---- Minecraft Crash Report ----\nDescription: Ticking screen\n\njava.lang.IllegalStateException: x\n\tat a.b.c(D.java:1)\n";
    let lines = output(&line("mod_resources, shimmer:pick_color"));
    let d = diagnose(&CrashInput {
        crash_report: Some(RunFile {
            name: "crash-2026-12-31_10.00.00-client.txt",
            text: report,
        }),
        ..input(failed(1), &lines)
    })
    .expect("diagnosis");
    assert_eq!(d.kind, CrashKind::GameCrash);
}

#[test]
fn full_screen_and_pack_shaders_are_not_a_card_without_opengl() {
    let video = run(
        1,
        "[Render thread/ERROR]: GLFW error 65544: Win32: Failed to set video mode: Graphics mode failed",
    );
    assert_ne!(video.kind, CrashKind::OpenglUnsupported);
    let pack = run(
        1,
        "[Render thread/INFO]: Reloading ResourceManager: vanilla, fabric, file/Glow Shaders.zip\n[Render thread/ERROR]: Couldn't compile vertex program (shaders/core/rendertype_solid.vsh)",
    );
    assert_ne!(pack.kind, CrashKind::OpenglUnsupported);
    // The game's own shaders that do not compile: the card's OpenGL.
    let own = run(
        1,
        "[Render thread/INFO]: Reloading ResourceManager: vanilla, fabric\n[Render thread/ERROR]: Couldn't compile vertex program (shaders/core/rendertype_solid.vsh)",
    );
    assert_eq!(own.kind, CrashKind::OpenglUnsupported);
    // A failed context still is.
    let context = run(
        1,
        "GLFW error 65543: WGL: OpenGL profile requested but WGL_ARB_create_context_profile is unavailable",
    );
    assert_eq!(context.kind, CrashKind::OpenglUnsupported);
}

#[test]
fn overlay_in_frames() {
    let d = native("C  [RTSSHooks64.dll+0x3b2c]");
    assert_eq!(d.kind, CrashKind::Overlay);
    assert_eq!(detail(&d, "program"), "RTSSHooks64");
}

#[test]
fn jvm_error_file_command_line_stays_out() {
    let d = native("C  [nvoglv64.dll+0xd0f3c1]");
    let shown = format!("{:?}", d);
    assert!(!shown.contains("SECRET-TOKEN"), "{shown}");
    assert!(!shown.contains("java_command"), "{shown}");
}

#[test]
fn missing_lwjgl_native() {
    let d = run(
        1,
        "java.lang.UnsatisfiedLinkError: Failed to locate library: liblwjgl.so",
    );
    assert_eq!(d.kind, CrashKind::MissingNativeLibrary);
    assert_eq!(detail(&d, "library"), "liblwjgl.so");
    assert_eq!(d.actions, vec![CrashAction::Repair]);

    let specific = run(
        1,
        "java.lang.UnsatisfiedLinkError: Failed to locate library: /data/app/~~abc==/to.fenek.launcher-xyz==/lib/arm64/liblwjgl_nfd.so",
    );
    assert_eq!(specific.kind, CrashKind::MissingNativeLibrary);
    assert_eq!(detail(&specific, "library"), "liblwjgl_nfd.so");
    assert!(!specific.ours);
}

#[test]
fn a_missing_vulkan_loader_is_the_driver_and_the_game_goes_to_opengl() {
    // The game said nothing of its backend yet, or named OpenGL: Vulkan is what is missing.
    for text in [
        "java.lang.UnsatisfiedLinkError: Failed to locate library: vulkan-1.dll",
        "[Render thread/INFO]: Using graphics backend OpenGL, using drivers: x\n\
         java.lang.UnsatisfiedLinkError: Failed to locate library: libvulkan.so.1",
    ] {
        let d = run(1, text);
        assert_eq!(d.kind, CrashKind::GraphicsDriver, "{text}");
        assert_eq!(detail(&d, "backend"), "vulkan", "{text}");
        assert!(!d.actions.contains(&CrashAction::Repair), "{text}");
    }
    for library in [
        "MoltenVK",
        "libMoltenVK.dylib",
        "libvulkan.1.dylib",
        "vulkan-1",
    ] {
        let d = run(
            1,
            &format!("java.lang.UnsatisfiedLinkError: Failed to locate library: {library}"),
        );
        assert_eq!(d.kind, CrashKind::GraphicsDriver, "{library}");
    }
    // A mod's own library named like the loader stays a missing library.
    let d = run(
        1,
        "java.lang.UnsatisfiedLinkError: Failed to locate library: libvulkanmod.so",
    );
    assert_eq!(d.kind, CrashKind::MissingNativeLibrary);
}

#[test]
fn the_vulkan_loader_that_ends_the_game_is_the_driver() {
    let said = "[Render thread/INFO] com.mojang.blaze3d.platform.SdlDebug: SDL [SYSTEM]: App name: Minecraft\n\
                [Vulkan Loader] ERROR:          vkGetPhysicalDeviceProperties: Invalid physicalDevice [VUID-vkGetPhysicalDeviceProperties-physicalDevice-parameter]";
    // 0xC0000409: the loader's own abort.
    let d = run(-1_073_740_791, said);
    assert_eq!(d.kind, CrashKind::GraphicsDriver);
    assert_eq!(detail(&d, "backend"), "vulkan");
    // The game ended another way, or long after: only a warning.
    assert_ne!(run(1, said).kind, CrashKind::GraphicsDriver);
    let later = format!("{said}{}", "\n[Render thread/INFO] x: Saving".repeat(20));
    assert_eq!(run(-1_073_740_791, &later).kind, CrashKind::NativeCrash);
}

#[test]
fn a_native_crash_without_a_card_driver_is_the_drawing() {
    let said = |card: &str| {
        format!(
            "[Render thread/INFO] com.mojang.blaze3d.systems.RenderSystem: OpenGL Renderer: D3D12 ({card})\n\
             [Render thread/INFO] x: Loaded 2 advancements"
        )
    };
    let basic = said("Microsoft Basic Render Driver");
    let d = run(-1_073_740_791, &basic);
    assert_eq!(d.kind, CrashKind::GraphicsDriver);
    assert_eq!(detail(&d, "module"), "d3d12");
    // A real card behind Direct3D 12, a game that ended by itself, and words in the chat.
    assert_eq!(
        run(-1_073_740_791, &said("Intel(R) HD Graphics 4000")).kind,
        CrashKind::NativeCrash
    );
    assert_ne!(run(1, &basic).kind, CrashKind::GraphicsDriver);
    let chat = "[Render thread/INFO] net.minecraft.client.gui.components.ChatComponent: [CHAT] <a> OpenGL Renderer: D3D12 (Microsoft Basic Render Driver)";
    assert_eq!(run(-1_073_740_791, chat).kind, CrashKind::NativeCrash);
}

#[test]
fn android_startup_lwjgl_probes_do_not_hide_real_vulkan_opengl_crash() {
    let out = output(
        "java.lang.UnsatisfiedLinkError: no pojavexec in java.library.path: /data/app/~~abc==/to.fenek.launcher-xyz==/lib/arm64\n\
         \tat java.base/java.lang.System.loadLibrary(System.java:1686)\n\
         java.lang.UnsatisfiedLinkError: 'long org.lwjgl.vulkan.VK.getVulkanDriverHandle()'\n\
         \tat knot//org.lwjgl.vulkan.VK.getVulkanDriverHandle(Native Method)\n\
         Caused by: java.lang.ExceptionInInitializerError: Exception java.lang.UnsatisfiedLinkError: /data/data/to.fenek.launcher/files/game-home/.cache/JNA/temp/jna12345.tmp: dlopen failed: library \"libc.so.6\" not found\n",
    );
    let rep = "---- Minecraft Crash Report ----\n\
        Description: Initializing game\n\n\
        java.lang.ExceptionInInitializerError\n\
        \tat knot//net.irisshaders.iris.Iris.duringRenderSystemInit(Iris.java:155)\n\
        Caused by: java.lang.IllegalStateException: No GLCapabilities instance set for the current thread.\n\
        \tat knot//org.lwjgl.opengl.GL.checkCapabilities(GL.java:288)\n\
        -- System Details --\n\
        \tGraphics Backend: Vulkan\n";
    let d = diagnose(&CrashInput {
        crash_report: Some(RunFile {
            name: "crash-test.txt",
            text: rep,
        }),
        ..input(failed(255), &out)
    })
    .expect("diagnosis");
    assert_eq!(d.kind, CrashKind::OpenglUnsupported);
    assert_eq!(detail(&d, "api"), "opengl");
    assert_eq!(detail(&d, "backend"), "vulkan");
    assert!(!d.ours);
}

#[test]
fn a_network_refusal_is_not_a_file_the_game_may_not_touch() {
    for line in [
        "com.mojang.authlib.exceptions.MinecraftClientException: Failed to read from https://api.minecraftservices.com/player/attributes: Permission denied: connect",
        "Caused by: java.net.SocketException: Permission denied: connect",
    ] {
        let d = run(1, line);
        assert_ne!(d.kind, CrashKind::FileAccess, "{line}");
    }
    // A refused file still is one.
    let d = run(
        1,
        "java.nio.file.AccessDeniedException: C:\\Games\\mc\\options.txt",
    );
    assert_eq!(d.kind, CrashKind::FileAccess);
}

/// Windows' Smart App Control refused a mod's library (RTX Remix): the file is named.
#[test]
fn a_library_windows_blocks_is_named_in_any_language() {
    // Any library in any folder, whatever language Windows speaks: its words are not read.
    for (path, words) in [
        (
            "C:\\Games\\mc\\remix-sdk\\remixbridge.dll",
            "An Application Control policy has blocked this file",
        ),
        (
            "D:\\My games\\pack\\natives\\opus_win.dll",
            "Eine Richtlinie hat diese Datei blockiert",
        ),
        ("\\\\nas\\mc\\natives\\sqlite.DLL", "???????? ??????????"),
    ] {
        let d = run(
            1,
            &format!("Caused by: java.lang.UnsatisfiedLinkError: {path}: {words}"),
        );
        assert_eq!(d.kind, CrashKind::FileAccess, "{path}");
        assert_eq!(d.details["file"], path.rsplit('\\').next().unwrap());
    }
}

#[test]
fn a_library_windows_could_not_run_is_not_called_blocked() {
    for words in [
        "%1 ist keine zulässige Win32-Anwendung",
        "Can't load IA 32-bit .dll on a AMD 64-bit platform",
        "Can't find dependent libraries",
        "A dynamic link library (DLL) initialization routine failed",
    ] {
        let d = run(
            1,
            &format!(
                "java.lang.UnsatisfiedLinkError: C:\\Users\\player\\.voicechat\\opus_win.dll: {words}"
            ),
        );
        assert_ne!(d.kind, CrashKind::FileAccess, "{words}");
    }
}

#[test]
fn android_native_library_dir_path_is_not_tagged_as_ours() {
    let d = run(
        1,
        "Caused by: java.lang.UnsatisfiedLinkError: /data/app/~~abc==/to.fenek.launcher-xyz==/lib/arm64/liblwjgl_shaderc.so: dlopen failed: library \"libshaderc.so\" not found\n\
         \tat org.lwjgl.system.Library.loadNative(Library.java:100)",
    );
    assert_eq!(d.kind, CrashKind::MissingNativeLibrary);
    assert_eq!(detail(&d, "library"), "libshaderc.so");
    assert!(!d.ours, "nativeLibraryDir path must not count as our code");
}

// ------------------------------------------------------------- system ----

#[test]
fn native_memory_exhausted() {
    let d = run(
        1,
        "# There is insufficient memory for the Java Runtime Environment to continue.\n# Native memory allocation (mmap) failed to map 65536 bytes",
    );
    assert_eq!(d.kind, CrashKind::SystemMemory);
}

#[test]
fn heap_too_large_for_the_system() {
    let d = run(
        1,
        "Error occurred during initialization of VM\nCould not reserve enough space for 8388608KB object heap",
    );
    assert_eq!(d.kind, CrashKind::HeapUnavailable);
    assert_eq!(detail(&d, "memory"), "4096");
}

#[test]
fn disk_full() {
    let d = run(-1, "java.io.IOException: No space left on device");
    assert_eq!(d.kind, CrashKind::DiskFull);
}

#[test]
fn file_locked() {
    let d = run(
        -1,
        "java.nio.file.AccessDeniedException: C:\\Games\\launcher\\game\\options.txt",
    );
    assert_eq!(d.kind, CrashKind::FileAccess);
    assert_eq!(detail(&d, "file"), "options.txt");
}

#[test]
fn a_file_the_sandbox_kept_away() {
    let lines = output(
        "java.nio.file.AccessDeniedException: /home/someone/.config/discord/tokens.db\n\tat x.Y.z(Y.java:1)",
    );
    let own = std::path::Path::new("/home/someone/.local/share/launcher/instances/1/game");
    let d = diagnose(&CrashInput {
        sandbox: Some(own),
        ..input(failed(1), &lines)
    })
    .expect("diagnosis");
    assert_eq!(d.kind, CrashKind::SandboxDenied);
    // Only the file's name, never the folders above it.
    assert_eq!(detail(&d, "file"), "tokens.db");
    assert_eq!(
        d.actions,
        vec![CrashAction::OpenCrashReports, CrashAction::WithoutSandbox]
    );
    // Inside its own folder it is a locked file, as without the sandbox.
    let inside = output(
        "java.nio.file.AccessDeniedException: /home/someone/.local/share/launcher/instances/1/game/options.txt",
    );
    let d = diagnose(&CrashInput {
        sandbox: Some(own),
        ..input(failed(1), &inside)
    })
    .expect("diagnosis");
    assert_eq!(d.kind, CrashKind::FileAccess);
    // Without the sandbox the same line is a locked file.
    let d = diagnose(&input(failed(1), &lines)).expect("diagnosis");
    assert_eq!(d.kind, CrashKind::FileAccess);
}

#[test]
fn sandbox_benign_stderr_warnings_do_not_hide_real_crash() {
    let lines = output(
        "(process:123): dconf-CRITICAL **: unable to create directory '/home/user/.cache/dconf': Permission denied.  dconf will not work properly.\n\
         Failed to create /home/user/.cache for shader cache (Permission denied)---disabling.\n\
         Failed to create secure directory (/home/user/.config/pulse): Permission denied\n\
         [main/WARN]: Caught java.io.FileNotFoundException: /home/user/.local/share/.i18n/pack.zip (Permission denied)",
    );
    let own = std::path::Path::new("/home/user/.local/share/launcher/instances/1/game");
    // With a real crash report, earlier stderr/stdout Permission denied noise must not win.
    let d = diagnose(&CrashInput {
        sandbox: Some(own),
        crash_report: Some(RunFile {
            name: "crash-2026-12-07.txt",
            text: "---- Minecraft Crash Report ----\nDescription: Rendering overlay\n\n\
                   java.lang.IllegalStateException: Get shader program too early\n\
                   \tat com.example.Mod.draw(Mod.java:10)\n",
        }),
        ..input(failed(255), &lines)
    })
    .expect("diagnosis");
    assert_eq!(d.kind, CrashKind::GameCrash);

    // Without a crash report, benign Mesa/Pulse/dconf lines alone must not become FileAccess.
    let benign_only = output(
        "Failed to create /home/user/.cache for shader cache (Permission denied)---disabling.\n\
         Failed to create secure directory (/home/user/.config/pulse): Permission denied",
    );
    let d = diagnose(&CrashInput {
        sandbox: Some(own),
        ..input(failed(1), &benign_only)
    })
    .expect("diagnosis");
    assert_eq!(d.kind, CrashKind::Unknown);

    // A fatal FileNotFoundException (Permission denied) outside own under sandbox is SandboxDenied.
    let fnf = output(
        "java.io.FileNotFoundException: /home/user/.local/share/.i18n/pack.zip (Permission denied)\n\tat x.Y.z(Y.java:1)",
    );
    let d = diagnose(&CrashInput {
        sandbox: Some(own),
        ..input(failed(1), &fnf)
    })
    .expect("diagnosis");
    assert_eq!(d.kind, CrashKind::SandboxDenied);
    assert_eq!(detail(&d, "file"), "pack.zip");
}

#[test]
fn signatures_carry_no_paths() {
    let d = run(
        -1,
        "java.nio.file.AccessDeniedException: /home/someone/.minecraft/saves/My World/level.dat",
    );
    assert_eq!(d.kind, CrashKind::FileAccess);
    for leak in ["someone", "saves", "My", "/", "\\"] {
        assert!(!d.signature.contains(leak), "{leak} in {}", d.signature);
    }
    assert!(
        d.signature.contains("AccessDeniedException"),
        "{}",
        d.signature
    );
}

/// the crash window says "our mistake" only where the mod itself ended the game.
#[test]
fn only_our_own_crash_is_the_skins_mods_fault() {
    let fault = |trace: &str| {
        report(&format!(
            "---- Minecraft Crash Report ----\nDescription: Rendering entity in world\n\n{trace}\n\
             A detailed walkthrough of the error, its code path and all known details is as follows:\n\
             -- Head --\nStacktrace:\n\tat to.fenek.skins.game.GlowLayer.draw(GlowLayer.java:1)\n"
        ))
        .skins_fault
    };
    let game = "\tat net.minecraft.class_898.method_3954(class_898.java:145)\n";
    let other = "\tat com.example.other.Renderer.draw(Renderer.java:5)\n";
    let ours = "\tat knot//to.fenek.skins.invite.Invite.login(Invite.java:42)\n";
    let boom = "java.lang.NullPointerException: boom\n";
    // Drawing goes first, whatever calls of the game stand over it.
    assert_eq!(
        fault(&format!(
            "{boom}{game}\tat to.fenek.skins.game.WavyCape.draw(WavyCape.java:42)\n{game}"
        )),
        Some(SkinsFault::Looks)
    );
    assert_eq!(fault(&format!("{boom}{ours}{game}")), Some(SkinsFault::Mod));
    assert_eq!(
        fault(&format!(
            "{boom}\tat net.minecraft.class_746.handler$zza000$fenekskins$tick(class_746.java:1)\n"
        )),
        Some(SkinsFault::Mod)
    );
    // Another mod threw under our frame, or in the cause below ours.
    assert_eq!(fault(&format!("{boom}{other}{ours}")), None);
    for handler in [
        "redirect",
        "modifyReturnValue",
        "modifyReceiver",
        "wrapMethod",
        "localvar",
        "args",
        "constant",
    ] {
        assert_eq!(
            fault(&format!(
                "{boom}\tat net.minecraft.class_746.{handler}$abc000$other$tick(class_746.java:1)\n{ours}"
            )),
            None,
            "{handler}"
        );
    }
    assert_eq!(
        fault(&format!(
            "java.lang.RuntimeException: outer\n{ours}Caused by: {boom}{other}\t... 3 more\n"
        )),
        None
    );
    // The guard stands around the game's own ticks, and the report's other parts do not count.
    for guard in [
        "knot//to.fenek.skins.game.GuardHooks.entity(GuardHooks.java:1)",
        "to.fenek.skins.game.GuardHooks$$Lambda/0x00007f0.run(Unknown Source)",
        "to.fenek.skins.game.TickableGuard.tick(TickableGuard.java:1)",
        "to.fenek.skins.game.GuardSwaps.tick(GuardSwaps.java:1)",
        "to.fenek.skins.game.GuardGame.tick(GuardGame.java:1)",
        "to.fenek.skins.guard.Guard.run(Guard.java:1)",
        "net.minecraft.class_638.redirect$zza000$fenekskins$guardEntity(class_638.java:1)",
    ] {
        assert_eq!(
            fault(&format!("{boom}{game}\tat {guard}\n{game}")),
            None,
            "{guard}"
        );
    }
    assert_eq!(fault(&format!("{boom}{game}")), None);
}

/// Memory, the graphics card and the disk keep their own window, and so does a game whose
/// caught error of ours stands far above its end.
#[test]
fn a_cause_of_its_own_is_not_the_skins_mods_fault() {
    let ours = "\tat to.fenek.skins.game.GlowLayer.draw(GlowLayer.java:42)\n";
    let d = report(&format!(
        "---- Minecraft Crash Report ----\nDescription: Rendering entity in world\n\n\
         java.lang.OutOfMemoryError: Java heap space\n{ours}"
    ));
    assert_eq!(d.kind, CrashKind::OutOfMemory);
    assert!(d.ours);
    assert_eq!(d.skins_fault, None);

    let ended = |after: usize| {
        let mut lines = vec![
            "java.lang.NullPointerException: boom".to_owned(),
            ours.trim_end().to_owned(),
        ];
        lines.extend((0..after).map(|i| format!("[Render thread/INFO]: line {i}")));
        diagnose(&input(failed(1), &lines))
            .expect("diagnosis")
            .skins_fault
    };
    assert_eq!(ended(3), Some(SkinsFault::Looks));
    assert_eq!(ended(100), None);
}

#[test]
fn our_own_code_in_a_stack_is_marked_and_grouped_apart() {
    let ours = report(
        "---- Minecraft Crash Report ----\nDescription: Rendering entity in world\n\n\
         java.lang.NullPointerException: skin texture\n\
         \tat to.fenek.skins.render.SkinLayer.draw(SkinLayer.java:42)\n\
         \tat net.minecraft.client.renderer.entity.PlayerRenderer.render(PlayerRenderer.java:1)\n",
    );
    assert!(ours.ours);
    assert!(ours.signature.contains(":ours,"), "{}", ours.signature);
    let mixin = report(
        "---- Minecraft Crash Report ----\nDescription: Ticking entity\n\n\
         java.lang.IllegalStateException: boom\n\
         \tat net.minecraft.world.entity.Entity.handler$zza000$fenekskins$tick(Entity.java:1)\n",
    );
    assert!(mixin.ours);
    // The skins mod in the list of loaded mods is no sign: it is in most games.
    let theirs = report(
        "---- Minecraft Crash Report ----\nDescription: Ticking entity\n\n\
         java.lang.NullPointerException: crow\n\
         \tat com.github.alexthe666.alexsmobs.entity.EntityCrow.tick(EntityCrow.java:1)\n\
         -- System Details --\n\tMod List: \n\t\tfenekskins-fabric-1.21-0.8.3.jar |Fenek Skins |fenekskins |0.8.3\n",
    );
    assert!(!theirs.ours);
    assert!(!theirs.signature.contains("ours"), "{}", theirs.signature);
    // NeoForge notes every Mixin applied to a frame's class: ours on Minecraft is no sign.
    let noted = report(
        "---- Minecraft Crash Report ----\nDescription: Ticking screen\n\n\
         java.lang.UnsupportedOperationException: null\n\
         \tat java.base/java.util.ImmutableCollections.uoe(ImmutableCollections.java:142) ~[?:?] {}\n\
         \tat TRANSFORMER/neoforge@21.9.16-beta/net.neoforged.neoforge.client.gui.ModListScreen.tick(ModListScreen.java:316) ~[neoforge-21.9.16-beta-universal.jar:?] {}\n\
         \tat TRANSFORMER/minecraft@1.21.9/net.minecraft.client.Minecraft.tick(Minecraft.java:1820) [client-1.21.9-srg.jar:?] {neoforge:mixin[APP:fenekskins.mixins.json:RestartMixin from mod fenekskins]}\n",
    );
    assert!(!noted.ours, "{}", noted.signature);
}

// ------------------------------------------------- crash report kinds ----

fn report(text: &str) -> CrashDiagnosis {
    diagnose(&CrashInput {
        crash_report: Some(RunFile {
            name: "crash-server.txt",
            text,
        }),
        ..input(failed(-1), &[])
    })
    .expect("diagnosis")
}

#[test]
fn ticking_entity_offers_backups() {
    let d = report(
        "---- Minecraft Crash Report ----\nDescription: Ticking entity\n\njava.lang.NullPointerException: Cannot invoke \"Object.hashCode()\"\n\n\
         -- Head --\nThread: Server thread\nSuspected Mod: \n\tAlex's Mobs (alexsmobs), Version: 1.22.8\n\t\tat TRANSFORMER/alexsmobs@1.22.8/com.github.alexthe666.alexsmobs.entity.EntityCrow.tick(EntityCrow.java:1)\n\
         -- Entity being ticked --\nDetails:\n\tEntity Type: alexsmobs:crow (com.github.alexthe666.alexsmobs.entity.EntityCrow)\n\
         \tEntity's Exact location: 12.50, 64.00, -8.25\n",
    );
    assert_eq!(d.kind, CrashKind::TickingEntity);
    assert_eq!(detail(&d, "entity"), "alexsmobs:crow");
    assert_eq!(detail(&d, "position"), "12.50, 64.00, -8.25");
    assert_eq!(d.suspects, vec!["Alex's Mobs (alexsmobs)"]);
    assert_eq!(
        d.actions,
        vec![
            CrashAction::Backups,
            CrashAction::OpenCrashReports,
            CrashAction::OpenMods
        ]
    );
}

#[test]
fn ticking_block_entity() {
    let d = report(
        "Description: Ticking block entity\n\njava.lang.IllegalStateException: boom\n\n\
         -- Block entity being ticked --\nDetails:\n\tName: create:mechanical_press // com.simibubi.create.PressBlockEntity\n\
         \tBlock location: World: (100,70,-20), Section: (at 4,6,12 in 6,4,-2)\n",
    );
    assert_eq!(d.kind, CrashKind::TickingBlockEntity);
    assert_eq!(detail(&d, "block"), "create:mechanical_press");
}

#[test]
fn watchdog_and_debug_crash() {
    let hang = report(
        "Description: Watching Server\n\njava.lang.Error: ServerHangWatchdog detected that a single server tick took 60.00 seconds (should be max 0.05)\n",
    );
    assert_eq!(hang.kind, CrashKind::ServerHang);
    assert_eq!(detail(&hang, "seconds"), "60.00");
    let debug = report("Description: Manually triggered debug crash\n\njava.lang.Throwable\n");
    assert_eq!(debug.kind, CrashKind::DebugCrash);
}

#[test]
fn other_crash_report_names_category_and_transformer_suspects() {
    let d = report(
        "Description: Unexpected error\n\njava.lang.NullPointerException: boom\n\
         \tat net.minecraft.client.Minecraft.tick(Minecraft.java:1) ~[client.jar:?] {re:mixin,pl:mixin:APP:examplemod.mixins.json:MinecraftMixin,pl:mixin:A}\n\
         \tat com.example.Foo.bar(Foo.java:1) ~[examplemod-1.0.jar%23190!/:?] {}\n\
         \tat TRANSFORMER/examplemod@1.0/com.example.Foo.bar(Foo.java:1)\n",
    );
    assert_eq!(d.kind, CrashKind::GameCrash);
    assert_eq!(detail(&d, "description"), "Unexpected error");
    assert_eq!(
        detail(&d, "exception"),
        "java.lang.NullPointerException: boom"
    );
    assert_eq!(d.suspects, vec!["examplemod"]);
}

// ---------------------------------------------- exit codes and signals ----

#[test]
fn windows_exit_codes() {
    for (code, kind) in [
        (-805_306_369, CrashKind::NotResponding),
        (-1_073_741_819, CrashKind::NativeCrash),
        (-1_073_740_791, CrashKind::NativeCrash),
        (-1_073_741_571, CrashKind::NativeCrash),
        (-1_073_740_777, CrashKind::Overlay),
        (-1_073_741_515, CrashKind::BrokenInstallation),
        (1, CrashKind::Unknown),
    ] {
        let d = run(code, "");
        assert_eq!(d.kind, kind, "{code}");
        assert_eq!(detail(&d, "suggested"), "", "{code}");
        assert_eq!(detail(&d, "exitCode"), code.to_string());
    }
}

#[test]
fn unix_signals() {
    for (signal, kind) in [
        (9, CrashKind::Killed),
        (15, CrashKind::Terminated),
        (11, CrashKind::NativeCrash),
    ] {
        let d = diagnose(&input(
            ExitInfo {
                code: None,
                signal: Some(signal),
            },
            &[],
        ))
        .expect("diagnosis");
        assert_eq!(d.kind, kind, "{signal}");
        assert_eq!(detail(&d, "signal"), signal.to_string());
        assert!(!d.details.contains_key("exitCode"));
    }
}

#[test]
fn clean_exit_needs_no_explanation() {
    let lines = output("[Render thread/INFO]: Stopping!");
    assert_eq!(diagnose(&input(failed(0), &lines)), None);
    // A familiar message alone does not turn a clean exit into a crash.
    let lines = output("Skipping jar. File mods/a.jar is a Fabric mod and cannot be loaded");
    assert_eq!(diagnose(&input(failed(0), &lines)), None);
}

#[test]
fn closing_an_old_game_window_is_no_crash() {
    // 1.5.2: the window listener prints this and exits with code 1.
    let lines = output(
        "2026-10-22 04:22:00 [CLIENT] [INFO] [CHAT] Saved screenshot\nSomeone is closing me!\nAL lib: (EE) alc_cleanup: 1 device not closed",
    );
    assert!(closed_by_its_window(failed(1), &lines));
    assert_eq!(diagnose(&input(failed(1), &lines)), None);
    // Another code, or the line long before the end, is still a failure.
    assert!(!closed_by_its_window(failed(2), &lines));
    let mut early = lines.clone();
    early.extend((0..20).map(|i| format!("line {i}")));
    assert!(!closed_by_its_window(failed(1), &early));
    assert!(diagnose(&input(failed(1), &early)).is_some());
}

#[test]
fn closing_the_oldest_game_window_is_no_crash() {
    // Classic to Alpha 1.0: launchwrapper's frame exits with code 1 without a word;
    // the launcher's tweaker prints its line first.
    let lines = output(
        "Starting up SoundSystem...\nOpenAL initialized.\nLauncher: the game window was closed\nAL lib: (EE) alc_cleanup: 1 device not closed",
    );
    assert!(closed_by_its_window(failed(1), &lines));
    assert_eq!(diagnose(&input(failed(1), &lines)), None);
    // Classic's exit hangs on Windows; the tweaker ends it with the same code.
    let halted = output(
        "OpenAL initialized.\nLauncher: the game window was closed\nLauncher: the game did not end after its window closed; ended",
    );
    assert!(closed_by_its_window(failed(1), &halted));
    assert_eq!(diagnose(&input(failed(1), &halted)), None);
    // Without the line, code 1 is a failure, as a start that threw is.
    let silent = output("Starting up SoundSystem...\nOpenAL initialized.");
    assert!(!closed_by_its_window(failed(1), &silent));
    assert!(diagnose(&input(failed(1), &silent)).is_some());
}

#[test]
fn evidence_is_short() {
    let long = format!(
        "java.lang.OutOfMemoryError: Java heap space {}",
        "x".repeat(1000)
    );
    let d = run(1, &long);
    assert!(d.evidence[0].chars().count() <= MAX_EVIDENCE_CHARS + 1);
}

#[test]
fn log4j_wrapping_is_removed() {
    let d = run(
        1,
        "<log4j:Event logger=\"x\" level=\"ERROR\">\n  <log4j:Message><![CDATA[Exception: java.lang.OutOfMemoryError: Java heap space]]></log4j:Message>\n</log4j:Event>",
    );
    assert_eq!(
        d.evidence,
        vec!["Exception: java.lang.OutOfMemoryError: Java heap space"]
    );
}

#[test]
fn serialized_names() {
    let d = run(1, "java.lang.OutOfMemoryError: Java heap space");
    let json = serde_json::to_value(&d).expect("json");
    assert_eq!(json["kind"], "out_of_memory");
    assert_eq!(json["actions"][0], "memory_settings");
    assert!(json.get("evidence").is_some());
}

// ------------------------------------- loader message templates ----
// From the loaders' own message files: Fabric's Messages.properties, Quilt's
// quilt_loader.properties, Forge's and NeoForge's lang/en_us.json.

fn asked(text: &str) -> CrashDiagnosis {
    let lines = output(text);
    let exit = ExitInfo {
        code: None,
        signal: Some(9),
    };
    diagnose(&CrashInput {
        console_question: true,
        ..input(exit, &lines)
    })
    .expect("diagnosis")
}

#[test]
fn quilt_duplicate_lists_the_files() {
    // Reproduced: Sodium twice under two file names on Quilt.
    let d = run(1, include_str!("fixtures/quilt-duplicate.log"));
    assert_eq!(d.kind, CrashKind::DuplicateMods);
    assert_eq!(detail(&d, "modId"), "sodium");
    assert_eq!(
        detail(&d, "files"),
        "sodium-fabric-0.8.13+mc1.21.1.jar, sodium-copy.jar"
    );
}

#[test]
fn neoforge_missing_dependency() {
    // Reproduced: Supplementaries without Moonlight Lib on NeoForge 21.1 (the
    // error screen's clean exit counts with its crash report; see above).
    let d = run(1, include_str!("fixtures/neoforge-missing-dependency.log"));
    assert_eq!(d.kind, CrashKind::MissingDependency);
    assert_eq!(detail(&d, "mod"), "supplementaries");
    assert_eq!(detail(&d, "dependency"), "moonlight");
}

#[test]
fn forge_52_missing_dependency() {
    // Reproduced: Biomes O' Plenty without GlitchCore and TerraBlender on Forge
    // 52.0.57; the first unmet requirement stands for both.
    let d = run(1, include_str!("fixtures/forge-52-missing-dependency.log"));
    assert_eq!(d.kind, CrashKind::MissingDependency);
    assert_eq!(detail(&d, "mod"), "biomesoplenty");
    assert_eq!(detail(&d, "dependency"), "glitchcore");
    assert_eq!(detail(&d, "count"), "2");
}

#[test]
fn an_old_forge_mod_without_the_mod_that_brings_mixin() {
    let log = |game: &str| {
        format!(
            "[main/INFO] FML: Forge Mod Loader version 14.23.5.2860 for Minecraft {game} loading\n\
             [main/INFO] FML: Loading tweaker org.spongepowered.asm.launch.MixinTweaker from BedBreakBegone-1.0.2.jar\n\
             [main/INFO] LaunchWrapper: Loading tweak class name org.spongepowered.asm.launch.MixinTweaker\n\
             [main/ERROR] LaunchWrapper: Unable to launch\n\
             java.lang.ClassNotFoundException: org.spongepowered.asm.launch.MixinTweaker\n\
             \tat java.net.URLClassLoader.findClass(URLClassLoader.java:387)"
        )
    };
    let d = run(1, &log("1.12.2"));
    assert_eq!(d.kind, CrashKind::MissingDependency);
    assert_eq!(detail(&d, "mod"), "BedBreakBegone-1.0.2.jar");
    assert_eq!(detail(&d, "dependency"), "MixinBooter");
    assert_eq!(detail(&d, "dependencyId"), "mixinbooter");
    assert_eq!(d.actions[0], CrashAction::UpdateMod);
    // MixinBooter starts at 1.8.
    let d = run(1, &log("1.7.10"));
    assert_eq!(detail(&d, "dependencyId"), "unimixins");
}

#[test]
fn neoforge_screen_texts_without_the_mod_id_table() {
    let d = run(
        1,
        "Error during pre-loading phase: Mod supplementaries requires moonlight 1.21.1-3.6.4 or above\nCurrently, moonlight is not installed",
    );
    assert_eq!(d.kind, CrashKind::MissingDependency);
    assert_eq!(detail(&d, "required"), "1.21.1-3.6.4 or above");
    assert!(!d.details.contains_key("found"));

    let d = run(
        1,
        "Mod create only supports flywheel between 1.0 and 2.0 (exclusive)\nCurrently, flywheel is 0.6.9",
    );
    assert_eq!(d.kind, CrashKind::WrongDependencyVersion);
    assert_eq!(detail(&d, "found"), "0.6.9");

    let d = run(
        1,
        "Mod jei requires minecraft 1.21.1\nCurrently, minecraft is 26.3",
    );
    assert_eq!(d.kind, CrashKind::WrongMinecraftVersion);
    assert_eq!(detail(&d, "required"), "1.21.1");
    assert_eq!(detail(&d, "found"), "26.3");

    let d = run(
        1,
        "Mod embeddium is incompatible with sodium any\nCurrently, sodium is 0.6.0",
    );
    assert_eq!(d.kind, CrashKind::IncompatibleMods);
    assert_eq!(detail(&d, "dependency"), "sodium");

    let d = run(
        1,
        "Mod geckolib requires neoforge 21.1.200 or above\nCurrently, neoforge is 21.1.77",
    );
    assert_eq!(d.kind, CrashKind::LoaderTooOld);
    assert!(d.actions.contains(&CrashAction::LoaderSettings));

    let d = run(
        1,
        "Mod jei is present in multiple files: jei-a.jar, jei-b.jar",
    );
    assert_eq!(d.kind, CrashKind::DuplicateMods);
    assert_eq!(detail(&d, "modId"), "jei");
    assert_eq!(detail(&d, "files"), "jei-a.jar, jei-b.jar");
}

#[test]
fn fabric_version_phrases() {
    let d = run(
        1,
        "\t - Mod 'Create' (create) 6.0.8 requires any version after 1.0 of mod 'Flywheel' (flywheel), but only the wrong versions are present: 0.6.9, 0.6.10!",
    );
    assert_eq!(d.kind, CrashKind::WrongDependencyVersion);
    assert_eq!(detail(&d, "required"), "any version after 1.0");
    assert_eq!(detail(&d, "found"), "0.6.9, 0.6.10");

    let d = run(
        1,
        "\t - Mod 'Iris' (iris) 1.8.0 requires any 0.6.x version of sodium, which is missing!",
    );
    assert_eq!(d.kind, CrashKind::MissingDependency);
    assert_eq!(detail(&d, "required"), "any 0.6.x version");

    let d = run(
        1,
        "\t - Mod 'Mod Menu' (modmenu) 11.0.0 requires any version of fabric-api, which is missing!",
    );
    assert_eq!(d.kind, CrashKind::MissingDependency);
    assert!(!d.details.contains_key("required"));

    let d = run(
        1,
        "\t - Mod 'Some Mod' (somemod) 1.0 requires version 1.0 or later of mod 'Server Lib' (serverlib), which is disabled for this environment (client/server only)!",
    );
    assert_eq!(d.kind, CrashKind::WrongDependencyVersion);
    assert_eq!(detail(&d, "dependency"), "Server Lib");

    let d = run(
        1,
        "\t - Mod 'Iris' (iris) 1.8.0 is incompatible with any version before 0.6 of mod 'Sodium' (sodium), yet a conflicting version is present: 0.5.11!",
    );
    assert_eq!(d.kind, CrashKind::IncompatibleMods);
    assert_eq!(detail(&d, "dependency"), "Sodium");
}

#[test]
fn quilt_titles() {
    let d = run(
        1,
        "GeckoLib 4 requires version 1.20.1 of Minecraft, but only a different version is present: 1.21.1",
    );
    assert_eq!(d.kind, CrashKind::WrongMinecraftVersion);
    assert_eq!(detail(&d, "required"), "1.20.1");
    assert_eq!(detail(&d, "found"), "1.21.1");

    let d = run(
        1,
        "Create transitively requires at least version 1.0 or any newer version of flywheel, which is missing!",
    );
    assert_eq!(d.kind, CrashKind::MissingDependency);
    assert_eq!(detail(&d, "mod"), "Create");
    assert_eq!(
        detail(&d, "required"),
        "at least version 1.0 or any newer version"
    );

    let d = run(
        1,
        "Sodium Extra requires any version of Quilt Loader, but only different versions are present!",
    );
    assert_eq!(d.kind, CrashKind::LoaderTooOld);

    let d = run(
        1,
        "Iris breaks with all versions below 0.6 of Sodium, but an incompatible version is present: 0.5.11",
    );
    assert_eq!(d.kind, CrashKind::IncompatibleMods);
    assert_eq!(detail(&d, "mod"), "Iris");
    assert_eq!(detail(&d, "dependency"), "Sodium");

    let d = run(1, "Duplicate mod: sodium");
    assert_eq!(d.kind, CrashKind::DuplicateMods);
    assert_eq!(detail(&d, "modId"), "sodium");

    let d = run(
        1,
        "Broken zip file: sodium-fabric.jar\nFailed to read as a zip: <mods>/sodium-fabric.jar",
    );
    assert_eq!(d.kind, CrashKind::CorruptModFile);
}

#[test]
fn mods_for_other_loaders_are_noted() {
    let d = run(
        1,
        "Skipping jar. File mods/JustEnoughResources-Forge-1.21.1-1.6.0.17.jar is for Minecraft Forge or an older version of NeoForge, and cannot be loaded\njava.lang.OutOfMemoryError: Java heap space",
    );
    assert_eq!(d.kind, CrashKind::OutOfMemory);
    assert_eq!(d.notes[0].kind, CrashKind::ModForOtherLoader);
    assert_eq!(
        d.notes[0].details.get("file").map(String::as_str),
        Some("JustEnoughResources-Forge-1.21.1-1.6.0.17.jar")
    );
    assert_eq!(
        d.notes[0].details.get("loader").map(String::as_str),
        Some("Forge")
    );

    let d = run(
        1,
        "Found 2 Forge mods.\njava.lang.OutOfMemoryError: Java heap space",
    );
    assert_eq!(d.notes[0].kind, CrashKind::ModForOtherLoader);
    assert!(!d.notes[0].details.contains_key("file"));
}

// --------------------------------------------- unanswered console questions ----

#[test]
fn console_questions_are_recognized() {
    for line in [
        "y/n: ",
        "[O]kay/[C]ancel: ",
        "[Y]es/[N]o: ",
        "Continue? y/n",
    ] {
        assert!(is_console_question(line), "{line}");
    }
    for line in [
        "Loading 3 mods: y/n compat",
        "[Render thread/INFO]: Ready",
        "",
    ] {
        assert!(!is_console_question(line), "{line}");
    }
}

#[test]
fn neoforge_broken_jar_behind_a_console_question() {
    // Reproduced: a truncated mod jar on NeoForge 21.1; its loading window
    // failed and asked "y/n:" on the console without end.
    let d = asked(include_str!("fixtures/neoforge-corrupt-jar-question.log"));
    assert_eq!(d.kind, CrashKind::CorruptModFile);
    assert_eq!(detail(&d, "place"), "mods");
    assert_eq!(d.actions, vec![CrashAction::OpenMods]);
    assert_eq!(d.notes[0].kind, CrashKind::ConsoleQuestion);
}

#[test]
fn modpack_memory_check_behind_a_console_question() {
    // Reproduced: Prominence II with 1024 MiB asks "[O]kay/[C]ancel:".
    let d = asked(include_str!("fixtures/pack-memory-question.log"));
    assert_eq!(d.kind, CrashKind::PackNeedsMemory);
    assert_eq!(detail(&d, "memory"), "1024");
    assert_eq!(detail(&d, "required"), "4096");
    assert_eq!(d.actions, vec![CrashAction::MemorySettings]);
    assert_eq!(d.notes[0].kind, CrashKind::ConsoleQuestion);
}

#[test]
fn modpack_memory_check_without_explicit_threshold_suggests_more_heap() {
    let d = run(
        1,
        "[main/INFO] ardasettings: RAM allocated is not sufficient to run Ardacraft.",
    );
    assert_eq!(d.kind, CrashKind::PackNeedsMemory);
    assert_eq!(detail(&d, "memory"), "4096");
    assert_eq!(detail(&d, "required"), "6144");
    assert_eq!(d.actions, vec![CrashAction::MemorySettings]);
}

#[test]
fn unknown_console_question_shows_the_message_above_it() {
    let d = asked(
        "[main/INFO]: Starting\nSomething needs your attention.\nOpen the help page?\n[Y]es/[N]o: \n[Y]es/[N]o: ",
    );
    assert_eq!(d.kind, CrashKind::ConsoleQuestion);
    assert_eq!(
        d.evidence,
        vec![
            "[main/INFO]: Starting",
            "Something needs your attention.",
            "Open the help page?"
        ]
    );
}

#[test]
fn quilt_broken_jar() {
    // Reproduced: a truncated Sodium jar on Quilt.
    let d = run(1, include_str!("fixtures/quilt-corrupt-jar.log"));
    assert_eq!(d.kind, CrashKind::CorruptModFile);
    assert_eq!(detail(&d, "file"), "sodium-fabric-0.8.13+mc1.21.1.jar");
    assert_eq!(detail(&d, "place"), "mods");
}

// ------------------------------------------------- Forge for 1.12.2 ----

#[test]
fn legacy_forge_missing_dependency_after_its_error_screen() {
    // Reproduced: Tinkers' Construct without Mantle on Forge 14.23.5.2859. The
    // error screen writes no crash report; closing the game exits with 0.
    let d = run(
        0,
        include_str!("fixtures/forge-1.12.2-missing-dependency.log"),
    );
    assert_eq!(d.kind, CrashKind::MissingDependency);
    assert_eq!(detail(&d, "mod"), "Tinkers' Construct");
    assert_eq!(detail(&d, "dependency"), "mantle");
    assert_eq!(detail(&d, "required"), "[1.12-1.3.3.49,)");
    assert!(!d.details.contains_key("found"));
}

#[test]
fn legacy_forge_duplicate_after_its_error_screen() {
    // Reproduced: JEI twice under two file names on Forge 14.23.5.2859.
    let d = run(0, include_str!("fixtures/forge-1.12.2-duplicate.log"));
    assert_eq!(d.kind, CrashKind::DuplicateMods);
    assert_eq!(detail(&d, "modId"), "jei");
    assert_eq!(
        detail(&d, "files"),
        "jei_1.12.2-4.22.0.1036.jar, jei-1.12.2-copy.jar"
    );
}

#[test]
fn legacy_forge_wrong_dependency_version() {
    let d = run(
        0,
        "net.minecraftforge.fml.common.MissingModsException: Mod jeresources (Just Enough Resources) requires [jei@[4.15.0,)]\n\tunknown : need [4.15.0,): have 4.8.5",
    );
    assert_eq!(d.kind, CrashKind::WrongDependencyVersion);
    assert_eq!(detail(&d, "found"), "4.8.5");
}

/// Reproduced: games that loaded and were closed by the player: NeoForge keeping one of
/// two equal jars, NeoForge warning about a Forge mod (the player went on), Forge 52 with
/// JEI.
const NORMAL_GAMES: [&str; 3] = [
    include_str!("fixtures/clean-neoforge-same-mod-twice.log"),
    include_str!("fixtures/clean-neoforge-forge-mod-warning.log"),
    include_str!("fixtures/clean-forge-normal-game.log"),
];

#[test]
fn clean_exits_of_normal_games_stay_unexplained() {
    for text in NORMAL_GAMES {
        let lines = output(text);
        assert_eq!(diagnose(&input(failed(0), &lines)), None);
    }
}

/// A pattern of the server's list that is too wide would blame a mod in a healthy game.
#[test]
fn no_pattern_of_our_list_fits_a_normal_game() {
    use crash_analyze::{bundled_patterns, diagnose_text_with};
    let blames = |entry: &CrashPattern, text: &str| {
        let list = std::slice::from_ref(entry);
        diagnose_text_with(text, list) != diagnose_text_with(text, &[])
    };
    for text in NORMAL_GAMES {
        for entry in bundled_patterns() {
            assert!(!blames(entry, text), "too wide: {}", entry.pattern);
        }
        // The check sees one that is.
        let wide = CrashPattern {
            kind: "mod_failed_to_load".to_owned(),
            pattern: ".".to_owned(),
            r#mod: Some("sodium".to_owned()),
            ..CrashPattern::default()
        };
        assert!(blames(&wide, text));
    }
}

#[test]
fn memory_set_in_the_jvm_options_is_named_with_its_fix() {
    // The game test's crash scenarios: the options win over the memory setting.
    let oom = output("Exception in thread \"main\" java.lang.OutOfMemoryError: Java heap space");
    let options = [
        "-Xms48M".to_owned(),
        "-Xmx96M".to_owned(),
        "-Dx=1".to_owned(),
    ];
    let d = diagnose(&CrashInput {
        max_heap_mib: 2048,
        recommended_heap_mib: Some(3072),
        jvm_options: &options,
        ..input(failed(1), &oom)
    })
    .expect("diagnosis");
    assert_eq!(d.kind, CrashKind::OutOfMemory);
    assert_eq!(detail(&d, "options"), "-Xms48M -Xmx96M");
    assert_eq!(detail(&d, "memory"), "96");
    assert_eq!(detail(&d, "suggested"), "3072");
    assert_eq!(d.actions, vec![CrashAction::JavaSettings]);
    // Only a start size in the options: the memory setting still ran out.
    let start = ["-Xms1g".to_owned()];
    let d = diagnose(&CrashInput {
        max_heap_mib: 2048,
        jvm_options: &start,
        ..input(failed(1), &oom)
    })
    .expect("diagnosis");
    assert!(!d.details.contains_key("options"));
    assert_eq!(detail(&d, "memory"), "2048");
    assert_eq!(d.actions, vec![CrashAction::MemorySettings]);

    let heap = output(
        "Error occurred during initialization of VM\nInitial heap size set to a larger value than the maximum heap size",
    );
    let options = ["-Xms4G".to_owned(), "-XX:MaxHeapSize=1073741824".to_owned()];
    let d = diagnose(&CrashInput {
        max_heap_mib: 2048,
        jvm_options: &options,
        ..input(failed(1), &heap)
    })
    .expect("diagnosis");
    assert_eq!(d.kind, CrashKind::HeapUnavailable);
    assert_eq!(detail(&d, "options"), "-Xms4G -XX:MaxHeapSize=1073741824");
    assert_eq!(detail(&d, "memory"), "1024");
    assert_eq!(d.actions, vec![CrashAction::JavaSettings]);
}

#[test]
fn junk_memory_options_are_not_taken_for_memory() {
    let options: Vec<String> = [
        "-Xmx",
        "-Xmx99999999999999999999G",
        "-Xmx1Q",
        "-Xmx8G -Xmx1G",
        "-XX:MaxHeapSize=",
        "-Xss4M",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    let (shown, max) = heap_options(&options);
    assert!(shown.is_empty());
    assert_eq!(max, None);
    let big = ["-Xmx999999999999999T".to_owned()];
    assert_eq!(heap_options(&big).1, Some(u32::MAX));
    let many: Vec<String> = (1..=9).map(|n| format!("-Xmx{n}G")).collect();
    let (shown, max) = heap_options(&many);
    assert_eq!(shown.len(), 4);
    assert_eq!(max, Some(9 * 1024));
}

#[test]
fn androids_reason_names_a_phones_crash_by_memory_driver_or_signal() {
    use super::super::phone::PhoneExit;
    let exit = |reason: &str, signal: i32, frames: &[&str]| PhoneExit {
        reason: reason.to_owned(),
        signal,
        frames: frames.iter().map(|f| (*f).to_owned()).collect(),
        ..PhoneExit::default()
    };
    let killed = || Some(diagnosis(CrashKind::Killed, &[], Vec::new()));

    let memory = on_phone(killed(), Some(&exit("low_memory", 0, &[])), 2048, None).expect("memory");
    assert_eq!(memory.kind, CrashKind::PhoneMemory);
    assert_eq!(
        memory.details.get("memory").map(String::as_str),
        Some("2048")
    );
    assert_eq!(
        memory.details.get("android").map(String::as_str),
        Some("low_memory")
    );
    assert_eq!(memory.actions, vec![CrashAction::MemorySettings]);

    let frames = ["?", "libGLESv2_adreno.so", "libjvm.so"];
    let driver =
        on_phone(None, Some(&exit("crash_native", 11, &frames)), 2048, None).expect("driver");
    assert_eq!(driver.kind, CrashKind::PhoneGraphics);
    // The statistics server takes a signature only under its own cause's name.
    assert!(
        driver.signature.starts_with("phone_graphics:"),
        "{}",
        driver.signature
    );
    assert_eq!(
        driver.details.get("vendor").map(String::as_str),
        Some("adreno")
    );
    assert_eq!(
        driver.details.get("module").map(String::as_str),
        Some("libGLESv2_adreno.so")
    );

    let jvm = on_phone(
        killed(),
        Some(&exit("crash_native", 11, &["?", "libjvm.so"])),
        2048,
        None,
    )
    .expect("native");
    assert_eq!(jvm.kind, CrashKind::PhoneCrash);
    assert_eq!(
        jvm.details.get("signal").map(String::as_str),
        Some("SIGSEGV")
    );
    assert_eq!(
        jvm.details.get("module").map(String::as_str),
        Some("libjvm.so")
    );
    // A call Android refuses apps, made through a mod's JNA.
    let refused = on_phone(
        killed(),
        Some(&exit("crash_native", 31, &["libc.so", "libjnidispatch.so"])),
        2048,
        None,
    )
    .expect("native");
    assert_eq!(
        refused.details.get("signal").map(String::as_str),
        Some("SIGSYS")
    );
    // A signal without a name and frames without one leave no detail behind.
    let bare = on_phone(None, Some(&exit("crash_native", 63, &["?"])), 2048, None).expect("bare");
    assert_eq!(bare.kind, CrashKind::PhoneCrash);
    assert!(!bare.details.contains_key("signal") && !bare.details.contains_key("module"));

    // A cause the game's own output names stays; the computer's words become the phone's.
    let mixin = Some(diagnosis(CrashKind::MixinFailed, &[], Vec::new()));
    let kept = on_phone(mixin, Some(&exit("crash", 0, &[])), 2048, None).expect("kept");
    assert_eq!(kept.kind, CrashKind::MixinFailed);
    let system = Some(diagnosis(CrashKind::SystemMemory, &[], Vec::new()));
    let system = on_phone(system, None, 2048, None).expect("system");
    assert_eq!(system.kind, CrashKind::PhoneMemory);
    assert!(
        system.signature.starts_with("phone_memory:"),
        "{}",
        system.signature
    );
    assert!(
        jvm.signature.starts_with("phone_crash:"),
        "{}",
        jvm.signature
    );
    // A reason that says nothing more keeps the exit's own cause, and nothing stays nothing.
    let user = on_phone(killed(), Some(&exit("user", 0, &[])), 2048, None).expect("user");
    assert_eq!(user.kind, CrashKind::Killed);
    assert!(on_phone(None, Some(&exit("other", 0, &[])), 2048, None).is_none());
    assert!(on_phone(None, None, 2048, None).is_none());
}

#[test]
fn a_phone_asks_for_no_more_memory_than_its_own_share() {
    let oom = |area: &str, memory: &str| {
        Some(diagnosis(
            CrashKind::OutOfMemory,
            &[
                ("area", area.to_owned()),
                ("memory", memory.to_owned()),
                ("suggested", "3072".to_owned()),
            ],
            Vec::new(),
        ))
    };
    // A heap set lower than the phone's share goes back up to it, never past it.
    let low = on_phone(oom("Java heap space", "512"), None, 512, Some(1024)).expect("low");
    assert_eq!(
        low.details.get("suggested").map(String::as_str),
        Some("1024")
    );
    // A heap at its share already asks for nothing: no number, so no button.
    let full = on_phone(oom("Java heap space", "1024"), None, 1024, Some(1024)).expect("full");
    assert_eq!(full.kind, CrashKind::OutOfMemory);
    assert!(!full.details.contains_key("suggested"));
    // Running out of something more memory does not fix asks for nothing either.
    for area in [
        "Metaspace",
        "Compressed class space",
        "Requested array size exceeds VM limit",
    ] {
        let other = on_phone(oom(area, "512"), None, 512, Some(1024)).expect(area);
        assert!(!other.details.contains_key("suggested"), "{area}");
    }
    // A heap from the installation's JVM options is pointed back to the phone's share.
    let mut options = oom("Java heap space", "4096").expect("options");
    options
        .details
        .insert("options".to_owned(), "-Xmx4G".to_owned());
    let options = on_phone(Some(options), None, 4096, Some(1024)).expect("options");
    assert_eq!(
        options.details.get("suggested").map(String::as_str),
        Some("1024")
    );
}

#[test]
fn a_phone_game_with_no_reason_from_android_is_not_said_to_be_force_closed() {
    use super::super::phone::PhoneExit;
    let exit = |reason: &str, signal: i32| PhoneExit {
        reason: reason.to_owned(),
        signal,
        ..PhoneExit::default()
    };
    let killed = || Some(diagnosis(CrashKind::Killed, &[], Vec::new()));
    let gone = on_phone(killed(), None, 2048, Some(1024)).expect("gone");
    assert_eq!(gone.kind, CrashKind::Unknown);
    assert_eq!(gone.signature, "unknown:android=none");
    // A kill Android names keeps its words.
    let named = on_phone(killed(), Some(&exit("signaled", 9)), 2048, None).expect("named");
    assert_eq!(named.kind, CrashKind::Killed);
    assert!(
        named.signature.contains("android=signaled"),
        "{}",
        named.signature
    );
    // Android's measure of the game goes into the details, not the signature.
    let measured = PhoneExit {
        reason: "low_memory".to_owned(),
        pss_mib: 1400,
        rss_mib: 1500,
        importance: "foreground_service".to_owned(),
        ..PhoneExit::default()
    };
    let memory = on_phone(killed(), Some(&measured), 1024, Some(1024)).expect("memory");
    assert_eq!(
        memory.details.get("exitPss").map(String::as_str),
        Some("1400")
    );
    assert_eq!(
        memory.details.get("exitRss").map(String::as_str),
        Some("1500")
    );
    assert_eq!(
        memory.details.get("importance").map(String::as_str),
        Some("foreground_service")
    );
    assert_eq!(memory.signature, "phone_memory:android=low_memory");
}

#[test]
fn a_26_2_graphics_crash_names_the_backend_it_failed_on() {
    // Held to Vulkan by the argument: the game does not try OpenGL.
    let d = run(
        0,
        "[Render thread/WARN]: Graphics backend forced to vulkan by launch argument, in-game preferred graphics backend setting is ignored\n\
         [Render thread/ERROR]: Failed to create window: No supported graphics backend was found.\n\
         \x20 Failed to create backend Vulkan: Vulkan is not supported",
    );
    assert_eq!(d.kind, CrashKind::OpenglUnsupported);
    assert_eq!(detail(&d, "backend"), "vulkan");
    // A driver crash after the game said what it runs on.
    let lines = output(
        "[Render thread/INFO]: Using graphics backend OpenGL, using drivers: 4.6.0 NVIDIA 591.44",
    );
    let text = hs_err("C  [nvoglv64.dll+0xabcdef]");
    let d = diagnose(&CrashInput {
        jvm_error: Some(RunFile {
            name: "hs_err_pid4242.log",
            text: &text,
        }),
        ..input(failed(-1_073_741_819), &lines)
    })
    .expect("diagnosis");
    assert_eq!(d.kind, CrashKind::GraphicsDriver);
    assert_eq!(detail(&d, "backend"), "opengl");
    // Chat that repeats the words, a junk word, or no words: no backend.
    for text in [
        "[Render thread/INFO]: [System] [CHAT] <Bob> Using graphics backend Vulkan, x\n\
         Failed to create window: No supported graphics backend was found.",
        "Graphics backend forced to metal by launch argument\n\
         Failed to create window: No supported graphics backend was found.",
        "Failed to create window: No supported graphics backend was found.",
    ] {
        let d = run(1, text);
        assert_eq!(d.kind, CrashKind::OpenglUnsupported, "{text}");
        assert_eq!(detail(&d, "backend"), "", "{text}");
    }
    // Another kind keeps no backend.
    let d = run(
        1,
        "[Render thread/INFO]: Using graphics backend Vulkan, using drivers: x\n\
         java.lang.OutOfMemoryError: Java heap space",
    );
    assert_ne!(d.kind, CrashKind::OpenglUnsupported);
    assert_eq!(detail(&d, "backend"), "");
}

// ----------------------------------------------- signed patterns ----

fn patterns(list: &[(&str, &str)]) -> Vec<CrashPattern> {
    list.iter()
        .map(|(kind, pattern)| CrashPattern {
            kind: (*kind).to_owned(),
            pattern: (*pattern).to_owned(),
            ..CrashPattern::default()
        })
        .collect()
}

/// The cause of `text` with this signed list, as the server writes it.
fn with_list(text: &str, list: serde_json::Value) -> CrashDiagnosis {
    let lines = output(text);
    let list = CrashPattern::read(&serde_json::json!({ "patterns": list }));
    diagnose_with(&input(failed(1), &lines), &list).expect("diagnosis")
}

fn with_patterns(code: i32, text: &str, list: &[(&str, &str)]) -> Option<CrashDiagnosis> {
    let lines = output(text);
    diagnose_with(&input(failed(code), &lines), &patterns(list))
}

const PLAIN_CRASH: &str = "Description: Unexpected error\n\njava.lang.NullPointerException: boom\n\
     \tat com.example.Foo.bar(Foo.java:1)\n";

#[test]
fn a_signed_pattern_names_a_cause_the_rules_did_not_find() {
    let d = with_patterns(
        1,
        "[main/INFO]: Loading\nnewdriver.dll: illegal instruction in glMagic\n",
        &[("graphics_driver", r"newdriver\.dll: illegal instruction")],
    )
    .expect("diagnosis");
    assert_eq!(d.kind, CrashKind::GraphicsDriver);
    assert!(d.evidence.iter().any(|l| l.contains("newdriver.dll")));
}

#[test]
fn a_signed_pattern_also_names_the_cause_behind_a_report() {
    let lines = output("newdriver.dll: illegal instruction\n");
    let d = diagnose_with(
        &CrashInput {
            crash_report: Some(RunFile {
                name: "crash-client.txt",
                text: PLAIN_CRASH,
            }),
            ..input(failed(-1), &lines)
        },
        &patterns(&[("graphics_driver", r"newdriver\.dll")]),
    )
    .expect("diagnosis");
    assert_eq!(d.kind, CrashKind::GraphicsDriver);
}

#[test]
fn a_report_without_a_pattern_keeps_its_category() {
    let lines = output("");
    let d = diagnose_with(
        &CrashInput {
            crash_report: Some(RunFile {
                name: "crash-client.txt",
                text: PLAIN_CRASH,
            }),
            ..input(failed(-1), &lines)
        },
        &patterns(&[("graphics_driver", r"newdriver\.dll")]),
    )
    .expect("diagnosis");
    assert_eq!(d.kind, CrashKind::GameCrash);
}

#[test]
fn built_in_rules_win_over_signed_patterns() {
    let text = include_str!("fixtures/java-too-old.log");
    let d = with_patterns(1, text, &[("disk_full", ".")]).expect("diagnosis");
    assert_eq!(d.kind, CrashKind::JavaTooOld);
}

#[test]
fn signed_patterns_name_only_detail_free_causes() {
    let text = "something strange happened\n";
    for kind in [
        "java_too_old",
        "wrong_dependency_version",
        "game_crash",
        "unknown",
        "GraphicsDriver",
        "",
        "no_such_kind",
    ] {
        let d = with_patterns(1, text, &[(kind, "strange")]).expect("diagnosis");
        assert!(!SIGNED_KINDS.contains(&d.kind), "{kind} gave {:?}", d.kind);
    }
}

#[test]
fn a_signed_pattern_names_the_mod_that_broke_the_game() {
    let line = "IllegalStateException: Sodium Extra cannot hook the renderer\n";
    let d = with_list(
        line,
        serde_json::json!([{ "kind": "mod_failed_to_load", "pattern": "Sodium Extra cannot hook",
            "mod": "sodium-extra" }]),
    );
    assert_eq!(d.kind, CrashKind::ModFailedToLoad);
    assert_eq!(detail(&d, "modId"), "sodium-extra");
    assert!(d.actions.contains(&CrashAction::OpenMods));

    // The log names it: a named group takes it from the line.
    let d = with_list(
        "render hook of <lithium> is gone\n",
        serde_json::json!([{ "kind": "mod_failed_to_load", "pattern": "hook of <(?P<mod>[^>]+)>" }]),
    );
    assert_eq!(detail(&d, "modId"), "lithium");

    // A line whose words are no ID does not hide the one below it.
    let d = with_list(
        "render hook of <Some Class> is gone\nrender hook of <lithium> is gone\n",
        serde_json::json!([{ "kind": "mod_failed_to_load", "pattern": "hook of <(?P<mod>[^>]+)>" }]),
    );
    assert_eq!(detail(&d, "modId"), "lithium");
    assert_eq!(d.evidence, ["render hook of <lithium> is gone"]);
}

#[test]
fn a_signed_pattern_names_the_mod_the_game_lacks() {
    let d = with_list(
        "example_mod wants library geckolib 4.7 or newer\n",
        serde_json::json!([{ "kind": "wrong_dependency_version",
            "pattern": r"(?P<mod>\w+) wants library (?P<needs>\w+) (?P<version>[\d.]+)" }]),
    );
    assert_eq!(d.kind, CrashKind::WrongDependencyVersion);
    assert_eq!(detail(&d, "modId"), "example_mod");
    assert_eq!(detail(&d, "dependencyId"), "geckolib");
    assert_eq!(detail(&d, "required"), "4.7");
    // The launcher offers the version from the catalog, as for its own rules.
    assert_eq!(d.actions.first(), Some(&CrashAction::UpdateMod));
}

#[test]
fn a_signed_pattern_about_a_mod_without_a_sound_id_is_skipped() {
    let text = "the mod <b>Bad Mod</b> broke\n";
    for entry in [
        serde_json::json!({ "kind": "mod_failed_to_load", "pattern": "broke" }),
        serde_json::json!({ "kind": "mod_failed_to_load", "pattern": "broke", "mod": "" }),
        serde_json::json!({ "kind": "mod_failed_to_load", "pattern": "broke", "mod": "../x" }),
        serde_json::json!({ "kind": "mod_failed_to_load", "pattern": "broke", "mod": 5 }),
        serde_json::json!({ "kind": "mod_failed_to_load", "pattern": "mod (?P<mod>.+) broke" }),
        serde_json::json!({ "kind": "missing_dependency", "pattern": "broke", "mod": "sodium" }),
        serde_json::json!({ "kind": "missing_dependency", "pattern": "broke", "needs": "sodium" }),
        serde_json::json!({ "kind": "mixin_failed", "pattern": "broke", "mod": "sodium" }),
    ] {
        let d = with_list(text, serde_json::json!([entry]));
        assert_eq!(d.kind, CrashKind::Unknown, "{entry}");
    }
}

#[test]
fn a_bad_or_huge_signed_pattern_is_skipped() {
    let text = "something strange happened\n";
    let huge = "(a{1000}){1000}|strange".to_owned();
    let d = with_patterns(
        1,
        text,
        &[
            ("disk_full", "(unclosed"),
            ("disk_full", &huge),
            ("overlay", "strange"),
        ],
    )
    .expect("diagnosis");
    assert_eq!(d.kind, CrashKind::Overlay);
}

#[test]
fn a_clean_exit_ignores_signed_patterns() {
    let lines = output("newdriver.dll: illegal instruction\n");
    let clean = ExitInfo {
        code: Some(0),
        signal: None,
    };
    assert!(
        diagnose_with(
            &input(clean, &lines),
            &patterns(&[("graphics_driver", "newdriver")])
        )
        .is_none()
    );
}

#[test]
fn the_repository_s_crash_patterns_compile_and_name_signed_causes() {
    let file: serde_json::Value =
        serde_json::from_str(include_str!("../../../../shared/crash-patterns.json")).unwrap();
    let list = file["patterns"].as_array().expect("patterns");
    let entries = CrashPattern::read(&file);
    assert_eq!(entries.len(), list.len(), "every entry is well formed");
    for entry in &entries {
        let kind = CrashKind::from_str_name(&entry.kind).expect(&entry.kind);
        let built = regex::RegexBuilder::new(&entry.pattern)
            .size_limit(256 * 1024)
            .dfa_size_limit(256 * 1024)
            .build()
            .expect(&entry.pattern);
        let named = |given: &Option<String>, group: &str| {
            given.is_some() || built.capture_names().flatten().any(|name| name == group)
        };
        assert!(
            SIGNED_KINDS.contains(&kind)
                || SIGNED_MOD_KINDS.contains(&kind) && named(&entry.r#mod, "mod")
                || SIGNED_NEEDS_KINDS.contains(&kind)
                    && named(&entry.r#mod, "mod")
                    && named(&entry.needs, "needs"),
            "{kind:?}"
        );
    }
}

#[test]
fn the_console_names_the_cause_mods_and_report() {
    let d = report(
        "---- Minecraft Crash Report ----\nDescription: Ticking entity\n\njava.lang.NullPointerException: Cannot invoke \"Object.hashCode()\"\n\n\
         -- Head --\nThread: Server thread\nSuspected Mod: \n\tAlex's Mobs (alexsmobs), Version: 1.22.8\n\t\tat TRANSFORMER/alexsmobs@1.22.8/com.github.alexthe666.alexsmobs.entity.EntityCrow.tick(EntityCrow.java:1)\n\
         -- Entity being ticked --\nDetails:\n\tEntity Type: alexsmobs:crow (com.github.alexthe666.alexsmobs.entity.EntityCrow)\n",
    );
    let line = d.console_line();
    assert!(
        line.starts_with("Crash: ticking_entity; mods: Alex's Mobs (alexsmobs)"),
        "{line}"
    );
    assert!(line.contains("; report crash-server.txt"), "{line}");
    // A run with nothing found besides the cause is the cause alone.
    let bare = CrashDiagnosis {
        suspects: Vec::new(),
        report: None,
        evidence: vec![" ".into(), "é".repeat(400)],
        ..d
    };
    let line = bare.console_line();
    assert!(
        line.starts_with("Crash: ticking_entity; shown by: é"),
        "{line}"
    );
    assert!(line.len() <= "Crash: ticking_entity; shown by: ".len() + 300);
}

#[test]
fn cross_platform_mod_native_unsatisfied_link_errors_are_diagnosed() {
    let fail = ExitInfo {
        code: Some(1),
        signal: None,
    };
    // 1. Android 16 KB page alignment failure (both Bionic message shapes).
    let align_log = output(
        "java.lang.UnsatisfiedLinkError: dlopen failed: \"/data/user/0/app/files/.physics/libphysx.so\" is not 16 KB aligned\n",
    );
    let align_alt = output(
        "java.lang.UnsatisfiedLinkError: /data/user/0/app/files/.physics/libphysx.so: dlopen failed: LOAD segment not aligned to 16 KB boundary\n",
    );
    for sample in [&align_log, &align_alt] {
        let d = diagnose(&input(fail, sample)).expect("android_align");
        assert_eq!(d.kind, CrashKind::ModFailedToLoad);
        assert_eq!(
            d.details.get("area").map(String::as_str),
            Some("android_align")
        );
        assert_eq!(
            d.details.get("module").map(String::as_str),
            Some("libphysx.so")
        );
        assert_eq!(d.details.get("modId").map(String::as_str), Some("physics"));
        assert_eq!(d.actions, vec![CrashAction::OpenMods]);
    }

    // 2. macOS Apple Silicon trying to load an Intel-only `.dylib`.
    let mac_log = output(
        "java.lang.UnsatisfiedLinkError: /Users/player/Library/Application Support/fenek/instances/modpack/.physx/libphysx_osx.dylib: dlopen(/Users/player/.../libphysx_osx.dylib, 0x0001): tried: '/Users/player/.../libphysx_osx.dylib' (mach-o file, but is an incompatible architecture (have 'x86_64', need 'arm64'))\n",
    );
    let d = diagnose(&input(fail, &mac_log)).expect("macos_arch");
    assert_eq!(d.kind, CrashKind::ModFailedToLoad);
    assert_eq!(
        d.details.get("area").map(String::as_str),
        Some("macos_arch")
    );
    assert_eq!(
        d.details.get("module").map(String::as_str),
        Some("libphysx_osx.dylib")
    );
    assert_eq!(d.details.get("have").map(String::as_str), Some("x86_64"));
    assert_eq!(d.details.get("need").map(String::as_str), Some("arm64"));
    assert_eq!(d.details.get("modId").map(String::as_str), Some("physx"));
    assert_eq!(d.actions, vec![CrashAction::OpenMods]);

    // 3. Windows ARM64 / wrong bitness mod `.dll`.
    let win_log = output(
        "java.lang.UnsatisfiedLinkError: C:\\Users\\player\\AppData\\Roaming\\fenek\\.voicechat\\opus_win.dll: %1 is not a valid Win32 application\n",
    );
    let d = diagnose(&input(fail, &win_log)).expect("platform_native win");
    assert_eq!(d.kind, CrashKind::ModFailedToLoad);
    assert_eq!(
        d.details.get("area").map(String::as_str),
        Some("platform_native")
    );
    assert_eq!(
        d.details.get("module").map(String::as_str),
        Some("opus_win.dll")
    );
    assert_eq!(
        d.details.get("modId").map(String::as_str),
        Some("voicechat")
    );
    assert_eq!(d.actions, vec![CrashAction::OpenMods]);

    // 4. LWJGL native failure MUST still diagnose as MissingNativeLibrary (Repair), not a mod.
    let lwjgl_log = output(
        "java.lang.UnsatisfiedLinkError: /Users/player/natives/liblwjgl.dylib: dlopen(...): (mach-o file, but is an incompatible architecture (have 'x86_64', need 'arm64'))\n",
    );
    let d = diagnose(&input(fail, &lwjgl_log)).expect("lwjgl falls through");
    assert_eq!(d.kind, CrashKind::MissingNativeLibrary);
    assert_eq!(d.actions, vec![CrashAction::Repair]);
}

#[test]
fn openjdk_nashorn_in_classpath_is_not_java_too_new() {
    // Forge 1.18+ ships `org/openjdk/nashorn/nashorn-core`; JNA dumps the full
    // classpath when a Windows-only native fails on Linux, which must not match `jdk/nashorn`.
    let lines = output(concat!(
        "java.lang.UnsatisfiedLinkError: Unable to load library 'imm32':\n",
        "\tSuppressed: java.io.IOException: Native library (linux-x86-64/libimm32.so) not found in resource path ",
        "(/root/shared/maven/org/openjdk/nashorn/nashorn-core/15.4/nashorn-core-15.4.jar:/root/shared/maven/net/java/dev/jna/jna/5.12.1/jna-5.12.1.jar)\n",
    ));
    let report = concat!(
        "---- Minecraft Crash Report ----\n",
        "Description: Initializing game\n\n",
        "java.lang.UnsatisfiedLinkError: Unable to load library 'imm32'\n",
        "\tat io.github.reserveword.imblocker.IMManager.<clinit>(IMManager.java:21) ~[IMBlocker_4.0.5+1.20.jar%23335!/:4.0.5] {re:classloading}\n",
    );
    let d = diagnose(&CrashInput {
        crash_report: Some(RunFile {
            name: "crash-client.txt",
            text: report,
        }),
        ..input(failed(255), &lines)
    })
    .expect("diagnosis");
    assert_ne!(d.kind, CrashKind::JavaTooNew);
    assert_eq!(d.kind, CrashKind::GameCrash);

    // Genuine removed JDK Nashorn class error must still diagnose as JavaTooNew.
    let real_nashorn = output(
        "java.lang.NoClassDefFoundError: jdk/nashorn/api/scripting/NashornScriptEngineFactory\n",
    );
    let d = diagnose(&input(failed(1), &real_nashorn)).expect("real nashorn");
    assert_eq!(d.kind, CrashKind::JavaTooNew);
}

#[test]
fn skipped_language_file_malformed_json_is_not_corrupt_config() {
    let lines = output(
        "[Render thread/WARN] net.minecraft.client.resources.language.ClientLanguage: \
         Skipped language file: jujutsucraft:lang/en_us.json \
         (com.google.gson.JsonSyntaxException: com.google.gson.stream.MalformedJsonException: \
         Unterminated object at line 526 column 49)\n",
    );
    let d = diagnose(&input(failed(1), &lines)).expect("diagnosis");
    assert_ne!(d.kind, CrashKind::CorruptConfig);
    assert_eq!(d.kind, CrashKind::Unknown);
}

#[test]
fn external_sigkill_ignores_earlier_nonfatal_stdout_warnings() {
    let sigkill = ExitInfo {
        code: None,
        signal: Some(9),
    };
    let sandbox = std::path::Path::new("/work/instances/abc/game");
    let lines = output(concat!(
        "[Render thread/WARN]: Skipped language file: mod:lang/en_us.json (com.google.gson.stream.MalformedJsonException: bad)\n",
        "[Render thread/WARN]: java.nio.file.AccessDeniedException: /etc/some-unrelated-file\n",
        "[Render thread/WARN]: Error loading config file optional.json\n",
    ));
    let d = diagnose(&CrashInput {
        sandbox: Some(sandbox),
        ..input(sigkill, &lines)
    })
    .expect("sigkill diagnosis");
    assert_eq!(d.kind, CrashKind::Killed);
    assert_eq!(detail(&d, "signal"), "9");

    // An explicit OutOfMemoryError before SIGKILL still diagnoses as OutOfMemory.
    let oom_lines = output(concat!(
        "[Render thread/WARN]: Error loading config file optional.json\n",
        "java.lang.OutOfMemoryError: Java heap space\n",
    ));
    let d = diagnose(&input(sigkill, &oom_lines)).expect("oom before sigkill");
    assert_eq!(d.kind, CrashKind::OutOfMemory);
}

#[test]
fn macos_sandbox_refusals_and_paths_with_spaces() {
    let own = std::path::Path::new(
        "/Users/someone/Library/Application Support/FenekData/instances/1/game",
    );
    // A locked file inside the game's own folder, whose path holds a space: not the
    // sandbox.
    let inside = output(
        "java.nio.file.AccessDeniedException: /Users/someone/Library/Application Support/FenekData/instances/1/game/options.txt",
    );
    let d = diagnose(&CrashInput {
        sandbox: Some(own),
        ..input(failed(1), &inside)
    })
    .expect("diagnosis");
    assert_eq!(d.kind, CrashKind::FileAccess);
    assert_eq!(detail(&d, "file"), "options.txt");
    // macOS's sandbox refuses with EPERM.
    for line in [
        "java.io.FileNotFoundException: /Users/someone/Documents/pack.zip (Operation not permitted)",
        "java.nio.file.FileSystemException: /Users/someone/Documents/pack.zip: Operation not permitted",
    ] {
        let lines = output(line);
        let d = diagnose(&CrashInput {
            sandbox: Some(own),
            ..input(failed(1), &lines)
        })
        .expect("diagnosis");
        assert_eq!(d.kind, CrashKind::SandboxDenied, "{line}");
        assert_eq!(detail(&d, "file"), "pack.zip");
    }
}

#[test]
fn macos_graphics_drivers() {
    for (frame, module, vendor) in [
        ("C  [AGXMetalG13X+0x1a2b3c]", "AGXMetalG13X", "apple"),
        (
            "C  [AppleMetalOpenGLRenderer+0x4f00]",
            "AppleMetalOpenGLRenderer",
            "apple",
        ),
        ("C  [GLEngine+0x2e1c]", "GLEngine", "apple"),
        ("C  [libGL.dylib+0x3100]", "libGL.dylib", "apple"),
        (
            "C  [libMoltenVK.dylib+0x9a00]",
            "libMoltenVK.dylib",
            "apple",
        ),
        (
            "C  [AMDRadeonX6000GLDriver+0x5c00]",
            "AMDRadeonX6000GLDriver",
            "amd",
        ),
        (
            "C  [AppleIntelKBLGraphicsGLDriver+0x7d00]",
            "AppleIntelKBLGraphicsGLDriver",
            "intel",
        ),
    ] {
        let d = native(frame);
        assert_eq!(d.kind, CrashKind::GraphicsDriver, "{frame}");
        assert_eq!(detail(&d, "module"), module);
        assert_eq!(detail(&d, "vendor"), vendor);
    }
    // Not a driver: a library whose name only starts alike.
    assert_eq!(driver_vendor("libGLFW.dylib"), None);
}

#[test]
fn dyld4_architecture_refusals_name_the_library() {
    let fail = failed(1);
    // dyld4 (macOS 13+ on Apple silicon) names two architectures it would take.
    let mod_log = output(
        "java.lang.UnsatisfiedLinkError: /Users/player/game/.physx/libphysx_osx.dylib: dlopen(/Users/player/game/.physx/libphysx_osx.dylib, 0x0001): tried: '/Users/player/game/.physx/libphysx_osx.dylib' (mach-o file, but is an incompatible architecture (have 'x86_64', need 'arm64e' or 'arm64'))\n",
    );
    let d = diagnose(&input(fail, &mod_log)).expect("macos_arch");
    assert_eq!(d.kind, CrashKind::ModFailedToLoad);
    assert_eq!(detail(&d, "module"), "libphysx_osx.dylib");
    assert_eq!(detail(&d, "need"), "arm64e");
    // A runtime library is named, never the architecture.
    let runtime_log = output(
        "java.lang.UnsatisfiedLinkError: /tmp/jna-1/libjnidispatch.jnilib: dlopen(/tmp/jna-1/libjnidispatch.jnilib, 0x0001): tried: '/tmp/jna-1/libjnidispatch.jnilib' (mach-o file, but is an incompatible architecture (have 'x86_64', need 'arm64e' or 'arm64'))\n",
    );
    let d = diagnose(&input(fail, &runtime_log)).expect("native");
    assert_ne!(detail(&d, "library"), "x86_64");
    assert!(!d.signature.contains("x86_64"), "{}", d.signature);
}

#[test]
fn bus_error_is_a_native_crash() {
    let bus = if cfg!(target_os = "macos") { 10 } else { 7 };
    for exit in [
        ExitInfo {
            code: None,
            signal: Some(bus),
        },
        failed(128 + bus),
    ] {
        let d = diagnose(&input(exit, &[])).expect("diagnosis");
        assert_eq!(d.kind, CrashKind::NativeCrash);
    }
}

#[test]
fn a_mod_that_needs_a_missing_loader_is_made_for_it() {
    // A NeoForge mod in a Forge installation: Forge reads its `mods.toml` and
    // stops on NeoForge, which is not there at all.
    for log in [
        "Mod skinlayers3d requires neoforge 21.1.0 or above\nCurrently, neoforge is not installed",
        "Mod ID: 'neoforge', Requested by: 'skinlayers3d', Expected range: '[21.1,)', Actual version: '[MISSING]'",
    ] {
        let d = run(1, log);
        assert_eq!(d.kind, CrashKind::ModForOtherLoader, "{log}");
        assert_eq!(detail(&d, "loader"), "NeoForge");
        assert_eq!(detail(&d, "file"), "skinlayers3d");
        assert_eq!(detail(&d, "modId"), "skinlayers3d");
        assert!(!d.details.contains_key("dependencyId"));
        assert_eq!(d.actions.first(), Some(&CrashAction::UpdateMod));
        assert!(!d.actions.contains(&CrashAction::LoaderSettings));
    }
    // An older one of the same loader is still too old.
    let d = run(
        1,
        "Mod geckolib requires neoforge 21.1.200 or above\nCurrently, neoforge is 21.1.77",
    );
    assert_eq!(d.kind, CrashKind::LoaderTooOld);
}

#[test]
fn the_loaders_own_mod_list_crash_is_the_loaders_bug() {
    let d = report(
        "---- Minecraft Crash Report ----\nDescription: Ticking screen\n\n\
         java.lang.UnsupportedOperationException: null\n\
         \tat java.base/java.util.ImmutableCollections.uoe(ImmutableCollections.java:142) ~[?:?] {}\n\
         \tat java.base/java.util.ImmutableCollections$AbstractImmutableList.sort(ImmutableCollections.java:263) ~[?:?] {}\n\
         \tat TRANSFORMER/neoforge@21.9.16-beta/net.neoforged.neoforge.client.gui.ModListScreen.tick(ModListScreen.java:316) ~[neoforge-21.9.16-beta-universal.jar:?] {}\n\
         \tat TRANSFORMER/minecraft@1.21.9/net.minecraft.client.Minecraft.tick(Minecraft.java:1820) [client-1.21.9-srg.jar:?] {}\n",
    );
    assert_eq!(d.kind, CrashKind::GameCrash);
    assert_eq!(detail(&d, "area"), "loader_mod_list");
    assert_eq!(detail(&d, "loader"), "NeoForge");
    assert_eq!(detail(&d, "version"), "21.9.16-beta");
    // A mod's screen that only passes through the loader's GUI code stays the game's crash.
    let theirs = report(
        "---- Minecraft Crash Report ----\nDescription: Ticking screen\n\n\
         java.lang.NullPointerException: null\n\
         \tat TRANSFORMER/somemod@1.0/com.example.somemod.Screen.tick(Screen.java:3) ~[somemod.jar:?] {}\n\
         \tat TRANSFORMER/neoforge@21.9.16-beta/net.neoforged.neoforge.client.gui.ModListScreen.tick(ModListScreen.java:316) ~[neoforge.jar:?] {}\n",
    );
    assert_eq!(theirs.kind, CrashKind::GameCrash);
    assert_eq!(detail(&theirs, "area"), "");
}

#[test]
fn a_phones_fatal_error_file_says_more_than_androids_record() {
    use super::super::phone::PhoneExit;
    let from_file = native("V  [libjvm.so+0x6a1b2c]  Unsafe_GetByte+0x40");
    assert_eq!(from_file.kind, CrashKind::NativeCrash);
    assert!(from_file.report.is_some());
    // The VM ended through its abort after the file: Android saw libc's abort.
    let aborted = PhoneExit {
        reason: "crash_native".to_owned(),
        signal: 6,
        frames: vec!["libc.so".to_owned(), "libjvm.so".to_owned()],
        ..PhoneExit::default()
    };
    let d = on_phone(Some(from_file), Some(&aborted), 2048, None).expect("diagnosis");
    assert_eq!(d.kind, CrashKind::PhoneCrash);
    assert_eq!(
        d.details.get("module").map(String::as_str),
        Some("libjvm.so")
    );
    assert!(d.report.is_some());
}
