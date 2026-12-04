package org.phonon.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.double
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.phonon.app.AudioDevices
import org.phonon.app.CoreReceiver
import org.phonon.app.PlatformImages
import org.phonon.app.Recorder
import org.phonon.app.RxListener
import org.phonon.app.SAMPLE_RATE
import org.phonon.app.WavFileWriter
import org.phonon.app.appDataDir
import org.phonon.app.peakDb
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import kotlin.concurrent.thread
import kotlinx.coroutines.delay

/** What the platform shell provides (Android: permission, foreground service, file picker). */
object UiHooks {
    /** Ask for the microphone; the answer goes to the callback (the PC: always yes). */
    var requestMic: (onResult: (Boolean) -> Unit) -> Unit = { it(true) }
    /** Listening started / stopped (Android: the foreground service that keeps it alive). */
    var listeningChanged: (Boolean) -> Unit = {}
    /** Let the user pick a file of this MIME type (image, audio, or any): its bytes
     *  and name, or (null, null) when cancelled. */
    var openFile: (mime: String, onPicked: (ByteArray?, String?) -> Unit) -> Unit = { _, cb -> cb(null, null) }
    /** The same, as a stream (a recording can be hours long: never read whole): the
     *  stream (the receiver closes it), its name and its size in bytes (-1: unknown), or
     *  (null, null, -1) when cancelled. Without one: through openFile. */
    var openStream: (mime: String, onPicked: (java.io.InputStream?, String?, Long) -> Unit) -> Unit = { mime, cb ->
        openFile(mime) { b, n -> cb(b?.inputStream(), n, b?.size?.toLong() ?: -1L) }
    }
    /** Save bytes where the user chooses (Android: the system "save as"; the PC: a file
     *  dialog); the callback gets a message for the screen. */
    var saveFile: (name: String, mime: String, bytes: ByteArray, done: (String) -> Unit) -> Unit = { _, _, _, d -> d("cannot save here") }
    /** Voice messages (Android: MediaRecorder into Ogg/Opus 6 kbit/s, Voice.kt). Start
     *  returns false when this device cannot record them (the PC for now, Android < 10). */
    var voiceStart: () -> Boolean = { false }
    /** Stop recording: the Ogg/Opus bytes (null if nothing) and the seconds recorded. */
    var voiceStop: () -> Pair<ByteArray?, Double> = { null to 0.0 }
    /** Play an audio file (a voice message): Android MediaPlayer, the PC the system player. */
    var playAudio: (path: String) -> Unit = {}
    /** The theme turned dark / light: the PC paints its window's title bar to match. */
    var darkWindow: (Boolean) -> Unit = {}
    /** Let the user choose a folder (the PC: a folder dialog); null = cancelled, or this
     *  platform cannot (Android keeps its app folder). */
    var pickFolder: ((current: String, onPicked: (String?) -> Unit) -> Unit)? = null
    /** Let the user pick ONE OR MORE files (several go to the transmit queue): not read yet,
     *  an empty list when cancelled. null: this platform picks one at a time (openFile). */
    var openFiles: ((mime: String, onPicked: (List<Incoming.Item>) -> Unit) -> Unit)? = null
    /** What the system clipboard holds, as content for the transmit screen (Incoming):
     *  null = nothing usable. Called on the UI thread (Paste button, the PC's Ctrl+V). */
    var clipboard: () -> Incoming? = { null }
    /** The test card bundled with the app (Android: assets; the PC: resources). */
    var testCard: () -> ByteArray? = { null }
    /** A bundled image by file name (apps/brand: ferris.png, github_mark.png); null: none. */
    var asset: (String) -> ByteArray? = { null }
}

/** One thing received and saved (the "Received while you were away" list). */
data class SavedItem(val name: String, val ok: Boolean)

/** A row of the receive packet map: one object (picture part, file part), the K packets it
 *  needs, and how many slots to draw (the highest packet number seen + 1, at least K). */
data class MapRowRx(val obj: Int, val label: String, val k: Int, val n: Int)

/** The result card after a transmission. */
data class RxResult(val title: String, val ok: Boolean, val lines: List<String>)

