package org.phonon.app

import android.annotation.SuppressLint
import android.content.Context
import android.media.AudioAttributes
import android.media.AudioDeviceInfo
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioRecord
import android.media.AudioTrack
import android.media.MediaRecorder
import kotlin.concurrent.thread
import kotlin.math.max

/** The application context, set once by the Android shell (NewUiActivity) before any audio call. */
object AppContext {
    lateinit var context: Context
}

private fun typeName(t: Int): String = when (t) {
    AudioDeviceInfo.TYPE_BUILTIN_SPEAKER -> "speaker"
    AudioDeviceInfo.TYPE_BUILTIN_EARPIECE -> "earpiece"
    AudioDeviceInfo.TYPE_BUILTIN_MIC -> "microphone"
    AudioDeviceInfo.TYPE_WIRED_HEADSET -> "headset"
    AudioDeviceInfo.TYPE_WIRED_HEADPHONES -> "headphones"
    AudioDeviceInfo.TYPE_USB_DEVICE, AudioDeviceInfo.TYPE_USB_HEADSET,
    AudioDeviceInfo.TYPE_USB_ACCESSORY -> "USB audio"
    AudioDeviceInfo.TYPE_BLUETOOTH_A2DP, AudioDeviceInfo.TYPE_BLUETOOTH_SCO -> "Bluetooth"
    else -> "type $t"
}

actual object AudioDevices {
    private val am get() = AppContext.context.getSystemService(Context.AUDIO_SERVICE) as AudioManager

    private fun list(flag: Int) = listOf(AudioDevice(null, SYSTEM_DEFAULT)) +
        am.getDevices(flag).map { AudioDevice(it, label(it)) }

    fun label(d: AudioDeviceInfo) = "${typeName(d.type)}: ${d.productName}"

    actual fun outputs() = list(AudioManager.GET_DEVICES_OUTPUTS)
    /** The media volume (the stream the transmissions play on, Player) at 0. */
    actual fun outputVolume(): String? = runCatching { "${am.getStreamVolume(AudioManager.STREAM_MUSIC)}/${am.getStreamMaxVolume(AudioManager.STREAM_MUSIC)}" }.getOrNull()
    actual fun outputSilent(): Boolean? = runCatching { am.getStreamVolume(AudioManager.STREAM_MUSIC) == 0 }.getOrNull()
    actual fun inputs() = list(AudioManager.GET_DEVICES_INPUTS)

    /** UNPROCESSED is what the hardware tests used (no noise suppression, no automatic gain)
     *  and it is the default (the first entry) on EVERY phone. Some (Samsung S23+) do not
     *  report it although recording with it works; voice recognition was the default there
     *  until 2026-12-02, and its processing cost dense QAM (4096QAM failed at the same SNR
     *  that passes with UNPROCESSED) and the ultra band (above the speech band). A phone
     *  without it records as DEFAULT instead: then voice recognition is the one to try. */
    actual fun sources(): List<Pair<Int, String>> {
        val unprocessed = am.getProperty(AudioManager.PROPERTY_SUPPORT_AUDIO_SOURCE_UNPROCESSED) == "true"
        return buildList {
            add(MediaRecorder.AudioSource.UNPROCESSED to
                if (unprocessed) "unprocessed (best)" else "unprocessed (best; not reported by this phone)")
            add(MediaRecorder.AudioSource.VOICE_RECOGNITION to "voice recognition")
            add(MediaRecorder.AudioSource.MIC to "microphone (with processing)")
        }
    }
}

