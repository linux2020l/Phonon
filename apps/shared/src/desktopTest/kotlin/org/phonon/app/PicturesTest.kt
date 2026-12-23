package org.phonon.app

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

/** The shared picture code on the PC (Skia): send a test card, compose it, a cut-off part. */
class PicturesTest {
    private val tx = CoreTransmitter()
    private val card = File("../../samples/test_card.png").readBytes()

    private fun mean(p: Pixels, x0: Int, y0: Int, w: Int, h: Int): Double {
        var s = 0.0
        for (y in y0 until y0 + h) for (x in x0 until x0 + w) { val c = p[x, y]; s += ((c shr 16) and 255) + ((c shr 8) and 255) + (c and 255) }
        return s / (3 * w * h)
    }

    @Test
    fun encodesAndComposesAPicture() {
        val info = Pictures.encodePicture(tx, card, "hybrid", 2, 2, 640, 480, 60, false, "air-16qam")
        val sent = info.sent!!
        assertTrue(sent[0] in 1..640 && sent[1] in 1..480, "sent $sent")
        assertTrue(info.bytes > 500)
        val preview = PlatformImages.decode(info.previewPng())
        assertNotNull(preview)
        assertEquals(sent, listOf(preview.width, preview.height))
    }

    @Test
    fun bigPictureShownSubsampled() {
        // an 8K picture is shown at 1/4 (2048 px): never 132 MB of pixels per copy on a phone
        assertEquals(4, Pictures.displaySample(8192, 4608))
        assertEquals(1, Pictures.displaySample(1920, 1080))
        assertEquals(2, Pictures.displaySample(2560, 1920))
        val pic = Pictures.scale(PlatformImages.decode(card)!!, 1024, 768)
        val webp = PlatformImages.webp(pic, 80)
        val layout = LayoutInfo(mode = 1, width = 1024, height = 768, firstTile = 0, boxes = listOf(listOf(0, 0, 1024, 768)))
        val small = assertNotNull(Pictures.compose(layout, mapOf(0 to webp), emptyMap(), sample = 4))
        assertEquals(256 to 192, small.width to small.height)
        val full = PlatformImages.decode(webp)!!
        // the same picture: the mean of each quarter agrees within a few levels
        for ((qx, qy) in listOf(0 to 0, 1 to 0, 0 to 1, 1 to 1))
            assertEquals(mean(full, qx * 512, qy * 384, 512, 384), mean(small, qx * 128, qy * 96, 128, 96), 3.0)
        // and cut off: its exact top rows at 1/4 too
        val (img, rows) = assertNotNull(Pictures.decodePartial(webp.copyOf(webp.size / 2), webp.size, 4))
        assertEquals(256 to 192, img.width to img.height)
        assertTrue(rows in 4 until 192, "exact rows $rows")
    }

    @Test
    fun uprightTurnsLikeExif() {
        val p = Pixels(3, 2, IntArray(6) { it })     // 0 1 2 / 3 4 5
        val r = Pictures.upright(p, 6)                // 90 degrees clockwise: 3 0 / 4 1 / 5 2
        assertEquals(listOf(3, 0, 4, 1, 5, 2), r.argb.toList())
        assertEquals(2 to 3, r.width to r.height)
    }

    @Test
    fun cutOffWebpShowsExactTopAndAGuessBelow() {
        val pic = Pictures.scale(PlatformImages.decode(card)!!, 320, 240)
        val webp = PlatformImages.webp(pic, 60)
        val cut = webp.copyOf(webp.size / 2)
        val (img, rows) = assertNotNull(Pictures.decodePartial(cut, webp.size))
        assertTrue(rows in 16 until 240, "exact rows $rows")
        val full = PlatformImages.decode(webp)!!
        assertEquals(mean(full, 0, 0, 320, rows), mean(img, 0, 0, 320, rows), 0.001)   // the top is exact
        assertTrue(mean(img, 0, rows + 16, 320, 240 - rows - 16) > 5.0, "the guess below is not empty")
    }

