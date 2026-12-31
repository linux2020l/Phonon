package org.phonon.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.double
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.phonon.app.AudioDevices
import org.phonon.app.Core
import org.phonon.app.CoreModems
import org.phonon.app.ModemKind
import org.phonon.app.Pictures
import org.phonon.app.PlatformImages
import org.phonon.app.Player
import org.phonon.app.SignalPlayback
import org.phonon.app.appDataDir
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import kotlin.concurrent.thread
import kotlin.io.encoding.Base64
import kotlin.io.encoding.ExperimentalEncodingApi

/**
 * The transmit side of the new UI (the former Android TxState, now for both apps): what to
 * send and how, the encoded content (kept by the core), the built signal and its playback.
 * One object for the app's life, so tabs and turns keep everything.
 */
@OptIn(ExperimentalEncodingApi::class)
/** The strip counts the transmit screens offer for AV1 (1 = the whole picture in one). */
val STRIP_CHOICES = listOf(1, 2, 4, 8)
/** The black-and-white threshold's range on the slider, %. */
val DARK = 5f..40f

object TxModel {
    private var contentState by mutableStateOf("picture")
    /** picture | file | text | voice. A file, text or voice cannot go with a modem that
     *  carries pictures only: the modem then goes back to the last one that carries any
     *  content (the list shows the others greyed out, canCarry). */
    var content: String
        get() = contentState
        set(v) {
            contentState = v
            if (v == "camera") modemForCamera()
            else if (beforeCamera != null) { modem = beforeCamera!!; beforeCamera = null }
            if (!canCarry(modem)) {
                modem = lastDataModem
                if (family == "neural" || family == "sstv") family = "digital"
            }
        }
    /** The modem that waits while the camera, which it cannot carry, has another. */
    private var beforeCamera: String? = null

    /** The camera is chosen (or it is known now which modems carry it): one that does. */
    internal fun modemForCamera() {
        if (content != "camera" || canCarry(modem)) return
        if (beforeCamera == null) beforeCamera = modem
        modem = "air-16qam"
        family = "digital"
    }
    // a voice message: the recorded Ogg/Opus bytes, the name it is sent under, its length
    var voice by mutableStateOf<ByteArray?>(null)
    var voiceName by mutableStateOf("")
    var voiceSeconds by mutableStateOf(0.0)
    var recordingVoice by mutableStateOf(false)
    var voiceNote by mutableStateOf("")
    var image by mutableStateOf<ByteArray?>(null)
    var imageName by mutableStateOf("")
    var file by mutableStateOf<ByteArray?>(null)
    var fileName by mutableStateOf("")
    /** "Make a small video": how far it is (0..1; null: not running), and what it said last. */
    var movieDone by mutableStateOf<Float?>(null)
        private set
    var movieNote by mutableStateOf("")

    /** The chosen file is a video that can be made small enough to play while it arrives. */
    fun canMakeMovie(): Boolean = file != null && (org.phonon.app.MovieMaker.isMovie(fileName) || movie != null)

    /** The video made last, while it is the chosen file: what it was made from, for which modem and look. */
    private class MadeMovie(val ivf: ByteArray, val from: ByteArray, val name: String, val modem: String, val look: String)
    private var made by mutableStateOf<MadeMovie?>(null)
    private val movie get() = made?.takeIf { it.ivf === file }
    /** What the video's bits go to: "usual", "sharp", "smooth" (MovieMaker). */
    var movieLook by mutableStateOf("usual")
    /** The chosen file is a video made for just this modem and look. */
    fun movieIsMade(): Boolean = movie?.let { it.modem == modem && it.look == movieLook } == true

    /** The chosen video made small for the chosen modem, in the file's place (off the UI thread; another file chosen stops it). */
    fun makeMovie() {
        val chosen = file ?: return
        if (movieDone != null) return
        val (from, name) = movie?.let { it.from to it.name } ?: (chosen to fileName)
        val (modem, look) = modem to movieLook
        movieDone = 0f
        movieNote = ""
        kotlin.concurrent.thread(name = "movie", isDaemon = true) {
            val r = runCatching {
                var said = 0
                org.phonon.app.MovieMaker.withFile(from, name) { f -> org.phonon.app.MovieMaker.make(f, modem, look) { p ->
                    if ((p * 100).toInt() > said) { said = (p * 100).toInt(); post { if (movieDone != null) movieDone = p.toFloat().coerceAtMost(1f) } }
                    file === chosen
                } }
            }
            post {
                movieDone = null
                if (file !== chosen) return@post
                r.onSuccess { m ->
                    if (m == null) return@onSuccess
                    file = m.ivf
                    made = MadeMovie(m.ivf, from, name, modem, look)
                    fileName = name.substringBeforeLast('.') + org.phonon.app.MovieMaker.EXTENSION
                    movieNote = trf("%d×%d, %d frames a second, %.0f s, no sound: plays while it arrives", m.width, m.height, m.fps, m.seconds) +
                        (if (m.cut) " · " + trf("only the first %.0f s", m.seconds) else "") +
                        (if (m.slow) " · " + tr("this modem is slower: the video will wait for the sound") else "")
                }.onFailure { org.phonon.app.AppLog.error("video", it); movieNote = trf("Cannot read this video: %s", it.message ?: it.toString()) }
            }
        }
    }

