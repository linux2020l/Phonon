package org.phonon.app

import org.phonon.ui.UiHooks

/**
 * The neural modems' networks (DeepJSCC, DESIGN E27): ONNX files packed with the app
 * (android/models: jscc_<net>_<enc|dec>.onnx), handed to the core once, when first needed
 * (each is 7-25 MB and takes memory: a phone that never sends a neural picture never loads
 * an encoder). The core runs them (phonon-jni nets.rs).
 */
object Neural {
    val NETS = listOf("h16", "c16")

    fun isNeural(modem: String) = modem.startsWith("air-jscc-") && modem.endsWith("-ml")

    fun netOf(modem: String) = modem.removePrefix("air-jscc-").removeSuffix("-ml")

    /** Load one network ("h16_enc") if it is not yet; false: its file is not in this app. */
    @Synchronized
    fun ensure(name: String): Boolean {
        if (runCatching { Core.str("jscc_loaded", name) == "True" }.getOrDefault(false)) return true
        val bytes = UiHooks.asset("jscc_$name.onnx") ?: return false
        Core.strWith("jscc_load", arrayOf(bytes), name)
        return true
    }

    /** The decoders, so that a neural picture heard can be shown (receive start; background). */
    fun loadDecoders() {
        kotlin.concurrent.thread(name = "neural-load", isDaemon = true) {
            NETS.forEach { runCatching { ensure("${it}_dec") } }
        }
    }
}