/**
 * The receive side of the new UI: Recorder (its thread) -> queue -> decoder thread ->
 * CoreReceiver -> events -> this state (on the UI thread) -> the screen. The queue decouples
 * the two threads: when decoding falls behind for a moment, audio waits instead of being lost.
 * One object for the app's life (not one screen's), so a turn of the phone keeps listening.
 */
object RxModel : RxListener {
    var listening by mutableStateOf(false)
    var stopping by mutableStateOf(false)
    var statusLine by mutableStateOf(tr("Press Listen and put the device next to the radio's speaker."))
    var levelDb by mutableStateOf<Double?>(null)
    var status by mutableStateOf<JsonObject?>(null)
    var picture by mutableStateOf<ImageBitmap?>(null)
    var caption by mutableStateOf("")
    var result by mutableStateOf<RxResult?>(null)
    val log = mutableStateListOf<String>()
    val saved = mutableStateListOf<SavedItem>()
    /** The receive packet map: rows by object, received (object, packet) cells; [mapVersion]
     *  bumps on a change (a plain set: thousands of cells would be slow as Compose state). */
    val mapRows = androidx.compose.runtime.mutableStateMapOf<Int, MapRowRx>()
    val mapCells = HashSet<Long>()
    var mapVersion by mutableStateOf(0)
    private fun cell(obj: Int, esi: Int) = (obj.toLong() shl 32) or esi.toLong()
    fun received(obj: Int, esi: Int) = cell(obj, esi) in mapCells
    private fun clearMap() { mapRows.clear(); mapCells.clear(); mapVersion++ }
    /** The voice message just received (its saved file), for the Play button. */
    var voicePath by mutableStateOf<String?>(null)
    /** Where the received file / message was saved (the received folder): "Save as…" copies it. */
    var savedFile by mutableStateOf<String?>(null)
    /** A file / message / encrypted or signed content: what the core knows of it (file_info). */
    var file by mutableStateOf<JsonObject?>(null)
    var passphrase by mutableStateOf("")
    var opening by mutableStateOf(false)
    private var savedLoaded = false
    val waterfall = WaterfallModel()

    private val recorder = Recorder()
    // recorder -> decoder; bounded in memory, the rest waits on disk (never dropped)
    private val queue = org.phonon.app.RxAudioQueue({ File(appDataDir(), "tmp") })
    @Volatile private var decoding = false
    @Volatile private var receiver: CoreReceiver? = null
    @Volatile private var wav: WavFileWriter? = null
    // why listening ended early or the audio was not saved (added to the last status line)
    @Volatile private var stopNote = ""
    private val ui = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    // what the current transmission is, for its saved name
    private var size = ""
    private var modem = ""

    val receivedDir: File get() = SettingsStore.current.receivedFolder.takeIf { it.isNotBlank() }?.let(::File) ?: File(appDataDir(), "received")
    val recordDir: File get() = SettingsStore.current.wavFolder.takeIf { it.isNotBlank() }?.let(::File) ?: File(appDataDir(), "recordings")
    /**
     * A change for the UI thread (UI rework C4). Changes wait in one queue, in the order they
     * were made, and the UI thread applies them together at most every [BATCH_MS]: one
     * recomposition for a batch. Every event used to be a run of its own on the UI thread,
     * each one recomposing the packet map: 566 for one Full HD picture on air-256qam, ~280 a
     * second while a recording decodes (RxBudgetTest).
     */
    private fun post(f: () -> Unit) {
        UiCounters.rxPosts++
        pending.add(f)
        if (flushing.compareAndSet(false, true)) ui.launch {
            delay(BATCH_MS)
            // (cleared before draining: a change added meanwhile schedules the next run; none
            // is lost, and one that comes in time is applied in this run, still in order)
            flushing.set(false)
            UiCounters.rxDispatches++
            while (true) (pending.poll() ?: break)()
        }
    }
    private val pending = java.util.concurrent.ConcurrentLinkedQueue<() -> Unit>()
    private val flushing = java.util.concurrent.atomic.AtomicBoolean(false)
    private const val BATCH_MS = 50L

    fun listen() {
        if (listening) return
        UiHooks.requestMic { ok ->
            if (ok) start() else post { statusLine = tr("No permission to record: allow the microphone in the system settings.") }
        }
    }

