package org.phonon.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import org.phonon.app.AudioDevice
import org.phonon.app.AudioDevices
import org.phonon.app.BuildOptions
import org.phonon.app.CoreTransmitter
import org.phonon.app.PcmSink
import org.phonon.app.Player
import org.phonon.app.SignalPlayback
import org.phonon.app.appDataDir
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/** One file waiting in the queue, and how far it got. */
class QueueEntry(val item: Incoming.Item) {
    var state by mutableStateOf(QState.Waiting)
    var note by mutableStateOf("")            // the error of a failed one
    var played by mutableStateOf(0.0)         // on air: seconds sent, of [airtime]
    var airtime by mutableStateOf(0.0)
}

enum class QState { Waiting, Preparing, Sending, Sent, Failed, Stopped }

/** What the queue sends with (a fake one in the tests). [begin] comes on the UI thread, the
 *  rest on the queue's thread, which they block; [stop] from any. */
interface QueueSender {
    /** A run starts: take the settings as they are now. */
    fun begin() {}
    /** Read this file and build its signal: null when ready, else the error. */
    fun prepare(item: Incoming.Item): String?
    /** Play the built signal; returns when it has ended or was stopped: null, else why it could not
     *  be played (the output): the queue stops then. */
    fun send(onProgress: (played: Double, airtime: Double) -> Unit): String?
    /** Stop what plays now. */
    fun stop()
    /** The run has ended: free what it held. */
    fun end() {}
}

/**
 * Several files sent one after another, each as a transmission of its own, with the settings
 * of the Transmit screen when the run started (the receiver saves each on its own). The queue
 * has its own transmitter: the screen stays free to prepare the next picture (DECISIONS I2 4b). Only names and how to open them are kept:
 * each file is read and built just before its turn, so one transmission at a time is in
 * memory (RULES 1). At most [MAX_ITEMS]. Between two transmissions a pause of Settings ->
 * "Pause between queued files", counted from the end of the last one (the next one is
 * prepared meanwhile). A file that cannot be read or encoded fails alone; an output that fails
 * stops the queue, the rest stays waiting (DECISIONS I10: the next file could go to the
 * system's default output, the speakers). One thread per run ("tx-queue"), started by the Send
 * queue button.
 */
object TxQueue {
    const val MAX_ITEMS = 50

    val entries = mutableStateListOf<QueueEntry>()
    var running by mutableStateOf(false)
        internal set                              // (the layout tests show a running queue)
    var note by mutableStateOf("")

    var sender: QueueSender = QueueTransmitter()
    /** Runs a state change on the UI thread (tests: at once). */
    var ui: (() -> Unit) -> Unit = { TxModel.post(it) }

    @Volatile private var stopRequested = false

    /** Adds files at the end; beyond MAX_ITEMS they are refused (and said so). */
    fun add(items: List<Incoming.Item>) {
        val room = MAX_ITEMS - entries.size
        items.take(room.coerceAtLeast(0)).forEach { entries.add(QueueEntry(it)) }
        note = if (items.size > room) trf("The queue holds at most %d files: %d not added", MAX_ITEMS, items.size - room.coerceAtLeast(0)) else ""
    }

    /** Removes one that is not on air or being prepared. */
    fun remove(e: QueueEntry) {
        if (e.state != QState.Preparing && e.state != QState.Sending) entries.remove(e)
    }

    /** Empties the queue (not while it runs). */
    fun clear() {
        if (!running) { entries.clear(); note = "" }
    }

    fun waiting(): Int = entries.count { it.state == QState.Waiting }

    /** Sends every waiting file in order. [gapS]: the pause between two transmissions. */
    fun start(gapS: Double) {
        if (running || waiting() == 0) return
        stopRequested = false
        note = ""
        try { sender.begin() } catch (e: Exception) { note = trf("Queue stopped: %s", e.message ?: e.toString()); return }
        running = true
        Notices.changed()
        thread(name = "tx-queue", isDaemon = true) { run(gapS) }
    }

    /** Stops the queue: what plays stops, the rest stays waiting. [why]: what the screen says about it. */
    fun stop(why: String = "") {
        stopRequested = true
        if (why.isNotEmpty()) ui { note = why }
        sender.stop()
    }

    private fun set(e: QueueEntry, s: QState, n: String = "") = ui { e.state = s; e.note = n }

    private fun run(gapS: Double) {
        var lastEnd = 0L                                  // ms: the end of the last transmission
        try {
            while (!stopRequested) {
                val e = entries.toList().firstOrNull { it.state == QState.Waiting } ?: break
                set(e, QState.Preparing)
                val err = try { sender.prepare(e.item) } catch (x: Exception) { x.message ?: x.toString() }
                if (err != null) { set(e, QState.Failed, err); continue }
                // the pause, counted from the end of the last one (preparing took part of it)
                while (!stopRequested && lastEnd > 0 && System.currentTimeMillis() < lastEnd + (gapS * 1000).toLong())
                    Thread.sleep(20)
                if (stopRequested) { set(e, QState.Waiting); break }
                set(e, QState.Sending)
                val failed = sender.send { played, airtime -> ui { e.played = played; e.airtime = airtime } }
                lastEnd = System.currentTimeMillis()
                if (stopRequested) set(e, QState.Stopped)
                else if (failed != null) {
                    set(e, QState.Failed, failed)
                    ui { note = trf("Queue stopped: %s", failed) }
                    break
                } else set(e, QState.Sent)
            }
        } catch (x: Exception) {
            ui { note = trf("Queue stopped: %s", x.message ?: x.toString()) }
        } finally {
            runCatching { sender.end() }.onFailure { x -> ui { note = trf("Queue stopped: %s", x.message ?: x.toString()) } }
            ui { running = false; Notices.changed() }
        }
    }
}

