package org.phonon.app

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
    /** The memory of a picture made by [imageBitmap] that nothing will draw again: for one made anew many times a second. */
    fun release(b: androidx.compose.ui.graphics.ImageBitmap)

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
/** Where a part not complete yet has its exact rows up to (the receive screen's creeping
 *  line, like MMSSTV's): part [obj], its box [l, t, r, b] and [y], the first row not exact
 *  yet (its top while nothing of it decodes), in the full-size pixels of the [w] x [h]
 *  picture. */
data class PictureFront(val obj: Int, val box: List<Int>, val y: Int, val w: Int, val h: Int,
                        /** an AV1 picture with a preview (layout 5): one still white line at [y],
                         *  where the exact rows end and the preview shows below (no moving line) */
                        val fixed: Boolean = false)

object Pictures {
    const val LAYOUT_IMAGE = 1
    /** codec 3's picture stream (AV1 strips, PROTOCOL 10.1): shown by the core's av1_png */
    const val LAYOUT_STREAM = 4
    /** the same with a preview first (object 0, PROTOCOL 10.2) */
    const val LAYOUT_STREAM_PREVIEW = 5

    /** Layout 4 or 5: an AV1 picture stream, assembled by the core. */
    fun isStream(mode: Int) = mode == LAYOUT_STREAM || mode == LAYOUT_STREAM_PREVIEW
    const val LAYOUT_PREVIEW = 2
    private const val LAYOUT_RAW = 0
    private const val LAYOUT_FILE = 3
    private const val GREY = 0xFF808080.toInt()
    private const val PARTIAL_MARGIN_ROWS = 16     // image_codec.PARTIAL_MARGIN_ROWS
    private val PARTIAL_STEPS = intArrayOf(4, 16)  // image_codec.PARTIAL_STEPS

    /** A received part's picture, if its file says exactly the size of its place (PROTOCOL 10). Only
     *  the file's head is read before: 38 bytes can say 16383 x 16383, a gigabyte of pixels
     *  (audit a2-14). */
    private fun decodeSized(b: ByteArray, w: Int, h: Int, sample: Int = 1): Pixels? =
        if (PlatformImages.bounds(b) == w to h) PlatformImages.decode(b, sample) else null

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
    private fun source(bytes: ByteArray, o: Int, uw: Int, uh: Int, e: PicEdit, w: Int, h: Int, keep: Boolean): Pixels {
        // the whole picture must be decoded large enough for the CROP to reach w x h
        var nw = kotlin.math.ceil(w / (e.r - e.l).coerceAtLeast(0.01f)).toInt()
        var nh = kotlin.math.ceil(h / (e.b - e.t).coerceAtLeast(0.01f)).toInt()
        if (e.rot and 1 == 1) { val x = nw; nw = nh; nh = x }   // load() thinks in upright terms
        val p = transform(load(bytes, o, uw, uh, nw, nh, keep), e)
        if (e.whole) return p
        val x0 = (e.l * p.width).toInt().coerceIn(0, p.width - 1)
        val y0 = (e.t * p.height).toInt().coerceIn(0, p.height - 1)
        val x1 = Math.round(e.r * p.width).coerceIn(x0 + 1, p.width)
        val y1 = Math.round(e.b * p.height).coerceIn(y0 + 1, p.height)
        return p.crop(x0, y0, x1 - x0, y1 - y0)
    }

    /** The picture turned and mirrored but not cropped, at most [maxSide] (the crop editor).
     *  [keep]: from (and into) the current picture's master, and the small view itself is kept,
     *  so a turn or a mirror costs no decode (the editor used to decode the file at full size
     *  for each: +184..367 MB and 0.4-0.85 s on a 6000 x 4000 / 8000 x 6000 photo). */
    fun editorView(bytes: ByteArray, e: PicEdit, maxSide: Int = 1024, keep: Boolean = false): Pixels? {
        val (bw, bh) = PlatformImages.bounds(bytes) ?: return null
        val o = PlatformImages.orientation(bytes)
        val (uw, uh) = if (o in 5..8) bh to bw else bw to bh
        val k = minOf(1.0, maxSide.toDouble() / maxOf(uw, uh))
        val (w, h) = maxOf(1, (uw * k).toInt()) to maxOf(1, (uh * k).toInt())
        val noCrop = e.copy(l = 0f, t = 0f, r = 1f, b = 1f)
        if (!keep) return transform(scale(load(bytes, o, uw, uh, w, h, false), w, h), noCrop)
        val v = view
        val base = if (v != null && v.bytes === bytes && v.maxSide == maxSide) v.pixels
            else scale(load(bytes, o, uw, uh, w, h, true), w, h).also { view = View(bytes, maxSide, it) }
        return transform(base, noCrop)
    }