    private fun start() {
        val st = SettingsStore.current
        clear()
        // The receiver is made (and the last one closed) on the decoder thread below, not
        // here: every core call waits for the core's one lock, which another thread's
        // decoding can hold for seconds (a file still decoding, the tail after Stop), and
        // this is the UI thread (stability plan C1a: no core call on the UI thread).
        val old = receiver
        receiver = null
        org.phonon.app.Neural.loadDecoders()          // a neural picture can be shown when it comes
        val stamp = SimpleDateFormat("yyyyMMdd_HHmmss", Locale.US).format(Date())
        wav = if (st.saveAudio) runCatching { recordDir.mkdirs(); WavFileWriter(File(recordDir, "live_$stamp.wav")) }.getOrNull() else null
        queue.clear()
        stopNote = ""
        decoding = true
        listening = true
        stopping = false
        statusLine = tr("Listening…")
        UiHooks.listeningChanged(true)
        thread(name = "decoder") {
            // the last session's receiver: its buffers and files go now; then the new one
            // (the microphone already fills the queue meanwhile: nothing heard is lost)
            runCatching { old?.close() }
            try {
                receiver = CoreReceiver(this).also { it.detectSstv(st.detectSstv); it.spool(File(appDataDir(), "tmp"), "i16") }
            } catch (e: Exception) {
                // (no receiver: the loop below still drains the queue, so Stop works)
                post { statusLine = trf("Receiver error: %s", e.message) }
            }
            var heard = 0.0
            var lagShown = 0            // whole seconds shown in the status line, 0 = none
            while (decoding || queue.isNotEmpty()) {
                val block = queue.takePiece() ?: continue   // >= 100 ms, not the waterfall's block
                heard += block.size / 2.0 / SAMPLE_RATE
                try {
                    receiver?.feedPcm16(block)
                    pollStatus(levelDb ?: -120.0, force = false)
                } catch (e: Exception) {
                    post { statusLine = trf("Receiver error: %s", e.message) }
                }
                // decoding slower than real time: say so (shown from 3 s behind, gone below 1 s)
                val lag = queue.lagSeconds().toInt()
                if (decoding && lag != lagShown && (lag >= 3 || (lagShown > 0 && lag < 1))) {
                    lagShown = if (lag >= 1) lag else 0
                    val disk = queue.usedDisk
                    post {
                        statusLine = when {
                            lagShown == 0 -> tr("Listening…")
                            disk -> trf("Listening… the receiver is %d s behind (the waiting audio is on disk)", lagShown)
                            else -> trf("Listening… the receiver is %d s behind", lagShown)
                        }
                    }
                }
            }
            runCatching { receiver?.flush() }
            queue.clear()               // deletes the disk file, if one was needed
            post {
                listening = false
                stopping = false
                // (sound the app could not keep up with: said, never hidden; ChunkPump)
                val lost = recorder.lostMs
                statusLine = tr("Stopped after %.0f s").format(heard) +
                    (wav?.let { "; audio saved: ${it.file.name}" } ?: "") + stopNote +
                    (if (lost > 0) "; " + trf("%.0f ms of sound lost: the app fell behind", lost) else "")
                UiHooks.listeningChanged(false)
            }
        }
        val src = AudioDevices.sources().let { s -> s.firstOrNull { it.first == st.micSource } ?: s.first() }.first
        val dev = AudioDevices.inputs().firstOrNull { it.label == st.inputDevice }
        org.phonon.app.recorderBlockMs = 1000 / st.waterfallFps.coerceIn(5, 100)
        recorder.start(src, dev, { block ->
            writeWav(block)                 // first: saved even if decoding fails or lags
            levelDb = peakDb(block)
            if (SettingsStore.current.waterfall) waterfall.push(block, SettingsStore.current)
            queue.put(block)
        }) { reason ->
            // the input is gone (a call, another app, unplugged) or could not be opened:
            // listening ends as after Stop, what was heard is still decoded (C4a)
            stopNote = "; " + trf("Microphone lost: %s", reason)
            post { if (listening && decoding) stop() }
        }
    }

    /** One block into the WAV; a failure (the disk full) closes it, listening goes on. */
    private fun writeWav(block: ByteArray) {
        val w = wav ?: return
        try {
            w.write(block)
        } catch (e: Exception) {
            wav = null
            runCatching { w.close() }
            stopNote += "; " + trf("audio not saved: %s", e.message ?: e.toString())
        }
    }

