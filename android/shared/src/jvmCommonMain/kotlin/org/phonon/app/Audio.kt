package org.phonon.app

import java.io.File
import java.io.RandomAccessFile
import kotlin.math.abs
import kotlin.math.log10
import kotlin.math.max

const val SAMPLE_RATE = 48000

/** The recorder's block length (ms): the waterfall's refresh = 1000 / this (Settings ->
 *  Waterfall -> Refresh; the author: a fast waterfall feels much better). Read at start(). */
@Volatile var recorderBlockMs: Int = 100
fun recorderBlockBytes(): Int = SAMPLE_RATE * recorderBlockMs.coerceIn(10, 200) / 1000 * 2

/** The core is fed at least FEED_MIN_MS of audio per call, whatever the recorder's block
 *  (the waterfall's refresh, down to 10 ms): every feed has a fixed cost in the receiver
 *  (it checks the open transmission after each piece), so 10 ms blocks cost ten times the
 *  calls of 100 ms ones for the same audio. */
const val FEED_MIN_MS = 100
/** When decoding fell behind, the waiting blocks go in together, up to this much per call. */
const val FEED_MAX_MS = 1000

/** The next piece for the core from the recorder's [queue]: blocks joined until at least
 *  FEED_MIN_MS (or until none comes for [waitMs]: the recorder stopped), then whatever else
 *  already waits, up to FEED_MAX_MS. null = nothing came within [waitMs]. */
fun takeFeedPiece(queue: java.util.concurrent.BlockingQueue<ByteArray>, waitMs: Long = 200): ByteArray? {
    val unit = java.util.concurrent.TimeUnit.MILLISECONDS
    val first = queue.poll(waitMs, unit) ?: return null
    val minBytes = SAMPLE_RATE * FEED_MIN_MS / 1000 * 2
    val maxBytes = SAMPLE_RATE * FEED_MAX_MS / 1000 * 2
    val parts = arrayListOf(first)
    var n = first.size
    while (n < minBytes) {
        val b = queue.poll(waitMs, unit) ?: break
        parts += b; n += b.size
    }
    while (true) {
        // peek + poll: only this (decoder) thread takes from the queue, so the block peeked is the one polled
        val b = queue.peek() ?: break
        if (n + b.size > maxBytes) break
        queue.poll(); parts += b; n += b.size
    }
    if (parts.size == 1) return first
    val out = ByteArray(n)
    var at = 0
    for (p in parts) { p.copyInto(out, at); at += p.size }
    return out
}

/** An audio device the user can pick; [ref] is the platform's handle (null = the system's choice). */
class AudioDevice(val ref: Any?, val label: String) {
    override fun toString() = label
}

/** The platform's audio devices and microphone modes (Android: AudioManager; PC: javax.sound). */
expect object AudioDevices {
    fun outputs(): List<AudioDevice>
    fun inputs(): List<AudioDevice>

    /** Microphone modes as (id, text), best first; the PC has one ("default"). */
    fun sources(): List<Pair<Int, String>>
}

/**
 * Plays 16-bit stereo PCM, 48 kHz, taken piece by piece from [PcmFeed] (SignalPlayback feeds
 * it from the core while it builds the signal), and tells how far it got ([framesPlayed])
 * for the packet map. [onEnd] runs once the sound card has played the last piece, or after
 * [stop].
 */
interface PcmSink {
    val playing: Boolean
    val framesPlayed: Long
    fun play(feed: PcmFeed, device: AudioDevice?, onEnd: () -> Unit)
    fun stop()
}

expect class Player() : PcmSink {
    override val playing: Boolean
    override val framesPlayed: Long
    override fun play(feed: PcmFeed, device: AudioDevice?, onEnd: () -> Unit)
    override fun stop()
}

/** How much audio a playback may build ahead in memory on this device (bytes); beyond it
 *  SignalPlayback builds on disk. Android: a quarter of the app's memory class; PC: 512 MB
 *  or a quarter of the JVM's heap, the smaller. */
expect fun playbackMemoryCap(): Long

/** A whole PCM array as a feed (short sounds, tests). */
fun pcmFeed(pcm: ByteArray, piece: Int = SAMPLE_RATE / 10 * 4): PcmFeed {
    var at = 0
    return PcmFeed {
        if (at >= pcm.size) null else pcm.copyOfRange(at, minOf(pcm.size, at + piece)).also { at += it.size }
    }
}

/**
 * Records 48 kHz mono 16-bit and hands every 100 ms block to onChunk (on its own thread;
 * keep that quick: put it in a queue). [levelDb]: the last block's peak, dBFS.
 */
expect class Recorder() {
    val levelDb: Double
    fun start(source: Int, device: AudioDevice?, onChunk: (ByteArray) -> Unit)
    fun stop()
}

/** Peak of a 16-bit little-endian block, dBFS. */
fun peakDb(b: ByteArray, frameBytes: Int = 2): Double {
    var peak = 0
    var i = 0
    while (i + 1 < b.size) {
        val s = (b[i].toInt() and 0xFF) or (b[i + 1].toInt() shl 8)
        peak = max(peak, abs(s.toShort().toInt()))
        i += frameBytes
    }
    return 20 * log10(max(peak, 1) / 32768.0)
}

/**
 * Writes 48 kHz mono 16-bit PCM to a WAV file as it is heard, on the recorder's side (not
 * the decoder's): the file is complete as soon as the sound ends, even when decoding runs
 * behind real time. The header's two length fields are rewritten after every block, so a
 * file copied while listening, or left by a killed app, is a valid WAV up to its last block.
 * Thread-safe; writes after [close] are ignored.
 */
class WavFileWriter(val file: File) {
    private val raf = RandomAccessFile(file, "rw")
    private var dataBytes = 0L
    private var closed = false

    init {
        raf.setLength(0)
        raf.write(header(0))
    }

    @Synchronized fun write(pcm: ByteArray) {
        if (closed) return
        raf.seek(44 + dataBytes)
        raf.write(pcm)
        dataBytes += pcm.size
        raf.seek(4); raf.write(le32(36 + dataBytes))      // RIFF chunk size
        raf.seek(40); raf.write(le32(dataBytes))          // data chunk size
    }

    @Synchronized fun close() {
        if (closed) return
        closed = true
        raf.close()
    }

    private fun le32(v: Long) = byteArrayOf(v.toByte(), (v shr 8).toByte(), (v shr 16).toByte(), (v shr 24).toByte())
    private fun le16(v: Int) = byteArrayOf(v.toByte(), (v shr 8).toByte())

    /** The 44-byte canonical header: PCM, 1 channel, 16 bit, SAMPLE_RATE. */
    private fun header(data: Long): ByteArray =
        "RIFF".toByteArray() + le32(36 + data) + "WAVEfmt ".toByteArray() + le32(16) +
            le16(1) + le16(1) + le32(SAMPLE_RATE.toLong()) + le32(SAMPLE_RATE * 2L) +
            le16(2) + le16(16) + "data".toByteArray() + le32(data)
}
