package org.phonon.app

import android.media.Image
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Build

/**
 * The system's own AV1 encoder (Android 14 has one in software: 3 ms a frame of 192x112, and it holds 10 kbit/s; DESIGN E106).
 * Every receiver has the decoder already. The colours are the core's: BT.601, full range.
 */
class PhoneAv1 private constructor(private val codec: MediaCodec, private val w: Int, private val h: Int, private val fps: Int) : LiveCoder {
    private val info = MediaCodec.BufferInfo()
    /** The last frame's number, counted on past 65535: the encoder's time must not go back. */
    private var count = 0L

    override fun push(rgb: ByteArray, number: Int, out: (number: Int, key: Boolean, data: ByteArray) -> Unit) {
        val i = codec.dequeueInputBuffer(WAIT_US)
        if (i < 0) error("no place for a frame")
        fill(codec.getInputImage(i) ?: error("no picture to fill"), rgb)
        // (the time is the frame's number: it comes back with the frame, though frames were left out)
        count += (number - count) and 0xFFFF
        codec.queueInputBuffer(i, 0, w * h * 3 / 2, count * 1_000_000L / fps, 0)
        // it is ready a few ms later: waited for a little, else it goes with the next one
        var wait = WAIT_US
        while (true) {
            val o = codec.dequeueOutputBuffer(info, wait)
            if (o == MediaCodec.INFO_TRY_AGAIN_LATER) return
            if (o < 0) continue
            // (what is needed of the settings stands in every key frame too)
            val frame = info.size > 0 && info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0
            val data = ByteArray(if (frame) info.size else 0)
            if (frame) codec.getOutputBuffer(o)?.run { position(info.offset); get(data) }
            codec.releaseOutputBuffer(o, false)
            if (!frame) continue
            out((Math.round(info.presentationTimeUs * fps / 1e6) and 0xFFFF).toInt(), info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0, data)
            wait = 0
        }
    }

    private fun fill(m: Image, rgb: ByteArray) {
        val (y, u, v) = m.planes
        fun c(i: Int) = rgb[i].toInt() and 255
        for (r in 0 until h) for (x in 0 until w) {
            val i = 3 * (r * w + x)
            y.buffer.put(r * y.rowStride + x * y.pixelStride, ((19595 * c(i) + 38470 * c(i + 1) + 7471 * c(i + 2) + 32768) shr 16).toByte())
        }
        for (r in 0 until h / 2) for (x in 0 until w / 2) {
            val i = 3 * (2 * r * w + 2 * x)
            var red = 0; var green = 0; var blue = 0
            for (k in intArrayOf(i, i + 3, i + 3 * w, i + 3 * w + 3)) { red += c(k); green += c(k + 1); blue += c(k + 2) }
            val cb = (-11059 * red - 21709 * green + 32768 * blue) / 4
            val cr = (32768 * red - 27439 * green - 5329 * blue) / 4
            u.buffer.put(r * u.rowStride + x * u.pixelStride, (((cb + 32768) shr 16) + 128).coerceIn(0, 255).toByte())
            v.buffer.put(r * v.rowStride + x * v.pixelStride, (((cr + 32768) shr 16) + 128).coerceIn(0, 255).toByte())
        }
    }

    override fun close() { runCatching { codec.stop() }; codec.release() }

    companion object {
        private const val WAIT_US = 40_000L
        private const val AV1 = "video/av01"

        /** null: this phone has none for such a picture that holds a rate. */
        fun open(s: LiveShape): PhoneAv1? {
            if (Build.VERSION.SDK_INT < 29) return null
            // (the system's own one first: it is the one that was measured)
            val all = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.filter { it.isEncoder && AV1 in it.supportedTypes }
                .sortedBy { !it.name.startsWith("c2.android.") }
            for (c in all) {
                val can = c.getCapabilitiesForType(AV1)
                val steady = MediaCodecInfo.EncoderCapabilities.BITRATE_MODE_CBR
                if (can.videoCapabilities?.isSizeSupported(s.width, s.height) != true || can.encoderCapabilities?.isBitrateModeSupported(steady) != true) continue
                val f = MediaFormat.createVideoFormat(AV1, s.width, s.height).apply {
                    setInteger(MediaFormat.KEY_BIT_RATE, s.coderRate)
                    setInteger(MediaFormat.KEY_BITRATE_MODE, steady)
                    setInteger(MediaFormat.KEY_FRAME_RATE, s.fps)
                    setFloat(MediaFormat.KEY_I_FRAME_INTERVAL, s.keyFrames / s.fps.toFloat())
                    setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatYUV420Flexible)
                    setInteger(MediaFormat.KEY_COLOR_RANGE, MediaFormat.COLOR_RANGE_FULL)
                    setInteger(MediaFormat.KEY_COLOR_STANDARD, MediaFormat.COLOR_STANDARD_BT601_PAL)
                    setInteger(MediaFormat.KEY_LATENCY, 1)
                    setInteger(MediaFormat.KEY_PRIORITY, 0)
                    setInteger(MediaFormat.KEY_MAX_B_FRAMES, 0)
                }
                val codec = MediaCodec.createByCodecName(c.name)
                runCatching { codec.configure(f, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE); codec.start() }
                    .onSuccess { AppLog.event("camera: ${c.name}, ${s.coderRate} bit/s"); return PhoneAv1(codec, s.width, s.height, s.fps) }
                    .onFailure { AppLog.event("camera: ${c.name}: ${it.message ?: it}"); codec.release() }
            }
            return null
        }
    }
}
