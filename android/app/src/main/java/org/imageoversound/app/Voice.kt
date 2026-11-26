package org.imageoversound.app

import android.content.Context
import android.media.MediaPlayer
import android.media.MediaRecorder
import android.os.Build
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * Voice messages (python/imgsound/voice.py): recorded straight into an Ogg/Opus
 * file at 16 kHz mono, 6 kbit/s (~0.8 kB per second of speech) by Android's own
 * MediaRecorder (Ogg + Opus since Android 10), and sent as a file with the
 * voice flag. The receiver plays the saved .opus file with MediaPlayer.
 */
class VoiceRecorder(private val context: Context) {
    private var rec: MediaRecorder? = null
    private var started = 0L
    val file: File get() = File(context.cacheDir, "voice_message.opus")
    val recording get() = rec != null

    /** False (nothing started) below Android 10, where Ogg/Opus recording is missing. */
    fun start(): Boolean {
        if (Build.VERSION.SDK_INT < 29) return false
        stop()
        val r = if (Build.VERSION.SDK_INT >= 31) MediaRecorder(context)
                else @Suppress("DEPRECATION") MediaRecorder()
        r.setAudioSource(MediaRecorder.AudioSource.MIC)
        r.setOutputFormat(MediaRecorder.OutputFormat.OGG)
        r.setAudioEncoder(MediaRecorder.AudioEncoder.OPUS)
        r.setAudioSamplingRate(16000)
        r.setAudioChannels(1)
        r.setAudioEncodingBitRate(6000)       // the lowest Opus rate
        r.setOutputFile(file.path)
        r.prepare()
        r.start()
        rec = r
        started = System.currentTimeMillis()
        return true
    }

    /** Stops; returns the recorded seconds (0 if nothing was recording). */
    fun stop(): Double {
        val r = rec ?: return 0.0
        rec = null
        try { r.stop() } catch (_: RuntimeException) { }   // stopped right after start: no data
        r.release()
        return (System.currentTimeMillis() - started) / 1000.0
    }

    companion object {
        /** The name a voice message is sent under (the sender's clock). */
        fun newName(): String =
            SimpleDateFormat("'voice_'yyyyMMdd_HHmmss'.opus'", Locale.US).format(Date())
    }
}

/** Plays one audio file at a time (a voice message), on the normal media output. */
object VoicePlayer {
    private var mp: MediaPlayer? = null

    fun play(path: String) {
        stop()
        mp = MediaPlayer().apply {
            setAudioAttributes(android.media.AudioAttributes.Builder()
                .setUsage(android.media.AudioAttributes.USAGE_MEDIA)
                .setContentType(android.media.AudioAttributes.CONTENT_TYPE_SPEECH).build())
            setDataSource(path)
            setOnCompletionListener { stop() }
            prepare()
            start()
        }
    }

    fun play(context: Context, bytes: ByteArray) {
        val f = File(context.cacheDir, "voice_play.opus")
        f.writeBytes(bytes)
        play(f.path)
    }

    fun stop() {
        mp?.release()
        mp = null
    }
}
