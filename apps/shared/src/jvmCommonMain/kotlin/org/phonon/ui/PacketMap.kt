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
 * The strip with too many packets for a cell each (under 4 px): solid, each packet at its
 * place, runs of one colour joined. The squares with too many for 4 lines: neighbours share
 * a cell, coloured by the share that is done (the author: a compressed map).
 * [color] gives a cell's colour for the packets from..until (one, or a group).
 * [split] (K, 0 = none): a gap before packet K, so the source packets and the fountain
 * repair packets after them read as two runs (the author, 2026-12-14); grouped, the gap
 * stands before the cell holding packet K.
 */
@Composable
fun PacketCells(n: Int, grid: Boolean, color: (from: Int, until: Int) -> Color, modifier: Modifier = Modifier,
                split: Int = 0) {
    val count = n.coerceAtLeast(1)
    // the cell (after grouping) the gap stands before, or -1
    fun splitCell(group: Int) = if (split in 1 until count) split / group else -1
    if (!grid) {
        Canvas(modifier.fillMaxWidth().height(12.dp)) { drawPacketStrip(0f, size.width, count, split, color = color) }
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
        // the gap before packet K: one empty slot in the flow of squares
        val sc = splitCell(group)
        val slots = cells + if (sc > 0) 1 else 0
        val lines = (slots + perLine - 1) / perLine
        Canvas(Modifier.fillMaxWidth().height(with(density) { (lines * (cell + gap)).toDp() })) {
            for (c in 0 until cells) {
                val from = c * group
                val slot = c + if (sc in 1..c) 1 else 0
                drawRect(color(from, min(count, from + group)),
                    Offset((slot % perLine) * (cell + gap), (slot / perLine) * (cell + gap)), Size(cell, cell))
            }
        }
    }
}

/** One part's packets as a strip from [x0], [width] wide, [height] high from the top
 *  (PacketCells' strip; the receive status card draws all parts in one canvas with it). A
 *  gap before packet [split] (K, 0 = none); returns the gap's centre x (NaN: no gap). */
fun androidx.compose.ui.graphics.drawscope.DrawScope.drawPacketStrip(
    x0: Float, width: Float, n: Int, split: Int, height: Float = size.height,
    color: (from: Int, until: Int) -> Color): Float {
    val count = n.coerceAtLeast(1)
    val gap = if (split in 1 until count) 3.dp.toPx() else 0f
    val w = (width - gap) / count
    fun x(i: Int) = x0 + i * w + if (split in 1..i) gap else 0f
    if (w >= SOLID_BELOW_PX) {
        // room for each packet: a cell each, a 1 px line between them
        for (i in 0 until count) drawRect(color(i, i + 1), Offset(x(i), 0f), Size(w - 1f, height))
    } else {
        // too many to tell apart (the author, 2026-12-14: the strip split into a fine comb):
        // each packet at its exact place, no lines between, neighbours of the same colour drawn
        // as one run, so what arrived reads as a solid bar and a missing packet as a thin
        // grey gap
        var i = 0
        while (i < count) {
            val c = color(i, i + 1)
            var j = i + 1
            while (j < count && j != split && color(j, j + 1) == c) j++
            drawRect(c, Offset(x(i), 0f), Size(x(j - 1) + w - x(i), height))
            i = j
        }
    }
    return if (gap > 0f) x0 + split * w + gap / 2 else Float.NaN
}

/** Below this many pixels per packet the strip is drawn solid (PacketCells). */
private const val SOLID_BELOW_PX = 4f

/** The colour of a share [done] (0..1) of a group: empty .. full, in between a mix. */
fun shareColor(empty: Color, full: Color, done: Float): Color =
    if (done >= 1f) full else if (done <= 0f) empty else lerp(empty, full, 0.25f + 0.6f * done)
