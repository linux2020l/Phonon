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
        return ByteArrayOutputStream().also { bitmap(p).compress(fmt, quality, it) }.toByteArray()
    }

    actual fun png(p: Pixels): ByteArray =
        ByteArrayOutputStream().also { bitmap(p).compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()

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

    fun pixels(b: Bitmap): Pixels {
        val bmp = if (b.config == Bitmap.Config.ARGB_8888) b else b.copy(Bitmap.Config.ARGB_8888, false)
        return Pixels(bmp.width, bmp.height).also { bmp.getPixels(it.argb, 0, bmp.width, 0, 0, bmp.width, bmp.height) }
    }

    fun bitmap(p: Pixels): Bitmap = Bitmap.createBitmap(p.argb, p.width, p.height, Bitmap.Config.ARGB_8888)

    actual fun imageBitmap(p: Pixels): androidx.compose.ui.graphics.ImageBitmap =
        bitmap(p).asImageBitmap()
}