    fun stop() {
        recorder.stop()
        wav?.close()
        decoding = false
        if (queue.isNotEmpty()) {
            stopping = true
            statusLine = tr("Stopping: decoding the last %.0f s heard…").format(queue.lagSeconds())
        }
    }

    /** A recording (WAV) decoded the same way, events live. Read 64 kB at a time (stability
     *  plan P6: an hour-long recording never whole in memory); the core decodes it as a
     *  file (its result does not depend on how fast this device is). */
    fun openRecording() {
        UiHooks.openStream("audio/*") { input, _, size ->
            if (input == null) return@openStream
            post { clear(); statusLine = tr("Decoding the recording…") }
            thread(name = "file-decoder") {
                input.use { inp ->
                    org.phonon.app.Neural.NETS.forEach { runCatching { org.phonon.app.Neural.ensure("${it}_dec") } }
                    val r = CoreReceiver(this).also { it.detectSstv(SettingsStore.current.detectSstv); it.spool(File(appDataDir(), "tmp"), "f32") }
                    receiver?.close()       // the one before (a file still decoding there stops with an error)
                    receiver = r
                    try {
                        val buf = ByteArray(65536)
                        var read = 0L
                        var shown = -1
                        while (true) {
                            val n = inp.read(buf)
                            if (n < 0) break
                            if (n == 0) continue
                            r.feedWavChunk(if (n == buf.size) buf else buf.copyOf(n))
                            read += n
                            val pct = if (size > 0) (100 * read / size).toInt().coerceAtMost(100) else -1
                            if (pct >= 0 && pct != shown) {
                                shown = pct
                                post { statusLine = trf("Decoding the recording… %d %%", pct) }
                            }
                        }
                        r.feedWavEnd()
                        pollStatus(-130.0)
                        post { statusLine = tr("Recording decoded") }
                    } catch (e: Exception) {
                        // (replaced by a new one: Listen or another file; that one speaks now)
                        if (receiver === r) post { statusLine = trf("Cannot decode: %s", e.message) }
                    }
                }
            }
        }
    }

    /** The received folder's newest files (dated names sort by time): the list survives a
     *  restart of the app. */
    fun loadSaved() {
        if (savedLoaded) return
        savedLoaded = true
        val names = receivedDir.listFiles()?.filter { it.isFile }?.sortedByDescending { it.lastModified() }
            ?.map { it.name } ?: return
        saved.addAll(names.take(30).map { SavedItem(it, !it.contains("_partial")) })
    }

    /** Try the passphrase on encrypted content (key derivation takes a moment: off the UI thread). */
    fun openSealed() {
        val r = receiver ?: return
        val pw = passphrase
        opening = true
        job("open-sealed", onRefused = { opening = false }) {
            val info = runCatching { Json.parseToJsonElement(r.fileInfo(receivedDir.path, pw)).jsonObject }.getOrNull()
            val pic = runCatching { r.picturePixels()?.let { PlatformImages.imageBitmap(it) } }.getOrNull()
            post {
                if (info != null) file = info
                if (pic != null) picture = pic
                opening = false
                info?.get("saved")?.jsonPrimitive?.content?.takeIf { it.isNotEmpty() }?.let {
                    val name = dated(it)
                    savedFile = File(receivedDir, name).path
                    saved.add(0, SavedItem(name, true))
                    val what = if (info["text"]?.jsonPrimitive?.booleanOrNull == true) "Message" else "File"
                    result = result?.copy(title = trf("%s opened", tr(what)), ok = true, lines = result!!.lines + trf("Saved: %s", name))
                }
            }
        }
    }

    /** Add the signer's key to the trusted keys, then show the new status. */
    fun trustSigner(line: String) {
        job("trust") {
            runCatching { org.phonon.app.Core.str("trust_key", line) }
            openSealed()
        }
    }

    /** A received file's name with the date in front (ROADMAP 21: dated names), renamed in
     *  place; returns the new name (or the old one if the rename failed). */
    private fun dated(path: String): String {
        val f = File(path)
        if (Regex("^\\d{4}-\\d{2}-\\d{2}_").containsMatchIn(f.name)) return f.name
        val to = File(f.parentFile, "${stamp()}_${f.name}")
        return if (!to.exists() && f.renameTo(to)) to.name else f.name
    }

