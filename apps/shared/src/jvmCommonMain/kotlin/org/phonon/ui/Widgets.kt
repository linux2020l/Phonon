package org.phonon.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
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

/**
 * The small building blocks of every screen, in UI v2's look (ui2/Kit2.kt: an instrument
 * panel; the author 2026-12-20: every screen in v2's style). The screens call these, so the
 * look changes here, in one place.
 */

/** A card with a small heading (Kit2's Card2: a thin line, 14 dp corners). */
@Composable
fun Section(title: String?, modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) =
    org.phonon.ui2.Card2(title, modifier, content = content)

/** A switch with a title and a line of explanation; the switch on the right (Kit2's track). */
@Composable
fun SwitchRow(title: String, sub: String?, checked: Boolean, onChange: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth().heightIn(min = 44.dp).clickable { onChange(!checked) }, verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Column(Modifier.weight(1f)) {
            Text(title)
            if (sub != null) Text(sub, fontSize = 13.sp, lineHeight = 17.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        org.phonon.ui2.SwitchTrack(checked)
    }
}

/** One choice of a few, side by side (Kit2's Seg2), with a small label above. */
@Composable
fun <T> Segmented(label: String?, options: List<Pair<T, String>>, selected: T, onSelect: (T) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        if (label != null) Text(label, fontSize = 13.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
        org.phonon.ui2.Seg2(options, selected, onSelect)
    }
}

/** Buttons in v2's look, drop-in for Material's (same parameters the screens use): 12 dp
 *  corners, the word semi-bold; outlined = Kit2's plain button (raised, a thin line). */
private val BTN_SHAPE = androidx.compose.foundation.shape.RoundedCornerShape(12.dp)

@Composable
fun AppButton(onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true,
              shape: androidx.compose.ui.graphics.Shape = BTN_SHAPE,
              colors: androidx.compose.material3.ButtonColors = androidx.compose.material3.ButtonDefaults.buttonColors(),
              contentPadding: androidx.compose.foundation.layout.PaddingValues = androidx.compose.material3.ButtonDefaults.ContentPadding,
              content: @Composable androidx.compose.foundation.layout.RowScope.() -> Unit) =
    androidx.compose.material3.Button(onClick, modifier, enabled, shape, colors, contentPadding = contentPadding) {
        androidx.compose.material3.ProvideTextStyle(androidx.compose.ui.text.TextStyle(fontWeight = FontWeight.SemiBold)) { content() }
    }

@Composable
fun AppOutlinedButton(onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true,
                      shape: androidx.compose.ui.graphics.Shape = BTN_SHAPE,
                      colors: androidx.compose.material3.ButtonColors? = null,
                      contentPadding: androidx.compose.foundation.layout.PaddingValues = androidx.compose.material3.ButtonDefaults.ContentPadding,
                      content: @Composable androidx.compose.foundation.layout.RowScope.() -> Unit) {
    val c = MaterialTheme.colorScheme
    androidx.compose.material3.OutlinedButton(onClick, modifier, enabled, shape,
        colors ?: androidx.compose.material3.ButtonDefaults.outlinedButtonColors(containerColor = c.surfaceVariant,
            contentColor = c.onSurface, disabledContainerColor = c.surfaceVariant),
        border = androidx.compose.foundation.BorderStroke(1.dp, c.outline.copy(alpha = if (enabled) 1f else 0.5f)),
        contentPadding = contentPadding) {
        androidx.compose.material3.ProvideTextStyle(androidx.compose.ui.text.TextStyle(fontWeight = FontWeight.SemiBold)) { content() }
    }
}

@Composable
fun AppTextButton(onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true,
                  content: @Composable androidx.compose.foundation.layout.RowScope.() -> Unit) =
    androidx.compose.material3.TextButton(onClick, modifier, enabled, BTN_SHAPE, content = content)

/** A drop-down list (the mockup's select). [disabled]: options that are listed but cannot be chosen, with the reason. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun <T> Dropdown(label: String, options: List<Pair<T, String>>, selected: T, onSelect: (T) -> Unit,
                 enabled: Boolean = true, disabled: Map<T, String> = emptyMap()) {
    var open by remember { mutableStateOf(false) }
    val measurer = androidx.compose.ui.text.rememberTextMeasurer()
    val style = androidx.compose.material3.LocalTextStyle.current
    androidx.compose.foundation.layout.BoxWithConstraints {
        // The field draws its value on one line and cuts it hard ("Microphone mode" showed a half
        // letter): shorten it to what fits, with "…". The room is the width less the field's start
        // padding and its arrow (~16 + 56 dp).
        val room = with(androidx.compose.ui.platform.LocalDensity.current) { (maxWidth - 72.dp).roundToPx() }.coerceAtLeast(20)
        val full = options.firstOrNull { it.first == selected }?.second ?: selected.toString()
        val value = remember(full, room, style) {
            val r = measurer.measure(full, style, maxLines = 1, softWrap = false, overflow = androidx.compose.ui.text.style.TextOverflow.Clip,
                constraints = androidx.compose.ui.unit.Constraints(maxWidth = room))
            if (!r.hasVisualOverflow) full else full.take((r.getOffsetForPosition(androidx.compose.ui.geometry.Offset(room - 12f, 1f)) - 1).coerceAtLeast(1)).trimEnd() + "…"
        }
        ExposedDropdownMenuBox(expanded = open && enabled, onExpandedChange = { if (enabled) open = it }) {
            OutlinedTextField(value, {},
                readOnly = true, enabled = enabled, label = { Text(label) }, singleLine = true,
                trailingIcon = { ExposedDropdownMenuDefaults.TrailingIcon(open) }, shape = BTN_SHAPE,
                modifier = Modifier.fillMaxWidth().menuAnchor(MenuAnchorType.PrimaryNotEditable, enabled))
            ExposedDropdownMenu(expanded = open && enabled, onDismissRequest = { open = false }) {
                options.forEach { (v, text) ->
                    // a choice that cannot be made is shown greyed with its reason under it
                    val why = disabled[v]
                    DropdownMenuItem(text = { Column { Text(text)
                        if (why != null) Text(why, style = MaterialTheme.typography.labelSmall) } },
                        onClick = { onSelect(v); open = false }, enabled = why == null)
                }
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
fun Hint(text: String) = org.phonon.ui2.Sub(text)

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

/** A video chosen as the file: made small for the chosen modem, it plays at the receiver while it still arrives. Its first
 *  frame below. */
@Composable
internal fun MovieChoice() {
    val t = TxModel
    val p = t.movieDone
    val ivf = t.file?.takeIf { org.phonon.app.MovieMaker.isMade(t.fileName) }
    if (t.canMakeMovie()) Segmented(null, listOf("usual" to tr("Balanced"), "sharp" to tr("Sharper"), "smooth" to tr("Smoother")), t.movieLook) {
        if (p == null) t.movieLook = it
    }
    if (p != null) Text(trf("Making the video: %d %%", (p * 100).toInt()), fontSize = 13.sp)
    else if (t.canMakeMovie() && !t.movieIsMade()) AppOutlinedButton(onClick = { t.makeMovie() }) {
        Text(if (ivf == null) tr("Make a small video that plays while it arrives") else trf("Make it again for %s", t.modem))
    }
    if (t.movieNote.isNotEmpty()) Text(t.movieNote, fontSize = 13.sp)
    val first = firstFrame() ?: return
    androidx.compose.foundation.Image(first, null, Modifier.heightIn(max = 260.dp).aspectRatio(first.width.toFloat() / first.height),
        contentScale = androidx.compose.ui.layout.ContentScale.FillBounds, filterQuality = androidx.compose.ui.graphics.FilterQuality.Medium)
}

/** The camera's picture where a photo's is ([box]), then how it is sent. It is only seen until Transmit is pressed (CameraModel). */
@Composable
internal fun androidx.compose.foundation.layout.ColumnScope.CameraPart(box: Modifier) {
    val t = TxModel
    val c = CameraModel
    androidx.compose.runtime.DisposableEffect(Unit) { c.show(); onDispose { c.hide() } }
    val sig = LocalSignal.current
    androidx.compose.foundation.layout.Box(box.clip(androidx.compose.foundation.shape.RoundedCornerShape(10.dp)).background(sig.scope), contentAlignment = Alignment.Center) {
        val f = c.frame
        if (f != null) androidx.compose.foundation.Image(f, null, Modifier.fillMaxSize(), contentScale = androidx.compose.ui.layout.ContentScale.Fit,
            filterQuality = androidx.compose.ui.graphics.FilterQuality.Medium)
        else if (c.ready || c.note.isEmpty()) Text(tr("Opening the camera…"), color = sig.scopeFg)
        else AppOutlinedButton(onClick = { c.show() }) { Text(tr("Open the camera")) }
        PicTag(if (c.on) tr("ON AIR") else tr("PREVIEW"), Modifier.align(Alignment.BottomStart))
    }
    Text(c.note, fontSize = 13.sp, minLines = 2)
    // (what is on air stays as it began)
    Column(Modifier.alpha(if (c.on) 0.38f else 1f)) {
        Segmented(null, listOf("usual" to tr("Balanced"), "sharp" to tr("Sharper"), "smooth" to tr("Smoother")), t.movieLook) { if (!c.on) t.movieLook = it }
        Segmented(tr("Delay"), listOf("short" to tr("Small"), "usual" to tr("Moderate"), "long" to tr("Large")), SettingsStore.current.liveDelay) { v ->
            if (!c.on) SettingsStore.update { it.copy(liveDelay = v) }
        }
    }
    Hint(tr("No sound. Goes on until Stop. A longer delay: a better picture, and an echo spoils less."))
}

/** The first frame of the video that is the chosen file, as it is now: the large one, then the small one made of it. */
@Composable
private fun firstFrame(): androidx.compose.ui.graphics.ImageBitmap? {
    val maker = org.phonon.app.MovieMaker
    val file = TxModel.file?.takeIf { maker.isMovie(TxModel.fileName) || maker.isMade(TxModel.fileName) }
    var shown by remember { mutableStateOf<androidx.compose.ui.graphics.ImageBitmap?>(null) }
    androidx.compose.runtime.LaunchedEffect(file) {
        val name = TxModel.fileName
        // (a video it cannot read says so when it is to be made)
        shown = file?.let { kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
            runCatching { maker.first(it, name) }.onFailure { e -> org.phonon.app.AppLog.event("video: ${e.message}") }.getOrNull()
        } }?.let(org.phonon.app.PlatformImages::imageBitmap)
    }
    return shown
}
