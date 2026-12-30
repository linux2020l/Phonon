package org.phonon.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.foundation.border
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.PointMode
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.phonon.app.ConstellationView
import org.phonon.app.CoreModems
import java.util.Locale

/** [c] put before the blocks shown; another modem's points, or none, start anew. */
internal fun withNewest(shown: List<ConstellationView>, c: ConstellationView): List<ConstellationView> = when {
    c.symbols != null -> listOf(c)                           // an M-FSK block: its map alone
    c.points.isEmpty() -> emptyList()
    c == shown.firstOrNull() -> shown                        // (a preamble between two blocks: nothing new)
    c.modem != shown.firstOrNull()?.modem -> listOf(c)
    else -> listOf(c, shown[0])
}

/**
 * Where a coordinate [v] (1000 = the outermost ideal point) of a grid of [levels] lies on the
 * plot, -1 (one edge) to 1 (the other). The outermost points keep half a grid step around
 * them, as the inner ones have: QPSK's clouds ran out of the panel when every modulation had
 * the same margin (the author, 2026-12-05). A point still further out is drawn on the edge.
 */
internal fun onPlot(v: Float, levels: Int): Float = (v / 1000f * (levels - 1) / levels).coerceIn(-1f, 1f)

/** The modulation in a modem's name: "ultra-16qam" -> 16QAM, "air-1024qam-lo64" -> 1024QAM. */
internal fun modulationOf(modem: String): String = modemParts(modem).getOrElse(1) { modem }.uppercase()

/** A modem's name in its parts, the profile first: "air-1024qam-lo64" -> air, 1024qam, lo64.
 *  Some profiles have a "-" of their own: "ultra-room-qpsk" -> "ultra room", qpsk (the core's table knows them). */
internal fun modemParts(modem: String): List<String> {
    val profile = CoreModems.facts(modem)?.profile.orEmpty()
    return if (profile.isEmpty()) modem.split('-') else listOf(profile.replace('-', ' ')) + modem.removePrefix("$profile-").split('-')
}

/**
 * The receive screen's panel: the waterfall or the constellation (Settings; a tap switches).
 * The waterfall is always laid out and only not drawn under the constellation, so the panel
 * has the same size either way and nothing on the screen moves.
 */
@Composable
internal fun ScopePanel(s: Settings, modifier: Modifier = Modifier, compact: Boolean = false, height: Dp? = null) {
    // switched on (here or in Settings): the last block's points at once, not with the next block
    LaunchedEffect(s.constellation) { if (s.constellation) RxModel.refreshConstellation() }
    // chosen by hand, or for a moment after a reception
    val points = s.constellation || (s.constellationAfter && RxModel.peek.on)
    Box(modifier.clip(RoundedCornerShape(10.dp)).clickable(onClickLabel = tr("Switch waterfall / constellation")) {
        // a tap always shows the other one; away from the points it also keeps them away
        // until the next transmission (an M-FSK live map would bring them back at once)
        if (points) RxModel.peek.dismiss() else RxModel.peek.hide()
        SettingsStore.update { it.copy(constellation = !points) }
    }) {
        Waterfall(RxModel.waterfall, s, Modifier.drawWithContent { if (!points) drawContent() }, compact, height)
        if (points) Constellation(RxModel.constellation, Modifier.matchParentSize(), s.colours)
        // the last M-FSK block's errors, in the waterfall's top corner (the bottom has the kHz axis)
        else RxModel.mfskErrors?.let { e ->
            Text(modulationOf(e.modem) + " · " + trf("%d/%d wrong (%.1f %%)", e.wrong, e.symbols, e.percent),
                Modifier.align(Alignment.TopEnd).padding(8.dp).clip(RoundedCornerShape(4.dp))
                    .background(androidx.compose.ui.graphics.Color(0xB0000000)).padding(horizontal = 5.dp, vertical = 2.dp),
                fontSize = 11.sp, color = androidx.compose.ui.graphics.Color.White, maxLines = 1)
        }
    }
}

/** The points alone, beside a waterfall (the link's screen): asked for while they are seen. */
@Composable
internal fun PointsPanel(modifier: Modifier, colours: String) {
    androidx.compose.runtime.DisposableEffect(Unit) { RxModel.pointsSeen++; RxModel.refreshConstellation(); onDispose { RxModel.pointsSeen-- } }
    Constellation(RxModel.constellation, modifier.clip(RoundedCornerShape(10.dp)).border(1.dp, LocalSignal.current.scopeLine, RoundedCornerShape(10.dp)), colours)
}

