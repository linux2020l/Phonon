package org.phonon.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.ui.text.drawText
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.animation.core.animateFloat
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import java.util.Locale

/**
 * Transmit (the mockup's txScreen): where the sound goes (presets), what to send, how it
 * looks to the receiver, the modem by family with its airtime for THIS content, then
 * Build / Transmit, Send more, Stop, Save WAV. A phone: one column; a wide window: three panes.
 */
@Composable
fun TransmitScreen(wide: Boolean) {
    val t = TxModel
    // the test card until something is picked
    LaunchedEffect(Unit) {
        if (t.sizeIdx < 0) t.sizeIdx = t.defaultSize
        if (t.image == null) t.autoCard = true
    }
    LaunchedEffect(t.sizeIdx, t.autoCard, t.edit, t.editing) { t.followCard() }
    // the content follows its settings at once (encoding one picture is quick); the pause
    // makes a burst of changes cost one encode. Not while the crop editor is open (UI rework
    // C3): the picture is encoded once, after Done, with the frame chosen there
    LaunchedEffect(t.content, t.image, t.file, t.text, t.voice, t.edit, t.stamp(), t.sizeIdx, t.mode, t.quality.toInt(), t.grey, t.modem, t.playing, t.editing) {
        if (t.editing) return@LaunchedEffect
        delay(300)
        t.rememberPicture()     // (after the pause: a slider drag writes Settings once)
        t.encode()
    }
    // the signal follows too (stability plan E3), once the content is encoded: its plan
    // takes milliseconds. A passphrase waits for a longer pause (its key derivation is slow).
    LaunchedEffect(t.key(), t.encodeVersion, t.encoding, t.playing, SettingsStore.current.buildEncrypted, t.editing) {
        if (t.editing) return@LaunchedEffect
        delay(if (t.encrypt) 1000 else 300)
        t.autoBuild()
    }
    TxWarning()
    if (wide && isDesktop) TransmitDesktop()
    else if (wide) Panes(true, { TxRecent(); QueuePanel(false); TxContent(true) }, { TxModems() }, { TxActions(); TxPacketMap(); TxAdvanced() })
    else TransmitPhone()
}

/** Before a transmission that would not be heard (TxModel.soundWarning): say why, then
 *  send anyway or not. */
@Composable
private fun TxWarning() {
    val t = TxModel
    val (text, go) = t.pendingWarning ?: return
    androidx.compose.material3.AlertDialog(onDismissRequest = { t.pendingWarning = null },
        title = { Text(tr("Transmit?")) }, text = { Text(text) },
        confirmButton = { androidx.compose.material3.TextButton(onClick = { t.pendingWarning = null; go() }) { Text(tr("Send anyway")) } },
        dismissButton = { androidx.compose.material3.TextButton(onClick = { t.pendingWarning = null }) { Text(tr("Cancel")) } })
}

/** The output on the phone's transmit tab (the PC has it in its toolbar). The list is read
 *  again after each transmission and each time the tab opens (a headset or a USB cable
 *  comes and goes); a saved output that is not there now stays shown, marked. */
@Composable
private fun TxOutput() {
    val t = TxModel
    val s = SettingsStore.current
    val outputs = remember(t.playing) { org.phonon.app.AudioDevices.outputs().map { it.label } }
    val shown = if (s.outputDevice in outputs) outputs else outputs + s.outputDevice
    Dropdown(tr("Output"), shown.map { it to (if (it in outputs) it else trf("%s (not connected)", it)) }, s.outputDevice,
        { v -> SettingsStore.update { it.copy(outputDevice = v) } })
}

/** The phone's one column, without the effects above (LayoutStabilityTest draws it alone).
 *  Transmit, Send more / Stop and the packet strip are in a bar pinned at the bottom (the
 *  author, 2026-12-15), so the packet map is no longer in the column. */
@Composable
internal fun TransmitPhone() =
    PhonePanes({ TxBar() }) { TxRecent(); QueuePanel(false); TxContent(); TxModems(); TxActions(bar = true); TxAdvanced() }

/** Transmit, with its airtime beside the word ("~42 s", the chosen modem's, known before
 *  the build); Build / Preparing while those are what the button does. */