    /** What happened to content dropped / pasted / shared in (Incoming): "" = nothing to say. */
    var incomingNote by mutableStateOf("")
    /** The line of "Keep for later" (what was kept, or why not); shown in incomingNote's place. */
    var keptNote by mutableStateOf("")
    var keptBad by mutableStateOf(false)
    var text by mutableStateOf("")
    private var encodedKey: List<Any?>? = null       // what the core holds now (encode())
    /** The last encoding succeeded (a failed one forgets its key, so the next change retries). */
    fun encodedOk(): Boolean = encodedKey != null
    var edit by mutableStateOf(org.phonon.app.PicEdit())   // turn, mirror, crop (CropEditor)
    var editing by mutableStateOf(false)
    var sizeIdx by mutableStateOf(-1)               // -1 = the core's default size
    // AV1 in 4 strips by default (DECISIONS E9, DESIGN E49: better than WebP at equal bytes;
    // strips show more of a picture that arrives incomplete)
    var mode by mutableStateOf("av1-4p")            // Pictures.encodePicture's mode (the author, 2026-12-14: the preview by default)
    /** The picture's form as three separate choices (the author, 2026-12-15, instead of one
     *  list of modes): codec AV1 / black and white / WebP, a preview first, the strips. They
     *  are kept in [mode], the string Pictures.encodePicture reads: "av1" whole, "av1-N" N
     *  strips, a "p" after it for the preview; "bw-N" black and white in N strips; WebP is "whole" only (the tiles / strips / hybrid WebP forms are
     *  no longer offered; the receiver still reads them). */
    val av1 get() = org.phonon.app.Pictures.isAv1(mode)
    val bw get() = org.phonon.app.Pictures.isBilevel(mode)
    /** "av1", "bw" or "webp": the codec choice of the picture's form. */
    val codec get() = if (av1) "av1" else if (bw) "bw" else "webp"
    val preview1st get() = org.phonon.app.Pictures.av1Preview(mode)
    val strips get() = if (av1 || bw) strips(mode).coerceAtLeast(1) else 1
    fun setPictureForm(codec: String = this.codec, preview: Boolean = preview1st, strips: Int = this.strips) {
        if (codec != this.codec) {
            // another codec and back: it comes back with its preview and strips as they were
            if (av1) av1Mode = mode else if (bw) bwMode = mode
            mode = when (codec) { "av1" -> av1Mode; "bw" -> bwMode; else -> "whole" }
            return
        }
        mode = when {
            bw -> "bw-$strips"
            !av1 -> "whole"
            strips <= 1 && !preview -> "av1"
            else -> "av1-$strips" + if (preview) "p" else ""
        }
    }
    private var av1Mode = "av1-4p"
    private var bwMode = "bw-8"     // (8 strips: half of the rows left at 5 % packet loss, DESIGN E52)
    /** Black and white: a pixel this many % darker than the mean around it is black; the
     *  median before it. */
    var dark by mutableStateOf(15f)
    var clean by mutableStateOf(false)
    /** The picture sent as AV1 looks like a document: how many times shorter it is in black
     *  and white (the author, 2026-12-16: a suggestion, never a switch by itself). */
    var bwHint by mutableStateOf<Double?>(null)
        internal set
    /** Black and white came out larger than AV1 did: the page should be cropped. */
    var cropHint by mutableStateOf(false)
        internal set
    private var av1Size: Pair<List<Any?>, Long>? = null     // (UI thread) the last AV1 encoding: of what, bytes

    /** After an encoding (on the UI thread): which suggestion the picture gets. */
    internal fun suggestCodec(o: org.phonon.app.ContentSet) {
        val what = listOf(image, edit, stamp(), sizeIdx)
        val usable = content == "picture" && !analogLike
        bwHint = if (usable && av1) o.bilevelBytes?.takeIf { it > 0 }?.let { o.bytes.toDouble() / it } else null
        cropHint = usable && bw && av1Size?.let { (k, n) -> k == what && o.bytes >= n } == true
        if (usable && av1) av1Size = what to o.bytes
    }
    var quality by mutableStateOf(50f)
    var grey by mutableStateOf(false)
    // before the first choice: the fastest that bears somebody walking between the devices (the author, 2026-12-28;
    // run 66: 94 of 96 codewords, air-16qam 0 of 144)
    private var modemState by mutableStateOf("air-qpsk")
    var modem: String
        get() = modemState
        set(v) {
            modemState = v
            if (!picturesOnly(v)) lastDataModem = v
        }
    /** How the chosen modem is made: what its screens ask (digital, a line scan, SSTV, ...). */
    val kind: ModemKind? get() = CoreModems.kind(modem)
    // the last chosen modem that carries any content (see content)
    private var lastDataModem = "air-qpsk"
    var family by mutableStateOf("digital")         // digital | analog | sstv | fav
    var encrypt by mutableStateOf(false)
    var passphrase by mutableStateOf("")
    var sign by mutableStateOf(false)
    var beacon by mutableStateOf(false)
    // left only by default (the author, 2026-12-09): two speakers cancel each other at some
    // frequencies (16QAM and denser fail), and a cable to a radio takes the left channel
    var speaker by mutableStateOf("left")
    // the protocol's own settings (Advanced): auto = by modem
    var fec by mutableStateOf("auto")              // auto | ldpc12 | ldpc23 | ldpc
    var depth by mutableStateOf(0)                 // interleaving depth, 0 = auto
    var repair by mutableStateOf(-1f)              // repair packets %, -1 = auto

    // what the encoded content looks like / is
    var preview by mutableStateOf<ImageBitmap?>(null)
    /** A neural picture's preview is being computed (E4a): `preview` shows the picture as
     *  cropped until the network's arrives. */
    var previewPending by mutableStateOf(false)
    var info by mutableStateOf("")
    /** A picture's sent size and bytes (or why it cannot be encoded), drawn on its preview. */
    var picLabel by mutableStateOf("")
    var encodeVersion by mutableStateOf(0)          // bumps when the core holds new content

    // the built signal and its playback
    var plan by mutableStateOf("")
    var building by mutableStateOf(false)
    /** The content is being encoded (a 4K picture: seconds). Build and Send wait for it:
     *  when it finishes the core holds the new content, and a build made before it is gone
     *  (Build became instant with C5a, so it used to finish first, and Send then failed with
     *  "signal_open first"; 2026-12-02, the author). */
    var encoding by mutableStateOf(false)
    private var encodeSeq = 0