/** Point numbers by how bright they are drawn, faintest first (a few draw calls a block, not one a point). */
internal const val SHADES = 5

/**
 * The [n] points of a block sorted into [SHADES] by the decoder's trust in them: a carrier in an
 * echo's fade throws its points far out, and drawn like the others they hid the grid the decoder
 * reads well (the author, 2026-12-28). No [trust] given: all bright.
 */
internal fun shades(n: Int, trust: ByteArray): List<List<Int>> {
    val by = List(SHADES) { ArrayList<Int>() }
    for (i in 0 until n) by[trust.getOrNull(i)?.let { (it.toInt() and 255) * SHADES / 256 } ?: (SHADES - 1)] += i
    return by
}

/** The ideal grid, the block before (pale) and the newest one (bright). */
@Composable
private fun Constellation(blocks: List<ConstellationView>, modifier: Modifier, colours: String) {
    val sig = LocalSignal.current
    blocks.firstOrNull()?.symbols?.let { ToneErrorsChart(blocks[0].modem, it, modifier); return }
    Box(modifier.background(sig.scope).padding(6.dp)) {
        val c = blocks.firstOrNull()
        if (c == null) {
            Text(tr("Points come with each received block (M-FSK: its errors by tone; not for FSK4, analog, ML and SSTV)"),
                Modifier.align(Alignment.Center), fontSize = 12.sp, color = sig.scopeFg, textAlign = TextAlign.Center)
            return@Box
        }
        // (sorted once a block, not at every drawing)
        val sorted = remember(blocks) { blocks.map { shades(it.points.size / 2, it.trustBytes()) } }
        Canvas(Modifier.fillMaxSize()) {
            val levels = 1 shl maxOf(1, c.bpc / 2)
            val half = minOf(size.width, size.height) / 2
            // in the middle (the author, 2026-12-20: shifted right for the label, it left the
            // panel's left part empty; the label now lies over the top-left corner). QAM square,
            // so its clouds keep their shape; BPSK, a line, across the panel's whole width
            val hx = if (c.bpc == 1) size.width / 2 else half
            fun at(re: Float, im: Float) = Offset(center.x + hx * onPlot(re, levels), center.y - half * onPlot(im, levels))
            val axis = List(levels) { -1000f + 2000f * it / (levels - 1) }
            // (from 256QAM on the grid would hide the points)
            if (c.bpc == 1) for (v in axis) drawCircle(sig.scopeFg, 4.dp.toPx(), at(v, 0f), alpha = 0.5f,
                style = androidx.compose.ui.graphics.drawscope.Stroke(1f))
            else if (levels <= 8) for (v in axis) {
                // (the waterfall's grid colour could hardly be seen here; the author, 2026-12-05)
                drawLine(sig.scopeFg, at(v, -9999f), at(v, 9999f), 1.dp.toPx(), alpha = 0.35f)
                drawLine(sig.scopeFg, at(-9999f, v), at(9999f, v), 1.dp.toPx(), alpha = 0.35f)
            }
            for ((i, b) in blocks.withIndex().reversed()) {
                val p = b.points
                for ((shade, of) in sorted[i].withIndex()) if (of.isNotEmpty())
                    drawPoints(of.map { at(p[2 * it].toFloat(), p[2 * it + 1].toFloat()) }, PointMode.Points,
                        sig.phosphor, 1.5.dp.toPx(), StrokeCap.Round,
                        alpha = (if (i == 0) 0.9f else 0.25f) * (0.1f + 0.9f * shade / (SHADES - 1)))
            }
        }
        Text(modulationOf(c.modem) + (c.snrDb?.let { String.format(Locale.US, "\n%.1f dB", it) } ?: ""),
            fontSize = 10.sp, lineHeight = 13.sp, color = sig.scopeFg)
    }
}

/** A decoded M-FSK block's symbol errors: [wrong] of [symbols] (the code put them right). */
data class MfskErrors(val modem: String, val wrong: Int, val symbols: Int) {
    val percent: Double get() = 100.0 * wrong / maxOf(symbols, 1)
}

/** One bar of [toneErrors]: tones [lo]..[hi] (inclusive), symbols sent on them, how many were picked wrong. */
data class ToneBar(val lo: Int, val hi: Int, val sent: Int, val wrong: Int) {
    val rate: Float get() = if (sent == 0) 0f else wrong.toFloat() / sent
}