    /** The picture received (Phonon: the received WebP itself when complete and whole, else
     *  a PNG; SSTV: PNG) to where the user chooses. */
    fun savePictureAs() {
        val r = receiver ?: return
        job("save-as") {
            val sstv = status?.get("labels") != null
            val pair: Pair<ByteArray, String>? = if (sstv) r.sstvPng().takeIf { it.isNotEmpty() }?.let { it to "png" }
                else runCatching { r.savePicture() }.getOrNull()
            if (pair == null) { post { statusLine = tr("Nothing to save yet") }; return@job }
            val (bytes, ext) = pair
            val name = "${stamp()}_received.$ext"
            post {
                UiHooks.saveFile(name, if (ext == "webp") "image/webp" else "image/png", bytes) { msg -> post { statusLine = msg } }
            }
        }
    }

    /** The received file or message (already in the received folder) to where the user
     *  chooses, under its own name (the author, 2026-12-02: files had no save button). */
    fun saveFileAs() {
        val path = savedFile ?: return
        job("save-file-as") {
            val f = File(path)
            val bytes = runCatching { f.readBytes() }.getOrNull()
            if (bytes == null) { post { statusLine = tr("Nothing to save yet") }; return@job }
            // the name without the date the received folder put in front of it
            val name = f.name.replaceFirst(Regex("""^\d{4}-\d{2}-\d{2}_\d{2}-\d{2}-\d{2}_"""), "")
            val mime = java.net.URLConnection.guessContentTypeFromName(name) ?: "application/octet-stream"
            post { UiHooks.saveFile(name, mime, bytes) { msg -> post { statusLine = msg } } }
        }
    }

    /** A one-shot job on the shared bounded pool (DECISIONS I8); refused when it is full. */
    private fun job(name: String, onRefused: () -> Unit = {}, f: () -> Unit) {
        if (!org.phonon.app.Jobs.submit(name, f)) post { onRefused(); statusLine = tr("Busy, try again") }
    }

    private fun clear() {
        clearMap()
        file = null
        savedFile = null
        picture = null
        caption = ""
        result = null
        status = null
        log.clear()
        size = ""
        modem = ""
    }

    @Volatile private var lastStatus = 0L

    /** The receiver's status for the screen; while listening at most every 100 ms (C4: it
     *  came after every piece of audio and every block, each a new object for the status
     *  card), [force] for the last one (the end of a file, a finished block). */
    private fun pollStatus(level: Double, force: Boolean = true) {
        val now = System.nanoTime()
        if (!force && now - lastStatus < 100_000_000L) return
        lastStatus = now
        val js = receiver?.statusJson(level) ?: return
        val o = Json.parseToJsonElement(js).jsonObject
        post { UiCounters.rxStatus++; status = o }
    }

    private fun png(bytes: ByteArray?): ImageBitmap? =
        bytes?.takeIf { it.isNotEmpty() }?.let { b -> PlatformImages.decode(b)?.let { PlatformImages.imageBitmap(it) } }

    private fun stamp(): String = SimpleDateFormat("yyyy-MM-dd_HH-mm-ss", Locale.US).format(Date())

    /** Into the received folder, never over an existing file. */
    private fun save(name: String, bytes: ByteArray): String? = runCatching {
        receivedDir.mkdirs()
        var f = File(receivedDir, name)
        var i = 1
        while (f.exists()) { f = File(receivedDir, name.replaceFirst(".", " ($i).")); i++ }
        f.writeBytes(bytes)
        f.name
    }.getOrNull()

