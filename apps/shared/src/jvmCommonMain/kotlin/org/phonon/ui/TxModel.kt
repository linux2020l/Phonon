package org.phonon.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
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

/** A modem of the transmit list: its id, its label (with kbit/s), and its family tab. */
data class ModemChoice(val id: String, val label: String, val family: String) {
    /** The modem's raw bit rate (kbit/s) from its label "name  (117.3 kbit/s, ...)"; null: analog / SSTV. */
    val rawKbps: Double? get() = Regex("""\(([\d.]+) kbit/s""").find(label)?.groupValues?.get(1)?.toDoubleOrNull()
    /** The name in the lists: the id ("air-16qam"), but a neural modem by its version,
     *  as its description says ("Neural V2 (h16)", from the label "air-jscc-h16-ml  (NEURAL
     *  V2 (h16), newer: ...)"): two ids that differ in one letter told the user nothing. */
    val listName: String get() {
        val id = label.substringBefore("  (")
        if ("-jscc-" !in id) return id
        val inner = label.substringAfter("  (", "").substringBefore(", ").trim()
        return if (inner.startsWith("NEURAL ")) "Neural " + inner.removePrefix("NEURAL ") else id
    }
    val rawText: String get() = rawKbps?.let { if (it >= 10) "%.0f kbit/s".format(java.util.Locale.US, it) else "%.1f kbit/s".format(java.util.Locale.US, it) } ?: ""
}

/** "Where the sound goes": a preset names a modem (the mockup's PRESETS). */
val PRESETS = listOf(
    Triple("radio", "Radio", "narrow-bpsk"),
    Triple("room", "Room", "room-16qam"),
    Triple("close", "Close", "air-16qam"),
    Triple("ultra", "Ultra", "ultra-16qam"),
)

/**
 * The transmit side of the new UI (the former Android TxState, now for both apps): what to
 * send and how, the encoded content (kept by the core), the built signal and its playback.
 * One object for the app's life, so tabs and turns keep everything.
 */
