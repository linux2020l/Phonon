package org.phonon.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.Alignment
import androidx.compose.foundation.layout.offset
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.phonon.app.Pixels
import org.phonon.app.PlatformImages
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.log10
import kotlin.math.max
import kotlin.math.sin

/**
 * The waterfall (ROADMAP 21): the spectrum of what the input hears, newest row on top,
 * 0-24 kHz. Settings: on / off, rows per second (speed), FFT size (frequency resolution),
 * colours, and an SDR-style spectrum line above (default off).
 *
 * Fed from the recorder's work thread ([push]); the screen redraws when [version] changes,
 * read only while drawing (UI rework C2: reading it in composition recomposed the whole
 * waterfall, labels and all, for every row). The colour scale follows the noise floor (a
 * slow 20th percentile), so a quiet microphone and a hot radio line both show their signals.
 *
 * C2: the samples go into a ring (the old code shifted the whole FFT buffer by one for every
 * sample: n copies per sample, 8192 at the largest FFT); the window and the FFT's cos / sin
 * are tables made once per FFT size, and a row allocates nothing. Same rows as before
 * (WaterfallTest against the old code).
 */
class WaterfallModel(val cols: Int = 480, val rows: Int = 160) {
    private val img = IntArray(cols * rows) { 0xFF020805.toInt() }
    private var top = 0                         // ring of rows: the index of the newest row
    private var ring = DoubleArray(0)           // ring of samples: the last n heard
    private var pos = 0                         // where the next sample goes = the oldest one
    private var have = 0
    private var sinceRow = 0
    private var floor = -100.0
    // per FFT size (setup): Hann window, cos / sin of 2 pi j / n, work arrays
    private var win = DoubleArray(0)
    private var cosT = DoubleArray(0)
    private var sinT = DoubleArray(0)
    private var re = DoubleArray(0)
    private var im = DoubleArray(0)
    private val db = DoubleArray(cols)
    private val sorted = DoubleArray(cols)
    val spectrum = DoubleArray(cols)            // the newest row, 0..1 (the spectrum line)
    var version by mutableIntStateOf(0)
        private set

    private fun setup(n: Int) {
        ring = DoubleArray(n); pos = 0; have = 0
        win = DoubleArray(n) { 0.5 - 0.5 * cos(2 * PI * it / n) }
        cosT = DoubleArray(n / 2) { cos(2 * PI * it / n) }
        sinT = DoubleArray(n / 2) { sin(2 * PI * it / n) }
        re = DoubleArray(n); im = DoubleArray(n)
    }

    /** 16-bit mono little-endian PCM at 48 kHz. */
    @Synchronized
    fun push(pcm: ByteArray, s: Settings) {
        val n = s.fftSize
        if (ring.size != n) setup(n)
        val hop = 48000 / s.waterfallRowsPerS.coerceIn(1, 100)
        var changed = false
        var i = 0
        while (i + 1 < pcm.size) {
            ring[pos] = ((pcm[i].toInt() and 0xFF) or (pcm[i + 1].toInt() shl 8)) / 32768.0
            if (++pos == n) pos = 0
            if (have < n) have++
            if (++sinceRow >= hop && have == n) { sinceRow = 0; row(s); changed = true }
            i += 2
        }
        if (changed) version++
    }

    private fun row(s: Settings) {
        val n = ring.size
        // oldest sample first (it sits at pos), windowed
        for (k in 0 until n) { val j = pos + k; re[k] = ring[if (j >= n) j - n else j] * win[k]; im[k] = 0.0 }
        fft(re, im, cosT, sinT)
        // dB per column: the strongest bin in each column's slice of 0..24 kHz
        val half = n / 2
        val full = n.toDouble() * n / 4
        for (c in 0 until cols) {
            val a = c * half / cols
            val b = max(a + 1, (c + 1) * half / cols)
            var m = 1e-20
            for (k in a until b) m = max(m, re[k] * re[k] + im[k] * im[k])
            db[c] = 10 * log10(m / full)
        }
        db.copyInto(sorted); sorted.sort()
        floor += 0.05 * (sorted[cols / 5] - floor)   // the noise floor, slowly
        top = (top - 1 + rows) % rows
        val pal = palette(s.colours)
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

    // the picture for the screen, made again only when a row came (on the UI thread, while
    // drawing: no copy for a redraw that has no new row)
    private var bitmap: androidx.compose.ui.graphics.ImageBitmap? = null
    private var bitmapVersion = -1

    /** The picture as an image to draw; reads [version], so call it while drawing. */
    fun bitmap(): androidx.compose.ui.graphics.ImageBitmap {
        val v = version
        if (v != bitmapVersion || bitmap == null) { bitmap = PlatformImages.imageBitmap(pixels()); bitmapVersion = v }
        return bitmap!!
    }

    /** The newest row's spectrum, copied under the lock (the work thread writes it). */
    @Synchronized
    fun spectrumNow(): DoubleArray = spectrum.copyOf()

    companion object {
        private val cache = HashMap<String, IntArray>()

        fun palette(name: String): IntArray = cache.getOrPut(name) {
            IntArray(256) { i ->
                val v = i / 255.0
                val (r, g, b) = when (name) {
                    "grey" -> Triple(v, v, v)
                    "classic" -> when {       // black -> blue -> cyan -> yellow -> red
                        v < 0.25 -> Triple(0.0, 0.0, v / 0.25)
                        v < 0.5 -> Triple(0.0, (v - 0.25) / 0.25, 1.0)
                        v < 0.75 -> Triple((v - 0.5) / 0.25, 1.0, 1 - (v - 0.5) / 0.25)
                        else -> Triple(1.0, 1 - (v - 0.75) / 0.25, 0.0)
                    }
                    else -> if (v < 0.5) {    // phosphor: black -> green -> white (the mockup)
                        val k = v / 0.5; Triple((2 + 20 * k) / 255, (8 + 100 * k) / 255, (5 + 50 * k) / 255)
                    } else {
                        val k = (v - 0.5) / 0.5; Triple((22 + 200 * k) / 255, (108 + 147 * k) / 255, (55 + 180 * k) / 255)
                    }
                }
                (0xFF shl 24) or ((r * 255).toInt() shl 16) or ((g * 255).toInt() shl 8) or (b * 255).toInt()
            }
        }

        /** In-place radix-2 FFT (n a power of two); [cosT] / [sinT] = cos / sin(2 pi j / n), j < n / 2. */
        fun fft(re: DoubleArray, im: DoubleArray, cosT: DoubleArray, sinT: DoubleArray) {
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
                val step = n / len                      // angle -2 pi k / len = -2 pi (k step) / n
                val h = len / 2
                var i = 0
                while (i < n) {
                    for (k in 0 until h) {
                        val c = cosT[k * step]; val s = -sinT[k * step]
                        val a = i + k; val b = a + h
                        val xr = re[b] * c - im[b] * s; val xi = re[b] * s + im[b] * c
                        re[b] = re[a] - xr; im[b] = im[a] - xi; re[a] += xr; im[a] += xi
                    }
                    i += len
                }
                len = len shl 1
            }
        }
    }
}