    /** The built signal is the one for the current settings and content. */
    fun upToDate(): Boolean = !encoding && builtKey == key()
    var builtKey by mutableStateOf<List<Any?>?>(null)
    var airtime by mutableStateOf(0.0)
    /** The interleaving depth of the last build ("Auto" resolved by the core); 0 = none yet. */
    var builtDepth by mutableStateOf(0)
    var playing by mutableStateOf(false)
    var position by mutableStateOf(0.0)
    var playingAirtime by mutableStateOf(0.0)
    var playNote by mutableStateOf("")
    var moreRound by mutableStateOf(0)
    /** The packet map of the built signal: (object, label, K, packets) rows and the blocks
     *  on air (start s, end s, [(object, packet)]). */
    var mapRows by mutableStateOf(listOf<MapRowTx>())
    var blocks by mutableStateOf(listOf<TxBlockUi>())
    /** The blocks of the Send more round playing (its own timeline, from 0 s); empty when none. */
    var moreBlocks by mutableStateOf(listOf<TxBlockUi>())

    /** This screen's transmitter (the queue has its own); for the app's life. */
    val tx by lazy { org.phonon.app.CoreTransmitter() }
    val player by lazy { SignalPlayback(tx, Player(), signalDir().apply { mkdirs() }) }
    /** Where a signal too long for the memory is built (SignalPlayback). */
    internal fun signalDir() = File(appDataDir(), "cache")
    private val ui = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    /** Run on the UI thread (callbacks from pickers arrive on other threads). */
    fun post(f: () -> Unit) { ui.launch { f() } }

    /** The size presets from the core: (label, long x short box); the default's index. */
    val sizes: List<Pair<String, Pair<Int, Int>>> by lazy {
        val p = org.phonon.app.CorePictures.sizePresets()
        p.sizes.map { o ->
            (o.label + if (o.name == p.default) " (default)" else "") to (o.limit[0] to o.limit[1])
        }
    }
    /** The limits to choose from: 2K, 4K and 8K only when Settings ask for them (or one is chosen);
     *  an ML modem only up to 480p, what its networks take (Pictures.encodePicture caps it there;
     *  the author, 2026-12-05: the list offered more). */
    fun sizeChoices(): List<Pair<Int, String>> = sizes.indices
        .filter { if (mlModem()) fitsMl(it) else SettingsStore.current.bigSizes || it == sizeIdx || sizes[it].second.let { (w, _) -> w !in 2560..7680 } }
        .map { it to sizes[it].first.replace("(default)", tr("(default)")) }
    private fun mlModem() = kind == ModemKind.NEURAL
    private fun fitsMl(i: Int) = sizes[i].second.let { (w, h) -> minOf(w, h) } <= 480
    /** The limit the size list shows: the chosen one, but with an ML modem at most 480p (the
     *  choice itself is kept for the other modems). */
    fun shownSizeIdx(): Int {
        val i = if (sizeIdx < 0) defaultSize else sizeIdx
        if (mlModem() && !fitsMl(i)) return sizes.indices.filter(::fitsMl).maxByOrNull { sizes[it].second.first } ?: i
        // a chosen size this picture cannot be sent at on this modem / device: the largest that can
        val off = sizeDisabled()
        return if (i in off) sizes.indices.filter { it !in off }.maxByOrNull { sizes[it].second.first } ?: i else i
    }

    /**
     * The sizes of the list that cannot be chosen now, each with its reason (shown greyed in the
     * list, not hidden: the author, 2026-12-21, after "not enough memory" came seconds into an
     * encode of a 6000 x 4000 photo). What is sent has at most [org.phonon.app.Pictures.pixelBudget]
     * pixels (the heap / 24), and the analog line scan at most the receiver's cap
     * ([org.phonon.app.Pictures.ANALOG_MAX_PIXELS]). The pixels are estimated from the picture's
     * (edited) size and the box. An ML modem's list is cut to 480p instead; SSTV has its own size.
     */
    fun sizeDisabled(): Map<Int, String> {
        if (content != "picture" || kind == ModemKind.SSTV || mlModem()) return emptyMap()
        val (ow, oh) = editedDims() ?: return emptyMap()
        val budget = org.phonon.app.Pictures.pixelBudget()
        val analog = kind == ModemKind.ANALOG
        return sizes.indices.mapNotNull { i ->
            val (bw, bh) = sizes[i].second
            val n = org.phonon.app.Pictures.sentPixels(ow, oh, bw, bh)
            when {
                analog && n > org.phonon.app.Pictures.ANALOG_MAX_PIXELS -> i to tr("too large for the analog line scan (up to 4.2 Mpx)")
                n > budget -> i to trf("too large for this device's memory (up to %d Mpx)", budget / 1_000_000)
                else -> null
            }
        }.toMap()
    }

    /** The picture's size after the edit; read from the file's header once per picture and edit
     *  (the list asks on every redraw). */
    private fun editedDims(): Pair<Int, Int>? {
        val img = image ?: return null
        val c = dimsCache
        if (c != null && c.first === img && c.second == edit) return c.third
        val d = org.phonon.app.Pictures.editedBounds(img, edit)
        dimsCache = Triple(img, edit, d)
        return d
    }
    private var dimsCache: Triple<ByteArray, org.phonon.app.PicEdit, Pair<Int, Int>?>? = null
    val defaultSize: Int by lazy { sizes.indexOfFirst { it.first.endsWith("(default)") }.coerceAtLeast(0) }

    /** The picture settings of last time (Settings.lastPictureMode, lastQuality,
     *  lastSizeBox), at the app's start. A mode no longer offered (the WebP tiles, strips,
     *  hybrid) or a size no longer in the list leaves the default. */
    fun restorePicture(s: Settings = SettingsStore.current) {
        val m = s.lastPictureMode
        if (m == "whole" || (org.phonon.app.Pictures.inStrips(m) && strips(m) in STRIP_CHOICES)) mode = m
        if (s.lastQuality in 5f..100f) quality = s.lastQuality
        if (s.lastDark in DARK) dark = s.lastDark
        clean = s.lastClean
        val i = sizes.indexOfFirst { it.second.toList() == s.lastSizeBox }
        if (i >= 0) sizeIdx = i
    }

