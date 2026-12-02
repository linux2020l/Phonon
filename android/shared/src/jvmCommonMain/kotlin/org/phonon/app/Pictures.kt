package org.phonon.app

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import java.util.Random
import kotlin.io.encoding.Base64
import kotlin.io.encoding.ExperimentalEncodingApi

/**
 * A picture's pixels: 0xAARRGGBB per pixel, row by row. Both apps do their picture work on
 * this, in plain Kotlin, so the phone and the PC show and send the same; only decoding and
 * encoding the file formats is the platform's ([PlatformImages]: Android's codecs, or
 * Skia on the PC, both libwebp for WebP).
 */
class Pixels(val width: Int, val height: Int, val argb: IntArray = IntArray(width * height)) {
    init { require(argb.size == width * height) }

    operator fun get(x: Int, y: Int) = argb[y * width + x]

    fun crop(l: Int, t: Int, w: Int, h: Int): Pixels {
        val out = Pixels(w, h)
        for (y in 0 until h) System.arraycopy(argb, (t + y) * width + l, out.argb, y * w, w)
        return out
    }

    /** Copy [src] (rows 0 until [rows]) onto this at ([x], [y]); [alpha] < 1 blends over. */
    fun paste(src: Pixels, x: Int, y: Int, rows: Int = src.height, alpha: Double = 1.0) {
        for (r in 0 until minOf(rows, src.height, height - y)) for (c in 0 until minOf(src.width, width - x)) {
            val s = src.argb[r * src.width + c]
            val i = (y + r) * width + x + c
            argb[i] = if (alpha >= 1.0) s or (0xFF shl 24) else blend(argb[i], s, alpha)
        }
    }

    companion object {
        fun filled(w: Int, h: Int, color: Int) = Pixels(w, h, IntArray(w * h) { color })

        fun blend(under: Int, over: Int, a: Double): Int {
            fun ch(v: Int, s: Int) = (((v shr s) and 255) * (1 - a) + ((over shr s) and 255) * a + 0.5).toInt()
            return (0xFF shl 24) or (ch(under, 16) shl 16) or (ch(under, 8) shl 8) or ch(under, 0)
        }
    }
}

/**
 * The sender's edit of a picture before it is sent (ROADMAP 21 "crop before sending"):
 * [rot] quarter turns clockwise, then mirrors, then the crop [l, t, r, b] as fractions
 * (0..1) of the turned and mirrored picture. Sender side only: the receiver just gets a
 * picture of another size.
 */
data class PicEdit(val rot: Int = 0, val flipH: Boolean = false, val flipV: Boolean = false,
                   val l: Float = 0f, val t: Float = 0f, val r: Float = 1f, val b: Float = 1f) {
    val whole: Boolean get() = l <= 0f && t <= 0f && r >= 1f && b >= 1f
    val identity: Boolean get() = whole && rot and 3 == 0 && !flipH && !flipV

    /** Turned a quarter clockwise: the crop turns with the picture. */
    fun turned(): PicEdit = copy(rot = (rot + 1) and 3, l = 1 - b, t = l, r = 1 - t, b = r)
    fun mirroredH(): PicEdit = copy(flipH = !flipH, l = 1 - r, r = 1 - l)
    fun mirroredV(): PicEdit = copy(flipV = !flipV, t = 1 - b, b = 1 - t)
}

/** A callsign drawn into a corner of the sent picture (ROADMAP 21, the simple version):
 *  white with a black outline, [size] = letter height as a fraction of the shorter side. */
data class Stamp(val text: String, val corner: String = "bottom-left", val size: Float = 0.08f)

