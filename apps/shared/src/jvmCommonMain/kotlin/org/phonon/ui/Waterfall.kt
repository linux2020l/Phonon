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
import androidx.compose.runtime.remember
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

/** How long a band stays after a transmission that was not received whole (20 s, the
 *  author 2026-12-18): long enough for the next block of a weak M-FSK signal, short enough
 *  that a signal that is really gone frees the view soon. */
const val FAILED_HOLD_NS = 20_000_000_000L

/** Whether a preamble event marked "postamble" may set the Auto band: an M-FSK modem's
 *  last block (its header says "last") comes BEFORE the transmission's end, and a short
 *  text is a single such block, so its band counts; OFDM's postamble is the header repeated
 *  AFTER the end and must not zoom again. M-FSK = the header's modem (its summary starts
 *  with the name) is fsk16 / fsk64 / fsk256, or their ultra-* and room-* variants; QPSK ×N comes in such blocks too. */
fun postambleZooms(header: String?): Boolean =
    header?.substringBefore(',')?.trim()?.let { TxModel.fecFixed(it) } == true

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
 *
 * Band zoom (ROADMAP "Waterfall band zoom", Settings.waterfallBand): Full = 0-24 kHz as
 * before; Auto = the band of the transmission being received ([autoBand], set by RxModel
 * from the core's preamble event or an SSTV start, cleared at its end; a transmission that
 * ended without being received whole keeps it [FAILED_HOLD_NS] more, since a weak signal
 * that lost two M-FSK blocks in a row "ends" while it still goes on) plus a margin;
 * in a two-way link by radio or by ultrasound the link's band ([linkBand]) from its start to its end;
 * Manual = the user's from-to. A narrower band takes a longer FFT ([View.of]), so each
 * column still gets at least one bin of its own. Only the picture zooms: the receiver
 * always decodes the whole band (no settings on RX).
 */
class WaterfallModel(val cols: Int = 480, val rows: Int = 160) {
    /** What the picture shows: [lo]..[hi] Hz with an FFT of [n]; [auto] = zoomed by Auto. */
    data class View(val lo: Double, val hi: Double, val n: Int, val auto: Boolean = false) {
        val full get() = lo <= 0.0 && hi >= 24000.0

        companion object {
            const val MAX_N = 8192

            /** The view for these settings and the received band (null: none now). */
            fun of(s: Settings, band: DoubleArray?, cols: Int): View {
                val (lo, hi, auto) = when (s.waterfallBand) {
                    "auto" -> band?.let {
                        // the margin: 15 % of the band on each side (at least 100 Hz), so its
                        // edges and the tuning offset are seen
                        val m = maxOf(0.15 * (it[1] - it[0]), 100.0)
                        Triple(maxOf(0.0, it[0] - m), minOf(24000.0, it[1] + m), true)
                    } ?: Triple(0.0, 24000.0, false)
                    "manual" -> {
                        val a = s.zoomFromHz.coerceIn(0, 24000).toDouble()
                        val b = s.zoomToHz.coerceIn(0, 24000).toDouble()
                        if (b - a >= 200) Triple(a, b, false) else Triple(0.0, 24000.0, false)
                    }
                    else -> Triple(0.0, 24000.0, false)
                }
                // the FFT: the user's size, longer while the bins are wider than a column
                // (narrow + margin, 2.9 kHz on 480 columns: 8192, 5.9 Hz a bin, 171 ms window)
                var n = s.fftSize
                while (n < MAX_N && 48000.0 / n > (hi - lo) / cols) n *= 2
                return View(lo, hi, n, auto)
            }
        }
    }

    /** The band Auto zooms to, Hz [lo, hi]; null = none (full). Written by RxModel. */
    @Volatile var autoBand: DoubleArray? = null

    /** System.nanoTime() after which [autoBand] no longer shows (a held band, [zoomEnd]). */
    @Volatile private var autoBandUntil: Long = Long.MAX_VALUE

    /** A transmission's band: shown until it ends (no earlier hold applies to it). */
    fun zoomAuto(band: DoubleArray) {
        autoBandUntil = Long.MAX_VALUE
        autoBand = band
    }

    /** The transmission ended: received whole, the full band at once; else its band stays
     *  [holdNs] more (a new transmission's band replaces it before). */
    fun zoomEnd(ok: Boolean, now: Long = System.nanoTime(), holdNs: Long = FAILED_HOLD_NS) {
        if (ok) autoBand = null else autoBandUntil = now + holdNs
    }

    /** The band of the two-way link we are in, Hz [lo, hi]: known from its start and the same until its end, so the picture stays
     *  still while frames and data come and go (the author, 2026-12-31). null: no link, or by air. Written by LinkModel. */
    @Volatile var linkBand: DoubleArray? = null

    /** The band shown at [now] (null: full). */
    fun autoBandAt(now: Long): DoubleArray? = linkBand ?: autoBand?.takeIf { now < autoBandUntil }

    /** The view of the rows shown; read by the axis (a change redraws it). */
    var view by androidx.compose.runtime.mutableStateOf(View(0.0, 24000.0, 2048))
        private set
    private var newView = false                 // the next row sets the noise floor at once (a new band)

