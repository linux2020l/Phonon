package org.imageoversound.desktop

import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Window
import androidx.compose.ui.window.application
import androidx.compose.ui.window.rememberWindowState
import org.imageoversound.app.Core
import org.imageoversound.ui.PhononApp

/** The PC app: one window with the shared UI (org.imageoversound.ui.PhononApp). */
fun main() {
    // The core loads here, before the window: a missing DLL shows up in the title, not as a crash.
    val about = runCatching { Core.str("about") }.getOrElse { "Phonon (core not loaded: ${it.message})" }
    application {
        Window(onCloseRequest = ::exitApplication, title = about, icon = painterResource("phonon.png"),
            state = rememberWindowState(width = 1280.dp, height = 840.dp)) {
            PhononApp(about)
        }
    }
}
