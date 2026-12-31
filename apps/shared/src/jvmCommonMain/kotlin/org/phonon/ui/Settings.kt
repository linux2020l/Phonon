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
    val look: String = "phosphor",             // the colours, of the icon too: Look.id
    val simpleIcon: Boolean = false,           // the icon with four points and no texture, at every size
    val language: String = "en",               // en | uk
    // (no "ui" any more: UI v1 removed 2026-12-20; an old file's "ui" is ignored)
    // receiving
    val inputDevice: String = "System default",
    val micSource: Int = -1,                   // Android MediaRecorder.AudioSource; -1 = the first offered
    val saveAudio: Boolean = false,            // keep a recording of what was heard (big: off by default; the author)
    val receivedFolder: String = "",           // where received pictures / files go ("" = <app folder>/received)
    val wavFolder: String = "",                // where WAV files go: recordings and Save WAV ("" = <app folder>/recordings)
    // the oldest recordings are deleted when a new one starts over this (0 = no limit, the
    // default since 2026-12-23: the author). (Renamed from recordingsLimitGb: settings files
    // saved every field, so the old default 5 would have gone on deleting)
    val keepRecordingsGb: Int = 0,
    val storageView: String = "list",          // Storage's Received / To send: "list" | "grid" (a gallery of squares)
    val packetGrid: Boolean = false,           // packet map as classic squares (false: one strip per part)
    val autoSave: Boolean = true,              // save everything received as it completes
    val autoStop: Boolean = false,             // stop listening when a transmission ends (complete)
    val idleStopH: Int = 2,                    // stop listening after so many hours with nothing received (0 = never; IdleStop)
    val detectSstv: Boolean = true,            // classic SSTV next to Phonon
    // waterfall (ROADMAP 21): off is allowed but not recommended
    val waterfall: Boolean = true,
    val constellation: Boolean = false,        // its panel shows the constellation instead (a tap switches)
    val constellationAfter: Boolean = true,    // the constellation for 10 s after a reception (PointsPeek)
    val waterfallRowsPerS: Int = 20,           // speed: new rows per second
    val waterfallFps: Int = 25,                // refresh: the recorder's blocks per second (recorderBlockMs = 1000 / this)
    val fftSize: Int = 2048,
    val waterfallRange: Int = 60,              // contrast: dB from dark to full colour (10-80; less = more contrast)
    val waterfallBrightness: Int = 6,          // dB the noise floor is lifted (-10..20)                   // frequency resolution: 48000 / fftSize Hz per bin
    val spectrumPlot: Boolean = false,         // an SDR-style spectrum line above the waterfall
    // the waterfall's band (ROADMAP "Waterfall band zoom"): full 0-24 kHz | auto (the band of
    // the transmission being received, full between them) | manual (zoomFromHz-zoomToHz)
    val waterfallBand: String = "auto",
    val zoomFromHz: Int = 300,
    val zoomToHz: Int = 3000,
    // classic | theme (the look's own colour) | grey. (Renamed from "colours": settings files hold every field, so the
    // old default "phosphor" would have stayed; classic since 2026-12-31, the author: weak signals are seen better)
    val waterfallColours: String = "classic",
    // sending
    val outputDevice: String = "System default",
    val level: Float = 1.0f,
    val favourites: Set<String> = emptySet(),  // starred modems (the ★ tab)
    val hidden: Set<String> = emptySet(),      // modems hidden from the transmit list
    val recentModems: List<String> = emptyList(), // the recent row's places, in order (ModemList.pick, RECENT_SLOTS)
    val recentUse: List<String> = emptyList(), // the modems the user chose, newest first: which place a new one takes
    val recentRow: Boolean = false,            // the recent modems as a row above the content (phone, tablet; off by default since 2026-12-15, the author)
    val pictureRight: Boolean = false,         // PC receive: the picture on the right (default left, as in ham programs)
    val modemRows: Int = 6,                    // how many modems the transmit list shows at once (3-10)
    // the transmit list's folders (ROADMAP 1 C+D): each folder's last chosen modem, by
    // ModemList.folderKeys ("ch:radio", "mod:16QAM", "sstv:PD"), and Phonon grouped by
    // modulation instead of by channel
    val folderModems: Map<String, String> = emptyMap(),
    val groupByModulation: Boolean = false,
    val lastModem: String = "",                // the modem chosen last (ModemList.pick), taken again at the start
    // the picture settings used last, taken again at the start (the author, 2026-12-15;
    // TxModel.rememberPicture / restorePicture): the mode string, quality, size limit box
    val lastPictureMode: String = "",
    val lastQuality: Float = -1f,
    val lastSizeBox: List<Int> = emptyList(),
    val lastDark: Float = 15f,                 // black and white: the threshold, %, and the median
    val lastClean: Boolean = false,
    val longAirtimeMin: Int = 10,
    val bigSizes: Boolean = false,             // 2K, 4K and 8K among the size limits (long on air; the author: off, 2K since 2026-12-05)
    val queueGapS: Int = 2,                    // the queue: seconds of silence between two transmissions
    // the live camera's delay: short | usual | long (the core's live.rs, Delay)
    val liveDelay: String = "usual",
    // the radio (old screens' options, kept by DECISIONS I5): a tone before each
    // transmission keys a VOX and opens a slow squelch (0 = none; ultra never takes one),
    // and the FM pre-emphasis compensation (the radio lifts the top carriers ~8 dB into
    // its limiter, DESIGN M5)
    val leadInMs: Int = 0,
    val fmEmphasisComp: Boolean = false,
    // two short tones after an audible M-FSK transmission, so a person hears it is over
    // (the core's tx::end_sound; on by default, the author 2026-12-19)
    val endSound: Boolean = true,
    // a sent file's own name goes on air (everyone who hears it can read it); off by default:
    // "file.pdf" goes instead (TxModel.airName; DECISIONS E13, the author 2026-12-21)
    val sendFileNames: Boolean = false,
    val buildEncrypted: Boolean = true,        // encrypted content keeps a Build step (Argon2id: seconds on a phone; E3)              // warn when the chosen modem needs longer on air (min; 0 = never; E1)
    // pictures (ROADMAP 21)
    // the crop editor opens after a picture is picked; off by default (the author, 2026-12-04).
    // (renamed from cropStep: settings files saved every field, so the old name's "true"
    // would have kept it on; an unknown key is ignored on load)
    val cropAfterPick: Boolean = false,
    val callsignOnPicture: Boolean = false,    // draw the callsign into a corner of sent pictures
    val callsign: String = "",
    val betaNoticeSeen: String = "",           // the version (About line) whose beta notice was closed: shown once per version
    val callsignCorner: String = "bottom-left",
    val callsignSize: Int = 8,                 // letter height, % of the picture's shorter side
    // the two-way link (EXPERIMENT exp/two-way; LinkModel)
    val linkName: String = "",                 // what the partner sees, up to 9 letters; "": nobody can call
    val linkWay: Int = LinkModel.AIR,          // LinkModel.RADIO, AIR, ULTRA: between radios, through the air, through the air unheard
    val linkPauseS: Int = 2,                   // a radio (keyed by its VOX, a tone first): from the partner's end to our first block
    val linkCloses: Int = 1,                   // a silent link closes after LinkModel.CLOSES[it] minutes; 0 there: never
    val linkRings: Boolean = true,             // a call here is answered with "it rings" by the device itself (never by radio)
    val linkWaits: Int = -1,                   // "Wait for a call" hears calls in every way (-1), or in this one (LinkModel.AIR, RADIO, ULTRA)
    val linkForm: PicForm = PicForm(),         // how a picture is encoded: the last choice
    val linkSignal: Boolean = true,            // the PC's card with what the receiver hears: unfolded
    // the update check (UpdateCheck, DECISIONS I9): on by default, but nothing goes to the
    // network before the user answered the first-start question (updateAsked)
    val updateCheck: Boolean = true,
    val updateAsked: Boolean = false,
    val updateCheckedAt: Long = 0,             // when GitHub last answered (ms since 1970)
    val updateNotified: String = "",           // the version already notified (once per version)
    val updateOffer: UpdateCheck.Release? = null,   // the newer version last found: the app says so by itself, also without internet
    val updateHidden: Long = 0,                // the day (since 1970) on which that line was closed: back tomorrow
)