/** How a picture is sent: its parts, the size limit, the quality, the callsign drawn on it. */
class PictureSettings(val mode: String, val box: Pair<Int, Int>, val quality: Int, val grey: Boolean,
                      val stamp: org.phonon.app.Stamp?,
                      /** black and white only: the threshold, %, and the median (Pictures.isBilevel) */
                      val dark: Int = 15, val clean: Boolean = false) {
    /** Makes the picture [tx]'s content. (A neural one: its own preview comes later, if asked for.) */
    fun encode(tx: CoreTransmitter, bytes: ByteArray, modem: String,
               edit: org.phonon.app.PicEdit = org.phonon.app.PicEdit(), keep: Boolean = false): org.phonon.app.ContentSet {
        val (cols, rows) = when (mode) { "tiles", "hybrid" -> 2 to 2; "strips" -> 1 to 4; else -> 1 to 1 }
        return org.phonon.app.Pictures.encodePicture(tx, bytes, mode, cols, rows, box.first, box.second, quality, grey,
            modem, edit, stamp, deferNeuralPreview = org.phonon.app.Neural.isNeural(modem),
            dark = dark, clean = clean, keep = keep)
    }
}

/** What one run of the queue sends with: a change on the Transmit screen does not reach it.
 *  Pictures and other files may go with different modems (SSTV carries pictures only). */
class QueueSettings(val picture: PictureSettings, val pictureModem: String, val pictureBuild: BuildOptions,
                    val fileModem: String, val fileBuild: BuildOptions,
                    val speaker: String, val level: Double, val outputDevice: String,
                    /** encryption is on without a passphrase: nothing may go out in the clear */
                    val keyMissing: Boolean,
                    /** a file's own name goes on air (Settings.sendFileNames), else TxModel.airName's */
                    val fileNames: Boolean)

/** The queue's own transmitter and player (the core's CoreTransmitter lives for one run). */
class QueueTransmitter(private val settings: () -> QueueSettings = { TxModel.queueSettings() },
                       private val sink: () -> PcmSink = { Player() },
                       private val outputs: () -> List<AudioDevice> = { AudioDevices.outputs() }) : QueueSender {
    /** [hadOutput]: the chosen output was there when the run started. */
    private class Run(val s: QueueSettings, val tx: CoreTransmitter, val player: SignalPlayback, val hadOutput: Boolean) {
        @Volatile var stopped = false
        var airtime = 0.0
    }
    @Volatile private var run: Run? = null

    override fun begin() {
        val tx = CoreTransmitter()
        val s = settings()
        run = Run(s, tx, SignalPlayback(tx, sink(), TxModel.signalDir().apply { mkdirs() }), outputs().any { it.label == s.outputDevice })
    }

    override fun prepare(item: Incoming.Item): String? {
        val r = run ?: return "no run"
        val picture = IncomingContent.isPicture(item)
        val modem = if (picture) r.s.pictureModem else r.s.fileModem
        if (r.s.keyMissing && !TxModel.picturesOnly(modem)) return tr("Encryption is on: enter a passphrase (Advanced).")
        return try {
            val bytes = IncomingContent.read(item)
            if (picture) r.s.picture.encode(r.tx, bytes, modem) else r.tx.encodeFile(bytes, TxModel.airName(item.name, r.s.fileNames), false, modem)
            r.airtime = r.tx.build(if (picture) r.s.pictureBuild else r.s.fileBuild).airtime
            null
        } catch (e: OutOfMemoryError) {
            org.phonon.app.AppLog.error("queue encode", e)
            tr("Cannot encode: not enough memory. Choose a smaller size.")
        } catch (e: Exception) {
            org.phonon.app.AppLog.error("queue encode", e)
            trf("Cannot encode: %s", e.message ?: e.toString())
        }
    }

    override fun send(onProgress: (played: Double, airtime: Double) -> Unit): String? {
        val r = run ?: return "no run"
        val ended = CountDownLatch(1)
        var error: String? = null
        val device = outputs().firstOrNull { it.label == r.s.outputDevice }
        // gone since the run started (unplugged in the pause): no device = the system's default
        // output, so the file would play from the speakers. (Not there from the start: the
        // Transmit screen says where the sound goes, and the person pressed Send queue.)
        if (device == null && r.hadOutput) return tr("The output stopped taking sound (unplugged?)")
        org.phonon.app.AppLog.event("queue send: %.1f s on air".format(java.util.Locale.US, r.airtime))
        r.player.start(r.s.speaker, r.s.level, false, device, onEnd = { ended.countDown() },
            onError = { error = it; org.phonon.app.AppLog.error("queue send", it) })
        if (r.stopped) r.player.stop()                 // (Stop came before the start)
        while (!ended.await(200, TimeUnit.MILLISECONDS)) onProgress(r.player.framesPlayed / 48000.0, r.airtime)
        return error
    }

    override fun stop() {
        val r = run ?: return
        r.stopped = true
        r.player.stop()
    }

    override fun end() {
        run?.tx?.close()
        run = null
    }
}
