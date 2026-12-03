package org.phonon.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/** One file waiting in the queue, and how far it got. */
class QueueEntry(val item: Incoming.Item) {
    var state by mutableStateOf(QState.Waiting)
    var note by mutableStateOf("")            // the error of a failed one
}

enum class QState { Waiting, Preparing, Sending, Sent, Failed, Stopped }

/** What the queue needs from the transmitter (TxModel; a fake one in the tests). Both calls
 *  block the queue's thread. */
interface QueueSender {
    /** Make this file the content and build its signal: null when ready, else the error. */
    fun prepare(item: Incoming.Item): String?
    /** Play the built signal; returns when it has ended or was stopped. */
    fun send()
    /** Stop what plays now. */
    fun stop()
}

/**
 * Several files sent one after another, each as a transmission of its own with the current
 * settings (the receiver saves each on its own). Only names and how to open them are kept:
 * each file is read and built just before its turn, so one transmission at a time is in
 * memory (RULES 1). At most [MAX_ITEMS]. Between two transmissions a pause of Settings ->
 * "Pause between queued files", counted from the end of the last one (the next one is
 * prepared meanwhile). One thread per run ("tx-queue"), started by the Send queue button.
 */
object TxQueue {
    const val MAX_ITEMS = 50

    val entries = mutableStateListOf<QueueEntry>()
    var running by mutableStateOf(false)
        private set
    var note by mutableStateOf("")

    var sender: QueueSender = TxModelSender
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
        running = true
        note = ""
        thread(name = "tx-queue", isDaemon = true) { run(gapS) }
    }

    /** Stops the queue: what plays stops, the rest stays waiting. */
    fun stop() {
        stopRequested = true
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
                sender.send()
                lastEnd = System.currentTimeMillis()
                set(e, if (stopRequested) QState.Stopped else QState.Sent)
            }
        } catch (x: Exception) {
            ui { note = trf("Queue stopped: %s", x.message ?: x.toString()) }
        } finally {
            ui { running = false }
        }
    }
}

/** The queue's transmitter: TxModel, driven step by step as the buttons would (the content,
 *  its encoding, the build, the playback), waiting for each step on the queue's thread. */
object TxModelSender : QueueSender {
    private const val STEP_TIMEOUT_MS = 30 * 60 * 1000L   // a step that never ends is an error, not a hang

    /** Runs f on the UI thread and waits for it. */
    private fun <T> onUi(f: () -> T): T {
        val latch = CountDownLatch(1)
        var r: Result<T>? = null
        TxModel.post { r = runCatching(f); latch.countDown() }
        if (!latch.await(STEP_TIMEOUT_MS, TimeUnit.MILLISECONDS)) throw IllegalStateException("the UI did not answer")
        return r!!.getOrThrow()
    }

    /** Waits until cond (read on the UI thread) holds. */
    private fun await(what: String, cond: () -> Boolean) {
        val until = System.currentTimeMillis() + STEP_TIMEOUT_MS
        while (!onUi(cond)) {
            if (System.currentTimeMillis() > until) throw IllegalStateException("$what took too long")
            Thread.sleep(50)
        }
    }

    override fun prepare(item: Incoming.Item): String? {
        val t = TxModel
        val bytes = try { IncomingContent.read(item) } catch (e: Exception) { return e.message ?: e.toString() }
        val picture = IncomingContent.isPicture(item)
        onUi {
            t.incomingNote = ""
            t.beacon = false                              // the queue sends each once
            if (picture) { t.content = "picture"; t.setImage(bytes, item.name, crop = false) }
            else { t.content = "file"; t.file = bytes; t.fileName = item.name }
            t.encode()
        }
        await("encoding") { !t.encoding }
        if (!onUi { t.encodedOk() }) return onUi { t.info }       // "Cannot encode: ..."
        onUi { t.build() }
        await("building") { !t.building }
        return onUi { if (t.builtKey == t.key()) null else t.plan.ifEmpty { tr("Cannot build the signal") } }
    }

    override fun send() {
        val t = TxModel
        onUi { t.play() }
        await("sending") { !t.playing }
    }

    override fun stop() { TxModel.post { TxModel.stop() } }
}
