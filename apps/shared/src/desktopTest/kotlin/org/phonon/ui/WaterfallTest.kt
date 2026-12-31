package org.phonon.ui

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** UI rework C2: the ring + tables waterfall draws the same rows as the old one, cheaper. */
class WaterfallTest {
    private fun pcm(n: Int, seed: Long): ByteArray {
        val r = java.util.Random(seed)
        val b = ByteArray(n * 2)
        for (i in 0 until n) {
            // a sweep, a steady tone and noise: every column busy somewhere
            val v = (6000 * Math.sin(i * (0.01 + i * 2e-7)) + 3000 * Math.sin(i * 0.9) + r.nextGaussian() * 800)
                .toInt().coerceIn(-32768, 32767)
            b[2 * i] = v.toByte(); b[2 * i + 1] = (v shr 8).toByte()
        }
        return b
    }

    @Test
    fun sameRowsAsTheOldCode() {
        for (fft in listOf(1024, 2048, 8192)) for (rate in listOf(10, 25)) {
            val s = Settings(fftSize = fft, waterfallRowsPerS = rate)
            val old = OldWaterfallModel(); val new = WaterfallModel()
            // blocks of uneven sizes (the recorder's, the loopback's), 6 s in all
            val sizes = listOf(1920, 4800, 333, 9600)
            var k = 0
            var heard = 0
            while (heard < 6 * 48000) {
                val b = pcm(sizes[k++ % sizes.size], k.toLong())
                old.push(b, s); new.push(b, s)
                heard += b.size / 2
            }
            assertEquals(old.version, new.version, "rows fft=$fft")
            val maxDiff = old.spectrum.indices.maxOf { kotlin.math.abs(old.spectrum[it] - new.spectrum[it]) }
            assertTrue(maxDiff < 1e-9, "spectrum differs by $maxDiff (fft=$fft)")
            val a = old.pixels().argb; val b = new.pixels().argb
            val differ = a.indices.count { a[it] != b[it] }
            // (a level exactly on a colour step may round the other way: at most a few pixels)
            assertTrue(differ <= a.size / 10000, "$differ pixels differ (fft=$fft, rate=$rate)")
        }
    }

    private fun tone(hz: Double, n: Int): ByteArray {
        val b = ByteArray(n * 2)
        for (i in 0 until n) {
            val v = (8000 * Math.sin(2 * Math.PI * hz * i / 48000)).toInt()
            b[2 * i] = v.toByte(); b[2 * i + 1] = (v shr 8).toByte()
        }
        return b
    }

    /** A zoom draws the rows on the screen again from the samples heard (live 2026-12-20: an
     *  empty picture that filled a row at a time looked like a zoom 7 s late): 9 s of noise
     *  with a 1500 Hz tone from 6 s, zoomed at 9 s: every row drawn at once, the tone only in
     *  the rows of the last 3 s (60 at 20 rows a second), in the column it belongs to. */
    @Test
    fun zoomRedrawsTheHistory() {
        val s = Settings(fftSize = 2048, waterfallBand = "auto", waterfallRowsPerS = 20, waterfallColours = "theme")
        val m = WaterfallModel()
        val r = java.util.Random(3)
        fun audio(n: Int, from: Int): ByteArray {
            val b = ByteArray(n * 2)
            for (i in 0 until n) {
                val t = from + i
                val v = (r.nextGaussian() * 300 + if (t >= 6 * 48000) 8000 * Math.sin(2 * Math.PI * 1500 * t / 48000) else 0.0)
                    .toInt().coerceIn(-32768, 32767)
                b[2 * i] = v.toByte(); b[2 * i + 1] = (v shr 8).toByte()
            }
            return b
        }
        var t = 0
        while (t < 9 * 48000) { m.push(audio(4800, t), s); t += 4800 }
        m.autoBand = doubleArrayOf(400.0, 2600.0)
        m.push(ByteArray(0), s)                 // the next piece of audio sees the band
        assertEquals(70.0, m.view.lo, 1e-9)
        val px = m.pixels().argb
        val blank = WaterfallModel.BLANK
        val col = ((1500 - 70) / (2930.0 - 70) * m.cols).toInt()
        val bright = { p: Int -> (p shr 8 and 0xFF) > 150 }      // the first look's green
        val drawn = (0 until m.rows).count { row -> (0 until m.cols).any { px[row * m.cols + it] != blank } }
        assertEquals(m.rows, drawn, "rows drawn after the zoom")
        val toneRows = (0 until m.rows).filter { row -> bright(px[row * m.cols + col]) }
        // newest row on top: rows 0 .. ~59 hold the tone (a row's 171 ms window: +-4 rows at its start)
        assertTrue(toneRows.isNotEmpty() && toneRows.first() == 0, "tone in the newest row")
        assertTrue(toneRows.last() in 56..64, "tone starts ${toneRows.last()} rows back, expected ~60")
        assertTrue(toneRows.size >= 56, "tone in ${toneRows.size} rows")
    }

