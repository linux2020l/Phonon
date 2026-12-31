package org.phonon.ui

import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.log10
import kotlin.math.max
import kotlin.math.sin
import org.phonon.app.Pixels

// The waterfall as it was before the UI rework C2 (a shift of the whole buffer per sample,
// cos/sin per butterfly, new arrays per row): the reference the new one must match.
/**
 * The waterfall (ROADMAP 21): the spectrum of what the input hears, newest row on top,
 * 0-24 kHz. Settings: on / off, rows per second (speed), FFT size (frequency resolution),
 * colours, and an SDR-style spectrum line above (default off).
 *
 * Fed from the recorder's thread ([push]); the screen redraws when [version] changes. The
 * colour scale follows the noise floor (a slow 20th percentile), so a quiet microphone and a
 * hot radio line both show their signals.
 */
class OldWaterfallModel(val cols: Int = 480, val rows: Int = 160) {
    private val img = IntArray(cols * rows) { WaterfallModel.BLANK }
    private var top = 0                         // ring: the row index of the newest row
    private var buf = DoubleArray(0)
    private var have = 0
    private var sinceRow = 0
    private var floor = -100.0
    val spectrum = DoubleArray(cols)            // the newest row, 0..1 (the spectrum line)
    var version = 0
        private set

    /** 16-bit mono little-endian PCM at 48 kHz. */
    @Synchronized
    fun push(pcm: ByteArray, s: Settings) {
        val n = s.fftSize
        if (buf.size != n) { buf = DoubleArray(n); have = 0 }
        val hop = 48000 / s.waterfallRowsPerS.coerceIn(1, 100)
        var changed = false
        var i = 0
        while (i + 1 < pcm.size) {
            val v = ((pcm[i].toInt() and 0xFF) or (pcm[i + 1].toInt() shl 8)) / 32768.0
            if (have < n) buf[have++] = v else { System.arraycopy(buf, 1, buf, 0, n - 1); buf[n - 1] = v }
            if (++sinceRow >= hop && have == n) { sinceRow = 0; row(s); changed = true }
            i += 2
        }
        if (changed) version++
    }

    private fun row(s: Settings) {
        val n = buf.size
        val re = DoubleArray(n) { buf[it] * (0.5 - 0.5 * cos(2 * PI * it / n)) }   // Hann
        val im = DoubleArray(n)
        fft(re, im)
        // dB per column: the strongest bin in each column's slice of 0..24 kHz
        val half = n / 2
        val db = DoubleArray(cols) { c ->
            val a = c * half / cols
            val b = max(a + 1, (c + 1) * half / cols)
            var m = 1e-20
            for (k in a until b) m = max(m, re[k] * re[k] + im[k] * im[k])
            10 * log10(m / (n.toDouble() * n / 4))
        }
        val sorted = db.sorted()
        floor += 0.05 * (sorted[cols / 5] - floor)   // the noise floor, slowly
        top = (top - 1 + rows) % rows
        val pal = WaterfallModel.palette(s.waterfallColours, Look.of(s.look))
        for (c in 0 until cols) {
            // Settings: brightness lifts the noise floor's colour, contrast = the dB range
            // from dark to full (narrower = weak signals stand out more)
            val v = ((db[c] - floor + s.waterfallBrightness) / s.waterfallRange).coerceIn(0.0, 1.0)
            spectrum[c] = v
            img[top * cols + c] = pal[(v * 255).toInt()]
        }
    }

    /** The picture, newest row on top. */
    @Synchronized
    fun pixels(): Pixels {
        val out = Pixels(cols, rows)
        for (r in 0 until rows) System.arraycopy(img, ((top + r) % rows) * cols, out.argb, r * cols, cols)
        return out
    }

    companion object {
        /** In-place radix-2 FFT (n a power of two). */
        fun fft(re: DoubleArray, im: DoubleArray) {
            val n = re.size
            var j = 0
            for (i in 1 until n) {
                var bit = n shr 1
                while (j and bit != 0) { j = j xor bit; bit = bit shr 1 }
                j = j xor bit
                if (i < j) { var t = re[i]; re[i] = re[j]; re[j] = t; t = im[i]; im[i] = im[j]; im[j] = t }
            }
            var len = 2
            while (len <= n) {
                val ang = -2 * PI / len
                for (i in 0 until n step len) for (k in 0 until len / 2) {
                    val c = cos(ang * k); val s = sin(ang * k)
                    val a = i + k; val b = a + len / 2
                    val xr = re[b] * c - im[b] * s; val xi = re[b] * s + im[b] * c
                    re[b] = re[a] - xr; im[b] = im[a] - xi; re[a] += xr; im[a] += xi
                }
                len = len shl 1
            }
        }
    }
}
