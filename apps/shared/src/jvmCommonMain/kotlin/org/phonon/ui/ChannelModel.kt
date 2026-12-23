package org.phonon.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import org.phonon.app.AudioDevices
import org.phonon.app.Core
import org.phonon.app.Player
import org.phonon.app.Recorder
import org.phonon.app.SAMPLE_RATE
import org.phonon.app.pcmFeed
import org.phonon.app.peakDb
import java.io.ByteArrayOutputStream

/**
 * The channel test (ROADMAP 24, the Channel screen): the probe (12.8 s: preambles, a sweep
 * 100 Hz - 22 kHz, level steps) played on one device and recorded on the other (or both on
 * one: the self-test), then analysed by the core: the path's response, noise, echo, clock,
 * and which modems its bands carry with what margin. One object for the app's life.
 */
object ChannelModel {
    /** idle | playing | recording | self | analysing */
    var state by mutableStateOf("idle")
    var note by mutableStateOf("")
    var seconds by mutableStateOf(0.0)          // recorded so far
    var level by mutableStateOf<Double?>(null)  // input peak dBFS while recording
    var report by mutableStateOf<org.phonon.app.ProbeView?>(null)
    /** Net data rate (bit/s) per modem with its defaults (core net_rate): the verdict's speed
     *  order. Set together with [report] ([withRates]): a list that gets its order later jumps
     *  under the finger (RULES 5). */
    var rates by mutableStateOf<Map<String, Double>>(emptyMap())

    /** The modems' rates for a report, on the job's thread; the ones known already are kept. */
    private fun withRates(r: org.phonon.app.ProbeView): Pair<org.phonon.app.ProbeView, Map<String, Double>> {
        val known = rates
        // (a modem without a rate goes last, in the core's order)
        return r to r.modems.mapNotNull { m ->
            (known[m.id] ?: runCatching { org.phonon.app.CoreModems.netRate(m.id) }.getOrNull())?.let { m.id to it }
        }.toMap()
    }

    /** The probe lasts this long (s); a recording must hold it whole. */
    const val PROBE_S = 12.8
    private const val RECORD_S = 25.0             // the other device has ~10 s to start playing

    private val ui = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private fun post(f: () -> Unit) { ui.launch { f() } }
    // (a test puts silent ones here)
    internal var player: org.phonon.app.PcmSink = Player()
    internal var recorder: org.phonon.app.PcmSource = Recorder()
    private val pcm = ByteArrayOutputStream()

    /** Play the probe here (the other device records it). */
    fun play(onEnd: () -> Unit = {}) {
        if (state == "playing") return
        val s = SettingsStore.current
        val bytes = runCatching { org.phonon.app.CoreProbe.pcm16(TxModel.speaker, s.level.toDouble()) }.getOrElse {
            org.phonon.app.AppLog.error("probe", it); note = trf("Cannot make the probe: %s", it.message); return
        }
        if (state == "idle") state = "playing"
        note = tr("Playing the probe (12.8 s)…")
        val dev = AudioDevices.outputs().firstOrNull { it.label == s.outputDevice }
        try {
            player.play(pcmFeed(bytes), dev) { error ->
                post {
                    if (error != null) return@post notPlayed(error)
                    if (state == "playing") { state = "idle"; note = tr("Probe played. The other device analyses its recording.") }
                    onEnd()
                }
            }
        } catch (e: Exception) {                // the output is in use, or gone: it cannot be opened
            notPlayed(e.message ?: e.toString())
        }
    }

    /** The probe did not sound: said (Play used to stay "playing", with no sound and no word), and a
     *  self-test ends, its recording holds nothing to analyse. */
    private fun notPlayed(why: String) {
        org.phonon.app.AppLog.error("probe output", why)
        if (state == "self") recorder.stop()
        if (state == "self" || state == "playing") state = "idle"
        note = trf("Cannot play the probe: %s", why)
    }

    /** Record (the other device plays the probe within ~10 s); analysed when it is in. */
    fun record(self: Boolean = false) {
        if (state != "idle") return
        UiHooks.requestMic { ok ->
            post {
                if (!ok) { note = tr("No permission to record: allow the microphone in the system settings."); return@post }
                startRecording(self)
            }
        }
    }

