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

    /** The system's playback volume is at 0 (nothing would be heard): true / false, null
     *  when the platform cannot tell (the PC: Java does not see Windows' volume). */
    fun outputSilent(): Boolean?
    /** ... and how loud: "5/15"; null: not known. */
    fun outputVolume(): String?
}

/** The input to record: [device] (null = the system's default input), and [missing] = the
 *  saved input was not in today's list, so the default microphone is used instead. */
class InputChoice(val device: AudioDevice?, val missing: Boolean)

/**
 * The saved input [label] in today's [list]. A saved input that is not there now (a USB
 * device unplugged, headphones whose output Windows hides) gives the system's default input
 * with [InputChoice.missing] set: the caller must say so, never switch to the microphone
 * silently (ROADMAP 1, bug 1: the author's WebSDR session of 2026-12-09 recorded the laptop's
 * microphone while the input said loopback). Recording on anyway was the author's choice.
 */
fun findInput(label: String, list: List<AudioDevice>): InputChoice {
    val d = list.firstOrNull { it.label == label }
    return InputChoice(d, d == null)
}

/** The label of the system's default input (and output), first in every list. */
const val SYSTEM_DEFAULT = "System default"

/**
 * Plays 16-bit stereo PCM, 48 kHz, taken piece by piece from [PcmFeed] (SignalPlayback feeds
 * it from the core while it builds the signal), and tells how far it got ([framesPlayed])
 * for the packet map. [onEnd] runs once the sound card has played the last piece, or after
 * [stop]; its argument says why the sound broke off (the output is gone, an error), null: it did not.
 */
interface PcmSink {
    val playing: Boolean
    val framesPlayed: Long
    fun play(feed: PcmFeed, device: AudioDevice?, onEnd: (error: String?) -> Unit)
    fun stop()
}

/**
 * Gives all of [data] to an output through its [write] (from which byte, how many -> how many it took).
 * Returns the bytes taken: fewer only when [stopped]. An output that takes nothing is gone (a USB sound
 * card unplugged): an error. Before, the rest of the signal was read past it and counted as sent.
 */
internal fun writeAll(data: ByteArray, stopped: () -> Boolean, write: (from: Int, count: Int) -> Int): Int {
    var off = 0
    while (off < data.size && !stopped()) {
        val n = write(off, data.size - off)
        if (n > 0) off += n
        else if (!stopped()) throw java.io.IOException(outputGone())
    }
    return off
}

internal fun outputGone() = org.phonon.ui.tr("The output stopped taking sound (unplugged?)")

expect class Player() : PcmSink {
    override val playing: Boolean
    override val framesPlayed: Long
    override fun play(feed: PcmFeed, device: AudioDevice?, onEnd: (error: String?) -> Unit)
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
/**
 * The microphone (or another input) on a thread of its own, in recorderBlockMs blocks.
 * Everything that can go wrong there (the input cannot be opened, another app or a call
 * takes it, a USB DAC or headset is unplugged, [onChunk] throws) ends the recording and
 * goes to [onError] with a short reason: an exception left on that thread would close the
 * Android app, and a read that only returns errors used to spin at 100 % CPU while the
 * screen said "Listening" (stability plan C4a). [onError] runs on the recorder's thread,
 * once, and not after [stop]. Each start is a session of its own: a quick stop + start
 * never leaves the old thread running beside the new one.
 */
interface PcmSource {
    val levelDb: Double
    /** Sound dropped this session because the work on the blocks fell 2 s behind (ChunkPump). */
    val lostMs: Double
    /** The input really recorded now, as the user reads it ("" before start). It can change
     *  while recording: the PC's followed loopback moves with Windows' default output, and
     *  Android may route to another input than the one asked for. */
    val inUse: String
    /** The system gives silence in place of the sound: a call or another app has the microphone (Android 10+).
     *  The recording goes on without an error, and the sound comes back by itself. */
    val silenced: Boolean get() = false
    fun start(source: Int, device: AudioDevice?, onChunk: (ByteArray) -> Unit, onError: (String) -> Unit = {})
    fun stop()
}

/** The platform's [PcmSource]; a test gives RxModel its own sound instead. */
expect class Recorder() : PcmSource {
    override val levelDb: Double
    override val lostMs: Double
    override val inUse: String
    override fun start(source: Int, device: AudioDevice?, onChunk: (ByteArray) -> Unit, onError: (String) -> Unit)
    override fun stop()
}

/** The sound was louder than the microphone's input takes: samples at the end of the scale (a loud peak alone has one or two). */
fun overloaded(b: ByteArray): Boolean {
    var n = 0
    for (i in 0 until b.size - 1 step 2) if (abs(((b[i].toInt() and 0xFF) or (b[i + 1].toInt() shl 8)).toShort().toInt()) >= 32700) n++
    return n >= 3
}

/**
 * The level bar's peak, dBFS: of the sound above 150 Hz. A room's rumble (a stove, a fan: 10-20 Hz) is not heard and no
 * modem has anything there, yet it held a laptop's bar at 66 % in silence (run 60). A block at the end of the scale is told as it
 * is: that overload spoils our sound too. One for each listening: the filter goes on from block to block.
 */
class LevelMeter {
    private var x1 = 0.0
    private var x2 = 0.0
    private var y1 = 0.0
    private var y2 = 0.0

    fun db(b: ByteArray): Double {
        var peak = 0.0
        for (i in 0 until b.size - 1 step 2) {
            val x = ((b[i].toInt() and 0xFF) or (b[i + 1].toInt() shl 8)).toShort().toDouble()
            val y = B0 * (x - 2 * x1 + x2) - A1 * y1 - A2 * y2
            x2 = x1; x1 = x; y2 = y1; y1 = y
            peak = max(peak, abs(y))
        }
        val raw = peakDb(b)
        return if (raw >= CLIP_DB) raw else 20 * log10(max(peak, 1.0) / 32768.0).coerceAtMost(0.0)
    }

    private companion object {
        /** rx_status.rs INPUT_CLIP_DB */
        const val CLIP_DB = -1.0
        // a Butterworth high-pass of the second order (bilinear transform)
        val W = kotlin.math.tan(Math.PI * 150.0 / SAMPLE_RATE)
        val N = 1 + kotlin.math.sqrt(2.0) * W + W * W
        val B0 = 1 / N
        val A1 = 2 * (W * W - 1) / N
        val A2 = (1 - kotlin.math.sqrt(2.0) * W + W * W) / N
    }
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
    /** The sound written so far, bytes. */
    val bytes: Long @Synchronized get() = dataBytes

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
