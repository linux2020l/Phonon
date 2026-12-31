package org.phonon.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.ui.platform.testTag
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.ui.draw.clip
import org.phonon.ui2.shrinkToFit
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.unit.sp
import androidx.compose.runtime.setValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.getValue
import androidx.compose.material3.Switch
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Checkbox
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.clickable
import androidx.compose.ui.unit.dp
import org.phonon.app.AudioDevices
import dev.chrisbanes.haze.hazeEffect
import dev.chrisbanes.haze.hazeSource

/**
 * The UI of both apps (the redesign, step c): UI v2's shell (ui2/Shell2.kt) with the
 * screens that call the core. The Android app (MainActivity) and the PC app both show
 * this; the old Android screens are gone (DECISIONS I5).
 */
@Composable
fun PhononMain(about: String) {
    // opening the app or touching it counts as use: a listening then does not stop by itself
    Box(Modifier.fillMaxSize().pointerInput(Unit) {
        awaitPointerEventScope {
            while (true) if (awaitPointerEvent(PointerEventPass.Initial).type == PointerEventType.Press) RxModel.keepListening()
        }
    }, propagateMinConstraints = true) {
        KeepListeningWhenOpened()
        Screens(about)
    }
}

/** (on its own, so that a focus change redraws nothing else) */
@Composable
private fun KeepListeningWhenOpened() {
    val focused = LocalWindowInfo.current.isWindowFocused
    LaunchedEffect(focused) { if (focused) RxModel.keepListening() }
}

@Composable
private fun Screens(about: String) {
    // the core's key folder, before any screen asks for the key (signing, Keys)
    remember { runCatching { org.phonon.app.CoreStation.setHome(org.phonon.app.keysDir().path) } }
    LaunchedEffect(Unit) { SettingsStore.load(); ModemList.restoreModem(); TxModel.restorePicture(); RxModel.loadSaved(); Talks.load()
        org.phonon.app.SignalPlayback.sweepOnce(TxModel.signalDir()) }
    val s = SettingsStore.current
    Lang.code = s.language                     // every tr() follows (Compose state)
    val theme = when (s.theme) { "Dark" -> ThemeMode.Dark; "Light" -> ThemeMode.Light; else -> ThemeMode.System }
    val look = Look.of(s.look)
    // (not before the settings are read: the icon would turn to the first look and back)
    if (SettingsStore.ready) LaunchedEffect(look, s.simpleIcon) { UiHooks.icon(look, s.simpleIcon) }
    org.phonon.ui2.PhononApp2(about, theme, look, onDark = { UiHooks.darkWindow(it, look) }) { screen, wide ->
        CrashDialog(about = about)             // the last crash's report, once (inside the theme)
        BetaNotice(about)                      // a 0.x version: what a beta means, once per version
        BadSettingsNotice()                    // settings.json could not be read: said once
        UpdateAsk(about)                       // the update check: asked once, then once a day
        SwitchDialog()                         // both tabs want to listen: the user chooses
        when (screen) {
            Screen.Receive -> org.phonon.ui2.ReceiveScreen2(wide)
            Screen.Settings -> SettingsScreen(wide, about)
            Screen.Transmit -> TransmitScreen(wide)
            Screen.Storage -> StorageScreen(wide)
            Screen.Link -> org.phonon.ui2.LinkScreen(wide)
        }
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.TopCenter) { org.phonon.ui2.RingingCard() }
    }
}

/** One microphone, one receiver: the other tab listens already (RxModel.take). What would be lost is said. */
@Composable
private fun SwitchDialog() {
    val m = RxModel
    val s = m.switch ?: return
    val linked = LinkModel.active
    val busy = m.receiving
    androidx.compose.material3.AlertDialog(onDismissRequest = { m.keepAsItIs() },
        title = { Text(tr(if (s.calls) "The Receive tab is listening" else if (linked) "There is a link now" else "The Link tab is waiting for a call")) },
        text = { Text(listOfNotNull(
            tr(if (busy) "Something is being received: the rest of it would be lost." else "").ifEmpty { null },
            tr(if (s.calls) "Only one of the two can listen. Stop it and go on here?"
               else if (linked) "Only one of the two can listen. End the link and listen here?"
               else "Only one of the two can listen. Stop waiting and listen here? A call is heard here too.")).joinToString(" ")) },
        confirmButton = { AppTextButton(onClick = { m.switchOver() }) { Text(tr(if (linked && !s.calls) "End the link" else "Switch")) } },
        dismissButton = { AppTextButton(onClick = { m.keepAsItIs() }) { Text(tr("Cancel")) } })
}