/** What each platform does with file formats (androidMain: Android codecs; desktopMain: Skia). */
expect object PlatformImages {
    /** (width, height) as stored (before EXIF rotation), or null if not a picture. */
    fun bounds(data: ByteArray): Pair<Int, Int>?

    /** Decoded as stored (no EXIF rotation), subsampled by [sample] (a power of 2) if the
     *  platform can (saves memory on a phone); null if it cannot decode it. */
    fun decode(data: ByteArray, sample: Int = 1): Pixels?

    /** EXIF orientation 1..8 (1 = upright or unknown). */
    fun orientation(data: ByteArray): Int

    fun webp(p: Pixels, quality: Int): ByteArray
    fun png(p: Pixels): ByteArray

    /** A cut-off file decoded as far as the data goes, rows below empty (alpha 0 / black),
     *  or null if the platform cannot (the fallback of [Pictures.decodePartial]). */
    fun decodeTruncated(prefix: ByteArray, sample: Int = 1): Pixels?

    /** The pixels as a Compose picture, to show on screen. */
    fun imageBitmap(p: Pixels): androidx.compose.ui.graphics.ImageBitmap

    /** [text] drawn into [corner] ("top-left", "bottom-right", ...): bold monospace,
     *  white with a black outline (it reads on any background), letters [heightPx] tall. */
    fun drawLabel(p: Pixels, text: String, corner: String, heightPx: Float): Pixels
}

/**
 * The picture work of both apps (formerly the Android app's Pictures.kt and Pillow in the
 * Python bridge): a photo upright, scaled to the sent size, grey, WebP, and the received
 * parts composed. The numbers (sent size, tile borders, preview size, object order) come
 * from the core ("picture_plan"), so both ends agree on them; how a pixel is scaled or
 * compressed is the sender's business (the format is standard WebP).
 */
@OptIn(ExperimentalEncodingApi::class)
object Pictures {
    const val LAYOUT_PREVIEW = 2
    private const val LAYOUT_RAW = 0
    private const val LAYOUT_FILE = 3
    private const val GREY = 0xFF808080.toInt()
    private const val PARTIAL_MARGIN_ROWS = 16     // image_codec.PARTIAL_MARGIN_ROWS
    private val PARTIAL_STEPS = intArrayOf(4, 16)  // image_codec.PARTIAL_STEPS

    fun decode(data: ByteArray): Pixels? = PlatformImages.decode(data)

    /** Longest side and pixel count a picture is SHOWN at: an 8K picture is 132 MB of
     *  pixels per copy, more than a phone's app memory allows several times over (a crash
     *  receiving 8K, 2026-11-28). The screen does not need more; saving takes the original. */
    const val DISPLAY_MAX_SIDE = 2048
    const val DISPLAY_MAX_PIXELS = 4_200_000L

    /** The power-of-2 subsampling that brings a w x h picture within the display limits. */
    fun displaySample(w: Int, h: Int): Int {
        var s = 1
        while (maxOf(w, h) / s > DISPLAY_MAX_SIDE || w.toLong() * h / (s.toLong() * s) > DISPLAY_MAX_PIXELS) s *= 2
        return s
    }

    /** The picture upright (what PIL's exif_transpose does) for EXIF orientation [o]. */
    fun upright(p: Pixels, o: Int): Pixels {
        if (o <= 1 || o > 8) return p
        val (w, h) = p.width to p.height
        val turned = o >= 5
        val out = Pixels(if (turned) h else w, if (turned) w else h)
        for (y in 0 until h) for (x in 0 until w) {
            // where the stored pixel (x, y) goes in the upright picture
            val (nx, ny) = when (o) {
                2 -> (w - 1 - x) to y
                3 -> (w - 1 - x) to (h - 1 - y)
                4 -> x to (h - 1 - y)
                5 -> y to x
                6 -> (h - 1 - y) to x
                7 -> (h - 1 - y) to (w - 1 - x)
                else -> y to (w - 1 - x)          // 8
            }
            out.argb[ny * out.width + nx] = p.argb[y * w + x]
        }
        return out
    }

    /** Shrink to exactly w x h: halving (each a 2x2 average, no aliasing) while the picture
     *  is at least twice as large, then one bilinear step. */
    fun scale(src: Pixels, w: Int, h: Int): Pixels {
        var b = src
        while (b.width >= 2 * w && b.height >= 2 * h) b = half(b)
        return if (b.width == w && b.height == h) b else bilinear(b, w, h)
    }

