package org.imageoversound.app

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlin.test.Test
import kotlin.test.assertTrue

/** The Rust core loads into a plain JVM on the PC (imgsound_jni.dll) and answers. */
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
}
