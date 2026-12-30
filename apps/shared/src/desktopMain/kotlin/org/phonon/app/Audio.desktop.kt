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
        listOf(AudioDevice(null, SYSTEM_DEFAULT)) + AudioSystem.getMixerInfo()
            .filter { runCatching { AudioSystem.getMixer(it).isLineSupported(line) }.getOrDefault(false) }
            .map { AudioDevice(it, it.name) }

    actual fun outputs() = mixers(DataLine.Info(SourceDataLine::class.java, STEREO))
    /** Unknown: javax.sound does not see Windows' master volume or mute reliably. */
    actual fun outputSilent(): Boolean? = null
    actual fun outputVolume(): String? = null
    /** The microphones / line inputs, then the loopbacks = what an output plays (WASAPI
     *  loopback in the core, loopback.rs: a WebSDR in the browser, an SDR program): first
     *  Windows' default output, followed when it changes, then each output by name. */
    actual fun inputs() = mixers(DataLine.Info(TargetDataLine::class.java, MONO)) + loopbacks()

    /** The label of the followed loopback (saved in the settings: do not change it lightly). */
    const val LOOPBACK_DEFAULT = "Loopback: default output (follows Windows)"

    private fun loopbacks(): List<AudioDevice> = try {
        val named = CorePc.loopbackDevices().map { AudioDevice(Loopback(it), "Loopback: $it") }
        listOf(AudioDevice(Loopback(""), LOOPBACK_DEFAULT)) + named
    } catch (e: Throwable) {
        // no loopback in the list: said in the log (it used to vanish with no trace)
        AppLog.error("loopback list", e)
        emptyList()
    }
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

    actual override fun play(feed: PcmFeed, device: AudioDevice?, onEnd: (error: String?) -> Unit) {
        stop()
        val l = (device?.ref as? Mixer.Info)?.let { AudioSystem.getSourceDataLine(STEREO, it) }
            ?: AudioSystem.getSourceDataLine(STEREO)
        l.open(STEREO, SAMPLE_RATE)                 // ~0.25 s buffer (4 bytes per frame)
        synchronized(lock) { line = l; lastFrames = 0L }
        stopRequested = false
        isPlaying = true
        thread(name = "player", isDaemon = true) {
            var error: String? = null
            try {
                l.start()
                while (!stopRequested) {
                    val data = feed.next() ?: break
                    writeAll(data, { stopRequested }) { from, n -> l.write(data, from, n) }
                }
                if (stopRequested) l.flush() else l.drain()    // drain: until the sound card played it all
            } catch (e: Throwable) {
                // (left on this thread, it would end without [onEnd]: "On air" for ever)
                error = e.message ?: e.toString()
            }
            val current = synchronized(lock) {
                runCatching { lastFrames = l.longFramePosition; l.stop() }
                runCatching { l.close() }
                (line === l).also { if (it) { line = null; isPlaying = false } }
            }
            if (current) onEnd(error)
        }
    }

    actual override fun stop() {
        stopRequested = true
        synchronized(lock) { line?.flush() }
    }
}

/** An input that records an output (the core's WASAPI loopback); "" = Windows' default output, followed. */
class Loopback(val output: String)

private const val NO_SOUND_NS = 2_000_000_000L

