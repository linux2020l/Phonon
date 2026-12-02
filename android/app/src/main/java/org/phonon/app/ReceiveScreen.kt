package org.phonon.app

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.os.Handler
import android.os.Looper
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.Checkbox
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import kotlin.concurrent.thread
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

/**
 * The Receive screen's state, and the listening machinery:
 * Recorder (its thread) -> queue -> decoder thread -> CoreReceiver ->
 * events -> posted to the UI thread -> this state -> the screen.
 * The queue decouples the two threads: if decoding falls behind for a moment,
 * audio waits in the queue instead of being lost.
 */
class RxState : RxListener {
    var listening by mutableStateOf(false)
    var status by mutableStateOf("not listening")
    var levelDb by mutableStateOf(-120.0)
    var inputIdx by mutableStateOf(0)
    var sourceIdx by mutableStateOf(0)
    var saveAudio by mutableStateOf(true)
    var picture by mutableStateOf<Bitmap?>(null)
    // A file / text message (filedata.py) instead of a picture: saved at once into
    // receivedDir (app storage: adb pull .../files/received), never opened.
    var receivedDir: String = ""
    var file by mutableStateOf<JSONObject?>(null)
    // Encrypted content (crypto.py): the passphrase it is opened with. Kept between
    // transmissions, so the next one with the same passphrase opens by itself.
    var passphrase by mutableStateOf("")
    var opening by mutableStateOf(false)
    var summary by mutableStateOf("")
    var counters by mutableStateOf("")
    // The lamps + SNR bar (the core's rx_status via CoreReceiver.statusJson); null = none yet.
    var sync by mutableStateOf<JSONObject?>(null)
    val preambles = mutableStateListOf<String>()
    val rows = mutableStateMapOf<Int, MapRow>()
    val cells = mutableStateMapOf<Pair<Int, Int>, Cell>()
    var packets = 0
    var lost = 0
    var seconds = 0.0

    val recorder = Recorder()
    // bounded in memory, the rest waits on disk (never dropped): RxQueue.kt
    private val queue = RxAudioQueue({ File(appDataDir(), "tmp") })
    @Volatile private var decoding = false
    @Volatile var receiver: CoreReceiver? = null
    @Volatile private var wav: WavFileWriter? = null
    // why listening ended early or the audio was not saved (added to the last status line)
    @Volatile private var stopNote = ""
    private val ui = Handler(Looper.getMainLooper())

    /** [recordDir]: also save everything heard there as live_<time>.wav (for
     *  replaying a failure on the PC: adb pull, then decode.py / the GUI). */
    fun startListening(context: Context, source: Int, device: AudioDevice, recordDir: File?) {
        val app = context.applicationContext
        clearPicture()
        preambles.clear()
        val recordPath = recordDir?.let {
            it.mkdirs()
            File(it, SimpleDateFormat("'live_'yyyyMMdd_HHmmss'.wav'", Locale.US).format(Date())).path
        }
        // The WAV is written here, on the recorder's side, not by the core while it
        // decodes: decoding dense QAM on the phone can run several times slower
        // than real time, and the file must not wait for it.
        wav = recordPath?.let { WavFileWriter(File(it)) }
        // The receiver is made (and the last one closed) on the decoder thread below, not
        // here: every core call waits for the core's one lock, which another thread's
        // decoding can hold for seconds, and this is the UI thread (stability plan C1a).
        val old = receiver
        receiver = null
        sync = null
        queue.clear()
        seconds = 0.0
        stopNote = ""
        decoding = true
        listening = true
        status = "listening..."
        thread(name = "decoder") {
            // the last session's receiver: its buffers and files go now; then the new one
            // (the recorder already fills the queue meanwhile: nothing heard is lost)
            runCatching { old?.close() }
            try {
                receiver = CoreReceiver(this).also { it.spool(File(appDataDir(), "tmp"), "i16") }
            } catch (e: Exception) {
                // (no receiver: the loop below still drains the queue, so Stop works)
                ui.post { summary = "Receiver error: ${e.message}" }
            }
            while (decoding || queue.isNotEmpty()) {
                val block = queue.takePiece() ?: continue   // >= 100 ms, not the recorder's block
                seconds += block.size / 2.0 / SAMPLE_RATE
                try {
                    receiver?.feedPcm16(block)
                    pollStatus(recorder.levelDb)
                } catch (e: Exception) {
                    ui.post { summary = "Receiver error: ${e.message}" }
                }
            }
            runCatching { receiver?.flush() }
            queue.clear()               // deletes the disk file, if one was needed
            val saved = recordPath.orEmpty()
            ui.post {
                listening = false
                ListenService.stop(app)
                status = "stopped after %.0f s".format(seconds) +
                    (if (saved.isNotEmpty() && wav != null) "; audio saved: ${File(saved).name}" else "") + stopNote
            }
        }
        // Keeps listening alive with the screen off (foreground service + wake lock).
        ListenService.start(app)
        recorder.start(source, device, { block ->
            // first: saved even if decoding fails or lags; a failure (the disk full) closes
            // the file and listening goes on (C4a)
            wav?.let { w ->
                try { w.write(block) } catch (e: Exception) {
                    wav = null
                    runCatching { w.close() }
                    stopNote += "; audio not saved: ${e.message}"
                }
            }
            queue.put(block)
        }) { reason ->
            // the input is gone (a call, another app, unplugged): as after Stop (C4a)
            stopNote = "; microphone lost: $reason"
            ui.post { if (listening && decoding) stopListening() }
        }
    }

