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

/** The camera while it films (Android: Camera2); one thread asks it. */
interface LiveCamera : AutoCloseable {
    /** The size of its picture as the device is held when it is opened. */
    val width: Int
    val height: Int
    /** The newest picture as RGB of [w] x [h] (the same one again if there is no newer); null: none yet. */
    fun frame(w: Int, h: Int): ByteArray?
    /** Why it films no more (another app took it); null: it films. */
    val error: String?
}

/** A video encoder of the device's own for the live camera (Android: the system's AV1); one thread asks it. */
interface LiveCoder : AutoCloseable {
    /** A frame, RGB, and its number; [out] gets the frames that are ready. */
    fun push(rgb: ByteArray, number: Int, out: (number: Int, key: Boolean, data: ByteArray) -> Unit)
}

/** Opens [file]; throws with words for the screen when this device cannot read it. */
expect fun openMovie(file: File): Movie

/** A small video without sound that a receiver shows while it arrives (the core's video.rs, DECISIONS E15). */
object MovieMaker {
    const val EXTENSION = ".ivf"
    /** The longest part of a video that is taken. */
    const val MAX_SECONDS = 60.0
    /** The video's part of the modem's rate: the start mark, the header and a little in reserve take the rest. */
    private const val SHARE = 0.88
    /** Less than this is no video any more: on a slower modem it plays with waits. */
    private const val LEAST = 8_000.0
    private val EXTENSIONS = setOf("mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "3gp")

    fun isMovie(name: String) = name.substringAfterLast('.', "").lowercase() in EXTENSIONS
    fun isMade(name: String) = name.endsWith(EXTENSION, ignoreCase = true)

    class Made(val ivf: ByteArray, val width: Int, val height: Int, val fps: Int, val seconds: Double, val cut: Boolean,
               /** the modem is slower than the video */ val slow: Boolean)

    /** The first frame of a video [file] or of a made one ([bytes]), at most [width] wide; null: it has none that can be read. */
    fun first(bytes: ByteArray, name: String, width: Int = 640): Pixels? =
        if (isMade(name)) VideoFrame.of(Core.bytesWith("video_first", arrayOf(bytes)))?.pixels
        else withFile(bytes, name) { f -> openMovie(f).use { m ->
            val w = minOf(width, m.width)
            val h = (m.height * w / m.width).coerceAtLeast(1)
            m.frame(0.0, w, h)?.let { rgbPixels(it, 0, w, h) }
        } }

    /** The systems read a video from a file only. One movie at a time (the PC's reader holds one). */
    @Synchronized
    fun <T> withFile(bytes: ByteArray, name: String, use: (File) -> T): T {
        val tmp = File(appDataDir(), "tmp/movie.${name.substringAfterLast('.').lowercase()}")
        try {
            tmp.parentFile.mkdirs()
            tmp.writeBytes(bytes)
            return use(tmp)
        } finally { tmp.delete() }
    }

    /** [file] made for [modem], to play as fast as it arrives; [look]: "usual", "sharp" (a larger picture, fewer frames) or
     *  "smooth" (more frames); [progress] 0..1 answers false to stop (then null). */
    fun make(file: File, modem: String, look: String = "usual", progress: (Double) -> Boolean): Made? = openMovie(file).use { m ->
        val carried = CoreModems.netRate(modem) * SHARE
        val rate = carried.coerceIn(LEAST, 160_000.0)
        val (w, h, fps) = CoreJson.decodeFromString<List<Int>>(Core.str("video_shape", m.width, m.height, rate, look))
        val length = if (m.seconds > 0) minOf(m.seconds, MAX_SECONDS) else MAX_SECONDS
        Core.str("video_begin", w, h, fps, rate.toInt())
        var n = 0
        while (n < MAX_SECONDS * fps) {
            if (!progress(n / fps / length)) return null
            Core.strWith("video_push", arrayOf(m.frame(n.toDouble() / fps, w, h) ?: break))
            n++
        }
        check(n > 0) { "no frames" }
        Made(Core.bytes("video_finish"), w, h, fps, n.toDouble() / fps, m.seconds > MAX_SECONDS, carried < LEAST)
    }
}
