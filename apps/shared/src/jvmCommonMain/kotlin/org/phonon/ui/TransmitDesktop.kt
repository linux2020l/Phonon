package org.phonon.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.phonon.app.AudioDevices
import org.phonon.app.ModemKind
import java.util.Locale

/*
 * Transmit on a PC window (the author, 2026-11-29: the PC layout must look like a desktop
 * program, not a phone's). A toolbar on top (what to send, its source, where the sound
 * goes), the receiver's view of the picture as the main area with the packets under it,
 * a side column with the modem table and the picture's settings as a form, and an action
 * bar at the bottom (Transmit, Send more, the rest in "⋮", the plan / progress). The phone
 * keeps TransmitScreen's one column.
 */

/** Quality presets (the author's plan: Fast / Balanced / Best, the exact slider in the same row). */
private val QUALITY = listOf(30f to "Fast", 50f to "Balanced", 80f to "Best")

@Composable
fun TransmitDesktop() = CompactUi {
    val t = TxModel
    Column(Modifier.fillMaxSize()) {
        TxToolbar()
        HorizontalDivider()
        Row(Modifier.weight(1f).fillMaxWidth().padding(12.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Column(Modifier.weight(1f).fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                // the picture at most 360 dp high (the author: smaller), the packets below in the
                // rest of the column (their own scroll when many); text and files take it all
                // (with a queue, which stands above it, two thirds of the column: three files used
                // to leave 80 dp for the picture)
                TxMainArea(when {
                    TxQueue.entries.isNotEmpty() && !t.editing -> Modifier.weight(2f)
                    t.content == "picture" && !t.editing -> Modifier.height(360.dp)
                    else -> Modifier.weight(1f)
                })
                // (the map's place does not depend on the build: a change dims it, RULES 5)
                // (the camera has none: all of the column is its picture's)
                if (t.mapRows.isNotEmpty() && !t.editing && t.content != "camera")
                    Column(Modifier.weight(1f).verticalScroll(rememberScrollState())) { TxPacketMap(desk = true) }
                // the map's place is kept from the start, for a text too: the message field used
                // to shrink by half at the first automatic build, in the middle of typing
                else if (!t.editing && t.content != "camera") Spacer(Modifier.weight(1f))
            }
            BoxWithConstraints(Modifier.width(400.dp).fillMaxHeight()) {
                // the table as tall as its rows (the author: 4 folder rows left half the column
                // empty), at most half the column; the settings get all the rest. Not a weight
                // for both: a weight's unused part is not given to the other one, it stayed
                // empty at the bottom while the settings were cut off (the author, 2026-12-15)
                val half = (maxHeight - 10.dp) / 2
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    TxModemTable(Modifier.heightIn(max = half))
                    Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()),
                        verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        TxContentSettings()
                        TxAdvancedPanel()
                    }
                }
            }
        }
        HorizontalDivider()
        TxActionBar()
    }
}

