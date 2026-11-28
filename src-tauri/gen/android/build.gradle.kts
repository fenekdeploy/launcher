buildscript {
    repositories {
        google()
        mavenCentral()
    }
    dependencies {
        classpath("com.android.tools.build:gradle:9.3.1")
        classpath("org.jetbrains.kotlin:kotlin-gradle-plugin:2.2.10")
    }
}

allprojects {
    repositories {
        google()
        mavenCentral()
    }
}

// Tauri's Android library and its plugins' are projects inside the cargo registry
// (tauri.settings.gradle), which every CI runner of a machine shares: built there, two
// builds at once broke each other's Kotlin caches (2026-11-09). Their build folders go
// into this project's own build folder instead.
subprojects {
    if (!projectDir.toPath().toAbsolutePath().normalize().startsWith(rootDir.toPath().toAbsolutePath().normalize())) {
        layout.buildDirectory.set(rootProject.layout.buildDirectory.dir("external/$name"))
    }
}

tasks.register("clean").configure {
    delete("build")
}

