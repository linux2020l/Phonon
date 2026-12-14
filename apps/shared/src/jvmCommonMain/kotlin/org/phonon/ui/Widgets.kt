package org.phonon.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExposedDropdownMenuBox
import androidx.compose.material3.ExposedDropdownMenuDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.MenuAnchorType
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** The small building blocks of every screen (the mockup's .card, .sw, .seg, select). */

/** A card with a small heading (the mockup's `.card` + `.h`). */
@Composable
fun Section(title: String?, modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    Card(modifier.fillMaxWidth(), colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface)) {
        Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            if (title != null) Text(title.uppercase(), fontSize = 11.sp, fontWeight = FontWeight.SemiBold,
                letterSpacing = 0.8.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
            content()
        }
    }
}

/** A switch with a title and a line of explanation. */
@Composable
fun SwitchRow(title: String, sub: String?, checked: Boolean, onChange: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.bodyLarge)
            if (sub != null) Text(sub, style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Switch(checked = checked, onCheckedChange = onChange)
    }
}

/** One choice of a few, side by side (the mockup's `.seg`). */
@Composable
fun <T> Segmented(label: String?, options: List<Pair<T, String>>, selected: T, onSelect: (T) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        if (label != null) Text(label, style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant)
        SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
            options.forEachIndexed { i, (v, text) ->
                SegmentedButton(selected = v == selected, onClick = { onSelect(v) },
                    shape = SegmentedButtonDefaults.itemShape(i, options.size)) { Text(text, maxLines = 1) }
            }
        }
    }
}

/** A drop-down list (the mockup's select). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun <T> Dropdown(label: String, options: List<Pair<T, String>>, selected: T, onSelect: (T) -> Unit,
                 enabled: Boolean = true) {
    var open by remember { mutableStateOf(false) }
    ExposedDropdownMenuBox(expanded = open && enabled, onExpandedChange = { if (enabled) open = it }) {
        OutlinedTextField(options.firstOrNull { it.first == selected }?.second ?: selected.toString(), {},
            readOnly = true, enabled = enabled, label = { Text(label) }, singleLine = true,
            trailingIcon = { ExposedDropdownMenuDefaults.TrailingIcon(open) },
            modifier = Modifier.fillMaxWidth().menuAnchor(MenuAnchorType.PrimaryNotEditable, enabled))
        ExposedDropdownMenu(expanded = open && enabled, onDismissRequest = { open = false }) {
            options.forEach { (v, text) ->
                DropdownMenuItem(text = { Text(text) }, onClick = { onSelect(v); open = false })
            }
        }
    }
}

/** A slider with its value shown after the label. */
@Composable
fun LabeledSlider(label: String, value: Float, range: ClosedFloatingPointRange<Float>, steps: Int = 0,
                  shown: (Float) -> String, onChange: (Float) -> Unit) {
    Column {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            Text(label, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Text(shown(value), style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.SemiBold)
        }
        Slider(value, onChange, valueRange = range, steps = steps)
    }
}

/**
 * A button's text that changes with the state (Record / Stop recording): as wide as the
 * widest of [others] too, so what stands beside the button does not jump (RULES 5).
 */
@Composable
fun StableText(text: String, others: List<String>, fontSize: androidx.compose.ui.unit.TextUnit = androidx.compose.ui.unit.TextUnit.Unspecified) {
    Box(contentAlignment = Alignment.Center) {
        others.forEach { Text(it, Modifier.alpha(0f).clearAndSetSemantics {}, fontSize = fontSize, maxLines = 1) }
        Text(text, fontSize = fontSize, maxLines = 1)
    }
}

/** For a text field with a label: empty it is 67 dp high, with text 64, and what stands below
 *  jumped at the first letter. */
val fieldHeight = Modifier.heightIn(min = 68.dp)

/** A short explanation under a control. */
@Composable
fun Hint(text: String) {
    Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

/** A small tag on a picture (the transmit preview's "RX PREVIEW" and size, the receive
 *  picture's caption and Save): white on a dark see-through box, the same on any picture
 *  and in any theme (the author, 2026-12-15: the theme-coloured boxes were too big and the
 *  text sometimes merged with the picture). [onClick]: a button, a little larger to tap. */
@Composable
fun PicTag(text: String, modifier: Modifier = Modifier, onClick: (() -> Unit)? = null) {
    val shape = androidx.compose.foundation.shape.RoundedCornerShape(4.dp)
    var m = modifier.padding(4.dp).clip(shape).background(androidx.compose.ui.graphics.Color.Black.copy(alpha = 0.6f))
    if (onClick != null) m = m.clickable(onClick = onClick)
    Text(text, fontSize = if (onClick != null) 12.sp else 9.sp, lineHeight = if (onClick != null) 14.sp else 11.sp,
        color = androidx.compose.ui.graphics.Color.White,
        modifier = m.padding(horizontal = if (onClick != null) 10.dp else 5.dp, vertical = if (onClick != null) 6.dp else 2.dp))
}