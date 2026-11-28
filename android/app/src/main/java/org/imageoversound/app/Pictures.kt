package org.imageoversound.app

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.ColorMatrix
import android.graphics.ColorMatrixColorFilter
import android.graphics.ImageDecoder
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Rect
import android.media.ExifInterface
import android.os.Build
import android.util.Base64
import android.util.Log
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer

/**
 * The pixels of a picture, done with Android's own image code: decoding a photo (EXIF
 * rotation), scaling it to the sent size, grey, WebP, and composing the received parts.
 * The numbers (sent size, tile borders, preview size, object order) come from the core
 * ("picture_plan"), so both ends agree on them; how a pixel is scaled or compressed is the
 * sender's business (the format is standard WebP).
 *
 * This replaces Pillow in the former Python bridge (image_codec.encode_layers / compose).
 */
object Pictures {
    private const val TAG = "Pictures"
    const val LAYOUT_PREVIEW = 2
    private const val LAYOUT_RAW = 0
    private const val LAYOUT_FILE = 3

    fun decode(data: ByteArray): Bitmap? =
        try { BitmapFactory.decodeByteArray(data, 0, data.size) } catch (e: Exception) { null }

    fun png(b: Bitmap): ByteArray = ByteArrayOutputStream().also { b.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()

    fun webp(b: Bitmap, quality: Int): ByteArray {
        @Suppress("DEPRECATION")
        val fmt = if (Build.VERSION.SDK_INT >= 30) Bitmap.CompressFormat.WEBP_LOSSY else Bitmap.CompressFormat.WEBP
        return ByteArrayOutputStream().also { b.compress(fmt, quality, it) }.toByteArray()
    }

    /** EXIF orientation (1..8) of a photo; 1 if none. */
    private fun orientation(bytes: ByteArray): Int = try {
        ExifInterface(ByteArrayInputStream(bytes)).getAttributeInt(ExifInterface.TAG_ORIENTATION, 1)
    } catch (e: Exception) { 1 }

    /** The picture upright (what PIL's exif_transpose does). */
    private fun upright(b: Bitmap, o: Int): Bitmap {
        if (o <= 1 || o > 8) return b
        val m = Matrix()
        when (o) {
            2 -> m.setScale(-1f, 1f)
            3 -> m.setRotate(180f)
            4 -> m.setScale(1f, -1f)
            5 -> { m.setRotate(90f); m.postScale(-1f, 1f) }
            6 -> m.setRotate(90f)
            7 -> { m.setRotate(-90f); m.postScale(-1f, 1f) }
            8 -> m.setRotate(-90f)
        }
        return Bitmap.createBitmap(b, 0, 0, b.width, b.height, m, true)
    }

    /** Shrink to exactly w x h: halving (each a 2x2 average, no aliasing) while the
     *  picture is at least twice as large, then one bilinear step. */
    fun scale(src: Bitmap, w: Int, h: Int): Bitmap {
        var b = src
        while (b.width >= 2 * w && b.height >= 2 * h) b = Bitmap.createScaledBitmap(b, b.width / 2, b.height / 2, true)
        return if (b.width == w && b.height == h) b else Bitmap.createScaledBitmap(b, w, h, true)
    }

    /** Luma only, ITU-R 601 weights (Pillow's convert("L")). */
    private fun grey(src: Bitmap): Bitmap {
        val out = Bitmap.createBitmap(src.width, src.height, Bitmap.Config.ARGB_8888)
        val l = floatArrayOf(0.299f, 0.587f, 0.114f, 0f, 0f)
        val cm = ColorMatrix(l + l + l + floatArrayOf(0f, 0f, 0f, 1f, 0f))
        Canvas(out).drawBitmap(src, 0f, 0f, Paint().apply { colorFilter = ColorMatrixColorFilter(cm) })
        return out
    }

    private fun rgbBytes(b: Bitmap): ByteArray {
        val px = IntArray(b.width * b.height)
        b.getPixels(px, 0, b.width, 0, 0, b.width, b.height)
        val out = ByteArray(px.size * 3)
        px.forEachIndexed { i, c ->
            out[3 * i] = (c shr 16).toByte(); out[3 * i + 1] = (c shr 8).toByte(); out[3 * i + 2] = c.toByte()
        }
        return out
    }

    /** Decode a photo upright, subsampled by a power of 2 while still at least twice [w] x [h]. */
    private fun load(bytes: ByteArray, o: Int, origW: Int, origH: Int, w: Int, h: Int): Bitmap {
        var sample = 1
        while (origW / (2 * sample) >= 2 * w && origH / (2 * sample) >= 2 * h) sample *= 2
        val opts = BitmapFactory.Options().apply { inSampleSize = sample; inPreferredConfig = Bitmap.Config.ARGB_8888 }
        val b = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts) ?: throw IllegalArgumentException("cannot decode this image")
        return upright(b, o)
    }

