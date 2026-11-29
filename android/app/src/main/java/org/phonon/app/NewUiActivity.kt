package org.phonon.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.ui.Modifier
import androidx.compose.foundation.layout.Box
import org.phonon.ui.PhononMain

/**
 * The new UI (android/shared, org.phonon.ui.PhononMain): the same screens as the PC app.
 * Its state lives outside this Activity (SettingsStore, the receiver), so a turn of the phone
 * keeps listening.
 */
class NewUiActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        AppContext.context = applicationContext
        enableEdgeToEdge()
        val about = runCatching { Core.str("about") }.getOrElse { "Phonon (core not loaded: ${it.message})" }
        setContent {
            Box(Modifier.windowInsetsPadding(WindowInsets.safeDrawing)) { PhononMain(about) }
        }
    }
}