/** Columns on a wide window, one scrolling column on a phone. */
@Composable
fun Panes(wide: Boolean, vararg panes: @Composable () -> Unit) {
    if (wide) Row(Modifier.fillMaxSize().padding(16.dp), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        panes.forEach { p ->
            Column(Modifier.weight(1f).verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(12.dp)) { p() }
        }
    } else Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        panes.forEach { p -> Column(Modifier.widthIn(max = 720.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) { p() } }
    }
}

/**
 * The phone's one column with [bottom] in a bar pinned at the bottom (Transmit, Listen: the
 * author, 2026-12-15), over the column on a see-through background. The column ends with
 * empty room as high as the bar, so its last part can still scroll above it. The system's
 * navigation bar is already outside (MainActivity pads the whole app by safeDrawing).
 */
/** The bottom bar's test tag (MonkeyTest does not press what the bar covers). */
const val BOTTOM_BAR_TAG = "bottom-bar"

/** An outlined button's colours on the see-through bottom bar: a solid fill, enabled or
 *  not (the author, 2026-12-15: the page showed through "Send more" / "Open WAV…"). */
@Composable
fun barOutlinedColors(): androidx.compose.material3.ButtonColors = androidx.compose.material3.ButtonDefaults.outlinedButtonColors(
    containerColor = MaterialTheme.colorScheme.surface, disabledContainerColor = MaterialTheme.colorScheme.surface)

@Composable
fun PhonePanes(bottom: @Composable ColumnScope.() -> Unit, content: @Composable ColumnScope.() -> Unit) {
    var barPx by remember { mutableStateOf(0) }
    val barDp = with(androidx.compose.ui.platform.LocalDensity.current) { barPx.toDp() }
    // the bar shows the page under it blurred (the author, 2026-12-15): the column is Haze's
    // source, the bar draws it blurred and tinted (Android 11 and older: the tint alone)
    val haze = dev.chrisbanes.haze.rememberHazeState()
    val surface = MaterialTheme.colorScheme.surface
    Box(Modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize().hazeSource(haze).verticalScroll(rememberScrollState()).padding(12.dp).padding(bottom = barDp),
            verticalArrangement = Arrangement.spacedBy(12.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Column(Modifier.widthIn(max = 720.dp), verticalArrangement = Arrangement.spacedBy(12.dp), content = content)
        }
        Column(Modifier.align(Alignment.BottomCenter).fillMaxWidth()
            .hazeEffect(haze, dev.chrisbanes.haze.HazeStyle(backgroundColor = surface,
                tint = dev.chrisbanes.haze.HazeTint(surface.copy(alpha = 0.6f)), blurRadius = 16.dp,
                fallbackTint = dev.chrisbanes.haze.HazeTint(surface.copy(alpha = 0.88f))))
            .onSizeChanged { barPx = it.height }.testTag(BOTTOM_BAR_TAG).padding(horizontal = 12.dp, vertical = 8.dp),
            horizontalAlignment = Alignment.CenterHorizontally) {
            Column(Modifier.widthIn(max = 720.dp).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp), content = bottom)
        }
    }
}

