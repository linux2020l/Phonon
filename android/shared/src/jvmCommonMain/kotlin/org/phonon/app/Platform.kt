package org.phonon.app

import java.io.File

/** Where the app keeps its settings, received pictures and recordings: Android's app-specific
 *  external storage (readable with adb pull, no permission needed), on the PC ~/Phonon. */
expect fun appDataDir(): File

/** Where the signing key and the trusted keys live (never in the received folder): Android's
 *  PRIVATE files dir (the old screens' place, so an existing key stays); on the PC
 *  ~/.phonon, shared with keys.py and the PySide GUI. */
expect fun keysDir(): File
