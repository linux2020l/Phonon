package org.phonon.ui

import org.phonon.app.BuildOptions
import org.phonon.app.CoreTransmitter
import org.phonon.app.Pictures
import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/**
 * The packet map's margin colours (how easily each packet's error correction decoded it) and
 * the line after a reception that sums them up (ROADMAP 1, 2026-12-05).
 */
class MarginTest {
    @Test
    fun theAdviceLineFollowsTheShares() {
        assertEquals(null, RxModel.marginAdvice(emptyList()))
        // all easily: a faster modem would do
        assertEquals("Margin: 100 % of packets easily, 0 % at the edge: a faster modem would do",
            RxModel.marginAdvice(List(10) { 0 }))
        // a quarter at the edge: a more robust one would be safer
        assertEquals("Margin: 50 % of packets easily, 25 % at the edge: a more robust modem would be safer",
            RxModel.marginAdvice(listOf(0, 0, 1, 2)))
        // in between: the shares only
        assertEquals("Margin: 80 % of packets easily, 10 % at the edge",
            RxModel.marginAdvice(List(8) { 0 } + listOf(1, 2)))
    }

    /** A clean recording: every packet decoded without a corrected byte -> all green. */
    @Test
    fun aCleanRecordingIsAllEasy() {
        val tx = CoreTransmitter()
        Pictures.encodePicture(tx, File("../../samples/test_card.png").readBytes(), "whole", 1, 1, 192, 144, 47, false, "air-16qam")
        tx.build(BuildOptions("air-16qam"))
        val f = File.createTempFile("margin", ".wav")
        try {
            tx.signalSave(f.path, "left", 0.8, false)
            val wav = f.readBytes()
            val hook = UiHooks.openStream
            try {
                UiHooks.openStream = { _, cb -> cb(wav.inputStream(), "margin.wav", wav.size.toLong()) }
                // openRecording clears these only in its first batch: the last test's would end the wait
                RxModel.result = null; RxModel.file = null; RxModel.picture = null
                RxModel.openRecording()
                val until = System.currentTimeMillis() + 60_000
                while (RxModel.result == null && System.currentTimeMillis() < until) Thread.sleep(50)
            } finally { UiHooks.openStream = hook }
        } finally { f.delete() }
        val r = RxModel.result
        assertTrue(r != null && r.ok, r.toString())
        assertTrue(RxModel.mapMargin.isNotEmpty(), "no packet told its margin")
        assertEquals(setOf(0), RxModel.mapMargin.values.toSet())
        assertTrue(r.lines.any { it.startsWith("Margin: 100 % of packets easily") }, r.lines.toString())
    }
}
