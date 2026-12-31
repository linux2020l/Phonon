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
    /** The system's own camera screen for one photo, which comes back through [IncomingContent.accept] (Android). */
    var takePhoto: (() -> Unit)? = null
    /** The camera at its largest size, for a photo taken in this app's own window (the PC); null: there is none. */
    var photoCamera: ((onResult: (org.phonon.app.LiveCamera?, String) -> Unit) -> Unit)? = null
    /** The device's own encoder for a live camera; null: it has none, the core's is taken. */
    var liveCoder: (org.phonon.app.LiveShape) -> org.phonon.app.LiveCoder? = { null }
    /** Ask for the microphone; the answer goes to the callback (the PC: always yes). */
    var requestMic: (onResult: (Boolean) -> Unit) -> Unit = { it(true) }
    /** Listening started / stopped (Android: the foreground service that keeps it alive). */
    var listeningChanged: (Boolean) -> Unit = {}
    /** What the listening notification says changed (RxModel.listenNote; Android). */
    var listenNoteChanged: () -> Unit = {}
    /** Listening ended by itself (IdleStop): why, for a notification (Android). */
    var idleStopped: (String) -> Unit = {}
    /** Something went on air / nothing is on air any more (Notices.sending says what; Android:
     *  the foreground service that keeps a transmission going; the PC: the taskbar progress). */
    var sendingChanged: (Boolean) -> Unit = {}
    /** Notices.unseen changed: show, update or clear the received notification. */
    var receivedChanged: () -> Unit = {}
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
    var darkWindow: (Boolean, Look) -> Unit = { _, _ -> }
    /** The app's icon in this look's colours, the simple one or the detailed. */
    var icon: (Look, simple: Boolean) -> Unit = { _, _ -> }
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
    /** Hand a finished file to the user (a bug report's recording zip): Android: the system
     *  share sheet; the PC: Explorer with the file selected. Returns a line for the screen,
     *  or throws. null: this platform cannot (the dialog then shows the file's path). */
    var shareFile: ((file: java.io.File, mime: String) -> String)? = null
    /** Copy a stored item where the phone's other apps see it (Android 10+: MediaStore,
     *  pictures under Pictures/Phonon, the rest under Download/Phonon); returns a line for
     *  the screen, or throws. null: this platform has no gallery (the PC: Show in folder). */
    var saveToGallery: ((file: java.io.File) -> String)? = null
    /** Where the device is, asked once (the user is asked for the permission first): the place, or why there is none.
     *  null: this device cannot tell (the PC). */
    var place: ((done: (Place?, why: String) -> Unit) -> Unit)? = null
    /** The device's camera, opened (the user is asked for the permission first), or why it is not. null: this device has none, or
     *  this program does not read it (the PC). */
    var camera: ((done: (org.phonon.app.LiveCamera?, why: String) -> Unit) -> Unit)? = null
    /** Show a place in the device's map program, on the PC in the browser ([Place.page]); false: it has none. */
    var showPlace: ((Place) -> Boolean)? = null
    /** A newer version is out (UpdateCheck): a system notification whose click opens [url]
     *  (always under UpdateCheck.RELEASES). Returns whether it could be shown (Android
     *  without the notification permission: false, so it is tried again another day). */
    var updateFound: (title: String, text: String, url: String) -> Boolean = { _, _, _ -> false }
}

/** One thing received and saved (the "Received while you were away" list). */
data class SavedItem(val name: String, val ok: Boolean)

/** A row of the receive packet map: one object (picture part, file part), the K packets it
 *  needs, and how many slots to draw (the highest packet number seen + 1, at least K). */
data class MapRowRx(val obj: Int, val label: String, val k: Int, val n: Int)

/** The result card after a transmission; [bad]: received, but it could not be saved (in red). */
data class RxResult(val title: String, val ok: Boolean, val lines: List<String>, val bad: String = "")

/**
 * The receive side of the new UI: Recorder (its thread) -> queue -> decoder thread ->
 * CoreReceiver -> events -> this state (on the UI thread) -> the screen. The queue decouples
 * the two threads: when decoding falls behind for a moment, audio waits instead of being lost.
 * One object for the app's life (not one screen's), so a turn of the phone keeps listening.
 */
object RxModel {
    var listening by mutableStateOf(false)
    var stopping by mutableStateOf(false)
    /** Empty until the first Listen: the picture area already says what to do. An empty line
     *  keeps its height, so the buttons above it do not move when "Listening…" comes. */
    var statusLine by mutableStateOf("")
    var levelDb by mutableStateOf<Double?>(null)
    var status by mutableStateOf<org.phonon.app.RxStatusView?>(null)
    /** A transmission is being received now (not only listened for). */
    val receiving: Boolean get() = status?.let { it.data != "off" && "data" !in it.pale } == true
    /** The microphone's input was overloaded in the last [LOUD_NS]. Not while the link sends: that is our own speaker. */
    var tooLoud by mutableStateOf(false)
        private set
    private var loudNs = 0L
    private const val LOUD_NS = 3_000_000_000L
    internal fun loud(block: ByteArray, now: Long = System.nanoTime()) {
        if (!LinkModel.view.sending && org.phonon.app.overloaded(block)) { loudNs = now; tooLoud = true }
        else if (tooLoud && now - loudNs > LOUD_NS) tooLoud = false
    }
    /** The SNR of the link's frame heard last; null once a block of data came after it ([status] has that one's). */
    private var frameDb by mutableStateOf<Double?>(null)
    /** Of what was heard last. */
    fun heardDb(): Double? = frameDb ?: status?.snrDb
    /** Panels that show the points beside the Receive screen's own one (PointsPanel): they are asked for while there is one. */
    @Volatile internal var pointsSeen = 0
    var picture by mutableStateOf<ImageBitmap?>(null)
    /** The partly shown parts of [picture], drawn with it: where their exact rows end (the
     *  creeping line over the picture). */
    var fronts by mutableStateOf<Map<Int, org.phonon.app.PictureFront>>(emptyMap())
    /** The part the newest packet belongs to: the one the creeping line follows. State
     *  (the line must appear with the first packet, before anything is drawn: as a plain
     *  value it waited for the next drawing), set only when the part changes, so packets
     *  do not recompose the picture. */
    var arriving by mutableStateOf(-1)
        private set
    /** Per part: the highest source packet received + 1 (where in the part's bytes the data
     *  is landing now; packets beyond K are repair and land nowhere). */
    private val sourceTops = HashMap<Int, Int>()
    fun sourceTop(obj: Int) = sourceTops[obj] ?: 0
    /** The pace of packets, for the creeping line to move between them: packets per ms (an
     *  average over bursts: a block brings several at once), when the last one came, and
     *  how far ahead it may go (the last burst's size: never past the next block). Plain
     *  values, UI thread; read while drawing. */
    var packetRate = 0f
        private set
    var lastPacketAt = 0L
        private set
    var aheadCap = 1
        private set
    private var burst = 0
    private var burstStart = 0L

