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
 * The receive screen's panel: the waterfall or the constellation (Settings; a tap switches).
 * The waterfall is always laid out and only not drawn under the constellation, so the panel
 * has the same size either way and nothing on the screen moves.
 */
@Composable
internal fun ScopePanel(s: Settings, modifier: Modifier = Modifier, compact: Boolean = false, height: Dp? = null) {
    Box(modifier.clip(RoundedCornerShape(10.dp)).clickable(onClickLabel = tr("Switch waterfall / constellation")) {
        RxModel.constellation = emptyList()                  // (points from before the last switch are old)
        SettingsStore.update { it.copy(constellation = !it.constellation) }
    }) {
        Waterfall(RxModel.waterfall, s, Modifier.drawWithContent { if (!s.constellation) drawContent() }, compact, height)
        if (s.constellation) Constellation(RxModel.constellation, Modifier.matchParentSize())
    }
}

/** The ideal grid, the block before (pale) and the newest one (bright). */
@Composable
private fun Constellation(blocks: List<ConstellationView>, modifier: Modifier) {
    val sig = LocalSignal.current
    Box(modifier.background(sig.scope).padding(6.dp)) {
        val c = blocks.firstOrNull()
        if (c == null) {
            Text(tr("Points come with each received block (not for FSK, analog, neural and SSTV)"),
                Modifier.align(Alignment.Center), fontSize = 12.sp, color = sig.scopeFg, textAlign = TextAlign.Center)
            return@Box
        }
        Canvas(Modifier.fillMaxSize()) {
            // the outermost ideal points at 80 % of the half side: room for the noise around them
            val unit = minOf(size.width, size.height) / 2 * 0.8f / 1000
            fun at(re: Float, im: Float) = Offset(center.x + re * unit, center.y - im * unit)
            val levels = 1 shl maxOf(1, c.bpc / 2)
            val axis = List(levels) { -1000f + 2000f * it / (levels - 1) }
            // (from 256QAM on the grid would hide the points)
            if (c.bpc == 1) for (v in axis) drawCircle(sig.scopeFg, 4.dp.toPx(), at(v, 0f), alpha = 0.5f,
                style = androidx.compose.ui.graphics.drawscope.Stroke(1f))
            else if (levels <= 8) for (v in axis) {
                drawLine(sig.scopeLine, at(v, -1200f), at(v, 1200f))
                drawLine(sig.scopeLine, at(-1200f, v), at(1200f, v))
            }
            for ((i, b) in blocks.withIndex().reversed()) {
                val p = b.points
                drawPoints(List(p.size / 2) { at(p[2 * it].toFloat(), p[2 * it + 1].toFloat()) }, PointMode.Points,
                    sig.phosphor, 1.5.dp.toPx(), StrokeCap.Round, alpha = if (i == 0) 0.9f else 0.25f)
            }
        }
        Text(c.modem.substringAfter('-').uppercase() + (c.snrDb?.let { String.format(Locale.US, "\n%.1f dB", it) } ?: ""),
            fontSize = 10.sp, lineHeight = 13.sp, color = sig.scopeFg)
    }
}
