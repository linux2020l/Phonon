package org.phonon.app

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.provider.OpenableColumns
import android.util.Base64
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

/** A block of the built signal: [start, end) in seconds and its (object, packet) list. */
data class TxBlock(val start: Double, val end: Double, val packets: List<Pair<Int, Int>>)

/** The size limits from the core (size_presets: 144p ... 4320p (8K), then "original size"),
 *  each (label, box long x short side). */
private val SIZE_PRESETS: List<Pair<String, Pair<Int, Int>>> by lazy {
    val j = JSONObject(Core.str("size_presets"))
    val default = j.getString("default")
    val a = j.getJSONArray("sizes")
    (0 until a.length()).map { i ->
        val o = a.getJSONObject(i)
        val b = o.getJSONArray("box")
        (o.getString("label") + if (o.getString("name") == default) " (default)" else "") to (b.getInt(0) to b.getInt(1))
    }
}
private val DEFAULT_SIZE_IDX by lazy { SIZE_PRESETS.indexOfFirst { it.first.endsWith("(default)") }.coerceAtLeast(0) }
private fun sizeLabel(i: Int) = SIZE_PRESETS[i].first

/**
 * Everything the Transmit screen shows and the user set. Kept by MainActivity
 * (not inside the screen), so switching tabs does not lose it.
 */
class TxState {
    var content by mutableStateOf("picture")   // "picture", "file" or "text" (filedata.py)
    var file by mutableStateOf<ByteArray?>(null)
    var fileName by mutableStateOf("")
    var text by mutableStateOf("")
    // Voice message: the recorded Ogg/Opus file (Voice.kt) and its length.
    var voice by mutableStateOf<ByteArray?>(null)
    var voiceName by mutableStateOf("")
    var voiceSeconds by mutableStateOf(0.0)
    var recordingVoice by mutableStateOf(false)
    var image by mutableStateOf<ByteArray?>(null)
    var imageName by mutableStateOf("")
    var mode by mutableStateOf("whole")
    var cols by mutableStateOf(2)
    var rows by mutableStateOf(2)
    var sizeIdx by mutableStateOf(DEFAULT_SIZE_IDX)
    var quality by mutableStateOf(50f)
    var grey by mutableStateOf(false)    // greyscale: 11-30 % fewer bytes on photos
    var modem by mutableStateOf("narrow-bpsk")   // the protocol default (pipeline.ProtocolParams)
    // Custom band (header v5): "own" = the modem's own band, else one of BAND_PRESETS
    // or "custom" (bandLo..bandHi). Kept valid by the steppers: lo <= 1000, hi >= 2000.
    var band by mutableStateOf("own")
    var bandLo by mutableStateOf(1000)
    var bandHi by mutableStateOf(2000)
    var fec by mutableStateOf("auto")
    var rsParity by mutableStateOf(32)
    var depth by mutableStateOf(0)   // 0 = auto (by modem)
    var repair by mutableStateOf(-1f)   // -1 = auto (by modem)
    var fmComp by mutableStateOf(false)
    var leadIn by mutableStateOf(0)          // lead-in tone for VOX: 0 off, 1 = 0.5 s, 2 = 1 s
    // Optional encryption (crypto.py, DESIGN 3.9). NOT allowed on amateur bands.
    var encrypt by mutableStateOf(false)
    var passphrase by mutableStateOf("")
    // Optional signature (signing.py, DESIGN 3.10): legal on amateur bands.
    var sign by mutableStateOf(false)
    var keyInfo by mutableStateOf<JSONObject?>(null)   // {} = no key yet
    var newCallsign by mutableStateOf("")
    var keyError by mutableStateOf("")
    var beacon by mutableStateOf(false)      // repeat until Stop
    var moreRound by mutableStateOf(0)       // "send more" rounds sent for this signal
    var moreInfo by mutableStateOf("")
    var playingAirtime by mutableStateOf(0.0)  // length of what is playing (main or more)
    var playingMore by mutableStateOf(false)   // a "send more" round: not on the packet map
    var speaker by mutableStateOf("both")
    var level by mutableStateOf(1f)
    var outputIdx by mutableStateOf(0)