    /** Keeps the picture settings for the next start; writes only when one changed (it runs
     *  after each encode, TransmitScreen). */
    fun rememberPicture() {
        val box = sizes[if (sizeIdx < 0) defaultSize else sizeIdx].second.toList()
        val s = SettingsStore.current
        if (s.lastPictureMode == mode && s.lastQuality == quality && s.lastSizeBox == box && s.lastDark == dark && s.lastClean == clean) return
        SettingsStore.update { it.copy(lastPictureMode = mode, lastQuality = quality, lastSizeBox = box, lastDark = dark, lastClean = clean) }
    }
    private fun strips(m: String) = m.substringAfter("-", "1").removeSuffix("p").toIntOrNull() ?: 0

    /** No packets / FEC / Send more / encryption: the analog line scan, SSTV, the neural modems. */
    val analogLike: Boolean get() = picturesOnly(modem)

    /** The analog line scan, SSTV and the neural modems carry a picture, nothing else (the
     *  core refuses a file or text for them at Build). */
    fun picturesOnly(id: String): Boolean = CoreModems.kind(id)?.pictureOnly == true

    /** An M-FSK modem (the core's mfsk::MODEMS): PROTOCOL 19 fixes its error correction (LDPC
     *  1/2) and block length, and the core refuses any other (it said "unknown modem or FEC"
     *  when the author chose one: 2026-12-20). The screens grey both choices out; the build
     *  sends "auto" whatever was chosen for another modem. */
    fun fecFixed(id: String = modem): Boolean = CoreModems.kind(id).let { it == ModemKind.MFSK || it == ModemKind.REPEATED }

    /** The error correction list: "auto" names what it picks for the chosen modem (the
     *  author, 2026-12-20: "auto" alone did not say). */
    fun fecChoices(): List<Pair<String, String>> {
        val auto = fecName(CoreModems.defaultFec(modem))
        return listOf("auto" to (if (auto.isEmpty()) tr("auto (by modem)") else trf("auto: %s", auto)),
            "ldpc12" to tr("LDPC 1/2 (robust)"), "ldpc23" to tr("LDPC 2/3"), "ldpc" to tr("LDPC 7/8 (fast)"))
    }

    /** "ldpc23" -> "LDPC 2/3" ("ldpc" is 7/8); "" stays "". */
    internal fun fecName(fec: String): String = when (fec) {
        "" -> ""
        "ldpc" -> "LDPC 7/8"
        else -> Regex("ldpc(\\d)(\\d)").matchEntire(fec)?.let { "LDPC ${it.groupValues[1]}/${it.groupValues[2]}" } ?: fec.uppercase()
    }

    /** This modem can carry the content chosen now (the lists grey out the others). */
    fun canCarry(id: String): Boolean = when (content) {
        "picture" -> true
        "camera" -> CameraModel.fits.let { it == null || id in it }
        else -> !picturesOnly(id)
    }
    /** Why some modems of the list are grey. */
    fun greyNote(): String = if (content == "camera") tr("Greyed out: too slow for live video.") else tr("Greyed out: these modes carry a picture only.")

    /** The camera among the contents, where the device can have one. */
    fun cameraTab(): List<Pair<String, String>> = if (UiHooks.camera == null) emptyList() else listOf("camera" to tr("Live"))

    /** Extensions longer than 4 characters that are kept by [airName] (a longer "extension" may
     *  be a part of the name: "report.Smith"). */
    private val LONG_EXT = setOf("blend", "excalidraw", "flatpak", "geojson", "gcode", "ipynb", "kicad_pcb", "kicad_sch",
        "numbers", "pages", "sqlite", "swift", "torrent", "xhtml")

    /** The name a file goes on air with: its own when [own], else "file" with its extension
     *  (the receiver opens it by that), so the name tells nothing about the sender. */
    fun airName(name: String, own: Boolean): String {
        if (own) return name
        val dot = name.lastIndexOf('.')
        val ext = if (dot < 0) "" else name.substring(dot + 1).lowercase(Locale.ROOT)
        val real = ext in LONG_EXT || (Regex("[a-z0-9]{1,4}").matches(ext) && ext.any { it in 'a'..'z' })
        return if (real) "file.$ext" else "file"
    }

    /** The chosen file's name on air, as Settings is now ("" for any other content). */
    fun sentName(): String = if (content == "file") airName(fileName, SettingsStore.current.sendFileNames) else ""

    /** The File panel's line: the file, and what it is called on air when that differs. */
    fun fileLabel(): String = sentName().let { if (it == fileName) fileName else "$fileName → $it" }

    /** Everything the built signal depends on: while it differs, the button reads Build. */
    fun key(): List<Any?> = listOf(content, image, file, sentName(), text, voice, edit, stamp(), sizeIdx, mode, quality.toInt(), grey, dark.toInt(), clean, modem,
        encrypt, if (encrypt) passphrase else "", sign, fec, depth, repair.toInt(),
        SettingsStore.current.leadInMs, SettingsStore.current.fmEmphasisComp, SettingsStore.current.endSound)

    /** The core's build arguments: build(modem, fec, depth, repair_pct, fm_comp,
     *  passphrase, sign, lead_in_s, rv, end_sound), with the radio options from Settings. */
    fun buildOptions(s: Settings = SettingsStore.current, m: String = modem) = org.phonon.app.BuildOptions(m,
        if (fecFixed(m)) "auto" else fec, if (fecFixed(m)) 0 else depth,
        repair.toDouble(), s.fmEmphasisComp, if (encrypt && !picturesOnly(m)) passphrase else "", sign && !picturesOnly(m),
        s.leadInMs / 1000.0, s.endSound)

