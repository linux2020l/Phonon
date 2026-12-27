package org.phonon.app

import org.jetbrains.skia.Bitmap
import org.jetbrains.skia.Codec
import org.jetbrains.skia.ColorAlphaType
import org.jetbrains.skia.ColorType
import org.jetbrains.skia.Data
import org.jetbrains.skia.EncodedImageFormat
import org.jetbrains.skia.FilterMipmap
import org.jetbrains.skia.FilterMode
import org.jetbrains.skia.Image
import org.jetbrains.skia.MipmapMode
import org.jetbrains.skia.ImageInfo
import androidx.compose.ui.graphics.asSkiaBitmap
import androidx.compose.ui.graphics.toComposeImageBitmap

/**
 * File formats on the PC: Skia (bundled with Compose Desktop; its WebP is libwebp, as
 * Pillow's). Codec decodes the pixels as stored, without the EXIF rotation, which
 * Pictures.upright applies (the same path as on Android).
 */
actual object PlatformImages {
    // Skia's objects are native memory behind a small Java one: Java does not see their size and is in no hurry to
    // collect them, so each made here for a moment is closed at once (`use`).
    private fun codec(data: ByteArray): Codec? = try { Data.makeFromBytes(data).use { Codec.makeFromData(it) } } catch (e: Exception) { null }

    actual fun bounds(data: ByteArray): Pair<Int, Int>? = codec(data)?.use { it.width to it.height }

    actual fun decode(data: ByteArray, sample: Int): Pixels? {
        val c = codec(data) ?: return null
        return try {
            c.use {
                if (sample <= 1) Bitmap().use { bmp ->
                    bmp.allocPixels(ImageInfo(c.width, c.height, ColorType.BGRA_8888, ColorAlphaType.UNPREMUL))
                    c.readPixels(bmp)
                    fromBitmap(bmp)
                } else {
                    subsampled(c, sample).use(::fromBitmap)
                }
            }
        } catch (e: Exception) {
            null
        }
    }

    /**
     * 1/[s] of the size (ceil, as Android's inSampleSize) WITHOUT the full picture in the Java
     * heap. First the codec itself (a JPEG decodes at 1/2, 1/4, 1/8 by its DCT: fast and small);
     * a format or scale it cannot do is decoded full into NATIVE memory (not counted in the
     * heap: an 8000 x 6000 picture was +367 MB of Java arrays for a 480p preview) and scaled
     * down there by Skia; only the small result reaches the heap.
     */
    private fun subsampled(c: Codec, s: Int): Bitmap {
        val (w, h) = (c.width + s - 1) / s to (c.height + s - 1) / s
        val small = Bitmap().apply { allocPixels(ImageInfo(w, h, ColorType.BGRA_8888, ColorAlphaType.UNPREMUL)) }
        if (s in setOf(2, 4, 8)) {
            if (runCatching { c.readPixels(small) }.isSuccess) return small
        }
        val full = Bitmap().apply { allocPixels(ImageInfo(c.width, c.height, ColorType.BGRA_8888, ColorAlphaType.UNPREMUL)) }
        c.readPixels(full)
        // a mean of the box under each pixel (mipmaps do it for a power-of-2 step)
        val src = full.peekPixels() ?: throw IllegalStateException("no pixels")
        val dst = small.peekPixels() ?: throw IllegalStateException("no pixels")
        if (!src.scalePixels(dst, FilterMipmap(FilterMode.LINEAR, MipmapMode.NEAREST))) throw IllegalStateException("cannot scale")
        full.close()
        return small
    }

    // Skia's EncodedOrigin starts with UNUSED (ordinal 0), so TOP_LEFT's ordinal IS the EXIF
    // value 1 (ordinal + 1 mirrored every picture sent from the PC; found 2026-11-29)
    actual fun orientation(data: ByteArray): Int = codec(data)?.use { it.encodedOrigin.ordinal }?.takeIf { it in 1..8 } ?: 1

    actual fun webp(p: Pixels, quality: Int): ByteArray = encode(p, EncodedImageFormat.WEBP, quality)
    actual fun png(p: Pixels): ByteArray = encode(p, EncodedImageFormat.PNG, 100)

    /** Skia's codec refuses a cut-off file outright: no fallback on the PC (the zero-filled
     *  decode of Pictures.decodePartial is the normal path anyway). */
    actual fun decodeTruncated(prefix: ByteArray, sample: Int): Pixels? = null

    actual fun imageBitmap(p: Pixels): androidx.compose.ui.graphics.ImageBitmap =
        raster(p).use { it.toComposeImageBitmap() }

    actual fun release(b: androidx.compose.ui.graphics.ImageBitmap) = b.asSkiaBitmap().close()

    actual fun drawLabel(p: Pixels, text: String, corner: String, heightPx: Float): Pixels {
        val surface = org.jetbrains.skia.Surface.makeRasterN32Premul(p.width, p.height)
        val canvas = surface.canvas
        raster(p).use { canvas.drawImage(it, 0f, 0f) }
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
        return surface.use { s -> s.makeImageSnapshot().use { i -> Bitmap.makeFromImage(i).use(::fromBitmap) } }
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
        return raster(p).use { img -> img.encodeToData(fmt, quality)?.use { it.bytes } } ?: throw IllegalStateException("Skia cannot encode $fmt")
    }

    /** The bitmap as [Pixels], read in bands of rows: one ByteArray of the whole size beside the
     *  IntArray (3 x 4 bytes a pixel in all) was most of the heap peak of a big picture. */
    private fun fromBitmap(bmp: Bitmap): Pixels {
        val (w, h) = bmp.width to bmp.height
        val out = IntArray(w * h)
        val band = maxOf(1, (1 shl 20) / w)                      // ~4 MB of bytes at a time
        var y = 0
        while (y < h) {
            val rows = minOf(band, h - y)
            val bytes = bmp.readPixels(ImageInfo(w, rows, ColorType.BGRA_8888, ColorAlphaType.UNPREMUL), w * 4, 0, y)
                ?: throw IllegalStateException("cannot read pixels")
            val bb = java.nio.ByteBuffer.wrap(bytes).order(java.nio.ByteOrder.LITTLE_ENDIAN).asIntBuffer()
            bb.get(out, y * w, w * rows)                         // BGRA in memory = 0xAARRGGBB little endian
            y += rows
        }
        return Pixels(w, h, out)
    }
}