actual class Player actual constructor() : PcmSink {
    // The UI thread reads the position every 50 ms while the player thread may release the
    // track: an AudioTrack read after release() throws. So both go through [lock].
    private val lock = Any()
    private var track: AudioTrack? = null
    private var lastFrames = 0L
    @Volatile private var stopRequested = false
    @Volatile private var isPlaying = false
    actual override val playing: Boolean get() = isPlaying

    actual override val framesPlayed: Long
        get() = synchronized(lock) {
            val t = track ?: return lastFrames
            try { t.playbackHeadPosition.toLong() } catch (e: IllegalStateException) { lastFrames }
        }

    actual override fun play(feed: PcmFeed, device: AudioDevice?, onEnd: (error: String?) -> Unit) {
        stop()
        val format = AudioFormat.Builder().setSampleRate(SAMPLE_RATE)
            .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
            .setChannelMask(AudioFormat.CHANNEL_OUT_STEREO).build()
        val minBuf = AudioTrack.getMinBufferSize(SAMPLE_RATE, AudioFormat.CHANNEL_OUT_STEREO, AudioFormat.ENCODING_PCM_16BIT)
        val t = AudioTrack.Builder()
            .setAudioAttributes(AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
            .setAudioFormat(format)
            .setBufferSizeInBytes(max(minBuf, SAMPLE_RATE))   // ~0.25 s
            .setTransferMode(AudioTrack.MODE_STREAM).build()
        (device?.ref as? AudioDeviceInfo)?.let { t.preferredDevice = it }
        synchronized(lock) { track = t; lastFrames = 0L }
        stopRequested = false
        isPlaying = true
        thread(name = "player") {
            var error: String? = null
            try {
                t.play()
                var written = 0L
                while (!stopRequested) {
                    val data = feed.next() ?: break
                    written += writeAll(data, { stopRequested }) { from, n -> t.write(data, from, n) } / 4
                }
                waitPlayed(t, written)
            } catch (e: Throwable) {
                // (left on this thread, it would close the app)
                error = e.message ?: e.toString()
            }
            val current = synchronized(lock) {
                runCatching { lastFrames = t.playbackHeadPosition.toLong(); t.stop() }
                t.release()
                // A newer play() may already have its own track: leave that one alone.
                (track === t).also { if (it) { track = null; isPlaying = false } }
            }
            if (current) onEnd(error)
        }
    }

    /** Until the sound card has played the [written] frames. One that stands still for 3 s is gone: not
     *  waited for for ever (the last few ms may never be counted: that is an ordinary end). */
    private fun waitPlayed(t: AudioTrack, written: Long) {
        var head = -1L
        var moved = System.nanoTime()
        while (!stopRequested) {
            val h = t.playbackHeadPosition.toLong()
            if (h >= written) return
            if (h != head) { head = h; moved = System.nanoTime() }
            else if (System.nanoTime() - moved > 3_000_000_000L) {
                if (written - h > SAMPLE_RATE / 10) throw java.io.IOException(outputGone())
                return
            }
            Thread.sleep(20)
        }
    }

    actual override fun stop() {
        stopRequested = true
    }
}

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
    @Volatile private var muted = false
    override val silenced: Boolean get() = muted

    /** The session [me] ends with [reason], once (the reader and the pump may both fail). */
    private fun fail(me: Any, reason: String, onError: (String) -> Unit) {
        val mine = synchronized(this) { if (session === me) { session = null; true } else false }
        if (mine) onError(reason)
    }

    private fun newPump(me: Any, onChunk: (ByteArray) -> Unit, onError: (String) -> Unit) =
        ChunkPump("recorder-work", onChunk, { fail(me, it, onError) }).also { pump = it }

    @SuppressLint("MissingPermission")  // the screen asks for RECORD_AUDIO first
    actual override fun start(source: Int, device: AudioDevice?, onChunk: (ByteArray) -> Unit, onError: (String) -> Unit) {
        val me = Any()
        session = me
        muted = false
        val pump = newPump(me, onChunk, onError)
        thread(name = "recorder") {
            var rec: AudioRecord? = null
            try {
                val minBuf = AudioRecord.getMinBufferSize(SAMPLE_RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT)
                if (minBuf <= 0) error("this input does not record 48 kHz mono")
                val r = AudioRecord(source, SAMPLE_RATE, AudioFormat.CHANNEL_IN_MONO,
                    AudioFormat.ENCODING_PCM_16BIT, max(minBuf, SAMPLE_RATE * 2))   // 1 s of slack
                rec = r
                if (r.state != AudioRecord.STATE_INITIALIZED) error("the microphone cannot be opened (another app uses it?)")
                (device?.ref as? AudioDeviceInfo)?.let { r.preferredDevice = it }
                r.startRecording()
                if (r.recordingState != AudioRecord.RECORDSTATE_RECORDING) error("the microphone did not start (another app uses it?)")
                val block = ByteArray(recorderBlockBytes())               // mono 16-bit, recorderBlockMs long
                var empty = 0
                // preferredDevice is only a wish: the input Android really routes to is shown
                // (it may be known only after the first reads, so asked again once a second), and
                // whether the sound is only silence: Android 10+ gives that, with no error, to the app
                // a call or another app takes the microphone from
                val routed = {
                    input = r.routedDevice?.let { AudioDevices.label(it) } ?: device?.label ?: SYSTEM_DEFAULT
                    if (session === me) muted = android.os.Build.VERSION.SDK_INT >= 29 && r.activeRecordingConfiguration?.isClientSilenced == true
                }
                routed()
                var asked = System.nanoTime()
                while (session === me) {
                    if (System.nanoTime() - asked > 1_000_000_000L) { asked = System.nanoTime(); routed() }
                    var got = 0
                    while (got < block.size && session === me) {
                        val n = r.read(block, got, block.size - got)
                        // < 0: an error code, and it stays so (ERROR_DEAD_OBJECT when a call or
                        // another app takes the input, or the device is unplugged)
                        if (n < 0) error("the microphone stopped (code $n): a call, another app, or the device unplugged")
                        if (n == 0) {
                            // a blocking read gives 0 only when something is wrong: 1 s of it = lost
                            if (++empty > 100) error("the microphone gives no sound")
                            Thread.sleep(10)
                        } else empty = 0
                        got += n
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
                println("recorder (android): " + pump.timing())   // the phone: adb logcat -s System.out
                runCatching { rec?.stop() }
                runCatching { rec?.release() }
            }
        }
    }

    actual override fun stop() {
        session = null
    }
}

actual fun playbackMemoryCap(): Long {
    val am = AppContext.context.getSystemService(Context.ACTIVITY_SERVICE) as android.app.ActivityManager
    return am.memoryClass.toLong() * (1L shl 20) / 4
}