    private fun half(p: Pixels): Pixels {
        val out = Pixels(p.width / 2, p.height / 2)
        for (y in 0 until out.height) for (x in 0 until out.width) {
            val a = p[2 * x, 2 * y]; val b = p[2 * x + 1, 2 * y]; val c = p[2 * x, 2 * y + 1]; val d = p[2 * x + 1, 2 * y + 1]
            fun ch(s: Int) = ((((a shr s) and 255) + ((b shr s) and 255) + ((c shr s) and 255) + ((d shr s) and 255) + 2) / 4)
            out.argb[y * out.width + x] = (0xFF shl 24) or (ch(16) shl 16) or (ch(8) shl 8) or ch(0)
        }
        return out
    }

    private fun bilinear(p: Pixels, w: Int, h: Int): Pixels {
        val out = Pixels(w, h)
        val sx = p.width.toDouble() / w; val sy = p.height.toDouble() / h
        for (y in 0 until h) {
            val fy = ((y + 0.5) * sy - 0.5).coerceIn(0.0, p.height - 1.0)
            val y0 = fy.toInt(); val y1 = minOf(y0 + 1, p.height - 1); val ty = fy - y0
            for (x in 0 until w) {
                val fx = ((x + 0.5) * sx - 0.5).coerceIn(0.0, p.width - 1.0)
                val x0 = fx.toInt(); val x1 = minOf(x0 + 1, p.width - 1); val tx = fx - x0
                val a = p[x0, y0]; val b = p[x1, y0]; val c = p[x0, y1]; val d = p[x1, y1]
                fun ch(s: Int): Int {
                    val top = ((a shr s) and 255) * (1 - tx) + ((b shr s) and 255) * tx
                    val bot = ((c shr s) and 255) * (1 - tx) + ((d shr s) and 255) * tx
                    return (top * (1 - ty) + bot * ty + 0.5).toInt().coerceIn(0, 255)
                }
                out.argb[y * w + x] = (0xFF shl 24) or (ch(16) shl 16) or (ch(8) shl 8) or ch(0)
            }
        }
        return out
    }

    /** Luma only, ITU-R 601 weights (Pillow's convert("L")). */
    fun grey(p: Pixels): Pixels = Pixels(p.width, p.height, IntArray(p.argb.size) { i ->
        val c = p.argb[i]
        val l = ((((c shr 16) and 255) * 299 + ((c shr 8) and 255) * 587 + (c and 255) * 114 + 500) / 1000)
        (0xFF shl 24) or (l shl 16) or (l shl 8) or l
    })

    fun rgbBytes(p: Pixels): ByteArray {
        val out = ByteArray(p.argb.size * 3)
        p.argb.forEachIndexed { i, c -> out[3 * i] = (c shr 16).toByte(); out[3 * i + 1] = (c shr 8).toByte(); out[3 * i + 2] = c.toByte() }
        return out
    }

    /** The user's turn and mirrors applied (the same 8 transforms as EXIF orientation). */
    fun transform(p: Pixels, e: PicEdit): Pixels {
        var q = when (e.rot and 3) { 1 -> upright(p, 6); 2 -> upright(p, 3); 3 -> upright(p, 8); else -> p }
        if (e.flipH) q = upright(q, 2)
        if (e.flipV) q = upright(q, 4)
        return q
    }

    /** The edited picture's size in full resolution: (width, height) after the turn and the crop. */
    private fun editedSize(uw: Int, uh: Int, e: PicEdit): Pair<Int, Int> {
        val (tw, th) = if (e.rot and 1 == 1) uh to uw else uw to uh
        return maxOf(1, Math.round((e.r - e.l) * tw)) to maxOf(1, Math.round((e.b - e.t) * th))
    }

