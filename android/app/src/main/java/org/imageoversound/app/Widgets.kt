package org.imageoversound.app

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExposedDropdownMenuBox
import androidx.compose.material3.ExposedDropdownMenuDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.MenuAnchorType
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.dp
import kotlin.math.max

/** A labelled drop-down list: options are (value, text). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun <T> Dropdown(label: String, options: List<Pair<T, String>>, selected: T,
                 onSelect: (T) -> Unit, enabled: Boolean = true) {
    var open by remember { mutableStateOf(false) }
    val text = options.firstOrNull { it.first == selected }?.second ?: selected.toString()
    ExposedDropdownMenuBox(expanded = open, onExpandedChange = { if (enabled) open = it }) {
        OutlinedTextField(
            value = text, onValueChange = {}, readOnly = true, enabled = enabled,
            label = { Text(label) }, singleLine = true,
            trailingIcon = { ExposedDropdownMenuDefaults.TrailingIcon(expanded = open) },
            modifier = Modifier.menuAnchor(MenuAnchorType.PrimaryNotEditable).fillMaxWidth())
        ExposedDropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            options.forEach { (value, t) ->
                DropdownMenuItem(text = { Text(t) }, onClick = { onSelect(value); open = false })
            }
        }
    }
}

/** label  [-]  value  [+] */
@Composable
fun Stepper(label: String, value: Int, range: IntRange, onChange: (Int) -> Unit,
            step: Int = 1, enabled: Boolean = true) {
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Text(label, Modifier.weight(1f))
        OutlinedButton(onClick = { onChange(max(range.first, value - step)) },
            enabled = enabled && value > range.first) { Text("−") }
        Text("$value", Modifier.width(56.dp).padding(horizontal = 8.dp),
            style = MaterialTheme.typography.titleMedium)
        OutlinedButton(onClick = { onChange(minOf(range.last, value + step)) },
            enabled = enabled && value < range.last) { Text("+") }
    }
}

@Composable
fun LabeledSlider(label: String, value: Float, range: ClosedFloatingPointRange<Float>,
                  onChange: (Float) -> Unit, format: (Float) -> String) {
    Column(Modifier.fillMaxWidth()) {
        Text("$label: ${format(value)}")
        Slider(value = value, onValueChange = onChange, valueRange = range)
    }
}

/** One row of the packet map (see PacketMap). */
data class MapRow(val obj: Int, val label: String, val k: Int, val n: Int)

enum class Cell { PENDING, DONE, ON_AIR }

private val rowColors = listOf(0xFF2A78D6, 0xFF1BAF7A, 0xFFEB6834, 0xFF8A5CD6,
    0xFFD6A12A, 0xFFD65C8A, 0xFF2AB3D6, 0xFF6B8F2A).map { Color(it) }

/**
 * Packet map, as in the desktop app: a row per object (picture, tile,
 * preview), a cell per packet: the K source packets, a gap, the repair
 * packets. Grey = not yet, colour = sent / received (lighter: repair),
 * orange = on air now. Any K cells of a row complete it.
 */
@Composable
fun PacketMap(rows: List<MapRow>, cells: Map<Pair<Int, Int>, Cell>) {
    if (rows.isEmpty()) {
        Text("no packets yet", style = MaterialTheme.typography.bodySmall)
        return
    }
    Column(Modifier.fillMaxWidth()) {
        rows.forEachIndexed { r, row ->
            val color = rowColors[r % rowColors.size]
            val done = (0 until row.n).count { cells[row.obj to it] == Cell.DONE }
            Text("${row.label}  $done/${row.n} (K ${row.k})", style = MaterialTheme.typography.bodySmall)
            BoxWithConstraints(Modifier.fillMaxWidth()) {
                val cellDp = 11.dp
                val gapDp = 2.dp
                val perLine = max(8, ((maxWidth.value) / (cellDp.value + gapDp.value)).toInt())
                val slots = row.n + 1
                val lines = (slots + perLine - 1) / perLine
                Canvas(Modifier.fillMaxWidth().height((cellDp + gapDp) * lines)) {
                    val c = cellDp.toPx()
                    val g = gapDp.toPx()
                    for (esi in 0 until row.n) {
                        val slot = if (esi >= row.k) esi + 1 else esi
                        val x = (slot % perLine) * (c + g)
                        val y = (slot / perLine) * (c + g)
                        val fill = when (cells[row.obj to esi]) {
                            Cell.ON_AIR -> Color(0xFFFF9D00)
                            Cell.DONE -> if (esi >= row.k) color.copy(alpha = 0.55f) else color
                            else -> Color(0x33808080)
                        }
                        drawRect(fill, Offset(x, y), Size(c, c))
                        drawRect(color, Offset(x, y), Size(c, c), style = Stroke(1f))
                    }
                }
            }
            Spacer(Modifier.height(6.dp))
        }
    }
}