    /** From the core, on the decoder thread. */
    override fun onEvent(kind: String, json: String) {
        val r = receiver ?: return
        if (kind == "block") { pollStatus(levelDb ?: -120.0, force = false); return }
        val d = Json.parseToJsonElement(json).jsonObject
        if (kind.startsWith("sstv_")) return sstv(kind, d, r)
        if (kind in setOf("object", "partial", "analog_progress", "done")) showPicture(r)
        // a file / message: complete ones are opened and saved by the core into receivedDir
        val file = if (kind == "object" || kind == "done") runCatching {
            Json.parseToJsonElement(r.fileInfo(receivedDir.path, "")).jsonObject.takeIf { it.isNotEmpty() }
        }.getOrNull() else null
        var savedName: String? = null
        if (kind == "done" && SettingsStore.current.autoSave && file == null) {
            val ok = d["ok"]?.jsonPrimitive?.boolean == true
            runCatching { r.savePicture() }.getOrNull()?.let { (bytes, ext) ->
                val n = d["n"]?.jsonPrimitive?.int ?: 0
                val got = d["complete"]?.jsonPrimitive?.int ?: 0
                savedName = save("${stamp()}_${size}_$modem" + (if (ok) "_complete" else "_partial_${got}of$n") + ".$ext", bytes)
            }
        }
        post {
            if (file != null) this.file = file
            when (kind) {
                "preamble" -> {
                    val h = d["header"]?.jsonPrimitive?.contentOrNullSafe() ?: "header not decoded"
                    if (modem.isEmpty()) modem = h.substringBefore(",").trim()
                    log.add(0, String.format(Locale.US, "%s  score %.2f  %+.1f Hz  %s", clock(), d["score"]!!.jsonPrimitive.double,
                        d["df"]!!.jsonPrimitive.double, humanFec(h)))
                    if (log.size > 40) log.removeAt(log.size - 1)
                }
                "packet" -> {
                    val obj = d["obj"]!!.jsonPrimitive.int
                    val esi = d["esi"]!!.jsonPrimitive.int
                    val k = d["k"]!!.jsonPrimitive.int
                    val old = mapRows[obj]
                    mapRows[obj] = MapRowRx(obj, d["label"]?.jsonPrimitive?.content ?: "$obj", k, maxOf(old?.n ?: k, esi + 1, k))
                    mapCells.add(cell(obj, esi))
                    mapVersion++
                }
                "memory" -> {                       // a picture kept from an earlier transmission
                    d["rows"]?.jsonArray?.forEach { r ->
                        val a = r.jsonArray
                        val obj = a[0].jsonPrimitive.int
                        val k = a[2].jsonPrimitive.int
                        mapRows[obj] = MapRowRx(obj, a[1].jsonPrimitive.content, k, maxOf(mapRows[obj]?.n ?: k, k))
                    }
                    d["cells"]?.jsonArray?.forEach { c ->
                        val (obj, esi) = c.jsonArray.map { it.jsonPrimitive.int }
                        mapCells.add(cell(obj, esi))
                        mapRows[obj]?.let { r -> if (esi + 1 > r.n) mapRows[obj] = r.copy(n = esi + 1) }
                    }
                    mapVersion++
                }
                "layout" -> {
                    clearMap()                      // a new picture; "memory" refills what was kept
                    val sz = d["size"]?.jsonArray
                    if (sz != null && sz.size == 2) size = "${sz[0].jsonPrimitive.int}x${sz[1].jsonPrimitive.int}"
                    caption = trf("receiving · %s", size)
                    result = null
                    savedFile = null
                }
                "done" -> {
                    val ok = d["ok"]?.jsonPrimitive?.boolean == true
                    val n = d["n"]?.jsonPrimitive?.int ?: 0
                    val what = when {
                        file == null -> "Picture"
                        file["text"]?.jsonPrimitive?.booleanOrNull == true -> "Message"
                        file["voice"]?.jsonPrimitive?.booleanOrNull == true -> "Voice message"
                        else -> "File"
                    }
                    val title = if (ok) trf("%s complete", tr(what)) else if (n > 0) trf("%d of %d parts", d["complete"]!!.jsonPrimitive.int, n) else tr("Nothing received")
                    val lines = mutableListOf(humanFec(d["text"]!!.jsonPrimitive.content))
                    // (a text message's words are on the file card, where they can be copied:
                    // not again here; the author, 2026-12-02: it was shown twice)
                    val saveName = file?.get("saved")?.jsonPrimitive?.content?.takeIf { it.isNotEmpty() }
                        ?.let { dated(it) } ?: savedName
                    if (saveName != null) { lines.add(trf("Saved: %s", saveName)); saved.add(0, SavedItem(saveName, ok)) }
                    voicePath = if (what == "Voice message" && saveName != null) File(receivedDir, saveName).path else null
                    savedFile = if (file != null && saveName != null) File(receivedDir, saveName).path else null
                    result = RxResult(title, ok, lines)
                    val name = status?.get("progress")?.jsonPrimitive?.content?.substringBefore(" — ")
                        ?.takeIf { it.isNotEmpty() } ?: size
                    caption = if (ok) name else "$name · partial, kept for the next transmission"
                    if (SettingsStore.current.autoStop && ok && listening) stop()
                }
            }
        }
    }