@Composable
private fun TransmitButton(modifier: Modifier) {
    val t = TxModel
    val (label, usable) = t.mainButton()
    val air = (t.airtimes[t.modem] ?: t.airtime).takeIf { it > 0 }
    Button(onClick = { t.mainAction() }, enabled = usable, modifier = modifier.height(56.dp)) {
        Text(label, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
        if (air != null) Text("  ~" + airtimeText(air), fontSize = 14.sp, maxLines = 1)
    }
}

/** Stop, with how far the transmission got (text only: no fill in the button, the author). */
@Composable
private fun StopButton(modifier: Modifier) {
    val t = TxModel
    val total = if (t.playingAirtime > 0) t.playingAirtime else t.airtime
    Button(onClick = { t.stop() }, modifier = modifier.height(56.dp),
        colors = ButtonDefaults.buttonColors(containerColor = LocalSignal.current.bad)) {
        Text(tr("Stop"), fontSize = 17.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
        if (total > 0) Text("  " + airtimeText(minOf(t.position, total)) + " / " + airtimeText(total), fontSize = 14.sp, maxLines = 1)
    }
}

/** The phone's bottom bar: the packet strip ("K/N" marks, as on the receiver), then
 *  Transmit and Send more side by side; while sending they are one Stop, after it two again. */
@Composable
private fun TxBar() {
    val t = TxModel
    TxPacketStrip()
    if (t.playing) StopButton(Modifier.fillMaxWidth())
    else Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        TransmitButton(Modifier.weight(1f))
        OutlinedButton(onClick = { t.play(more = true) }, enabled = t.upToDate() && t.speakerFree && !t.analogLike,
            modifier = Modifier.height(56.dp), colors = barOutlinedColors()) { Text(tr("Send more"), maxLines = 1) }
    }
}

/** The built signal's packets in one strip, as the receive status card draws them: grey not
 *  sent, green sent, amber on air now, repair packets lighter; "K/N" under each part's gap.
 *  Read while drawing only (the position moves 10 times a second: it redraws, composes
 *  nothing). Empty before a build, so the bar keeps its height. */
@Composable
private fun TxPacketStrip() {
    val t = TxModel
    val sig = LocalSignal.current
    val faint = MaterialTheme.colorScheme.surfaceVariant
    val measurer = androidx.compose.ui.text.rememberTextMeasurer()
    val kColor = MaterialTheme.colorScheme.onSurfaceVariant
    val labels = remember(measurer, kColor) { HashMap<Pair<Int, Int>, androidx.compose.ui.text.TextLayoutResult>() }
    fun label(k: Int, n: Int) = labels.also { if (it.size > 64) it.clear() }.getOrPut(k to n) {
        measurer.measure("$k/$n", androidx.compose.ui.text.TextStyle(fontSize = 9.sp, color = kColor))
    }
    androidx.compose.foundation.Canvas(Modifier.fillMaxWidth().height(24.dp)) {
        val strip = 12.dp.toPx()
        val rows = t.mapRows
        if (rows.isEmpty() || t.editing) { drawRect(faint, size = androidx.compose.ui.geometry.Size(size.width, strip)); return@Canvas }
        val stale = t.builtKey != t.key()
        val pos = if (t.playing && t.moreRound == 0 && !stale) t.position else -1.0
        val state = HashMap<Pair<Int, Int>, Int>()            // 1 sent, 2 on air
        if (pos >= 0) for (b in t.blocks) {
            val c = when { b.end <= pos -> 1; b.start <= pos -> 2; else -> break }
            b.packets.forEach { state[it] = c }
        }
        val dim = if (stale) 0.4f else 1f
        // Send more: each part's repair zone fills by the share of ITS packets of the round
        // already sent (the round's blocks from the core: build_more), amber while one of them
        // is on air. A part the round sends nothing new for stays as the first round left it.
        // obj -> [sent, in the round, on air now]
        val more = HashMap<Int, IntArray>()
        val round = t.playing && t.moreRound > 0 && !stale
        if (round) for (b in t.moreBlocks) {
            val c = when { b.end <= t.position -> 1; b.start <= t.position -> 2; else -> 0 }
            b.packets.forEach { (o, _) ->
                val a = more.getOrPut(o) { IntArray(3) }
                a[1]++
                if (c == 1) a[0]++
                if (c == 2) a[2] = 1
            }
        }
        val between = 4.dp.toPx()
        val room = size.width - between * (rows.size - 1)
        val total = rows.sumOf { it.n.coerceAtLeast(1) }.toFloat()
        val least = minOf(12.dp.toPx(), room / rows.size)
        val spread = room - least * rows.size
        var lastLabelEnd = Float.NEGATIVE_INFINITY
        var x = 0f
        rows.forEach { r ->
            val w = least + spread * r.n.coerceAtLeast(1) / total
            val gapX = drawPacketStrip(x, w, r.n, r.k, strip) { from, until ->
                if (round && from < r.k) return@drawPacketStrip sig.ok      // (sent in the first round)
                if (round) {
                    val a = more[r.obj] ?: return@drawPacketStrip sig.ok.copy(alpha = 0.55f)
                    val front = r.k + a[0].toDouble() / a[1] * (r.n - r.k)
                    return@drawPacketStrip when {
                        until <= front -> sig.ok.copy(alpha = 0.55f)
                        from <= front && a[2] == 1 -> sig.air
                        else -> faint
                    }
                }
                val st = (from until until).map { state[r.obj to it] ?: 0 }
                val c = if (st.any { it == 2 }) sig.air else shareColor(faint, sig.ok, st.count { it == 1 }.toFloat() / st.size)
                (if (from >= r.k && st.any { it != 0 }) c.copy(alpha = 0.55f) else c).let { it.copy(alpha = it.alpha * dim) }
            }
            val l = label(r.k, r.n)
            val lw = l.size.width.toFloat()
            val left = maxOf(gapX - lw / 2, x).coerceAtMost(size.width - lw)
            if (!gapX.isNaN() && left > lastLabelEnd + 2.dp.toPx() && left >= 0f) {
                drawText(l, topLeft = androidx.compose.ui.geometry.Offset(left, strip + 1.dp.toPx()))
                lastLabelEnd = left + lw
            }
            x += w + between
        }
    }
}

/** The last modems used, one tap each (replaced the four "Where the sound goes" presets, the
 *  author 2026-12-05: they got in the way). A fixed grid of [RECENT_COLS] equal places, at
 *  most two rows, small: a modem keeps its place when chosen (TxModel.placeRecent), a long
 *  name is cut with "…". Nothing before the first choice, nothing when Settings turn it off. */
@Composable
private fun TxRecent() {
    val t = TxModel
    val recent = t.recentChoices()
    if (recent.isEmpty()) return
    Section(tr("Recent modems")) {
        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            recent.chunked(RECENT_COLS).forEach { row ->
                Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    row.forEach { m -> RecentCell(m, Modifier.weight(1f)) }
                    // a short last row keeps the places' width
                    repeat(RECENT_COLS - row.size) { Box(Modifier.weight(1f)) }
                }
            }
        }
    }
}