    /** Auto zoom: narrow's band (400-2600 Hz) fills the width with a margin, a finer FFT,
     *  and a 1500 Hz tone lands in its column; the band's end = full 0-24 kHz again. */
    @Test
    fun autoZoomToTheBand() {
        val s = Settings(fftSize = 2048, waterfallBand = "auto")
        val m = WaterfallModel()
        m.autoBand = doubleArrayOf(400.0, 2600.0)
        m.push(tone(1500.0, 48000), s)
        val v = m.view
        assertEquals(70.0, v.lo, 1e-9); assertEquals(2930.0, v.hi, 1e-9)   // 15 % of 2200 Hz each side
        assertEquals(8192, v.n)                                           // 5.9 Hz a bin, 6.0 a column
        assertTrue(v.auto)
        val peak = m.spectrum.indices.maxBy { m.spectrum[it] }
        val expect = ((1500 - 70) / (2930.0 - 70) * m.cols).toInt()
        assertTrue(kotlin.math.abs(peak - expect) <= 1, "tone in column $peak, expected $expect")
        m.autoBand = null
        m.push(tone(1500.0, 4800), s)
        assertTrue(m.view.full); assertEquals(2048, m.view.n)
        // Full ignores the band; Manual takes the user's from-to
        m.autoBand = doubleArrayOf(400.0, 2600.0)
        assertTrue(WaterfallModel.View.of(s.copy(waterfallBand = "full"), m.autoBand, 480).full)
        val man = WaterfallModel.View.of(s.copy(waterfallBand = "manual", zoomFromHz = 1000, zoomToHz = 2000), null, 480)
        assertEquals(1000.0, man.lo); assertEquals(2000.0, man.hi); assertEquals(8192, man.n)
    }

    /** In a link by radio or by ultrasound the band is the link's, whatever comes and ends in it; after it Auto goes on as before. */
    @Test
    fun aLinksBandStaysToItsEnd() {
        val m = WaterfallModel()
        val link = doubleArrayOf(17400.0, 19600.0)
        m.linkBand = link
        assertTrue(m.autoBandAt(0L) === link, "before anything is heard")
        m.zoomAuto(doubleArrayOf(17500.0, 19500.0))
        assertTrue(m.autoBandAt(0L) === link, "a frame's narrower band")
        m.zoomEnd(ok = true)
        assertTrue(m.autoBandAt(0L) === link, "between transmissions")
        assertTrue(WaterfallModel.View.of(Settings(waterfallBand = "full"), m.autoBandAt(0L), 480).full, "Full is the user's word")
        m.linkBand = null
        assertEquals(null, m.autoBandAt(0L))
    }

    /** A transmission that ended without being received whole keeps its band 20 s more
     *  (a weak M-FSK signal "ends" after two lost blocks while it still goes on); a whole
     *  one frees it at once; a new band replaces a held one and is not held itself. */
    @Test
    fun aFailedTransmissionKeepsItsBandAWhile() {
        val m = WaterfallModel()
        val band = doubleArrayOf(400.0, 2600.0)
        m.zoomAuto(band)
        m.zoomEnd(ok = false, now = 0L)
        assertTrue(m.autoBandAt(19_000_000_000L) === band)
        assertEquals(null, m.autoBandAt(FAILED_HOLD_NS))
        val next = doubleArrayOf(17500.0, 19500.0)
        m.zoomAuto(next)
        assertTrue(m.autoBandAt(Long.MAX_VALUE - 1) === next)
        m.zoomEnd(ok = true)
        assertEquals(null, m.autoBandAt(0L))
    }

    /** A postamble sets the band only for M-FSK (its last block comes before the end; a
     *  short text is one such block), never for OFDM (the header repeated after the end). */
    @Test
    fun onlyAnMfskLastBlockZooms() {
        assertTrue(postambleZooms("fsk256, short192, depth 1, blocks 0-0"))
        assertTrue(postambleZooms("ultra-room-fsk16, ldpc12, depth 1, blocks 3-3"))
        assertTrue(postambleZooms("room-qpsk-x11, ldpc12, depth 1, blocks 3-3"))
        assertTrue(postambleZooms("ultra-qpsk-x3, ldpc12, depth 1, blocks 0-0"))
        assertTrue(!postambleZooms("room-qpsk, ldpc12, depth 4, blocks 0-3"))
        assertTrue(!postambleZooms("narrow-bpsk, ldpc12, depth 4, blocks 0-3"))
        assertTrue(!postambleZooms("fsk4, ldpc12, depth 1, blocks 0-0"))
        assertTrue(!postambleZooms(null))
    }

    /** The axis: the full band keeps its old labels; a zoomed one gets a finer step. */
    @Test
    fun axisLabels() {
        assertEquals(listOf("0", "4", "8", "12", "16", "20", "24 kHz"), Axis.of(0.0, 24000.0).labels)
        assertEquals(listOf("0.5", "1", "1.5", "2", "2.5", "2.93 kHz"), Axis.of(70.0, 2930.0).labels)
        assertEquals(listOf("17", "18", "19", "20", "20.85 kHz"), Axis.of(16950.0, 20850.0).labels)
        val a = Axis.of(70.0, 2930.0)
        assertEquals((500 - 70) / 2860.0, a.ticks[0], 1e-9)
    }

    @Test
    fun cheaper() {
        val s = Settings(fftSize = 8192, waterfallRowsPerS = 20)
        val block = pcm(1920, 1)
        fun cost(push: (ByteArray) -> Unit): Double {
            repeat(300) { push(block) }                 // warm up
            val t = System.nanoTime(); repeat(250) { push(block) }   // 10 s of sound
            return (System.nanoTime() - t) / 1e6 / 10   // ms per second of sound
        }
        val old = OldWaterfallModel(); val new = WaterfallModel()
        val before = cost { old.push(it, s) }; val after = cost { new.push(it, s) }
        println("WATERFALL fft 8192: before %.1f ms, after %.1f ms per second of sound".format(before, after))
        assertTrue(after < before / 2, "not cheaper: $before -> $after ms")
    }
}
