package org.phonon.app

import java.io.File

actual fun appDataDir(): File = File(System.getProperty("user.home"), "Phonon").apply { mkdirs() }

actual fun keysDir(): File = File(System.getProperty("user.home"), ".phonon")

actual fun fontFromBytes(name: String, bytes: ByteArray, weight: androidx.compose.ui.text.font.FontWeight):
        androidx.compose.ui.text.font.Font = androidx.compose.ui.text.platform.Font(name, bytes, weight)
