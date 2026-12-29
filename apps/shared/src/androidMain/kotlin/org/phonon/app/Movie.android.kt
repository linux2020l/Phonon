package org.phonon.app

import android.media.Image
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaExtractor
import android.media.MediaFormat
import java.io.File

actual fun openMovie(file: File): Movie = CodecMovie(file)

/** MediaExtractor -> MediaCodec, its pictures read as YUV and made small at once. */
private class CodecMovie(file: File) : Movie {
    private val source = MediaExtractor()
    private val codec: MediaCodec
    private val turn: Int                       // quarter turns clockwise to show it
    private val stored: Pair<Int, Int>
    override val seconds: Double
    override val width get() = if (turn % 2 == 1) stored.second else stored.first
    override val height get() = if (turn % 2 == 1) stored.first else stored.second
    private val info = MediaCodec.BufferInfo()
    private var fed = false                     // the whole file is in the decoder
    private var end = false
    private var now: ByteArray? = null
    private var ahead: Pair<Double, Int>? = null   // the next picture: its time and its buffer in the decoder

    init {
        var c: MediaCodec? = null
        try {
            source.setDataSource(file.path)
            val i = (0 until source.trackCount).firstOrNull { source.getTrackFormat(it).getString(MediaFormat.KEY_MIME)?.startsWith("video/") == true }
                ?: error("no video in this file")
            source.selectTrack(i)
            val f = source.getTrackFormat(i)
            stored = f.getInteger(MediaFormat.KEY_WIDTH) to f.getInteger(MediaFormat.KEY_HEIGHT)
            turn = (if (f.containsKey(MediaFormat.KEY_ROTATION)) f.getInteger(MediaFormat.KEY_ROTATION) else 0) / 90 % 4
            seconds = if (f.containsKey(MediaFormat.KEY_DURATION)) f.getLong(MediaFormat.KEY_DURATION) / 1e6 else 0.0
            f.setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatYUV420Flexible)
            c = MediaCodec.createDecoderByType(f.getString(MediaFormat.KEY_MIME)!!)
            c.configure(f, null, null, 0)
            c.start()
        } catch (e: Exception) {
            c?.release()
            source.release()
            throw e
        }
        codec = c
    }

    /** The next decoded picture stays in the decoder until it is asked for or passed. */
    private fun next(): Pair<Double, Int>? {
        var idle = 0
        while (!end) {
            if (!fed) {
                val i = codec.dequeueInputBuffer(0)
                if (i >= 0) {
                    val n = source.readSampleData(codec.getInputBuffer(i)!!, 0)
                    fed = n < 0
                    if (fed) codec.queueInputBuffer(i, 0, 0, 0, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
                    else { codec.queueInputBuffer(i, 0, n, source.sampleTime, 0); source.advance() }
                }
            }
            val o = codec.dequeueOutputBuffer(info, 10_000)
            if (o < 0) { if (++idle > 500) error("the decoder stopped"); continue }
            idle = 0
            end = info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0
            if (info.size > 0) return info.presentationTimeUs / 1e6 to o
            codec.releaseOutputBuffer(o, false)
        }
        return null
    }

    override fun frame(t: Double, w: Int, h: Int): ByteArray? {
        while (true) {
            val a = ahead ?: next()?.also { ahead = it } ?: return null
            if (now != null && a.first > t + 1e-3) return now
            ahead = null
            // (only the picture that will be shown is converted: the one after it is later than t)
            val b = next()
            ahead = b
            if (b == null || b.first > t + 1e-3) {
                now = codec.getOutputImage(a.second)?.use { smallRgb(it, w, h, turn) } ?: error("a picture in a form this app does not read")
            }
            codec.releaseOutputBuffer(a.second, false)
            if (b == null) return now
        }
    }

    override fun close() {
        runCatching { codec.stop() }
        codec.release()
        source.release()
    }
}

/** RGB of [w] x [h], [turn] quarter turns clockwise: every pixel the mean of up to 4 x 4 points of its area. [camera]: its own
 *  pictures are full-range BT.601 (JFIF), a file's BT.709 in the video range. */
internal fun smallRgb(p: Image, w: Int, h: Int, turn: Int, camera: Boolean = false): ByteArray {
    check(p.format == android.graphics.ImageFormat.YUV_420_888) { "HDR video: this app does not read it yet" }
    val r = p.cropRect
    val (sw, sh) = if (turn % 2 == 1) r.height() to r.width() else r.width() to r.height()
    val px = (sw / w).coerceIn(1, 4)
    val py = (sh / h).coerceIn(1, 4)
    val (yp, up, vp) = p.planes
    val (yb, ub, vb) = listOf(yp.buffer, up.buffer, vp.buffer)
    val out = ByteArray(w * h * 3)
    var o = 0
    for (y in 0 until h) for (x in 0 until w) {
        var a = 0; var b = 0; var c = 0
        for (j in 0 until py) for (i in 0 until px) {
            val s = ((x * px + i) * 2 + 1) * sw / (2 * w * px)
            val v = ((y * py + j) * 2 + 1) * sh / (2 * h * py)
            val col: Int; val row: Int
            when (turn) {
                0 -> { col = s; row = v }
                1 -> { col = v; row = r.height() - 1 - s }
                2 -> { col = r.width() - 1 - s; row = r.height() - 1 - v }
                else -> { col = r.width() - 1 - v; row = s }
            }
            val cx = r.left + col; val cy = r.top + row
            a += yb.get(cy * yp.rowStride + cx * yp.pixelStride).toInt() and 255
            b += ub.get(cy / 2 * up.rowStride + cx / 2 * up.pixelStride).toInt() and 255
            c += vb.get(cy / 2 * vp.rowStride + cx / 2 * vp.pixelStride).toInt() and 255
        }
        val n = px * py
        val l = if (camera) a.toFloat() / n else 1.164f * (a.toFloat() / n - 16)
        val u = b.toFloat() / n - 128
        val v = c.toFloat() / n - 128
        val rgb = if (camera) floatArrayOf(l + 1.402f * v, l - 0.344f * u - 0.714f * v, l + 1.772f * u)
                  else floatArrayOf(l + 1.793f * v, l - 0.213f * u - 0.533f * v, l + 2.112f * u)
        for (k in rgb) out[o++] = k.toInt().coerceIn(0, 255).toByte()
    }
    return out
}