    /**
     * Encode the picture to send (kept by the core for "build") and describe it: JSON
     * {"orig", "sent", "bytes", "parts", "preview" (base64 PNG: what a receiver sees)},
     * analog: with "size_text" (android_bridge.encode_picture).
     */
    fun encodePicture(bytes: ByteArray, mode: String, cols: Int, rows: Int, maxW: Int, maxH: Int,
                      quality: Int, grey: Boolean, modem: String): String {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        if (bounds.outWidth <= 0) throw IllegalArgumentException("cannot decode this image")
        val o = orientation(bytes)
        val turned = o in 5..8
        val (ow, oh) = if (turned) bounds.outHeight to bounds.outWidth else bounds.outWidth to bounds.outHeight
        val analog = modem.endsWith("-analog")
        val plan = JSONObject(Core.str("picture_plan", ow, oh, if (analog) "whole" else mode, cols, rows, maxW, maxH))
        val sent = plan.getJSONArray("sent")
        val (w, h) = sent.getInt(0) to sent.getInt(1)
        val scaled = scale(load(bytes, o, ow, oh, w, h), w, h)
        if (analog) {
            val info = JSONObject(Core.strWith("set_analog", arrayOf(rgbBytes(scaled)), w, h, grey, quality))
            return info.put("orig", JSONArray(listOf(ow, oh))).toString()
        }
        val pic = if (grey) grey(scaled) else scaled
        val layout = plan.getJSONObject("layout")
        val boxes = layout.getJSONArray("boxes")
        val tiles = (0 until boxes.length()).map { i ->
            val bx = boxes.getJSONArray(i)
            val (l, t) = bx.getInt(0) to bx.getInt(1)
            webp(Bitmap.createBitmap(pic, l, t, bx.getInt(2) - l, bx.getInt(3) - t), quality)
        }
        val objects = if (layout.getInt("mode") == LAYOUT_PREVIEW) {
            val ps = layout.getJSONArray("preview")
            listOf(webp(scale(pic, ps.getInt(0), ps.getInt(1)), plan.getInt("preview_quality"))) + tiles
        } else tiles
        val whole = if (mode == "whole") objects[0] else webp(pic, quality)
        val info = JSONObject(Core.strWith("set_picture", (objects + whole).toTypedArray(),
            layout.getInt("mode"), w, h, layout.getInt("cols"), layout.getInt("rows")))
        val composed = compose(layout, objects.withIndex().associate { it.index to it.value }, emptyMap())
        return JSONObject().put("orig", JSONArray(listOf(ow, oh))).put("sent", sent)
            .put("bytes", info.getInt("bytes")).put("parts", info.getJSONArray("parts"))
            .put("preview", composed?.let { Base64.encodeToString(png(it), Base64.NO_WRAP) } ?: "").toString()
    }

    /** The receiver's "parts" JSON (layout, objects, partly received parts) -> picture. */
    fun composeParts(parts: JSONObject): Bitmap? {
        val layout = parts.optJSONObject("layout") ?: return null
        val objs = parts.getJSONObject("objects")
        val objects = objs.keys().asSequence().associate { it.toInt() to Base64.decode(objs.getString(it), Base64.DEFAULT) }
        val part = parts.getJSONObject("partial")
        val partial = part.keys().asSequence().associate {
            val p = part.getJSONArray(it)
            it.toInt() to (Base64.decode(p.getString(0), Base64.DEFAULT) to p.getInt(1))
        }
        if (objects.isEmpty() && partial.isEmpty()) return null
        return compose(layout, objects, partial)
    }

    /**
     * The best picture from the parts that arrived (image_codec.compose): background the
     * preview scaled up (hybrid) or mid grey; on top every tile that decodes; a part that
     * arrived only partly shows its exact top rows (below them the preview, or the
     * decoder's guess dimmed toward grey). null = nothing to show.
     */
    fun compose(layout: JSONObject, objects: Map<Int, ByteArray>, partial: Map<Int, Pair<ByteArray, Int>>): Bitmap? {
        val mode = layout.getInt("mode")
        if (mode == LAYOUT_RAW || mode == LAYOUT_FILE) return null
        val (w, h) = layout.getInt("width") to layout.getInt("height")
        if (w <= 0 || h <= 0) return null
        val canvasBmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(canvasBmp)
        canvas.drawColor(android.graphics.Color.rgb(128, 128, 128))
        val filter = Paint(Paint.FILTER_BITMAP_FLAG)
        var hasPreview = false
        if (mode == LAYOUT_PREVIEW) objects[0]?.let(::decode)?.let {
            canvas.drawBitmap(it, null, Rect(0, 0, w, h), filter)
            hasPreview = true
        }
        val first = layout.getInt("first_tile")
        val boxes = layout.getJSONArray("boxes")
        var covered = 0L
        for (t in 0 until boxes.length()) {
            val bx = boxes.getJSONArray(t)
            val (l, top, r, b) = listOf(bx.getInt(0), bx.getInt(1), bx.getInt(2), bx.getInt(3))
            val obj = first + t
            val tile = objects[obj]?.let(::decode)
            if (tile != null) {
                canvas.drawBitmap(tile, l.toFloat(), top.toFloat(), null)
                covered += (r - l).toLong() * (b - top)
                continue
            }
            val p = partial[obj] ?: continue
            val (img, rows) = decodePartial(p.first, p.second) ?: continue
            if (!hasPreview && rows < img.height) {          // the guess below, dimmed toward grey
                canvas.drawBitmap(img, l.toFloat(), top.toFloat(), Paint().apply { alpha = 102 })   // 40 % over grey
            }
            canvas.drawBitmap(img, Rect(0, 0, img.width, rows), Rect(l, top, l + img.width, top + rows), null)
            covered += (r - l).toLong() * rows
        }
        return if (covered == 0L && !hasPreview) null else canvasBmp
    }