    var pictureInfo by mutableStateOf("")
    var preview by mutableStateOf<Bitmap?>(null)
    var plan by mutableStateOf("")
    var building by mutableStateOf(false)
    var ready by mutableStateOf(false)          // a signal is built (for builtKey's settings)
    var builtKey by mutableStateOf<List<Any?>>(emptyList())   // settings of the built signal
    var mapRows by mutableStateOf(listOf<MapRow>())
    var blocks by mutableStateOf(listOf<TxBlock>())
    var airtime by mutableStateOf(0.0)
    var playing by mutableStateOf(false)
    var position by mutableStateOf(0.0)         // seconds played
    /** Plays the signal streamed from the core (built ahead by this phone's measured speed:
     *  a long transmission on a slow modem is never whole in memory). Lazy: AppContext is
     *  set in MainActivity.onCreate, after this state is made. */
    val player by lazy { SignalPlayback(Player(), AppContext.context.cacheDir) }
    var playNote by mutableStateOf("")     // "building on disk: 40 %", an error

    /** The modem name sent with, with the custom band if one is chosen and the
     *  modem takes one: "narrow-qpsk@1000-2000" (the band goes into the header). */
    val sendModem: String
        get() = if (band == "own") modem else Core.str("modem_with_band", modem, bandLo, bandHi)
}

/** Band presets: (key, label, low Hz to high Hz). */
val BAND_PRESETS = listOf(
    Triple("1000-2000", "1000-2000 Hz (narrow radio filter)", 1000 to 2000),
    Triple("300-2700", "300-2700 Hz (SSB / voice channel)", 300 to 2700),
)