    fun stopListening() {
        recorder.stop()
        wav?.close()                   // complete now; decoding may still catch up
        decoding = false
        if (queue.isNotEmpty())
            status = "stopping: decoding the last %.0f s heard...".format(
                queue.lagSeconds())
    }

    /** Decode a WAV file the same way (fed in pieces, events live). */
    fun decodeWav(bytes: ByteArray) {
        clearPicture()
        preambles.clear()
        status = "decoding the file..."
        thread(name = "file-decoder") {
            val r = CoreReceiver(this).also { it.spool(File(appDataDir(), "tmp"), "f32") }
            receiver?.close()
            receiver = r
            ui.post { sync = null }
            try {
                r.feedWav(bytes)
                pollStatus(NO_LEVEL)
                ui.post { status = "file decoded" }
            } catch (e: Exception) {
                ui.post { status = "cannot decode: ${e.message}" }
            }
        }
    }

    private fun clearPicture() {
        picture = null
        file = null
        summary = ""
        rows.clear()
        cells.clear()
        packets = 0
        lost = 0
        counters = ""
    }

    /** The lamps + SNR bar, asked from the core on a decoder thread (never the UI thread). */
    private fun pollStatus(level: Double) {
        val js = receiver?.statusJson(level) ?: return
        ui.post { sync = JSONObject(js) }
    }

    /** From the core, on the decoder thread: hand over to the UI thread. */
    override fun onEvent(kind: String, json: String) {
        if (kind == "block") {             // only for the status row
            pollStatus(if (listening) recorder.levelDb else NO_LEVEL)
            return
        }
        val d = JSONObject(json)
        if (kind.startsWith("sstv_")) {        // classic SSTV (core sstv.rs)
            val png = receiver?.sstvPng()
            // done: saved at once as DATE_TIME_MODE.png next to received files
            val saved = if (kind == "sstv_done" && png != null && png.isNotEmpty() && receivedDir.isNotEmpty()) {
                runCatching {
                    val dir = File(receivedDir).apply { mkdirs() }
                    val name = SimpleDateFormat("yyyyMMdd_HHmmss", Locale.US).format(Date()) +
                        "_" + d.getString("mode") + ".png"
                    File(dir, name).apply { writeBytes(png) }.name
                }.getOrNull()
            } else null
            ui.post { applySstv(kind, d, png, saved) }
            return
        }
        // A file: what is known of it (complete: also saved, on this thread). First,
        // so that an encrypted picture opened here has its picture_png below.
        val info = if (kind == "object" || kind == "done") {
            receiver?.fileInfo(receivedDir, passphrase)
                ?.let { JSONObject(it) }?.takeIf { it.length() > 0 }
        } else null
        // the picture is drawn on its own thread, the newest request only (stability plan
        // C4c: composing it here, on the decoder thread, at every part's progress made the
        // audio wait, more the bigger the picture)
        val r = receiver
        if (r != null && (kind == "object" || kind == "done" || kind == "partial" || kind == "analog_progress")) {
            painter.submit {
                val png = try {
                    r.picturePng()
                } catch (e: OutOfMemoryError) {
                    ui.post { status = "picture too large to show on this device (it is still received)" }
                    null
                }
                if (png != null && png.isNotEmpty()) ui.post { if (receiver === r) showPicture(png) }
            }
        }
        ui.post {
            if (info != null) file = info
            apply(kind, d, null)
        }
    }