    /** The edited picture (turned, mirrored, cropped), decoded at least about w x h. */
    private fun source(bytes: ByteArray, o: Int, uw: Int, uh: Int, e: PicEdit, w: Int, h: Int): Pixels {
        // the whole picture must be decoded large enough for the CROP to reach w x h
        var nw = kotlin.math.ceil(w / (e.r - e.l).coerceAtLeast(0.01f)).toInt()
        var nh = kotlin.math.ceil(h / (e.b - e.t).coerceAtLeast(0.01f)).toInt()
        if (e.rot and 1 == 1) { val x = nw; nw = nh; nh = x }   // load() thinks in upright terms
        val p = transform(load(bytes, o, uw, uh, nw, nh), e)
        if (e.whole) return p
        val x0 = (e.l * p.width).toInt().coerceIn(0, p.width - 1)
        val y0 = (e.t * p.height).toInt().coerceIn(0, p.height - 1)
        val x1 = Math.round(e.r * p.width).coerceIn(x0 + 1, p.width)
        val y1 = Math.round(e.b * p.height).coerceIn(y0 + 1, p.height)
        return p.crop(x0, y0, x1 - x0, y1 - y0)
    }

    /** The picture turned and mirrored but not cropped, at most [maxSide] (the crop editor). */
    fun editorView(bytes: ByteArray, e: PicEdit, maxSide: Int = 1024): Pixels? {
        val (bw, bh) = PlatformImages.bounds(bytes) ?: return null
        val o = PlatformImages.orientation(bytes)
        val (uw, uh) = if (o in 5..8) bh to bw else bw to bh
        val k = minOf(1.0, maxSide.toDouble() / maxOf(uw, uh))
        val (w, h) = maxOf(1, (uw * k).toInt()) to maxOf(1, (uh * k).toInt())
        return transform(scale(load(bytes, o, uw, uh, w, h), w, h), e.copy(l = 0f, t = 0f, r = 1f, b = 1f))
    }

    /** The callsign drawn on (nothing without one). */
    fun stamped(p: Pixels, s: Stamp?): Pixels =
        if (s == null || s.text.isBlank()) p
        else PlatformImages.drawLabel(p, s.text.trim(), s.corner, maxOf(9f, minOf(p.width, p.height) * s.size))

    /** A photo upright, decoded subsampled by a power of 2 while still at least twice w x h. */
    private fun load(bytes: ByteArray, o: Int, origW: Int, origH: Int, w: Int, h: Int): Pixels {
        var sample = 1
        while (origW / (2 * sample) >= 2 * w && origH / (2 * sample) >= 2 * h) sample *= 2
        val p = PlatformImages.decode(bytes, sample) ?: throw IllegalArgumentException("cannot decode this image")
        return upright(p, o)
    }

    /**
     * Encode the picture to send (kept by the core for "build") and describe it: JSON
     * {"orig", "sent", "bytes", "parts", "preview" (base64 PNG: what a receiver sees)},
     * analog: with "size_text" (android_bridge.encode_picture).
     */
    fun encodePicture(bytes: ByteArray, mode: String, cols: Int, rows: Int, maxW: Int, maxH: Int,
                      quality: Int, grey: Boolean, modem: String, edit: PicEdit = PicEdit(), stamp: Stamp? = null,
                      deferNeuralPreview: Boolean = false): String {
        // One part (object) carries at most MAX_K fountain symbols (packet.MAX_K = 8192): a 4K / 8K
        // picture at a high quality is larger than that in one piece (the author: 8K did not
        // build on some modems). Then the picture goes as tiles, the grid grown until every part
        // fits (at most 15 x 15); the JSON says so in "auto_grid".
        val limit = runCatching { Core.str("object_limit", modem).toLong() }.getOrDefault(Long.MAX_VALUE)
        var (m, c, r) = Triple(mode, cols, rows)
        repeat(6) {
            val out = encodePictureOnce(bytes, m, c, r, maxW, maxH, quality, grey, modem, edit, stamp, deferNeuralPreview)
            val o = Json.parseToJsonElement(out).jsonObject
            val parts = (o["parts"] as? kotlinx.serialization.json.JsonArray)
                ?.mapNotNull { (it as? kotlinx.serialization.json.JsonArray)?.getOrNull(1)?.jsonPrimitive?.content?.toLongOrNull() }
            val biggest = parts?.maxOrNull() ?: return out        // SSTV / analog: no parts
            if (biggest <= limit) {
                return if (m == mode && c == cols && r == rows) out
                       else JsonObject(o + ("auto_grid" to buildJsonArray { add(JsonPrimitive(c)); add(JsonPrimitive(r)) })).toString()
            }
            if (c >= 15 && r >= 15) return@repeat
            // the area per part shrinks by the overshoot (+15 %: small tiles compress a little worse)
            val f = kotlin.math.sqrt(biggest.toDouble() / limit * 1.15)
            c = minOf(15, maxOf(c + 1, kotlin.math.ceil(c * f).toInt()))
            r = minOf(15, maxOf(r + 1, kotlin.math.ceil(r * f).toInt()))
            if (m == "whole" || m == "strips") m = "tiles"
        }
        throw IllegalArgumentException("too large even as 15×15 tiles: lower the size limit or the quality")
    }

