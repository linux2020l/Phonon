package org.imageoversound.app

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

/** The application context, set once by the Android shell (MainActivity) before any audio call. */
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

    private fun list(flag: Int) = listOf(AudioDevice(null, "System default")) +
        am.getDevices(flag).map { AudioDevice(it, "${typeName(it.type)}: ${it.productName}") }

    actual fun outputs() = list(AudioManager.GET_DEVICES_OUTPUTS)
    actual fun inputs() = list(AudioManager.GET_DEVICES_INPUTS)

    /** UNPROCESSED is what the hardware tests used (no noise suppression, no automatic gain):
     *  not every phone offers it. Some (Samsung) do not report it although recording with it
     *  works: then it is still offered, after voice recognition. */
    actual fun sources(): List<Pair<Int, String>> {
        val unprocessed = am.getProperty(AudioManager.PROPERTY_SUPPORT_AUDIO_SOURCE_UNPROCESSED) == "true"
        return buildList {
            if (unprocessed) add(MediaRecorder.AudioSource.UNPROCESSED to "unprocessed (best)")
            add(MediaRecorder.AudioSource.VOICE_RECOGNITION to "voice recognition")
            if (!unprocessed) add(MediaRecorder.AudioSource.UNPROCESSED to "unprocessed (not reported by this phone)")
            add(MediaRecorder.AudioSource.MIC to "microphone (with processing)")
        }
    }
}

actual class Player actual constructor() {
    // The UI thread reads the position every 50 ms while the player thread may release the
    // track: an AudioTrack read after release() throws. So both go through [lock].
    private val lock = Any()
    private var track: AudioTrack? = null
    private var lastFrames = 0L
    @Volatile private var stopRequested = false
    @Volatile private var isPlaying = false
    @Volatile private var period = 0L
    actual val playing: Boolean get() = isPlaying
    actual val periodFrames: Long get() = period

    actual val framesPlayed: Long
        get() = synchronized(lock) {
            val t = track ?: return lastFrames
            try { t.playbackHeadPosition.toLong() } catch (e: IllegalStateException) { lastFrames }
        }

    actual fun play(pcm: ByteArray, device: AudioDevice?, loop: Boolean, loopGapS: Double, onEnd: () -> Unit) {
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
        val data = if (loop) pcm + ByteArray((loopGapS * SAMPLE_RATE).toInt() * 4) else pcm
        period = if (loop) data.size / 4L else 0L
        thread(name = "player") {
            t.play()
            val chunk = SAMPLE_RATE / 10 * 4                  // 100 ms of stereo 16-bit
            var written = 0L
            do {
                var off = 0
                while (off < data.size && !stopRequested) {
                    val n = t.write(data, off, minOf(chunk, data.size - off))
                    if (n <= 0) break
                    off += n
                }
                written += off / 4
            } while (loop && !stopRequested)
            // Wait until the sound card has played what was written.
            while (!stopRequested && t.playbackHeadPosition.toLong() < written) Thread.sleep(20)
            val current = synchronized(lock) {
                lastFrames = t.playbackHeadPosition.toLong()
                t.stop(); t.release()
                // A newer play() may already have its own track: leave that one alone.
                (track === t).also { if (it) { track = null; isPlaying = false } }
            }
            if (current) onEnd()
        }
    }

    actual fun stop() {
        stopRequested = true
    }
}

actual class Recorder actual constructor() {
    @Volatile private var running = false
    @Volatile private var level = -120.0
    actual val levelDb: Double get() = level

    @SuppressLint("MissingPermission")  // the screen asks for RECORD_AUDIO first
    actual fun start(source: Int, device: AudioDevice?, onChunk: (ByteArray) -> Unit) {
        stop()
        val minBuf = AudioRecord.getMinBufferSize(SAMPLE_RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT)
        val rec = AudioRecord(source, SAMPLE_RATE, AudioFormat.CHANNEL_IN_MONO,
            AudioFormat.ENCODING_PCM_16BIT, max(minBuf, SAMPLE_RATE * 2))   // 1 s of slack
        (device?.ref as? AudioDeviceInfo)?.let { rec.preferredDevice = it }
        running = true
        thread(name = "recorder") {
            rec.startRecording()
            val block = ByteArray(SAMPLE_RATE / 10 * 2)               // 100 ms mono 16-bit
            while (running) {
                var got = 0
                while (got < block.size && running) {
                    val n = rec.read(block, got, block.size - got)
                    if (n <= 0) break
                    got += n
                }
                if (got == block.size) {
                    level = peakDb(block)
                    onChunk(block.copyOf())
                }
            }
            rec.stop(); rec.release()
        }
    }

    actual fun stop() {
        running = false
    }
}
