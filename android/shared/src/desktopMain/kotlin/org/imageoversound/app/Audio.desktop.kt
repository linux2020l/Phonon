package org.imageoversound.app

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
    actual fun inputs() = mixers(DataLine.Info(TargetDataLine::class.java, MONO))
    actual fun sources(): List<Pair<Int, String>> = listOf(0 to "default")
}

actual class Player actual constructor() {
    private val lock = Any()
    private var line: SourceDataLine? = null
    private var lastFrames = 0L
    @Volatile private var stopRequested = false
    @Volatile private var isPlaying = false
    @Volatile private var period = 0L
    actual val playing: Boolean get() = isPlaying
    actual val periodFrames: Long get() = period

    actual val framesPlayed: Long
        get() = synchronized(lock) { line?.longFramePosition ?: lastFrames }

    actual fun play(pcm: ByteArray, device: AudioDevice?, loop: Boolean, loopGapS: Double, onEnd: () -> Unit) {
        stop()
        val l = (device?.ref as? Mixer.Info)?.let { AudioSystem.getSourceDataLine(STEREO, it) }
            ?: AudioSystem.getSourceDataLine(STEREO)
        l.open(STEREO, SAMPLE_RATE)                 // ~0.25 s buffer (4 bytes per frame)
        synchronized(lock) { line = l; lastFrames = 0L }
        stopRequested = false
        isPlaying = true
        val data = if (loop) pcm + ByteArray((loopGapS * SAMPLE_RATE).toInt() * 4) else pcm
        period = if (loop) data.size / 4L else 0L
        thread(name = "player", isDaemon = true) {
            l.start()
            val chunk = SAMPLE_RATE / 10 * 4      // 100 ms
            do {
                var off = 0
                while (off < data.size && !stopRequested) {
                    val n = l.write(data, off, minOf(chunk, data.size - off))
                    if (n <= 0) break
                    off += n
                }
            } while (loop && !stopRequested)
            if (stopRequested) l.flush() else l.drain()    // drain: until the sound card played it all
            val current = synchronized(lock) {
                lastFrames = l.longFramePosition
                l.stop(); l.close()
                (line === l).also { if (it) { line = null; isPlaying = false } }
            }
            if (current) onEnd()
        }
    }

    actual fun stop() {
        stopRequested = true
        synchronized(lock) { line?.flush() }
    }
}

actual class Recorder actual constructor() {
    @Volatile private var running = false
    @Volatile private var level = -120.0
    actual val levelDb: Double get() = level

    actual fun start(source: Int, device: AudioDevice?, onChunk: (ByteArray) -> Unit) {
        stop()
        val l = (device?.ref as? Mixer.Info)?.let { AudioSystem.getTargetDataLine(MONO, it) }
            ?: AudioSystem.getTargetDataLine(MONO)
        l.open(MONO, SAMPLE_RATE * 2)               // 1 s of slack
        running = true
        thread(name = "recorder", isDaemon = true) {
            l.start()
            val block = ByteArray(SAMPLE_RATE / 10 * 2)     // 100 ms mono 16-bit
            while (running) {
                var got = 0
                while (got < block.size && running) {
                    val n = l.read(block, got, block.size - got)
                    if (n <= 0) break
                    got += n
                }
                if (got == block.size) {
                    level = peakDb(block)
                    onChunk(block.copyOf())
                }
            }
            l.stop(); l.close()
        }
    }

    actual fun stop() {
        running = false
    }
}
