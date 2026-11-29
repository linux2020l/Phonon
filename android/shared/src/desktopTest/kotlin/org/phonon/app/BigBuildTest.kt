package org.phonon.app

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assume.assumeTrue
import kotlin.test.Test
import kotlin.test.assertTrue

/**
 * Big pictures through every Phonon modem (the author, 2026-11-29: an 8K picture did not
 * build on some modems): a photo-like 7680 x 4320 picture (gradients + texture, so WebP is
 * as large as a real photo's) encoded at a size preset and high quality, then the signal
 * built, as the Transmit screen does. Heavy (minutes), so only with -Pbig:
 *   .\gradlew.bat :shared:desktopTest --tests "org.phonon.app.BigBuildTest" -Pbig
 * Prints one line per modem and size; fails if any build that the modem allows fails.
 */
class BigBuildTest {
    private fun photo(w: Int, h: Int): ByteArray {
        val rnd = java.util.Random(7)
        val px = IntArray(w * h)
        for (y in 0 until h) for (x in 0 until w) {
            // smooth colour fields + fine texture + a few edges: compresses like a photo
            val r = (128 + 100 * Math.sin(x / 700.0) * Math.cos(y / 500.0) + rnd.nextInt(40) - 20).toInt().coerceIn(0, 255)
            val g = (128 + 100 * Math.sin((x + y) / 900.0) + rnd.nextInt(40) - 20).toInt().coerceIn(0, 255)
            val b = (if ((x / 240 + y / 240) % 7 == 0) 230 else 90 + (x * 13 + y * 7) % 60 + rnd.nextInt(30)).coerceIn(0, 255)
            px[y * w + x] = (0xFF shl 24) or (r shl 16) or (g shl 8) or b
        }
        return PlatformImages.png(Pixels(w, h, px))
    }

    @Test
    fun everyModemBuildsBigPictures() {
        assumeTrue("run with -Pbig", System.getProperty("phonon.big") == "1")
        val src = photo(7680, 4320)
        val presets = Json.parseToJsonElement(Core.str("size_presets")).jsonObject
        val sizes = presets["sizes"]!!.jsonArray.map { it.jsonObject }
            .map { o -> o["name"]!!.jsonPrimitive.content to o["box"]!!.jsonArray.let { b -> b[0].jsonPrimitive.content.toInt() to b[1].jsonPrimitive.content.toInt() } }
            .filter { it.first in setOf("1080p", "2160p", "4320p") }
        val modems = Json.parseToJsonElement(Core.str("modem_choices")).jsonArray.map { it.jsonArray[0].jsonPrimitive.content }
            .filter { !it.endsWith("-analog") }
        val failures = mutableListOf<String>()
        for ((label, wh) in sizes) for (m in modems) {
            val t0 = System.currentTimeMillis()
            val line = runCatching {
                val enc = Json.parseToJsonElement(Pictures.encodePicture(src, "whole", 1, 1, wh.first, wh.second, 90, false, m)).jsonObject
                val bytes = enc["bytes"]!!.jsonPrimitive.content.toInt()
                val plan = Core.str("build", m, "auto", 32, 0, -1.0, false, "", false, 0.0)
                val air = Json.parseToJsonElement(plan).jsonObject["airtime"]?.jsonPrimitive?.content ?: "?"
                "ok    %-16s %-6s %8d bytes  airtime %s s".format(m, label, bytes, air)
            }.getOrElse { e ->
                val msg = (e.message ?: e.toString()).lineSequence().first().take(140)
                // "too large for this modem" is the modem's limit, not a failure
                if (msg.contains("too large", ignoreCase = true) || msg.contains("TOO LARGE")) "limit %-16s %-6s %s".format(m, label, msg)
                else { failures += "$m $label: $msg"; "FAIL  %-16s %-6s %s".format(m, label, msg) }
            }
            println("BIG " + line + "  (%.1f s)".format((System.currentTimeMillis() - t0) / 1000.0))
        }
        assertTrue(failures.isEmpty(), failures.joinToString("\n"))
    }
}
