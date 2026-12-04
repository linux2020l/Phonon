package org.phonon.ui

import org.phonon.app.Core
import org.phonon.app.Pictures
import java.io.File
import kotlin.test.Test
import kotlin.test.assertTrue

/**
 * UI rework C4: what one received transmission costs the UI thread. A picture is sent
 * into a WAV, opened on Receive as a recording, and the changes RxModel hands to the UI
 * thread are counted. Before C4 every change was a UI-thread run of its own (566 for the
 * Full HD one, decoded in ~2 s); now they are applied in batches.
 */
class RxBudgetTest {
    private val tx = org.phonon.app.CoreTransmitter()
    @Test
    fun oneTransmission() = run("air-16qam", 640, 480, 70)

    @Test
    fun aBigOne() = run("air-256qam", 1920, 1080, 90)

    private fun run(modem: String, w: Int, h: Int, q: Int) {
        // (the tests run in apps/shared)
        val card = File(if (w > 640) "../../samples/test_card_full.png" else "../../samples/test_card.png").readBytes()
        Pictures.encodePicture(tx, card, "whole", 1, 1, w, h, q, false, modem)
        tx.build(org.phonon.app.BuildOptions(modem))
        val wav = File.createTempFile("rxbudget", ".wav")
        tx.signalSave(wav.path, "left", 0.8, false)
        val hook = UiHooks.openStream
        try {
            UiHooks.openStream = { _, cb -> cb(wav.inputStream(), wav.name, wav.length()) }
            val p0 = UiCounters.rxPosts; val d0 = UiCounters.rxDispatches; val s0 = UiCounters.rxStatus
            val t0 = System.currentTimeMillis()
            // the last result goes first: openRecording clears it only in its first batch, and
            // a test run after another one saw the old result and stopped waiting at once
            RxModel.result = null
            RxModel.openRecording()
            while (RxModel.result == null && System.currentTimeMillis() - t0 < 120_000) Thread.sleep(50)
            Thread.sleep(500)                                   // the last changes
            val secs = wav.length() / 4 / 48000.0
            println("RXBUDGET $modem ${w}x$h %.1f s of sound: %d changes posted, %d UI-thread runs, %d status objects; result: %s"
                .format(secs, UiCounters.rxPosts - p0, UiCounters.rxDispatches - d0, UiCounters.rxStatus - s0, RxModel.result?.title))
            assertTrue(RxModel.result?.ok == true, "not received: ${RxModel.result}")
            // the budget (RULES 5): at most one UI-thread run per 50 ms of decoding (+ the end)
            val runs = UiCounters.rxDispatches - d0
            val ms = System.currentTimeMillis() - t0
            assertTrue(runs <= ms / 50 + 3, "$runs UI-thread runs in $ms ms of decoding")
        } finally {
            UiHooks.openStream = hook
            wav.delete()
        }
    }
}