@Composable
private fun TxToolbar() {
    val t = TxModel
    val s = SettingsStore.current
    val outputs = remember { AudioDevices.outputs().map { it.label } }
    var fromStorage by remember { mutableStateOf(false) }
    if (fromStorage) FromStorageDialog(pictures = t.content == "picture") { fromStorage = false }
    if (PhotoTaker.open) PhotoDialog()
    Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        DeskTabs(listOf("picture" to tr("Picture"), "file" to tr("File"), "text" to tr("Text"), "voice" to tr("Voice")) + t.cameraTab(),
            t.content, { if (!CameraModel.on) t.content = it })
        Spacer(Modifier.width(8.dp))
        when (t.content) {
            "picture" -> {
                DeskButton(tr("Pick picture…"), { IncomingContent.pick("image/*") },
                    primary = true)
                if (PhotoTaker.can) DeskButton(tr("Take photo"), { PhotoTaker.take() }, enabled = !t.editing)
                // always there, greyed out without a picture or while cropping (layout check
                // L4: it came and went, and Paste beside it jumped)
                DeskButton(if (t.edit.identity) tr("Crop") else tr("Crop ✓"), { t.editing = true },
                    enabled = t.image != null && !t.editing)
            }
            "file" -> DeskButton(tr("Pick file…"), { IncomingContent.pick("*/*") },
                primary = true)
            "voice" -> {
                DeskButton(if (t.recordingVoice) tr("■  Stop recording") else tr("●  Record"), { t.toggleVoice() }, primary = true,
                    others = listOf(tr("■  Stop recording"), tr("●  Record")))
                DeskButton(tr("▶  Play"), { t.playVoice() }, enabled = t.voice != null && !t.recordingVoice)
            }
        }
        // a picture, a file or text from the clipboard (also Ctrl+V; or drop it on the window)
        if (t.content != "voice" && t.content != "camera") DeskButton(tr("Paste"), { IncomingContent.paste() })
        if (t.content == "picture" || t.content == "file") DeskButton(tr("From Storage"), { fromStorage = true })
        // always there for what can be kept, greyed out while there is nothing (or while cropping)
        if (t.content != "voice" && t.content != "camera") DeskButton(tr("Keep for later"), { t.keepForLater() },
            enabled = t.canKeep && !t.editing)
        Spacer(Modifier.weight(1f))
        Text(tr("Output"), fontSize = 13.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
        DeskSelect(outputs.map { it to deviceName(it) }, s.outputDevice, { v -> SettingsStore.update { it.copy(outputDevice = v) } },
            Modifier.width(240.dp))
    }
}

@Composable
private fun TxMainArea(modifier: Modifier) {
    val t = TxModel
    val sig = LocalSignal.current
    Column(modifier, verticalArrangement = Arrangement.spacedBy(6.dp)) {
        IncomingNoteLine()
        // the crop editor owns this column while open: nothing above or below it comes or goes
        if (!t.editing) QueuePanel(desk = true)
        when (t.content) {
            "picture" -> {
                val img = t.image
                // cropping: the picture fills the space above the crop controls, which stay in view
                if (t.editing && img != null) Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    CropEditor(img, Modifier.fillMaxWidth().weight(1f))
                } else Box(Modifier.weight(1f).fillMaxWidth().clip(RoundedCornerShape(8.dp)).background(sig.scope),
                    contentAlignment = Alignment.Center) {
                    val p = t.preview
                    if (p != null) SentPreview(p, Modifier.fillMaxSize().padding(4.dp))
                    else Text(tr("Pick, drop or paste a picture"), color = sig.scopeFg)
                    Text(tr("RX PREVIEW"), fontSize = 10.sp, color = sig.scopeFg,
                        modifier = Modifier.align(Alignment.TopStart).background(sig.scope.copy(alpha = 0.7f)).padding(6.dp))
                    if (t.previewPending) Text(tr("network preview…"), fontSize = 10.sp, color = sig.scopeFg,
                        modifier = Modifier.align(Alignment.TopEnd).background(sig.scope.copy(alpha = 0.7f)).padding(6.dp))
                    PicLabel(Modifier.align(Alignment.BottomEnd))
                    CodecHint(Modifier.align(Alignment.TopEnd))
                }
            }
            "file" -> Panel(null, Modifier.weight(1f)) {
                Text(if (t.file == null) tr("No file chosen") else t.fileLabel(), fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
                if (t.info.isNotEmpty() && t.file != null) Text(contentLine(t.info), fontSize = 12.sp, fontFamily = FontFamily.Monospace)
                MovieChoice()
                if (t.file == null) Hint(tr("Any file, checked by its CRC.") + " " +
                    tr("Drop files on the window or paste them (Ctrl+V)."))
            }
            "camera" -> Panel(null, Modifier.weight(1f)) { CameraPart(Modifier.fillMaxWidth().weight(1f)) }
            "voice" -> Panel(null, Modifier.weight(1f)) {
                Text(when {
                    t.recordingVoice -> tr("Recording… press Stop recording when done.")
                    t.voiceNote.isNotEmpty() -> t.voiceNote
                    t.voice == null -> tr("Record a voice message (Opus, ~0.8 kB per second of speech).")
                    else -> trf("%.1f s recorded", t.voiceSeconds) + " · " + contentLine(t.info)
                }, fontSize = 13.sp, fontFamily = FontFamily.Monospace)
            }
            else -> {
                OutlinedTextField(t.text, { t.text = it }, Modifier.fillMaxWidth().weight(1f),
                    label = { Text(tr("Message")) }, textStyle = MaterialTheme.typography.bodyMedium)
                Text(if (t.text.isNotBlank()) contentLine(t.info) else "", fontSize = 12.sp, fontFamily = FontFamily.Monospace)
            }
        }
    }
}

