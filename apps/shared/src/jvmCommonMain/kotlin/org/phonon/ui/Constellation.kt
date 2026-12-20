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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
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
internal fun modulationOf(modem: String): String = modem.split('-').getOrElse(1) { modem }.uppercase()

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
    }
}

/** The ideal grid, the block before (pale) and the newest one (bright). */
@Composable
private fun Constellation(blocks: List<ConstellationView>, modifier: Modifier, colours: String) {
    val sig = LocalSignal.current
    blocks.firstOrNull()?.symbols?.let { SymbolMap(blocks[0].modem, it, modifier, colours); return }
    Box(modifier.background(sig.scope).padding(6.dp)) {
        val c = blocks.firstOrNull()
        if (c == null) {
            Text(tr("Points come with each received block (M-FSK: its symbol map; not for FSK4, analog, ML and SSTV)"),
                Modifier.align(Alignment.Center), fontSize = 12.sp, color = sig.scopeFg, textAlign = TextAlign.Center)
            return@Box
        }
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
                drawPoints(List(p.size / 2) { at(p[2 * it].toFloat(), p[2 * it + 1].toFloat()) }, PointMode.Points,
                    sig.phosphor, 1.5.dp.toPx(), StrokeCap.Round, alpha = if (i == 0) 0.9f else 0.25f)
            }
        }
        Text(modulationOf(c.modem) + (c.snrDb?.let { String.format(Locale.US, "\n%.1f dB", it) } ?: ""),
            fontSize = 10.sp, lineHeight = 13.sp, color = sig.scopeFg)
    }
}

/**
 * A decoded M-FSK block's symbols (the author, 2026-12-20; as DESIGN E75's marked
 * spectrograms): time left to right one column a symbol, tones bottom to top, the power of
 * each tone in each symbol in the waterfall's colours. The marks, only where the receiver
 * picked wrong (the code put it right: the block decoded): a blue ring on the tone sent, a
 * red cross on the tone picked; cyan lines around the Costas arrays. One picture a block:
 * the cells drawn once into a bitmap.
 */
@Composable
private fun SymbolMap(modem: String, m: org.phonon.app.SymbolMapView, modifier: Modifier, colours: String) {
    val sig = LocalSignal.current
    val n = maxOf(m.symbols, m.picked.size)
    val bitmap = androidx.compose.runtime.remember(m, colours) {
        val lv = m.levelBytes()
        val pal = WaterfallModel.palette(colours)
        val px = org.phonon.app.Pixels(maxOf(n, 1), maxOf(m.tones, 1))
        // pixel (symbol, tone): tone 0 at the bottom; symbols not here yet stay dark
        px.argb.fill(pal[0])
        val have = minOf(n, lv.size / maxOf(m.tones, 1))
        for (p in 0 until have) for (k in 0 until m.tones)
            px.argb[(m.tones - 1 - k) * n + p] = pal[lv[p * m.tones + k].toInt() and 0xFF]
        org.phonon.app.PlatformImages.imageBitmap(px)
    }
    // the label on its own line above the map (over the map it hid the top tones)
    androidx.compose.foundation.layout.Column(modifier.background(sig.scope).padding(6.dp)) {
        val w = m.wrong
        Text(modulationOf(modem) + " · " + if (!m.decoded) trf("symbol %d of %d · decoding at the end", m.picked.size, n)
            else trf("%d of %d symbols wrong (%.1f %%)", w, n, 100.0 * w / maxOf(n, 1)),
            fontSize = 10.sp, lineHeight = 13.sp, color = sig.scopeFg, maxLines = 1)
        Canvas(Modifier.fillMaxSize().padding(top = 3.dp)) {
            if (n == 0 || m.tones == 0) return@Canvas
            drawImage(bitmap, dstSize = androidx.compose.ui.unit.IntSize(size.width.toInt(), size.height.toInt()),
                filterQuality = androidx.compose.ui.graphics.FilterQuality.None)
            val cw = size.width / n
            val ch = size.height / m.tones
            fun at(p: Int, k: Int) = Offset((p + 0.5f) * cw, size.height - (k + 0.5f) * ch)
            val cyan = androidx.compose.ui.graphics.Color(0xFF4DD0E1)
            for (a in m.arrays) for (x in listOf(a, a + 7)) {
                drawLine(cyan, Offset(x * cw, 0f), Offset(x * cw, size.height), 1f, alpha = 0.6f)
            }
            // marks only where something is to see: a right symbol is its bright cell already
            // (the author, 2026-12-20: a ring on each of fsk16's 538 symbols was too dense)
            // (the author, 2026-12-20: 1.5-4 dp marks could hardly be seen on fsk16's <1 dp columns)
            val r = (minOf(cw, ch) * 0.45f).coerceIn(4.dp.toPx(), 6.dp.toPx())
            if (!m.decoded) {
                // arriving: the raw picks where a column is wide enough to show them (amber:
                // green dots would hide in the green cells), and where the audio is now
                if (cw >= 3.dp.toPx()) {
                    val amber = androidx.compose.ui.graphics.Color(0xFFFFC14D)
                    for ((p, k) in m.picked.withIndex()) drawCircle(amber, minOf(r * 0.5f, cw * 0.45f), at(p, k), alpha = 0.9f)
                }
                val x = m.picked.size * cw
                drawLine(sig.scopeFg, Offset(x, 0f), Offset(x, size.height), 1.dp.toPx(), alpha = 0.9f)
                return@Canvas
            }
            val stroke = androidx.compose.ui.graphics.drawscope.Stroke(2.dp.toPx())
            val blue = androidx.compose.ui.graphics.Color(0xFF4D8BFF)
            val red = androidx.compose.ui.graphics.Color(0xFFFF4D4D)
            val wrong = (0 until n).filter { p -> m.picked.getOrElse(p) { m.sent[p] } != m.sent[p] }
            // a pale red column behind each wrong symbol, at least 2 dp wide: seen at a glance
            // even where the rings and crosses of neighbours overlap
            val bw = maxOf(cw, 2.dp.toPx())
            for (p in wrong) drawRect(red, Offset((p + 0.5f) * cw - bw / 2, 0f),
                androidx.compose.ui.geometry.Size(bw, size.height), alpha = 0.3f)
            for (p in wrong) {
                val s = m.sent[p]; val k = m.picked[p]
                drawCircle(blue, r, at(p, s), style = stroke)
                val c = at(p, k); val d = r * 0.8f
                drawLine(red, Offset(c.x - d, c.y - d), Offset(c.x + d, c.y + d), 2.dp.toPx())
                drawLine(red, Offset(c.x - d, c.y + d), Offset(c.x + d, c.y - d), 2.dp.toPx())
            }
        }
    }
}