object SettingsStore {
    private val json = Json { ignoreUnknownKeys = true; encodeDefaults = true; prettyPrint = true }
    private val file: File by lazy { File(appDataDir(), "settings.json") }

    /** The current settings; Compose screens that read it redraw when it changes. */
    var current by mutableStateOf(Settings())
        private set
    private var loaded = false
    /** The file could not be read: the defaults are used, the old one is kept as settings.bad.json. */
    var damaged by mutableStateOf(false)
    /** The saved settings are in [current] (before: the defaults; a notice shown once per
     *  version waits for this, or it would flash up at every start). */
    var ready by mutableStateOf(false)
        private set

    fun load() {
        if (loaded) return
        loaded = true
        current = read(file)
        ready = true
    }

    internal fun read(file: File): Settings = try {
        if (file.exists()) json.decodeFromString(Settings.serializer(), file.readText()) else Settings()
    } catch (e: Exception) {
        // a broken file: start from the defaults, but keep it (the next change writes a new one)
        org.phonon.app.AppLog.error("settings load", e)
        runCatching { file.copyTo(File(file.absoluteFile.parentFile, "settings.bad.json"), overwrite = true) }
        damaged = true
        Settings()
    }

    fun update(change: (Settings) -> Settings) {
        load()                                  // (never the defaults over a file not read yet)
        current = change(current)
        try {
            file.parentFile?.mkdirs()
            // (no wait for the disk: a slider saves at every step, on the UI thread)
            org.phonon.app.writeWhole(file, json.encodeToString(Settings.serializer(), current).toByteArray(), sync = false)
        } catch (e: Exception) {
            org.phonon.app.AppLog.error("settings save", e)
            // not saved (storage full / read-only): the setting still applies until the app closes
        }
    }
}
