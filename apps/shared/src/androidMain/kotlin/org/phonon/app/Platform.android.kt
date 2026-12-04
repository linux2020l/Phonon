package org.phonon.app

import java.io.File

actual fun appDataDir(): File =
    AppContext.context.getExternalFilesDir(null) ?: AppContext.context.filesDir

actual fun keysDir(): File = File(AppContext.context.filesDir, "keys")

actual fun fontFromBytes(name: String, bytes: ByteArray, weight: androidx.compose.ui.text.font.FontWeight):
        androidx.compose.ui.text.font.Font {
    // Compose on Android reads a font from a file: copy it into the cache once (again only
    // when the bundled one changed size, i.e. an app update brought another version)
    val f = File(AppContext.context.cacheDir, "fonts/$name")
    if (f.length() != bytes.size.toLong()) { f.parentFile?.mkdirs(); f.writeBytes(bytes) }
    return androidx.compose.ui.text.font.Font(f, weight)
}