    private fun encodePictureOnce(bytes: ByteArray, mode: String, cols: Int, rows: Int, maxW: Int, maxH: Int,
                                  quality: Int, grey: Boolean, modem: String, edit: PicEdit, stamp: Stamp?,
                                  deferNeuralPreview: Boolean): String {
        val (bw, bh) = PlatformImages.bounds(bytes) ?: throw IllegalArgumentException("cannot decode this image")
        val o = PlatformImages.orientation(bytes)
        val (uw, uh) = if (o in 5..8) bh to bw else bw to bh
        // from here on "the picture" is the edited one (turned, mirrored, cropped)
        val (ow, oh) = editedSize(uw, uh, edit)
        if (modem.startsWith("sstv-")) {
            // classic SSTV: the mode's fixed size, the picture scaled to cover it and centre-cropped
            val size = Json.parseToJsonElement(Core.str("sstv_size", modem)).jsonArray
            val (w, h) = size[0].jsonPrimitive.int to size[1].jsonPrimitive.int
            val k = maxOf(w.toDouble() / ow, h.toDouble() / oh)
            val sw = maxOf(w, kotlin.math.ceil(ow * k).toInt())
            val sh = maxOf(h, kotlin.math.ceil(oh * k).toInt())
            val fitted = stamped(scale(source(bytes, o, uw, uh, edit, sw, sh), sw, sh).crop((sw - w) / 2, (sh - h) / 2, w, h), stamp)
            val info = Json.parseToJsonElement(Core.strWith("set_sstv", arrayOf(rgbBytes(fitted)), modem)).jsonObject
            val origJson = buildJsonArray { add(kotlinx.serialization.json.JsonPrimitive(ow)); add(kotlinx.serialization.json.JsonPrimitive(oh)) }
            return JsonObject(info + ("orig" to origJson)).toString()
        }
        val neural = Neural.isNeural(modem)
        val analog = modem.endsWith("-analog") || neural
        // neural: at most 480p whatever size is chosen (the networks' memory grows with the
        // area: the core refuses more; stability plan C2a)
        val (bw2, bh2) = if (neural) minOf(maxW, 854) to minOf(maxH, 480) else maxW to maxH
        val plan = Json.parseToJsonElement(Core.str("picture_plan", ow, oh, if (analog) "whole" else mode, cols, rows, bw2, bh2)).jsonObject
        val sent = plan["sent"]!!.jsonArray
        val (w, h) = sent[0].jsonPrimitive.int to sent[1].jsonPrimitive.int
        val scaled = stamped(scale(source(bytes, o, uw, uh, edit, w, h), w, h), stamp)
        val origJson = buildJsonArray { add(kotlinx.serialization.json.JsonPrimitive(ow)); add(kotlinx.serialization.json.JsonPrimitive(oh)) }
        if (neural) {
            // the encoder network (loaded on first use; its file packed with the app)
            if (!Neural.ensure(Neural.netOf(modem) + "_enc"))
                throw IllegalArgumentException("this app has no model for $modem")
            Neural.ensure(Neural.netOf(modem) + "_dec")                 // the preview
            // deferNeuralPreview (E4a): the preview is the cropped picture; the network's own
            // comes later from "neural_preview" (2/3 of the time: Send no longer waits for it)
            val info = Json.parseToJsonElement(Core.strWith("set_neural", arrayOf(rgbBytes(scaled)), modem, w, h,
                deferNeuralPreview)).jsonObject
            return JsonObject(info + ("orig" to origJson)).toString()
        }
        if (analog) {
            val info = Json.parseToJsonElement(Core.strWith("set_analog", arrayOf(rgbBytes(scaled)), w, h, grey, quality)).jsonObject
            return JsonObject(info + ("orig" to origJson)).toString()
        }
        val pic = if (grey) grey(scaled) else scaled
        val layout = plan["layout"]!!.jsonObject
        val boxes = layout["boxes"]!!.jsonArray
        val tiles = boxes.map { bx ->
            val b = bx.jsonArray.map { it.jsonPrimitive.int }
            PlatformImages.webp(pic.crop(b[0], b[1], b[2] - b[0], b[3] - b[1]), quality)
        }
        val objects = if (layout.int("mode") == LAYOUT_PREVIEW) {
            val ps = layout["preview"]!!.jsonArray
            listOf(PlatformImages.webp(scale(pic, ps[0].jsonPrimitive.int, ps[1].jsonPrimitive.int), plan.int("preview_quality"))) + tiles
        } else tiles
        val whole = if (mode == "whole") objects[0] else PlatformImages.webp(pic, quality)
        val info = Json.parseToJsonElement(Core.strWith("set_picture", (objects + whole).toTypedArray(),
            layout.int("mode"), w, h, layout.int("cols"), layout.int("rows"))).jsonObject
        // the preview at display size (decoded subsampled: an 8K picture is never composed
        // whole in memory a second time just to be shown; C4b)
        val composed = compose(layout, objects.withIndex().associate { it.index to it.value }, emptyMap(),
                               displaySample(w, h))
        return buildJsonObject {
            put("orig", origJson); put("sent", sent)
            put("bytes", info.int("bytes")); put("parts", info["parts"]!!)
            put("preview", composed?.let { Base64.encode(PlatformImages.png(it)) } ?: "")
        }.toString()
    }

