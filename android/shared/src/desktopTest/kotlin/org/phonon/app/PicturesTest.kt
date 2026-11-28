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
    private val card = File("../../samples/test_card.png").readBytes()

    private fun mean(p: Pixels, x0: Int, y0: Int, w: Int, h: Int): Double {
        var s = 0.0
        for (y in y0 until y0 + h) for (x in x0 until x0 + w) { val c = p[x, y]; s += ((c shr 16) and 255) + ((c shr 8) and 255) + (c and 255) }
        return s / (3 * w * h)
    }

    @Test
    fun encodesAndComposesAPicture() {
        val info = Json.parseToJsonElement(Pictures.encodePicture(card, "hybrid", 2, 2, 640, 480, 60, false, "air-16qam")).jsonObject
        val sent = info["sent"]!!.jsonArray.map { it.jsonPrimitive.int }
        assertTrue(sent[0] in 1..640 && sent[1] in 1..480, "sent $sent")
        assertTrue(info["bytes"]!!.jsonPrimitive.int > 500)
        val preview = PlatformImages.decode(kotlin.io.encoding.Base64.decode(info["preview"]!!.jsonPrimitive.content))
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
        val layout = Json.parseToJsonElement("""{"mode":1,"width":1024,"height":768,"first_tile":0,"boxes":[[0,0,1024,768]]}""").jsonObject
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
}