/** Settings (the mockup's Settings screen; more groups arrive with their screens). */
@Composable
fun SettingsScreen(wide: Boolean, about: String) {
    val s = SettingsStore.current
    fun set(f: (Settings) -> Settings) = SettingsStore.update(f)
    val inputs = remember { AudioDevices.inputs().map { it.label } }
    val outputs = remember { AudioDevices.outputs().map { it.label } }
    val sources = remember { AudioDevices.sources() }
    // left: sound devices, receiving, pictures, updates; right: sending, radio, modes; About below
    val left: @Composable () -> Unit = {
        Section(tr("Audio")) {
            // a saved input missing today stays chosen, marked (listening then uses the microphone and says so)
            val missing = if (s.inputDevice in inputs) emptyList() else listOf(s.inputDevice to "${s.inputDevice} " + tr("(not connected)"))
            Dropdown(tr("Input"), missing + inputs.map { it to deviceName(it) }, s.inputDevice, { v -> set { it.copy(inputDevice = v) } })
            Dropdown(tr("Output"), outputs.map { it to deviceName(it) }, s.outputDevice, { v -> set { it.copy(outputDevice = v) } })
            if (sources.size > 1) Dropdown(tr("Microphone mode"), sources,
                if (sources.any { it.first == s.micSource }) s.micSource else sources.first().first,
                { v -> set { it.copy(micSource = v) } })
        }
        Section(tr("Receiving")) {
            SwitchRow(tr("Save everything received"), tr("pictures, files and messages as they complete"),
                s.autoSave) { v -> set { it.copy(autoSave = v) } }
            SwitchRow(tr("Stop when the transmission ends"), tr("after its end marker, once complete; an incomplete one keeps listening for Send more"),
                s.autoStop) { v -> set { it.copy(autoStop = v) } }
            Dropdown(tr("Stop when nothing is received for"), listOf(1, 2, 4, 8).map { it to trf("%d h", it) } + (0 to tr("never")),
                s.idleStopH, { v -> set { it.copy(idleStopH = v) } })
            SwitchRow(tr("Classic SSTV too"), tr("Martin, Scottie, PD, Robot, MMSSTV... next to Phonon (off: weak devices, false starts)"),
                s.detectSstv) { v -> set { it.copy(detectSstv = v) } }
            SwitchRow(tr("Save the audio heard"), tr("for analysis on the PC; large (about 5 MB a minute)"), s.saveAudio) { v -> set { it.copy(saveAudio = v) } }
            Segmented(tr("Packet map"), listOf(false to tr("Strip"), true to tr("Squares")), s.packetGrid) { v -> set { it.copy(packetGrid = v) } }
            // the oldest recordings go when a new one starts and the folder is over this (0 = no limit)
            Segmented(tr("Keep recordings up to"), listOf(0 to tr("No limit"), 1 to "1 GB", 5 to "5 GB", 20 to "20 GB"), s.keepRecordingsGb) { v ->
                set { it.copy(keepRecordingsGb = v) } }
            // the PC: where things go (two folders; Default = the app's own)
            UiHooks.pickFolder?.let { pick ->
                FolderRow(tr("Received pictures and files"), RxModel.receivedDir.path, s.receivedFolder.isNotBlank(), { set { it.copy(receivedFolder = "") }; RxModel.saveAgain() }) {
                    pick(RxModel.receivedDir.path) { p -> if (p != null) { set { it.copy(receivedFolder = p) }; RxModel.saveAgain() } }
                }
                FolderRow(tr("WAV files (recordings, Save WAV)"), RxModel.recordDir.path, s.wavFolder.isNotBlank(), { set { it.copy(wavFolder = "") } }) {
                    pick(RxModel.recordDir.path) { p -> if (p != null) set { it.copy(wavFolder = p) } }
                }
            }
        }
        PicturesSection()
        UpdatesSection(about)
    }
    val right: @Composable () -> Unit = {
        Section(tr("Sending")) {
            SwitchRow(tr("Build step for encrypted content"),
                tr("the key from the passphrase takes about 1 s on a PC and several on a phone: Build makes it before you press Transmit, so the sound starts at once (off: built by itself, after a pause in typing)"),
                s.buildEncrypted) { v -> set { it.copy(buildEncrypted = v) } }
            SwitchRow(tr("Send file names"), tr("everyone who receives a file sees its name; off: \"file.pdf\" is sent instead"),
                s.sendFileNames) { v -> set { it.copy(sendFileNames = v) } }
            // (E1: no size limit by modem any more, only this warning under the modem list)
            Dropdown(tr("Warn of a long airtime"), listOf(0 to tr("Never")) + listOf(5, 10, 15, 30, 60, 120).map { it to trf("over %d min", it) },
                s.longAirtimeMin, { v -> set { it.copy(longAirtimeMin = v) } })
            SwitchRow(tr("2K, 4K and 8K pictures"), tr("in the list of size limits; they take very long on air"), s.bigSizes) { v ->
                set { it.copy(bigSizes = v) } }
            // the row of recent modems stands on the phone's and tablet's Transmit only (the
            // PC's modem list is always in view)
            if (!isDesktop) SwitchRow(tr("Recent modems"), tr("the last modems used, one tap each, above what to send"), s.recentRow) { v ->
                set { it.copy(recentRow = v) } }
            // the queue (several files, each its own transmission): silence between two of them
            // (a VOX lets go, the receiver closes the last one; 0 = right after)
            Dropdown(tr("Pause between queued files"), listOf(0, 1, 2, 3, 5, 10, 20, 30).map { it to trf("%d s", it) },
                s.queueGapS, { v -> set { it.copy(queueGapS = v) } })
            SwitchRow(tr("End sound (M-FSK)"),
                tr("two short tones after the last block, so a listener hears the transmission is over"),
                s.endSound) { v -> set { it.copy(endSound = v) } }
        }
        // a radio through a cable (the old screens' two options, DECISIONS I5)
        Section(tr("Radio")) {
            Dropdown(tr("Tone before transmitting (VOX)"), listOf(0 to tr("Off"), 500 to "0.5 s", 1000 to "1 s"),
                s.leadInMs, { v -> set { it.copy(leadInMs = v) } })
            Hint(tr("keys a radio's VOX and opens a slow squelch before the signal starts"))
            SwitchRow(tr("FM pre-emphasis compensation"),
                tr("for an FM radio: lowers the top of the signal that the radio's pre-emphasis lifts into its limiter"),
                s.fmEmphasisComp) { v -> set { it.copy(fmEmphasisComp = v) } }
        }
        ModesSection()
    }
    val tabs: @Composable () -> Unit = {
        org.phonon.ui2.Seg2(listOf(false to tr("General"), true to tr("Personalisation")), SettingsNav.personal, { SettingsNav.personal = it })
    }
    val (first, second) = if (SettingsNav.personal) Pair<@Composable () -> Unit, @Composable () -> Unit>({ LookSection(wide); LanguageSection() }, { WaterfallSection() })
        else left to right
    // the PC (the author): two columns that scroll TOGETHER (one scroll for the page), the
    // About footer across the bottom; a phone: one column
    if (wide && isDesktop) CompactUi {
        // (each tab its own scroll: the other's place would mean nothing here)
        Column(Modifier.fillMaxSize().verticalScroll(androidx.compose.runtime.key(SettingsNav.personal) { rememberScrollState() }).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Box(Modifier.widthIn(max = 420.dp)) { tabs() }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(12.dp)) { first() }
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(12.dp)) { second() }
            }
            if (!SettingsNav.personal) AboutFooter(about)
        }
    } else androidx.compose.runtime.key(SettingsNav.personal) {
        Panes(false, { tabs(); first(); second(); if (!SettingsNav.personal) AboutFooter(about) })
    }
}

