package org.phonon.app

import org.jetbrains.skia.Bitmap
import org.jetbrains.skia.Codec
import org.jetbrains.skia.ColorAlphaType
import org.jetbrains.skia.ColorType
import org.jetbrains.skia.Data
import org.jetbrains.skia.EncodedImageFormat
import org.jetbrains.skia.Image
import org.jetbrains.skia.ImageInfo
import androidx.compose.ui.graphics.toComposeImageBitmap

/**
 * File formats on the PC: Skia (bundled with Compose Desktop; its WebP is libwebp, as
 * Pillow's). Codec decodes the pixels as stored, without the EXIF rotation, which
 * Pictures.upright applies (the same path as on Android).
 */
actual object PlatformImages {
    private fun codec(data: ByteArray): Codec? = try { Codec.makeFromData(Data.makeFromBytes(data)) } catch (e: Exception) { null }

    actual fun bounds(data: ByteArray): Pair<Int, Int>? = codec(data)?.let { it.width to it.height }

    actual fun decode(data: ByteArray, sample: Int): Pixels? {
        val c = codec(data) ?: return null
        return try {
            val info = ImageInfo(c.width, c.height, ColorType.BGRA_8888, ColorAlphaType.UNPREMUL)
            val bmp = Bitmap().apply { allocPixels(info) }
            c.readPixels(bmp)
            fromBitmap(bmp).let { if (sample > 1) shrink(it, sample) else it }
        } catch (e: Exception) {
            null
        }
    }

    /** 1/[s] of the size (ceil, as Android's inSampleSize), each pixel the mean of its s x s
     *  box. Skia's codec has no subsampled WebP decode; the PC has the memory for the full one. */
    private fun shrink(p: Pixels, s: Int): Pixels {
        val (w, h) = (p.width + s - 1) / s to (p.height + s - 1) / s
        val out = Pixels(w, h)
        for (y in 0 until h) for (x in 0 until w) {
            var r = 0; var g = 0; var b = 0; var n = 0
            for (yy in y * s until minOf(p.height, y * s + s)) for (xx in x * s until minOf(p.width, x * s + s)) {
                val c = p.argb[yy * p.width + xx]
                r += (c shr 16) and 255; g += (c shr 8) and 255; b += c and 255; n++
            }
            out.argb[y * w + x] = (0xFF shl 24) or ((r / n) shl 16) or ((g / n) shl 8) or (b / n)
        }
        return out
    }

    actual fun orientation(data: ByteArray): Int = codec(data)?.encodedOrigin?.ordinal?.plus(1) ?: 1

    actual fun webp(p: Pixels, quality: Int): ByteArray = encode(p, EncodedImageFormat.WEBP, quality)
    actual fun png(p: Pixels): ByteArray = encode(p, EncodedImageFormat.PNG, 100)

    /** Skia's codec refuses a cut-off file outright: no fallback on the PC (the zero-filled
     *  decode of Pictures.decodePartial is the normal path anyway). */
    actual fun decodeTruncated(prefix: ByteArray, sample: Int): Pixels? = null

    actual fun imageBitmap(p: Pixels): androidx.compose.ui.graphics.ImageBitmap =
        raster(p).toComposeImageBitmap()

    private fun raster(p: Pixels): Image {
        val bytes = ByteArray(p.argb.size * 4)
        p.argb.forEachIndexed { i, c ->       // BGRA in memory = 0xAARRGGBB little endian
            bytes[4 * i] = c.toByte(); bytes[4 * i + 1] = (c shr 8).toByte()
            bytes[4 * i + 2] = (c shr 16).toByte(); bytes[4 * i + 3] = (c ushr 24).toByte()
        }
        return Image.makeRaster(ImageInfo(p.width, p.height, ColorType.BGRA_8888, ColorAlphaType.UNPREMUL), bytes, p.width * 4)
    }

    private fun encode(p: Pixels, fmt: EncodedImageFormat, quality: Int): ByteArray {
        val img = raster(p)
        return img.encodeToData(fmt, quality)?.bytes ?: throw IllegalStateException("Skia cannot encode $fmt")
    }

    private fun fromBitmap(bmp: Bitmap): Pixels {
        val (w, h) = bmp.width to bmp.height
        val bytes = bmp.readPixels(ImageInfo(w, h, ColorType.BGRA_8888, ColorAlphaType.UNPREMUL), w * 4, 0, 0)
            ?: throw IllegalStateException("cannot read pixels")
        return Pixels(w, h, IntArray(w * h) { i ->
            (bytes[4 * i].toInt() and 255) or ((bytes[4 * i + 1].toInt() and 255) shl 8) or
                ((bytes[4 * i + 2].toInt() and 255) shl 16) or ((bytes[4 * i + 3].toInt() and 255) shl 24)
        })
    }
}