@Composable
fun TransmitScreen(s: TxState, modems: List<Pair<String, String>>) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val outputs = remember { AudioDevices.outputs() }
    LaunchedEffect(Unit) {
        if (s.keyInfo == null) s.keyInfo = JSONObject(withContext(Dispatchers.Default) { Core.str("key_info") })
    }

    val pick = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri != null) {
            s.image = context.contentResolver.openInputStream(uri)?.use { it.readBytes() }
            s.imageName = uri.lastPathSegment ?: "picture"
        }
    }
    // Any file: its bytes and its name (the receiver saves it under that name).
    val pickFile = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            s.file = context.contentResolver.openInputStream(uri)?.use { it.readBytes() }
            s.fileName = displayName(context, uri)
        }
    }
    val saveWav = rememberLauncherForActivityResult(
        ActivityResultContracts.CreateDocument("audio/wav")) { uri ->
        if (uri != null) scope.launch { saveTo(context, uri, s) }
    }

    // The test card bundled with the app, until the user picks a picture.
    LaunchedEffect(Unit) {
        if (s.image == null) {
            s.image = context.assets.open("test_card.png").use { it.readBytes() }
            s.imageName = "test_card.png"
        }
    }
    // Nothing is rebuilt when a setting changes (that rebuilt the signal for every
    // digit typed): the signal remembers the settings it was built with, and while
    // they differ from the current ones the main button reads "Build signal".
    val key = listOf<Any?>(s.content, s.file, s.text, s.voice, s.image, s.mode, s.cols, s.rows, s.sizeIdx,
        s.quality.toInt(), s.grey, s.modem, s.band, s.bandLo, s.bandHi, s.fec, s.rsParity, s.depth,
        s.repair.toInt(), s.fmComp, s.leadIn, s.encrypt, if (s.encrypt) s.passphrase else "", s.sign)
    val hasSource = when (s.content) {
        "file" -> s.file != null
        "text" -> s.text.isNotBlank()
        "voice" -> s.voice != null
        else -> s.image != null
    }
    val upToDate = s.ready && s.builtKey == key
    // The picture itself (preview, size in bytes) follows its settings at once:
    // encoding one picture is quick; only the signal waits for "Build signal".
    // The pause makes a burst of changes (typing a number) cost one encode.
    LaunchedEffect(s.content, s.file, s.text, s.voice, s.image, s.mode, s.cols, s.rows, s.sizeIdx,
                   s.quality.toInt(), s.grey, s.modem, s.band, s.bandLo, s.bandHi) {
        delay(300)
        try {
            encodeContent(s)
        } catch (e: Exception) {
            s.pictureInfo = "Cannot encode: ${e.message}"
        }
    }
    // While playing: follow the sound card's position.
    LaunchedEffect(s.playing) {
        while (s.playing) {
            val f = s.player.framesPlayed
            val period = s.player.periodFrames
            s.position = (if (period > 0) f % period else f) / SAMPLE_RATE.toDouble()
            delay(50)
        }
    }
    val view = LocalView.current
    LaunchedEffect(s.playing) { view.keepScreenOn = s.playing }
    val voiceRec = remember { VoiceRecorder(context) }
    val askMic = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { ok ->
        if (!ok) s.pictureInfo = "No permission to record: allow the microphone in Settings."
    }

    Column(Modifier.verticalScroll(rememberScrollState()).padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Card(Modifier.fillMaxWidth()) {
            Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Dropdown("What to send", listOf("picture" to "Picture", "file" to "File (any type)",
                    "text" to "Text message", "voice" to "Voice message"), s.content, { s.content = it })
                if (s.content == "voice") {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Button(onClick = {
                            if (s.recordingVoice) {
                                s.voiceSeconds = voiceRec.stop()
                                s.recordingVoice = false
                                s.voice = voiceRec.file.takeIf { it.length() > 0 }?.readBytes()
                                s.voiceName = VoiceRecorder.newName()
                            } else if (context.checkSelfPermission(android.Manifest.permission.RECORD_AUDIO)
                                != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                                askMic.launch(android.Manifest.permission.RECORD_AUDIO)
                            } else {
                                s.recordingVoice = voiceRec.start()
                                if (!s.recordingVoice) s.pictureInfo = "Voice messages need Android 10 or newer."
                            }
                        }) { Text(if (s.recordingVoice) "Stop recording" else "Record") }
                        OutlinedButton(enabled = s.voice != null && !s.recordingVoice, onClick = {
                            s.voice?.let { VoicePlayer.play(context, it) }
                        }) { Text("Play") }
                    }
                    Text(when {
                        s.recordingVoice -> "Recording... press Stop recording when done."
                        s.voice == null -> "Record a voice message (Opus, ~0.8 kB per second)."
                        else -> "%.1f s recorded. ".format(s.voiceSeconds) + s.pictureInfo
                    }, style = MaterialTheme.typography.bodySmall)
                }
                if (s.content == "file") {
                    Button(onClick = { pickFile.launch(arrayOf("*/*")) }) { Text("Pick file") }
                    Text(s.pictureInfo.ifEmpty { "No file picked yet." },
                        style = MaterialTheme.typography.bodySmall)
                }
                if (s.content == "text") {
                    OutlinedTextField(s.text, { s.text = it }, Modifier.fillMaxWidth(),
                        label = { Text("Message") }, minLines = 3)
                    Text(s.pictureInfo, style = MaterialTheme.typography.bodySmall)
                }
                if (s.content == "picture") {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(onClick = { pick.launch(PickVisualMediaRequest(
                        ActivityResultContracts.PickVisualMedia.ImageOnly)) }) { Text("Pick picture") }
                    OutlinedButton(onClick = {
                        s.image = context.assets.open("test_card.png").use { it.readBytes() }
                        s.imageName = "test_card.png"
                    }) { Text("Test card") }
                }
                s.preview?.let {
                    Image(it.asImageBitmap(), "picture as the receiver will see it",
                        Modifier.fillMaxWidth().heightIn(max = 260.dp))
                }
                Text(s.pictureInfo, style = MaterialTheme.typography.bodySmall)
                Dropdown("Mode", listOf("whole" to "whole picture", "tiles" to "tiles",
                    "strips" to "strips (top down, like a scan)",
                    "hybrid" to "hybrid (preview + picture)"), s.mode, {
                    s.mode = it
                    s.cols = if (it == "tiles") 2 else 1
                    s.rows = when (it) { "tiles" -> 2; "strips" -> 4; else -> 1 }
                })
                if (s.mode == "strips") {
                    Stepper("Strips", s.rows, 2..15, { s.rows = it })
                } else if (s.mode != "whole") {
                    Stepper("Tiles across", s.cols, 1..8, { s.cols = it })
                    Stepper("Tiles down", s.rows, 1..8, { s.rows = it })
                }
                Dropdown("Size limit", SIZE_PRESETS.indices.map { it to sizeLabel(it) },
                    s.sizeIdx, { s.sizeIdx = it })
                // Analog: the same slider sets how much of the picture's detail is sent.
                // (classic SSTV: no quality setting, the mode fixes everything)
                if (!s.modem.startsWith("sstv-")) LabeledSlider(if (s.modem.endsWith("-analog")) "Detail sent (% per row segment)"
                              else "WebP quality", s.quality, 5f..100f, { s.quality = it },
                    { "${it.toInt()}" })
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("Greyscale (fewer bytes)", Modifier.weight(1f))
                    Switch(checked = s.grey, onCheckedChange = { s.grey = it })
                }
                }
            }
        }
        Card(Modifier.fillMaxWidth()) {
            Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Dropdown("Modem (fastest first)", modems, s.modem, { s.modem = it })
                // Custom band: only the OFDM data modems take one (fsk4 / analog: fixed).
                val takesBand = remember(s.modem) { Core.str("takes_band", s.modem) == "True" }
                if (takesBand) {
                    Dropdown("Band", listOf("own" to "modem's own band") +
                        BAND_PRESETS.map { it.first to it.second } + ("custom" to "custom..."),
                        s.band, { choice ->
                            BAND_PRESETS.find { it.first == choice }?.let {
                                s.bandLo = it.third.first
                                s.bandHi = it.third.second
                            }
                            s.band = choice
                        })
                    if (s.band == "custom") {
                        // The ranges keep the band valid: the preamble and the header need 1000-2000 Hz.
                        Stepper("Band from, Hz", s.bandLo, 100..1000, { s.bandLo = it }, 100)
                        Stepper("Band to, Hz", s.bandHi, 2000..20000, { s.bandHi = it }, 100)
                    }
                }
                val infoModem = if (takesBand) s.sendModem else s.modem
                Text(remember(infoModem) { Core.str("modem_info", infoModem) },
                    style = MaterialTheme.typography.bodySmall)
                if (!s.modem.isAnalogLike()) {   // analog has no FEC / packets
                Dropdown("FEC", listOf("auto" to "auto (by modem)", "ldpc" to "LDPC 7/8",
                    "ldpc23" to "LDPC 2/3", "ldpc12" to "LDPC 1/2", "rs" to "Reed-Solomon"),
                    s.fec, { s.fec = it })
                if (s.fec == "rs") Stepper("RS parity bytes", s.rsParity, 0..128, { s.rsParity = it }, 2)
                Stepper("Interleaving depth (0 = auto)", s.depth, 0..64, { s.depth = it })
                // -1 (slider at the far left) = auto: by modem (10 %, air 20 %)
                LabeledSlider("Fountain repair", s.repair, -1f..100f, { s.repair = it },
                    { if (it < 0f) "auto (by modem)" else "${it.toInt()} %" })
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("FM pre-emphasis compensation", Modifier.weight(1f))
                    Switch(checked = s.fmComp, onCheckedChange = { s.fmComp = it })
                }
                // A tone before the transmission: keys a radio's VOX, opens a slow squelch.
                Dropdown("Lead-in tone (VOX)", listOf(0 to "off", 1 to "0.5 s", 2 to "1 s"),
                    s.leadIn, { s.leadIn = it })
                if (!s.modem.isAnalogLike()) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text("Encrypt with a passphrase", Modifier.weight(1f))
                        Switch(checked = s.encrypt, onCheckedChange = { s.encrypt = it })
                    }
                    if (s.encrypt) {
                        OutlinedTextField(s.passphrase, { s.passphrase = it }, Modifier.fillMaxWidth(),
                            label = { Text("Passphrase") }, singleLine = true,
                            visualTransformation = PasswordVisualTransformation())
                        Text("NOT allowed on amateur bands. Name, type and content are hidden; " +
                            "a picture is sent as one WebP (no tiles / preview).",
                            color = MaterialTheme.colorScheme.error,
                            style = MaterialTheme.typography.bodySmall)
                    }
                    val k = s.keyInfo
                    if (k != null && k.has("callsign")) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text("Sign as ${k.getString("callsign")}", Modifier.weight(1f))
                            Switch(checked = s.sign, onCheckedChange = { s.sign = it })
                        }
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text("Key ${k.getString("fingerprint")}", Modifier.weight(1f),
                                style = MaterialTheme.typography.bodySmall)
                            OutlinedButton(onClick = {
                                val cm = context.getSystemService(android.content.ClipboardManager::class.java)
                                cm.setPrimaryClip(android.content.ClipData.newPlainText("public key",
                                    k.getString("line")))
                            }) { Text("Copy my key") }
                        }
                    } else if (k != null) {
                        Row(verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            OutlinedTextField(s.newCallsign, { s.newCallsign = it.uppercase() },
                                Modifier.weight(1f), label = { Text("Callsign (to sign)") },
                                singleLine = true)
                            Button(enabled = s.newCallsign.isNotBlank(), onClick = {
                                scope.launch {
                                    try {
                                        s.keyInfo = JSONObject(withContext(Dispatchers.Default) {
                                            Core.str("make_key", s.newCallsign)
                                        })
                                        s.keyError = ""
                                    } catch (e: Exception) {
                                        s.keyError = e.message?.lineSequence()?.firstOrNull() ?: "failed"
                                    }
                                }
                            }) { Text("Make key") }
                        }
                        Text("Signing (legal on amateur bands) proves who sent it. " + s.keyError,
                            style = MaterialTheme.typography.bodySmall)
                    }
                }
                if (s.building) LinearProgressIndicator(Modifier.fillMaxWidth())
                Text(if (upToDate || s.building) s.plan
                     else "Settings changed: press Build signal (nothing is rebuilt until then).",
                     style = MaterialTheme.typography.bodyMedium)
            }
        }
        Card(Modifier.fillMaxWidth()) {
            Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Dropdown("Output", outputs.indices.map { it to outputs[it].label }, s.outputIdx,
                    { s.outputIdx = it })
                Dropdown("Speaker", listOf("both" to "both", "left" to "left only",
                    "right" to "right only"), s.speaker, { s.speaker = it })
                LabeledSlider("Level", s.level, 0.05f..2f, { s.level = it },
                    { "${(it * 100).toInt()} %" })
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("Beacon: repeat until Stop", Modifier.weight(1f))
                    Switch(checked = s.beacon, onCheckedChange = { s.beacon = it })
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    // One button: "Build signal" while the settings differ from the
                    // built signal's, then "Transmit" (press again to send).
                    // Encryption on but no passphrase: nothing would be encrypted, so no build.
                    val keyMissing = s.encrypt && s.passphrase.isEmpty() && !s.modem.isAnalogLike()
                    Button(enabled = hasSource && !keyMissing && !s.building && !s.playing, onClick = {
                        if (!upToDate) {
                            scope.launch { buildSignal(s, key) }
                            return@Button
                        }
                        s.position = 0.0
                        s.playingAirtime = s.airtime
                        s.playingMore = false
                        play(s, outputs[s.outputIdx], more = false)
                    }) { Text(if (s.building) "Building..." else if (upToDate) "Transmit" else "Build signal") }
                    // New packets of the same picture: receivers that missed part of
                    // it keep what they heard and complete it with these.
                    OutlinedButton(enabled = upToDate && !s.playing && !s.modem.isAnalogLike(), onClick = {
                        scope.launch {
                            val rnd = s.moreRound + 1
                            val info = JSONObject(withContext(Dispatchers.Default) {
                                Core.str("build_more", rnd)
                            })
                            s.moreRound = rnd
                            s.moreInfo = info.getString("text")
                            s.position = 0.0
                            s.playingAirtime = info.getDouble("airtime")
                            s.playingMore = true
                            play(s, outputs[s.outputIdx], more = true)
                        }
                    }) { Text("Send more") }
                    OutlinedButton(enabled = s.playing, onClick = { s.player.stop() }) { Text("Stop") }
                }
                // its own row: four buttons do not fit a phone's width (it was cut off)
                OutlinedButton(enabled = upToDate, onClick = { saveWav.launch("transmission.wav") }) {
                    Text("Save WAV")
                }
                if (s.moreInfo.isNotEmpty()) Text(s.moreInfo, style = MaterialTheme.typography.bodySmall)
                if (s.playNote.isNotEmpty()) Text(s.playNote, style = MaterialTheme.typography.bodySmall)
                val total = if (s.playingAirtime > 0) s.playingAirtime else s.airtime
                if (total > 0) {
                    LinearProgressIndicator(progress = { (minOf(s.position, total) / total).toFloat() },
                        modifier = Modifier.fillMaxWidth())
                    Text("%.1f / %.1f s".format(minOf(s.position, total), total))
                }
            }
        }
        Card(Modifier.fillMaxWidth()) {
            Column(Modifier.padding(12.dp)) {
                Text("Packets (grey: not sent, colour: sent, orange: on air)",
                    style = MaterialTheme.typography.titleSmall)
                PacketMap(s.mapRows, txCells(s.blocks, if (!s.playingMore && (s.playing || s.position > 0)) s.position else -1.0))
            }
        }
    }
}

