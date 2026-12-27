// The PC app (Windows) on the shared UI: a window around PhononApp, with the Rust core as
// phonon_jni.dll in the app's resources. `gradlew :desktop:run` starts it;
// `gradlew :desktop:packageMsi` / `packageExe` build an installer (jpackage; needs WiX 3 on
// the PATH) into desktop/build/compose/binaries/. No Python needed.
import org.jetbrains.compose.desktop.application.dsl.TargetFormat

plugins {
    id("org.jetbrains.kotlin.jvm")
    id("org.jetbrains.compose")
    id("org.jetbrains.kotlin.plugin.compose")
}

// The app's version: the file VERSION in the repository root (one place for every app).
val appVersion: String = rootProject.file("../VERSION").readText().trim()

kotlin { jvmToolchain(17) }

// The test card (../samples/test_card.png) as a class-path resource: "Test card" button.
sourceSets["main"].resources.srcDir("../../samples")
// Ferris and the GitHub mark for Settings -> About (../brand/README.md)
sourceSets["main"].resources.srcDir("../brand")
// the neural modems' networks (ONNX, python/lab/experiments/e27_deepjscc/export_onnx.py)
sourceSets["main"].resources.srcDir("../models")
// IBM Plex Sans + Mono for UI v2 (../fonts, SIL OFL 1.1: OFL-IBM-Plex.txt)
sourceSets["main"].resources.srcDir("../fonts")

dependencies {
    implementation(project(":shared"))
    implementation(compose.desktop.currentOs)
    // Dispatchers.Main on the PC (the Swing event thread): the screens' models post to it
    // from their worker threads; without it every such post threw (Apache-2.0; the same
    // version as kotlinx-coroutines-core in the build)
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-swing:1.8.1")
}

// The core next to the app: resources/<os>-<arch>/phonon_jni.dll (Compose Desktop packs the
// folder and names it in compose.application.resources.dir, where NativeLib finds it).
val nativeDir = layout.buildDirectory.dir("native")
val copyRustDll by tasks.registering(Sync::class) {   // Sync: an old DLL name does not linger
    dependsOn(":shared:buildRustDll")
    from(project(":shared").tasks.named("buildRustDll").map { it.outputs.files })
    into(nativeDir.map { it.dir("windows-x64") })
}

compose.desktop {
    application {
        mainClass = "org.phonon.desktop.MainKt"
        // Java's own old Direct3D 9 drawing is off: beside Skiko's Direct3D, which draws our window, it left
        // Windows' DXGI objects behind at every frame (~90 kB a frame, 14.5 MB/s at 160 frames/s: 13 GB after
        // a long session). Skiko's drawing is not touched by this flag, and as fast.
        jvmArgs += "-Dsun.java2d.d3d=false"
        // ... and Skiko draws by OpenGL: by its Direct3D an AMD adapter loses the same ~90 kB at every frame, but only
        // in a program without a console (Phonon.exe, javaw.exe), so `gradlew run` never shows it: 11.4 GB after one
        // evening (DESIGN E94). Checked on the built program: python/tools/app_memory.py.
        jvmArgs += "-Dskiko.renderApi=OPENGL"
        // "Phonon dev" (-Pdev, the pc-app skill): a test build installed beside a release, as
        // on the phone; its own data and keys, no update check (Platform.desktop.kt). The
        // release (packageMsi, no -Pdev) never has it.
        // "Phonon exp" (-Pexp): an experiment installed beside both, to compare it with "Phonon dev"
        if (project.hasProperty("exp")) jvmArgs += "-Dphonon.dev=exp"
        else if (project.hasProperty("dev")) jvmArgs += "-Dphonon.dev=true"
        nativeDistributions {
            targetFormats(TargetFormat.Msi, TargetFormat.Exe)
            packageName = "Phonon"
            // jpackage wants MAJOR.MINOR.BUILD
            packageVersion = appVersion.split(".").let { (it + listOf("0", "0")).take(3) }.joinToString(".")
            description = "Pictures, files, text and voice as sound"
            vendor = "Rey.N"
            appResourcesRootDir.set(nativeDir)
            windows {
                iconFile.set(rootProject.file("desktop/icon.ico"))   // docs/design/icon/make_icons.py
                menu = true
                shortcut = true
                menuGroup = "Phonon"
                // for the current user only: no administrator rights, no UAC prompt (an
                // unsigned installer already gets SmartScreen's question); the folder can be
                // changed in the installer
                perUserInstall = true
                dirChooser = true
                // fixed: lets a newer installer replace an older one
                upgradeUuid = "6f1c2a8e-3d4b-4b7a-9c55-0e2f8a1d7b31"
            }
        }
    }
}
tasks.matching { it.name in setOf("prepareAppResources", "run", "createDistributable") }.configureEach { dependsOn(copyRustDll) }
// the neural models present and unchanged (../build.gradle.kts checkModels)
tasks.named("processResources") { dependsOn(":checkModels") }
// the packaged app must notice a new core: Compose's own up-to-date check missed a DLL that
// changed alone (no Kotlin change), and the app kept the old core (2026-11-29)
tasks.matching { it.name in setOf("prepareAppResources", "createDistributable", "packageMsi", "packageExe") }
    .configureEach { inputs.dir(nativeDir) }
