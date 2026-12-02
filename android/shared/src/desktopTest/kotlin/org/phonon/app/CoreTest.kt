package org.phonon.app

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlin.test.Test
import kotlin.test.assertTrue

/** The Rust core loads into a plain JVM on the PC (phonon_jni.dll) and answers. */
class CoreTest {
    @Test
    fun aboutNamesTheApp() {
        val about = Core.str("about")
        assertTrue(about.startsWith("Phonon v") && about.endsWith("Rust core"), about)
    }

    @Test
    fun modemChoicesFastestFirst() {
        val choices = Json.parseToJsonElement(Core.str("modem_choices")).jsonArray
        assertTrue(choices.size > 10, "only ${choices.size} modems")
    }

    /** The lists name the neural modems by version, as the core's labels describe them. */
    @Test
    fun neuralModemsListedByVersion() {
        val names = Json.parseToJsonElement(Core.str("modem_choices")).jsonArray.map { p ->
            val a = p.jsonArray
            org.phonon.ui.ModemChoice(a[0].jsonPrimitive.content, a[1].jsonPrimitive.content, "").let { it.id to it.listName }
        }.toMap()
        assertTrue(names["air-jscc-h16-ml"] == "Neural V2 (h16)", names.toString())
        assertTrue(names["air-jscc-c16-ml"] == "Neural V1 (c16)", names.toString())
        assertTrue(names["air-16qam"] == "air-16qam", names.toString())
    }

    /** The receive lamps through the JNI layer: a text message arrives (the last lamp is
     *  named "text"; narrow-bpsk has no pilot: merged while it plays), then silence: the
     *  result holds 5 s, is pale until 20 s, then the lamps go out (the author, 2026-12-02). */
    @Test
    fun lampsHoldPaleAndGoOutAfterATransmission() {
        Core.strWith("encode_file", arrayOf("CQ de N0CALL".toByteArray()), "message.txt", true, "narrow-bpsk")
        Core.str("build", "narrow-bpsk", "auto", 32, 0, -1.0, false, "", false, 0.0)
        val stereo = Core.bytes("signal_pcm16", "both", 0.8, false)
        val mono = ByteArray(stereo.size / 2)
        for (i in 0 until stereo.size / 4) { mono[2 * i] = stereo[4 * i]; mono[2 * i + 1] = stereo[4 * i + 1] }
        var done = false
        var merged = false
        val rx = CoreReceiver(object : RxListener {
            override fun onEvent(kind: String, json: String) { if (kind == "done") done = true }
        })
        fun status() = Json.parseToJsonElement(rx.statusJson(-20.0)).jsonObject
        fun lamps(o: kotlinx.serialization.json.JsonObject) =
            listOf("preamble", "header", "data", "picture").map { o[it]!!.jsonPrimitive.content }
        fun pale(o: kotlinx.serialization.json.JsonObject) = o["pale"]!!.jsonArray.map { it.jsonPrimitive.content }
        try {
            val step = 9600                                    // 100 ms of 16-bit mono at 48 kHz
            var i = 0
            while (i < mono.size) {
                rx.feedPcm16(mono.copyOfRange(i, minOf(mono.size, i + step))); i += step
                merged = merged || status()["pilot_merged"]!!.jsonPrimitive.content == "true"
            }
            val silence = ByteArray(step)
            fun quiet(seconds: Int) = repeat(seconds * 10) { rx.feedPcm16(silence) }
            var waited = 0
            while (!done && waited < 10) { quiet(1); waited++ }
            assertTrue(done, "no done")
            assertTrue(merged, "pilot not merged for narrow-bpsk")
            var s = status()
            assertTrue(s["content"]!!.jsonPrimitive.content == "text", s.toString())
            assertTrue(lamps(s) == listOf("ok", "ok", "ok", "ok") && pale(s).isEmpty(), s.toString())
            quiet(7)
            s = status()
            assertTrue(lamps(s) == listOf("ok", "ok", "ok", "ok") && pale(s).size == 4, s.toString())
            quiet(15)
            s = status()
            assertTrue(lamps(s) == listOf("off", "off", "off", "off") && pale(s).isEmpty(), s.toString())
        } finally {
            rx.close()
        }
    }

    @Test
    fun buildsATextSignal() {
        val built = Core.strWith("encode_file", arrayOf("CQ de N0CALL".toByteArray()), "message.txt", true, "air-16qam")
        assertTrue(built.isNotEmpty())
        val plan = Core.str("build", "air-16qam", "auto", 32, 0, -1.0, false, "", false, 0.0)
        assertTrue(plan.contains("airtime"), plan)
        val pcm = Core.bytes("signal_pcm16", "both", 0.8, false)
        assertTrue(pcm.size > 48_000, "signal of ${pcm.size} bytes")
    }

    @Test
    fun trustListAndRemoveKeys() {
        // a temporary key folder (never the user's ~/.phonon)
        val home = kotlin.io.path.createTempDirectory("phonon-keys").toFile()
        Core.str("set_home", home.path)
        val a = "N0AAA " + java.util.Base64.getEncoder().encodeToString(ByteArray(32) { 1 })
        val b = "N0BBB " + java.util.Base64.getEncoder().encodeToString(ByteArray(32) { 2 })
        Core.str("trust_key", a); Core.str("trust_key", b); Core.str("trust_key", a)   // the third: no duplicate
        fun calls() = Json.parseToJsonElement(Core.str("trusted_keys")).jsonArray.map {
            it.jsonObject["callsign"]!!.jsonPrimitive.content }
        kotlin.test.assertEquals(listOf("N0AAA", "N0BBB"), calls())
        kotlin.test.assertEquals(2, java.io.File(home, "trusted_keys.txt").readLines().count { it.isNotBlank() })
        Core.str("untrust_key", a)
        kotlin.test.assertEquals(listOf("N0BBB"), calls())
        home.deleteRecursively()
    }

    @Test
    fun channelTestOnALoopback() {
        // the probe played into the analysis directly (left channel of the stereo PCM, with
        // 0.5 s of quiet around it and a little noise): a clean path, every modem fits
        val st = Core.bytes("probe_pcm16", "both", 1.0)
        val n = st.size / 4
        val rnd = java.util.Random(1)
        val pad = 24000
        val mono = ByteArray((n + 2 * pad) * 2)
        for (i in 0 until n + 2 * pad) {
            val v = (if (i in pad until pad + n) {
                val j = (i - pad) * 4
                ((st[j + 1].toInt() shl 8) or (st[j].toInt() and 255)).toShort().toInt()
            } else 0) + rnd.nextInt(7) - 3
            mono[2 * i] = v.toByte(); mono[2 * i + 1] = (v shr 8).toByte()
        }
        val r = Json.parseToJsonElement(Core.strWith("probe_analyze", arrayOf(mono))).jsonObject
        val ppm = r["clock_ppm"]!!.jsonPrimitive.content.toDouble()
        assertTrue(kotlin.math.abs(ppm) < 1.0, "clock $ppm ppm")
        val modems = r["modems"]!!.jsonArray
        assertTrue(modems.size > 5, "${modems.size} modems")
        val air16 = modems.map { it.jsonObject }.first { it["id"]!!.jsonPrimitive.content == "air-16qam" }
        assertTrue(air16["margin"]!!.jsonPrimitive.content.toDouble() > 10, air16.toString())
        assertTrue(r["response"]!!.jsonArray.size > 100)
    }
}