/** Settings' tab: everything the app does, or how it looks (the author, 2026-12-31). Kept while the app runs. */
object SettingsNav { var personal by mutableStateOf(false) }

/** Settings -> Personalisation: the colours, dark or light, the icon. */
@Composable
private fun LookSection(wide: Boolean) {
    val s = SettingsStore.current
    fun set(f: (Settings) -> Settings) = SettingsStore.update(f)
    val t = org.phonon.ui2.tok()
    Section(tr("Theme")) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            for (l in Look.entries) {
                val on = l.id == Look.of(s.look).id
                val shape = androidx.compose.foundation.shape.RoundedCornerShape(12.dp)
                Column(Modifier.weight(1f).clip(shape).background(if (on) t.accentSoft else androidx.compose.ui.graphics.Color.Transparent)
                    .border(if (on) 2.dp else 1.dp, if (on) t.accent else t.line, shape)
                    .clickable { set { it.copy(look = l.id) } }.padding(horizontal = 7.dp, vertical = 8.dp),
                    horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(5.dp)) {
                    MarkOf(l.mark.first, l.mark.second, Modifier.size(40.dp))
                    Text(tr(l.title), Modifier.shrinkToFit(), fontSize = 13.sp, maxLines = 1, color = if (on) t.fg else t.muted)
                }
            }
        }
        Segmented(tr("Brightness of the app"), listOf("System" to tr("System"), "Dark" to tr("Dark"), "Light" to tr("Light")), s.theme) { v ->
            set { it.copy(theme = v) } }
        Segmented(tr("Icon"), listOf(false to tr("Detailed"), true to tr("Simple")), s.simpleIcon) { v -> set { it.copy(simpleIcon = v) } }
        Hint(if (isDesktop) tr("The icon of the window and near the clock; a shortcut keeps its own.")
             else tr("The icon changes when you leave the app and nothing is on air. Its shortcut on the home screen may have to be put there again."))
        if (wide) Segmented(tr("Received picture (wide window)"), listOf("left" to tr("On the left"), "right" to tr("On the right")),
            if (s.pictureRight) "right" else "left") { v -> set { it.copy(pictureRight = v == "right") } }
    }
}

@Composable
private fun LanguageSection() {
    Section(tr("Language")) {
        Segmented(null, listOf("en" to tr("English"), "uk" to tr("Українська")), SettingsStore.current.language) { v ->
            SettingsStore.update { it.copy(language = v) } }
        Hint(tr("Changes at once. More languages later: one file of texts each."))
    }
}