    private val painter = LatestWorker("picture")

    private fun applySstv(kind: String, d: JSONObject, png: ByteArray?, saved: String?) {
        val name = d.getString("name")
        val snr = if (d.isNull("snr_db")) "" else ", SNR %.0f dB".format(d.getDouble("snr_db"))
        when (kind) {
            "sstv_start" -> {
                clearPicture()
                status = "SSTV $name" + (if (d.getBoolean("vis")) "" else " (found without VIS)") +
                    ": receiving, %.0f s".format(d.getDouble("seconds"))
            }
            "sstv_progress" -> {
                png?.let { showPicture(it) }
                status = "SSTV $name: ${d.getInt("rows")} of ${d.getInt("height")} rows$snr"
            }
            "sstv_done" -> {
                png?.let { showPicture(it) }
                summary = "SSTV $name " + (if (d.getBoolean("complete")) "complete" else
                    "${d.getInt("rows")} of ${d.getInt("height")} rows") + snr +
                    ", tuning %+.0f Hz, clock %+.0f ppm".format(d.getDouble("offset_hz"), d.getDouble("clock_ppm")) +
                    (if (saved != null) ". Saved: $saved" else "")
                if (listening) status = "listening for the next picture..."
            }
        }
    }

    private fun apply(kind: String, d: JSONObject, png: ByteArray?) {
        when (kind) {
            "preamble" -> {
                val h = if (d.isNull("header")) "header not decoded" else d.getString("header")
                preambles.add(0, "%.1f s  score %.2f  %+.2f Hz  %s header: %s".format(
                    d.getDouble("t"), d.getDouble("score"), d.getDouble("df"), d.getString("blip"), h))
                if (preambles.size > 30) preambles.removeAt(preambles.size - 1)
            }
            "layout" -> {
                if (rows.isNotEmpty()) clearPicture()       // the next picture starts
                status = "receiving..."
            }
            "packet" -> {
                val obj = d.getInt("obj")
                val esi = d.getInt("esi")
                val old = rows[obj]
                rows[obj] = MapRow(obj, d.getString("label"), d.getInt("k"),
                    maxOf(old?.n ?: 0, esi + 1))
                cells[obj to esi] = Cell.DONE
                packets++
            }
            "codeword_failed" -> lost++
            "object", "partial", "analog_progress" -> png?.let { showPicture(it) }
            "memory" -> {                         // packets kept from earlier transmissions
                val rs = d.getJSONArray("rows")
                for (i in 0 until rs.length()) rs.getJSONArray(i).let {
                    val obj = it.getInt(0)
                    rows[obj] = MapRow(obj, it.getString(1), it.getInt(2), rows[obj]?.n ?: 0)
                }
                val cs = d.getJSONArray("cells")
                for (i in 0 until cs.length()) cs.getJSONArray(i).let {
                    val obj = it.getInt(0)
                    val esi = it.getInt(1)
                    cells[obj to esi] = Cell.DONE
                    rows[obj]?.let { r -> rows[obj] = r.copy(n = maxOf(r.n, esi + 1)) }
                }
                status = "continuing: ${d.getInt("packets")} packets kept from before"
            }
            "done" -> {
                png?.let { showPicture(it) }
                val ok = d.getBoolean("ok")
                val what = when {
                    file == null -> "Picture"
                    file!!.optBoolean("text") -> "Message"
                    file!!.optBoolean("voice") -> "Voice message"
                    else -> "File"
                }
                summary = (if (ok) "$what complete. " else if (d.getInt("n") > 0)
                    "${d.getInt("complete")} of ${d.getInt("n")} parts. " else "Nothing received: ") +
                    d.getString("text")
                if (listening) status = "listening for the next picture..."
            }
        }
        counters = "codewords: $packets decoded, $lost lost; " + rows.values.sortedBy { it.obj }
            .joinToString { r -> "${r.label} ${cells.keys.count { it.first == r.obj }}/${r.k}" }
    }

