package org.phonon.app

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.int
import org.phonon.ui.UiHooks
import java.io.File
import kotlin.test.Test
import kotlin.test.assertTrue

/**
 * The neural modems end to end in the apps' code (DECISIONS F3): the test card encoded by
 * the encoder network (Pictures -> set_neural), the signal built, fed to the core's receiver
 * as a clean recording, the decoder network run by the receiver; the received picture must
 * match the transmitter's preview (the decoder on the same values without noise).
 * The models come from android/models (export_onnx.py).
 */
class NeuralTest {
    private fun psnr(a: Pixels, b: Pixels): Double {
        var se = 0.0
        for (i in a.argb.indices) for (s in intArrayOf(0, 8, 16)) {
            val d = ((a.argb[i] shr s) and 255) - ((b.argb[i] shr s) and 255)
            se += d * d
        }
        return 10 * Math.log10(255.0 * 255.0 / maxOf(se / (3.0 * a.argb.size), 1e-9))
    }

    @Test
    fun everyNeuralModemDeliversThePicture() {
        val models = File(System.getProperty("user.dir"), "../models")
        if (!File(models, "jscc_h16_enc.onnx").exists()) return            // no models in this checkout
        UiHooks.asset = { n -> File(models, n).takeIf { it.exists() }?.readBytes() }
        val card = File(System.getProperty("user.dir"), "../../samples/test_card.png").readBytes()
        for (modem in listOf("air-jscc-h16-ml", "air-jscc-c16-ml")) {
            val t0 = System.currentTimeMillis()
            val enc = Json.parseToJsonElement(Pictures.encodePicture(card, "whole", 1, 1, 320, 240, 90, false, modem)).jsonObject
            val sent = enc["sent"]!!.jsonArray.let { it[0].jsonPrimitive.int to it[1].jsonPrimitive.int }
            @OptIn(kotlin.io.encoding.ExperimentalEncodingApi::class)
            val preview = PlatformImages.decode(kotlin.io.encoding.Base64.decode(enc["preview"]!!.jsonPrimitive.content))!!
            val plan = Json.parseToJsonElement(Core.str("build", modem, "auto", 32, 0, -1.0, false, "", false, 0.0)).jsonObject
            val stereo = Core.bytes("signal_pcm16", "both", 0.8, false)
            val mono = ByteArray(stereo.size / 2)
            for (i in 0 until stereo.size / 4) { mono[2 * i] = stereo[4 * i]; mono[2 * i + 1] = stereo[4 * i + 1] }
            var done: kotlinx.serialization.json.JsonObject? = null
            val rx = CoreReceiver(object : RxListener {
                override fun onEvent(kind: String, json: String) { if (kind == "done") done = Json.parseToJsonElement(json).jsonObject }
            })
            val got = try {
                var i = 0
                while (i < mono.size) { rx.feedPcm16(mono.copyOfRange(i, minOf(mono.size, i + 9600))); i += 9600 }
                rx.flush()
                PlatformImages.decode(rx.picturePng(full = true))
            } finally { rx.close() }
            assertTrue(done?.get("ok")?.jsonPrimitive?.boolean == true, "$modem: done $done")
            assertTrue(got != null && got.width == sent.first && got.height == sent.second, "$modem: picture ${got?.width}x${got?.height}, sent $sent")
            val p = psnr(got!!, preview)
            println("NEURAL $modem ${sent.first}x${sent.second}: airtime ${plan["airtime"]}, received vs preview PSNR %.1f dB (%.1f s)"
                .format(p, (System.currentTimeMillis() - t0) / 1000.0))
            assertTrue(p > 25.0, "$modem: PSNR $p")
        }
    }
}