    /**
     * The picture as it stands, drawn on the "picture" thread (C4c): every part's progress
     * used to compose the WHOLE picture again on the decoder thread (all parts fetched,
     * every tile decoded, made a PNG and read back), so a picture of many tiles cost work
     * growing with the square of its size there, and the audio waited. Now the decoder
     * only asks; the newest request is drawn when the last drawing ends (the ones between
     * are skipped, the last one never), from the receiver's state at that moment.
     */
    private fun showPicture(r: CoreReceiver) = painter.submit {
        val pic = try {
            r.picturePixels()?.let { PlatformImages.imageBitmap(it) }
        } catch (e: OutOfMemoryError) {
            null
        } catch (e: Exception) {
            null
        }
        if (pic != null) post { if (receiver === r) picture = pic }
    }

    private val painter = org.phonon.app.LatestWorker("picture")

    private fun sstv(kind: String, d: JsonObject, r: CoreReceiver) {
        val pic = runCatching { png(r.sstvPng()) }.getOrNull()
        val name = d["name"]!!.jsonPrimitive.content
        val rows = d["rows"]!!.jsonPrimitive.int
        val height = d["height"]!!.jsonPrimitive.int
        val snr = d["snr_db"]?.jsonPrimitive?.doubleOrNull
        var savedName: String? = null
        if (kind == "sstv_done" && SettingsStore.current.autoSave) {
            val bytes = r.sstvPng()
            if (bytes.isNotEmpty()) savedName = save("${stamp()}_sstv-${d["mode"]!!.jsonPrimitive.content}" +
                (if (rows >= height) "" else "_partial_${rows}of$height") + ".png", bytes)
        }
        post {
            when (kind) {
                "sstv_start" -> {
                    picture = null
                    result = null
                    caption = trf("SSTV %s · RECEIVING", name)
                    log.add(0, "%s  SSTV %s%s".format(clock(), name,
                        if (d["vis"]!!.jsonPrimitive.boolean) " (VIS)" else " (found by its sync pulses, no VIS)"))
                }
                "sstv_progress" -> caption = trf("SSTV %s · %d of %d rows", name, rows, height)
                "sstv_done" -> {
                    val ok = rows >= height
                    val lines = mutableListOf("SSTV $name" + (snr?.let { String.format(Locale.US, ", SNR %.0f dB", it) } ?: "") +
                        String.format(Locale.US, ", tuning %+.0f Hz, clock %+.0f ppm", d["offset_hz"]!!.jsonPrimitive.double,
                            d["clock_ppm"]!!.jsonPrimitive.double))
                    if (savedName != null) { lines.add(trf("Saved: %s", savedName)); saved.add(0, SavedItem(savedName!!, ok)) }
                    result = RxResult(if (ok) tr("SSTV picture complete") else trf("SSTV: %d of %d rows", rows, height), ok, lines)
                    caption = "SSTV $name"
                }
            }
            if (pic != null) picture = pic
        }
    }

    private fun clock() = SimpleDateFormat("HH:mm:ss", Locale.US).format(Date())
}

private fun kotlinx.serialization.json.JsonPrimitive.contentOrNullSafe(): String? = if (isString) content else null

/** The core's code ids as people read them: ldpc12 -> LDPC 1/2, ldpc23 -> LDPC 2/3,
 *  ldpc -> LDPC 7/8 (ldpc.CODES: k = 1016, 1360, 1784 of n = 2040). */
fun humanFec(text: String): String = text
    // "\\b" (a word boundary): a plain "\b" in a Kotlin string is the backspace character
    .replace(Regex("\\bldpc12\\b"), "LDPC 1/2")
    .replace(Regex("\\bldpc23\\b"), "LDPC 2/3")
    .replace(Regex("\\bldpc\\b"), "LDPC 7/8")
