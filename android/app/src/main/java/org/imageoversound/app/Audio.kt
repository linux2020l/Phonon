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
import java.io.File
import java.io.RandomAccessFile
import kotlin.concurrent.thread
import kotlin.math.abs
import kotlin.math.log10
import kotlin.math.max

const val SAMPLE_RATE = 48000

/** An audio device the user can pick (null = the system's choice). */
data class Device(val info: AudioDeviceInfo?, val label: String)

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

fun devices(context: Context, outputs: Boolean): List<Device> {
    val am = context.getSystemService(Context.AUDIO_SERVICE) as AudioManager
    val flag = if (outputs) AudioManager.GET_DEVICES_OUTPUTS else AudioManager.GET_DEVICES_INPUTS
    return listOf(Device(null, "System default")) + am.getDevices(flag).map {
        Device(it, "${typeName(it.type)}: ${it.productName}")
    }
}

/**
 * Microphone sources. UNPROCESSED is what the hardware tests used (no noise
 * suppression, no automatic gain): not every phone offers it.
 */
fun audioSources(context: Context): List<Pair<Int, String>> {
    val am = context.getSystemService(Context.AUDIO_SERVICE) as AudioManager
    val unprocessed = am.getProperty(AudioManager.PROPERTY_SUPPORT_AUDIO_SOURCE_UNPROCESSED) == "true"
    // Some phones (Samsung) do not report UNPROCESSED although recording with it
    // works: then it is still offered, after voice recognition.
    return buildList {
        if (unprocessed) add(MediaRecorder.AudioSource.UNPROCESSED to "unprocessed (best)")
        add(MediaRecorder.AudioSource.VOICE_RECOGNITION to "voice recognition")
        if (!unprocessed) add(MediaRecorder.AudioSource.UNPROCESSED to "unprocessed (not reported by this phone)")
        add(MediaRecorder.AudioSource.MIC to "microphone (with processing)")
    }
}

/**
 * Plays 16-bit stereo PCM (from Python's signal_pcm16) and tells how far it
 * got ([framesPlayed]) for the packet map.
 */
class Player {
    // The UI thread reads the position every 50 ms while the player thread may release
    // the track: an AudioTrack read after release() throws ("Unable to retrieve
    // AudioTrack pointer for getPosition()"). So both go through [lock].
    private val lock = Any()
    private var track: AudioTrack? = null
    private var lastFrames = 0L          // position of the last track, after its release
    @Volatile private var stopRequested = false
    @Volatile var playing = false
        private set

    val framesPlayed: Long
        get() = synchronized(lock) {
            val t = track ?: return lastFrames
            try { t.playbackHeadPosition.toLong() } catch (e: IllegalStateException) { lastFrames }
        }

    /** Frames per repeat in loop mode (signal + pause); 0 when not looping. */
    @Volatile var periodFrames = 0L
        private set

    /**
     * loop = beacon: play the signal again and again, with [loopGapS] of
     * silence in between, until [stop]. [framesPlayed] keeps growing; the
     * place in the signal is framesPlayed % periodFrames.
     */
    fun play(pcm: ByteArray, device: AudioDeviceInfo?, loop: Boolean = false,
             loopGapS: Double = 1.0, onEnd: () -> Unit) {
        stop()
        val format = AudioFormat.Builder().setSampleRate(SAMPLE_RATE)
            .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
            .setChannelMask(AudioFormat.CHANNEL_OUT_STEREO).build()
        val minBuf = AudioTrack.getMinBufferSize(SAMPLE_RATE, AudioFormat.CHANNEL_OUT_STEREO,
            AudioFormat.ENCODING_PCM_16BIT)
        val t = AudioTrack.Builder()
            .setAudioAttributes(AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
            .setAudioFormat(format)
            .setBufferSizeInBytes(max(minBuf, SAMPLE_RATE))   // ~0.25 s
            .setTransferMode(AudioTrack.MODE_STREAM).build()
        if (device != null) t.preferredDevice = device
        synchronized(lock) { track = t; lastFrames = 0L }
        stopRequested = false
        playing = true
        // One repeat = the signal + a pause (loop only); 4 bytes per stereo frame.
        val data = if (loop) pcm + ByteArray((loopGapS * SAMPLE_RATE).toInt() * 4) else pcm
        periodFrames = if (loop) data.size / 4L else 0L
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
            // (playbackHeadPosition is an Int that wraps after ~12 h at 48 kHz.)
            while (!stopRequested && t.playbackHeadPosition.toLong() < written) Thread.sleep(20)
            val current = synchronized(lock) {
                lastFrames = t.playbackHeadPosition.toLong()
                t.stop()
                t.release()
                // A newer play() may already have its own track: leave that one alone
                // (and do not tell the screen "finished" while it plays).
                (track === t).also { if (it) { track = null; playing = false } }
            }
            if (current) onEnd()
        }
    }

    fun stop() {
        stopRequested = true
    }
}

/**
 * Writes 48 kHz mono 16-bit PCM to a WAV file as it is heard, on the recorder's
 * side (not the decoder's): the file is complete as soon as the sound ends, even
 * when decoding on the phone runs behind real time. The header's two length
 * fields are rewritten after every block, so a file pulled (adb pull) while
 * listening, or left by a killed app, is a valid WAV up to its last block.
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

    private fun le32(v: Long) = byteArrayOf(v.toByte(), (v shr 8).toByte(),
        (v shr 16).toByte(), (v shr 24).toByte())
    private fun le16(v: Int) = byteArrayOf(v.toByte(), (v shr 8).toByte())

    /** The 44-byte canonical header: PCM, 1 channel, 16 bit, SAMPLE_RATE. */
    private fun header(data: Long): ByteArray =
        "RIFF".toByteArray() + le32(36 + data) + "WAVEfmt ".toByteArray() + le32(16) +
        le16(1) + le16(1) + le32(SAMPLE_RATE.toLong()) + le32(SAMPLE_RATE * 2L) +
        le16(2) + le16(16) + "data".toByteArray() + le32(data)
}

/**
 * Records 48 kHz mono 16-bit and hands every 100 ms block to [onChunk]
 * (on its own thread; keep that quick: put it in a queue).
 */
class Recorder {
    @Volatile private var running = false
    @Volatile var levelDb = -120.0
        private set

    @SuppressLint("MissingPermission")  // the screen asks for RECORD_AUDIO first
    fun start(source: Int, device: AudioDeviceInfo?, onChunk: (ByteArray) -> Unit) {
        stop()
        val minBuf = AudioRecord.getMinBufferSize(SAMPLE_RATE, AudioFormat.CHANNEL_IN_MONO,
            AudioFormat.ENCODING_PCM_16BIT)
        val rec = AudioRecord(source, SAMPLE_RATE, AudioFormat.CHANNEL_IN_MONO,
            AudioFormat.ENCODING_PCM_16BIT, max(minBuf, SAMPLE_RATE * 2))   // 1 s of slack
        if (device != null) rec.preferredDevice = device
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
                    levelDb = peakDb(block)
                    onChunk(block.copyOf())
                }
            }
            rec.stop()
            rec.release()
        }
    }

    fun stop() {
        running = false
    }

    private fun peakDb(b: ByteArray): Double {
        var peak = 0
        var i = 0
        while (i + 1 < b.size) {
            val s = (b[i].toInt() and 0xFF) or (b[i + 1].toInt() shl 8)   // little endian
            peak = max(peak, abs(s.toShort().toInt()))
            i += 2
        }
        return 20 * log10(max(peak, 1) / 32768.0)
    }
}