    /** Try the passphrase on the encrypted content received (key derivation takes
     *  a moment: off the UI thread). Wrong: file says so, try again. */
    fun openSealed() {
        val r = receiver ?: return
        val pw = passphrase
        opening = true
        thread {
            try {
                val info = JSONObject(r.fileInfo(receivedDir, pw))
                val png = r.picturePng()
                ui.post {
                    file = info
                    showPicture(png)
                    opening = false
                }
            } catch (e: Exception) {           // never crash the app over one received file
                ui.post {
                    status = "Could not open: ${e.message?.lineSequence()?.firstOrNull()}"
                    opening = false
                }
            }
        }
    }

    /** Add the signer's key to the trusted keys, then show the new status. */
    fun trustSigner(line: String) {
        thread {
            try {
                Core.str("trust_key", line)
            } catch (e: Exception) {
                ui.post { status = "Could not trust: ${e.message?.lineSequence()?.firstOrNull()}" }
                return@thread
            }
            openSealed()                       // file_info again: now "trusted"
        }
    }

    private fun showPicture(png: ByteArray) {
        if (png.isNotEmpty()) picture = BitmapFactory.decodeByteArray(png, 0, png.size)
    }
}

@Composable
fun ReceiveScreen(s: RxState) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val inputs = remember { AudioDevices.inputs() }
    val sources = remember { AudioDevices.sources() }
    // The microphone source is remembered between runs of the app (by its
    // Android id, so a list that changes order cannot pick the wrong one).
    val prefs = remember { context.getSharedPreferences("settings", Context.MODE_PRIVATE) }
    LaunchedEffect(Unit) {
        val i = sources.indexOfFirst { it.first == prefs.getInt("mic_source", -1) }
        if (i >= 0 && !s.listening) s.sourceIdx = i
    }

    // App-specific external storage: no permission needed, readable with
    // adb pull /sdcard/Android/data/org.phonon.app/files/recordings
    fun listen() = s.startListening(context, sources[s.sourceIdx].first, inputs[s.inputIdx],
        if (s.saveAudio) context.getExternalFilesDir("recordings") else null)
    val askMic = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { ok ->
        if (ok) listen() else s.status = "no permission to record: allow the microphone in Settings"
    }
    val openWav = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
        if (uri != null) scope.launch {
            val bytes = withContext(Dispatchers.IO) {
                context.contentResolver.openInputStream(uri)?.use { it.readBytes() }
            }
            if (bytes != null) s.decodeWav(bytes)
        }
    }
    LaunchedEffect(Unit) { s.receivedDir = context.getExternalFilesDir("received")?.path.orEmpty() }
    // A received file: a copy wherever the user wants it (system "save as").
    val saveFile = rememberLauncherForActivityResult(
        ActivityResultContracts.CreateDocument("application/octet-stream")) { uri ->
        val r = s.receiver
        if (uri != null && r != null) scope.launch(Dispatchers.IO) {
            val bytes = r.fileBytes()
            context.contentResolver.openOutputStream(uri)?.use { it.write(bytes) }
        }
    }
    // The picture at FULL size (the screen shows at most 2048 px): a complete whole picture as
    // the received WebP itself, else a PNG (CoreReceiver.savePicture). Prepared first, off the
    // UI thread, then the "save as" for its type.
    var toSave by remember { mutableStateOf<ByteArray?>(null) }
    val onPicked: (android.net.Uri?) -> Unit = { uri ->
        val bytes = toSave
        if (uri != null && bytes != null) scope.launch(Dispatchers.IO) {
            context.contentResolver.openOutputStream(uri)?.use { it.write(bytes) }
        }
    }
    val saveWebp = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("image/webp"), onPicked)
    val savePng = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("image/png"), onPicked)
    fun savePicture() {
        val r = s.receiver ?: return
        scope.launch {
            val pic = withContext(Dispatchers.Default) { runCatching { r.savePicture() }.getOrNull() } ?: return@launch
            toSave = pic.first
            if (pic.second == "webp") saveWebp.launch("received.webp") else savePng.launch("received.png")
        }
    }
    LaunchedEffect(s.listening) {
        while (s.listening) {
            s.levelDb = s.recorder.levelDb
            delay(100)
        }
    }
    val view = LocalView.current
    LaunchedEffect(s.listening) { view.keepScreenOn = s.listening }

    Column(Modifier.verticalScroll(rememberScrollState()).padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Card(Modifier.fillMaxWidth()) {
            Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Dropdown("Input", inputs.indices.map { it to inputs[it].label }, s.inputIdx,
                    { s.inputIdx = it }, enabled = !s.listening)
                Dropdown("Microphone source", sources.indices.map { it to sources[it].second },
                    s.sourceIdx, {
                        s.sourceIdx = it
                        prefs.edit().putInt("mic_source", sources[it].first).apply()
                    }, enabled = !s.listening)
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Checkbox(checked = s.saveAudio, onCheckedChange = { s.saveAudio = it },
                        enabled = !s.listening)
                    Text("Save audio (for analysis on the PC)", style = MaterialTheme.typography.bodyMedium)
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (!s.listening) {
                        Button(onClick = {
                            if (ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO)
                                == PackageManager.PERMISSION_GRANTED) listen()
                            else askMic.launch(Manifest.permission.RECORD_AUDIO)
                        }) { Text("Listen") }
                    } else {
                        Button(onClick = { s.stopListening() }) { Text("Stop listening") }
                    }
                    OutlinedButton(enabled = !s.listening, onClick = { openWav.launch("audio/*") }) {
                        Text("Open WAV")
                    }
                    val f = s.file
                    if (f != null && f.optBoolean("complete")) {
                        OutlinedButton(onClick = { saveFile.launch(f.getString("name")) }) {
                            Text("Save as")
                        }
                    } else {
                        OutlinedButton(enabled = s.picture != null, onClick = { savePicture() }) {
                            Text("Save")
                        }
                    }
                }
                if (s.listening) {
                    LinearProgressIndicator(progress = { ((s.levelDb + 60) / 60).toFloat().coerceIn(0f, 1f) },
                        modifier = Modifier.fillMaxWidth())
                    Text("input peak %.0f dBFS".format(s.levelDb), style = MaterialTheme.typography.bodySmall)
                }
                s.sync?.let { SyncRow(it) }
                Text(s.status, style = MaterialTheme.typography.titleSmall)
            }
        }
        Card(Modifier.fillMaxWidth()) {
            Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                val f = s.file
                if (f != null) {
                    val size = f.optInt("size")
                    val sizeText = if (size < 1000) "$size B" else if (size < 1_000_000)
                        "%.1f kB".format(size / 1000.0) else "%.2f MB".format(size / 1e6)
                    if (f.optBoolean("locked")) {
                        Text("Encrypted: received complete. " + if (f.optBoolean("wrong"))
                            "Wrong passphrase (or the data was changed): try again."
                            else "Enter the passphrase.", style = MaterialTheme.typography.titleSmall)
                        Row(verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            OutlinedTextField(s.passphrase, { s.passphrase = it }, Modifier.weight(1f),
                                label = { Text("Passphrase") }, singleLine = true,
                                visualTransformation = PasswordVisualTransformation())
                            Button(enabled = !s.opening && s.passphrase.isNotEmpty(),
                                onClick = { s.openSealed() }) { Text("Open") }
                        }
                        if (s.opening) LinearProgressIndicator(Modifier.fillMaxWidth())
                    } else if (f.optBoolean("complete") && f.optBoolean("image")) {
                        s.picture?.let {                 // an encrypted picture, opened
                            Image(it.asImageBitmap(), "received picture",
                                Modifier.fillMaxWidth().heightIn(max = 320.dp))
                        }
                        Text("Encrypted picture, saved: ${f.optString("saved")}",
                            style = MaterialTheme.typography.bodySmall)
                    } else if (f.optString("bad").isNotEmpty()) {
                        Text("Received, but it cannot be opened: ${f.optString("bad")}",
                            style = MaterialTheme.typography.titleSmall)
                    } else if (!f.optBoolean("complete")) {
                        Text("Receiving ${if (f.optBoolean("sealed")) "an encrypted file" else
                            if (f.optBoolean("text")) "a text message" else
                            f.optString("name").ifEmpty { "a file" }}" +
                            (if (size > 0) ", $sizeText" else "") +
                            ": ${f.optInt("parts")} of ${f.optInt("n")} part(s) complete",
                            style = MaterialTheme.typography.titleSmall)
                    } else if (f.optBoolean("text")) {
                        SelectionContainer {           // long press: copy the message
                            Text(f.getString("message"), style = MaterialTheme.typography.bodyLarge)
                        }
                    } else {
                        if (f.optBoolean("voice")) {
                            Button(onClick = { VoicePlayer.play(f.getString("saved")) }) {
                                Text("Play voice message")
                            }
                        }
                        Text(f.getString("name"), style = MaterialTheme.typography.titleMedium)
                        Text(sizeText + if (f.optBoolean("crc_ok")) "" else "  CRC MISMATCH: damaged",
                            style = MaterialTheme.typography.bodyMedium)
                        Text("Saved: ${f.optString("saved")}", style = MaterialTheme.typography.bodySmall)
                    }
                } else s.picture?.let {
                    Image(it.asImageBitmap(), "received picture",
                        Modifier.fillMaxWidth().heightIn(max = 320.dp))
                } ?: Text("The picture appears here as its parts arrive.")
                // Who signed it (signing.py): green trusted, amber unknown key, red otherwise.
                s.file?.optJSONObject("signature")?.let { sig ->
                    val status = sig.optString("status")
                    Text(sig.optString("text"), style = MaterialTheme.typography.bodyMedium,
                        color = when (status) {
                            "trusted" -> androidx.compose.ui.graphics.Color(0xFF2E7D32)
                            "unknown" -> androidx.compose.ui.graphics.Color(0xFFB26A00)
                            else -> MaterialTheme.colorScheme.error
                        })
                    if (status == "unknown") {
                        OutlinedButton(onClick = { s.trustSigner(sig.getString("line")) }) {
                            Text("Trust this key")
                        }
                    }
                }
                if (s.summary.isNotEmpty()) Text(s.summary, style = MaterialTheme.typography.bodyMedium)
                if (s.counters.isNotEmpty()) Text(s.counters, style = MaterialTheme.typography.bodySmall)
            }
        }
        Card(Modifier.fillMaxWidth()) {
            Column(Modifier.padding(12.dp)) {
                Text("Packets received", style = MaterialTheme.typography.titleSmall)
                PacketMap(s.rows.values.sortedBy { it.obj }, s.cells)
            }
        }
        Card(Modifier.fillMaxWidth()) {
            Column(Modifier.padding(12.dp)) {
                Text("Preambles (newest first)", style = MaterialTheme.typography.titleSmall)
                s.preambles.forEach { Text(it, style = MaterialTheme.typography.bodySmall) }
            }
        }
    }
}

