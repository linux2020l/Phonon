// Plugin versions for the whole project. Pinned on purpose (CLAUDE.md): AGP 8.13.2, Kotlin
// 2.2.21; Compose Multiplatform 1.9.3 is the release built for Kotlin 2.2.
plugins {
    id("com.android.application") version "8.13.2" apply false
    id("com.android.library") version "8.13.2" apply false
    id("org.jetbrains.kotlin.android") version "2.2.21" apply false
    id("org.jetbrains.kotlin.multiplatform") version "2.2.21" apply false
    id("org.jetbrains.kotlin.jvm") version "2.2.21" apply false
    id("org.jetbrains.kotlin.plugin.compose") version "2.2.21" apply false
    id("org.jetbrains.kotlin.plugin.serialization") version "2.2.21" apply false
    id("org.jetbrains.compose") version "1.9.3" apply false
}

// The neural modems' networks (models/*.onnx, in git since 2026-12-03) are part of the
// protocol: a build without them would make an app without the neural modems, and other
// ones could not talk to the apps already out there. models.sha256 names them with their
// hashes; both apps check them before building, so a missing or changed model stops the
// build with a message (a new model = a deliberate new line here, DECISIONS F3 / F4).
tasks.register("checkModels") {
    val dir = layout.projectDirectory.dir("models")
    val sums = layout.projectDirectory.file("models.sha256")
    inputs.dir(dir)
    inputs.file(sums)
    doLast {
        sums.asFile.readLines().filter { it.isNotBlank() }.forEach { line ->
            val (want, name) = line.trim().split(Regex("[ \t]+"), limit = 2)
            val f = dir.file(name).asFile
            check(f.exists()) { "neural model $name is missing in android/models (git pull?)" }
            val md = java.security.MessageDigest.getInstance("SHA-256")
            f.inputStream().use { s ->
                val buf = ByteArray(1 shl 16)
                while (true) {
                    val n = s.read(buf)
                    if (n < 0) break
                    md.update(buf, 0, n)
                }
            }
            val got = md.digest().joinToString("") { "%02x".format(it) }
            check(got == want) { "neural model $name: SHA-256 $got, models.sha256 says $want" }
        }
    }
}
