package org.phonon.app

import java.io.File

/** A video file read frame by frame (the PC: Windows' own Media Foundation; Android: MediaCodec). One at a time, from one
 *  background thread. */
interface Movie : AutoCloseable {
    /** Its size as shown (a phone's upright video is stored lying). */
    val width: Int
    val height: Int
    val seconds: Double
    /** The frame shown at [t] seconds as RGB of [w] x [h]; [t] never goes back. null: the end. */
    fun frame(t: Double, w: Int, h: Int): ByteArray?
}

/** Opens [file]; throws with words for the screen when this device cannot read it. */
expect fun openMovie(file: File): Movie

/** A small video without sound that a receiver shows while it arrives (the core's video.rs, DECISIONS E15). */
object MovieMaker {
    const val EXTENSION = ".ivf"
    /** The longest part of a video that is taken. */
    const val MAX_SECONDS = 60.0
    /** The video's part of the modem's rate: the rest is the lead that playing starts with. */
    private const val SHARE = 0.7
    private val EXTENSIONS = setOf("mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "3gp")

    fun isMovie(name: String) = name.substringAfterLast('.', "").lowercase() in EXTENSIONS
    fun isMade(name: String) = name.endsWith(EXTENSION, ignoreCase = true)

    class Made(val ivf: ByteArray, val width: Int, val height: Int, val fps: Int, val seconds: Double, val cut: Boolean)

    /** [file] made for [modem]; [progress] 0..1 answers false to stop (then null). */
    fun make(file: File, modem: String, progress: (Double) -> Boolean): Made? = openMovie(file).use { m ->
        val rate = (CoreModems.netRate(modem) * SHARE).coerceIn(8_000.0, 160_000.0)
        val (w, h, fps) = CoreJson.decodeFromString<List<Int>>(Core.str("video_shape", m.width, m.height, rate))
        val length = if (m.seconds > 0) minOf(m.seconds, MAX_SECONDS) else MAX_SECONDS
        Core.str("video_begin", w, h, fps, rate.toInt())
        var n = 0
        while (n < MAX_SECONDS * fps) {
            if (!progress(n / fps / length)) return null
            Core.strWith("video_push", arrayOf(m.frame(n.toDouble() / fps, w, h) ?: break))
            n++
        }
        check(n > 0) { "no frames" }
        Made(Core.bytes("video_finish"), w, h, fps, n.toDouble() / fps, m.seconds > MAX_SECONDS)
    }
}
