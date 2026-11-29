package org.phonon.app

import java.io.File

actual fun appDataDir(): File =
    AppContext.context.getExternalFilesDir(null) ?: AppContext.context.filesDir

actual fun keysDir(): File = File(AppContext.context.filesDir, "keys")
