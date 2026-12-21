// The shared part of both apps (docs/design: the redesign, step 2): the UI in Compose
// Multiplatform (commonMain) and the calls into the Rust core (jvmCommonMain: Android and
// the PC are both JVMs, so Core.kt's JNI calls are the same; the library is
// libphonon_jni.so in the APK, phonon_jni.dll on Windows).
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
            // the blur behind the phone's bottom bar (Apache-2.0, chrisbanes/haze; Compose has
            // no backdrop blur). 1.7.0 is built on our pinned Compose Multiplatform 1.9.3 /
            // Kotlin 2.2.21 / AGP 8.13; 1.7.2+ need CMP 1.10. Android 11 and older: a tint only
            implementation("dev.chrisbanes.haze:haze:1.7.0")
        }
        val desktopMain by getting {
            dependencies { implementation(compose.desktop.common) }
        }
        val desktopTest by getting {
            // Skia's native part for this PC (the app gets it from :desktop)
            dependencies {
                implementation(kotlin("test")); implementation(compose.desktop.currentOs)
                // Compose's own test rules (Apache-2.0, tests only, not shipped): layout checks
                // of the screens without a window or a mouse (UI rework, RULES 5)
                @OptIn(org.jetbrains.compose.ExperimentalComposeLibrary::class)
                implementation(compose.uiTest)
                // Dispatchers.Main on the PC (the models post to it), as :desktop has it
                implementation("org.jetbrains.kotlinx:kotlinx-coroutines-swing:1.8.1")
            }
        }
    }
}

android {
    namespace = "org.phonon.shared"
    compileSdk = 36
    defaultConfig { minSdk = 24 }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

// The core for this PC: core/phonon-jni as phonon_jni.dll (cargo, release), in
// CARGO_TARGET_DIR (outside OneDrive). The desktop app packs it; the tests load it from there.
val cargoTarget: File = File(System.getenv("CARGO_TARGET_DIR")
    ?: File(System.getProperty("user.home"), ".cargo-target/phonon").path)
val buildRustDll by tasks.registering(Exec::class) {
    val core = rootProject.projectDir.resolve("../core")
    workingDir = core
    executable = File(System.getProperty("user.home"), ".cargo/bin/cargo" +
        if (System.getProperty("os.name").startsWith("Windows")) ".exe" else "").path
    args("build", "--release", "-p", "phonon-jni")
    environment("CARGO_TARGET_DIR", cargoTarget.path)
    inputs.dir(core.resolve("phonon-core/src"))
    inputs.dir(core.resolve("phonon-jni/src"))
    inputs.dir(core.resolve("phonon-api/src"))
    // (a changed dependency or version rebuilds it too)
    inputs.files(core.resolve("Cargo.toml"), core.resolve("Cargo.lock"),
                 core.resolve("phonon-core/Cargo.toml"), core.resolve("phonon-jni/Cargo.toml"))
    outputs.file(cargoTarget.resolve("release/" + System.mapLibraryName("phonon_jni")))
}
tasks.named<Test>("desktopTest") {
    dependsOn(buildRustDll)
    // the DLL is an input: a rebuilt core runs the tests again (without this they stayed
    // UP-TO-DATE after a core change and showed the last run's results, 2026-12-04)
    inputs.files(buildRustDll).withPropertyName("coreDll")
    systemProperty("phonon.native.dir", cargoTarget.resolve("release").path)
    // the big-picture build test (BigBuildTest): -Pbig; 8K pictures need the room
    if (project.hasProperty("big")) systemProperty("phonon.big", "1")
    maxHeapSize = "4g"
    // BigPicTest runs in its own task with a phone-like heap (bigPicTest below)
    filter { excludeTestsMatching("org.phonon.app.BigPicTest") }
    // the tests never touch the author's ~/Phonon and ~/.phonon (settings, received
    // pictures, recordings, keys): they get a home of their own, emptied before each run
    // (RxBudgetTest used to save its pictures into the real received folder)
    val testHome = layout.buildDirectory.dir("test-home").get().asFile
    systemProperty("user.home", testHome.path)
    doFirst { testHome.deleteRecursively(); testHome.mkdirs() }
    // a JVM per test class: the models are shared objects, and MonkeyTest leaves them in
    // a random state; no class may depend on what another left behind
    forkEvery = 1
    // the monkey's length (MonkeyTest): -Pmonkey=N steps per window
    (project.findProperty("monkey") as String?)?.let { systemProperty("phonon.monkey", it) }
    (project.findProperty("monkeySeed") as String?)?.let { systemProperty("phonon.monkey.seed", it) }
}

// The big-picture test (BigPicTest: camera-sized JPEGs through the Transmit encode path) with a
// 512 MB heap, a phone's budget, as a task of its own: it takes minutes and desktopTest's 4 GB
// heap would hide what it checks. Run: .\gradlew.bat :shared:bigPicTest (from apps/).
val bigPicTest by tasks.registering(Test::class) {
    group = "verification"
    description = "BigPicTest with a 512 MB heap"
    val dt = tasks.getByName<Test>("desktopTest")      // (its classes and classpath, not its run)
    testClassesDirs = dt.testClassesDirs
    classpath = dt.classpath
    dependsOn(buildRustDll)
    inputs.files(buildRustDll).withPropertyName("coreDll")
    systemProperty("phonon.native.dir", cargoTarget.resolve("release").path)
    // -PbigPicHeap=4g: the same run on a PC's heap (what the list offers there; the numbers of the report)
    val heap = project.findProperty("bigPicHeap") as String?
    maxHeapSize = heap ?: "512m"
    if (heap != null) systemProperty("phonon.bigpic.heap", heap)
    filter { includeTestsMatching("org.phonon.app.BigPicTest") }
    val testHome = layout.buildDirectory.dir("test-home-bigpic").get().asFile
    systemProperty("user.home", testHome.path)
    doFirst { testHome.deleteRecursively(); testHome.mkdirs() }
    testLogging { showStandardStreams = true }     // the BIGPIC lines are the numbers
    outputs.upToDateWhen { false }
}