private fun parseBlocks(a: JSONArray): List<TxBlock> = (0 until a.length()).map { i ->
    val b = a.getJSONArray(i)
    val p = b.getJSONArray(2)
    TxBlock(b.getDouble(0), b.getDouble(1), (0 until p.length()).map { j ->
        p.getJSONArray(j).let { it.getInt(0) to it.getInt(1) } })
}

/** Cell states at playback position t (seconds); t < 0 = nothing sent yet. */
private fun txCells(blocks: List<TxBlock>, t: Double): Map<Pair<Int, Int>, Cell> {
    if (t < 0) return emptyMap()
    val out = HashMap<Pair<Int, Int>, Cell>()
    for (b in blocks) {
        val c = when {
            b.end <= t -> Cell.DONE
            b.start <= t -> Cell.ON_AIR
            else -> break
        }
        b.packets.forEach { out[it] = c }
    }
    return out
}

/** Start playing the built signal (more = the "Send more" round); returns at once. */
private fun play(s: TxState, device: AudioDevice, more: Boolean) {
    s.playing = true
    s.playNote = "preparing..."
    s.player.start(s.speaker, s.level.toDouble(), more, device, loop = s.beacon && !more,
        onProgress = { s.playNote = it },
        onReady = { p -> s.playNote = if (p.onDisk) "built on disk first (this phone builds %.1fx real time)".format(p.rate) else "" },
        onEnd = { s.playing = false },
        onError = { s.playNote = "Error: $it" })
}

