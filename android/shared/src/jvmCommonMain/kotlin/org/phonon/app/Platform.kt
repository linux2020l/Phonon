package org.phonon.app

import java.io.File

/** Where the app keeps its settings, received pictures and recordings: Android's app-specific
 *  external storage (readable with adb pull, no permission needed), on the PC ~/Phonon. */
expect fun appDataDir(): File