    /** The callsign drawn on (nothing without one). */
    fun stamped(p: Pixels, s: Stamp?): Pixels =
        if (s == null || s.text.isBlank()) p
        else PlatformImages.drawLabel(p, s.text.trim(), s.corner, maxOf(9f, minOf(p.width, p.height) * s.size))

    /**
     * The "master": the current picture decoded ONCE, upright, subsampled to what the choices
     * made so far need, and kept (only this one; [keep] = the Transmit screen's own picture,
     * not a queue item or a thumbnail). Every encode, modem change, auto-grid round and the
     * crop editor scales from it. A finer decode is made only when a request needs more than
     * it holds (a bigger size, a smaller crop). Keyed by the bytes' identity: a new picture
     * replaces it, [releaseMaster] frees it.
     */
    private class Master(val bytes: ByteArray, val sample: Int, val pixels: Pixels)
    private class View(val bytes: ByteArray, val maxSide: Int, val pixels: Pixels)
    @Volatile private var master: Master? = null
    @Volatile private var view: View? = null

    /** For tests: how many times a picture file was decoded by [load]. */
    val masterDecodes = java.util.concurrent.atomic.AtomicInteger()

    fun releaseMaster() { master = null; view = null }

    /** The most pixels one decoded copy may have: the heap / 24 (about three copies of 4 bytes
     *  at once while scaling and encoding, and room for the rest), 256 MB -> 11 Mpx (4K),
     *  512 MB -> 22 Mpx. The size list greys out what needs more. */
    fun pixelBudget(): Long = Runtime.getRuntime().maxMemory() / 24

    /** A photo upright, decoded subsampled by a power of 2 while still at least twice w x h;
     *  over the memory budget, as coarse as w x h itself allows. */
    private fun load(bytes: ByteArray, o: Int, origW: Int, origH: Int, w: Int, h: Int, keep: Boolean): Pixels {
        var sample = 1
        while (origW / (2 * sample) >= 2 * w && origH / (2 * sample) >= 2 * h) sample *= 2
        // memory: coarser while the copy is over the budget, but never below the size asked for
        val budget = pixelBudget()
        while (origW.toLong() * origH / (sample.toLong() * sample) > budget && origW / (2 * sample) >= w && origH / (2 * sample) >= h) sample *= 2
        if (keep) master?.let { if (it.bytes === bytes && it.sample <= sample) return it.pixels }
        masterDecodes.incrementAndGet()
        val p = PlatformImages.decode(bytes, sample) ?: throw IllegalArgumentException("cannot decode this image")
        val up = upright(p, o)
        if (keep) { master = Master(bytes, sample, up); view = null }
        return up
    }

