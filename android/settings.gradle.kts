// Android app of Image Over Sound. The protocol is the Rust core in ../core (crate
// imgsound-jni, built by app/build.gradle.kts's buildRustLibs); the UI is Kotlin.
pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}
rootProject.name = "ImageOverSound"
include(":app", ":shared", ":desktop")   // shared = the new UI + core calls (Compose Multiplatform); desktop = the PC app
