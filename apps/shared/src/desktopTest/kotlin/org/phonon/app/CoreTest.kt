package org.phonon.app

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlin.test.Test
import kotlin.test.assertTrue

/** The Rust core loads into a plain JVM on the PC (phonon_jni.dll) and answers. */
class CoreTest {
    private val tx = CoreTransmitter()
    @Test
    fun aboutNamesTheApp() {
        val about = CoreModems.about()
        assertTrue(about.startsWith("Phonon v") && about.endsWith("Rust core"), about)
    }

    @Test
    fun modemChoicesFastestFirst() {
        val choices = CoreModems.choices()
        assertTrue(choices.size > 10, "only ${choices.size} modems")
    }

    /** The lists name the neural modems by version, as the core's labels describe them. */
    @Test
    fun neuralModemsListedByVersion() {
        val names = CoreModems.choices().map { (id, label) ->
            org.phonon.ui.ModemChoice(id, label, "").let { it.id to it.listName }
        }.toMap()
        assertTrue(names["air-jscc-h16-ml"] == "ML V2 (h16)", names.toString())
        assertTrue(names["air-jscc-c16-ml"] == "ML V1 (c16)", names.toString())
        assertTrue(names["air-16qam"] == "air-16qam", names.toString())
    }

    /** The FSK modems are listed in capitals (the author, 2026-12-18), their ids unchanged. */
    @Test
    fun fskModemsListedInCapitals() {
        val names = CoreModems.choices().map { (id, label) ->
            org.phonon.ui.ModemChoice(id, label, "").let { it.id to it.listName }
        }.toMap()
        for (id in listOf("fsk4", "fsk16", "fsk64", "fsk256"))
            assertTrue(names[id] == id.uppercase(), names.toString())
        assertTrue(names["narrow-bpsk"] == "narrow-bpsk", names.toString())
    }

    /** In the SSTV section the modes are named without "SSTV " (the author, 2026-12-05); the
     *  favourites, which mix every kind, keep it. */
    @Test
    fun sstvModesWithoutTheWordInTheirSection() {
        val pd = CoreModems.sstvChoices().first { it.first == "sstv-pd-120" }
            .let { (id, label) -> org.phonon.ui.ModemChoice(id, label, "sstv") }
        assertTrue(!pd.listName.startsWith("SSTV") && "120" in pd.listName, pd.listName)
        assertTrue(pd.shownName("fav") == "SSTV " + pd.listName, pd.shownName("fav"))
        assertTrue(pd.shownName("sstv") == pd.listName)
    }

    /** The receive lamps through the JNI layer: a text message arrives (the last lamp is
     *  named "text"; narrow-bpsk has no pilot: merged while it plays), then silence: the
     *  result holds 5 s, is pale until 20 s, then the lamps go out (the author, 2026-12-02). */
    @Test
    fun lampsHoldPaleAndGoOutAfterATransmission() {
        tx.encodeFile("CQ de N0CALL".toByteArray(), "message.txt", true, "narrow-bpsk")
        tx.build(BuildOptions("narrow-bpsk"))
        val stereo = tx.signalPcm16("both", 0.8, false)
        val mono = ByteArray(stereo.size / 2)
        for (i in 0 until stereo.size / 4) { mono[2 * i] = stereo[4 * i]; mono[2 * i + 1] = stereo[4 * i + 1] }
        var done = false
        var merged = false
        val rx = CoreReceiver(object : RxListener {
            override fun onEvent(kind: String, json: String) { if (kind == "done") done = true }
        })
        fun status() = rx.status(-20.0)
        fun lamps(o: RxStatusView) = listOf("preamble", "header", "data", "picture").map { o.lamp(it) }
        fun pale(o: RxStatusView) = o.pale
        try {
            val step = 9600                                    // 100 ms of 16-bit mono at 48 kHz
            var i = 0
            while (i < mono.size) {
                rx.feedPcm16(mono.copyOfRange(i, minOf(mono.size, i + step))); i += step
                merged = merged || status().pilotMerged
            }
            val silence = ByteArray(step)
            fun quiet(seconds: Int) = repeat(seconds * 10) { rx.feedPcm16(silence) }
            var waited = 0
            while (!done && waited < 10) { quiet(1); waited++ }
            assertTrue(done, "no done")
            assertTrue(merged, "pilot not merged for narrow-bpsk")
            var s = status()
            assertTrue(s.content == "text", s.toString())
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
        val built = tx.encodeFile("CQ de N0CALL".toByteArray(), "message.txt", true, "air-16qam")
        assertTrue(built.bytes > 0, built.toString())
        val plan = tx.build(BuildOptions("air-16qam"))
        assertTrue(plan.airtime > 0, plan.toString())
        val pcm = tx.signalPcm16("both", 0.8, false)
        assertTrue(pcm.size > 48_000, "signal of ${pcm.size} bytes")
    }

    @Test
    fun trustListAndRemoveKeys() {
        // a temporary key folder (never the user's ~/.phonon)
        val home = kotlin.io.path.createTempDirectory("phonon-keys").toFile()
        CoreStation.setHome(home.path)
        val a = "N0AAA " + java.util.Base64.getEncoder().encodeToString(ByteArray(32) { 1 })
        val b = "N0BBB " + java.util.Base64.getEncoder().encodeToString(ByteArray(32) { 2 })
        CoreKeys.trust(a); CoreKeys.trust(b); CoreKeys.trust(a)   // the third: no duplicate
        fun calls() = CoreKeys.trusted().map { it.callsign }
        kotlin.test.assertEquals(listOf("N0AAA", "N0BBB"), calls())
        kotlin.test.assertEquals(2, java.io.File(home, "trusted_keys.txt").readLines().count { it.isNotBlank() })
        CoreKeys.untrust(a)
        kotlin.test.assertEquals(listOf("N0BBB"), calls())
        home.deleteRecursively()
    }

    @Test
    fun channelTestOnALoopback() {
        // the probe played into the analysis directly (left channel of the stereo PCM, with
        // 0.5 s of quiet around it and a little noise): a clean path, every modem fits
        val st = CoreProbe.pcm16("both", 1.0)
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
        val r = CoreProbe.analyze(mono)
        assertTrue(kotlin.math.abs(r.clockPpm) < 1.0, "clock ${r.clockPpm} ppm")
        assertTrue(r.modems.size > 5, "${r.modems.size} modems")
        val air16 = r.modems.first { it.id == "air-16qam" }
        assertTrue(air16.margin > 10, air16.toString())
        assertTrue(r.response.size > 100)
    }
}