@Composable
private fun RecentCell(m: ModemChoice, modifier: Modifier) {
    val t = TxModel
    val sel = m.id == t.modem
    val ok = t.canCarry(m.id)
    Box(modifier.height(32.dp).clip(RoundedCornerShape(6.dp))
        .background(if (sel) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surfaceVariant)
        .clickable(enabled = ok) {
            t.pick(m.id)
            // its tab in the list below, so the chosen one is seen there (the favourites
            // tab stays when it holds the modem)
            if (t.family != "fav" || m.id !in SettingsStore.current.favourites) t.family = m.family
        }.alpha(if (ok) 1f else 0.38f).padding(horizontal = 6.dp),
        contentAlignment = Alignment.Center) {
        Text(m.shownName("fav"), fontSize = 12.sp, maxLines = 1,
            overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
            fontWeight = if (sel) FontWeight.SemiBold else FontWeight.Normal,
            color = if (sel) MaterialTheme.colorScheme.onPrimaryContainer else MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@OptIn(androidx.compose.foundation.layout.ExperimentalLayoutApi::class)
@Composable
private fun TxContent(wide: Boolean = false) {
    val t = TxModel
    val sig = LocalSignal.current
    Section(null) {
        Segmented(tr("What to send"), listOf("picture" to tr("Picture"), "file" to tr("File"), "text" to tr("Text"), "voice" to tr("Voice")), t.content) { t.content = it }
        if (t.incomingNote.isNotEmpty()) Text(t.incomingNote, fontSize = 13.sp, color = MaterialTheme.colorScheme.error)
        when (t.content) {
            "picture" -> {
                val img = t.image
                if (t.editing && img != null) CropEditor(img)
                else Box((if (wide) Modifier.fillMaxWidth().height(210.dp) else Modifier.fillMaxWidth().aspectRatio(4f / 3f))
                    .clip(RoundedCornerShape(10.dp)).background(sig.scope),
                    contentAlignment = Alignment.Center) {
                    val p = t.preview
                    if (p != null) Image(p, null, Modifier.fillMaxSize(), contentScale = ContentScale.Fit,
                        filterQuality = FilterQuality.Medium)
                    else Text(tr("Pick a picture"), color = sig.scopeFg)
                    PicTag(tr("RX PREVIEW"), Modifier.align(Alignment.BottomStart))
                    if (t.previewPending) PicTag(tr("network preview…"), Modifier.align(Alignment.TopEnd))
                    PicLabel(Modifier.align(Alignment.BottomEnd))
                }
                // (the crop editor is a mode of its own: the buttons that would replace the
                // picture wait until Done / Cancel)
                // the buttons wrap onto a second row on a narrow phone, and Crop is always
                // there (greyed out without a picture): layout check L3, four buttons in one
                // row squeezed Paste into a column of letters and pushed the screen down
                if (!t.editing) FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(onClick = { IncomingContent.pick("image/*") }) {
                        Text(tr("Pick picture"))
                    }
                    TestCardButton { label, action -> OutlinedButton(onClick = action) { Text(label) } }
                    OutlinedButton(onClick = { t.editing = true }, enabled = img != null) {
                        Text(if (t.edit.identity) tr("Crop") else tr("Crop ✓"))
                    }
                    OutlinedButton(onClick = { IncomingContent.paste() }) { Text(tr("Paste")) }
                }
                if (t.modem.endsWith("-ml")) {
                    Dropdown(tr("Size limit"), t.sizeChoices(), t.shownSizeIdx(), { t.sizeIdx = it })
                    Hint(tr("ML modem: the network sets the quality; the picture is cropped to multiples of 16. Larger pictures take longer to encode and decode."))
                } else if (!t.modem.startsWith("sstv-")) {
                    Dropdown(tr("Size limit"), t.sizeChoices(), t.shownSizeIdx(), { t.sizeIdx = it })
                    if (!t.analogLike) PictureForm()
                    QualitySlider()
                    SwitchRow(tr("Greyscale"), tr("about a third smaller"), t.grey) { t.grey = it }
                } else Hint(tr("SSTV: the mode fixes size and quality; the picture is cropped to fit."))
            }
            "file" -> {
                Text(if (t.file == null) tr("No file chosen") else t.fileName, fontWeight = FontWeight.SemiBold)
                // (its line is there from the start: the size comes with the encoding, RULES 5)
                Text(if (t.file != null) t.info else "", fontSize = 12.sp, fontFamily = FontFamily.Monospace)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(onClick = { IncomingContent.pick("*/*") }) {
                        Text(tr("Pick file"))
                    }
                    OutlinedButton(onClick = { IncomingContent.paste() }) { Text(tr("Paste")) }
                }
            }
            "voice" -> {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(onClick = { t.toggleVoice() }) { 
                        StableText(if (t.recordingVoice) tr("■  Stop recording") else tr("●  Record"), listOf(tr("■  Stop recording"), tr("●  Record"))) }
                    OutlinedButton(enabled = t.voice != null && !t.recordingVoice, onClick = { t.playVoice() }) { Text(tr("▶  Play")) }
                }
                Text(when {
                    t.recordingVoice -> tr("Recording… press Stop recording when done.")
                    t.voiceNote.isNotEmpty() -> t.voiceNote
                    t.voice == null -> tr("Record a voice message (Opus, ~0.8 kB per second of speech).")
                    else -> String.format(Locale.US, "%.1f s recorded · ", t.voiceSeconds) + t.info
                }, fontSize = 12.sp, fontFamily = FontFamily.Monospace, minLines = 2)
            }
            else -> {
                OutlinedTextField(t.text, { t.text = it }, Modifier.fillMaxWidth().heightIn(min = 120.dp),
                    label = { Text(tr("Message")) })
                Text(if (t.text.isNotBlank()) t.info else "", fontSize = 12.sp, fontFamily = FontFamily.Monospace)
            }
        }
    }
}

