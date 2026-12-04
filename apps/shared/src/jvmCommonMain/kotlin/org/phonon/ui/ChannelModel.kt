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
    var report by mutableStateOf<JsonObject?>(null)
    /** Net data rate (bit/s) per modem with its defaults (core net_rate): the verdict's speed order. */
    val rates = androidx.compose.runtime.mutableStateMapOf<String, Double>()

    fun computeRates(ids: List<String>) {
        val todo = ids.filter { it !in rates }
        if (todo.isEmpty()) return
        job("net-rates") {
            for (id in todo) {
                val v = runCatching { Core.str("net_rate", id).toDouble() }.getOrNull() ?: continue
                post { rates[id] = v }
            }
        }
    }

    /** The probe lasts this long (s); a recording must hold it whole. */
    const val PROBE_S = 12.8
    private const val RECORD_S = 25.0             // the other device has ~10 s to start playing

    private val ui = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private fun post(f: () -> Unit) { ui.launch { f() } }
    private val player by lazy { Player() }
    private val recorder by lazy { Recorder() }
    private val pcm = ByteArrayOutputStream()

    /** Play the probe here (the other device records it). */
    fun play(onEnd: () -> Unit = {}) {
        if (state == "playing") return
        val s = SettingsStore.current
        val bytes = runCatching { Core.bytes("probe_pcm16", TxModel.speaker, s.level.toDouble()) }.getOrElse {
            note = trf("Cannot make the probe: %s", it.message); return
        }
        if (state == "idle") state = "playing"
        note = tr("Playing the probe (12.8 s)…")
        val dev = AudioDevices.outputs().firstOrNull { it.label == s.outputDevice }
        player.play(pcmFeed(bytes), dev) {
            post {
                if (state == "playing") { state = "idle"; note = tr("Probe played. The other device analyses its recording.") }
                onEnd()
            }
        }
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
        val dev = AudioDevices.inputs().firstOrNull { it.label == s.inputDevice }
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
            val r = runCatching { Json.parseToJsonElement(Core.strWith("probe_analyze", arrayOf(bytes))).jsonObject }
            post { finish(r) }
        }
    }

    /** A recording of the probe from a file. */
    fun openRecording() {
        UiHooks.openFile("audio/*") { bytes, _ ->
            if (bytes == null) return@openFile
            post { state = "analysing"; note = tr("Analysing the recording…"); report = null }
            job("probe-analyse") {
                val r = runCatching { Json.parseToJsonElement(Core.strWith("probe_analyze_wav", arrayOf(bytes))).jsonObject }
                post { finish(r) }
            }
        }
    }

    /** A one-shot job on the shared bounded pool (DECISIONS I8); refused when it is full. */
    private fun job(name: String, f: () -> Unit) {
        if (!org.phonon.app.Jobs.submit(name, f)) post {
            if (state == "analysing") state = "idle"
            note = tr("Busy, try again")
        }
    }

    fun cancel() {
        recorder.stop()
        player.stop()
        state = "idle"
        note = tr("Stopped.")
    }

    private fun finish(r: Result<JsonObject>) {
        state = "idle"
        r.onSuccess { report = it; note = "" }
            .onFailure { note = trf("No probe found in the recording (%s). Was it playing, and loud enough?", it.message) }
    }
}
