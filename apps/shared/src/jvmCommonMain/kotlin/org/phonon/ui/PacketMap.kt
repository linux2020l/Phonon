package org.phonon.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import kotlin.math.ceil
import kotlin.math.max
import kotlin.math.min

/**
 * One part's packets (ROADMAP 21, the packet map), in either style (Settings):
 *  - "bars": one thin strip, a slice per packet;
 *  - "grid": classic squares that wrap, sized to fit: as big as 14 dp while the part fits in
 *    4 lines, smaller down to 5 dp for more packets.
 * Too many packets for the room (thousands): neighbours share a cell, coloured by the share
 * that is done (the author: a compressed map, for the strip and the squares alike).
 * [color] gives a cell's colour for the packets from..until (one, or a group).
 */
@Composable
fun PacketCells(n: Int, grid: Boolean, color: (from: Int, until: Int) -> Color, modifier: Modifier = Modifier) {
    val count = n.coerceAtLeast(1)
    if (!grid) {
        Canvas(modifier.fillMaxWidth().height(12.dp)) {
            // at least 3 px per cell; more packets than that: grouped
            val group = max(1, ceil(count / (size.width / 3f)).toInt())
            val cells = (count + group - 1) / group
            val w = size.width / cells
            for (c in 0 until cells) {
                val from = c * group
                drawRect(color(from, min(count, from + group)), Offset(c * w, 0f),
                    Size((w - (if (w > 4f) 1f else 0f)).coerceAtLeast(1f), size.height))
            }
        }
        return
    }
    BoxWithConstraints(modifier.fillMaxWidth()) {
        val density = LocalDensity.current
        val width = with(density) { maxWidth.toPx() }
        val (maxCell, minCell) = with(density) { 14.dp.toPx() to 5.dp.toPx() }
        // the biggest square that keeps the part within 4 lines
        val cell = (width * 4f / count).coerceIn(minCell, maxCell)
        val gap = if (cell > with(density) { 8.dp.toPx() }) with(density) { 2.dp.toPx() } else with(density) { 1.dp.toPx() }
        val perLine = max(1, (width / (cell + gap)).toInt())
        val group = max(1, ceil(count / (perLine * 4f)).toInt())       // still too many: grouped
        val cells = (count + group - 1) / group
        val lines = (cells + perLine - 1) / perLine
        Canvas(Modifier.fillMaxWidth().height(with(density) { (lines * (cell + gap)).toDp() })) {
            for (c in 0 until cells) {
                val from = c * group
                drawRect(color(from, min(count, from + group)),
                    Offset((c % perLine) * (cell + gap), (c / perLine) * (cell + gap)), Size(cell, cell))
            }
        }
    }
}

/** The colour of a share [done] (0..1) of a group: empty .. full, in between a mix. */
fun shareColor(empty: Color, full: Color, done: Float): Color =
    if (done >= 1f) full else if (done <= 0f) empty else lerp(empty, full, 0.25f + 0.6f * done)