/** The sent size and bytes on the preview, in the style of "RX PREVIEW" (the author,
 *  2026-12-15: the long line under the picture was in the way). Also why a picture cannot
 *  be encoded, so no line under the picture comes and goes (RULES 5). */
@Composable
internal fun PicLabel(modifier: Modifier) {
    val t = TxModel
    if (t.image == null || t.picLabel.isEmpty()) return
    PicTag(t.picLabel, modifier.fillMaxWidth(0.6f).wrapContentWidth(Alignment.End))
}

/** The picture's form as three choices (TxModel.setPictureForm). With WebP the preview and
 *  strips stay in place, dimmed and inert, so nothing below them moves (RULES 5). */
@Composable
private fun PictureForm() {
    val t = TxModel
    Segmented(tr("Codec"), listOf(true to "AV1", false to tr("WebP (whole)")), t.av1) { t.setPictureForm(av1 = it) }
    Column(Modifier.alpha(if (t.av1) 1f else 0.38f), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        SwitchRow(tr("Preview first"), tr("a small copy arrives first, then the picture"), t.preview1st) {
            if (t.av1) t.setPictureForm(preview = it) }
        Segmented(tr("Strips"), STRIP_CHOICES.map { it to (if (it == 1) tr("whole") else "$it") }, t.strips) {
            if (t.av1) t.setPictureForm(strips = it) }
    }
}

/** One line of the modem tree: a family, a folder in it, or a modem. */
private class TreeLine(val depth: Int, val text: String, val key: String, val modem: ModemChoice? = null)

/**
 * The modem as a button at the top of the modem section, opening a tree of every modem
 * (family > folder > modem) with the current one's family and folder open and the menu
 * scrolled to it (the author, 2026-12-15: a hybrid of the tabs below and a drop-down tree).
 * A tap on a family or folder opens / closes it, on a modem picks it (its tab follows).
 */