    /** How a picture is sent, as the settings are now. */
    private fun pictureSettings() = PictureSettings(mode, sizes[shownSizeIdx()].second,
        quality.toInt(), grey, stamp(), dark.toInt(), clean)

    /** What the queue sends with: the settings as they are when Send queue is pressed. */
    fun queueSettings(): QueueSettings {
        val s = SettingsStore.current
        val fileModem = if (picturesOnly(modem)) lastDataModem else modem      // (files need a modem that carries them)
        return QueueSettings(pictureSettings(), modem, buildOptions(s, modem), fileModem, buildOptions(s, fileModem),
            speaker, s.level.toDouble(), s.outputDevice, encrypt && passphrase.isEmpty(), s.sendFileNames)
    }

    /** Encode the content with the current settings (the core keeps it for the build and
     *  for the airtime list); off the UI thread. */
    fun encode() {
        // not while the crop editor is open (C3): its frame is a draft until Done
        if (editing || content == "camera") return
        // encodeKey, not key(): a modem change that does not change what the core holds
        // skips the encoding (the author, 2026-12-15: Full HD AV1 on the phone re-encoded
        // for seconds after each modem tap); the build still follows key()
        val snapshot = encodeKey()
        // the core holds the content AND the signal built from it: encoding again while it
        // plays swaps what the player reads (a turn of the phone re-ran this and the sound
        // stopped; the author). Nothing new: nothing to do; playing: after it ends.
        if (snapshot == encodedKey || playing) return
        encodedKey = snapshot
        val seq = ++encodeSeq
        encoding = true
        previewPending = false
        // the airtimes belong to the encoded content: cleared at once when the content or its
        // settings changed; a change of modem alone keeps them until the new encoding shows
        // whether the content differs (Airtimes.keepOrClear; the author, 2026-12-15: every
        // modem change recomputed the whole list)
        val what = contentKey()
        if (Airtimes.contentIs(what)) { bwHint = null; cropHint = false }
        // done: Build / Send again (only the newest request counts: LatestWorker skips the
        // ones replaced before they ran); the core's content is new, so is any build
        fun finished() = post { if (seq == encodeSeq) encoding = false }
        // one encoding at a time, the newest request next (C4b: each change of a setting
        // used to start one more thread; with an 8K photo several copies at once ran out
        // of memory)
        encoder.submit {
            try {
                post { builtKey = null }      // (the core's content is replaced below)
                when (content) {
                    "picture" -> {
                        val img = image ?: return@submit
                        val neural = org.phonon.app.Neural.isNeural(modem)
                        val o = pictureSettings().encode(tx, img, modem, edit, keep = true)
                        val pic = SentPicture.take(o.previewPng())
                        val orig = o.orig!!
                        val sent = o.sent!!
                        val text = "${orig[0]}×${orig[1]} → ${sent[0]}×${sent[1]} · " +
                            (o.sizeText ?: "${o.bytes} bytes") +
                            (o.autoGrid?.let { (gc, gr) ->
                                "\n" + trf("Sent as %d×%d tiles: in one piece it is too large for this modem.", gc, gr) } ?: "")
                        // the short line drawn on the picture (the author, 2026-12-15: the
                        // long one under it was in the way); the tiles note stays in it
                        val label = "${sent[0]}×${sent[1]} · ${sizeText(o.bytes)}" +
                            (o.autoGrid?.let { (gc, gr) -> "\n" + trf("Sent as %d×%d tiles: in one piece it is too large for this modem.", gc, gr) } ?: "")
                        post {
                            if (encodeKey() == snapshot) {
                                Airtimes.keepOrClear(o)
                                preview = pic; info = text; picLabel = label; encodeVersion++
                                suggestCodec(o)
                                if (neural) neuralPreview(snapshot)
                            }
                        }
                    }
                    else -> {
                        val isText = content == "text"
                        val isVoice = content == "voice"
                        org.phonon.app.Pictures.releaseMaster()      // (not a picture any more: its pixels go)
                        val data = when { isText -> text.toByteArray(Charsets.UTF_8); isVoice -> voice; else -> file } ?: return@submit
                        if (data.isEmpty()) return@submit
                        val o = tx.encodeFile(data,
                            when { isText -> "message.txt"; isVoice -> voiceName; else -> sentName() }, isText, modem, isVoice)
                        post { if (encodeKey() == snapshot) { Airtimes.keepOrClear(o); preview = null; info = o.sizeText ?: ""; encodeVersion++ } }
                    }
                }
            } catch (e: OutOfMemoryError) {
                // (an Error, not an Exception: on a thread it used to close the app)
                org.phonon.app.AppLog.error("encode", e)
                post { info = tr("Cannot encode: not enough memory. Choose a smaller size."); picLabel = info; encodedKey = null }
            } catch (e: Exception) {
                org.phonon.app.AppLog.error("encode", e)
                post { info = trf("Cannot encode: %s", e.message); picLabel = info; encodedKey = null }   // the next change tries again
            } finally {
                finished()
            }
        }
    }

    private val encoder = org.phonon.app.LatestWorker("encode")

    /** The neural picture's own preview (the decoder network: seconds; E4a), after the
     *  encoding, on a thread of its own; shown only if the content is still the same. */
    private fun neuralPreview(snapshot: List<Any?>) {
        previewPending = true
        val version = encodeVersion
        previewer.submit {
            val pic = runCatching {
                SentPicture.take(tx.neuralPreview().png())
            }.getOrNull()
            post {
                if (encodeVersion == version && encodeKey() == snapshot) {
                    if (pic != null) preview = pic
                    previewPending = false
                }
            }
        }
    }

    private val previewer = org.phonon.app.LatestWorker("neural-preview")

    /** What the content is made from, without the modem: the airtimes go when it changes. */
    private fun contentKey(): List<Any?> = listOf(content, image, file, sentName(), text, voice, edit, stamp(), sizeIdx, mode,
        quality.toInt(), grey, dark.toInt(), clean)