    @Test
    fun frontMarksWhereTheExactRowsOfAPartEnd() {
        // two strips (1 x 2); the lower one cut off: its front = its top + its exact rows, in
        // full-size pixels at any display sample; a whole part has none
        val pic = Pictures.scale(PlatformImages.decode(card)!!, 320, 240)
        val top = PlatformImages.webp(pic.crop(0, 0, 320, 120), 60)
        val low = PlatformImages.webp(pic.crop(0, 120, 320, 120), 60)
        val layout = LayoutInfo(mode = 1, width = 320, height = 240, cols = 1, rows = 2, firstTile = 0,
            boxes = listOf(listOf(0, 0, 320, 120), listOf(0, 120, 320, 240)))
        val cut = low.copyOf(low.size / 2)
        val (_, rows) = assertNotNull(Pictures.decodePartial(cut, low.size))
        for (sample in listOf(1, 2)) {
            val fronts = HashMap<Int, PictureFront>()
            assertNotNull(Pictures.compose(layout, mapOf(0 to top), mapOf(1 to (cut to low.size)), sample, fronts))
            assertEquals(setOf(1), fronts.keys)
            val f = fronts.getValue(1)
            assertEquals(listOf(0, 120, 320, 240), f.box)
            assertEquals(320 to 240, f.w to f.h)
            assertTrue(f.y in 121 until 240, "front ${f.y}")
            if (sample == 1) assertEquals(120 + rows, f.y)
            else assertTrue(kotlin.math.abs(f.y - (120 + rows)) <= 2 * 16, "front ${f.y} vs ${120 + rows}")
        }
        // nothing of the lower one yet: its front stands at its top (the line can go there)
        val none = HashMap<Int, PictureFront>()
        Pictures.compose(layout, mapOf(0 to top), emptyMap(), 1, none)
        assertEquals(120, none.getValue(1).y)
        // nothing of the picture at all (just its header): no picture, every part at its top
        val empty = HashMap<Int, PictureFront>()
        assertEquals(null, Pictures.composeParts(Parts(layout = layout), 1, empty))
        assertEquals(mapOf(0 to 0, 1 to 120), empty.mapValues { it.value.y })
    }

    /** Audit a2-14: a tile's file says its own size, and a few bytes can say 16383 x 16383. Only one of
     *  exactly its place's size is decoded; the rest of the picture is shown as before. */
    @Test
    fun aTileOfAnotherSizeIsNotDecoded() {
        val pic = Pictures.scale(PlatformImages.decode(card)!!, 320, 240)
        val (top, low) = listOf(0, 120).map { PlatformImages.webp(pic.crop(0, it, 320, 120), 60) }
        val layout = LayoutInfo(mode = 1, width = 320, height = 240, cols = 1, rows = 2, firstTile = 0,
            boxes = listOf(listOf(0, 0, 320, 120), listOf(0, 120, 320, 240)))
        // a lossy WebP's own size: 14 bits each at bytes 26 and 28 (RFC 9649)
        val huge = low.copyOf().also { it[26] = 0xFF.toByte(); it[27] = 0x3F; it[28] = 0xFF.toByte(); it[29] = 0x3F }
        assertEquals(16383 to 16383, PlatformImages.bounds(huge))
        val free = { Runtime.getRuntime().let { it.totalMemory() - it.freeMemory() } }
        for (sample in listOf(1, 2)) {
            val one = assertNotNull(Pictures.compose(layout, mapOf(0 to top), emptyMap(), sample))
            System.gc()
            val before = free()
            for (bad in listOf(huge, PlatformImages.webp(pic, 60)))
                for ((whole, part) in listOf(mapOf(0 to top, 1 to bad) to emptyMap(),
                                             mapOf(0 to top) to mapOf(1 to (bad.copyOf(bad.size / 2) to bad.size)))) {
                    val shown = assertNotNull(Pictures.compose(layout, whole, part, sample))
                    assertTrue(shown.argb.contentEquals(one.argb), "a tile of another size was drawn")
                }
            assertTrue(free() - before < 200_000_000, "${(free() - before) / 1_000_000} MB")
        }
        val preview = LayoutInfo(mode = 2, width = 320, height = 240, cols = 1, rows = 1, firstTile = 1,
            boxes = listOf(listOf(0, 0, 320, 240)), preview = listOf(80, 60))
        assertNotNull(Pictures.compose(preview, mapOf(0 to PlatformImages.webp(Pictures.scale(pic, 80, 60), 60)), emptyMap()))
        assertEquals(null, Pictures.compose(preview, mapOf(0 to huge), emptyMap()))
    }

