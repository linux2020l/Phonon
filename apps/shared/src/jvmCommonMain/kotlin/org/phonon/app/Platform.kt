package org.phonon.app

import java.io.File

/** Where the app keeps its settings, received pictures and recordings: Android's app-specific
 *  external storage (readable with adb pull, no permission needed), on the PC ~/Phonon. */
expect fun appDataDir(): File

/** Where the signing key and the trusted keys live (never in the received folder): Android's
 *  PRIVATE files dir (the old screens' place, so an existing key stays); on the PC
 *  ~/.phonon, shared with keys.py. */
expect fun keysDir(): File

/** A bundled font file (apps/fonts, read with UiHooks.asset) as a Compose font. Android
 *  needs it as a file (written once into the cache); the PC takes the bytes directly. */
expect fun fontFromBytes(name: String, bytes: ByteArray, weight: androidx.compose.ui.text.font.FontWeight):
    androidx.compose.ui.text.font.Font

/** The system, the device and the runtime in one line, for a bug report (BugReport):
 *  nothing personal (no device name the user gave it, no account, no path). */
expect fun platformInfo(): String