    /** Everything the encoded content depends on: the content and its settings, and of the
     *  modem only [encodeShape]. */
    internal fun encodeKey(): List<Any?> = contentKey() + listOf(encodeShape(modem))

    /** What of modem [id] the encoding uses (Pictures.encodePicture, core encode_file):
     *  an SSTV mode its own picture size, a neural modem its own network (both: the id);
     *  the analog line scan nothing but being analog; an AV1 or black-and-white picture nothing (the core cuts
     *  it into parts at build, for the modem then); a WebP picture or a file the modem's
     *  symbol size (the part limit that grows the tile grid; the file's cut), read as
     *  [org.phonon.app.CorePictures.objectLimit]. Same shape: no new encoding. */
    internal fun encodeShape(id: String): Any = when {
        CoreModems.kind(id).let { it == ModemKind.SSTV || it == ModemKind.NEURAL } -> id
        CoreModems.kind(id) == ModemKind.ANALOG -> "analog"
        content == "picture" && org.phonon.app.Pictures.inStrips(mode) -> "digital"
        else -> objectLimits.getOrPut(id) { runCatching { org.phonon.app.CorePictures.objectLimit(id) }.getOrDefault(-1L) }
            .let { if (it < 0) id else it }
    }
    private val objectLimits = HashMap<String, Long>()     // (a table lookup in the core; asked once per modem)

    /** A Build step stays (stability plan E3) only for encrypted
     *  content while Settings asks for it (the passphrase's key derivation takes seconds on
     *  a phone: Build does it before Transmit is pressed). Everything else builds by itself:
     *  its plan takes milliseconds since E2. */
    fun needsBuildStep(): Boolean = needsBuildStep(modem, encrypt, SettingsStore.current.buildEncrypted)

    fun needsBuildStep(modem: String, encrypt: Boolean, buildEncrypted: Boolean): Boolean {
        // (the neural modems build by themselves since E4: their signal takes 5 ms; the
        // encoder runs when the picture is chosen, its preview after it in the background)
        // (SSTV too since E6 and the analog line scan since E5: their signals are made
        // while they are read)
        // (neural, analog and SSTV pictures are never encrypted: the switch does not apply
        // to them; the core refuses an encrypted analog build with a message)
        return encrypt && buildEncrypted && !picturesOnly(modem)
    }

    /** There is something to send. */
    fun hasSource(): Boolean = when (content) {
        "picture" -> image != null; "file" -> file != null; "voice" -> voice != null && !recordingVoice; "camera" -> false; else -> text.isNotBlank()
    }

    /** Encryption is on and its passphrase is still empty. */
    fun keyMissing(): Boolean = encrypt && passphrase.isEmpty() && !analogLike

    /** The settings of the last build that failed (its error is in `plan`): no new
     *  automatic build for them, and the button says why it is off. */
    var failedKey by mutableStateOf<List<Any?>?>(null)

    /** Build without a button press (E3): after each change, once the content is encoded,
     *  unless a Build step stays (needsBuildStep) or nothing new is to be built. */
    fun autoBuild() {
        if (editing || needsBuildStep() || encoding || playing || !hasSource() || keyMissing()) return
        val k = key()
        if (builtKey == k || failedKey == k) return
        build()
    }

    /** The main button: its text, and whether it can be pressed. */
    fun mainButton(): Pair<String, Boolean> {
        val ready = upToDate()
        if (content == "camera") return tr("Transmit") to (CameraModel.ready && canCarry(modem) && speakerFree)
        val send = if (beacon) tr("Transmit (beacon)") else tr("Transmit")
        val usable = hasSource() && !keyMissing() && !building && !encoding
        return when {
            ready -> send to (usable && !TxQueue.running)      // (one speaker: the queue plays on it)
            needsBuildStep() -> (if (building) tr("Building…") else if (encoding) tr("Preparing…") else tr("Build signal")) to usable
            // built by itself: Transmit as soon as it is; off while preparing or after an error
            failedKey == key() || !hasSource() || keyMissing() -> send to false
            else -> tr("Preparing…") to false
        }
    }

    /** What the main button does. */
    fun mainAction() { if (content == "camera") CameraModel.start() else if (upToDate()) play() else build() }

    /** The line under the buttons when nothing plays: the plan, an error, or what to do. */
    fun planLine(): String = when {
        TxQueue.running -> tr("The queue is sending: this can go when it ends.")
        content == "camera" -> ""
        upToDate() || building || failedKey == key() -> plan
        needsBuildStep() && builtKey != null -> tr("Settings changed: press Build signal.")
        else -> ""
    }

    fun build() {
        val snapshot = key()
        val seq = ++buildSeq
        building = true
        if (needsBuildStep()) plan = tr("Building…")
        // the settings as they are now (the job runs later, on its own thread)
        val options = buildOptions()
        fun done() { if (seq == buildSeq) building = false }
        // the content this build is made from: a new encoding that started meanwhile
        // replaces it in the core (and refuses the build there: "changed while building"),
        // so then neither the result nor the error counts; the end of that encoding
        // brings the next build (encodeVersion is a key of the automatic one)
        val version = encodeVersion
        fun current() = encodeVersion == version && !encoding
        // one build at a time, the newest next (E3: builds follow every change; each used
        // to start a thread of its own)
        builder.submit {
            try {
                val o = tx.build(options)
                val rows = o.rowList().map { MapRowTx(it.obj, it.label, it.k, it.n) }
                val blks = o.blockList().map { TxBlockUi(it.start, it.end, it.packets) }
                post {
                    plan = humanPlan(humanFec(o.text))
                    airtime = o.airtime
                    builtDepth = o.depth
                    mapRows = rows
                    blocks = blks
                    moreRound = 0
                    moreBlocks = emptyList()
                    if (current()) { builtKey = snapshot; failedKey = null }
                    done()
                }
            } catch (e: OutOfMemoryError) {
                // (an Error, not an Exception: "Building…" stayed for ever; C5a)
                post { plan = tr("Cannot encode: not enough memory. Choose a smaller size."); builtKey = null; if (current()) failedKey = snapshot; done() }
            } catch (e: Exception) {
                post { plan = trf("Error: %s", e.message); builtKey = null; if (current()) failedKey = snapshot; done() }
            }
        }
    }