@Composable
private fun ModemTree(fams: List<Pair<String, String>>) {
    val t = TxModel
    val s = SettingsStore.current
    var open by remember { mutableStateOf(false) }
    val current = t.modems.firstOrNull { it.id == t.modem }
    // what is open: the current modem's family and folder, set again each time it opens
    val opened = remember { androidx.compose.runtime.mutableStateListOf<String>() }
    fun lines(): List<TreeLine> = buildList {
        fams.forEach { (fam, title) ->
            add(TreeLine(0, title, "f:$fam"))
            if ("f:$fam" !in opened) return@forEach
            val folders = t.folders(fam, s)
            if (folders == null) t.modems.filter { it.family == fam && it.id !in s.hidden }
                .forEach { add(TreeLine(1, it.shownName(fam), it.id, it)) }
            else folders.forEach { f ->
                if (f.modems.size == 1) { add(TreeLine(1, t.nameInFolder(f, f.modems[0]), f.modems[0].id, f.modems[0])); return@forEach }
                add(TreeLine(1, f.title, "d:$fam:${f.key}"))
                if ("d:$fam:${f.key}" in opened) f.modems.forEach { add(TreeLine(2, t.nameInFolder(f, it), it.id, it)) }
            }
        }
    }
    val scroll = rememberScrollState()
    Box {
        OutlinedButton(onClick = {
            opened.clear()
            current?.let { m ->
                opened += "f:${m.family}"
                t.folders(m.family, s)?.firstOrNull { f -> f.modems.any { it.id == m.id } }?.let { opened += "d:${m.family}:${it.key}" }
            }
            open = true
        }, modifier = Modifier.fillMaxWidth()) {
            Text((current?.shownName("fav") ?: t.modem) + "  ▾", maxLines = 1,
                overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
        }
        androidx.compose.material3.DropdownMenu(open, { open = false }, scrollState = scroll,
            modifier = Modifier.heightIn(max = 420.dp)) {
            val ls = lines()
            ls.forEach { l ->
                val m = l.modem
                val sel = m?.id == t.modem
                androidx.compose.material3.DropdownMenuItem(
                    text = {
                        Text((if (m == null) (if (l.key in opened) "▼ " else "▶ ") else if (sel) "● " else "   ") + l.text,
                            fontWeight = if (m == null || sel) FontWeight.SemiBold else FontWeight.Normal, maxLines = 1)
                    },
                    onClick = {
                        if (m == null) { if (l.key in opened) opened.remove(l.key) else opened.add(l.key) }
                        else { t.pick(m.id); t.family = m.family; open = false }
                    },
                    enabled = m == null || t.canCarry(m.id),
                    modifier = Modifier.padding(start = (16 * l.depth).dp))
            }
            // opened on the current modem: scrolled so it is in view (a menu line is 48 dp)
            val at = ls.indexOfFirst { it.modem?.id == t.modem }
            val density = androidx.compose.ui.platform.LocalDensity.current
            LaunchedEffect(open) { if (at > 2) scroll.scrollTo(with(density) { (48 * (at - 2)).dp.roundToPx() }) }
        }
    }
}

/** The quality slider on its own: a drag step composes the slider, not the whole content
 *  section (budget check: 273 composable calls per step before). */
@Composable
private fun QualitySlider() {
    val t = TxModel
    LabeledSlider(if (t.modem.endsWith("-analog")) tr("Detail sent") else tr("Quality"), t.quality, 5f..100f,
        shown = { "${it.toInt()}" }) { t.quality = it }
}

@Composable
private fun TxModems() {
    val t = TxModel
    val s = SettingsStore.current
    val fams = listOf("digital" to tr("Phonon"), "neural" to tr("ML"), "sstv" to tr("SSTV"), "fav" to tr("★"))
    // Phonon and SSTV in folders (ROADMAP 1 C+D), as on the PC (TransmitDesktop TxModemTable)
    val folders = t.folders(t.family, s)
    val list = if (folders != null) folders.flatMap { it.modems } else t.modems.filter { m ->
        if (t.family == "fav") m.id in s.favourites else m.family == t.family && m.id !in s.hidden
    }
    val open = folders?.let(t::openFolder)
    LaunchedEffect(t.family, t.encodeVersion, open, s.groupByModulation) { t.computeAirtimes(t.airtimeList(t.family, s)) }
    val pulse = airtimePulse(t.encoding || t.airtimesPending)
    Section(tr("Modem")) {
        ModemTree(fams.filter { it.first != "fav" })
        Segmented(null, fams, t.family) { t.family = it }
        if (list.isEmpty()) Hint(if (t.family == "fav") tr("Star a modem (☆) to keep it here.") else tr("All modes of this family are hidden (Settings)."))
        // the list scrolls on its own (the author): a FINGER dragging past its end moves on to
        // the page, but the inertia of a fling that started inside the list stops at its end.
        // `page` remembers whether the finger's last move went to the page: then the fling
        // after it belongs to the page too and keeps its inertia; otherwise the fling's
        // leftover scroll and velocity are kept here.
        val edge = remember { object : NestedScrollConnection {
            var page = false
            override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
                if (source == NestedScrollSource.UserInput) {
                    if (available.y != 0f) page = true else if (consumed.y != 0f) page = false
                    return Offset.Zero
                }
                return if (page) Offset.Zero else available
            }
            override suspend fun onPostFling(consumed: Velocity, available: Velocity): Velocity {
                val toPage = page
                page = false
                return if (toPage) Velocity.Zero else available
            }
        } }
        // as tall as the number of modems Settings asks for (a row is 52 dp: the radio
        // button's 48 dp touch target + 2 x 2 dp padding)
        if (list.any { !t.canCarry(it.id) }) Hint(tr("Greyed out: these modes carry a picture only."))
        Column(Modifier.heightIn(max = (52 * s.modemRows).dp).nestedScroll(edge).verticalScroll(rememberScrollState())) {
            // a row of its own: an airtime that arrives composes its row, not the list
            if (folders == null) list.forEach { m -> key(m.id) { PhoneModemRow(m, pulse) } }
            else folders.forEach { f ->
                key(f.key) { PhoneFolderRow(f, f.key == open, pulse) }
                if (f.key == open) f.modems.forEach { m -> key(m.id) { PhoneModemRow(m, pulse) } }
            }
        }
        LongAirtimeNote()
        Hint(tr("Time on air for this content with each modem's defaults."))
    }
}

/** A folder's row in the phone's list (52 dp, as a modem's): ▶ / ▼, its title, and when
 *  closed its last chosen modem (bold, without what the title says) with its time on air;
 *  filled when it holds the modem. A tap: TxModel.clickFolder. */
