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
        versionCode = tauriProperties.getProperty("tauri.android.versionCode", "1").toInt()
        versionName = tauriProperties.getProperty("tauri.android.versionName", "1.0")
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
}

apply(from = file("tauri.build.gradle.kts"))