private const val NO_LEVEL = -130.0     // status_json: no live input (a file)
private const val SNR_MAX = 40f         // dB at the right end of the SNR bar

private fun lampColor(state: String) = when (state) {
    "ok" -> Color(0xFF2E7D32)
    "warn" -> Color(0xFFF9A825)
    "bad" -> Color(0xFFC62828)
    else -> Color(0xFF9E9E9E)
}

/** Like EasyPAL's Sync column: how far reception got (rx_status.py), and the newest
 *  block's SNR against what the transmission's modulation needs (the dark line). */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SyncRow(st: JSONObject) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp)) {
        // SSTV brings its own labels for the same six lamps (sync, VIS, mode, lines)
        val labels = st.optJSONArray("labels")
        for ((i, name) in listOf("input", "pilot", "preamble", "header", "data", "picture").withIndex()) {
            Row(verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(3.dp)) {
                Box(Modifier.size(10.dp).background(lampColor(st.optString(name)), CircleShape))
                Text(labels?.optString(i) ?: name, style = MaterialTheme.typography.labelSmall)
            }
        }
    }
    val snr = if (st.isNull("snr_db")) null else st.getDouble("snr_db").toFloat()
    val need = if (st.isNull("need_db")) null else st.getDouble("need_db").toFloat()
    val outline = MaterialTheme.colorScheme.outline
    val mark = MaterialTheme.colorScheme.onSurface
    Canvas(Modifier.fillMaxWidth().height(12.dp)) {
        fun x(db: Float) = size.width * (db.coerceIn(0f, SNR_MAX) / SNR_MAX)
        if (snr != null) {
            val ok = need == null || snr >= need
            drawRect(lampColor(if (ok) "ok" else "bad"), size = Size(x(snr), size.height))
        }
        drawRect(outline, style = Stroke(1f))
        if (need != null) drawLine(mark, Offset(x(need), 0f), Offset(x(need), size.height), 4f)
    }
    val text = st.optString("text")
    if (text.isNotEmpty()) Text(text, style = MaterialTheme.typography.bodySmall)
    // what is arriving and how far: "720p · 960×720 — packets 68 of 134 needed"
    val progress = st.optString("progress")
    if (progress.isNotEmpty()) Text(progress, style = MaterialTheme.typography.bodyMedium,
        fontWeight = androidx.compose.ui.text.font.FontWeight.Bold)
}
