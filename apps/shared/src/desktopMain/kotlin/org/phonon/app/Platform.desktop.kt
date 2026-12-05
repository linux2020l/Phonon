package org.phonon.app

import java.io.File

actual fun appDataDir(): File = File(System.getProperty("user.home"), "Phonon").apply { mkdirs() }

actual fun keysDir(): File = File(System.getProperty("user.home"), ".phonon")

actual fun fontFromBytes(name: String, bytes: ByteArray, weight: androidx.compose.ui.text.font.FontWeight):
        androidx.compose.ui.text.font.Font = androidx.compose.ui.text.platform.Font(name, bytes, weight)

actual fun platformInfo(): String =
    "${System.getProperty("os.name")} ${System.getProperty("os.version")} · ${System.getProperty("os.arch")}" +
        " · Java ${System.getProperty("java.version")} · ${Runtime.getRuntime().availableProcessors()} cores" +
        " · app memory ${Runtime.getRuntime().maxMemory() shr 20} MB"