/** The signal into a WAV file: written piece by piece by the core into the cache (a long
 *  transmission never in memory), then copied to the picked document. */
private suspend fun saveTo(context: Context, uri: Uri, s: TxState) {
    s.playNote = "saving WAV..."
    s.playNote = withContext(Dispatchers.IO) {
        val f = java.io.File.createTempFile("transmission", ".wav", context.cacheDir)
        try {
            Core.str("signal_save", f.path, s.speaker, s.level.toDouble(), false)
            context.contentResolver.openOutputStream(uri)?.use { out -> f.inputStream().use { it.copyTo(out) } }
            "WAV saved: %.1f MB".format(f.length() / 1e6)
        } catch (e: Exception) {
            "WAV not saved: ${e.message}"
        } finally {
            f.delete()
        }
    }
}

/** Encode the picture and build the signal for the settings in [key] (button "Build signal"). */
private suspend fun buildSignal(s: TxState, key: List<Any?>) {
    s.ready = false          // the old signal is replaced (also if this build fails)
    s.building = true
    try {
        encodeContent(s)
        val plan = JSONObject(withContext(Dispatchers.Default) {
            Core.str("build", s.sendModem, s.fec, s.rsParity, s.depth, s.repair.toDouble(), s.fmComp,
                if (s.encrypt && !s.modem.isAnalogLike()) s.passphrase else "",
                s.sign && !s.modem.isAnalogLike(), s.leadIn * 0.5)
        })
        s.plan = plan.getString("text")
        s.airtime = plan.getDouble("airtime")
        s.mapRows = plan.getJSONArray("rows").let { a ->
            (0 until a.length()).map { i -> a.getJSONArray(i).let {
                MapRow(it.getInt(0), it.getString(1), it.getInt(2), it.getInt(3)) } }
        }
        s.blocks = parseBlocks(plan.getJSONArray("blocks"))
        s.moreRound = 0
        s.moreInfo = ""
        s.builtKey = key
        s.ready = true
    } catch (e: Exception) {
        s.plan = "Error: ${e.message}"
    } finally {
        s.building = false
    }
}

