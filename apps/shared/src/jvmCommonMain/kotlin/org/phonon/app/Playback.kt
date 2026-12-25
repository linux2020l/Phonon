package org.phonon.app

import java.io.File
import java.io.RandomAccessFile
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread
import kotlin.math.ceil
import kotlin.math.max

/** 16-bit stereo PCM pieces, one after the other; null = the end. May block until the next is ready. */
fun interface PcmFeed {
    fun next(): ByteArray?
}

/** How a playback was prepared, for the screen ("built ahead on disk: 40 % ..."). */
data class PlaybackPlan(val seconds: Double, val rate: Double, val aheadSeconds: Double, val onDisk: Boolean)

/**
 * Plays the built signal of [tx] (the core's signal_open / signal_read) without ever having all of
 * it in memory, on fast and slow devices alike (the author's requirement, 2026-11-28).
 *
 * A producer thread reads 100 ms pieces from the core into a queue; the [Player] takes them.
 * How far ahead it builds is measured on THIS device: it builds the first ~2 s and times it.
 * r = audio seconds built per second. The sound never runs dry if, before playing starts,
 * T * (1 - r) seconds (T = the whole signal) are ready (+ 20 % reserve, at least 1 s):
 *   r >= 1 (a phone builds a slow modem's signal tens of times faster than it plays): a few
 *     seconds ahead, a few MB;
 *   r < 1: more ahead, as computed;
 *   more than [memoryCapBytes] would be needed: the signal is first written to a temporary
 *     WAV file (the disk, not the memory) and played from there ([onProgress] shows it).
 * Beacon (loop): after each round [loopGapS] of silence, then the signal again.
 */