/** The modems as a table: family tabs, then name | time on air | ★, the selected row filled.
 *  Phonon and SSTV in folders (ROADMAP 1 C+D): the one holding the modem open, the others one
 *  row each with their last chosen modem; a click on a folder picks that one. */
@Composable
private fun TxModemTable(modifier: Modifier) {
    val t = TxModel
    val s = SettingsStore.current
    val fams = listOf("digital" to tr("Phonon"), "neural" to tr("ML"), "sstv" to tr("SSTV"), "fav" to tr("★"))
    val folders = ModemList.folders(t.family, s)
    val list = if (folders != null) folders.flatMap { it.modems } else ModemList.modems.filter { m ->
        if (t.family == "fav") m.id in s.favourites else m.family == t.family && m.id !in s.hidden
    }
    val open = folders?.let(ModemList::openFolder)
    LaunchedEffect(t.family, t.encodeVersion, open, s.groupByModulation) { Airtimes.compute(ModemList.airtimeList(t.family, s)) }
    // the chosen modem's entry follows its error correction, block length and repair
    LaunchedEffect(t.modem, t.fec, t.depth, t.repair.toInt(), t.encodeVersion) { Airtimes.refreshChosen() }
    val pulse = airtimePulse(t.encoding || Airtimes.pending)
    // the title beside the tabs and no column titles (the author, 2026-12-10: the columns
    // explain themselves, the lines took room from the list)
    Panel(null, modifier) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            DeskTabs(fams, t.family, { t.family = it })
            Spacer(Modifier.weight(1f))
            Text(tr("Modem"), Modifier.padding(end = 8.dp), fontSize = 14.sp, fontWeight = FontWeight.Bold)
        }
        if (list.isEmpty()) Hint(if (t.family == "fav") tr("Star a modem (☆) to keep it here.") else tr("All modes of this family are hidden (Settings)."))
        if (list.any { !t.canCarry(it.id) }) Hint(t.greyNote())
        Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
            // a row of its own: an airtime that arrives composes its row, not the list
            // (budget check: the whole list of 23 ran again for every value)
            if (folders == null) list.forEach { m -> androidx.compose.runtime.key(m.id) { DeskModemRow(m, pulse) } }
            else folders.forEach { f ->
                androidx.compose.runtime.key(f.key) { DeskFolderRow(f, f.key == open, pulse) }
                if (f.key == open) {
                    val titles = ModemList.blockTitles(f)
                    ModemList.rows(f).forEach { r -> val m = r.modem
                        androidx.compose.runtime.key(r.modes.firstOrNull()?.first ?: m.id) {
                            titles[m.id]?.let { BlockLine(it, 24.dp) }; DeskModemRow(m, pulse, 16.dp)
                        } }
                }
            }
        }
        // its line kept from the start (RULES 5): the panel is as tall as its rows, so the
        // warning coming would push the settings below down
        LongAirtimeNote()
    }
}

/** A folder's row in the PC's table: ▶ / ▼, its title, and when closed its last chosen
 *  modem (bold, only what the title does not say: "4096QAM  Room") with its raw rate and
 *  time on air; filled when it holds the modem. A tap: ModemList.clickFolder. Greyed when
 *  nothing in it can carry the content. */