    /**
     * A part from the first bytes of its WebP only (a transmission cut off), as
     * image_codec.decode_partial on the PC: the missing end is filled with zeros up to the
     * file's length (in every packet), so the decoder draws the WHOLE frame. VP8 keeps the
     * prediction modes of every macroblock in its first partition, at the start of the file,
     * so the rows below the received data are the decoder's prediction: a rough picture of
     * the scene, not noise (compose shows it dimmed). Which rows are exact: decode again with
     * other fillers (a random byte every 4th, then 16th byte); from the first row that
     * differs on the filler decides; minus one macroblock row of margin.
     * Returns (picture, exact rows), or null.
     */
    fun decodePartial(prefix: ByteArray, total: Int): Pair<Bitmap, Int>? {
        if (prefix.isEmpty() || prefix.size >= total || Build.VERSION.SDK_INT < 28) return null
        val missing = total - prefix.size
        val base = decodeWhole(prefix + ByteArray(missing)) ?: return decodeTruncated(prefix, total)
        val (w, h) = base.width to base.height
        val a = IntArray(w * h).also { base.getPixels(it, 0, w, 0, 0, w, h) }
        val rnd = java.util.Random(0x1A5)
        val others = mutableListOf<IntArray>()
        for (step in intArrayOf(4, 16)) {
            for (attempt in 0 until 4) {
                if (others.size == 2) break
                val tail = ByteArray(missing)
                for (i in 0 until missing step step) tail[i] = (1 + rnd.nextInt(255)).toByte()
                val b = decodeWhole(prefix + tail) ?: continue
                if (b.width == w && b.height == h) others.add(IntArray(w * h).also { b.getPixels(it, 0, w, 0, 0, w, h) })
            }
        }
        if (others.isEmpty()) return decodeTruncated(prefix, total)
        var rows = h
        for (b in others) {
            for (y in 0 until rows) {
                var same = true
                for (x in 0 until w) if (a[y * w + x] != b[y * w + x]) { same = false; break }
                if (!same) { rows = y; break }
            }
        }
        if (rows < h) rows = maxOf(0, rows - PARTIAL_MARGIN_ROWS)
        Log.i(TAG, "decodePartial: ${prefix.size}/$total B -> $rows/$h exact rows (+ prediction)")
        return if (rows > 0) base to rows else null
    }

    private const val PARTIAL_MARGIN_ROWS = 16     // image_codec.PARTIAL_MARGIN_ROWS

    /** A WebP decoded in full (software bitmap), or null if the decoder refuses it. */
    private fun decodeWhole(bytes: ByteArray): Bitmap? = try {
        ImageDecoder.decodeBitmap(ImageDecoder.createSource(ByteBuffer.wrap(bytes))) { decoder, _, _ ->
            decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
        }.copy(Bitmap.Config.ARGB_8888, false)
    } catch (e: Exception) {
        null
    }

    /**
     * Fallback when the zero-filled file is refused: ImageDecoder decodes what it can of the
     * truncated file and leaves the rest empty (transparent, or black on some phones: seen on
     * the S23+); the exact rows end where the empty run at the bottom begins. Returns
     * (picture with the rows below grey, rows).
     */
    private fun decodeTruncated(prefix: ByteArray, total: Int): Pair<Bitmap, Int>? {
        val bmp = try {
            ImageDecoder.decodeBitmap(ImageDecoder.createSource(ByteBuffer.wrap(prefix))) { decoder, _, _ ->
                decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                decoder.setOnPartialImageListener { true }
            }
        } catch (e: Exception) {
            Log.i(TAG, "decodePartial: ${prefix.size}/$total B: $e")
            return null
        }
        val (w, h) = bmp.width to bmp.height
        val px = IntArray(w * h)
        bmp.copy(Bitmap.Config.ARGB_8888, false).getPixels(px, 0, w, 0, 0, w, h)
        var rows = 0
        for (y in h - 1 downTo 0) {
            var filled = false
            for (x in 0 until w) {
                val c = px[y * w + x]
                if ((c ushr 24) != 0 && (c and 0xFFFFFF) != 0) { filled = true; break }
            }
            if (filled) { rows = y + 1; break }
        }
        Log.i(TAG, "decodePartial: ${prefix.size}/$total B -> $rows/$h rows")
        if (rows == 0) return null
        val out = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
        val c = Canvas(out)
        c.drawColor(android.graphics.Color.rgb(128, 128, 128))
        c.drawBitmap(bmp.copy(Bitmap.Config.ARGB_8888, false), Rect(0, 0, w, rows), Rect(0, 0, w, rows), null)
        return out to rows
    }
}