    /** The receiver's "parts" JSON (layout, objects, partly received parts) -> picture,
     *  subsampled by [sample] (1 = full size; [displaySample] for the screen). */
    fun composeParts(partsJson: String, sample: Int = 1): Pixels? {
        val parts = Json.parseToJsonElement(partsJson).jsonObject
        val layout = parts["layout"] as? JsonObject ?: return null
        val objects = parts["objects"]!!.jsonObject.entries.associate { (k, v) -> k.toInt() to Base64.decode(v.jsonPrimitive.content) }
        val partial = parts["partial"]!!.jsonObject.entries.associate { (k, v) ->
            val p = v.jsonArray
            k.toInt() to (Base64.decode(p[0].jsonPrimitive.content) to p[1].jsonPrimitive.int)
        }
        if (objects.isEmpty() && partial.isEmpty()) return null
        return compose(layout, objects, partial, sample)
    }

    /**
     * The best picture from the parts that arrived (image_codec.compose): background the
     * preview scaled up (hybrid) or mid grey; on top every tile that decodes; a part that
     * arrived only partly shows its exact top rows (below them the preview, or the decoder's
     * guess dimmed toward grey). null = nothing to show. [sample] > 1: everything decoded
     * subsampled (the decoders do it, so the full size is never in memory) and placed at
     * 1/sample.
     */
    fun compose(layout: JsonObject, objects: Map<Int, ByteArray>, partial: Map<Int, Pair<ByteArray, Int>>,
                sample: Int = 1): Pixels? {
        val mode = layout.int("mode")
        if (mode == LAYOUT_RAW || mode == LAYOUT_FILE) return null
        val (fw, fh) = layout.int("width") to layout.int("height")
        if (fw <= 0 || fh <= 0) return null
        val (w, h) = (fw + sample - 1) / sample to (fh + sample - 1) / sample
        val canvas = Pixels.filled(w, h, GREY)
        var hasPreview = false
        fun dec(b: ByteArray) = PlatformImages.decode(b, sample)
        if (mode == LAYOUT_PREVIEW) objects[0]?.let(::decode)?.let {
            canvas.paste(bilinear(it, w, h), 0, 0)
            hasPreview = true
        }
        val first = layout.int("first_tile")
        var covered = 0L
        layout["boxes"]!!.jsonArray.forEachIndexed { t, bx ->
            val (l, top, r, b) = bx.jsonArray.map { it.jsonPrimitive.int }
            val obj = first + t
            val tile = objects[obj]?.let(::dec)
            val (x, y) = l / sample to top / sample
            if (tile != null) {
                canvas.paste(tile, x, y)
                covered += (r - l).toLong() * (b - top)
                return@forEachIndexed
            }
            val p = partial[obj] ?: return@forEachIndexed
            val (img, rows) = decodePartial(p.first, p.second, sample) ?: return@forEachIndexed
            if (!hasPreview && rows < img.height) canvas.paste(img, x, y, alpha = 0.4)   // the guess, 40 % over grey
            canvas.paste(img, x, y, rows)
            covered += (r - l).toLong() * rows
        }
        return if (covered == 0L && !hasPreview) null else canvas
    }