@Composable
private fun PhoneFolderRow(f: TxModel.ModemFolder, open: Boolean, pulse: () -> Float) {
    val t = TxModel
    val ok = f.modems.any { t.canCarry(it.id) }
    val air by androidx.compose.runtime.remember(f.chosen.id) { androidx.compose.runtime.derivedStateOf { t.airtimes[f.chosen.id] } }
    val holds = !open && f.modems.any { it.id == t.modem }
    Row(Modifier.fillMaxWidth().height(52.dp).clip(RoundedCornerShape(8.dp))
        .background(if (holds) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surface)
        .clickable(enabled = ok) { t.clickFolder(f, open) }.padding(horizontal = 12.dp).alpha(if (ok) 1f else 0.38f),
        verticalAlignment = Alignment.CenterVertically) {
        Text(if (open) "▼" else "▶", Modifier.width(24.dp), fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(tr(f.title), Modifier.weight(1f), fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
        if (open) return@Row
        Text(t.nameInFolder(f, f.chosen), fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1,
            modifier = Modifier.padding(end = 8.dp))
        val can = t.canCarry(f.chosen.id)
        AirtimeCell(if (can) air else null, can && (t.encoding || t.airtimesPending), pulse, Modifier.width(64.dp), 12.sp)
    }
}

/** One modem in the phone's list: radio button, name, raw rate, time on air, ★. */
@Composable
private fun PhoneModemRow(m: ModemChoice, pulse: () -> Float) {
    val t = TxModel
    val s = SettingsStore.current
    val sel = m.id == t.modem
    // a file, text or voice: the picture-only modems greyed out, not selectable
    val ok = t.canCarry(m.id)
    // its own value only: reading the map itself would wake every row for each value
    val air by androidx.compose.runtime.remember(m.id) { androidx.compose.runtime.derivedStateOf { t.airtimes[m.id] } }
    Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp))
        .background(if (sel) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surface)
        .clickable(enabled = ok) { t.pick(m.id) }.padding(horizontal = 4.dp, vertical = 2.dp),
        verticalAlignment = Alignment.CenterVertically) {
        RadioButton(selected = sel, onClick = { t.pick(m.id) }, enabled = ok)
        Row(Modifier.weight(1f).alpha(if (ok) 1f else 0.38f), verticalAlignment = Alignment.CenterVertically) {
            Text(m.shownName(t.family), Modifier.weight(1f), fontSize = 14.sp)
            Text(m.rawText, fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.End, modifier = Modifier.width(70.dp))
            AirtimeCell(if (ok) air else null, ok && (t.encoding || t.airtimesPending), pulse,
                Modifier.width(64.dp), 12.sp)
        }
        val fav = m.id in s.favourites
        Text(if (fav) "★" else "☆", fontSize = 20.sp, color = if (fav) LocalSignal.current.warn else MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.clickable {
                SettingsStore.update { it.copy(favourites = if (fav) it.favourites - m.id else it.favourites + m.id) }
            }.padding(8.dp))
    }
}

/**
 * One slow pulse for the "…" of a list's airtimes still being worked out, shared by all
 * its rows. It runs only while `active`; the cells read it in their draw phase (graphicsLayer),
 * so a frame of the pulse redraws them without recomposing the list.
 */
@Composable
internal fun airtimePulse(active: Boolean): () -> Float {
    if (!active) return { 1f }
    val a by androidx.compose.animation.core.rememberInfiniteTransition(label = "airtimes").animateFloat(
        0.25f, 1f, androidx.compose.animation.core.infiniteRepeatable(
            androidx.compose.animation.core.tween(700), androidx.compose.animation.core.RepeatMode.Reverse),
        label = "pulse")
    return { a }
}

/** A modem's time on air: the value, a pulsing "…" while it is worked out, "—" if it failed. */
@Composable
internal fun AirtimeCell(seconds: Double?, pending: Boolean, pulse: () -> Float, modifier: Modifier,
                         size: androidx.compose.ui.unit.TextUnit) {
    val waiting = seconds == null && pending
    Text(seconds?.let { airtimeText(it) } ?: if (pending) "…" else "—",
        modifier.graphicsLayer { alpha = if (waiting) pulse() else 1f },
        fontSize = size, fontFamily = FontFamily.Monospace, textAlign = TextAlign.End)
}

/**
 * A long time on air for this content with the chosen modem. There is no size limit by
 * modem any more (E1, 2026-12-02, DECISIONS E7: the transmitter streams); instead this warning, from
 * Settings -> "Warn of a long airtime" (10 min by default, 0 = off).
 */
@Composable
internal fun LongAirtimeNote() {
    val t = TxModel
    val over = SettingsStore.current.longAirtimeMin
    if (over <= 0) return
    // its line is there from the start (RULES 5): the airtime comes after each change, and the
    // Transmit button below used to jump as the warning came and went
    val s = t.airtimes[t.modem] ?: 0.0
    Text(if (s > over * 60.0) trf("Long airtime with this modem: %s (over %d min)", durationText(s), over) else "",
        fontSize = 12.sp, color = LocalSignal.current.warn)
}

/** A duration in hours and minutes ("1 h 12 min", "25 min"; under a minute: seconds). */
internal fun durationText(s: Double): String {
    val min = ((s + 30) / 60).toInt()
    return when {
        s < 60 -> trf("%d s", (s + 0.5).toInt())
        min < 60 -> trf("%d min", min)
        else -> trf("%d h %d min", min / 60, min % 60)
    }
}

internal fun airtimeText(s: Double): String = when {
    s < 60 -> String.format(Locale.US, "%.0f s", s)
    s < 3600 -> String.format(Locale.US, "%d:%02d", (s / 60).toInt(), (s % 60).toInt())
    else -> String.format(Locale.US, "%.1f h", s / 3600)
}

/** The transmit actions. [bar]: the phone, whose Transmit, Send more and Stop are in the
 *  bottom bar (TxBar); here then the output, Save WAV, the self-test and the plan line. */
