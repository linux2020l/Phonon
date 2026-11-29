package org.phonon.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import org.phonon.app.appDataDir
import java.io.File

/**
 * The user's settings (the mockup's Settings screen, ROADMAP 21), the same on the phone and
 * the PC. Saved as settings.json in the app's folder; a field added later gets its default
 * when an older file is read (ignoreUnknownKeys / defaults), so updates never lose settings.
 */
@Serializable
data class Settings(
    val theme: String = "System",              // System | Dark | Light
    val language: String = "en",               // en | uk
    // receiving
    val inputDevice: String = "System default",
    val micSource: Int = -1,                   // Android MediaRecorder.AudioSource; -1 = the first offered
    val saveAudio: Boolean = true,             // keep a recording of what was heard (analysis on the PC)
    val autoSave: Boolean = true,              // save everything received as it completes
    val autoStop: Boolean = false,             // stop listening when a transmission ends (complete)
    val detectSstv: Boolean = true,            // classic SSTV next to Phonon
    // waterfall (ROADMAP 21): off is allowed but not recommended
    val waterfall: Boolean = true,
    val waterfallRowsPerS: Int = 20,           // speed: new rows per second
    val fftSize: Int = 2048,                   // frequency resolution: 48000 / fftSize Hz per bin
    val spectrumPlot: Boolean = false,         // an SDR-style spectrum line above the waterfall
    val colours: String = "phosphor",          // phosphor | classic | grey
    // sending
    val outputDevice: String = "System default",
    val level: Float = 1.0f,
    val favourites: Set<String> = emptySet(),  // starred modems (the ★ tab)
    val hidden: Set<String> = emptySet(),      // modems hidden from the transmit list
    val pictureRight: Boolean = false,         // PC receive: the picture on the right (default left, as in ham programs)
    val modemRows: Int = 6,                    // how many modems the transmit list shows at once (3-10)
    // pictures (ROADMAP 21)
    val cropStep: Boolean = true,              // the crop editor opens after a picture is picked
    val callsignOnPicture: Boolean = false,    // draw the callsign into a corner of sent pictures
    val callsign: String = "",
    val callsignCorner: String = "bottom-left",
    val callsignSize: Int = 8,                 // letter height, % of the picture's shorter side
)

object SettingsStore {
    private val json = Json { ignoreUnknownKeys = true; encodeDefaults = true; prettyPrint = true }
    private val file: File by lazy { File(appDataDir(), "settings.json") }

    /** The current settings; Compose screens that read it redraw when it changes. */
    var current by mutableStateOf(Settings())
        private set
    private var loaded = false

    fun load() {
        if (loaded) return
        loaded = true
        current = try {
            if (file.exists()) json.decodeFromString(Settings.serializer(), file.readText()) else Settings()
        } catch (e: Exception) {
            Settings()                          // a broken file: start from the defaults
        }
    }

    fun update(change: (Settings) -> Settings) {
        current = change(current)
        try {
            file.parentFile?.mkdirs()
            file.writeText(json.encodeToString(Settings.serializer(), current))
        } catch (_: Exception) {
            // not saved (storage full / read-only): the setting still applies until the app closes
        }
    }
}
