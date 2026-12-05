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

    // Skia's EncodedOrigin starts with UNUSED (ordinal 0), so TOP_LEFT's ordinal IS the EXIF
    // value 1 (ordinal + 1 mirrored every picture sent from the PC; found 2026-11-29)
    actual fun orientation(data: ByteArray): Int = codec(data)?.encodedOrigin?.ordinal?.takeIf { it in 1..8 } ?: 1

    actual fun webp(p: Pixels, quality: Int): ByteArray = encode(p, EncodedImageFormat.WEBP, quality)
    actual fun png(p: Pixels): ByteArray = encode(p, EncodedImageFormat.PNG, 100)

    /** Skia's codec refuses a cut-off file outright: no fallback on the PC (the zero-filled
     *  decode of Pictures.decodePartial is the normal path anyway). */
    actual fun decodeTruncated(prefix: ByteArray, sample: Int): Pixels? = null

    /** EXPERIMENT: Skia stops at the error ("Invalid input") with the rows before it drawn. */
    actual fun decodeLenient(data: ByteArray, sample: Int): Pixels? {
        val c = codec(data) ?: return null
        return try {
            val info = ImageInfo(c.width, c.height, ColorType.BGRA_8888, ColorAlphaType.UNPREMUL)
            val bmp = Bitmap().apply { allocPixels(info); erase(0) }
            runCatching { c.readPixels(bmp) }               // an error: what it drew stays
            val p = fromBitmap(bmp)
            if (sample == 1) return p
            // shrink makes every pixel opaque: the undrawn rows made transparent again after it
            val n = (0 until p.height).firstOrNull { y -> (0 until p.width).all { x -> (p.argb[y * p.width + x] ushr 24) == 0 } } ?: p.height
            shrink(p, sample).also { q -> for (y in n / sample until q.height) for (x in 0 until q.width) q.argb[y * q.width + x] = 0 }
        } catch (e: Exception) {
            null
        }
    }

    actual fun imageBitmap(p: Pixels): androidx.compose.ui.graphics.ImageBitmap =
        raster(p).toComposeImageBitmap()

    actual fun drawLabel(p: Pixels, text: String, corner: String, heightPx: Float): Pixels {
        val surface = org.jetbrains.skia.Surface.makeRasterN32Premul(p.width, p.height)
        val canvas = surface.canvas
        canvas.drawImage(raster(p), 0f, 0f)
        val mgr = org.jetbrains.skia.FontMgr.default
        val face = mgr.matchFamilyStyle("Consolas", org.jetbrains.skia.FontStyle.BOLD)
            ?: mgr.matchFamilyStyle("DejaVu Sans Mono", org.jetbrains.skia.FontStyle.BOLD)
            ?: mgr.matchFamilyStyle(null, org.jetbrains.skia.FontStyle.BOLD)
        val font = org.jetbrains.skia.Font(face, heightPx)
        val line = org.jetbrains.skia.TextLine.make(text, font)
        val margin = heightPx * 0.4f
        val x = if (corner.endsWith("right")) p.width - margin - line.width else margin
        val y = if (corner.startsWith("top")) margin - font.metrics.ascent else p.height - margin - font.metrics.descent
        val outline = org.jetbrains.skia.Paint().apply {
            color = 0xFF000000.toInt(); isAntiAlias = true
            mode = org.jetbrains.skia.PaintMode.STROKE
            strokeWidth = heightPx * 0.16f
            strokeJoin = org.jetbrains.skia.PaintStrokeJoin.ROUND
        }
        val fill = org.jetbrains.skia.Paint().apply { color = 0xFFFFFFFF.toInt(); isAntiAlias = true }
        canvas.drawTextLine(line, x, y, outline)
        canvas.drawTextLine(line, x, y, fill)
        return fromBitmap(Bitmap.makeFromImage(surface.makeImageSnapshot()))
    }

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