    /**
     * A part from the first bytes of its WebP only (a transmission cut off), as
     * image_codec.decode_partial: the missing end is filled with zeros up to the file's
     * length (in every packet), so the decoder draws the WHOLE frame. VP8 keeps the
     * prediction modes of every macroblock in its first partition, at the start of the file,
     * so the rows below the received data are the decoder's prediction: a rough picture of
     * the scene, not noise. Which rows are exact: decode again with other fillers (a random
     * byte every 4th, then 16th byte); from the first row that differs on, the filler
     * decides; minus one macroblock row of margin. Returns (picture, exact rows), or null.
     * [sample] > 1: decoded subsampled, rows counted at that scale.
     */
    fun decodePartial(prefix: ByteArray, total: Int, sample: Int = 1): Pair<Pixels, Int>? {
        if (prefix.isEmpty() || prefix.size >= total) return null
        val missing = total - prefix.size
        fun decode(b: ByteArray) = PlatformImages.decode(b, sample)
        fun truncated(b: ByteArray) = truncated(b, sample)
        val base = decode(prefix + ByteArray(missing)) ?: return truncated(prefix)
        val rnd = Random(0x1A5)
        val others = mutableListOf<Pixels>()
        for (step in PARTIAL_STEPS) {
            for (attempt in 0 until 4) {
                if (others.size == 2) break
                val tail = ByteArray(missing)
                for (i in 0 until missing step step) tail[i] = (1 + rnd.nextInt(255)).toByte()
                val b = decode(prefix + tail) ?: continue
                if (b.width == base.width && b.height == base.height) others.add(b)
            }
        }
        if (others.isEmpty()) return truncated(prefix)
        val (w, h) = base.width to base.height
        var rows = h
        for (b in others) {
            for (y in 0 until rows) {
                var same = true
                for (x in 0 until w) if (base.argb[y * w + x] != b.argb[y * w + x]) { same = false; break }
                if (!same) { rows = y; break }
            }
        }
        if (rows < h) rows = maxOf(0, rows - (PARTIAL_MARGIN_ROWS + sample - 1) / sample)
        return if (rows > 0) base to rows else null
    }

    /** Fallback: the platform's own decode of the cut-off file; exact rows end where the
     *  empty run at the bottom begins (transparent, or black on some phones). */
    private fun truncated(prefix: ByteArray, sample: Int): Pair<Pixels, Int>? {
        val p = PlatformImages.decodeTruncated(prefix, sample) ?: return null
        var rows = 0
        for (y in p.height - 1 downTo 0) {
            if ((0 until p.width).any { x -> val c = p[x, y]; (c ushr 24) != 0 && (c and 0xFFFFFF) != 0 }) { rows = y + 1; break }
        }
        if (rows == 0) return null
        val out = Pixels.filled(p.width, p.height, GREY)
        out.paste(p, 0, 0, rows)
        return out to rows
    }

    private fun JsonObject.int(key: String) = this[key]!!.jsonPrimitive.int
}