    /** One packet arrived now (UI thread): the burst it belongs to, the pace of bursts. */
    private fun paced(now: Long) {
        if (now - lastPacketAt > 30) {                   // a new burst (a new block)
            val gap = now - burstStart
            if (burst > 0 && gap in 1..5000) {
                val r = burst.toFloat() / gap
                packetRate = if (packetRate == 0f) r else packetRate * 0.7f + r * 0.3f
                aheadCap = burst
            }
            burstStart = now
            burst = 0
        }
        burst++
        lastPacketAt = now
    }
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
    /** How easily each packet of this transmission decoded (RxEvent.Packet.margin); packets
     *  kept from an earlier one have no entry. */
    val mapMargin = HashMap<Long, Int>()
    /** The packet's margin class (0 easily, 1 some margin, 2 at the edge), -1 = not known. */
    fun margin(obj: Int, esi: Int) = mapMargin[cell(obj, esi)] ?: -1
    /** Packets per part so far, and the ones that came after their part had K of them: not
     *  needed any more, drawn pale (the author, 2026-12-15: the needed ones stay bright). */
    private val partCount = HashMap<Int, Int>()
    private val lateCells = HashSet<Long>()
    fun late(obj: Int, esi: Int) = cell(obj, esi) in lateCells
    /** A packet [esi] of part [obj] (K = [k]) is new: counted; late if the part had K already. */
    private fun countPacket(obj: Int, esi: Int, k: Int, fromMemory: Boolean = false) {
        if (cell(obj, esi) in mapCells) return
        val c = partCount[obj] ?: 0
        if (c >= k && !fromMemory) lateCells.add(cell(obj, esi))
        partCount[obj] = c + 1
    }
    /** What the core kept of some parts (RxEvent.Memory), in place of what their rows show: at a
     *  transmission's start what earlier ones left; later one part whose packets come cut
     *  otherwise (a repeat with another FEC): other packet numbers, another K. */
    internal fun showKept(e: org.phonon.app.RxEvent.Memory) {
        e.rows.forEach { a ->
            val obj = a[0].content.toInt()
            val k = a[2].content.toInt()
            val old = { c: Long -> (c shr 32).toInt() == obj }
            mapCells.removeAll(old); lateCells.removeAll(old); mapMargin.keys.removeAll(old)
            partCount.remove(obj); sourceTops.remove(obj)
            mapRows[obj] = MapRowRx(obj, a[1].content, k, k)
        }
        e.cells.forEach { (obj, esi) ->
            countPacket(obj, esi, mapRows[obj]?.k ?: Int.MAX_VALUE, fromMemory = true)
            mapCells.add(cell(obj, esi))
            mapRows[obj]?.let { r -> if (esi + 1 > r.n) mapRows[obj] = r.copy(n = esi + 1) }
        }
        mapVersion++
    }
    /** What was received last, one object with a map: its packets, and [LinkLine.map] of them. */
    internal fun howItCame(): Pair<Int, String>? {
        val r = mapRows.values.singleOrNull()?.takeIf { it.k > 0 } ?: return null
        val n = minOf(r.k, LinkModel.MAP_CELLS)
        return r.k to String(CharArray(n) { c -> if ((c * r.k / n until (c + 1) * r.k / n).all { received(r.obj, it) }) '1' else '2' })
    }
    private fun clearMap() {
        mapRows.clear(); mapCells.clear(); mapMargin.clear(); sourceTops.clear(); arriving = -1
        partCount.clear(); lateCells.clear()
        packetRate = 0f; burst = 0; aheadCap = 1
        mapVersion++
    }
    /** The voice message just received (its saved file), for the Play button. */
    var voicePath by mutableStateOf<String?>(null)
    /** Where the received file / message was saved (the received folder): "Save as…" copies it. */
    var savedFile by mutableStateOf<String?>(null)
    /** A file / message / encrypted or signed content: what the core knows of it (file_info). */
    var file by mutableStateOf<org.phonon.app.FileInfo?>(null)
    var passphrase by mutableStateOf("")
    var opening by mutableStateOf(false)
    private var savedLoaded = false
    val waterfall = WaterfallModel()
    /** The last two blocks' points, newest first (only while the panel shows them). */
    var constellation by mutableStateOf(emptyList<org.phonon.app.ConstellationView>())
    /** The constellation shown by itself after a reception. */
    internal val peek by lazy { PointsPeek(ui) }
    /** The last decoded M-FSK block's symbol errors, in the waterfall's corner (the author,
     *  2026-12-21: the count stays on the waterfall, the map no longer replaces it by itself);
     *  the next block replaces it, a new transmission clears it. */
    var mfskErrors by mutableStateOf<MfskErrors?>(null)
    // decoder thread: blocks came since the last transmission's end (else its points are old)
    @Volatile private var newPoints = false

    internal var recorder: org.phonon.app.PcmSource = Recorder()       // (a test gives its own sound)
    // recorder -> decoder; bounded in memory, the rest waits on disk (never dropped)
    internal var queue = org.phonon.app.RxAudioQueue({ File(appDataDir(), "tmp") })
    @Volatile private var decoding = false
    /** The receiver whose content the screen shows. Each session (a listening, a recording
     *  being decoded) feeds its own one from its own thread: with one shared field "Decode"
     *  during a listening gave the microphone's sound to the file's receiver (audit a4-2). */
    @Volatile private var receiver: CoreReceiver? = null
    private var session = 0                              // counts them; the last one is shown
    private val turn = Any()                             // guards the two above together

    /** A new session: what is shown now is over. Its number, and the old receiver to close
     *  (off the UI thread: closing waits for the core). */
    private fun newSession(): Pair<Int, CoreReceiver?> = synchronized(turn) {
        val old = receiver
        receiver = null
        ++session to old
    }

    private fun current(me: Int) = synchronized(turn) { session == me }

    /** The receiver of session [me] (its sound kept on disk as [format]), shown from now on;
     *  null: another session has begun meanwhile. Its events come only while it is shown. */
    private fun newReceiver(me: Int, format: String): CoreReceiver? {
        val own = object : RxListener {
            lateinit var r: CoreReceiver
            override fun onEvent(kind: String, json: String) { if (receiver === r) event(r, kind, json) }
        }
        val r = CoreReceiver(own)
        own.r = r
        r.detectSstv(SettingsStore.current.detectSstv)
        r.spool(File(appDataDir(), "tmp"), format)
        val shown = synchronized(turn) { (session == me).also { if (it) receiver = r } }
        if (!shown) r.close()
        return r.takeIf { shown }
    }

    /** [post] for what a receiver told: dropped when another session is shown by then. */
    private fun post(r: CoreReceiver, f: () -> Unit) = post { if (receiver === r) f() }

    @Volatile private var wav: WavFileWriter? = null
    // why listening ended early or the audio was not saved (added to the last status line)
    @Volatile private var stopNote = ""
    // the input named in the "Listening…" line: the one really recorded, or why the saved one
    // was not (ROADMAP 1 bug 1: never a silent switch to the microphone)
    @Volatile private var inputNote = ""
    // a call or another app has the microphone: silence comes instead of its sound
    @Volatile private var muteNote = ""
    // what the recording into a file has to say: not saved and why, old ones deleted
    @Volatile private var fileNote = ""
    private fun listeningLine() = listOf(tr("Listening…"), inputNote, muteNote, fileNote).filter { it.isNotEmpty() }.joinToString(" · ")
    /** [change] of a note in the "Listening…" line; only that line is refreshed: a message shown there stays. */
    private fun notes(change: () -> Unit) {
        val before = listeningLine()
        change()
        post { if (listening && !stopping && (statusLine == before || statusLine == tr("Listening…"))) statusLine = listeningLine() }
    }
    @Volatile private var idle = IdleStop()
    /** The listening notification's text: what was received last, or that listening ends soon. */
    @Volatile var listenNote = ""
        private set
    /** Listening ends in a few minutes unless the app is used (the notification offers it). */
    @Volatile var stopsSoon = false
        private set
    private var lastReceived = ""
    private val ui = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    // what the current transmission is, for its saved name
    private var size = ""