/**
 * A decoded block's errors by the tone that was SENT, in at most [maxBars] bars (neighbouring
 * tones merged: fsk256's 256 tones would be under 1 dp each). A tone that fails more than the
 * others says where the channel is weak: a speaker's roll-off at the low tones, an echo or a
 * notch at one frequency (DESIGN E75: fsk16's low tones were 12.5 dB down on the laptop).
 */
internal fun toneErrors(m: org.phonon.app.SymbolMapView, maxBars: Int = 64): List<ToneBar> {
    if (m.tones <= 0 || !m.decoded) return emptyList()
    val per = (m.tones + maxBars - 1) / maxBars
    val sent = IntArray(m.tones); val wrong = IntArray(m.tones)
    for ((p, k) in m.sent.withIndex()) if (k in 0 until m.tones) {
        sent[k]++
        if (m.picked.getOrNull(p) != k) wrong[k]++
    }
    return (0 until m.tones step per).map { lo ->
        val hi = minOf(lo + per, m.tones) - 1
        ToneBar(lo, hi, (lo..hi).sumOf { sent[it] }, (lo..hi).sumOf { wrong[it] })
    }
}

/**
 * A decoded M-FSK block's errors by tone (the author, 2026-12-21, in place of the symbol map,
 * which was hard to read): one bar a tone (or a few merged), lowest tone on the left, its
 * height the share of the symbols sent on it that the hard decision got wrong. Shown only
 * when the panel is switched to it by hand.
 */
@Composable
private fun ToneErrorsChart(modem: String, m: org.phonon.app.SymbolMapView, modifier: Modifier) {
    val sig = LocalSignal.current
    val n = maxOf(m.symbols, m.picked.size)
    val bars = androidx.compose.runtime.remember(m) { toneErrors(m) }
    androidx.compose.foundation.layout.Column(modifier.background(sig.scope).padding(6.dp)) {
        Text(modulationOf(modem) + " · " + if (!m.decoded) trf("symbol %d of %d · decoding at the end", m.picked.size, n)
            else trf("%d of %d symbols wrong (%.1f %%)", m.wrong, n, 100.0 * m.wrong / maxOf(n, 1)) + " · " + tr("by tone"),
            fontSize = 10.sp, lineHeight = 13.sp, color = sig.scopeFg, maxLines = 1)
        if (bars.isEmpty()) return@Column
        // the scale: the worst tone's share, rounded up to 10 %, at least 10 % (a clean block
        // does not blow 1 error up to the full height)
        val top = maxOf(0.1f, kotlin.math.ceil(bars.maxOf { it.rate } * 10f) / 10f)
        // (one line for the scale and the direction: the phone's panel is ~170 dp high)
        Text(trf("top %d %%", (top * 100).toInt()) + " · " + tr("tones: low → high"),
            fontSize = 10.sp, lineHeight = 13.sp, color = sig.scopeFg.copy(alpha = 0.7f), maxLines = 1,
            overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
        Canvas(Modifier.fillMaxSize().padding(top = 3.dp)) {
            val bw = size.width / bars.size
            val red = androidx.compose.ui.graphics.Color(0xFFFF4D4D)
            drawLine(sig.scopeFg, Offset(0f, size.height - 0.5f), Offset(size.width, size.height - 0.5f), 1f, alpha = 0.5f)
            for ((i, b) in bars.withIndex()) {
                val x = i * bw + bw * 0.1f
                if (b.sent == 0) {
                    // (no symbol went out on it: a dot on the floor, not a clean bar)
                    drawCircle(sig.scopeFg, 1.5.dp.toPx(), Offset(x + bw * 0.4f, size.height - 2.dp.toPx()), alpha = 0.4f)
                    continue
                }
                val h = (b.rate / top).coerceIn(0f, 1f) * size.height
                // a tone with no error: a thin green line on the floor, so every tone is seen
                if (b.wrong == 0) drawRect(sig.phosphor, Offset(x, size.height - 2.dp.toPx()),
                    androidx.compose.ui.geometry.Size(bw * 0.8f, 2.dp.toPx()), alpha = 0.7f)
                else drawRect(red, Offset(x, size.height - h), androidx.compose.ui.geometry.Size(bw * 0.8f, h), alpha = 0.85f)
            }
        }
    }
}