/** Settings -> Personalisation: what the receiver's panel shows, and how. */
@Composable
private fun WaterfallSection() {
    val s = SettingsStore.current
    fun set(f: (Settings) -> Settings) = SettingsStore.update(f)
    Section(tr("Waterfall")) {
        SwitchRow(tr("Waterfall"), tr("the spectrum over time; off saves a little battery (not recommended: it shows what the radio hears)"),
            s.waterfall) { v -> set { it.copy(waterfall = v) } }
        if (s.waterfall) {
            Segmented(tr("The panel shows"), listOf(false to tr("Waterfall"), true to tr("Constellation")), s.constellation) { v ->
                set { it.copy(constellation = v) } }
            Hint(tr("A tap on the panel switches too. The constellation: the received points of the last two blocks."))
            SwitchRow(tr("Constellation after a reception"), tr("for 10 s, then the waterfall again; it stays if listening has stopped"),
                s.constellationAfter) { v -> set { it.copy(constellationAfter = v) } }
            Segmented(tr("Refresh"), listOf(10 to "10 Hz", 25 to "25 Hz", 50 to "50 Hz", 100 to "100 Hz"), s.waterfallFps) { v ->
                set { it.copy(waterfallFps = v) } }
            Hint(tr("How often the picture moves (applies on the next Listen); higher = smoother, a little more CPU."))
            LabeledSlider(tr("Speed"), s.waterfallRowsPerS.toFloat(), 5f..100f, 18, { trf("%d rows/s", it.toInt()) }) { v ->
                set { it.copy(waterfallRowsPerS = v.toInt()) } }
            Segmented(tr("Band"), listOf("full" to tr("Full"), "auto" to tr("Auto"), "manual" to tr("Manual")),
                s.waterfallBand) { v -> set { it.copy(waterfallBand = v) } }
            Hint(tr("Auto: zooms to the band of the transmission being received or of the link, else full 0–24 kHz."))
            if (s.waterfallBand == "manual") {
                LabeledSlider(tr("From"), s.zoomFromHz.toFloat(), 0f..23800f, 237, { "${it.toInt()} Hz" }) { v ->
                    set { it.copy(zoomFromHz = v.toInt(), zoomToHz = maxOf(it.zoomToHz, v.toInt() + 200)) } }
                LabeledSlider(tr("To"), s.zoomToHz.toFloat(), 200f..24000f, 237, { "${it.toInt()} Hz" }) { v ->
                    set { it.copy(zoomToHz = v.toInt(), zoomFromHz = minOf(it.zoomFromHz, v.toInt() - 200)) } }
            }
            Dropdown(tr("Frequency resolution"), listOf(1024 to tr("1024 (47 Hz)"), 2048 to tr("2048 (23 Hz)"),
                4096 to tr("4096 (12 Hz)"), 8192 to tr("8192 (6 Hz)")), s.fftSize, { v -> set { it.copy(fftSize = v) } })
            Hint(tr("A zoomed band takes a finer one by itself, up to 8192."))
            // right = more contrast = fewer dB from dark to full colour (it ran the other way
            // round: the author had it at its "maximum", 80 dB, and saw the least)
            LabeledSlider(tr("Contrast"), 90f - s.waterfallRange, 10f..80f, 13, { trf("%d dB range", (90.5f - it).toInt()) }) { v ->
                set { it.copy(waterfallRange = (90.5f - v).toInt()) } }
            LabeledSlider(tr("Brightness"), s.waterfallBrightness.toFloat(), -10f..20f, 5, { "%+d dB".format((it + if (it < 0) -0.5f else 0.5f).toInt()) }) { v ->
                set { it.copy(waterfallBrightness = (v + if (v < 0) -0.5f else 0.5f).toInt()) } }
            Segmented(tr("Colours"), listOf("classic" to tr("Classic"), "theme" to tr("Theme"), "grey" to tr("Grey")),
                s.waterfallColours) { v -> set { it.copy(waterfallColours = v) } }
            SwitchRow(tr("Spectrum line above"), tr("the level per frequency now, as on a WebSDR"), s.spectrumPlot) { v ->
                set { it.copy(spectrumPlot = v) } }
        }
    }
}

/**
 * Settings -> Modes (ROADMAP 25.4): a switch per family and a checkbox per mode. Hidden modes
 * only leave the transmit list; the receiver still decodes everything.
 */