    val receivedDir: File get() = SettingsStore.current.receivedFolder.takeIf { it.isNotBlank() }?.let(::File) ?: File(appDataDir(), "received")
    val recordDir: File get() = SettingsStore.current.wavFolder.takeIf { it.isNotBlank() }?.let(::File) ?: File(appDataDir(), "recordings")
    /**
     * A change for the UI thread (UI rework C4). Changes wait in one queue, in the order they
     * were made, and the UI thread applies them together at most every [BATCH_MS]: one
     * recomposition for a batch. Every event used to be a run of its own on the UI thread,
     * each one recomposing the packet map: 566 for one Full HD picture on air-256qam, ~280 a
     * second while a recording decodes (RxBudgetTest).
     */
    internal fun post(f: () -> Unit) {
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

    /** This listening is the Link tab's, "Wait for a call": the receiver looks for calls alone (LinkModel.open). */
    var forCalls by mutableStateOf(false)
        private set

    /** The Link tab listens: it waits, or there is a link (also one that began while Receive listened: our user has answered). */
    val byLink: Boolean get() = listening && (forCalls || LinkModel.active)

    /** Listening goes from one tab to the other: asked of the user first (SwitchDialog). */
    class Switch(val calls: Boolean, val go: () -> Unit)
    var switch by mutableStateOf<Switch?>(null)
        private set
    @Volatile private var next: (() -> Unit)? = null
    /** The other tab is to listen as soon as this link's last word is said. */
    internal val leaves: Boolean get() = next != null

    /** The other tab listens now ([calls]: the Link tab wants to). */
    fun held(calls: Boolean): Boolean = listening && byLink != calls

    /** [go] once this tab may listen: at once, or when the user has let the other one stop. One microphone, one receiver. */
    fun take(calls: Boolean, go: () -> Unit) { if (held(calls)) switch = Switch(calls, go) else go() }

    fun keepAsItIs() { switch = null }

    fun switchOver() {
        val s = switch ?: return
        switch = null
        if (!listening) return s.go()
        next = s.go                            // (when the last of the sound is decoded: the decoder thread's end)
        // (the partner of a link is told; the listening ends after that, LinkModel.turn)
        if (LinkModel.active) LinkModel.end() else stop()
    }

    /** [calls]: only to be called (the Link tab). */
    fun listen(calls: Boolean = false, answer: (Boolean) -> Unit = {}) {
        if (listening) return
        UiHooks.requestMic { ok ->
            if (ok) { forCalls = calls; start() } else post { statusLine = noMicrophone() }
            post { answer(ok) }
        }
    }

    fun noMicrophone() = tr("No permission to record: allow the microphone in the system settings.")

    /** Seconds of sound recorded by this listening. */
    @Volatile internal var recordedS = 0.0
        private set

    /** The app was opened or touched, or the notification's button pressed. */
    fun keepListening() = idle.touch()

    /** Something arrived (not only noise that looked like a start): listening is needed. */
    private fun receivedSomething(whole: Boolean) {
        idle.touch()
        if (!whole || !listening) return
        lastReceived = trf("Last received at %s", clock().take(5))
        note(lastReceived, soon = false)
    }

    private fun note(text: String, soon: Boolean) {
        listenNote = text
        stopsSoon = soon
        post { UiHooks.listenNoteChanged() }
    }

    /** From the decoder thread after each piece: the warning, its end, the stop (IdleStop). */
    private fun checkIdle(heard: Double) {
        val hours = SettingsStore.current.idleStopH
        when (idle.tick(heard, hours * 3600.0)) {
            IdleStop.Step.None -> {}
            IdleStop.Step.Warn -> {
                val text = trf("Nothing received for a long time: listening stops in %d min", (IdleStop.WARN_S / 60).toInt())
                note(text, soon = true)
                post { statusLine = "$text. " + tr("Touch the app to go on.") }
            }
            IdleStop.Step.Resume -> {
                note(lastReceived, soon = false)
                post { if (listening && !stopping) statusLine = listeningLine() }
            }
            IdleStop.Step.Stop -> {
                val text = trf("Listening stopped: nothing received for %d h", hours)
                stopNote = "; " + trf("nothing received for %d h", hours)
                post { if (listening && decoding) { stop(); UiHooks.idleStopped(text) } }
            }
        }
    }

    private fun start() {
        val st = SettingsStore.current
        clear()
        // The receiver is made (and the last one closed) on the decoder thread below, not
        // here: every core call waits for the core's one lock, which another thread's
        // decoding can hold for seconds (a file still decoding, the tail after Stop), and
        // this is the UI thread (stability plan C1a: no core call on the UI thread).
        val (me, old) = newSession()
        org.phonon.app.Neural.loadDecoders()          // a neural picture can be shown when it comes
        queue.clear()
        stopNote = ""
        muteNote = ""
        fileNote = ""
        wavNames = emptyList()
        wav = if (st.saveAudio) newWav() else null
        // the size limit (Settings): old recordings go off the UI thread, never the one just opened
        wav?.let { StorageModel.trimRecordings(recordDir, st.keepRecordingsGb, it.file) { n ->
            notes { fileNote = trf("%d old recordings deleted (over %d GB)", n, st.keepRecordingsGb) }
        } }
        // the input: looked up here (not on the decoder thread) so the first line already says it
        val choice = org.phonon.app.findInput(st.inputDevice, AudioDevices.inputs())
        inputNote = if (choice.missing) trf("input \"%s\" not found: the default microphone is used", st.inputDevice) else ""
        if (choice.missing) org.phonon.app.AppLog.event("listen: input \"${st.inputDevice}\" not found, the default microphone used")
        idle = IdleStop()
        recordedS = 0.0
        lastReceived = tr("Nothing received yet")
        listenNote = lastReceived
        stopsSoon = false
        decoding = true
        listening = true
        stopping = false
        statusLine = listeningLine()
        org.phonon.app.AppLog.event("listen: start (save audio ${st.saveAudio}, SSTV ${st.detectSstv})")
        UiHooks.listeningChanged(true)
        thread(name = "decoder") {
            // the last session's receiver: its buffers and files go now; then the new one
            // (the microphone already fills the queue meanwhile: nothing heard is lost)
            runCatching { old?.close() }
            var rx: CoreReceiver? = null
            try {
                rx = newReceiver(me, "i16")?.also { LinkModel.begun(it) }
            } catch (e: Exception) {
                // (no receiver: the loop below still drains the queue, so Stop works)
                org.phonon.app.AppLog.error("receiver start", e)
                post { statusLine = trf("Receiver error: %s", e.message) }
            }
            var heard = 0.0
            var failedAt = -1.0         // (in seconds heard) the receiver's last error, still in the status line
            var lostSaid = 0.0          // ms of sound that never came (ChunkPump), said in the logs so far
            var slowSaid = -9.0         // (in seconds heard) the link's log told last that the receiver is behind
            var lagShown = 0            // whole seconds shown in the status line, 0 = none
            var inputSeen = ""          // the recorder's input last put in the status line
            while (decoding || queue.isNotEmpty()) {
                val block = try { queue.takePiece() } catch (e: java.io.IOException) { waitingLost(e); null }
                    ?: continue                              // >= 100 ms, not the waterfall's block
                heard += block.size / 2.0 / SAMPLE_RATE
                // the input really recorded (it can change: the followed loopback, Android's routing)
                val used = recorder.inUse
                if (decoding && !choice.missing && used.isNotEmpty() && used != inputSeen) {
                    org.phonon.app.AppLog.event("listen: input $used")
                    inputSeen = used
                    notes { inputNote = used }
                }
                if (decoding && recorder.silenced != muteNote.isNotEmpty()) {
                    val mute = muteNote.isEmpty()
                    org.phonon.app.AppLog.event("listen: the microphone " + if (mute) "gives silence (a call, another app)" else "gives sound again")
                    notes { muteNote = if (mute) tr("the microphone is silent: a call or another app uses it") else "" }
                }
                try {
                    val t0 = System.nanoTime()
                    rx?.let { LinkModel.behind(it, queue.lagSeconds()) }
                    rx?.feedPcm16(block)
                    val t1 = System.nanoTime()
                    rx?.let { LinkModel.turn(it, heard) }
                    val t2 = System.nanoTime()
                    rx?.let { pollStatus(it, levelDb ?: -120.0, force = false) }
                    val t3 = System.nanoTime()
                    // (one line for each second of it more or less, so that a long delay does not fill the log)
                    val waits = queue.lagSeconds()
                    if (LinkModel.active && waits > 1.0 && (heard - slowSaid > 1.0 || t3 - t0 > 1_000_000_000L)) {
                        slowSaid = heard
                        LinkModel.slow(waits, block.size / 2.0 / SAMPLE_RATE, (t1 - t0) / 1e9, (t2 - t1) / 1e9, (t3 - t2) / 1e9)
                    }
                    // (it goes on after an error: said long enough to be read, not to the end)
                    if (failedAt >= 0 && heard - failedAt > 5.0) {
                        failedAt = -1.0
                        post { if (listening && !stopping) statusLine = listeningLine() }
                    }
                } catch (e: Exception) {
                    failedAt = heard
                    org.phonon.app.AppLog.error("receiver", e)
                    post { statusLine = trf("Receiver error: %s", e.message) }
                }
                val gone = recorder.lostMs
                if (gone > lostSaid) {
                    org.phonon.app.AppLog.event("listen: %.0f ms of sound lost at about %.0f s".format(java.util.Locale.US, gone - lostSaid, heard))
                    LinkModel.soundLost(gone - lostSaid)
                }
                lostSaid = gone
                if (decoding) checkIdle(heard)
                // decoding slower than real time: say so (shown from 3 s behind, gone below 1 s)
                val lag = queue.lagSeconds().toInt()
                if (decoding && lag != lagShown && (lag >= 3 || (lagShown > 0 && lag < 1))) {
                    lagShown = if (lag >= 1) lag else 0
                    val disk = queue.usedDisk
                    post {
                        statusLine = when {
                            lagShown == 0 -> listeningLine()
                            disk -> trf("Listening… the receiver is %d s behind (the waiting audio is on disk)", lagShown)
                            else -> trf("Listening… the receiver is %d s behind", lagShown)
                        }
                    }
                }
            }
            LinkModel.over()
            runCatching { rx?.flush() }
            queue.clear()               // deletes the disk file, if one was needed
            post {
                // (sound the app could not keep up with: said, never hidden; ChunkPump)
                val lost = recorder.lostMs
                org.phonon.app.AppLog.event("listen: stop after %.0f s, %.0f ms lost%s".format(java.util.Locale.US, heard, lost, stopNote))
                statusLine = tr("Stopped after %.0f s").format(heard) +
                    (if (wavNames.isEmpty()) "" else "; audio saved: " + wavNames.joinToString(", ")) +
                    (if (fileNote.isEmpty()) "" else "; $fileNote") + stopNote +
                    (if (lost > 0) "; " + trf("%.0f ms of sound lost: the app fell behind", lost) else "")
                // (after the line: who sees that listening is over finds why beside it)
                listening = false
                stopping = false
                tooLoud = false
                frameDb = null
                UiHooks.listeningChanged(false)
                next?.let { next = null; it() }
            }
        }
        val src = AudioDevices.sources().let { s -> s.firstOrNull { it.first == st.micSource } ?: s.first() }.first
        val dev = choice.device
        org.phonon.app.recorderBlockMs = 1000 / st.waterfallFps.coerceIn(5, 100)
        val meter = org.phonon.app.LevelMeter()
        recorder.start(src, dev, { block ->
            writeWav(block)                 // first: saved even if decoding fails or lags
            levelDb = meter.db(block)
            loud(block)
            // (also while nobody sees it: opened again, it must have the last seconds without a gap; this whole thread is 2 % of a phone's core)
            if (SettingsStore.current.waterfall) waterfall.push(block, SettingsStore.current)
            recordedS += block.size / 2.0 / SAMPLE_RATE
            try { queue.put(block) } catch (e: java.io.IOException) { waitingLost(e) }
        }) { reason ->
            // the input is gone (a call, another app, unplugged) or could not be opened:
            // listening ends as after Stop, what was heard is still decoded (C4a)
            org.phonon.app.AppLog.error("microphone", reason)
            stopNote = "; " + trf("Microphone lost: %s", reason)
            post { if (listening && decoding) stop() }
        }
    }

    private var wavNames = emptyList<String>()           // this listening's files
    /** A recording goes on in a new file at this size (5.8 h): some programs read WAV files up
     *  to 2 GB, and its header cannot say more than 4 GB. */
    internal var wavMaxBytes = 2_000_000_000L

    /** A new file for the sound heard; null: it cannot be made, and that is said at once. */
    private fun newWav(): WavFileWriter? = try {
        recordDir.mkdirs()
        val base = "live_" + SimpleDateFormat("yyyyMMdd_HHmmss", Locale.US).format(Date())
        // (never over a file there: a quick Stop + Listen has the same second)
        val f = generateSequence(1) { it + 1 }.map { File(recordDir, if (it == 1) "$base.wav" else "${base}_$it.wav") }.first { !it.exists() }
        WavFileWriter(f).also { wavNames = wavNames + f.name }
    } catch (e: Exception) { notSavingAudio(e); null }

    private fun notSavingAudio(e: Exception) {
        org.phonon.app.AppLog.error("save the audio heard", e)
        notes { fileNote = trf("audio not saved: %s", e.message ?: e.toString()) }
    }

    /** One block into the WAV; a failure (the disk full) closes it, listening goes on. */
    private fun writeWav(block: ByteArray) {
        var w = wav ?: return
        try {
            if (w.bytes + block.size > wavMaxBytes) {
                w.close()
                w = newWav().also { wav = it } ?: return
            }
            w.write(block)
        } catch (e: Exception) {
            wav = null
            runCatching { w.close() }
            notSavingAudio(e)
        }
    }

    /** The waiting sound's file on disk failed (full, taken away): listening ends, saying why.
     *  (The error used to end the decoder's thread: "Listening" for ever, and Stop did nothing.) */
    private fun waitingLost(e: java.io.IOException) {
        if (!decoding) return queue.clear()
        decoding = false
        org.phonon.app.AppLog.error("waiting audio", e)
        queue.clear()
        stopNote = "; " + trf("the waiting sound could not be kept: %s", e.message ?: e.toString())
        post { if (listening) stop() }
    }

    fun stop() {
        recorder.stop()
        waterfall.autoBand = null
        runCatching { wav?.close() }.onFailure { org.phonon.app.AppLog.error("close the recording", it) }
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
        UiHooks.openStream("audio/*") { input, _, size -> if (input != null) decodeRecording(input, size) }
    }

    private fun stopFirst() = tr("Listening: stop it first, then decode the recording")

    /** A recording from Storage: decoded as an opened one, Receive shown. */
    fun decodeRecording(f: File) {
        if (listening) { StorageModel.say(stopFirst(), bad = true); return }
        val input = runCatching { f.inputStream() }.getOrElse { statusLine = trf("Cannot decode: %s", it.message); return }
        AppNav.screen = Screen.Receive
        decodeRecording(input, f.length())
    }

    /** [input] (closed here) of [size] bytes (-1: unknown), decoded on its own thread. */
    private fun decodeRecording(input: java.io.InputStream, size: Long) {
        // (Listen pressed while the file dialog was open: one screen shows one reception)
        if (listening) { runCatching { input.close() }; post { statusLine = stopFirst() }; return }
        val (me, old) = newSession()
        post { clear(); statusLine = tr("Decoding the recording…") }
        thread(name = "file-decoder") {
            input.use { inp ->
                runCatching { old?.close() }     // the one before (a file still decoding there stops with an error)
                org.phonon.app.Neural.NETS.forEach { runCatching { org.phonon.app.Neural.ensure("${it}_dec") } }
                // (the networks load for seconds: Listen or another file may have come meanwhile)
                if (!current(me)) return@use
                val r = try { newReceiver(me, "f32") ?: return@use } catch (e: Exception) {
                    org.phonon.app.AppLog.error("receiver start", e)
                    post { if (current(me)) statusLine = trf("Receiver error: %s", e.message) }
                    return@use
                }
                try {
                    var shown = -1
                    val failed = feedAll(inp, { r.feedWavChunk(it) }, { current(me) }) { read ->
                        val pct = if (size > 0) (100 * read / size).toInt().coerceAtMost(100) else -1
                        if (pct >= 0 && pct != shown) {
                            shown = pct
                            post(r) { statusLine = trf("Decoding the recording… %d %%", pct) }
                        }
                    }
                    r.feedWavEnd()
                    pollStatus(r, -130.0)
                    post(r) { statusLine = if (failed == null) tr("Recording decoded") else trf("Recording decoded, a part of it failed: %s", failed) }
                } catch (e: Exception) {
                    org.phonon.app.AppLog.error("decode file", e)
                    // (replaced by a new one: Listen or another file; that one speaks now)
                    post(r) { statusLine = trf("Cannot decode: %s", e.message) }
                }
            }
        }
    }

    /**
     * The bytes of an opened recording into the receiver, piece by piece; [read] = bytes so far.
     * An error in one piece (a fault of the receiver) loses that piece and the file goes on: what
     * comes after may be whole (audit a4-8: one bad transmission hid the rest of the recording).
     * Thrown on: the first piece's error (no WAV file), FAILS_IN_A_ROW, or another session began.
     * Returns the last error said, null = none.
     */
    internal fun feedAll(inp: java.io.InputStream, feed: (ByteArray) -> Unit, ours: () -> Boolean, read: (Long) -> Unit): String? {
        val buf = ByteArray(65536)
        var total = 0L
        var good = false
        var inARow = 0
        var failed: String? = null
        while (true) {
            val n = inp.read(buf)
            if (n < 0) return failed
            if (n == 0) continue
            try {
                feed(if (n == buf.size) buf else buf.copyOf(n))
                good = true
                inARow = 0
            } catch (e: Exception) {
                if (!good || !ours() || ++inARow >= FAILS_IN_A_ROW) throw e
                org.phonon.app.AppLog.error("decode file, going on", e)
                failed = e.message
            }
            total += n
            read(total)
        }
    }
    private const val FAILS_IN_A_ROW = 20

    /** The received folder's newest files (dated names sort by time): the list survives a
     *  restart of the app. */
    fun loadSaved() {
        if (savedLoaded) return
        savedLoaded = true
        val names = receivedDir.listFiles()?.filter { it.isFile && !it.name.startsWith(".") }?.sortedByDescending { it.lastModified() }
            ?.map { it.name } ?: return
        saved.addAll(names.take(30).map { SavedItem(it, !it.contains("_partial")) })
    }

    /** Something received that could not be saved: [picture] = its name and bytes (null: a file,
     *  which the core still holds), what Storage would show of it. One only: the next
     *  transmission's end replaces it. */
    private class Unsaved(val r: CoreReceiver, val picture: Pair<String, ByteArray>?, val what: String, val meta: ItemMeta)
    private var unsaved: Unsaved? = null                 // (UI thread)
    private val savingAgain = java.util.concurrent.atomic.AtomicBoolean(false)

    private fun notSaved(why: String): String = trf("Not saved: %s", why.trim().trimEnd('.')) + ". " +
        (if (UiHooks.pickFolder != null) tr("Choose another folder in Settings, or save it by hand.")
         else tr("Free some space and save it by hand."))

    /** An item saved as [name] in the received folder: the list, Storage's line, Play, Save as. */
    private fun savedAs(name: String, what: String, meta: ItemMeta) {
        saved.add(0, SavedItem(name, meta.complete))
        StorageModel.writeMeta(receivedDir, name, meta)
        val path = File(receivedDir, name).path
        voicePath = if (what == "Voice message" && StorageModel.canPlay(name)) path else null
        savedFile = if (what != "Picture") path else null
    }

    /** What could not be saved is tried again: the same transmission was heard once more, or
     *  another folder was chosen. (Before, a file that was not saved stayed so: a repeat only
     *  said "Already received".) Called on the UI thread. */
    fun saveAgain() {
        val u = unsaved ?: return
        if (!savingAgain.compareAndSet(false, true)) return
        job("save-again", onRefused = { savingAgain.set(false) }) {
            val name = runCatching {
                if (u.picture != null) save(u.picture.first, u.picture.second)
                else u.r.fileInfo(receivedDir.path, "").let { i ->
                    dated(i.saved?.takeIf { it.isNotEmpty() } ?: throw java.io.IOException(i.saveError ?: "?"))
                }
            }
            savingAgain.set(false)
            post {
                if (unsaved !== u) return@post
                name.onSuccess { n ->
                    unsaved = null
                    savedAs(n, u.what, u.meta)
                    file = file?.copy(saveError = null)
                    result = result?.let { it.copy(lines = it.lines + trf("Saved: %s", n), bad = "") }
                }.onFailure { e -> result = result?.copy(bad = notSaved(e.message ?: e.toString())) }
            }
        }
    }

    /** Try the passphrase on encrypted content (key derivation takes a moment: off the UI thread). */
    fun openSealed() {
        val r = receiver ?: return
        val pw = passphrase
        opening = true
        job("open-sealed", onRefused = { opening = false }) {
            val info = runCatching { r.fileInfo(receivedDir.path, pw) }.getOrNull()
            val pic = runCatching { r.picturePixels()?.let { PlatformImages.imageBitmap(it) } }.getOrNull()
            post {
                if (info != null) file = info
                if (pic != null) picture = pic
                opening = false
                if (info?.complete == true) {
                    val what = if (info.text == true) "Message" else "File"
                    val meta = ItemMeta(what.lowercase(), true,
                        signer = info.signature?.callsign ?: "", signature = info.signature?.status ?: "")
                    val name = info.saved?.takeIf { it.isNotEmpty() }?.let { dated(it) }
                    if (name != null) savedAs(name, what, meta) else unsaved = Unsaved(r, null, what, meta)
                    result = result?.let { it.copy(title = trf("%s opened", tr(what)), ok = true,
                        lines = if (name != null) it.lines + trf("Saved: %s", name) else it.lines,
                        bad = if (name == null) notSaved(info.saveError ?: "?") else "") }
                }
            }
        }
    }

    /** Add the signer's key to the trusted keys, then show the new status. (The file itself was
     *  opened and saved before: only its signature is asked again.) */
    fun trustSigner(line: String) {
        val r = receiver ?: return
        job("trust") {
            val failed = runCatching { org.phonon.app.CoreKeys.trust(line) }.exceptionOrNull()
            val info = runCatching { r.fileInfo(receivedDir.path, passphrase) }.getOrNull()
            post {
                if (failed != null) statusLine = trf("Not added: %s", failed.message)
                if (info != null) file = info
            }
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
            val sstv = status?.labels != null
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
        val path = savedFile
        val held = file?.takeIf { it.complete == true }
        val r = receiver
        if (path == null && held == null) return
        job("save-file-as") {
            // (not saved, or its folder is gone since: the receiver still holds the file)
            val bytes = path?.let { runCatching { File(it).readBytes() }.getOrNull() }
                ?: held?.let { runCatching { r?.fileBytes() }.getOrNull() }?.takeIf { it.isNotEmpty() }
            if (bytes == null) { post { statusLine = tr("Nothing to save yet") }; return@job }
            // the name without the date the received folder put in front of it
            val name = path?.let { File(it).name.replaceFirst(Regex("""^\d{4}-\d{2}-\d{2}_\d{2}-\d{2}-\d{2}_"""), "") }
                ?: StorageModel.safeName(held?.name ?: "")
            val mime = java.net.URLConnection.guessContentTypeFromName(name) ?: "application/octet-stream"
            post { UiHooks.saveFile(name, mime, bytes) { msg -> post { statusLine = msg } } }
        }
    }

    /** A one-shot job on the shared bounded pool (DECISIONS I8); refused when it is full. */
    private fun job(name: String, onRefused: () -> Unit = {}, f: () -> Unit) {
        if (!org.phonon.app.Jobs.submit(name, f)) post { onRefused(); statusLine = tr("Busy, try again") }
    }

    /** What plays a video again: the receiver that still holds it. */
    internal fun videoSource(): CoreReceiver? = receiver

    private fun clear() {
        clearMap()
        VideoModel.reset()
        LiveModel.reset()
        file = null
        savedFile = null
        unsaved = null
        picture = null
        fronts = emptyMap()
        caption = ""
        result = null
        status = null
        constellation = emptyList()
        mfskErrors = null
        peek.next()
        log.clear()
        size = ""
    }

    @Volatile private var lastStatus = 0L

    /** The receiver's status for the screen; while listening at most every 100 ms (C4: it
     *  came after every piece of audio and every block, each a new object for the status
     *  card), [force] for the last one (the end of a file, a finished block). */
    private fun pollStatus(r: CoreReceiver, level: Double, force: Boolean = true) {
        val now = System.nanoTime()
        if (!force && now - lastStatus < 100_000_000L) return
        lastStatus = now
        val o = r.status(level)
        // a hint that ended with nothing decoded: it was nothing, the full band at once
        if (hinted && o.hintModem == null) { hinted = false; waterfall.zoomEnd(true) }
        post(r) { UiCounters.rxStatus++; status = o }
    }

    private fun png(bytes: ByteArray?): ImageBitmap? =
        bytes?.takeIf { it.isNotEmpty() }?.let { b -> PlatformImages.decode(b)?.let { PlatformImages.imageBitmap(it) } }

    private fun stamp(): String = SimpleDateFormat("yyyy-MM-dd_HH-mm-ss", Locale.US).format(Date())

    /** Into the received folder, never over an existing file: its name. Throws when it cannot. */
    internal fun save(name: String, bytes: ByteArray): String {
        receivedDir.mkdirs()
        val f = StorageModel.freeFile(receivedDir, name)
        org.phonon.app.writeWhole(f, bytes)
        return f.name
    }

    /** [save], or null and what was to be saved with the reason, for the card and a second try. */
    private fun trySave(name: String, bytes: ByteArray): Pair<String?, String> =
        runCatching { save(name, bytes) to "" }.getOrElse { null to (it.message ?: it.toString()) }

    /** The partial picture saved last. The same one again (a beacon that no new packet came from) makes no
     *  new file: a night in bad conditions filled the folder with copies (audit S13). */
    private class Partly(val name: String, val size: Int, val crc: Long)
    @Volatile private var partly: Partly? = null

    /** From the core, on the thread that feeds [r]. */
    private fun event(r: CoreReceiver, kind: String, json: String) {
        val e = org.phonon.app.RxEvent.parse(kind, json)
        if (e is org.phonon.app.RxEvent.OfLink) {
            if (e is org.phonon.app.RxEvent.Link) {
                receivedSomething(whole = false)
                post(r) { frameDb = e.snrDb; addLog(String.format(Locale.US, "%s  %s  SNR %.0f dB", clock(), e.text, e.snrDb ?: Double.NaN)) }
            }
            return LinkModel.event(r, e)
        }
        if (e is org.phonon.app.RxEvent.Preamble && e.header != null) ofLink = e.link
        if (e is org.phonon.app.RxEvent.Block) post(r) { frameDb = null }
        // new points come with a block; a new modem's preamble or an SSTV picture drops the old
        if (e is org.phonon.app.RxEvent.Block || e is org.phonon.app.RxEvent.Preamble ||
            (e is org.phonon.app.RxEvent.Sstv && e.phase == "start")) showConstellation(r)
        if (e is org.phonon.app.RxEvent.Symbols) return liveSymbols(r)
        peekAfter(e, r)
        zoomTo(e)
        if (e is org.phonon.app.RxEvent.Block) { pollStatus(r, levelDb ?: -120.0, force = false); return }
        if (e is org.phonon.app.RxEvent.Live) {
            receivedSomething(whole = false)
            pollStatus(r, levelDb ?: -120.0)
            // (another stream: what was on the screen goes, as at any other content)
            if (e.new) post(r) { clearMap(); VideoModel.reset(); LiveModel.reset(); picture = null; this.file = null; result = null; savedFile = null; unsaved = null; caption = ""; size = "" }
            post(r) { LiveModel.arrived(r) }
            return
        }
        if (e is org.phonon.app.RxEvent.Sstv) return sstv(e.phase, e.info, r)
        when (e) {
            is org.phonon.app.RxEvent.Packet, is org.phonon.app.RxEvent.AnalogProgress,
            is org.phonon.app.RxEvent.Repeat -> receivedSomething(whole = false)
            is org.phonon.app.RxEvent.Done -> if (e.ok || e.complete > 0) receivedSomething(whole = true)
            else -> {}
        }
        if (e is org.phonon.app.RxEvent.ObjectDone || e is org.phonon.app.RxEvent.Partial ||
            e is org.phonon.app.RxEvent.AnalogProgress || e is org.phonon.app.RxEvent.Done ||
            e is org.phonon.app.RxEvent.Layout) showPicture(r)     // Layout: the parts' places for the line
        if (e is org.phonon.app.RxEvent.ObjectDone || e is org.phonon.app.RxEvent.Partial) VideoModel.arrived(r)
        // a file / message: complete ones are opened and saved by the core into receivedDir
        // (a text message's start too: its text shows as it arrives; a picture's partial gives
        // an empty FileInfo, dropped below)
        // (in a two-way link: into the talk's folder)
        val talk = LinkModel.folder?.takeIf { ofLink }
        val file = if (e is org.phonon.app.RxEvent.ObjectDone || e is org.phonon.app.RxEvent.Done ||
                       (e is org.phonon.app.RxEvent.Partial && e.obj == 0)) runCatching {
            r.fileInfo((talk ?: receivedDir).path, "").takeIf { !it.isEmpty() }
        }.getOrNull() else null
        // (after the file is opened: then the player has its own bytes)
        if (e is org.phonon.app.RxEvent.Done) VideoModel.arrived(r, last = true)
        var savedName: String? = null
        var pictureLeft: Pair<String, ByteArray>? = null   // a picture that could not be saved, and why
        var again = false                                  // the same partial picture is saved already
        var why = file?.saveError ?: ""
        if (e is org.phonon.app.RxEvent.Done && SettingsStore.current.autoSave && file == null && talk == null) {
            runCatching { r.savePicture() }.getOrNull()?.let { (bytes, ext) ->
                // the modem THIS transmission came by: the end's text starts with it (the first
                // preamble's used to name every later file of the same listening)
                val modem = e.text.substringBefore(",").trim()
                val name = "${stamp()}_${size}_$modem" + (if (e.ok) "_complete" else "_partial_${e.complete}of${e.n}") + ".$ext"
                val crc = java.util.zip.CRC32().run { update(bytes); value }
                val before = partly?.takeIf { !e.ok && it.size == bytes.size && it.crc == crc &&
                    File(receivedDir, it.name).length() == bytes.size.toLong() }      // (still there)
                if (before != null) { savedName = before.name; again = true } else {
                    val (done, error) = trySave(name, bytes)
                    savedName = done
                    why = error
                    if (done == null) pictureLeft = name to bytes
                    else if (!e.ok) partly = Partly(done, bytes.size, crc)
                }
            }
        }
        post(r) {
            if (file != null) this.file = file
            when (e) {
                // the core skips a picture it has (a beacon, "send again"): said, or nothing
                // at all showed (live 2026-12-05); every segment says it, the card stays the same
                // (received but not saved: the repeat is the chance to save it)
                is org.phonon.app.RxEvent.Repeat -> if (unsaved != null) saveAgain() else result = RxResult(tr("Already received"), true,
                    listOf(tr("The same picture again: it was received complete before, nothing new in it")))
                is org.phonon.app.RxEvent.Preamble -> {
                    val h = e.header ?: "header not decoded"
                    addLog(String.format(Locale.US, "%s  score %.2f  %+.1f Hz  %s", clock(), e.score, e.df, humanFec(h)))
                }
                is org.phonon.app.RxEvent.Packet -> {
                    val old = mapRows[e.obj]
                    mapRows[e.obj] = MapRowRx(e.obj, e.label.ifEmpty { "${e.obj}" }, e.k, maxOf(old?.n ?: e.k, e.esi + 1, e.k))
                    countPacket(e.obj, e.esi, e.k)
                    mapCells.add(cell(e.obj, e.esi))
                    if (arriving != e.obj) arriving = e.obj
                    if (e.esi < e.k) sourceTops.merge(e.obj, e.esi + 1, ::maxOf)
                    paced(System.currentTimeMillis())
                    // a packet heard twice: its easier decoding counts
                    if (e.margin >= 0) mapMargin.merge(cell(e.obj, e.esi), e.margin, ::minOf)
                    mapVersion++
                }
                is org.phonon.app.RxEvent.Memory -> showKept(e)
                is org.phonon.app.RxEvent.Layout -> {
                    clearMap()                      // a new picture; "memory" refills what was kept
                    // (fronts not cleared here: the painter, asked at this Layout, may have set the
                    // new picture's already; clearMap's arriving = -1 hides the old ones meanwhile)
                    // what is not this content's goes: a file used to come in under the last picture
                    // (a picture after a picture: the old one stays until the new one is drawn)
                    if (e.file) picture = null else this.file = null
                    // (a file has no picture size: its layout says 1x0, which was shown as one)
                    size = if (e.file || e.size.size != 2) "" else "${e.size[0]}x${e.size[1]}"
                    caption = receivingCaption(size)
                    result = null
                    savedFile = null
                    unsaved = null
                    VideoModel.reset()
                    LiveModel.reset()
                }
                is org.phonon.app.RxEvent.Done -> {
                    val ok = e.ok
                    val n = e.n
                    val what = when {
                        file == null -> "Picture"
                        file.text == true -> "Message"
                        file.voice == true -> "Voice message"
                        else -> "File"
                    }
                    val title = doneTitle(e, what)
                    val lines = mutableListOf(humanFec(e.text))
                    marginAdvice(mapMargin.values)?.let { lines.add(it) }
                    // (a text message's words are on the file card, where they can be copied:
                    // not again here; the author, 2026-12-02: it was shown twice)
                    val saveName = file?.saved?.takeIf { it.isNotEmpty() }
                        ?.let { if (talk == null) dated(it) else File(it).name } ?: savedName
                    // what Storage shows about it (the line, the SNR, who signed it)
                    val meta = ItemMeta(what.substringBefore(' ').lowercase(), ok, e.complete, n, humanFec(e.text),
                        status?.snrDb, file?.signature?.callsign ?: "", file?.signature?.status ?: "")
                    voicePath = null
                    savedFile = null
                    if (saveName != null && talk == null) {
                        lines.add(trf(if (again) "The same as already saved: %s" else "Saved: %s", saveName))
                        if (!again) savedAs(saveName, what, meta)
                    }
                    unsaved = if (saveName == null && why.isNotEmpty()) Unsaved(r, pictureLeft, what, meta) else null
                    if (unsaved != null) org.phonon.app.AppLog.error("save received", why)
                    // (no file name: a name can be personal; the modem line is technical)
                    org.phonon.app.AppLog.event("received: $what, ${if (ok) "complete" else "${e.complete} of $n parts"}; ${e.text}")
                    result = RxResult(title, ok, lines, if (unsaved != null) notSaved(why) else "")
                    // (the link's: LinkModel says it, with whom and the words)
                    if (talk == null && (ok || e.complete > 0)) Notices.received(Notices.Got(what,
                        saveName ?: status?.progress?.substringBefore(" — ")?.takeIf { it.isNotEmpty() } ?: size.ifEmpty { tr("File") }, ok,
                        saveName?.let { File(receivedDir, it).path }))
                    val name = status?.progress?.substringBefore(" — ")
                        ?.takeIf { it.isNotEmpty() } ?: size.ifEmpty { tr("File") }
                    caption = if (ok) name else "$name · ${if (e.damaged) "damaged" else "partial"}, kept for the next transmission"
                    if (SettingsStore.current.autoStop && ok && listening && !LinkModel.active) stop()
                }
                else -> {}                          // the rest: shown through the status and the picture
            }
        }
    }

    private fun addLog(line: String) {
        log.add(0, line)
        if (log.size > 40) log.removeAt(log.size - 1)
    }

    /** The result card's title; [what] = "Picture", "File", ... */
    internal fun doneTitle(e: org.phonon.app.RxEvent.Done, what: String): String = when {
        e.ok -> trf("%s complete", tr(what))
        e.damaged -> tr("Damaged, send it again")
        e.n > 0 -> trf("%d of %d parts", e.complete, e.n)
        else -> tr("Nothing received")
    }

    /**
     * One line after a reception: how easily its packets decoded (the error correction's
     * margin, rx::margin_class), and what that suggests. null: no packet told it.
     */
    fun marginAdvice(margins: Collection<Int>): String? {
        if (margins.isEmpty()) return null
        val n = margins.size.toDouble()
        val easy = margins.count { it == 0 } / n
        val edge = margins.count { it == 2 } / n
        val shares = trf("Margin: %.0f %% of packets easily, %.0f %% at the edge", easy * 100, edge * 100)
        return when {
            edge >= 0.25 -> shares + tr(": a more robust modem would be safer")
            easy >= 0.9 -> shares + tr(": a faster modem would do")
            else -> shares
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
        val f = HashMap<Int, org.phonon.app.PictureFront>()
        val pic = try {
            r.picturePixels(fronts = f)?.let { PlatformImages.imageBitmap(it) }
        } catch (e: OutOfMemoryError) {
            null
        } catch (e: Exception) {
            null
        }
        val mine = LinkModel.folder != null && ofLink
        val words = if (mine) runCatching { r.pictureCaption() }.getOrDefault("") else ""
        // the fronts also without a picture yet (the parts are known before any is drawn)
        post { if (receiver === r) { if (pic != null) { picture = pic; if (mine) LinkModel.drawn(pic, words) }; fronts = f } }
    }

    private val painter = org.phonon.app.LatestWorker("picture")

    /** What is being received is our partner's in a two-way link (a stranger's goes where it would without a link). */
    @Volatile private var ofLink = false

    /** The waterfall zoomed to an M-FSK hint's band and no header came since (zoomTo). */
    @Volatile private var hinted = false

    /** On the decoder thread: the waterfall's Auto band (Settings.waterfallBand) follows the
     *  transmission: its modem's band from the header, SSTV's 1100-2300 Hz from a VIS (a
     *  start found by sync pulses only may be noise), full again at its end (FAILED_HOLD_NS
     *  later if it was not received whole). */
    private fun zoomTo(e: org.phonon.app.RxEvent) {
        when (e) {
            is org.phonon.app.RxEvent.Preamble -> {
                if (e.header != null) hinted = false
                if (!e.postamble || postambleZooms(e.header))
                    e.band?.takeIf { it.size == 2 }?.let { waterfall.zoomAuto(doubleArrayOf(it[0], it[1])) }
            }
            // an M-FSK start seen early (DESIGN E72): its band now, not a block later; full
            // again when the hint ends with nothing decoded (pollStatus)
            is org.phonon.app.RxEvent.Hint -> e.band?.takeIf { it.size == 2 }?.let {
                hinted = true
                waterfall.zoomAuto(doubleArrayOf(it[0], it[1]))
            }
            is org.phonon.app.RxEvent.Sstv -> when {
                e.phase == "start" && e.info.vis -> waterfall.zoomAuto(doubleArrayOf(1100.0, 2300.0))
                e.phase == "done" -> waterfall.autoBand = null
            }
            // not received whole: the band stays a while (a weak signal's next block may come)
            is org.phonon.app.RxEvent.Done -> waterfall.zoomEnd(e.ok)
            else -> {}
        }
    }

    /** On the decoder thread: the constellation by itself after a reception, gone when the
     *  next one begins. Noise that looked like a start (no header, no VIS) ends nothing. */
    private fun peekAfter(e: org.phonon.app.RxEvent, r: CoreReceiver) {
        when (e) {
            is org.phonon.app.RxEvent.Block -> {
                newPoints = true
                // an M-FSK block decoded: its error count goes on the waterfall; its errors by
                // tone wait in the panel for a tap (they do not come up by themselves)
                val c = if (SettingsStore.current.waterfall) r.constellation() else null
                val m = c?.symbols
                if (c != null && m != null && m.decoded) {
                    decodedMapNs = System.nanoTime()
                    val errs = MfskErrors(c.modem, m.wrong, maxOf(m.symbols, m.picked.size))
                    post { if (receiver === r) { constellation = withNewest(constellation, c); mfskErrors = errs } }
                } else if (peek.on) post { peek.hide() }
            }
            is org.phonon.app.RxEvent.Preamble -> if (e.header != null && !e.postamble) {
                newPoints = false                   // (the points so far are the last transmission's)
                post { peek.next(); mfskErrors = null }
            }
            is org.phonon.app.RxEvent.Sstv -> if (e.phase == "start" && e.info.vis) post { peek.next() }
            is org.phonon.app.RxEvent.Done -> {
                val s = SettingsStore.current
                val show = newPoints && s.waterfall && s.constellationAfter
                newPoints = false
                val c = if (show) r.constellation() else return
                // (M-FSK: no peek; its count is on the waterfall already)
                if (c.points.isNotEmpty() && c.symbols == null) post {
                    if (receiver !== r) return@post
                    constellation = withNewest(constellation, c)
                    peek.ended { listening && !stopping }
                }
            }
            else -> {}
        }
    }

    /** The panel was switched to the constellation: what the core kept of the last block (it
     *  stays after the end of a transmission). Not on the UI thread: it waits for the receiver. */
    fun refreshConstellation() {
        val r = receiver ?: return
        pointsWorker.submit {
            try {
                showConstellation(r)
            } catch (e: Exception) {
                // (closed meanwhile, another listening began: nothing to show or tell)
                post { if (receiver === r) statusLine = e.message ?: e.toString() }
            }
        }
    }

    private val pointsWorker = org.phonon.app.LatestWorker("constellation")

    private const val DECODED_HOLD_NS = 4_000_000_000L

    /** When the last live map was asked for, and when a decoded block's map came. */
    private var liveAskedNs = 0L
    @Volatile private var decodedMapNs = 0L

    /**
     * On the decoder thread: an M-FSK block's symbols arrived. Its map is asked for at most
     * 4 times a second (fsk256's whole map is ~100 KB of JSON) and shown in the panel (the
     * panel switched by hand, or for the moment as after a reception). A decoded block's
     * map stays [DECODED_HOLD_NS] before the next block's live one replaces it: the next block
     * is tracked from the moment this one decodes, and its verdict would otherwise vanish.
     */
    private fun liveSymbols(r: CoreReceiver) {
        val s = SettingsStore.current
        // only for a panel switched by hand: an arriving block no longer comes up by itself
        if (!s.waterfall || !s.constellation) return
        val now = System.nanoTime()
        if (now - liveAskedNs < 250_000_000L || now - decodedMapNs < DECODED_HOLD_NS) return
        liveAskedNs = now
        val c = r.constellation()
        if (c.symbols == null) return
        post {
            if (receiver !== r) return@post
            constellation = withNewest(constellation, c)
        }
    }

    /** Never on the UI thread; asks the core only while the panel shows the constellation. */
    private fun showConstellation(r: CoreReceiver) {
        val s = SettingsStore.current
        if (!s.waterfall || !s.constellation && pointsSeen == 0) return
        val c = r.constellation()
        post { if (receiver === r) constellation = withNewest(constellation, c) }
    }

    /** A classic SSTV picture: [phase] "start", "progress" or "done". */
    private fun sstv(phase: String, d: org.phonon.app.SstvInfo, r: CoreReceiver) {
        val pic = runCatching { png(r.sstvPng()) }.getOrNull()
        val name = d.name
        val rows = d.rows
        val height = d.height
        val snr = d.snrDb
        // (one found by its sync pulses only may be noise: it counts when it is whole)
        if (d.vis || (phase == "done" && d.complete)) receivedSomething(whole = phase == "done")
        var savedName: String? = null
        var pictureLeft: Pair<String, ByteArray>? = null
        var why = ""
        if (phase == "done" && SettingsStore.current.autoSave) {
            val bytes = r.sstvPng()
            val file = "${stamp()}_sstv-${d.mode}" + (if (rows >= height) "" else "_partial_${rows}of$height") + ".png"
            if (bytes.isNotEmpty()) trySave(file, bytes).let { (done, error) ->
                savedName = done
                why = error
                if (done == null) pictureLeft = file to bytes
            }
        }
        post(r) {
            when (phase) {
                "start" -> {
                    picture = null
                    fronts = emptyMap()
                    file = null
                    result = null
                    unsaved = null
                    caption = trf("SSTV %s · RECEIVING", name)
                    log.add(0, "%s  SSTV %s%s".format(clock(), name,
                        if (d.vis) " (VIS)" else " (found by its sync pulses, no VIS)"))
                }
                "progress" -> caption = trf("SSTV %s · %d of %d rows", name, rows, height)
                "done" -> {
                    val ok = rows >= height
                    val lines = mutableListOf("SSTV $name" + (snr?.let { String.format(Locale.US, ", SNR %.0f dB", it) } ?: "") +
                        String.format(Locale.US, ", tuning %+.0f Hz, clock %+.0f ppm", d.offsetHz, d.clockPpm))
                    val meta = ItemMeta("picture", ok, rows, height, "SSTV $name", snr)
                    savedName?.let { lines.add(trf("Saved: %s", it)); savedAs(it, "Picture", meta) }
                    unsaved = pictureLeft?.let { Unsaved(r, it, "Picture", meta) }
                    if (unsaved != null) org.phonon.app.AppLog.error("save received", why)
                    org.phonon.app.AppLog.event("received: SSTV $name, $rows of $height rows; ${lines[0]}")
                    result = RxResult(if (ok) tr("SSTV picture complete") else trf("SSTV: %d of %d rows", rows, height), ok, lines,
                        if (unsaved != null) notSaved(why) else "")
                    if (rows > 0) Notices.received(Notices.Got("Picture", savedName ?: "SSTV $name", ok,
                        savedName?.let { File(receivedDir, it).path }))
                    caption = "SSTV $name"
                }
            }
            if (pic != null) picture = pic
        }
    }

    private fun clock() = SimpleDateFormat("HH:mm:ss", Locale.US).format(Date())
}

/** The caption while something arrives: with the picture's size, a file has none ([size] ""). */
internal fun receivingCaption(size: String): String = if (size.isEmpty()) tr("receiving") else trf("receiving · %s", size)

/** The core's code ids as people read them: ldpc12 -> LDPC 1/2, ldpc23 -> LDPC 2/3,
 *  ldpc -> LDPC 7/8 (ldpc.CODES: k = 1016, 1360, 1784 of n = 2040). */
fun humanFec(text: String): String = text
    // "\\b" (a word boundary): a plain "\b" in a Kotlin string is the backspace character
    .replace(Regex("\\bldpc12\\b"), "LDPC 1/2")
    .replace(Regex("\\bldpc23\\b"), "LDPC 2/3")
    .replace(Regex("\\bldpc\\b"), "LDPC 7/8")
