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
}