    private val builder = org.phonon.app.LatestWorker("build")
    private var buildSeq = 0

    /** Nothing plays: neither this screen's signal nor the queue's. */
    val speakerFree: Boolean get() = !playing && !TxQueue.running && !LinkModel.view.sending

    /** Why a transmission now would not be heard, or null: the chosen output is not there
     *  (unplugged: the sound would go to the system's default) or the volume is 0 (the
     *  author, 2026-12-15, ROADMAP UI item 12). */
    fun soundWarning(s: Settings = SettingsStore.current,
                     outputs: List<String> = AudioDevices.outputs().map { it.label },
                     silent: Boolean? = AudioDevices.outputSilent()): String? = when {
        s.outputDevice != org.phonon.app.SYSTEM_DEFAULT && s.outputDevice !in outputs ->
            trf("The output \"%s\" is not connected: the sound would go to the system's default output.", s.outputDevice)
        silent == true -> tr("The media volume is 0: nothing would be heard.")
        else -> null
    }

    private fun linkWarning(): String? =
        if (LinkModel.active) tr("A two-way link is on: this transmission would disturb it. Send from the Link screen.") else null

    internal fun warning(): String? = linkWarning() ?: soundWarning()

    /** The camera went on air, or is off it (CameraModel): the screen's Stop and the notification are the same. */
    internal fun onAir(on: Boolean) {
        playing = on
        position = 0.0
        playNote = ""
        Notices.changed()
    }

    /** The seconds of what plays, or would; 0: not known (a camera has no end). */
    fun shownAirtime(): Double = if (CameraModel.on) 0.0 else if (playingAirtime > 0) playingAirtime else airtime

    /** A warning waiting for an answer (TxWarning): its text and what "Send anyway" does. */
    var pendingWarning by mutableStateOf<Pair<String, () -> Unit>?>(null)

    fun play(more: Boolean = false, checked: Boolean = false) {
        if (TxQueue.running) return
        if (!checked) warning()?.let { w -> pendingWarning = w to { play(more, checked = true) }; return }
        if (more) {
            val o = runCatching { tx.buildMore(moreRound + 1) }.getOrNull() ?: return
            moreRound++
            playingAirtime = o.airtime
            playNote = o.text
            moreBlocks = o.blockList().map { TxBlockUi(it.start, it.end, it.packets) }
        } else {
            moreBlocks = emptyList()
            playingAirtime = airtime
            playNote = ""
        }
        position = 0.0
        playing = true
        Notices.changed()
        val s = SettingsStore.current
        val dev = AudioDevices.outputs().firstOrNull { it.label == s.outputDevice }
        org.phonon.app.AppLog.event("send: $modem, %.1f s on air%s%s".format(java.util.Locale.US, playingAirtime, if (more) ", more" else "", if (beacon) ", beacon" else ""))
        player.start(speaker, s.level.toDouble(), more, dev, loop = beacon && !more,
            onProgress = { post { playNote = it } },
            onReady = { p -> post { if (p.onDisk) playNote = String.format(Locale.US, "built on disk first (%.1fx real time)", p.rate) } },
            onEnd = { org.phonon.app.AppLog.event("send: end"); post { playing = false; Notices.changed() } },
            onError = { org.phonon.app.AppLog.error("send", it); post { playNote = trf("Error: %s", it) } })
        thread(name = "tx-position", isDaemon = true) {
            while (playing) {
                val f = player.framesPlayed
                val period = player.periodFrames
                val t = (if (period > 0) f % period else f) / 48000.0
                post { position = t }
                Thread.sleep(100)
            }
        }
    }

    /** [why]: what the screen says about it (the output was unplugged); "": the user stopped it. */
    fun stop(why: String = "") {
        CameraModel.stop(why)
        player.stop()
        if (why.isNotEmpty()) playNote = why
    }

    /** The test card follows the size limit: Full HD above 480p, else the small one. Until
     *  another picture (or one of the two cards) is chosen. */
    var autoCard by mutableStateOf(false)

    fun followCard() {
        if (!autoCard || editing || !edit.identity) return      // (a frame drawn on this card stays its own)
        val full = sizes[if (sizeIdx < 0) defaultSize else sizeIdx].second.let { (w, h) -> minOf(w, h) } > 480
        val name = if (full) "test card Full HD" else "test card"
        if (image != null && imageName == name) return
        image = (if (full) UiHooks.asset("test_card_full.png") else smallCard()) ?: return
        imageName = name
    }

    /** An easter egg (the author, 2026-12-15): the small test card is, one time in ten, one of
     *  two cat pictures (samples/egg_*.jpg) instead, 5 % each. They take turns (the first one
     *  random): picked at random, the author saw the same one four times in a row. A missing
     *  egg falls back to the card. */
    var eggChance = 0.1
    private val eggs = listOf("egg_password_cat.jpg", "egg_two_cats.jpg")
    private var nextEgg = kotlin.random.Random.nextInt(2)
    fun smallCard(): ByteArray? {
        if (kotlin.random.Random.nextDouble() >= eggChance) return UiHooks.testCard()
        val egg = eggs[nextEgg]
        nextEgg = 1 - nextEgg
        return UiHooks.asset(egg) ?: UiHooks.testCard()
    }

