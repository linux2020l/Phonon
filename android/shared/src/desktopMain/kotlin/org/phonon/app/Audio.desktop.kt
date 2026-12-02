package org.phonon.app

import javax.sound.sampled.AudioFormat
import javax.sound.sampled.AudioSystem
import javax.sound.sampled.DataLine
import javax.sound.sampled.Mixer
import javax.sound.sampled.SourceDataLine
import javax.sound.sampled.TargetDataLine
import kotlin.concurrent.thread

/** The PC's sound: javax.sound.sampled (WASAPI / DirectSound mixers on Windows). */
private val STEREO = AudioFormat(SAMPLE_RATE.toFloat(), 16, 2, true, false)
private val MONO = AudioFormat(SAMPLE_RATE.toFloat(), 16, 1, true, false)

actual object AudioDevices {
    private fun mixers(line: DataLine.Info): List<AudioDevice> =
        listOf(AudioDevice(null, "System default")) + AudioSystem.getMixerInfo()
            .filter { runCatching { AudioSystem.getMixer(it).isLineSupported(line) }.getOrDefault(false) }
            .map { AudioDevice(it, it.name) }

    actual fun outputs() = mixers(DataLine.Info(SourceDataLine::class.java, STEREO))
    /** The microphones / line inputs, then "Loopback: <output>" = what that output plays
     *  (WASAPI loopback in the core, loopback.rs: a WebSDR in the browser, an SDR program). */
    actual fun inputs() = mixers(DataLine.Info(TargetDataLine::class.java, MONO)) + loopbacks()

    private fun loopbacks(): List<AudioDevice> = runCatching {
        kotlinx.serialization.json.Json.parseToJsonElement(Core.str("loopback_devices"))
            .let { it as kotlinx.serialization.json.JsonArray }
            .map { (it as kotlinx.serialization.json.JsonPrimitive).content }
            .map { AudioDevice(Loopback(it), "Loopback: $it") }
    }.getOrDefault(emptyList())
    actual fun sources(): List<Pair<Int, String>> = listOf(0 to "default")
}

actual class Player actual constructor() : PcmSink {
    private val lock = Any()
    private var line: SourceDataLine? = null
    private var lastFrames = 0L
    @Volatile private var stopRequested = false
    @Volatile private var isPlaying = false
    actual override val playing: Boolean get() = isPlaying

    actual override val framesPlayed: Long
        get() = synchronized(lock) { line?.longFramePosition ?: lastFrames }

    actual override fun play(feed: PcmFeed, device: AudioDevice?, onEnd: () -> Unit) {
        stop()
        val l = (device?.ref as? Mixer.Info)?.let { AudioSystem.getSourceDataLine(STEREO, it) }
            ?: AudioSystem.getSourceDataLine(STEREO)
        l.open(STEREO, SAMPLE_RATE)                 // ~0.25 s buffer (4 bytes per frame)
        synchronized(lock) { line = l; lastFrames = 0L }
        stopRequested = false
        isPlaying = true
        thread(name = "player", isDaemon = true) {
            l.start()
            while (!stopRequested) {
                val data = feed.next() ?: break
                var off = 0
                while (off < data.size && !stopRequested) {
                    val n = l.write(data, off, data.size - off)
                    if (n <= 0) break
                    off += n
                }
            }
            if (stopRequested) l.flush() else l.drain()    // drain: until the sound card played it all
            val current = synchronized(lock) {
                lastFrames = l.longFramePosition
                l.stop(); l.close()
                (line === l).also { if (it) { line = null; isPlaying = false } }
            }
            if (current) onEnd()
        }
    }

    actual override fun stop() {
        stopRequested = true
        synchronized(lock) { line?.flush() }
    }
}

/** An input that records an output (the core's WASAPI loopback). */
class Loopback(val output: String)

actual class Recorder actual constructor() {
    // the session running (a new object per start; null = stopped): an old thread sees
    // that it is no longer the current one and ends
    @Volatile private var session: Any? = null
    @Volatile private var level = -120.0
    actual val levelDb: Double get() = level

    actual fun start(source: Int, device: AudioDevice?, onChunk: (ByteArray) -> Unit, onError: (String) -> Unit) {
        val me = Any()
        session = me
        (device?.ref as? Loopback)?.let { startLoopback(it, me, onChunk, onError); return }
        // the line is opened on the thread: a busy or vanished device throws there, not
        // into the button's click
        thread(name = "recorder", isDaemon = true) {
            var line: javax.sound.sampled.TargetDataLine? = null
            try {
                val l = (device?.ref as? Mixer.Info)?.let { AudioSystem.getTargetDataLine(MONO, it) }
                    ?: AudioSystem.getTargetDataLine(MONO)
                line = l
                l.open(MONO, SAMPLE_RATE * 2)               // 1 s of slack
                l.start()
                val block = ByteArray(recorderBlockBytes())     // mono 16-bit, recorderBlockMs long
                var empty = 0
                while (session === me) {
                    var got = 0
                    while (got < block.size && session === me) {
                        // read blocks until the block is full; less only when the line stopped
                        // or went away (a USB device unplugged): 1 s of nothing = lost
                        val n = l.read(block, got, block.size - got)
                        if (n <= 0) {
                            if (++empty > 100) error("the input gives no sound (unplugged?)")
                            Thread.sleep(10)
                        } else empty = 0
                        got += maxOf(0, n)
                    }
                    if (got == block.size) {
                        level = peakDb(block)
                        onChunk(block.copyOf())
                    }
                }
            } catch (e: Throwable) {
                if (session === me) {
                    session = null
                    onError(e.message ?: e.toString())
                }
            } finally {
                runCatching { line?.stop() }
                runCatching { line?.close() }
            }
        }
    }

    /** The core collects the loopback sound; read it twice a block, hand it on in recorderBlockMs blocks. */
    private fun startLoopback(lb: Loopback, me: Any, onChunk: (ByteArray) -> Unit, onError: (String) -> Unit) {
        thread(name = "loopback-reader", isDaemon = true) {
            val block = recorderBlockBytes()
            var pending = ByteArray(0)
            try {
                Core.str("loopback_start", lb.output)       // (a core call: not on the UI thread)
                while (session === me) {
                    Thread.sleep(maxOf(5L, recorderBlockMs / 2L))
                    pending += Core.bytes("loopback_read")
                    while (pending.size >= block) {
                        val b = pending.copyOf(block)
                        pending = pending.copyOfRange(block, pending.size)
                        level = peakDb(b)
                        onChunk(b)
                    }
                }
            } catch (e: Throwable) {
                if (session === me) {
                    session = null
                    onError(e.message ?: e.toString())
                }
            } finally {
                // stopped, not replaced: a quick stop + start must not stop the new session
                if (session == null) runCatching { Core.str("loopback_stop") }
            }
        }
    }

    actual fun stop() {
        session = null
    }
}

actual fun playbackMemoryCap(): Long = minOf(512L shl 20, Runtime.getRuntime().maxMemory() / 4)
