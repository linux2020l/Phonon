package org.phonon.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.LocalMinimumInteractiveComponentSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/*
 * Desktop widgets (the author, 2026-11-29: the PC app looked like a phone app stretched to a
 * window). A mouse needs no 48 dp touch targets, so the PC screens use these: 30-32 dp rows,
 * 13 sp text, labels to the left of their controls (a form), flat bordered panels instead
 * of cards, small tab strips instead of big segmented buttons. The phone keeps Widgets.kt.
 */

/** The PC app (not Android, whose VM is Dalvik / ART): the desktop layouts are for a mouse
 *  only, a tablet's wide window keeps the touch layout. */
val isDesktop: Boolean = !System.getProperty("java.vm.name", "").contains("Dalvik", ignoreCase = true)

/** Everything inside: no 48 dp minimum touch size (checkboxes, radio buttons, sliders). */
@Composable
fun CompactUi(content: @Composable () -> Unit) =
    CompositionLocalProvider(LocalMinimumInteractiveComponentSize provides Dp.Unspecified, content = content)

private val small = PaddingValues(horizontal = 14.dp, vertical = 0.dp)

/** A button 32 dp high; primary = filled, else outlined. [others]: the texts it shows in
 *  other states (its width fits them all: StableText). */
@Composable
fun DeskButton(text: String, onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true,
               primary: Boolean = false, color: Color? = null, others: List<String> = emptyList()) {
    val shape = RoundedCornerShape(6.dp)
    if (primary || color != null) Button(onClick, modifier.height(32.dp), enabled, shape = shape, contentPadding = small,
        colors = if (color != null) ButtonDefaults.buttonColors(containerColor = color) else ButtonDefaults.buttonColors()) {
        StableText(text, others, 13.sp)
    } else OutlinedButton(onClick, modifier.height(32.dp), enabled, shape = shape, contentPadding = small) {
        StableText(text, others, 13.sp)
    }
}

/** A flat panel with a thin border and an optional small heading (the PC's group box). */
@Composable
fun Panel(title: String?, modifier: Modifier = Modifier, trailing: @Composable RowScope.() -> Unit = {},
          content: @Composable ColumnScope.() -> Unit) {
    Column(modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp)).background(MaterialTheme.colorScheme.surface)
        .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(8.dp)).padding(10.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (title != null) Row(verticalAlignment = Alignment.CenterVertically) {
            Text(title, Modifier.weight(1f), fontSize = 12.sp, fontWeight = FontWeight.SemiBold,
                color = MaterialTheme.colorScheme.onSurfaceVariant)
            trailing()
        }
        content()
    }
}

/** A form row: the label in a fixed column on the left, the control(s) on the right. */
@Composable
fun FormRow(label: String, labelWidth: Dp = 108.dp, content: @Composable RowScope.() -> Unit) {
    Row(Modifier.fillMaxWidth().height(32.dp), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(label, Modifier.width(labelWidth), fontSize = 13.sp, color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 1, overflow = TextOverflow.Ellipsis)
        content()
    }
}

/** A drop-down list 30 dp high (no floating label: the form row names it). */
@Composable
fun <T> DeskSelect(options: List<Pair<T, String>>, selected: T, onSelect: (T) -> Unit,
                   modifier: Modifier = Modifier, enabled: Boolean = true) {
    var open by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(6.dp)
    Box(modifier) {
        Row(Modifier.fillMaxWidth().height(30.dp).clip(shape)
            .border(1.dp, MaterialTheme.colorScheme.outline.copy(alpha = if (enabled) 0.6f else 0.25f), shape)
            .clickable(enabled) { open = true }.padding(horizontal = 10.dp),
            verticalAlignment = Alignment.CenterVertically) {
            Text(options.firstOrNull { it.first == selected }?.second ?: selected.toString(), Modifier.weight(1f),
                fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis,
                color = MaterialTheme.colorScheme.onSurface.copy(alpha = if (enabled) 1f else 0.4f))
            Text("▾", fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        DropdownMenu(open, { open = false }) {
            options.forEach { (v, text) ->
                DropdownMenuItem({ Text(text, fontSize = 13.sp) }, { onSelect(v); open = false },
                    modifier = Modifier.height(32.dp))
            }
        }
    }
}

/** A small tab strip (one choice of a few): the selected one filled. */
@Composable
fun <T> DeskTabs(options: List<Pair<T, String>>, selected: T, onSelect: (T) -> Unit, modifier: Modifier = Modifier) {
    val shape = RoundedCornerShape(6.dp)
    Row(modifier.clip(shape).background(MaterialTheme.colorScheme.surfaceVariant).padding(2.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp)) {
        options.forEach { (v, text) ->
            val sel = v == selected
            Box(Modifier.clip(RoundedCornerShape(5.dp))
                .background(if (sel) MaterialTheme.colorScheme.primaryContainer else Color.Transparent)
                .clickable { onSelect(v) }.padding(horizontal = 12.dp, vertical = 5.dp)) {
                Text(text, fontSize = 13.sp, maxLines = 1, fontWeight = if (sel) FontWeight.SemiBold else FontWeight.Normal,
                    color = if (sel) MaterialTheme.colorScheme.onPrimaryContainer else MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

/** A checkbox with its text, the whole row clickable. */
@Composable
fun DeskCheck(text: String, checked: Boolean, onChange: (Boolean) -> Unit, note: String? = null) {
    Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(6.dp)).clickable { onChange(!checked) }.height(30.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Checkbox(checked, onChange)
        Text(text, fontSize = 13.sp)
        if (note != null) Text(note, fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** A slider in a form row with its value on the right. */
@Composable
fun RowScope.DeskSlider(value: Float, range: ClosedFloatingPointRange<Float>, shown: String, steps: Int = 0,
                        onChange: (Float) -> Unit) {
    Slider(value, onChange, Modifier.weight(1f).height(24.dp), valueRange = range, steps = steps)
    Text(shown, Modifier.width(48.dp), fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
}

/** A "⋮" button with a menu of (text, enabled, action). */
@Composable
fun MoreMenu(items: List<Triple<String, Boolean, () -> Unit>>) {
    var open by remember { mutableStateOf(false) }
    Box {
        DeskButton("⋮", { open = true }, Modifier.width(40.dp))
        DropdownMenu(open, { open = false }) {
            items.forEach { (text, enabled, action) ->
                DropdownMenuItem({ Text(text, fontSize = 13.sp) }, { open = false; action() }, enabled = enabled,
                    modifier = Modifier.height(32.dp))
            }
        }
    }
}
