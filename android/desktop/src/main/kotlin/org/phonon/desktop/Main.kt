package org.phonon.desktop

import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Window
import androidx.compose.ui.window.application
import androidx.compose.ui.window.rememberWindowState
import org.phonon.app.Core
import org.phonon.ui.PhononMain

/** The PC app: one window with the shared UI (org.phonon.ui.PhononMain). */
fun main() {
    // The core loads here, before the window: a missing DLL shows up in the title, not as a crash.
    val about = runCatching { Core.str("about") }.getOrElse { "Phonon (core not loaded: ${it.message})" }
    application {
        Window(onCloseRequest = ::exitApplication, title = about, icon = painterResource("phonon.png"),
            state = rememberWindowState(width = 1280.dp, height = 840.dp)) {
            PhononMain(about)
        }
    }
}