    /** Red on the left half, blue on the right, as a PNG file. */
    private fun halves(w: Int, h: Int): ByteArray =
        PlatformImages.png(Pixels(w, h, IntArray(w * h) { i -> if (i % w < w / 2) 0xFFFF0000.toInt() else 0xFF0000FF.toInt() }))

    private fun sentPreview(bytes: ByteArray, e: PicEdit, stamp: Stamp? = null): Pair<List<Int>, Pixels> {
        val info = Pictures.encodePicture(tx, bytes, "whole", 1, 1, 640, 480, 90, false, "air-16qam", e, stamp)
        return info.orig!! to PlatformImages.decode(info.previewPng())!!
    }

    private fun blue(p: Pixels): Double { var s = 0.0; p.argb.forEach { s += (it and 255) - ((it shr 16) and 255) }; return s / p.argb.size }

    @Test
    fun cropTurnAndMirrorBeforeSending() {
        val png = halves(80, 40)
        assertEquals(1, PlatformImages.orientation(png), "a PNG without EXIF is upright (not mirrored)")
        // the right half: 40 x 40, blue
        val (o1, p1) = sentPreview(png, PicEdit(l = 0.5f))
        assertEquals(listOf(40, 40), o1)
        assertTrue(blue(p1) > 200, "right half blue: ${blue(p1)}")
        // a quarter turn clockwise: 40 x 80, the left (red) half on top; its bottom half is blue
        val (o2, p2) = sentPreview(png, PicEdit().turned().copy(t = 0.5f))
        assertEquals(listOf(40, 40), o2)
        assertTrue(blue(p2) > 200, "turned, bottom half blue: ${blue(p2)}")
        assertEquals(listOf(40, 80), sentPreview(png, PicEdit().turned()).first)
        // mirrored: the right half is now red
        assertTrue(blue(sentPreview(png, PicEdit().mirroredH().copy(l = 0.5f)).second) < -200)
        // the frame turns with the picture: four turns = where it started
        val e = PicEdit(l = 0.1f, t = 0.2f, r = 0.7f, b = 0.9f)
        val back = e.turned().turned().turned().turned()
        listOf(e.l to back.l, e.t to back.t, e.r to back.r, e.b to back.b).forEach { (a, b) -> assertEquals(a, b, 1e-6f) }
    }

    @Test
    fun callsignDrawnInItsCorner() {
        val grey = PlatformImages.png(Pixels.filled(320, 240, 0xFF808080.toInt()))
        val (_, p) = sentPreview(grey, PicEdit(), Stamp("N0CALL", "bottom-left", 0.1f))
        fun changed(x0: Int, y0: Int) = (y0 until y0 + 40).sumOf { y -> (x0 until x0 + 80).count { x ->
            val c = p[x, y]; kotlin.math.abs(((c shr 8) and 255) - 128) > 60 } }
        assertTrue(changed(0, p.height - 40) > 200, "letters in the bottom left corner")
        assertEquals(0, changed(p.width - 80, 0), "nothing in the top right corner")
    }
}
