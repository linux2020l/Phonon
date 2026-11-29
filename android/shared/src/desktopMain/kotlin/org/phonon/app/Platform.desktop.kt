package org.phonon.app

import java.io.File

actual fun appDataDir(): File = File(System.getProperty("user.home"), "Phonon").apply { mkdirs() }

actual fun keysDir(): File = File(System.getProperty("user.home"), ".phonon")