    private fun startRecording(self: Boolean) {
        val s = SettingsStore.current
        pcm.reset()
        report = null
        seconds = 0.0
        state = if (self) "self" else "recording"
        note = if (self) "Self-test: playing and recording on this device…"
               else "Recording: start the probe on the other device now (Channel → Play probe)."
        val src = AudioDevices.sources().let { l -> l.firstOrNull { it.first == s.micSource } ?: l.first() }.first
        // a saved input missing today: recorded on the default microphone, and said (never silently)
        val choice = org.phonon.app.findInput(s.inputDevice, AudioDevices.inputs())
        if (choice.missing) {
            note += " " + trf("input \"%s\" not found: the default microphone is used", s.inputDevice)
            org.phonon.app.AppLog.event("probe: input \"${s.inputDevice}\" not found, the default microphone used")
        }
        val dev = choice.device
        recorder.start(src, dev, { block ->
            synchronized(pcm) { pcm.write(block) }
            val sec = pcm.size() / 2.0 / SAMPLE_RATE
            post { seconds = sec; level = peakDb(block) }
            if (!self && sec >= RECORD_S) post { analyse() }
        }) { reason ->
            // the input is gone or could not be opened (C4a): say so, analyse what came in
            post {
                if (state == "recording" || state == "self") {
                    analyse()
                    org.phonon.app.AppLog.error("probe microphone", reason)
                    note = trf("Microphone lost: %s", reason)
                }
            }
        }
        // the self-test: the probe starts half a second into the recording, which ends 1 s after it
        // (timers on the UI scope, not sleeping threads: I8)
        if (self) ui.launch {
            delay(500)
            play { ui.launch { delay(1000); analyse() } }
        }
    }

    /** Stop recording and analyse what is in (also: the "Analyse now" button). */
    fun analyse() {
        if (state != "recording" && state != "self") return
        recorder.stop()
        player.stop()
        val bytes = synchronized(pcm) { pcm.toByteArray() }
        state = "analysing"
        note = tr("Analysing…")
        job("probe-analyse") {
            val r = runCatching { withRates(org.phonon.app.CoreProbe.analyze(bytes)) }
            post { finish(r) }
        }
    }

    /** A recording of the probe from a file. */
    fun openRecording() {
        UiHooks.openStream("audio/*") { input, _, size ->
            if (input == null) return@openStream
            post { state = "analysing"; note = tr("Analysing the recording…"); report = null }
            val taken = job("probe-analyse") {
                val r = runCatching {
                    val bytes = input.use { if (size > MAX_FILE) null else limited(it) }
                    bytes?.let { withRates(org.phonon.app.CoreProbe.analyzeWav(it)) }
                }
                post {
                    if (r.isSuccess && r.getOrNull() == null) {
                        state = "idle"
                        note = trf("The recording is too big (over %d MB): cut it to a minute or two around the probe.", MAX_FILE shr 20)
                    } else finish(r.map { it!! })
                }
            }
            if (!taken) runCatching { input.close() }
        }
    }

    /** The analysis holds a whole recording in memory, several times its size: about 2 minutes of stereo. The
     *  probe is 12.8 s. (A bigger file ran out of memory, and nothing was said.) */
    internal const val MAX_FILE = 24L shl 20

    /** The stream's bytes; null: more than [MAX_FILE] (its size is not always known before). */
    private fun limited(s: java.io.InputStream): ByteArray? {
        val out = ByteArrayOutputStream()
        val buf = ByteArray(65536)
        while (true) {
            val n = s.read(buf)
            if (n < 0) return out.toByteArray()
            if (out.size() + n > MAX_FILE) return null
            out.write(buf, 0, n)
        }
    }

    /** A one-shot job on the shared bounded pool (DECISIONS I8); refused when it is full. */
    private fun job(name: String, f: () -> Unit): Boolean {
        val taken = org.phonon.app.Jobs.submit(name, f)
        if (!taken) post {
            if (state == "analysing") state = "idle"
            note = tr("Busy, try again")
        }
        return taken
    }

    fun cancel() {
        recorder.stop()
        player.stop()
        state = "idle"
        note = tr("Stopped.")
    }

    private fun finish(r: Result<Pair<org.phonon.app.ProbeView, Map<String, Double>>>) {
        state = "idle"
        r.onSuccess { (view, speeds) -> rates = speeds; report = view; note = "" }
            .onFailure { note = trf("No probe found in the recording (%s). Was it playing, and loud enough?", it.message) }
    }
}
