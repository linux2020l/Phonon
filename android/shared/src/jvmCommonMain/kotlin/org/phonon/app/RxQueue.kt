package org.phonon.app

import java.io.ByteArrayOutputStream
import java.io.File
import java.io.RandomAccessFile
import java.util.concurrent.TimeUnit
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock

/** The core is fed at least FEED_MIN_MS of audio per call, whatever the recorder's block
 *  (the waterfall's refresh, down to 10 ms): every feed has a fixed cost in the receiver
 *  (it checks the open transmission after each piece), so 10 ms blocks cost ten times the
 *  calls of 100 ms ones for the same audio. */
const val FEED_MIN_MS = 100
/** When decoding fell behind, the waiting audio goes in together, up to this much per call. */
const val FEED_MAX_MS = 1000

/** At most this much waiting audio in memory: 10 % of the JVM heap (a phone: ~25-50 MB =
 *  4-9 min of 16-bit audio; pictures share that heap), never more than 30 min. */
fun defaultRamLimitBytes(): Long =
    minOf(Runtime.getRuntime().maxMemory() / 10, SAMPLE_RATE * 2L * 60 * 30)

/**
 * The audio between the recorder (its thread: [put]) and the decoder (its thread: [takePiece]).
 *
 * Why not a plain queue: when the decoder is slower than real time, the audio waiting for it
 * grows without limit (an hour behind = 350 MB of 16-bit audio) and the app dies of
 * OutOfMemoryError. Here at most [ramLimit] bytes wait in memory; beyond that the audio goes
 * to a temporary file in [dir] (asked only then: on Android the app's folder needs its
 * context) and is read back from it in order. Nothing is ever dropped,
 * so the decoder sees exactly the samples it would have seen: only WHERE they wait changes.
 *
 * Order: once the file is in use, every new block goes to the file too, until the decoder
 * has read the file to its end (then the file is emptied and memory is used again). So the
 * blocks in memory are always older than those in the file: memory first, then the file.
 */
class RxAudioQueue(private val dir: () -> File, val ramLimit: Long = defaultRamLimitBytes()) {
    // One lock for everything below (the recorder and the decoder thread both use it);
    // `more` wakes the decoder when audio arrives.
    private val lock = ReentrantLock()
    private val more = lock.newCondition()
    private val ram = ArrayDeque<ByteArray>()
    private var ramBytes = 0L
    private var file: File? = null
    private var spill: RandomAccessFile? = null
    private var writePos = 0L
    private var readPos = 0L

    /** true once some audio had to wait on disk (for the status line). */
    @Volatile var usedDisk = false
        private set

    /** From the recorder: one block of 16-bit mono PCM. Never blocks for long, never drops. */
    fun put(block: ByteArray) = lock.withLock {
        if (writePos == readPos && ramBytes + block.size <= ramLimit) {
            ram.addLast(block)
            ramBytes += block.size
        } else {
            val f = openSpill()
            f.seek(writePos)
            f.write(block)
            writePos += block.size
            usedDisk = true
        }
        more.signal()
    }

    /** Bytes waiting (memory + disk). */
    fun queuedBytes(): Long = lock.withLock { ramBytes + (writePos - readPos) }

    /** How far the decoder is behind the recorder, in seconds of audio. */
    fun lagSeconds(): Double = queuedBytes() / 2.0 / SAMPLE_RATE

    fun isNotEmpty(): Boolean = queuedBytes() > 0

    /** The next piece for the core: at least FEED_MIN_MS (or what there is when nothing more
     *  comes within [waitMs]: the recorder stopped), plus whatever else already waits, up to
     *  FEED_MAX_MS. null = nothing came within [waitMs]. */
    fun takePiece(waitMs: Long = 200): ByteArray? {
        val minBytes = SAMPLE_RATE * FEED_MIN_MS / 1000 * 2
        val maxBytes = SAMPLE_RATE * FEED_MAX_MS / 1000 * 2
        val out = ByteArrayOutputStream(minBytes)
        lock.withLock {
            while (true) {
                takeNow(out, maxBytes)
                if (out.size() >= minBytes) break
                // wait for more; a timeout = the recorder stopped (or is slow): give what there is
                val waited = more.await(waitMs, TimeUnit.MILLISECONDS)
                if (!waited && ramBytes + (writePos - readPos) == 0L) break
            }
        }
        return if (out.size() == 0) null else out.toByteArray()
    }

    /** Everything waiting is thrown away and the file deleted (a new start, or the end). */
    fun clear() = lock.withLock {
        ram.clear()
        ramBytes = 0
        closeSpill()
        usedDisk = false
    }

    // Moves waiting audio into `out` without waiting, memory first, up to maxBytes in all
    // (a memory block is taken whole: always the first one, the others only if they fit).
    private fun takeNow(out: ByteArrayOutputStream, maxBytes: Int) {
        while (ram.isNotEmpty()) {
            val b = ram.first()
            if (out.size() > 0 && out.size() + b.size > maxBytes) return
            ram.removeFirst()
            ramBytes -= b.size
            out.write(b)
        }
        val onDisk = writePos - readPos
        if (onDisk > 0 && out.size() < maxBytes) {
            // whole samples only: every block is a whole number of 16-bit samples, so is this
            val n = minOf(onDisk, (maxBytes - out.size()).toLong()).toInt() and 1.inv()
            val buf = ByteArray(n)
            val f = spill!!
            f.seek(readPos)
            f.readFully(buf)
            readPos += n
            out.write(buf)
            if (readPos == writePos) {
                // read to its end: empty the file, new audio waits in memory again
                f.setLength(0)
                readPos = 0
                writePos = 0
            }
        }
    }

    private fun openSpill(): RandomAccessFile {
        spill?.let { return it }
        val dir = dir()
        dir.mkdirs()
        // a spill file left by an app that died while listening (written every few ms when
        // alive, so 10 minutes untouched = nobody's)
        dir.listFiles { f -> f.name.startsWith("rx_spill") && f.name.endsWith(".pcm") }
            ?.filter { System.currentTimeMillis() - it.lastModified() > 10 * 60_000 }
            ?.forEach { it.delete() }
        val f = File.createTempFile("rx_spill", ".pcm", dir)
        file = f
        return RandomAccessFile(f, "rw").also { spill = it }
    }

    private fun closeSpill() {
        runCatching { spill?.close() }
        file?.delete()
        spill = null
        file = null
        readPos = 0
        writePos = 0
    }
}
