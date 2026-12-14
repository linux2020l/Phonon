package org.phonon.app

import java.io.File

actual fun appDataDir(): File =
    AppContext.context.getExternalFilesDir(null) ?: AppContext.context.filesDir

actual fun keysDir(): File = File(AppContext.context.filesDir, "keys")

// the debug build's package (apps/app/build.gradle.kts: applicationIdSuffix ".dev"); its
// data is apart already, being another app
actual fun isDevBuild(): Boolean = AppContext.context.packageName.endsWith(".dev")

actual fun updateFileExt(): String = "apk"

actual fun fontFromBytes(name: String, bytes: ByteArray, weight: androidx.compose.ui.text.font.FontWeight):
        androidx.compose.ui.text.font.Font {
    // Compose on Android reads a font from a file: copy it into the cache once (again only
    // when the bundled one changed size, i.e. an app update brought another version)
    val f = File(AppContext.context.cacheDir, "fonts/$name")
    if (f.length() != bytes.size.toLong()) { f.parentFile?.mkdirs(); f.writeBytes(bytes) }
    return androidx.compose.ui.text.font.Font(f, weight)
}

actual fun platformInfo(): String {
    // Build.MODEL is the model ("Pixel 8"), not the name the owner gave the phone
    val b = android.os.Build.VERSION.SDK_INT
    return "Android ${android.os.Build.VERSION.RELEASE} (SDK $b) · ${android.os.Build.MANUFACTURER} ${android.os.Build.MODEL}" +
        " · ${android.os.Build.SUPPORTED_ABIS.firstOrNull() ?: "?"} · ${Runtime.getRuntime().availableProcessors()} cores" +
        " · app memory ${Runtime.getRuntime().maxMemory() shr 20} MB"
}
