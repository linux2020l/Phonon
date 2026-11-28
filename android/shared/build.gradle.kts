// The shared part of both apps (docs/design: the redesign, step 2): the UI in Compose
// Multiplatform (commonMain) and the calls into the Rust core (jvmCommonMain: Android and
// the PC are both JVMs, so Core.kt's JNI calls are the same; the library is
// libimgsound_jni.so in the APK, imgsound_jni.dll on Windows).
import java.util.Properties

plugins {
    id("org.jetbrains.kotlin.multiplatform")
    id("com.android.library")
    id("org.jetbrains.compose")
    id("org.jetbrains.kotlin.plugin.compose")
    id("org.jetbrains.kotlin.plugin.serialization")
}

kotlin {
    jvmToolchain(17)
    androidTarget()
    jvm("desktop")
    // jvmCommon: the code both JVM targets share (the JNI calls).
    applyDefaultHierarchyTemplate {
        common {
            group("jvmCommon") {
                withAndroidTarget()
                withJvm()
            }
        }
    }
    sourceSets {
        commonMain.dependencies {
            implementation(compose.runtime)
            implementation(compose.foundation)
            implementation(compose.material3)
            implementation(compose.ui)
            implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.9.0")
        }
        val desktopMain by getting {
            dependencies { implementation(compose.desktop.common) }
        }
        val desktopTest by getting {
            // Skia's native part for this PC (the app gets it from :desktop)
            dependencies { implementation(kotlin("test")); implementation(compose.desktop.currentOs) }
        }
    }
}

android {
    namespace = "org.imageoversound.shared"
    compileSdk = 36
    defaultConfig { minSdk = 24 }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

// The core for this PC: core/imgsound-jni as imgsound_jni.dll (cargo, release), in
// CARGO_TARGET_DIR (outside OneDrive). The desktop app packs it; the tests load it from there.
val cargoTarget: File = File(System.getenv("CARGO_TARGET_DIR")
    ?: File(System.getProperty("user.home"), ".cargo-target/phonon").path)
val buildRustDll by tasks.registering(Exec::class) {
    val core = rootProject.projectDir.resolve("../core")
    workingDir = core
    executable = File(System.getProperty("user.home"), ".cargo/bin/cargo" +
        if (System.getProperty("os.name").startsWith("Windows")) ".exe" else "").path
    args("build", "--release", "-p", "imgsound-jni")
    environment("CARGO_TARGET_DIR", cargoTarget.path)
    inputs.dir(core.resolve("imgsound-core/src"))
    inputs.dir(core.resolve("imgsound-jni/src"))
    outputs.file(cargoTarget.resolve("release/" + System.mapLibraryName("imgsound_jni")))
}
tasks.named<Test>("desktopTest") {
    dependsOn(buildRustDll)
    systemProperty("phonon.native.dir", cargoTarget.resolve("release").path)
}
