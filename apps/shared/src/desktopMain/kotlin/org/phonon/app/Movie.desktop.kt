package org.phonon.app

import java.io.File

actual fun openMovie(file: File): Movie = object : Movie {
    private val info: MovieInfo = CoreJson.decodeFromString(Core.str("movie_open", file.path))
    override val width = info.width
    override val height = info.height
    override val seconds = info.seconds
    override fun frame(t: Double, w: Int, h: Int) = Core.bytes("movie_frame", t, w, h).takeIf { it.isNotEmpty() }
    override fun close() { Core.str("movie_close") }
}

@kotlinx.serialization.Serializable
private class MovieInfo(val width: Int, val height: Int, val seconds: Double)

/** The PC's camera (the core's movie.rs). */
private class PcCamera(info: CameraInfo) : LiveCamera {
    override val width = info.width
    override val height = info.height
    @Volatile override var error: String? = null
        private set
    override fun frame(w: Int, h: Int): ByteArray? =
        runCatching { Core.bytes("camera_frame", w, h).takeIf { it.isNotEmpty() } }.getOrElse { error = org.phonon.ui.tr(it.message ?: "$it"); null }
    override fun close() { Core.str("camera_close") }
}

@kotlinx.serialization.Serializable
private class CameraInfo(val width: Int, val height: Int)

/** [photo]: at its largest size, not the live video's. [done]: the camera while it films, or why it does not (another thread). */
fun openPcCamera(photo: Boolean, done: (LiveCamera?, String) -> Unit) {
    kotlin.concurrent.thread(name = "camera-open", isDaemon = true) {
        runCatching { PcCamera(CoreJson.decodeFromString(Core.str("camera_open", photo))) }
            .fold({ done(it, "") }, { done(null, org.phonon.ui.tr(it.message ?: "$it")) })
    }
}