/** The file name of a picked document (what the receiver will save it as). */
private fun displayName(context: Context, uri: Uri): String =
    context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
        ?.use { c -> if (c.moveToFirst()) c.getString(0) else null } ?: (uri.lastPathSegment ?: "file")

/** Encode what is to be sent (picture, file or text message; kept by the core for
 *  the build) and describe it. */
private suspend fun encodeContent(s: TxState) {
    when (s.content) {
        "picture" -> encodePicture(s, s.image ?: return)
        "voice" -> {
            s.preview = null
            val data = s.voice ?: run { s.pictureInfo = ""; return }
            val info = JSONObject(withContext(Dispatchers.Default) {
                Core.strWith("encode_file", arrayOf(data), s.voiceName, false, s.sendModem, true)
            })
            s.pictureInfo = info.getString("size_text")
        }
        else -> {
            val isText = s.content == "text"
            s.preview = null
            if ((isText && s.text.isBlank()) || (!isText && s.file == null)) {
                s.pictureInfo = ""            // nothing to describe yet (not the picture's text)
                return
            }
            val data = if (isText) s.text.toByteArray(Charsets.UTF_8) else s.file!!
            val info = JSONObject(withContext(Dispatchers.Default) {
                Core.strWith("encode_file", arrayOf(data), if (isText) "message.txt" else s.fileName, isText, s.sendModem)
            })
            s.preview = null
            s.pictureInfo = info.getString("size_text")
        }
    }
}