actual class Recorder actual constructor() : PcmSource {
    // the session running (a new object per start; null = stopped): an old thread sees
    // that it is no longer the current one and ends
    @Volatile private var session: Any? = null
    @Volatile private var level = -120.0
    actual override val levelDb: Double get() = level
    // the blocks go to a thread of their own (UI rework C1): this thread only reads
    @Volatile private var pump: ChunkPump? = null
    actual override val lostMs: Double get() = pump?.lostMs ?: 0.0
    @Volatile private var input = ""
    actual override val inUse: String get() = input

    /** The session [me] ends with [reason], once (the reader and the pump may both fail). */
    private fun fail(me: Any, reason: String, onError: (String) -> Unit) {
        val mine = synchronized(this) { if (session === me) { session = null; true } else false }
        if (mine) onError(reason)
    }

    private fun newPump(me: Any, onChunk: (ByteArray) -> Unit, onError: (String) -> Unit) =
        ChunkPump("recorder-work", onChunk, { fail(me, it, onError) }).also { pump = it }

    actual override fun start(source: Int, device: AudioDevice?, onChunk: (ByteArray) -> Unit, onError: (String) -> Unit) {
        val me = Any()
        session = me
        val pump = newPump(me, onChunk, onError)
        (device?.ref as? Loopback)?.let { startLoopback(it, me, pump, onError); return }
        // Java Sound opens exactly the mixer asked for (or the system's default input)
        input = device?.label ?: SYSTEM_DEFAULT
        // the line is opened on the thread: a busy or vanished device throws there, not
        // into the button's click
        thread(name = "recorder", isDaemon = true, priority = Thread.MAX_PRIORITY) {
            var line: javax.sound.sampled.TargetDataLine? = null
            try {
                val l = (device?.ref as? Mixer.Info)?.let { AudioSystem.getTargetDataLine(MONO, it) }
                    ?: AudioSystem.getTargetDataLine(MONO)
                line = l
                // 1 s, as on the phone: with the 100 ms of UI rework C1 the system dropped 25 ms
                // whenever this thread came late (run 59: 2.3 s in 14 min, 190-350 ms of 25 s
                // with a playback starting now and then; with 1 s none). C1 made it short because a
                // blocking read of a long line gives a quarter of it at once (the waterfall jumped
                // 4x a second): so only what is there already is read, every few ms.
                l.open(MONO, SAMPLE_RATE * 2)
                l.start()
                val block = ByteArray(recorderBlockBytes())     // mono 16-bit, recorderBlockMs long
                var last = System.nanoTime()
                while (session === me) {
                    var got = 0
                    while (got < block.size && session === me) {
                        // (whole samples of 2 bytes)
                        val there = minOf(l.available(), block.size - got) and 1.inv()
                        val n = if (there > 0) l.read(block, got, there) else 0
                        if (n > 0) { got += n; last = System.nanoTime(); continue }
                        // nothing for so long: the line stopped or went away (a USB device unplugged)
                        if (System.nanoTime() - last > NO_SOUND_NS) error("the input gives no sound (unplugged?)")
                        Thread.sleep(5)
                    }
                    if (got == block.size) {
                        level = peakDb(block)
                        pump.offer(block.copyOf())
                    }
                }
            } catch (e: Throwable) {
                fail(me, e.message ?: e.toString(), onError)
            } finally {
                pump.close()
                println("recorder (pc): " + pump.timing())   // the phone: adb logcat -s System.out
                runCatching { line?.stop() }
                runCatching { line?.close() }
            }
        }
    }

    /** The core collects the loopback sound; read it twice a block, hand it on in recorderBlockMs blocks. */
    private fun startLoopback(lb: Loopback, me: Any, pump: ChunkPump, onError: (String) -> Unit) {
        thread(name = "loopback-reader", isDaemon = true) {
            val block = recorderBlockBytes()
            var pending = ByteArray(0)
            val name = { out: String -> "Loopback: " + out.ifEmpty { "(no output now)" } }
            try {
                input = name(CorePc.loopbackStart(lb.output))    // (a core call: not on the UI thread)
                var asked = System.nanoTime()
                while (session === me) {
                    Thread.sleep(maxOf(5L, recorderBlockMs / 2L))
                    // the followed output may have changed: asked about once a second (cheap)
                    if (lb.output.isEmpty() && System.nanoTime() - asked > 1_000_000_000L) {
                        asked = System.nanoTime()
                        input = name(CorePc.loopbackCurrent())
                    }
                    pending += CorePc.loopbackRead()
                    while (pending.size >= block) {
                        val b = pending.copyOf(block)
                        pending = pending.copyOfRange(block, pending.size)
                        level = peakDb(b)
                        pump.offer(b)
                    }
                }
            } catch (e: Throwable) {
                fail(me, e.message ?: e.toString(), onError)
            } finally {
                pump.close()
                println("recorder (pc): " + pump.timing())   // the phone: adb logcat -s System.out
                // stopped, not replaced: a quick stop + start must not stop the new session
                if (session == null) runCatching { CorePc.loopbackStop() }
            }
        }
    }

    actual override fun stop() {
        session = null
    }
}

actual fun playbackMemoryCap(): Long = minOf(512L shl 20, Runtime.getRuntime().maxMemory() / 4)
