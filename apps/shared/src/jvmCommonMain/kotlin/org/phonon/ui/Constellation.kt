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
        RxModel.peek.hide()                                  // a tap always shows the other one
        SettingsStore.update { it.copy(constellation = !points) }
    }) {
        Waterfall(RxModel.waterfall, s, Modifier.drawWithContent { if (!points) drawContent() }, compact, height)
        if (points) Constellation(RxModel.constellation, Modifier.matchParentSize())
    }
}

/** The ideal grid, the block before (pale) and the newest one (bright). */
@Composable
private fun Constellation(blocks: List<ConstellationView>, modifier: Modifier) {
    val sig = LocalSignal.current
    Box(modifier.background(sig.scope).padding(6.dp)) {
        val c = blocks.firstOrNull()
        if (c == null) {
            Text(tr("Points come with each received block (not for FSK, analog, ML and SSTV)"),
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
