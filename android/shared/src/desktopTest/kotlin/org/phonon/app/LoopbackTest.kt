package org.phonon.app

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assume.assumeTrue
import kotlin.test.Test
import kotlin.test.assertTrue

/**
 * Build -> receive through every Phonon modem (the author, 2026-11-29: automated tests of
 * building and running every modem but SSTV at a high quality). A photo-like picture is
 * encoded at quality 90 and the largest size preset whose signal fits in [MAX_AIR_S] of
 * airtime, the signal is built as the Transmit screen does, played into the core's
 * receiver as a clean mono recording (what the PC's recorder hands it), and the picture
 * must arrive complete at the size it was sent. Then one 4K picture, auto-split into tiles
 * (one part would exceed the fountain limit), through the fastest modem.
 * Heavy (several minutes), so only with -Pbig:
 *   .\gradlew.bat :shared:desktopTest --tests "org.phonon.app.LoopbackTest" -Pbig
 */
class LoopbackTest {
    private val maxAirS = 120.0

    private fun photo(w: Int, h: Int): ByteArray {
        val rnd = java.util.Random(11)
        val px = IntArray(w * h)
        for (y in 0 until h) for (x in 0 until w) {
            val r = (128 + 100 * Math.sin(x / 300.0) * Math.cos(y / 200.0) + rnd.nextInt(40) - 20).toInt().coerceIn(0, 255)
            val g = (128 + 100 * Math.sin((x + y) / 400.0) + rnd.nextInt(40) - 20).toInt().coerceIn(0, 255)
            val b = (if ((x / 120 + y / 120) % 7 == 0) 230 else 90 + (x * 13 + y * 7) % 60 + rnd.nextInt(30)).coerceIn(0, 255)
            px[y * w + x] = (0xFF shl 24) or (r shl 16) or (g shl 8) or b
        }
        return PlatformImages.png(Pixels(w, h, px))
    }

    private fun obj(s: String) = Json.parseToJsonElement(s).jsonObject

    /** Encode + build; (encode JSON, airtime s). */
    private fun build(src: ByteArray, box: Pair<Int, Int>, modem: String): Pair<JsonObject, Double> {
        val enc = obj(Pictures.encodePicture(src, "whole", 1, 1, box.first, box.second, 90, false, modem))
        val plan = obj(Core.str("build", modem, "auto", 32, 0, -1.0, false, "", false, 0.0))
        return enc to plan["airtime"]!!.jsonPrimitive.content.toDouble()
    }

    /** The built signal into a fresh receiver; (done event, received picture size or null). */
    private fun receive(): Pair<JsonObject?, Pair<Int, Int>?> {
        val stereo = Core.bytes("signal_pcm16", "both", 0.8, false)
        val mono = ByteArray(stereo.size / 2)
        for (i in 0 until stereo.size / 4) { mono[2 * i] = stereo[4 * i]; mono[2 * i + 1] = stereo[4 * i + 1] }
        var done: JsonObject? = null
        val rx = CoreReceiver(object : RxListener {
            override fun onEvent(kind: String, json: String) { if (kind == "done") done = obj(json) }
        })
        try {
            val step = 9600                                    // 100 ms of 16-bit mono at 48 kHz
            var i = 0
            while (i < mono.size) { rx.feedPcm16(mono.copyOfRange(i, minOf(mono.size, i + step))); i += step }
            rx.flush()
            val png = rx.picturePng(full = true)
            return done to PlatformImages.bounds(png)
        } finally {
            rx.close()
        }
    }

    private fun sent(enc: JsonObject): Pair<Int, Int> =
        enc["sent"]!!.jsonArray.let { it[0].jsonPrimitive.int to it[1].jsonPrimitive.int }

    @Test
    fun everyModemDeliversAHighQualityPicture() {
        assumeTrue("run with -Pbig", System.getProperty("phonon.big") == "1")
        val src = photo(3840, 2160)
        val sizes = obj(Core.str("size_presets"))["sizes"]!!.jsonArray.map { it.jsonObject }
            .filter { it["name"]!!.jsonPrimitive.content != "original" }
            .map { o -> o["name"]!!.jsonPrimitive.content to o["box"]!!.jsonArray.let { b -> b[0].jsonPrimitive.int to b[1].jsonPrimitive.int } }
        val modems = Json.parseToJsonElement(Core.str("modem_choices")).jsonArray.map { it.jsonArray[0].jsonPrimitive.content }
            .filter { !it.endsWith("-analog") && !it.endsWith("-ml") }   // neural modems: NeuralTest (needs the models)
        val failures = mutableListOf<String>()
        for (m in modems) {
            val t0 = System.currentTimeMillis()
            val line = runCatching {
                // the largest preset within the airtime budget (smallest first; stop at the first too long)
                var pick: String? = null
                for ((name, box) in sizes) {
                    val (_, air) = build(src, box, m)
                    if (air > maxAirS) break
                    pick = name
                }
                val name = pick ?: sizes.first().first
                val (enc, air) = build(src, sizes.first { it.first == name }.second, m)
                val (done, got) = receive()
                val ok = done?.get("ok")?.jsonPrimitive?.boolean == true
                val want = sent(enc)
                if (!ok || got != want) {
                    failures += "$m $name: done=$done, picture $got, sent $want"
                    "FAIL  %-16s %-6s air %6.1f s  %s".format(m, name, air, done?.get("text")?.jsonPrimitive?.content ?: "no done event")
                } else "ok    %-16s %-6s air %6.1f s  %dx%d, %d bytes".format(m, name, air, want.first, want.second,
                    enc["bytes"]!!.jsonPrimitive.int)
            }.getOrElse { e -> failures += "$m: ${e.message}"; "FAIL  %-16s %s".format(m, e.message?.lineSequence()?.first()) }
            println("LOOP " + line + "  (%.1f s)".format((System.currentTimeMillis() - t0) / 1000.0))
        }
        assertTrue(failures.isEmpty(), failures.joinToString("\n"))
    }

    @Test
    fun autoTiled4kArrivesWhole() {
        assumeTrue("run with -Pbig", System.getProperty("phonon.big") == "1")
        val modem = Json.parseToJsonElement(Core.str("modem_choices")).jsonArray.first().jsonArray[0].jsonPrimitive.content
        val (enc, air) = build(photo(3840, 2160), 3840 to 2160, modem)
        val grid = enc["auto_grid"]
        println("LOOP 4K on $modem: airtime %.1f s, auto_grid %s".format(air, grid))
        assertTrue(grid != null, "a 4K picture at quality 90 should need tiles: $enc")
        val (done, got) = receive()
        assertTrue(done?.get("ok")?.jsonPrimitive?.boolean == true, "done: $done")
        assertTrue(got == sent(enc), "picture $got, sent ${sent(enc)}")
    }
}