    private val img = IntArray(cols * rows) { BLANK }
    private var top = 0                         // ring of rows: the index of the newest row
    private var ring = DoubleArray(0)           // ring of samples: the last n heard
    private var pos = 0                         // where the next sample goes = the oldest one
    private var have = 0
    private var sinceRow = 0
    // the last HISTORY samples as 16-bit (0.8 MB, 8 s): a new band draws the rows on the
    // screen again from them, so a zoom shows the signal at once, its start included, instead
    // of an empty picture that fills a row at a time (live 2026-12-20: zoomed at +5.5 s, full
    // only at +12 s, i.e. with the first block). Bounded: older rows of a slow speed stay blank.
    private val hist = ShortArray(HISTORY)
    private var histPos = 0                     // where the next sample goes
    private var histHave = 0                    // samples in hist (at most HISTORY)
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
        val v = View.of(s, autoBandAt(System.nanoTime()), cols)
        val hop = 48000 / s.waterfallRowsPerS.coerceIn(1, 100)
        var changed = false
        if (v != view) {
            val band = v.lo != view.lo || v.hi != view.hi
            view = v
            if (ring.size != v.n) setup(v.n)
            // another scale: the old rows would be read at the wrong frequencies, so they are
            // drawn again from the samples heard
            if (band) { redraw(s, hop); changed = true }
        }
        val n = v.n
        if (ring.size != n) setup(n)
        var i = 0
        while (i + 1 < pcm.size) {
            val x = (pcm[i].toInt() and 0xFF) or (pcm[i + 1].toInt() shl 8)
            hist[histPos] = x.toShort()
            if (++histPos == HISTORY) histPos = 0
            if (histHave < HISTORY) histHave++
            ring[pos] = x / 32768.0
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
        rowOfRe(s)
    }

    /** A new band: the picture cleared, then every row it can hold drawn again from [hist],
     *  oldest first, at the times the rows came (the last one [sinceRow] samples ago, one
     *  every [hop]); the ring refilled with the newest samples, so the next row follows on.
     *  Once per band change: at most [rows] FFTs. */
    private fun redraw(s: Settings, hop: Int) {
        img.fill(BLANK)
        newView = true                          // the first row drawn sets the noise floor
        val n = ring.size
        val end = histHave - sinceRow           // samples up to the last row, counted in hist
        val count = if (end < n) 0 else minOf(rows, (end - n) / hop + 1)
        for (age in count - 1 downTo 0) {
            // this row's window: n samples ending `sinceRow + age * hop` before the newest
            val start = histPos - sinceRow - age * hop - n
            for (k in 0 until n) { re[k] = histAt(start + k) / 32768.0 * win[k]; im[k] = 0.0 }
            rowOfRe(s)
        }
        // the ring = the newest n samples (oldest at pos = 0)
        val m = minOf(n, histHave)
        for (k in 0 until n) ring[k] = if (k < n - m) 0.0 else histAt(histPos - n + k) / 32768.0
        pos = 0; have = m
    }

    private fun histAt(i: Int): Short = hist[((i % HISTORY) + HISTORY) % HISTORY]

    /** One row from the windowed samples in [re] (im = 0): the FFT, dB per column, the colours. */
    private fun rowOfRe(s: Settings) {
        val n = ring.size
        fft(re, im, cosT, sinT)
        // dB per column: the strongest bin in each column's slice of the view's band (full:
        // 0..n/2, the same slices as before the zoom)
        val full = n.toDouble() * n / 4
        val k0 = (view.lo * n / 48000).toInt()
        val span = minOf((view.hi * n / 48000).toInt(), n / 2) - k0
        for (c in 0 until cols) {
            val a = k0 + c * span / cols
            val b = max(a + 1, k0 + (c + 1) * span / cols)
            var m = 1e-20
            for (k in a until b) m = max(m, re[k] * re[k] + im[k] * im[k])
            db[c] = 10 * log10(m / full)
        }
        db.copyInto(sorted); sorted.sort()
        // the noise floor, slowly; at once in a new view (a longer FFT puts less noise in a bin)
        floor = if (newView) sorted[cols / 5] else floor + 0.05 * (sorted[cols / 5] - floor)
        newView = false
        top = (top - 1 + rows) % rows
        val pal = palette(s.waterfallColours, Look.of(s.look))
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
        if (v != bitmapVersion || bitmap == null) {
            val old = bitmap
            bitmap = PlatformImages.imageBitmap(pixels()); bitmapVersion = v
            // (0.3 MB, 20 times a second; a frame recorded with it keeps its own hold on the pixels)
            old?.let(PlatformImages::release)
        }
        return bitmap!!
    }

    /** The newest row's spectrum, copied under the lock (the work thread writes it). */
    @Synchronized
    fun spectrumNow(): DoubleArray = spectrum.copyOf()