/** Encode the picture with the current settings (kept by the core for the build) and
 *  show it as the receiver will see it, with its size. */
private suspend fun encodePicture(s: TxState, img: ByteArray) {
    val (w, h) = SIZE_PRESETS[s.sizeIdx].second
    val info = JSONObject(withContext(Dispatchers.Default) {
        Pictures.encodePicture(img, s.mode, s.cols, s.rows, w, h, s.quality.toInt(),
            s.grey, s.sendModem)
    })
    val png = Base64.decode(info.getString("preview"), Base64.DEFAULT)
    s.preview = BitmapFactory.decodeByteArray(png, 0, png.size)
    val orig = info.getJSONArray("orig")
    val sent = info.getJSONArray("sent")
    val parts = info.getJSONArray("parts")
    s.pictureInfo = "${s.imageName}: original ${orig[0]}x${orig[1]} → sent " +
        "${sent[0]}x${sent[1]} px, " + info.optString("size_text",
        "${info.getInt("bytes")} bytes" + (if (parts.length() > 1) " in ${parts.length()} parts" else ""))
}


/** Our analog modem and classic SSTV: one picture as a tone, no FEC, packets, Send more,
 *  encryption or signature. */
private fun String.isAnalogLike() = endsWith("-analog") || startsWith("sstv-")