    /**
     * Encode the picture to send (kept by [tx] for its build) and describe it: its own
     * size ([ContentSet.orig]), the size sent, the bytes and parts, the preview (PNG: what a
     * receiver sees); analog: with a size line (android_bridge.encode_picture).
     * [keep]: the picture is the Transmit screen's own: its decoded master is kept for the
     * next encode ([load]); false for a queue item or a test.
     */
    fun encodePicture(tx: CoreTransmitter, bytes: ByteArray, mode: String, cols: Int, rows: Int, maxW: Int, maxH: Int,
                      quality: Int, grey: Boolean, modem: String, edit: PicEdit = PicEdit(), stamp: Stamp? = null,
                      deferNeuralPreview: Boolean = false, dark: Int = 15, clean: Boolean = false,
                      keep: Boolean = false): ContentSet {
        // One part (object) carries at most MAX_K fountain symbols (packet.MAX_K = 8192): a 4K / 8K
        // picture at a high quality is larger than that in one piece (the author: 8K did not
        // build on some modems). Then the picture goes as tiles, the grid grown until every part
        // fits (at most 15 x 15); [ContentSet.autoGrid] says so.
        // (the core cuts a stream into parts itself: no grid to grow; SSTV, analog and neural
        // have no parts)
        if (!isWebpParts(mode, modem)) {
            return encodePictureOnce(tx, bytes, mode, cols, rows, maxW, maxH, quality, grey, modem, edit, stamp, deferNeuralPreview, dark, clean, keep)
        }
        val limit = runCatching { CorePictures.objectLimit(modem) }.getOrDefault(Long.MAX_VALUE)
        var (m, c, r) = Triple(mode, cols, rows)
        repeat(6) {
            // each round only re-cuts and re-encodes the tiles from the master (no decode, and
            // no whole-picture WebP for the core until the grid is settled)
            val b = buildWebp(bytes, m, c, r, maxW, maxH, quality, grey, edit, stamp, keep)
            val biggest = b.objects.maxOf { it.size }
            if (biggest <= limit) {
                val out = finishWebp(tx, b, quality)
                return if (m == mode && c == cols && r == rows) out else out.copy(autoGrid = c to r)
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

    /** The WebP parts forms: not SSTV, analog or neural (no parts), not a core-made stream. */
    private fun isWebpParts(mode: String, modem: String) =
        !modem.startsWith("sstv-") && !modem.endsWith("-analog") && !Neural.isNeural(modem) && !inStrips(mode)

    /** What the picture's edit makes of the file: orientation, the upright size, the edited size. */
    private class Geometry(val o: Int, val uw: Int, val uh: Int, val ow: Int, val oh: Int)

    private fun geometry(bytes: ByteArray, edit: PicEdit): Geometry {
        val (bw, bh) = PlatformImages.bounds(bytes) ?: throw IllegalArgumentException("cannot decode this image")
        val o = PlatformImages.orientation(bytes)
        val (uw, uh) = if (o in 5..8) bh to bw else bw to bh
        // from here on "the picture" is the edited one (turned, mirrored, cropped)
        val (ow, oh) = editedSize(uw, uh, edit)
        return Geometry(o, uw, uh, ow, oh)
    }

    /** The edited size of a picture file, for the size list's memory budget. */
    fun editedBounds(bytes: ByteArray, edit: PicEdit): Pair<Int, Int>? =
        runCatching { geometry(bytes, edit).let { it.ow to it.oh } }.getOrNull()

    /** A WebP-parts picture cut and encoded, not yet handed to the core. */
    private class WebpBuilt(val mode: String, val objects: List<ByteArray>, val layout: LayoutInfo,
                            val plan: PicturePlan, val pic: Pixels, val w: Int, val h: Int, val orig: List<Int>)

    private fun buildWebp(bytes: ByteArray, mode: String, cols: Int, rows: Int, maxW: Int, maxH: Int, quality: Int,
                          grey: Boolean, edit: PicEdit, stamp: Stamp?, keep: Boolean): WebpBuilt {
        val g = geometry(bytes, edit)
        val plan = CorePictures.picturePlan(g.ow, g.oh, mode, cols, rows, maxW, maxH)
        val (w, h) = plan.sent[0] to plan.sent[1]
        val scaled = stamped(scale(source(bytes, g.o, g.uw, g.uh, edit, w, h, keep), w, h), stamp)
        val pic = if (grey) grey(scaled) else scaled
        val layout = plan.layout
        val tiles = layout.boxes.map { b ->
            PlatformImages.webp(pic.crop(b[0], b[1], b[2] - b[0], b[3] - b[1]), quality)
        }
        val objects = if (layout.mode == LAYOUT_PREVIEW) {
            val ps = layout.preview
            listOf(PlatformImages.webp(scale(pic, ps[0], ps[1]), plan.previewQuality)) + tiles
        } else tiles
        return WebpBuilt(mode, objects, layout, plan, pic, w, h, listOf(g.ow, g.oh))
    }

    private fun finishWebp(tx: CoreTransmitter, b: WebpBuilt, quality: Int): ContentSet {
        // the core wants the whole picture as one WebP too (sent as a file when sealed or
        // signed): made once, here, for the grid that stays
        val whole = if (b.mode == "whole") b.objects[0] else PlatformImages.webp(b.pic, quality)
        val info = tx.setPicture(b.objects, whole, b.layout, b.w, b.h)
        // the preview at display size (decoded subsampled: an 8K picture is never composed
        // whole in memory a second time just to be shown; C4b)
        val composed = compose(b.layout, b.objects.withIndex().associate { it.index to it.value }, emptyMap(),
                               displaySample(b.w, b.h))
        return info.copy(orig = b.orig, sent = b.plan.sent,
            preview = composed?.let { Base64.encode(PlatformImages.png(it)) } ?: "")
    }

    /** The size a picture of [ow] x [oh] takes in an SSTV frame of [w] x [h]. A side that misses the
     *  frame's by about 1 % is taken for it: a crop to the mode's ratio is whole pixels, and must not
     *  leave a line of black at the edge. */
    internal fun sstvFit(ow: Int, oh: Int, w: Int, h: Int): Pair<Int, Int> {
        val k = minOf(w.toDouble() / ow, h.toDouble() / oh)
        fun side(orig: Int, frame: Int): Int {
            val s = Math.round(orig * k).toInt().coerceIn(1, frame)
            return if (frame - s <= 1 + frame / 100) frame else s
        }
        return side(ow, w) to side(oh, h)
    }

    /** [p] in the middle of a black picture of [w] x [h] (at least its size). */
    private fun onBlack(p: Pixels, w: Int, h: Int): Pixels {
        if (p.width == w && p.height == h) return p
        val out = Pixels(w, h)
        out.argb.fill(0xFF shl 24)
        val (x0, y0) = (w - p.width) / 2 to (h - p.height) / 2
        for (y in 0 until p.height) p.argb.copyInto(out.argb, (y0 + y) * w + x0, y * p.width, (y + 1) * p.width)
        return out
    }

    /** SSTV, analog, neural, AV1 and black-and-white pictures (everything but WebP parts). */
    private fun encodePictureOnce(tx: CoreTransmitter, bytes: ByteArray, mode: String, cols: Int, rows: Int, maxW: Int, maxH: Int,
                                  quality: Int, grey: Boolean, modem: String, edit: PicEdit, stamp: Stamp?,
                                  deferNeuralPreview: Boolean, dark: Int, clean: Boolean, keep: Boolean): ContentSet {
        val g = geometry(bytes, edit)
        val (o, uw, uh, ow, oh) = listOf(g.o, g.uw, g.uh, g.ow, g.oh)
        val orig = listOf(ow, oh)
        if (modem.startsWith("sstv-")) {
            // classic SSTV: the mode's fixed size, the picture whole in its middle, the rest black (the
            // author, 2026-12-24: it used to be cut to fill the frame without a word). To fill it, the
            // crop editor has the mode's own ratio.
            val (w, h) = CorePictures.sstvSize(modem)
            val (pw, ph) = sstvFit(ow, oh, w, h)
            val fitted = stamped(onBlack(scale(source(bytes, o, uw, uh, edit, pw, ph, keep), pw, ph), w, h), stamp)
            return tx.setSstv(rgbBytes(fitted), modem).copy(orig = orig)
        }
        val neural = Neural.isNeural(modem)
        val analog = modem.endsWith("-analog") || neural
        // neural: at most 480p whatever size is chosen (the networks' memory grows with the
        // area: the core refuses more; stability plan C2a). Analog: at most the receiver's
        // picture cap (core analog::MAX_PIXELS), whatever the size list says
        var (bw2, bh2) = if (neural) minOf(maxW, 854) to minOf(maxH, 480) else maxW to maxH
        if (analog && !neural) { val (cw, ch) = capToPixels(ow, oh, bw2, bh2, ANALOG_MAX_PIXELS); bw2 = cw; bh2 = ch }
        val plan = CorePictures.picturePlan(ow, oh, if (analog || inStrips(mode)) "whole" else mode, cols, rows, bw2, bh2)
        val (w, h) = plan.sent[0] to plan.sent[1]
        val scaled = stamped(scale(source(bytes, o, uw, uh, edit, w, h, keep), w, h), stamp)
        if (neural) {
            // the encoder network (loaded on first use; its file packed with the app)
            if (!Neural.ensure(Neural.netOf(modem) + "_enc"))
                throw IllegalArgumentException("this app has no model for $modem")
            Neural.ensure(Neural.netOf(modem) + "_dec")                 // the preview
            // deferNeuralPreview (E4a): the preview is the cropped picture; the network's own
            // comes later from "neural_preview" (2/3 of the time: Send no longer waits for it)
            return tx.setNeural(rgbBytes(scaled), modem, w, h, deferNeuralPreview).copy(orig = orig)
        }
        if (analog) return tx.setAnalog(rgbBytes(scaled), w, h, grey, quality).copy(orig = orig)
        if (isBilevel(mode)) {
            return tx.setPictureBilevel(rgbBytes(scaled), w, h, dark, clean, streamStrips(mode, h))
                .copy(orig = orig, sent = plan.sent)
        }
        val pic = if (grey) grey(scaled) else scaled
        // AV1 (codec 3): the core encodes the strips and gives the preview (the stream decoded)
        return tx.setPictureAv1(rgbBytes(pic), w, h, quality, streamStrips(mode, h), av1Preview(mode))
            .copy(orig = orig, sent = plan.sent)
    }

    /** The analog line scan's receiver cap on pixels (core analog::MAX_PIXELS = 1 << 22). */
    const val ANALOG_MAX_PIXELS = 1L shl 22

    /** The sent size of an [ow] x [oh] picture in the box [bw] x [bh] (the core's fit_box and no
     *  upscaling), as pixels; capped like the header's 1 << 25. An estimate for the size list. */
    fun sentPixels(ow: Int, oh: Int, bw: Int, bh: Int): Long {
        val (bx, by) = if ((oh > ow) == (bh > bw)) bw to bh else bh to bw
        val k = minOf(1.0, bx.toDouble() / ow, by.toDouble() / oh)
        return minOf((ow * k) * (oh * k), (1L shl 25).toDouble()).toLong()
    }

    /** The box shrunk (same shape) until the picture sent in it has at most [maxPixels]. */
    private fun capToPixels(ow: Int, oh: Int, bw: Int, bh: Int, maxPixels: Long): Pair<Int, Int> {
        val n = sentPixels(ow, oh, bw, bh)
        if (n <= maxPixels) return bw to bh
        val k = kotlin.math.sqrt(maxPixels.toDouble() / n) * 0.995        // (a little under: rounding)
        val (bx, by) = if ((oh > ow) == (bh > bw)) bw to bh else bh to bw
        val sx = minOf(bx.toDouble(), ow.toDouble()) * k; val sy = minOf(by.toDouble(), oh.toDouble()) * k
        return if ((oh > ow) == (bh > bw)) maxOf(1, sx.toInt()) to maxOf(1, sy.toInt()) else maxOf(1, sy.toInt()) to maxOf(1, sx.toInt())
    }

    /** The AV1 picture modes (codec 3): "av1" whole, "av1-4" / "av1-8" in strips,
     *  "av1-4p" 4 strips after a preview (layout 5, PROTOCOL 10.2). */
    fun isAv1(mode: String) = mode == "av1" || mode.startsWith("av1-")

    /** The black-and-white modes (codec 4, PROTOCOL 10.3): "bw-N" in N strips. */
    fun isBilevel(mode: String) = mode.startsWith("bw-")

    /** The modes whose picture is one stream in strips, made by the core (codecs 3 and 4). */
    fun inStrips(mode: String) = isAv1(mode) || isBilevel(mode)

    /** Whether an AV1 mode sends a preview first (its name ends in "p"). */
    fun av1Preview(mode: String) = isAv1(mode) && mode.endsWith("p")

    /** The strips of an AV1 or black-and-white mode for a picture [h] rows high: fewer when the picture is too
     *  low for that many (PROTOCOL 10.1: no strip of filling only). */
    fun streamStrips(mode: String, h: Int): Int {
        var n = mode.substringAfter("-", "1").removeSuffix("p").toIntOrNull()?.coerceIn(1, 15) ?: 1
        fun valid(n: Int): Boolean { val s = 8 * ((h + 8 * n - 1) / (8 * n)); return (n - 1) * s < h }
        while (n > 1 && !valid(n)) n--
        return n
    }

    /** The receiver's parts (layout, objects, partly received parts) -> picture,
     *  subsampled by [sample] (1 = full size; [displaySample] for the screen). */
    fun composeParts(parts: Parts, sample: Int = 1, fronts: MutableMap<Int, PictureFront>? = null): Pixels? {
        val layout = parts.layout ?: return null
        if (parts.objects.isEmpty() && parts.partial.isEmpty()) {
            // nothing to draw yet, but the parts are known: every one's front at its top (the
            // receive screen's line shows where the picture will come before any of it does)
            fronts?.let { f -> layout.boxes.forEachIndexed { t, bx ->
                f[layout.firstTile + t] = PictureFront(layout.firstTile + t, bx, bx[1], layout.width, layout.height) } }
            return null
        }
        val objects = parts.objectBytes()
        val partial = parts.partialBytes()
        return compose(layout, objects, partial, sample, fronts)
    }

    /**
     * The best picture from the parts that arrived (image_codec.compose): background the
     * preview scaled up (hybrid) or mid grey; on top every tile that decodes; a part that
     * arrived only partly shows its exact top rows (below them the preview, or the decoder's
     * guess dimmed toward grey). null = nothing to show. [sample] > 1: everything decoded
     * subsampled (the decoders do it, so the full size is never in memory) and placed at
     * 1/sample. [fronts], when given, gets each tile not complete yet as a [PictureFront]
     * (the receive screen's creeping line; known here at no extra cost).
     */
    fun compose(layout: LayoutInfo, objects: Map<Int, ByteArray>, partial: Map<Int, Pair<ByteArray, Int>>,
                sample: Int = 1, fronts: MutableMap<Int, PictureFront>? = null): Pixels? {
        val mode = layout.mode
        if (mode == LAYOUT_RAW || mode == LAYOUT_FILE) return null
        val (fw, fh) = layout.width to layout.height
        if (fw <= 0 || fh <= 0) return null
        val (w, h) = (fw + sample - 1) / sample to (fh + sample - 1) / sample
        val canvas = Pixels.filled(w, h, GREY)
        var hasPreview = false
        if (mode == LAYOUT_PREVIEW) objects[0]?.let { b -> layout.preview.takeIf { it.size == 2 }?.let { (pw, ph) -> decodeSized(b, pw, ph) } }?.let {
            canvas.paste(bilinear(it, w, h), 0, 0)
            hasPreview = true
        }
        val first = layout.firstTile
        var covered = 0L
        layout.boxes.forEachIndexed { t, bx ->
            val (l, top, r, b) = bx
            val obj = first + t
            val tile = objects[obj]?.let { decodeSized(it, r - l, b - top, sample) }
            val (x, y) = l / sample to top / sample
            if (tile != null) {
                canvas.paste(tile, x, y)
                covered += (r - l).toLong() * (b - top)
                return@forEachIndexed
            }
            // not complete: its front at its top until rows of it decode
            fronts?.put(obj, PictureFront(obj, bx, top, fw, fh))
            val p = partial[obj] ?: return@forEachIndexed
            val (img, rows) = decodePartial(p.first, p.second, sample, (r - l) to (b - top)) ?: return@forEachIndexed
            if (!hasPreview && rows < img.height) canvas.paste(img, x, y, alpha = 0.4)   // the guess, 40 % over grey
            canvas.paste(img, x, y, rows)
            fronts?.put(obj, PictureFront(obj, bx, minOf(b, top + rows * sample), fw, fh))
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
     * [sample] > 1: decoded subsampled, rows counted at that scale. [size]: the part's place; a
     * file of another size gives null (decodeSized).
     */
    fun decodePartial(prefix: ByteArray, total: Int, sample: Int = 1, size: Pair<Int, Int>? = null): Pair<Pixels, Int>? {
        if (prefix.isEmpty() || prefix.size >= total) return null
        val missing = total - prefix.size
        fun decode(b: ByteArray) = if (size == null) PlatformImages.decode(b, sample) else decodeSized(b, size.first, size.second, sample)
        fun truncated(b: ByteArray) = if (size == null || PlatformImages.bounds(b) == size) truncated(b, sample) else null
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

}
