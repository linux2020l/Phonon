import java.util.Properties

// The app's version: the file VERSION in the repository root (one place for both apps).
val appVersion: String = rootProject.file("../VERSION").readText().trim()

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "org.phonon.app"
    compileSdk = 36
    // The NDK cargo-ndk builds with (the newest in the SDK); naming it lets AGP strip the debug
    // info from libphonon_jni.so in the APK (an unstripped copy stays in build/ for crashes).
    ndkVersion = "27.2.12479018"

    defaultConfig {
        applicationId = "org.phonon.app"
        manifestPlaceholders["appLabel"] = "Phonon"
        minSdk = 24
        targetSdk = 36
        // versionCode: the increasing integer Android compares before it installs over an
        // older app: MAJOR * 10000 + MINOR * 100 + PATCH (0.3.0 -> 300, 1.0.0 -> 10000).
        // (Joining the digits, as before, gave 0.10 and 1.0 the same code.)
        versionCode = appVersion.split(".").map { it.toInt() }.let { v ->
            val (major, minor, patch) = v + List(3 - v.size) { 0 }
            require(minor < 100 && patch < 100) { "VERSION $appVersion: MINOR and PATCH must be < 100" }
            major * 10000 + minor * 100 + patch
        }
        versionName = appVersion
        // arm64: real phones (the S23+); x86_64: the PC emulator.
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
    }

    // The release key (the author's, never in git): a properties file outside the project,
    // ~/.phonon-release/signing.properties with storeFile, storePassword, keyAlias,
    // keyPassword (docs/COMMANDS.md "Release"). Without it `assembleRelease` still builds,
    // unsigned, so anyone can build the app from the sources. The same key must sign every
    // later release: Android installs an update only over an app signed with the same key.
    val releaseKey = File(System.getProperty("user.home"), ".phonon-release/signing.properties")
    if (releaseKey.exists()) {
        val p = Properties().apply { releaseKey.inputStream().use { load(it) } }
        signingConfigs.create("release") {
            // a relative storeFile is next to signing.properties
            storeFile = File(p.getProperty("storeFile")).let { if (it.isAbsolute) it else File(releaseKey.parentFile, it.path) }
            storePassword = p.getProperty("storePassword")
            keyAlias = p.getProperty("keyAlias")
            keyPassword = p.getProperty("keyPassword")
        }
        buildTypes.getByName("release").signingConfig = signingConfigs.getByName("release")
    }

    // The test builds ("Phonon dev", org.phonon.app.dev) live beside a release from GitHub:
    // the two are signed with different keys, so one could never install over the other.
    // (The code's package, namespace, stays org.phonon.app.)
    buildTypes.getByName("debug") {
        // -Pexp: an experiment beside it ("Phonon exp")
        val exp = project.hasProperty("exp")
        applicationIdSuffix = if (exp) ".exp.dev" else ".dev"
        manifestPlaceholders["appLabel"] = if (exp) "Phonon exp" else "Phonon dev"
    }

    buildFeatures { compose = true }
    // The native core (Rust, ../../core/phonon-jni), built by buildRustLibs below.
    sourceSets["main"].jniLibs.srcDir(layout.buildDirectory.dir("rustJniLibs"))
    // The test card (../samples/test_card.png) as an app asset: "Test card" button.
    sourceSets["main"].assets.srcDir("../../samples")
    // Ferris and the GitHub mark for Settings -> About (../brand/README.md)
    sourceSets["main"].assets.srcDir("../brand")
    // the neural modems' networks (ONNX, python/lab/experiments/e27_deepjscc/export_onnx.py)
    sourceSets["main"].assets.srcDir("../models")
    // IBM Plex Sans + Mono for UI v2 (../fonts, SIL OFL 1.1: OFL-IBM-Plex.txt)
    sourceSets["main"].assets.srcDir("../fonts")
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

kotlin { jvmToolchain(17) }

dependencies {
    // Core.kt, the audio (Player, Recorder, SignalPlayback: the signal streamed from the core,
    // never whole in memory) and Pictures: the code both apps share
    implementation(project(":shared"))
    val composeBom = platform("androidx.compose:compose-bom:2025.10.01")
    implementation(composeBom)
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.ui:ui-tooling-preview")
    debugImplementation("androidx.compose.ui:ui-tooling")
}

// The protocol for the phone: core/phonon-jni (the Rust core + the JNI calls of Core.kt)
// built with cargo-ndk for the ABIs of abiFilters into build/rustJniLibs/<abi>/
// libphonon_jni.so, packed into the APK; Core.kt loads it (System.loadLibrary). Needs
// Rust with the Android targets, cargo-ndk and the NDK in the SDK (docs/COMMANDS.md setup; history: docs/history/core-plan-2026-11.md 11, stage 0).
// The modem texts come from core/phonon-api/src/table.json (make_modem_table.py).
val buildRustLibs by tasks.registering(Exec::class) {
    val core = rootProject.projectDir.resolve("../core")
    val out = layout.buildDirectory.dir("rustJniLibs").get().asFile
    val sdk = Properties().apply {
        rootProject.file("local.properties").takeIf { it.exists() }?.inputStream()?.use { load(it) }
    }.getProperty("sdk.dir") ?: System.getenv("ANDROID_HOME").orEmpty()
    val ndk = File(sdk, "ndk").listFiles()?.filter { it.isDirectory }?.maxByOrNull { it.name }
    val home = System.getProperty("user.home")
    workingDir = core
    executable = File(home, ".cargo/bin/cargo" + if (System.getProperty("os.name").startsWith("Windows")) ".exe" else "").path
    args("ndk", "-t", "arm64-v8a", "-t", "x86_64", "-o", out.path,
         "build", "--release", "-p", "phonon-jni")
    if (ndk != null) environment("ANDROID_NDK_HOME", ndk.path)
    // Build output outside the project folder (OneDrive), as on the PC.
    environment("CARGO_TARGET_DIR", System.getenv("CARGO_TARGET_DIR") ?: File(home, ".cargo-target/phonon").path)
    inputs.dir(core.resolve("phonon-core/src"))
    inputs.dir(core.resolve("phonon-jni/src"))
    inputs.dir(core.resolve("phonon-api/src"))
    outputs.dir(out)
}
tasks.named("preBuild") { dependsOn(buildRustLibs, ":checkModels") }   // (models: ../build.gradle.kts)