/** The waterfall: optional spectrum line, the picture, a kHz axis. compact: inside the
 *  receive status card next to the lamps (no title, a little lower). */
@Composable
fun Waterfall(m: WaterfallModel, s: Settings, modifier: Modifier = Modifier, compact: Boolean = false,
              height: androidx.compose.ui.unit.Dp? = null) {
    val sig = LocalSignal.current
    // (m.version is read only inside the two Canvas blocks below, while drawing: a new row
    // redraws them and nothing else; C2)
    androidx.compose.runtime.SideEffect { UiCounters.waterfall++ }
    Column(modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(sig.scope).padding(if (compact) 6.dp else 8.dp)) {
        if (!compact) Text(tr("SPECTRUM · 0–24 kHz · newest on top"), fontSize = 10.sp, color = sig.scopeFg)
        if (s.spectrumPlot) Canvas(Modifier.fillMaxWidth().height(if (compact) 36.dp else 48.dp)) {
            @Suppress("UNUSED_VARIABLE") val v = m.version   // redraw on a new row
            val p = Path()
            val sp = m.spectrumNow()
            sp.forEachIndexed { i, y ->
                val x = size.width * i / (sp.size - 1)
                val yy = size.height * (1 - y.toFloat())
                if (i == 0) p.moveTo(x, yy) else p.lineTo(x, yy)
            }
            drawLine(sig.scopeLine, Offset(0f, size.height - 1), Offset(size.width, size.height - 1))
            drawPath(p, sig.phosphor, style = Stroke(1.5f))
        }
        Canvas(Modifier.fillMaxWidth().height(height ?: if (compact) (if (s.spectrumPlot) 104.dp else 140.dp) else 140.dp)) {
            val bmp = m.bitmap()                          // reads m.version: redraw on a new row
            drawImage(bmp, IntOffset.Zero, IntSize(bmp.width, bmp.height), IntOffset.Zero,
                IntSize(size.width.toInt(), size.height.toInt()))
            for (k in 1 until 6) {                    // a grid line every 4 kHz
                val x = size.width * k / 6
                drawLine(sig.scopeLine, Offset(x, 0f), Offset(x, size.height))
            }
        }
        // each label under its grid line (0, 4 ... 20 kHz), "24 kHz" ending at the right edge.
        // A plain Layout, not BoxWithConstraints: the lamp strip beside the waterfall asks for
        // intrinsic sizes, which BoxWithConstraints cannot give (it crashed the phone app)
        androidx.compose.ui.layout.Layout({
            listOf("0", "4", "8", "12", "16", "20", "24 kHz").forEach { Text(it, fontSize = 10.sp, color = sig.scopeFg) }
        }, Modifier.fillMaxWidth()) { measurables, c ->
            val ps = measurables.map { it.measure(c.copy(minWidth = 0)) }
            val w = c.maxWidth
            layout(w, ps.maxOf { it.height }) {
                val end = w - ps[6].width              // where "24 kHz" starts
                ps.forEachIndexed { i, p ->
                    val x = when (i) { 0 -> 0; 6 -> end; else -> w * i / 6 - p.width / 2 }
                    // a narrow screen: a label that would run into "24 kHz" is left out
                    if (i == 6 || x + p.width + 6 < end) p.place(x, 0)
                }
            }
        }
    }
}

/**
 * How many times parts of the UI were composed (UI rework: the tests' performance budget,
 * RULES 5). Plain counters, a few ints: cheap enough to stay in the app.
 */
internal object UiCounters {
    @Volatile var waterfall = 0
    /** RxModel: changes handed to the UI thread, and the UI-thread runs that applied them. */
    @Volatile var rxPosts = 0
    @Volatile var rxDispatches = 0
    /** RxModel: new status objects (each one recomposes the status card). */
    @Volatile var rxStatus = 0
}
