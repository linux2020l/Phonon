import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
    id("com.chaquo.python")
}

android {
    namespace = "org.imageoversound.app"
    compileSdk = 36

    defaultConfig {
        applicationId = "org.imageoversound.app"
        minSdk = 24
        targetSdk = 36
        versionCode = 1
        versionName = "0.1"
        // arm64: real phones (the S23+); x86_64: the PC emulator.
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
    }

    buildFeatures { compose = true }
    // The native core (Rust, ../../core/imgsound-ffi), built by buildRustLibs below.
    sourceSets["main"].jniLibs.srcDir(layout.buildDirectory.dir("rustJniLibs"))
    // The test card (../samples/test_card.png) as an app asset: "Test card" button.
    sourceSets["main"].assets.srcDir("../../samples")
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

kotlin { jvmToolchain(17) }

chaquopy {
    defaultConfig {
        // Python 3.10: the newest version Chaquopy has scipy for (1.8.1). The
        // build needs the same version on the PC (found with the `py` launcher).
        version = "3.10"
        pip {
            // The versions the test suite was run with under Python 3.10.
            install("numpy==1.23.3")
            install("scipy==1.8.1")
            install("pillow")
            install("reedsolo==1.7.0")
            install("pynacl==1.5.0")   // libsodium: encryption (imgsound/crypto.py)
        }
    }
    sourceSets {
        getByName("main") {
            // The protocol package itself, straight from ../python (no copy):
            // a change there is in the next build of the app.
            srcDir("../../python")
            exclude("tests/**", "imgsound_gui/**", "**/__pycache__/**",
                    "bench_codec2.py", "compare.py", "desktop.py", "make_shortcut.py",
                    "imgsound/_native/**")     // the PC build of the native core
        }
    }
}

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2025.10.01")
    implementation(composeBom)
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.ui:ui-tooling-preview")
    debugImplementation("androidx.compose.ui:ui-tooling")
}

// The native core for the phone: core/imgsound-ffi built with cargo-ndk for the ABIs of
// abiFilters into build/rustJniLibs/<abi>/libimgsound_ffi.so, packed into the APK as a
// native library; python/imgsound/native.py loads it by name (ctypes). Needs Rust with
// the Android targets, cargo-ndk and the NDK in the SDK (docs/CORE.md 11, stage 0).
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
         "build", "--release", "-p", "imgsound-ffi")
    if (ndk != null) environment("ANDROID_NDK_HOME", ndk.path)
    // Build output outside the project folder (OneDrive), as on the PC.
    environment("CARGO_TARGET_DIR", System.getenv("CARGO_TARGET_DIR") ?: File(home, ".cargo-target/phonon").path)
    inputs.dir(core.resolve("imgsound-core/src"))
    inputs.dir(core.resolve("imgsound-ffi/src"))
    outputs.dir(out)
}
tasks.named("preBuild") { dependsOn(buildRustLibs) }