    companion object {
        /** Samples kept for [redraw] (0.8 MB as 16-bit): 160 rows at 20 rows a second (the
         *  default speed, 8 s) plus the oldest row's own window (the largest FFT). */
        const val HISTORY = 160 * 2400 + View.MAX_N
        /** Where no sound has come yet: black, as no signal is in every palette. */
        const val BLANK = 0xFF000000.toInt()
        private val cache = java.util.concurrent.ConcurrentHashMap<String, IntArray>()

        /** 256 colours from no signal to a strong one ([Settings.waterfallColours]). */
        fun palette(name: String, look: Look = Look.Phosphor): IntArray = cache.getOrPut(if (name == "theme") "theme ${look.id}" else name) {
            val scope = parts(look.scope); val glow = parts(look.glow); val bright = parts(look.bright)
            fun mix(a: List<Double>, b: List<Double>, k: Double) = Triple(a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k)
            IntArray(256) { i ->
                val v = i / 255.0
                val (r, g, b) = when (name) {
                    "grey" -> Triple(v, v, v)
                    // the scope's black -> the look's own colour -> nearly white
                    "theme" -> if (v < 0.5) mix(scope, glow, v / 0.5) else mix(glow, bright, (v - 0.5) / 0.5)
                    else -> when {            // black -> blue -> cyan -> yellow -> red
                        v < 0.25 -> Triple(0.0, 0.0, v / 0.25)
                        v < 0.5 -> Triple(0.0, (v - 0.25) / 0.25, 1.0)
                        v < 0.75 -> Triple((v - 0.5) / 0.25, 1.0, 1 - (v - 0.5) / 0.25)
                        else -> Triple(1.0, 1 - (v - 0.75) / 0.25, 0.0)
                    }
                }
                (0xFF shl 24) or ((r * 255).toInt() shl 16) or ((g * 255).toInt() shl 8) or (b * 255).toInt()
            }
        }

        private fun parts(rgb: Long) = listOf(16, 8, 0).map { ((rgb shr it) and 255) / 255.0 }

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
        val view = m.view                         // (a change of band: the title and the axis again)
        val ax = remember(view.lo, view.hi) { Axis.of(view.lo, view.hi) }
        if (!compact) Text(trf("SPECTRUM · %s–%s kHz · newest on top", Axis.khz(view.lo), Axis.khz(view.hi)) +
            (if (view.auto) " · " + tr("auto zoom") else ""), fontSize = 10.sp, color = sig.scopeFg)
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
            for (f in ax.ticks) if (f > 0.0 && f < 1.0) {     // a grid line at each inner label
                val x = size.width * f.toFloat()
                drawLine(sig.scopeLine, Offset(x, 0f), Offset(x, size.height))
            }
        }
        // each label under its grid line (full: 0, 4 ... 20), "24 kHz" ending at the right edge.
        // A plain Layout, not BoxWithConstraints: the lamp strip beside the waterfall asks for
        // intrinsic sizes, which BoxWithConstraints cannot give (it crashed the phone app)
        androidx.compose.ui.layout.Layout({
            ax.labels.forEach { Text(it, fontSize = 10.sp, color = sig.scopeFg) }
        }, Modifier.fillMaxWidth()) { measurables, c ->
            val ps = measurables.map { it.measure(c.copy(minWidth = 0)) }
            val w = c.maxWidth
            val last = ps.size - 1                     // the right edge's label ("24 kHz")
            layout(w, ps.maxOf { it.height }) {
                val end = w - ps[last].width           // where it starts
                ps.forEachIndexed { i, p ->
                    val f = ax.ticks.getOrElse(i) { 1.0 }
                    val x = when { i == last -> end; f <= 0.0 -> 0; else -> (w * f).toInt() - p.width / 2 }
                    // a narrow screen: a label that would run into the right one is left out
                    if (i == last || (x >= 0 && x + p.width + 6 < end)) p.place(x, 0)
                }
            }
        }
    }
}

/**
 * The waterfall's frequency axis for [lo]..[hi] Hz: [labels] in kHz at [ticks] (0..1 across
 * the width), the last one the right edge with "kHz". The step is the smallest of 100 Hz ..
 * 4 kHz that gives at most 6 parts, so the full band keeps its 0, 4 ... 20, "24 kHz".
 */
data class Axis(val ticks: List<Double>, val labels: List<String>) {
    companion object {
        private val STEPS = listOf(100.0, 200.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0)

        fun of(lo: Double, hi: Double): Axis {
            val span = hi - lo
            val step = STEPS.firstOrNull { span / it <= 6 } ?: 4000.0
            val ticks = ArrayList<Double>()
            val labels = ArrayList<String>()
            var k = kotlin.math.ceil(lo / step - 1e-9) + 0.0   // (+ 0.0: no "-0" label)
            while (k * step < hi - 0.5 * step) {     // none too near the right edge's label
                ticks.add((k * step - lo) / span); labels.add(khz(k * step)); k++
            }
            ticks.add(1.0); labels.add(khz(hi) + " kHz")
            return Axis(ticks, labels)
        }

        /** Hz as kHz: "4", "1.5", "0.25", "2.93" (at most two decimals, no trailing zeros). */
        fun khz(hz: Double): String {
            val s = String.format(java.util.Locale.US, "%.2f", hz / 1000)
            return s.trimEnd('0').trimEnd('.')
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
