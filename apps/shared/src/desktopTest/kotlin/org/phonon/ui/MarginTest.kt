package org.phonon.ui

import org.phonon.app.BuildOptions
import org.phonon.app.CoreTransmitter
import org.phonon.app.Pictures
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.pow
import kotlin.math.sqrt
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
        val r = receive("air-16qam", 192, 144, null)
        assertEquals(setOf(0), RxModel.mapMargin.values.toSet())
        assertTrue(r.lines.any { it.startsWith("Margin: 100 % of packets easily") }, r.lines.toString())
    }

    /** An M-FSK transmission just over its noise threshold: the line used to advise a faster
     *  modem whatever the noise (every M-FSK packet was told "easily" until 2026-12-23). */
    @Test
    fun aWeakFskIsNotToldToGoFaster() {
        val r = receive("fsk16", 48, 48, -5.0)
        val line = r.lines.single { it.startsWith("Margin: ") }
        assertTrue("a faster modem" !in line, line)
        assertTrue(RxModel.mapMargin.values.any { it > 0 }, RxModel.mapMargin.values.toString())
    }

    /** White noise for [snrDb] in 3 kHz (over the sounding part's power) added to the left
     *  channel, the sent one, of a 16-bit stereo WAV with a 44-byte header. */
    private fun addNoise(wav: ByteArray, snrDb: Double) {
        val s = ByteBuffer.wrap(wav, 44, wav.size - 44).slice().order(ByteOrder.LITTLE_ENDIAN).asShortBuffer()
        val sounding = (0 until s.limit() step 2).map { s[it].toDouble() }.filter { it != 0.0 }
        val sigma = sqrt(sounding.sumOf { it * it } / sounding.size / 10.0.pow(snrDb / 10) * 24000 / 3000)
        val r = java.util.Random(86)
        for (i in 0 until s.limit() step 2) s.put(i, (s[i] + sigma * r.nextGaussian()).toInt().coerceIn(-32768, 32767).toShort())
    }

    /** The test card sent on [modem], noise added for [snrDb] in 3 kHz (null: none), received
     *  from the recording. */
    private fun receive(modem: String, w: Int, h: Int, snrDb: Double?): RxResult {
        val tx = CoreTransmitter()
        Pictures.encodePicture(tx, File("../../samples/test_card.png").readBytes(), "whole", 1, 1, w, h, 47, false, modem)
        tx.build(BuildOptions(modem))
        val f = File.createTempFile("margin", ".wav")
        try {
            tx.signalSave(f.path, "left", 0.8, false)
            val wav = f.readBytes().also { if (snrDb != null) addNoise(it, snrDb) }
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
        return r
    }
}