@Composable
private fun TxActions(bar: Boolean = false) {
    val t = TxModel
    val upToDate = t.upToDate()
    val keyMissing = t.keyMissing()
    Section(null) {
        TxOutput()      // (the PC's wide window has its own actions and the output in its toolbar)
        if (!bar) {
            if (t.playing) StopButton(Modifier.fillMaxWidth())
            else TransmitButton(Modifier.fillMaxWidth())
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (!bar) OutlinedButton(onClick = { t.play(more = true) }, enabled = upToDate && t.speakerFree && !t.analogLike,
                modifier = Modifier.weight(1f)) { Text(tr("Send more")) }
            OutlinedButton(onClick = { t.saveWav() }, enabled = upToDate && !t.playing, modifier = Modifier.weight(1f)) {
                Text(tr("Save WAV"))
            }
        }
        // self-test: listen on this device while it transmits (full duplex)
        OutlinedButton(onClick = { RxModel.listen(); if (upToDate) t.play() }, enabled = upToDate && t.speakerFree && !RxModel.listening,
            modifier = Modifier.fillMaxWidth()) { Text(tr("Self-test: listen while sending")) }
        // one place of a fixed size for the progress and the plan / note / warning, as on
        // the PC's action bar (layout check L2: the bar, the time and the note used to come
        // and go below the buttons and push everything under them)
        val total = if (t.playingAirtime > 0) t.playingAirtime else t.airtime
        val onAir = t.playing && total > 0
        LinearProgressIndicator(progress = { if (onAir) (minOf(t.position, total) / total).toFloat() else 0f },
            modifier = Modifier.fillMaxWidth().alpha(if (onAir) 1f else 0f))
        Text(when {
            onAir -> String.format(Locale.US, "%.1f / %.1f s", minOf(t.position, total), total)
            keyMissing -> tr("Encryption is on: enter a passphrase (Advanced).")
            t.playNote.isNotEmpty() -> t.playNote
            else -> t.planLine()
        }, fontSize = 12.sp, fontFamily = FontFamily.Monospace, minLines = 2, maxLines = 2,
            overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
    }
}

@Composable
private fun TxAdvanced() {
    val t = TxModel
    var open by remember { mutableStateOf(false) }
    Section(null) {
        Row(Modifier.fillMaxWidth().clickable { open = !open }, verticalAlignment = Alignment.CenterVertically) {
            Text(tr("Advanced"), Modifier.weight(1f), fontWeight = FontWeight.SemiBold)
            Text(if (open) "▲" else "▼")
        }
        if (open) {
            SwitchRow(tr("Beacon"), tr("repeat until Stop (a picture for whoever tunes in)"), t.beacon) { t.beacon = it }
            Segmented(tr("Speaker"), listOf("both" to tr("Both"), "left" to tr("Left"), "right" to tr("Right")), t.speaker) { t.speaker = it }
            Hint(tr("16QAM and denser: one speaker (two cancel each other at some frequencies)."))
            LabeledSlider(tr("Level"), SettingsStore.current.level, 0.05f..2f, shown = { "${(it * 100).toInt()} %" }) { v ->
                SettingsStore.update { it.copy(level = v) } }
            if (!t.analogLike) {
                Dropdown(tr("Error correction"), listOf("auto" to tr("auto (by modem)"), "ldpc12" to tr("LDPC 1/2 (robust)"),
                    "ldpc23" to tr("LDPC 2/3"), "ldpc" to tr("LDPC 7/8 (fast)")), t.fec, { t.fec = it })
                LabeledSlider(tr("Repair packets"), if (t.repair < 0) 10f else t.repair, 0f..100f, 19,
                    shown = { if (t.repair < 0) "auto" else "${it.toInt()} %" }) { t.repair = it }
                if (t.repair >= 0) OutlinedButton(onClick = { t.repair = -1f }) { Text(tr("Repair: back to auto")) }
                Dropdown(tr("Block length (against fading)"), depthChoices(t.builtDepth), t.depth, { t.depth = it })
                Hint(depthHint(t.depth))
                Hint(blockLine(t))
                SwitchRow(tr("Encrypt"), tr("with a passphrase: NOT allowed on amateur bands"), t.encrypt) { t.encrypt = it }
                if (t.encrypt) OutlinedTextField(t.passphrase, { t.passphrase = it }, fieldHeight.fillMaxWidth(),
                    label = { Text(tr("Passphrase")) }, singleLine = true, visualTransformation = PasswordVisualTransformation())
                val k = remember { t.keyInfo() }
                SwitchRow(tr("Sign"), if (k == null) "make a signing key first (Keys)" else "with my callsign: legal on amateur bands",
                    t.sign && k != null) { if (k != null) t.sign = it }
            }
        }
    }
}


/** The packets of the built signal: grey not sent, green sent, amber on air now (follows
 *  the playback position); after a gap at K the fountain repair packets, lighter (as on
 *  the receive map). One row per object (picture part / file part). While a change
 *  is being built the last map stays, dimmed (RULES 5: a panel does not come and go with
 *  background work; it used to vanish on every change and push the screen around). */
@Composable
internal fun TxPacketMap(desk: Boolean = false) {
    val t = TxModel
    if (t.mapRows.isEmpty() || t.editing) return
    val stale = t.builtKey != t.key()
    val sig = LocalSignal.current
    val faint = MaterialTheme.colorScheme.surfaceVariant
    val pos = if (t.playing && t.moreRound == 0 && !stale) t.position else -1.0
    val state = HashMap<Pair<Int, Int>, Int>()            // 1 sent, 2 on air
    if (pos >= 0) for (b in t.blocks) {
        val c = when { b.end <= pos -> 1; b.start <= pos -> 2; else -> break }
        b.packets.forEach { state[it] = c }
    }
    val body: @Composable androidx.compose.foundation.layout.ColumnScope.() -> Unit = {
        t.mapRows.forEach { r ->
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(r.label, fontSize = 11.sp, fontFamily = FontFamily.Monospace, modifier = Modifier.width(56.dp))
                PacketCells(r.n, SettingsStore.current.packetGrid, { from, until ->
                    val st = (from until until).map { state[r.obj to it] ?: 0 }
                    val c = if (st.any { it == 2 }) sig.air                     // on air now wins
                        else shareColor(faint, sig.ok, st.count { it == 1 }.toFloat() / st.size)
                    // repair packets (from K on) lighter; not sent stays plain grey
                    if (from >= r.k && st.any { it != 0 }) c.copy(alpha = 0.55f) else c
                }, Modifier.weight(1f), split = r.k)
                Text("${r.k}/${r.n}", fontSize = 11.sp, fontFamily = FontFamily.Monospace)
            }
        }
        // (no legend under the rows: the author, 2026-12-15, the colours are obvious)
    }
    // dimmed on the panel itself: wrapping the rows in one more Column lost the panel's
    // spacing between them, and the map shrank by 8-20 px whenever it dimmed (layout check L1)
    val dim = Modifier.alpha(if (stale) 0.4f else 1f)
    if (desk) Panel(tr("Packets"), dim, content = body) else Section(tr("Packets"), dim, content = body)
}

