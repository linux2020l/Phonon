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
