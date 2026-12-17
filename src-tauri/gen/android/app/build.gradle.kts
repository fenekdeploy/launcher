import java.util.Properties
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("rust")
}

val tauriProperties = Properties().apply {
    val propFile = file("tauri.properties")
    if (propFile.exists()) {
        propFile.inputStream().use { load(it) }
    }
}

// The launcher's version, from the file its package is built from (src-tauri/Cargo.toml),
// for builds whose tauri.properties names none: without it every APK said "1.0", code 1.
val launcherVersion: String = run {
    var inPackage = false
    for (raw in file("../../../Cargo.toml").readLines()) {
        val line = raw.trim()
        if (line.startsWith("[")) {
            inPackage = line == "[package]"
        } else if (inPackage && line.startsWith("version")) {
            val value = line.substringAfter("=").trim().removeSurrounding("\"")
            require(Regex("""\d{1,2}\.\d{1,3}\.\d{1,3}(-[0-9A-Za-z.]{1,20})?""").matches(value)) {
                "src-tauri/Cargo.toml has a version of another shape: $value"
            }
            return@run value
        }
    }
    error("src-tauri/Cargo.toml has no package version")
}

// The Firebase project that carries the friends service's pushes to a closed launcher
// (push/PushService.kt): the four settings Google's google-services.json holds for this
// app, read from the build's FCM_GOOGLE_SERVICES (an Actions variable, not a file in the
// repository) and written as the string resources Firebase starts from. They are public
// by Google's design (every APK carries them); a build without them has no Firebase and
// no pushes. Each value is checked for its shape before it reaches the resources.
val firebaseSettings: Map<String, String> = run {
    val text = System.getenv("FCM_GOOGLE_SERVICES")?.trim().orEmpty()
    if (text.isEmpty()) return@run emptyMap()
    @Suppress("UNCHECKED_CAST")
    val file = groovy.json.JsonSlurper().parseText(text) as Map<String, Any?>
    val project = file["project_info"] as Map<String, Any?>
    val clients = file["client"] as List<Map<String, Any?>>
    val client = clients.single {
        val info = it["client_info"] as Map<String, Any?>
        (info["android_client_info"] as Map<String, Any?>)["package_name"] == "to.fenek.launcher"
    }
    val keys = client["api_key"] as List<Map<String, Any?>>
    val settings = mapOf(
        "google_app_id" to (client["client_info"] as Map<String, Any?>)["mobilesdk_app_id"],
        "gcm_defaultSenderId" to project["project_number"],
        "project_id" to project["project_id"],
        "google_api_key" to keys.first()["current_key"],
    ).mapValues { (name, value) ->
        val plain = value?.toString().orEmpty()
        require(Regex("""[A-Za-z0-9:_.-]{1,100}""").matches(plain)) {
            "FCM_GOOGLE_SERVICES has a $name of another shape"
        }
        plain
    }
    settings
}

// A version code that grows with every version, a test version below its release:
// 1.1.0-beta is 100100000, 1.1.0 is 100100099.
fun versionCodeOf(version: String): Int {
    val (major, minor, patch) = version.substringBefore("-").split(".").map { it.toInt() }
    val release = if (version.contains("-")) 0L else 99L
    val code = ((major * 1000L + minor) * 1000L + patch) * 100L + release
    // Android's limit for a version code (a major of 21 at most).
    require(code in 1..2_100_000_000) { "version $version gives a code past Android's limit" }
    return code.toInt()
}

android {
    compileSdk = 37
    namespace = "to.fenek.launcher"
    // The NDK the core was built with also strips its debug symbols.
    System.getenv("NDK_HOME")?.let { ndkPath = it }
    defaultConfig {
        manifestPlaceholders["usesCleartextTraffic"] = "false"
        applicationId = "to.fenek.launcher"
        // Android 8.0: the oldest system the game engine is planned for.
        minSdk = 26
        targetSdk = 37
        versionCode = tauriProperties.getProperty("tauri.android.versionCode")?.toInt()
            ?: versionCodeOf(launcherVersion)
        versionName = tauriProperties.getProperty("tauri.android.versionName") ?: launcherVersion
        firebaseSettings.forEach { (name, value) -> resValue("string", name, value) }
    }
    buildTypes {
        getByName("debug") {
            // The APK CI builds is a debug one that players test, so it never
            // speaks plain HTTP either; `tauri android dev` needs "true" here,
            // locally only.
            manifestPlaceholders["usesCleartextTraffic"] = "false"
            isDebuggable = true
            // The core's debug symbols are stripped: with them the APK is
            // ~380 MB, without them small enough to send to a phone.
            isMinifyEnabled = false
        }
        // The APK players get from our site (stage 8): signed in CI with the release
        // key (android.yml). Not shrunk: the game host's and the
        // plugins' classes are reached by name (JNI, Tauri), and the APK is the core's and
        // the game's native code and files, which shrinking leaves as they are.
        getByName("release") {
            manifestPlaceholders["usesCleartextTraffic"] = "false"
            isDebuggable = false
            isMinifyEnabled = false
            isShrinkResources = false
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
    buildFeatures {
        buildConfig = true
        // The Firebase settings above.
        resValues = true
    }
    // The game's libraries (the engine's and the game host's, stage 3c) are loaded
    // by path from nativeLibraryDir, so they are unpacked at install.
    packaging {
        jniLibs {
            useLegacyPackaging = true
        }
    }
    // assets/game holds the game's Java runtime as it is: no file of it is left out for
    // its name (aapt leaves out names starting with "." or "_" by default).
    androidResources {
        ignoreAssetsPattern = "!.svn:!.git:!.ds_store:!*.scc:!CVS:!thumbs.db:!picasa.ini:!*~"
    }
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_1_8
    }
}

rust {
    rootDirRel = "../../../"
}

dependencies {
    implementation("androidx.webkit:webkit:1.14.0")
    implementation("androidx.appcompat:appcompat:1.7.1")
    implementation("androidx.activity:activity-ktx:1.10.1")
    implementation("com.google.android.material:material:1.12.0")
    implementation("androidx.lifecycle:lifecycle-process:2.10.0")
    // Pushes for a closed launcher (push/PushService.kt); without the build's Firebase
    // settings it stays unstarted.
    implementation("com.google.firebase:firebase-messaging:26.0.3")
}

apply(from = file("tauri.build.gradle.kts"))
