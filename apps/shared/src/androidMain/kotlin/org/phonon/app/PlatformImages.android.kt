package org.phonon.app

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import androidx.compose.ui.graphics.asImageBitmap
import android.media.ExifInterface
import android.os.Build
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer

/** File formats on Android: BitmapFactory (pixels as stored, no EXIF rotation), ImageDecoder
 *  for a cut-off file, Bitmap.compress for WebP / PNG. */
actual object PlatformImages {
    actual fun bounds(data: ByteArray): Pair<Int, Int>? {
        val o = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(data, 0, data.size, o)
        return if (o.outWidth > 0) o.outWidth to o.outHeight else null
    }

    actual fun decode(data: ByteArray, sample: Int): Pixels? = try {
        val opts = BitmapFactory.Options().apply { inSampleSize = sample; inPreferredConfig = Bitmap.Config.ARGB_8888 }
        BitmapFactory.decodeByteArray(data, 0, data.size, opts)?.let(::pixels)
    } catch (e: Exception) {
        null
    }

    actual fun orientation(data: ByteArray): Int = try {
        ExifInterface(ByteArrayInputStream(data)).getAttributeInt(ExifInterface.TAG_ORIENTATION, 1)
    } catch (e: Exception) { 1 }

    actual fun webp(p: Pixels, quality: Int): ByteArray {
        @Suppress("DEPRECATION")
        val fmt = if (Build.VERSION.SDK_INT >= 30) Bitmap.CompressFormat.WEBP_LOSSY else Bitmap.CompressFormat.WEBP
        return ByteArrayOutputStream().also { val b = bitmap(p); b.compress(fmt, quality, it); b.recycle() }.toByteArray()
    }

    actual fun png(p: Pixels): ByteArray =
        ByteArrayOutputStream().also { val b = bitmap(p); b.compress(Bitmap.CompressFormat.PNG, 100, it); b.recycle() }.toByteArray()

    /** ImageDecoder (Android 9+) decodes what it can of an incomplete file and leaves the rest
     *  empty (transparent, or black on some phones: seen on the S23+). */
    actual fun decodeTruncated(prefix: ByteArray, sample: Int): Pixels? {
        if (Build.VERSION.SDK_INT < 28) return null
        return try {
            pixels(ImageDecoder.decodeBitmap(ImageDecoder.createSource(ByteBuffer.wrap(prefix))) { decoder, _, _ ->
                decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                if (sample > 1) decoder.setTargetSampleSize(sample)
                decoder.setOnPartialImageListener { true }
            })
        } catch (e: Exception) {
            null
        }
    }

    /** The pixels of a bitmap made for this call; the bitmap is freed at once (its native
     *  memory, ~130 MB for 8K, would otherwise wait for the GC beside the copy; C4b). */
    fun pixels(b: Bitmap): Pixels {
        val bmp = if (b.config == Bitmap.Config.ARGB_8888) b else b.copy(Bitmap.Config.ARGB_8888, false)
        val p = Pixels(bmp.width, bmp.height).also { bmp.getPixels(it.argb, 0, bmp.width, 0, 0, bmp.width, bmp.height) }
        if (bmp !== b) bmp.recycle()
        b.recycle()
        return p
    }

    fun bitmap(p: Pixels): Bitmap = Bitmap.createBitmap(p.argb, p.width, p.height, Bitmap.Config.ARGB_8888)

    actual fun imageBitmap(p: Pixels): androidx.compose.ui.graphics.ImageBitmap =
        bitmap(p).asImageBitmap()

    /** Nothing: Android's collector knows the size of a Bitmap, and one recycled while the last frame still holds it ends the app. */
    actual fun release(b: androidx.compose.ui.graphics.ImageBitmap) {}

    actual fun drawLabel(p: Pixels, text: String, corner: String, heightPx: Float): Pixels {
        val bmp = bitmap(p).copy(Bitmap.Config.ARGB_8888, true)
        val canvas = android.graphics.Canvas(bmp)
        val fill = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
            color = android.graphics.Color.WHITE
            textSize = heightPx
            typeface = android.graphics.Typeface.create(android.graphics.Typeface.MONOSPACE, android.graphics.Typeface.BOLD)
        }
        val outline = android.graphics.Paint(fill).apply {
            color = android.graphics.Color.BLACK
            style = android.graphics.Paint.Style.STROKE
            strokeWidth = heightPx * 0.16f
            strokeJoin = android.graphics.Paint.Join.ROUND
        }
        val fm = fill.fontMetrics
        val margin = heightPx * 0.4f
        val x = if (corner.endsWith("right")) bmp.width - margin - fill.measureText(text) else margin
        val y = if (corner.startsWith("top")) margin - fm.ascent else bmp.height - margin - fm.descent
        canvas.drawText(text, x, y, outline)    // the outline first, the letters over it
        canvas.drawText(text, x, y, fill)
        return pixels(bmp)
    }
}