@Composable
private fun DeskFolderRow(f: ModemList.ModemFolder, open: Boolean, pulse: () -> Float) {
    val t = TxModel
    val ok = f.modems.any { t.canCarry(it.id) }
    val air by androidx.compose.runtime.remember(f.chosen.id) { androidx.compose.runtime.derivedStateOf { Airtimes.seconds[f.chosen.id] } }
    val holds = !open && f.modems.any { it.id == t.modem }
    Row(Modifier.fillMaxWidth().height(30.dp).clip(RoundedCornerShape(5.dp))
        .background(if (holds) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surface)
        .clickable(enabled = ok) { ModemList.clickFolder(f, open) }.padding(horizontal = 8.dp).alpha(if (ok) 1f else 0.38f),
        verticalAlignment = Alignment.CenterVertically) {
        Text(if (open) "▼" else "▶", Modifier.width(16.dp), fontSize = 10.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(tr(f.title), Modifier.width(100.dp), fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1,
            overflow = TextOverflow.Ellipsis)
        if (open) { Spacer(Modifier.weight(1f)); Spacer(Modifier.width(30.dp)); return@Row }
        // the mode's name as wide as it needs ("1024QAM lo64" was cut to "1024..."), the raw
        // rate takes what is left ("4096QAM · eXtreme" left it no room for its unit: without "QAM" it has)
        Text(ModemList.nameInFolder(f, f.chosen).replace("QAM · eXtreme", " eXtreme"), fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, softWrap = false,
            color = if (holds) MaterialTheme.colorScheme.onPrimaryContainer else MaterialTheme.colorScheme.onSurface)
        Text(f.chosen.rawText, Modifier.weight(1f), fontSize = 12.sp, textAlign = TextAlign.End, maxLines = 1, softWrap = false,
            color = MaterialTheme.colorScheme.onSurfaceVariant)
        val can = t.canCarry(f.chosen.id)
        AirtimeCell(if (can) air else null, can && (t.encoding || Airtimes.pending), pulse, Modifier.width(64.dp), 12.sp)
        Spacer(Modifier.width(30.dp))
    }
}

/** One modem in the PC's table: name, raw rate, time on air, ★ ([indent]: inside a folder). */
@Composable
private fun DeskModemRow(m: ModemChoice, pulse: () -> Float, indent: androidx.compose.ui.unit.Dp = 0.dp) {
    val t = TxModel
    val s = SettingsStore.current
    val sel = m.id == t.modem
    // a file, text or voice: the picture-only modems greyed out, not selectable
    val ok = t.canCarry(m.id)
    // its own value only: reading the map itself would wake every row for each value
    val air by androidx.compose.runtime.remember(m.id) { androidx.compose.runtime.derivedStateOf { Airtimes.seconds[m.id] } }
    Row(Modifier.fillMaxWidth().height(30.dp).clip(RoundedCornerShape(5.dp))
        .background(if (sel) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surface)
        .clickable(enabled = ok) { ModemList.pick(m.id) }.padding(start = 8.dp + indent, end = 8.dp),
        verticalAlignment = Alignment.CenterVertically) {
        Row(Modifier.weight(1f).alpha(if (ok) 1f else 0.38f), verticalAlignment = Alignment.CenterVertically) {
            Text(m.shownName(t.family), Modifier.weight(1f), fontSize = 13.sp, maxLines = 1,
                overflow = TextOverflow.Ellipsis, fontWeight = if (sel) FontWeight.SemiBold else FontWeight.Normal,
                color = if (sel) MaterialTheme.colorScheme.onPrimaryContainer else MaterialTheme.colorScheme.onSurface)
            Text(m.rawText, Modifier.width(80.dp), fontSize = 12.sp, textAlign = TextAlign.End,
                color = MaterialTheme.colorScheme.onSurfaceVariant)
            AirtimeCell(if (ok) air else null, ok && (t.encoding || Airtimes.pending), pulse,
                Modifier.width(64.dp), 12.sp)
        }
        val fav = m.id in s.favourites
        Text(if (fav) "★" else "☆", fontSize = 15.sp, textAlign = TextAlign.Center,
            color = if (fav) LocalSignal.current.warn else MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.width(30.dp).clickable {
                SettingsStore.update { it.copy(favourites = if (fav) it.favourites - m.id else it.favourites + m.id) }
            })
    }
}

/** The picture's settings as a form (only for a picture; SSTV fixes them). */
@Composable
private fun TxContentSettings() {
    val t = TxModel
    if (t.content != "picture") return
    Panel(tr("Picture")) {
        if (t.kind == ModemKind.SSTV) { Hint(tr("SSTV: the mode fixes size and quality. The picture is sent whole, the rest of the frame is black. To fill the frame: Crop, then SSTV.")); return@Panel }
        if (t.kind == ModemKind.NEURAL) {
            FormRow(tr("Size limit")) {
                DeskSelect(t.sizeChoices(), t.shownSizeIdx(), { t.sizeIdx = it }, Modifier.weight(1f), disabled = t.sizeDisabled())
            }
            Hint(tr("ML modem: the network sets the quality; the picture is cropped to multiples of 16. Larger pictures take longer to encode and decode."))
            return@Panel
        }
        FormRow(tr("Size limit")) {
            DeskSelect(t.sizeChoices(), t.shownSizeIdx(), { t.sizeIdx = it }, Modifier.weight(1f), disabled = t.sizeDisabled())
        }
        // the picture's form as three choices (TxModel.setPictureForm); what a codec does not
        // have stays in place, dimmed and inert (RULES 5)
        if (!t.analogLike) {
            FormRow(tr("Codec")) {
                DeskTabs(CODECS.map { it.first to tr(it.second) }, t.codec, { t.setPictureForm(codec = it) }, Modifier.weight(1f))
            }
            Column(Modifier.alpha(if (t.codec != "webp") 1f else 0.38f)) {
                FormRow(tr("Strips")) {
                    DeskTabs(STRIP_CHOICES.map { it to (if (it == 1) tr("whole") else "$it") }, t.strips,
                        { if (t.codec != "webp") t.setPictureForm(strips = it) }, Modifier.weight(1f))
                }
            }
            Column(Modifier.alpha(if (t.av1) 1f else 0.38f)) {
                DeskCheck(tr("Preview first"), t.preview1st, { if (t.av1) t.setPictureForm(preview = it) },
                    tr("a small copy arrives first, then the picture"))
            }
        }
        if (t.bw && !t.analogLike) {
            // as many rows as Quality and Greyscale below, which black and white has no use for
            FormRow(tr("Threshold")) {
                DeskTabs(listOf(8f to tr("Darker"), 15f to tr("Medium"), 25f to tr("Lighter")), t.dark.toInt().toFloat(), { t.dark = it })
            }
            FormRow("") { DeskSlider(t.dark, DARK, "${t.dark.toInt()} %") { t.dark = it.toInt().toFloat() } }
            DeskCheck(tr("Clean"), t.clean, { t.clean = it }, tr(CLEAN_NOTE))
            DeskFec()
            return@Panel
        }
        val analog = t.kind == ModemKind.ANALOG
        FormRow(if (analog) tr("Detail sent") else tr("Quality")) {
            DeskTabs(QUALITY.map { it.first to tr(it.second) }, QUALITY.firstOrNull { it.first == t.quality.toInt().toFloat() }?.first ?: -1f,
                { t.quality = it })
        }
        FormRow("") { DeskSlider(t.quality, 5f..100f, "${t.quality.toInt()}") { t.quality = it.toInt().toFloat() } }
        DeskCheck(tr("Greyscale"), t.grey, { t.grey = it }, tr("about a third smaller"))
        // with the picture's other choices, not under Advanced (the author, 2026-12-20)
        if (!t.analogLike) DeskFec()
    }
}

/** The error correction (LDPC rate): in the Picture panel for a picture, in Advanced for a
 *  file, a text or a voice message. */
@Composable
private fun DeskFec() {
    val t = TxModel
    FormRow(tr("Error correction")) {
        // M-FSK: fixed at LDPC 1/2, shown greyed (TxModel.fecFixed)
        val fixed = t.fecFixed()
        DeskSelect(t.fecChoices(), if (fixed) "ldpc12" else t.fec, { t.fec = it }, Modifier.weight(1f), enabled = !fixed)
    }
}

@Composable
private fun TxAdvancedPanel() {
    val t = TxModel
    var open by remember { mutableStateOf(false) }
    Panel(null) {
        Row(Modifier.fillMaxWidth().clickable { open = !open }, verticalAlignment = Alignment.CenterVertically) {
            Text(tr("Advanced"), Modifier.weight(1f), fontSize = 12.sp, fontWeight = FontWeight.SemiBold,
                color = MaterialTheme.colorScheme.onSurfaceVariant)
            Text(if (open) "▲" else "▼", fontSize = 11.sp)
        }
        if (!open) return@Panel
        if (ModemList.modesOf(t.modem).isNotEmpty()) FormRow(tr("Kind of this modem")) { ModeSwitch(Modifier.weight(1f), 24.dp) }
        DeskCheck(tr("Beacon"), t.beacon, { t.beacon = it }, tr("repeat until Stop"))
        FormRow(tr("Speaker")) {
            DeskTabs(listOf("both" to tr("Both"), "left" to tr("Left"), "right" to tr("Right")), t.speaker, { t.speaker = it })
        }
        FormRow(tr("Level")) {
            DeskSlider(SettingsStore.current.level, 0.05f..2f, "${(SettingsStore.current.level * 100).toInt()} %") { v ->
                SettingsStore.update { it.copy(level = v) } }
        }
        if (t.analogLike) return@Panel
        // a picture's error correction is in the Picture panel (DeskFec; the author 2026-12-20)
        if (t.content != "picture") DeskFec()
        FormRow(tr("Repair packets")) {
            DeskSlider(if (t.repair < 0) 10f else t.repair, 0f..100f, if (t.repair < 0) tr("auto") else "${t.repair.toInt()} %", 19) { t.repair = it }
        }
        if (t.repair >= 0) FormRow("") { DeskButton(tr("Repair: back to auto"), { t.repair = -1f }) }
        FormRow(tr("Block length")) {
            DeskSelect(depthChoices(t.builtDepth), if (t.fecFixed()) 0 else t.depth, { t.depth = it }, Modifier.weight(1f),
                enabled = !t.fecFixed())
        }
        FormRow("") { Hint(depthHint(t.depth)) }
        FormRow("") { Hint(blockLine(t)) }
        DeskCheck(tr("Encrypt"), t.encrypt, { t.encrypt = it }, tr("NOT allowed on amateur bands"))
        if (t.encrypt) OutlinedTextField(t.passphrase, { t.passphrase = it }, Modifier.fillMaxWidth(),
            label = { Text(tr("Passphrase")) }, singleLine = true, visualTransformation = PasswordVisualTransformation(),
            textStyle = MaterialTheme.typography.bodyMedium)
        val k = remember { t.keyInfo() }
        DeskCheck(tr("Sign"), t.sign && k != null, { if (k != null) t.sign = it },
            if (k == null) tr("make a signing key first (Storage → Keys)") else tr("with my callsign: legal on amateur bands"))
    }
}

/** Transmit / Stop, Send more, "⋮" (Save WAV, Self-test), then the plan or the progress. */
@Composable
private fun TxActionBar() {
    val t = TxModel
    val upToDate = t.upToDate()
    val keyMissing = t.keyMissing()
    Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        if (t.playing) DeskButton(tr("Stop"), { t.stop() }, Modifier.width(180.dp), color = LocalSignal.current.bad)
        else t.mainButton().let { (label, usable) ->
            DeskButton(label, { t.mainAction() }, Modifier.width(180.dp), enabled = usable, primary = true)
        }
        DeskButton(tr("Send more"), { t.play(more = true) }, enabled = upToDate && t.speakerFree && !t.analogLike)
        MoreMenu(listOf(
            Triple(tr("Save WAV…"), upToDate && !t.playing) { t.saveWav() },
            Triple(tr("Self-test: listen while sending"), upToDate && t.speakerFree && !RxModel.listening) { RxModel.listen(); t.play() },
        ))
        Spacer(Modifier.width(8.dp))
        val total = t.shownAirtime()
        Column(Modifier.weight(1f)) {
            if (t.playing && total > 0) {
                LinearProgressIndicator(progress = { (minOf(t.position, total) / total).toFloat() }, modifier = Modifier.fillMaxWidth())
                Text(clockText(minOf(t.position, total)) + " / " + clockText(total), fontSize = 12.sp)
            } else {
                val line = when {
                    keyMissing -> tr("Encryption is on: enter a passphrase (Advanced).")
                    t.playNote.isNotEmpty() -> t.playNote
                    else -> t.planLine()
                }
                Text(line, fontSize = 12.sp, fontFamily = FontFamily.Monospace, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}
