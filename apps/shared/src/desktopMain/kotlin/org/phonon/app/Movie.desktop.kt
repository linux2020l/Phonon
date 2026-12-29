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