class SignalPlayback(private val tx: CoreTransmitter, private val player: PcmSink, private val cacheDir: File,
                     private val memoryCapBytes: Long = playbackMemoryCap(),
                     /** opens the signal in [tx] to be read: its frames */
                     private val open: (speaker: String, level: Double, more: Boolean) -> Long =
                         { speaker, level, more -> tx.signalOpen(speaker, level, more).frames }) {
    /** One start's stop flag. Each start gets its own: with one shared flag, start() set it
     *  back to false at once, and the previous start's producer thread (waiting in the queue
     *  or in a core call) went on reading the NEW signal: pieces went to the wrong player,
     *  and whichever reached the end first took the core's reader from the other. */
    private class Session { @Volatile var stopped = false }
    @Volatile private var session = Session()
    @Volatile var periodFrames = 0L          // frames per beacon round (signal + gap); 0 = no loop
        private set

    val framesPlayed: Long get() = player.framesPlayed
    val playing: Boolean get() = player.playing

    /**
     * Start playing; returns at once (preparation runs on its own thread). [onReady] gets the
     * plan when the sound starts, [onEnd] is called at the end or on [stop], [onError] with
     * a message instead of crashing.
     */
    fun start(speaker: String, level: Double, more: Boolean, device: AudioDevice?, loop: Boolean = false,
              loopGapS: Double = 1.0, onProgress: (String) -> Unit = {}, onReady: (PlaybackPlan) -> Unit = {},
              onEnd: () -> Unit, onError: (String) -> Unit) {
        stop()
        val s = Session()
        session = s
        thread(name = "signal-prepare", isDaemon = true) {
            try {
                prepareAndPlay(s, speaker, level, more, device, loop, loopGapS, onProgress, onReady, onEnd, onError)
            } catch (e: Throwable) {
                ended(s, onEnd, onError)(e.message ?: e.toString())
            }
        }
    }

    /** The end of [s], whatever ended it: the thread that builds the signal ends too. (An output that
     *  could not be opened, or broke off, left it waiting with its piece for ever; audit a4-9.) */
    private fun ended(s: Session, onEnd: () -> Unit, onError: (String) -> Unit) = { why: String? ->
        s.stopped = true
        if (why != null) onError(why)
        onEnd()
    }

    fun stop() {
        session.stopped = true
        player.stop()
    }

    private fun prepareAndPlay(s: Session, speaker: String, level: Double, more: Boolean, device: AudioDevice?, loop: Boolean,
                               loopGapS: Double, onProgress: (String) -> Unit, onReady: (PlaybackPlan) -> Unit,
                               onEnd: () -> Unit, onError: (String) -> Unit) {
        val total = open(speaker, level, more)
        val seconds = total.toDouble() / SAMPLE_RATE
        // measure: build up to PROBE_S and time it
        val first = ArrayList<ByteArray>()
        var built = 0L
        // the probe read the whole signal (shorter than PROBE_S: an fsk16 text is 1.98 s): the
        // core has closed its reader, so the producer must not read the first round again
        // (it failed with "signal_open first"; 2026-12-18, the author)
        var probeEnded = false
        val t0 = System.nanoTime()
        while (built < PROBE_S * SAMPLE_RATE && !s.stopped) {
            val p = tx.signalRead(CHUNK)
            if (p.isEmpty()) { probeEnded = true; break }
            first += p
            built += p.size / 4
        }
        val buildS = max((System.nanoTime() - t0) / 1e9, 1e-3)
        val rate = (built.toDouble() / SAMPLE_RATE) / buildS
        val aheadS = if (built >= total) seconds else max(1.0, seconds * (1 - rate) * 1.2 + 0.5)
        val aheadBytes = (aheadS * SAMPLE_RATE * 4).toLong()
        val gapBytes = (loopGapS * SAMPLE_RATE).toInt() * 4
        periodFrames = if (loop) total + gapBytes / 4 else 0L
        if (aheadBytes > memoryCapBytes) {
            // too slow for this length in memory: the whole signal to disk first, then play the file
            playFromDisk(s, first, probeEnded, total, speaker, level, more, device, loop, gapBytes, onProgress, onReady,
                         ended(s, onEnd, onError), PlaybackPlan(seconds, rate, seconds, true))
            return
        }
        // room for the measured start and the planned lead, so the producer only waits when ahead
        val queue = ArrayBlockingQueue<ByteArray>(max(first.size, ceil(aheadS * 10).toInt()) + 4)
        first.forEach { queue.put(it) }
        val end = ByteArray(0)       // marker in the queue: the end of one round
        // the producer: the rest of the signal, round after round while looping
        thread(name = "signal-build", isDaemon = true) {
            var round = 0
            try {
                while (!s.stopped) {
                    if (round > 0) {
                        open(speaker, level, more)
                    }
                    while (!s.stopped && !(round == 0 && probeEnded)) {
                        val p = tx.signalRead(CHUNK)
                        if (p.isEmpty()) break
                        while (!s.stopped && !queue.offer(p, 100, TimeUnit.MILLISECONDS)) { /* full: wait */ }
                    }
                    while (!s.stopped && !queue.offer(end, 100, TimeUnit.MILLISECONDS)) { }
                    round++
                    if (!loop) break
                }
            } catch (e: Throwable) {
                // the sound ends here: say why (it used to stop without a word; C5a)
                if (!s.stopped) onError(e.message ?: e.toString())
                s.stopped = true
            }
        }
        // wait until aheadS seconds are ready (or the whole signal)
        val wantPieces = ceil(aheadS * 10).toInt()
        while (!s.stopped && queue.size < wantPieces && queue.none { it === end }) Thread.sleep(20)
        onReady(PlaybackPlan(seconds, rate, aheadS, false))
        player.play(PcmFeed {
            while (true) {
                if (s.stopped) return@PcmFeed null
                val p = queue.poll(100, TimeUnit.MILLISECONDS) ?: continue
                if (p === end) return@PcmFeed if (loop && !s.stopped) ByteArray(gapBytes) else null
                return@PcmFeed p
            }
            @Suppress("UNREACHABLE_CODE") null
        }, device, ended(s, onEnd, onError))
    }

    private fun playFromDisk(s: Session, first: List<ByteArray>, probeEnded: Boolean, total: Long, speaker: String, level: Double, more: Boolean,
                             device: AudioDevice?, loop: Boolean, gapBytes: Int, onProgress: (String) -> Unit,
                             onReady: (PlaybackPlan) -> Unit, ended: (String?) -> Unit, plan: PlaybackPlan) {
        val f = File.createTempFile("phonon-signal", ".pcm", cacheDir)
        f.deleteOnExit()
        var inp: RandomAccessFile? = null
        val drop = { runCatching { inp?.close() }; f.delete() }
        try {
            RandomAccessFile(f, "rw").use { out ->
                first.forEach { out.write(it) }
                var done = first.sumOf { it.size } / 4L
                while (!s.stopped && !probeEnded) {
                    val p = tx.signalRead(CHUNK)
                    if (p.isEmpty()) break
                    out.write(p)
                    done += p.size / 4
                    if (done % (SAMPLE_RATE * 10) < CHUNK) onProgress("building on disk: ${100 * done / max(total, 1)} %")
                }
            }
            if (s.stopped) { drop(); ended(null); return }
            onReady(plan)
            val r = RandomAccessFile(f, "r")
            inp = r
            val buf = ByteArray(CHUNK * 4)
            player.play(PcmFeed {
                if (s.stopped) return@PcmFeed null
                val n = r.read(buf)
                when {
                    n > 0 -> buf.copyOf(n)
                    loop && !s.stopped -> { r.seek(0); ByteArray(gapBytes) }
                    else -> null
                }
            }, device) { why -> drop(); ended(why) }
        } catch (e: Throwable) {
            drop()                      // (a full disk, an output that cannot be opened)
            throw e
        }
    }

    companion object {
        const val CHUNK = SAMPLE_RATE / 10         // frames per piece: 100 ms
        const val PROBE_S = 2.0                     // seconds built to measure this device's speed

        private val ON_DISK = Regex("phonon-signal-?\\d+\\.pcm")
        private val swept = java.util.concurrent.atomic.AtomicBoolean(false)

        /** Signals built on disk that a killed app left in [cacheDir] (192 kB for each second): only
         *  these files, and only before this app plays its first one, see [sweepOnce]. */
        internal fun sweep(cacheDir: File) {
            cacheDir.listFiles().orEmpty().filter { it.isFile && ON_DISK.matches(it.name) }.forEach { it.delete() }
        }

        /** [sweep] at the app's start; later calls (the phone was turned: the screen is made anew) do nothing. */
        fun sweepOnce(cacheDir: File) {
            if (swept.compareAndSet(false, true)) Jobs.submit("sweep-signals") { sweep(cacheDir) }
        }
    }
}