@Composable
private fun ModesSection() {
    val s = SettingsStore.current
    var open by remember { mutableStateOf<String?>(null) }
    val families = listOf("digital" to tr("Phonon"), "neural" to tr("ML modems"), "sstv" to tr("Classic SSTV"))
    Section(tr("Modes in the transmit list")) {
        families.forEach { (fam, title) ->
            val ids = ModemList.modems.filter { it.family == fam }
            val shown = ids.count { it.id !in s.hidden }
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f).clickable { open = if (open == fam) null else fam }) {
                    Text(title, style = MaterialTheme.typography.bodyLarge)
                    Hint(trf("%d of %d shown · tap to choose", shown, ids.size))
                }
                Box(Modifier.clickable {
                    val on = shown == 0
                    SettingsStore.update { st -> st.copy(hidden = if (on) st.hidden - ids.map { it.id }.toSet()
                        else st.hidden + ids.map { it.id }) }
                }) { org.phonon.ui2.SwitchTrack(shown > 0) }
            }
            if (open == fam) Column {
                ids.forEach { m ->
                    Row(Modifier.fillMaxWidth().clickable {
                        SettingsStore.update { st -> st.copy(hidden = if (m.id in st.hidden) st.hidden - m.id else st.hidden + m.id) }
                    }, verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(checked = m.id !in s.hidden, onCheckedChange = null)
                        Text(m.listName, fontSize = 14.sp)
                    }
                }
            }
        }
        Hint(tr("Hidden modes leave the transmit list only: everything is still received."))
        SwitchRow(tr("Group Phonon by modulation"), tr("folders BPSK, QPSK, 16QAM, ... instead of Radio / Close range / Ultrasound"),
            s.groupByModulation) { on -> SettingsStore.update { it.copy(groupByModulation = on) } }
        // (no "List height" any more: the phone's modem list is a drop-down now, the author 2026-12-15)
    }
}

/**
 * Settings -> Pictures (ROADMAP 21): the crop step after picking, and the callsign drawn on
 * sent pictures (the simple version: a corner and a size; white with a black outline).
 */
@Composable
private fun PicturesSection() {
    val s = SettingsStore.current
    fun set(f: (Settings) -> Settings) = SettingsStore.update(f)
    Section(tr("Pictures")) {
        SwitchRow(tr("Crop after picking"), tr("frame, ratio, turn, mirror; Crop on Transmit any time"), s.cropAfterPick) { v ->
            set { it.copy(cropAfterPick = v) } }
        SwitchRow(tr("Callsign on the picture"), tr("what people see, as on SSTV pictures (the signature proves the sender)"),
            s.callsignOnPicture) { v ->
            // the key's callsign as a start when none is set
            val fromKey = if (v && s.callsign.isBlank()) runCatching {
                TxModel.keyInfo()?.callsign }.getOrNull() else null
            set { it.copy(callsignOnPicture = v, callsign = fromKey ?: it.callsign) }
        }
        if (s.callsignOnPicture) {
            androidx.compose.material3.OutlinedTextField(s.callsign, { v -> set { it.copy(callsign = v.uppercase().take(16)) } },
                fieldHeight.fillMaxWidth(), label = { Text(tr("Callsign")) }, singleLine = true)
            Segmented(tr("Corner"), listOf("top-left" to tr("↖"), "top-right" to tr("↗"), "bottom-left" to tr("↙"), "bottom-right" to tr("↘")),
                s.callsignCorner) { v -> set { it.copy(callsignCorner = v) } }
            LabeledSlider(tr("Size"), s.callsignSize.toFloat(), 4f..20f, 15, { "${(it + 0.5f).toInt()} %" }) { v ->
                set { it.copy(callsignSize = (v + 0.5f).toInt()) } }
        }
    }
}

/** A folder setting: its path, Change…, and Default when it is not the app's own folder. */
@Composable
private fun FolderRow(title: String, path: String, custom: Boolean, onDefault: () -> Unit, onChange: () -> Unit) {
    Column {
        Text(title, style = MaterialTheme.typography.bodyLarge)
        Text(path, fontSize = 12.sp, lineHeight = 16.sp, fontFamily = androidx.compose.ui.text.font.FontFamily.Monospace,
            color = MaterialTheme.colorScheme.onSurfaceVariant)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            AppOutlinedButton(onClick = onChange) { Text(tr("Change…")) }
            if (custom) AppTextButton(onClick = onDefault) { Text(tr("Default")) }
        }
    }
}
