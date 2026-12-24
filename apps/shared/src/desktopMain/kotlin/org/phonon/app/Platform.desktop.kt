package org.phonon.app

import java.io.File

actual fun isDevBuild(): Boolean = System.getProperty("phonon.dev") in setOf("true", "exp")

/** "" (the release), " dev", or " exp" (an experiment beside "Phonon dev"). */
fun buildSuffix(): String = when (System.getProperty("phonon.dev")) { "true" -> " dev"; "exp" -> " exp"; else -> "" }

actual fun updateFileExt(): String = "msi"

// "Phonon dev" keeps apart from the release: ~/Phonon dev and ~/.phonon-dev; "Phonon exp" from both
actual fun appDataDir(): File =
    File(System.getProperty("user.home"), "Phonon" + buildSuffix()).apply { mkdirs() }

actual fun keysDir(): File = File(System.getProperty("user.home"), ".phonon" + buildSuffix().replace(' ', '-'))

actual fun fontFromBytes(name: String, bytes: ByteArray, weight: androidx.compose.ui.text.font.FontWeight):
        androidx.compose.ui.text.font.Font = androidx.compose.ui.text.platform.Font(name, bytes, weight)

actual fun platformInfo(): String =
    "${System.getProperty("os.name")} ${System.getProperty("os.version")} · ${System.getProperty("os.arch")}" +
        " · Java ${System.getProperty("java.version")} · ${Runtime.getRuntime().availableProcessors()} cores" +
        " · app memory ${Runtime.getRuntime().maxMemory() shr 20} MB"