/** "Test card" with a choice: the small one (640 x 480) or Full HD (1920 x 1080, with a row
 *  scale: how far a partly received picture is exact). [button] draws the button. */
@Composable
internal fun TestCardButton(button: @Composable (String, () -> Unit) -> Unit) {
    val t = TxModel
    var open by remember { mutableStateOf(false) }
    Box {
        button(tr("Test card ▾")) { open = true }
        androidx.compose.material3.DropdownMenu(open, { open = false }) {
            androidx.compose.material3.DropdownMenuItem({ Text(tr("Test card by the size limit")) }, {
                open = false; t.edit = org.phonon.app.PicEdit(); t.editing = false; t.autoCard = true; t.followCard() })
            androidx.compose.material3.DropdownMenuItem({ Text(tr("Test card 640×480")) }, {
                open = false; t.smallCard()?.let { t.setImage(it, "test card", crop = false) } })
            androidx.compose.material3.DropdownMenuItem({ Text(tr("Test card Full HD 1920×1080")) }, {
                open = false; UiHooks.asset("test_card_full.png")?.let { t.setImage(it, "test card Full HD", crop = false) } })
        }
    }
}

/** The interleaving depth (codewords per block), offered under the name of its trade-off
 *  (DECISIONS D3): a longer block survives a longer fade but takes longer to send and shows
 *  the first part of a picture later. 0 = auto, the core's default by modem (narrow 8,
 *  room / ultra / FSK 4, air by its symbol count). 24 / 48 were dropped from the list
 *  (2026-12-12): no use outside experiments, which set the depth in the tools. */
fun depthChoices(builtDepth: Int = 0): List<Pair<Int, String>> = listOf(
    // "Auto" names the number the core chose in the last build (builtDepth follows the
    // chosen option, so with "Auto" selected it is the automatic value)
    0 to (if (builtDepth > 0) trf("Auto (recommended): %d", builtDepth) else tr("Auto (recommended)")), 4 to tr("Short (4)"), 8 to tr("Long (8)"),
    16 to tr("Very long (16)"), 1 to tr("1 (no interleaving)"))

/** One line under the setting: what the user gains and pays with this choice (measured
 *  2026-12-12, DECISIONS D3; airtime against the short block). */
fun depthHint(depth: Int): String = when (depth) {
    0 -> tr("The modem chooses: long for the radio modes, short for the others.")
    1 -> tr("No protection against fading: for tests only.")
    4 -> tr("The picture starts to appear sooner, but a fade of about a second can lose a part of it.")
    8 -> tr("Survives fades of about a second (HF, FM on the move); about 10 % longer to send.")
    16 -> tr("For deep, long fades on HF; about 25 % longer to send, the picture appears later.")
    else -> tr("A custom value from an earlier version.")
}


/** The block of the transmission as built: codewords, packets and seconds of one block of
 *  the main part (the block with the most packets: a robust preview's blocks are smaller),
 *  and the whole airtime. Always one line, empty text before the first build, so the panel
 *  keeps its height (RULES 5). */
fun blockLine(t: TxModel): String {
    val b = t.blocks.maxByOrNull { it.packets.size }
    if (b == null || t.builtDepth == 0) return " "
    return trf("Block: %d codewords = %d packets, ~%.0f s; transmission %.0f s",
        t.builtDepth, b.packets.size, b.end - b.start, t.airtime)
}