@OptIn(ExperimentalEncodingApi::class)
object TxModel {
    private var contentState by mutableStateOf("picture")
    /** picture | file | text | voice. A file, text or voice cannot go with a modem that
     *  carries pictures only: the modem then goes back to the last one that carries any
     *  content (the list shows the others greyed out, canCarry). */
    var content: String
        get() = contentState
        set(v) {
            contentState = v
            if (!canCarry(modem)) {
                modem = lastDataModem
                if (family == "neural" || family == "sstv") family = "digital"
            }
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
    /** What happened to content dropped / pasted / shared in (Incoming): "" = nothing to say. */
    var incomingNote by mutableStateOf("")
    var text by mutableStateOf("")
    private var encodedKey: List<Any?>? = null       // what the core holds now (encode())
    /** The last encoding succeeded (a failed one forgets its key, so the next change retries). */
    fun encodedOk(): Boolean = encodedKey != null
    var edit by mutableStateOf(org.phonon.app.PicEdit())   // turn, mirror, crop (CropEditor)
    var editing by mutableStateOf(false)
    var sizeIdx by mutableStateOf(-1)               // -1 = the core's default size
    var mode by mutableStateOf("whole")             // whole | hybrid | tiles | strips
    var quality by mutableStateOf(50f)
    var grey by mutableStateOf(false)
    private var modemState by mutableStateOf("air-16qam")
    var modem: String
        get() = modemState
        set(v) {
            modemState = v
            if (!picturesOnly(v)) lastDataModem = v
        }
    // the last chosen modem that carries any content (see content)
    private var lastDataModem = "air-16qam"
    var family by mutableStateOf("digital")         // digital | analog | sstv | fav
    var encrypt by mutableStateOf(false)
    var passphrase by mutableStateOf("")
    var sign by mutableStateOf(false)
    var beacon by mutableStateOf(false)
    var speaker by mutableStateOf("both")
    // the protocol's own settings (Advanced): auto = by modem
    var fec by mutableStateOf("auto")              // auto | ldpc12 | ldpc23 | ldpc | rs
    var depth by mutableStateOf(0)                 // interleaving depth, 0 = auto
    var repair by mutableStateOf(-1f)              // repair packets %, -1 = auto
    var band by mutableStateOf("own")              // own | 1000-2000 | 300-2700

    // what the encoded content looks like / is
    var preview by mutableStateOf<ImageBitmap?>(null)
    /** A neural picture's preview is being computed (E4a): `preview` shows the picture as
     *  cropped until the network's arrives. */
    var previewPending by mutableStateOf(false)
    var info by mutableStateOf("")
    var encodeVersion by mutableStateOf(0)          // bumps when the core holds new content
    val airtimes = mutableStateMapOf<String, Double>()
    /** The airtimes are being worked out (new content or another list): a missing one is
     *  shown as a pulsing "…", not as a dash (UI fix 2026-12-02, the author: the old values
     *  stayed on screen while new ones were computed). */
    var airtimesPending by mutableStateOf(false)
    private var airtimeSeq = 0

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
    var playing by mutableStateOf(false)
    var position by mutableStateOf(0.0)
    var playingAirtime by mutableStateOf(0.0)
    var playNote by mutableStateOf("")
    var moreRound by mutableStateOf(0)
    /** The packet map of the built signal: (object, label, K, packets) rows and the blocks
     *  on air (start s, end s, [(object, packet)]). */
    var mapRows by mutableStateOf(listOf<MapRowTx>())
    var blocks by mutableStateOf(listOf<TxBlockUi>())

    val player by lazy { SignalPlayback(Player(), File(appDataDir(), "cache").apply { mkdirs() }) }
    private val ui = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    /** Run on the UI thread (callbacks from pickers arrive on other threads). */
    fun post(f: () -> Unit) { ui.launch { f() } }

    /** The size presets from the core: (label, long x short box); the default's index. */
    val sizes: List<Pair<String, Pair<Int, Int>>> by lazy {
        val j = Json.parseToJsonElement(Core.str("size_presets")).jsonObject
        val default = j["default"]!!.jsonPrimitive.content
        j["sizes"]!!.jsonArray.map { e ->
            val o = e.jsonObject
            val b = o["box"]!!.jsonArray
            (o["label"]!!.jsonPrimitive.content + if (o["name"]!!.jsonPrimitive.content == default) " (default)" else "") to
                (b[0].jsonPrimitive.int to b[1].jsonPrimitive.int)
        }
    }
    val defaultSize: Int by lazy { sizes.indexOfFirst { it.first.endsWith("(default)") }.coerceAtLeast(0) }

    /** Our modems (by raw bit rate, fastest first) and the 40 SSTV modes, by family. */
    val modems: List<ModemChoice> by lazy {
        fun pairs(name: String) = Json.parseToJsonElement(Core.str(name)).jsonArray.map {
            it.jsonArray[0].jsonPrimitive.content to it.jsonArray[1].jsonPrimitive.content }
        // by raw bit rate, fastest first (the author: the core's order is by the time for a
        // small file, which put 4096QAM third)
        // tabs (the author, 2026-11-29): Phonon = digital + the analog line scan, Neural = "-ml"
        pairs("modem_choices").map { (id, l) -> ModemChoice(id, l, if (id.endsWith("-ml")) "neural" else "digital") }
            .sortedByDescending { it.rawKbps ?: -1.0 } +
            pairs("sstv_choices").map { (id, l) -> ModemChoice(id, l, "sstv") }
    }

    /** No packets / FEC / Send more / encryption: the analog line scan, SSTV, the neural modems. */
    val analogLike: Boolean get() = picturesOnly(modem)

    /** The analog line scan, SSTV and the neural modems carry a picture, nothing else (the
     *  core refuses a file or text for them at Build). */
    fun picturesOnly(id: String): Boolean = id.endsWith("-analog") || id.startsWith("sstv-") || id.endsWith("-ml")

    /** This modem can carry the content chosen now (the lists grey out the others). */
    fun canCarry(id: String): Boolean = content == "picture" || !picturesOnly(id)

    /** Everything the built signal depends on: while it differs, the button reads Build. */
    fun key(): List<Any?> = listOf(content, image, file, text, voice, edit, stamp(), sizeIdx, mode, quality.toInt(), grey, modem,
        encrypt, if (encrypt) passphrase else "", sign, fec, depth, repair.toInt(), band,
        SettingsStore.current.leadInMs, SettingsStore.current.fmEmphasisComp)

    /** The core's build arguments: build(modem, fec, rs_parity, depth, repair_pct, fm_comp,
     *  passphrase, sign, lead_in_s), with the radio options from Settings. */
    fun buildArgs(s: Settings = SettingsStore.current): Array<Any> = arrayOf(sendModem(), fec, 32, depth,
        repair.toDouble(), s.fmEmphasisComp, if (encrypt && !analogLike) passphrase else "", sign && !analogLike,
        s.leadInMs / 1000.0)

    /** The modem name sent with: with the custom band when chosen and the modem takes one
     *  ("narrow-qpsk@1000-2000": the band goes into the header). */
    fun sendModem(): String {
        if (band == "own" || analogLike) return modem
        val (lo, hi) = band.split("-").map { it.toInt() }
        return runCatching { if (Core.str("takes_band", modem) == "True") Core.str("modem_with_band", modem, lo, hi) else modem }
            .getOrDefault(modem)
    }

    /** Encode the content with the current settings (the core keeps it for the build and
     *  for the airtime list); off the UI thread. */
    fun encode() {
        // not while the crop editor is open (C3): its frame is a draft until Done
        if (editing) return
        val snapshot = key()
        // the core holds the content AND the signal built from it: encoding again while it
        // plays swaps what the player reads (a turn of the phone re-ran this and the sound
        // stopped; the author). Nothing new: nothing to do; playing: after it ends.
        if (snapshot == encodedKey || playing) return
        encodedKey = snapshot
        val seq = ++encodeSeq
        encoding = true
        previewPending = false
        airtimes.clear()                // they belong to the content being replaced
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
                        val (w, h) = sizes[if (sizeIdx < 0) defaultSize else sizeIdx].second
                        val (cols, rows) = when (mode) { "tiles", "hybrid" -> 2 to 2; "strips" -> 1 to 4; else -> 1 to 1 }
                        val neural = org.phonon.app.Neural.isNeural(modem)
                        val o = Json.parseToJsonElement(Pictures.encodePicture(img, mode, cols, rows, w, h,
                            quality.toInt(), grey, modem, edit, stamp(), deferNeuralPreview = neural)).jsonObject
                        val png = Base64.decode(o["preview"]!!.jsonPrimitive.content)
                        // (the preview is made at display size already: Pictures.encodePicture)
                        val pic = PlatformImages.decode(png)?.let { PlatformImages.imageBitmap(it) }
                        val orig = o["orig"]!!.jsonArray
                        val sent = o["sent"]!!.jsonArray
                        val text = "${orig[0]}×${orig[1]} → ${sent[0]}×${sent[1]} · " +
                            (o["size_text"]?.jsonPrimitive?.content ?: "${o["bytes"]!!.jsonPrimitive.int} bytes") +
                            ((o["auto_grid"] as? kotlinx.serialization.json.JsonArray)?.let { g ->
                                "\n" + trf("Sent as %d×%d tiles: in one piece it is too large for this modem.",
                                    g[0].jsonPrimitive.int, g[1].jsonPrimitive.int) } ?: "")
                        post {
                            if (key() == snapshot) {
                                preview = pic; info = text; encodeVersion++
                                if (neural) neuralPreview(snapshot)
                            }
                        }
                    }
                    else -> {
                        val isText = content == "text"
                        val isVoice = content == "voice"
                        val data = when { isText -> text.toByteArray(Charsets.UTF_8); isVoice -> voice; else -> file } ?: return@submit
                        if (data.isEmpty()) return@submit
                        val o = Json.parseToJsonElement(Core.strWith("encode_file", arrayOf(data),
                            when { isText -> "message.txt"; isVoice -> voiceName; else -> fileName }, isText, modem, isVoice)).jsonObject
                        post { if (key() == snapshot) { preview = null; info = o["size_text"]!!.jsonPrimitive.content; encodeVersion++ } }
                    }
                }
            } catch (e: OutOfMemoryError) {
                // (an Error, not an Exception: on a thread it used to close the app)
                post { info = tr("Cannot encode: not enough memory. Choose a smaller size."); encodedKey = null }
            } catch (e: Exception) {
                post { info = trf("Cannot encode: %s", e.message); encodedKey = null }   // the next change tries again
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
                val o = Json.parseToJsonElement(Core.str("neural_preview")).jsonObject
                PlatformImages.decode(Base64.decode(o["preview"]!!.jsonPrimitive.content))?.let { PlatformImages.imageBitmap(it) }
            }.getOrNull()
            post {
                if (encodeVersion == version && key() == snapshot) {
                    if (pic != null) preview = pic
                    previewPending = false
                }
            }
        }
    }

    private val previewer = org.phonon.app.LatestWorker("neural-preview")

    /** Seconds on air for the modems of a list (in the background, one by one; one list at
     *  a time, the newest next: each change used to start one more thread). The core reads
     *  them from the plan without coding anything (C5a). */
    fun computeAirtimes(list: List<ModemChoice>) {
        val version = encodeVersion
        val seq = ++airtimeSeq
        airtimesPending = true
        airtimeWorker.submit {
            try {
                for (m in list) {
                    if (encodeVersion != version) return@submit
                    val s = runCatching { Core.str("airtime", m.id).toDouble() }.getOrNull() ?: continue
                    post { if (encodeVersion == version) airtimes[m.id] = s }
                }
            } finally {
                // only the newest list ends the wait (an older one may be skipped or stop early)
                post { if (seq == airtimeSeq) airtimesPending = false }
            }
        }
    }

    private val airtimeWorker = org.phonon.app.LatestWorker("airtimes")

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
        val plain = modem.endsWith("-ml") || modem.endsWith("-analog") || modem.startsWith("sstv-")
        return encrypt && buildEncrypted && !plain
    }

    /** There is something to send. */
    fun hasSource(): Boolean = when (content) {
        "picture" -> image != null; "file" -> file != null; "voice" -> voice != null && !recordingVoice; else -> text.isNotBlank()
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
        val send = if (beacon) tr("Transmit (beacon)") else tr("Transmit")
        // (the queue drives the transmitter itself while it runs)
        val usable = hasSource() && !keyMissing() && !building && !encoding && !TxQueue.running
        return when {
            ready -> send to usable
            needsBuildStep() -> (if (building) tr("Building…") else if (encoding) tr("Preparing…") else tr("Build signal")) to usable
            // built by itself: Transmit as soon as it is; off while preparing or after an error
            failedKey == key() || !hasSource() || keyMissing() -> send to false
            else -> tr("Preparing…") to false
        }
    }

    /** What the main button does. */
    fun mainAction() { if (upToDate()) play() else build() }

    /** The line under the buttons when nothing plays: the plan, an error, or what to do. */
    fun planLine(): String = when {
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
        val args = buildArgs()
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
                val o = Json.parseToJsonElement(Core.str("build", *args)).jsonObject
                val rows = o["rows"]!!.jsonArray.map { r -> r.jsonArray.let {
                    MapRowTx(it[0].jsonPrimitive.int, it[1].jsonPrimitive.content, it[2].jsonPrimitive.int, it[3].jsonPrimitive.int) } }
                val blks = o["blocks"]!!.jsonArray.map { b -> b.jsonArray.let { a ->
                    TxBlockUi(a[0].jsonPrimitive.double, a[1].jsonPrimitive.double,
                        a[2].jsonArray.map { p -> p.jsonArray[0].jsonPrimitive.int to p.jsonArray[1].jsonPrimitive.int }) } }
                post {
                    plan = humanFec(o["text"]!!.jsonPrimitive.content)
                    airtime = o["airtime"]!!.jsonPrimitive.double
                    mapRows = rows
                    blocks = blks
                    moreRound = 0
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

    fun play(more: Boolean = false) {
        if (more) {
            val o = runCatching { Json.parseToJsonElement(Core.str("build_more", moreRound + 1)).jsonObject }.getOrNull() ?: return
            moreRound++
            playingAirtime = o["airtime"]!!.jsonPrimitive.double
            playNote = o["text"]!!.jsonPrimitive.content
        } else {
            playingAirtime = airtime
            playNote = ""
        }
        position = 0.0
        playing = true
        val s = SettingsStore.current
        val dev = AudioDevices.outputs().firstOrNull { it.label == s.outputDevice }
        player.start(speaker, s.level.toDouble(), more, dev, loop = beacon && !more,
            onProgress = { post { playNote = it } },
            onReady = { p -> post { if (p.onDisk) playNote = String.format(Locale.US, "built on disk first (%.1fx real time)", p.rate) } },
            onEnd = { post { playing = false } },
            onError = { post { playNote = trf("Error: %s", it) } })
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

    fun stop() = player.stop()

    /** A new picture to send: no edit yet; the crop editor opens if Settings ask for it. */
    fun setImage(bytes: ByteArray, name: String, crop: Boolean = SettingsStore.current.cropAfterPick) {
        image = bytes
        imageName = name
        edit = org.phonon.app.PicEdit()
        editing = crop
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
                Core.str("signal_save", f.path, speaker, SettingsStore.current.level.toDouble(), false)
                String.format(Locale.US, "WAV saved: %s (%.1f MB)", f.path, f.length() / 1e6)
            }.getOrElse { "WAV not saved: ${it.message}" }
            post { playNote = note }
        }
        if (!ok) playNote = tr("Busy, try again")      // the shared job pool is full (I8)
    }

    /** The key's state for signing: {} = no key yet. */
    fun keyInfo(): JsonObject = runCatching { Json.parseToJsonElement(Core.str("key_info")).jsonObject }.getOrElse { JsonObject(emptyMap()) }
}

/** A row of the packet map: one object (picture part, file part), its K and packets sent. */
data class MapRowTx(val obj: Int, val label: String, val k: Int, val n: Int)

/** A block on air: [start, end) seconds and its (object, packet) list. */
data class TxBlockUi(val start: Double, val end: Double, val packets: List<Pair<Int, Int>>)