    /** A new picture to send: no edit yet; the crop editor opens if Settings ask for it. */
    fun setImage(bytes: ByteArray, name: String, crop: Boolean = SettingsStore.current.cropAfterPick) {
        autoCard = false
        org.phonon.app.Pictures.releaseMaster()      // (the old picture's decoded master)
        image = bytes
        imageName = name
        edit = org.phonon.app.PicEdit()
        editing = crop
    }

    /** A name and the ORIGINAL bytes of what the screen holds (the picked file as it was, not
     *  the encoded WebP), for To send; null when there is nothing (or for a voice message). */
    fun keepable(): Pair<String, ByteArray>? = when (content) {
        "picture" -> image?.let { b -> pictureName(imageName, b) to b }
        "file" -> file?.let { b -> StorageModel.safeName(fileName.ifEmpty { "file" }) to b }
        "text" -> text.takeIf { it.isNotBlank() }?.let { s -> textName(s) to s.toByteArray(Charsets.UTF_8) }
        else -> null
    }

    /** Something to keep (cheap: no copy of the bytes), for the button's enabled state. */
    val canKeep: Boolean get() = when (content) {
        "picture" -> image != null
        "file" -> file != null
        "text" -> text.isNotBlank()
        else -> false
    }

    /** "Keep for later": the screen's content into the To send folder, off the UI thread. */
    fun keepForLater() {
        keptBad = false
        val k = keepable()
        if (k == null) { keptNote = tr("Nothing to keep yet"); keptBad = true; return }
        val (name, bytes) = k
        StorageModel.act({ line, bad -> keptNote = line; keptBad = bad }) {
            trf("Kept in To send: %s", StorageModel.keep(name, bytes))
        }
    }

    /** The picked picture's name, with an extension told by its first bytes when it has none
     *  (Android's gallery gives names without one). */
    fun pictureName(name: String, b: ByteArray): String {
        val n = StorageModel.safeName(name.ifEmpty { "picture" })
        if (n.substringAfterLast('.', "").lowercase().let { it.isNotEmpty() && IncomingContent.isPicture("x.$it") }) return n
        fun at(i: Int, c: Char) = b.size > i && b[i] == c.code.toByte()
        val ext = when {
            b.size > 3 && b[0] == 0x89.toByte() && at(1, 'P') -> "png"
            b.size > 3 && b[0] == 0xFF.toByte() && b[1] == 0xD8.toByte() -> "jpg"
            at(0, 'R') && at(8, 'W') && at(9, 'E') -> "webp"
            at(0, 'G') && at(1, 'I') && at(2, 'F') -> "gif"
            else -> "png"
        }
        return "$n.$ext"
    }

    /** A text's file name: its first words (letters and digits), else message_<stamp>.txt. */
    fun textName(text: String): String {
        val words = Regex("[\\p{L}\\p{N}]+").findAll(text).take(5).map { it.value }.joinToString("_").take(40)
        return if (words.isNotEmpty()) "$words.txt"
        else SimpleDateFormat("'message_'yyyyMMdd_HHmmss'.txt'", Locale.US).format(Date())
    }

    /** The callsign to draw on the picture (Settings), or null. */
    fun stamp(): org.phonon.app.Stamp? = SettingsStore.current.let {
        if (it.callsignOnPicture && it.callsign.isNotBlank())
            org.phonon.app.Stamp(it.callsign, it.callsignCorner, it.callsignSize / 100f) else null
    }

    /** Record / stop a voice message (the microphone permission first). */
    fun toggleVoice() {
        if (recordingVoice) {
            val (bytes, secs) = UiHooks.voiceStop()
            recordingVoice = false
            voiceSeconds = secs
            if (bytes != null && bytes.isNotEmpty()) {
                voice = bytes
                voiceName = SimpleDateFormat("'voice_'yyyyMMdd_HHmmss'.opus'", Locale.US).format(Date())
                voiceNote = ""
            } else voiceNote = tr("Nothing recorded")
            return
        }
        UiHooks.requestMic { ok ->
            post {
                if (!ok) { voiceNote = tr("No microphone permission"); return@post }
                recordingVoice = runCatching { UiHooks.voiceStart() }.getOrDefault(false)
                if (!recordingVoice) voiceNote = tr("Voice messages are recorded on the phone (Android 10 or newer) for now.")
            }
        }
    }

    /** Play the recorded voice message back (it is saved in the app's folder first). */
    fun playVoice() {
        val v = voice ?: return
        val f = File(appDataDir(), "voice_play.opus")
        runCatching { f.writeBytes(v); UiHooks.playAudio(f.path) }
    }

    /** The signal as a WAV into the app's "sent" folder (dated name); written by the core in
     *  pieces (a long transmission is never whole in memory). */
    fun saveWav() {
        val ok = org.phonon.app.Jobs.submit("save-wav") {
            val dir = RxModel.recordDir.apply { mkdirs() }       // the WAV folder (Settings)
            val f = File(dir, SimpleDateFormat("yyyy-MM-dd_HH-mm-ss", Locale.US).format(Date()) + "_$modem.wav")
            val note = runCatching {
                tx.signalSave(f.path, speaker, SettingsStore.current.level.toDouble(), false)
                String.format(Locale.US, "WAV saved: %s (%.1f MB)", f.path, f.length() / 1e6)
            }.getOrElse { "WAV not saved: ${it.message}" }
            post { playNote = note }
        }
        if (!ok) playNote = tr("Busy, try again")      // the shared job pool is full (I8)
    }

    /** The key's state for signing: {} = no key yet. */
    /** My signing key (null: none, or it could not be read). */
    fun keyInfo(): org.phonon.app.KeyInfo? = runCatching { org.phonon.app.CoreKeys.mine() }.getOrNull()
}

/** A row of the packet map: one object (picture part, file part), its K and packets sent. */
data class MapRowTx(val obj: Int, val label: String, val k: Int, val n: Int)

/** A block on air: [start, end) seconds and its (object, packet) list. */
data class TxBlockUi(val start: Double, val end: Double, val packets: List<Pair<Int, Int>>)
