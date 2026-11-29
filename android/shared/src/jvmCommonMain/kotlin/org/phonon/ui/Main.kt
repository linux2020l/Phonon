package org.phonon.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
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

/**
 * The new UI of both apps (the redesign, step c): the shell (PhononApp, commonMain) with the
 * screens that call the core. The Android app opens it as "Phonon (new UI)" next to the old
 * screens until it does everything they do; the PC app is this.
 */
@Composable
fun PhononMain(about: String) {
    // the core's key folder, before any screen asks for the key (signing, Keys)
    remember { runCatching { org.phonon.app.Core.str("set_home", org.phonon.app.keysDir().path) } }
    LaunchedEffect(Unit) { SettingsStore.load(); RxModel.loadSaved() }
    val s = SettingsStore.current
    val theme = when (s.theme) { "Dark" -> ThemeMode.Dark; "Light" -> ThemeMode.Light; else -> ThemeMode.System }
    PhononApp(about, theme, onDark = { UiHooks.darkWindow(it) }) { screen, wide ->
        when (screen) {
            Screen.Settings -> SettingsScreen(wide, about)
            Screen.Receive -> ReceiveScreen(wide)
            Screen.Transmit -> TransmitScreen(wide)
            Screen.Keys -> KeysScreen(wide)
            Screen.Channel -> ChannelScreen(wide)
            else -> Placeholder(screen, wide)
        }
    }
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

/** Settings (the mockup's Settings screen; more groups arrive with their screens). */
@Composable
fun SettingsScreen(wide: Boolean, about: String) {
    val s = SettingsStore.current
    fun set(f: (Settings) -> Settings) = SettingsStore.update(f)
    val inputs = remember { AudioDevices.inputs().map { it.label } }
    val sources = remember { AudioDevices.sources() }
    Panes(wide, {
        Section("Receiving") {
            SwitchRow("Save everything received", "pictures, files and messages as they complete",
                s.autoSave) { v -> set { it.copy(autoSave = v) } }
            SwitchRow("Stop when the transmission ends", "after its end marker, once complete; an incomplete one keeps listening for Send more",
                s.autoStop) { v -> set { it.copy(autoStop = v) } }
            SwitchRow("Classic SSTV too", "Martin, Scottie, PD, Robot, MMSSTV... next to Phonon (off: weak devices, false starts)",
                s.detectSstv) { v -> set { it.copy(detectSstv = v) } }
            SwitchRow("Save the audio heard", "for analysis on the PC; large (about 5 MB a minute)", s.saveAudio) { v -> set { it.copy(saveAudio = v) } }
            Segmented("Packet map", listOf(false to "Strip", true to "Squares"), s.packetGrid) { v -> set { it.copy(packetGrid = v) } }
            // the PC: where things go (two folders; Default = the app's own)
            UiHooks.pickFolder?.let { pick ->
                FolderRow("Received pictures and files", RxModel.receivedDir.path, s.receivedFolder.isNotBlank(), { set { it.copy(receivedFolder = "") } }) {
                    pick(RxModel.receivedDir.path) { p -> if (p != null) set { it.copy(receivedFolder = p) } }
                }
                FolderRow("WAV files (recordings, Save WAV)", RxModel.recordDir.path, s.wavFolder.isNotBlank(), { set { it.copy(wavFolder = "") } }) {
                    pick(RxModel.recordDir.path) { p -> if (p != null) set { it.copy(wavFolder = p) } }
                }
            }
        }
        Section("Waterfall") {
            SwitchRow("Waterfall", "the spectrum over time; off saves a little battery (not recommended: it shows what the radio hears)",
                s.waterfall) { v -> set { it.copy(waterfall = v) } }
            if (s.waterfall) {
                LabeledSlider("Speed", s.waterfallRowsPerS.toFloat(), 5f..50f, 8, { "${it.toInt()} rows/s" }) { v ->
                    set { it.copy(waterfallRowsPerS = v.toInt()) } }
                Dropdown("Frequency resolution", listOf(1024 to "1024 (47 Hz)", 2048 to "2048 (23 Hz)",
                    4096 to "4096 (12 Hz)", 8192 to "8192 (6 Hz)"), s.fftSize, { v -> set { it.copy(fftSize = v) } })
                LabeledSlider("Contrast", s.waterfallRange.toFloat(), 20f..80f, 11, { "${(it + 0.5f).toInt()} dB range" }) { v ->
                    set { it.copy(waterfallRange = (v + 0.5f).toInt()) } }
                LabeledSlider("Brightness", s.waterfallBrightness.toFloat(), -10f..20f, 5, { "%+d dB".format((it + if (it < 0) -0.5f else 0.5f).toInt()) }) { v ->
                    set { it.copy(waterfallBrightness = (v + if (v < 0) -0.5f else 0.5f).toInt()) } }
                Segmented("Colours", listOf("phosphor" to "Phosphor", "classic" to "Classic", "grey" to "Grey"),
                    s.colours) { v -> set { it.copy(colours = v) } }
                SwitchRow("Spectrum line above", "the level per frequency now, as on a WebSDR", s.spectrumPlot) { v ->
                    set { it.copy(spectrumPlot = v) } }
            }
        }
    }, {
        Section("Audio") {
            Dropdown("Input", inputs.map { it to it }, s.inputDevice, { v -> set { it.copy(inputDevice = v) } })
            if (sources.size > 1) Dropdown("Microphone mode", sources,
                if (sources.any { it.first == s.micSource }) s.micSource else sources.first().first,
                { v -> set { it.copy(micSource = v) } })
        }
        Section("Look and language") {
            Segmented("Theme", listOf("System" to "System", "Dark" to "Dark", "Light" to "Light"), s.theme) { v ->
                set { it.copy(theme = v) } }
            Segmented("Language", listOf("en" to "English", "uk" to "Українська"), s.language) { v ->
                set { it.copy(language = v) } }
            if (wide) Segmented("Received picture (wide window)", listOf("left" to "Left", "right" to "Right"),
                if (s.pictureRight) "right" else "left") { v -> set { it.copy(pictureRight = v == "right") } }
            Hint("The Ukrainian texts arrive with the finished screens; more languages later (one file each).")
        }
        PicturesSection()
        ModesSection()
        Section("About") {
            Text(about)
            Hint("Pictures, files, text and voice as sound, without internet. Free software: GPL-3.0-or-later. Author: Reyni.")
        }
    })
}


/**
 * Settings -> Modes (ROADMAP 25.4): a switch per family and a checkbox per mode. Hidden modes
 * only leave the transmit list; the receiver still decodes everything.
 */
@Composable
private fun ModesSection() {
    val s = SettingsStore.current
    var open by remember { mutableStateOf<String?>(null) }
    val families = listOf("digital" to "Phonon digital", "analog" to "Phonon analog", "sstv" to "Classic SSTV")
    Section("Modes in the transmit list") {
        families.forEach { (fam, title) ->
            val ids = TxModel.modems.filter { it.family == fam }
            val shown = ids.count { it.id !in s.hidden }
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f).clickable { open = if (open == fam) null else fam }) {
                    Text(title, style = MaterialTheme.typography.bodyLarge)
                    Hint("$shown of ${ids.size} shown · tap to choose")
                }
                Switch(checked = shown > 0, onCheckedChange = { on ->
                    SettingsStore.update { st -> st.copy(hidden = if (on) st.hidden - ids.map { it.id }.toSet()
                        else st.hidden + ids.map { it.id }) }
                })
            }
            if (open == fam) Column {
                ids.forEach { m ->
                    Row(Modifier.fillMaxWidth().clickable {
                        SettingsStore.update { st -> st.copy(hidden = if (m.id in st.hidden) st.hidden - m.id else st.hidden + m.id) }
                    }, verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(checked = m.id !in s.hidden, onCheckedChange = null)
                        Text(m.label.substringBefore("  ("), fontSize = 14.sp)
                    }
                }
            }
        }
        Hint("Hidden modes leave the transmit list only: everything is still received.")
        LabeledSlider("List height", s.modemRows.toFloat(), 3f..10f, 6, { "${(it + 0.5f).toInt()} modems" }) { v ->
            SettingsStore.update { it.copy(modemRows = (v + 0.5f).toInt()) }
        }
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
    Section("Pictures") {
        SwitchRow("Crop after picking", "frame, ratio, turn, mirror; Crop on Transmit any time", s.cropStep) { v ->
            set { it.copy(cropStep = v) } }
        SwitchRow("Callsign on the picture", "what people see, as on SSTV pictures (the signature proves the sender)",
            s.callsignOnPicture) { v ->
            // the key's callsign as a start when none is set
            val fromKey = if (v && s.callsign.isBlank()) runCatching {
                TxModel.keyInfo()["callsign"]?.let { (it as kotlinx.serialization.json.JsonPrimitive).content } }.getOrNull() else null
            set { it.copy(callsignOnPicture = v, callsign = fromKey ?: it.callsign) }
        }
        if (s.callsignOnPicture) {
            androidx.compose.material3.OutlinedTextField(s.callsign, { v -> set { it.copy(callsign = v.uppercase().take(16)) } },
                Modifier.fillMaxWidth(), label = { Text("Callsign") }, singleLine = true)
            Segmented("Corner", listOf("top-left" to "↖", "top-right" to "↗", "bottom-left" to "↙", "bottom-right" to "↘"),
                s.callsignCorner) { v -> set { it.copy(callsignCorner = v) } }
            LabeledSlider("Size", s.callsignSize.toFloat(), 4f..20f, 15, { "${(it + 0.5f).toInt()} %" }) { v ->
                set { it.copy(callsignSize = (v + 0.5f).toInt()) } }
        }
    }
}

/** A folder setting: its path, Change…, and Default when it is not the app's own folder. */
@Composable
private fun FolderRow(title: String, path: String, custom: Boolean, onDefault: () -> Unit, onChange: () -> Unit) {
    Column {
        Text(title, style = MaterialTheme.typography.bodyLarge)
        Text(path, fontSize = 12.sp, fontFamily = androidx.compose.ui.text.font.FontFamily.Monospace,
            color = MaterialTheme.colorScheme.onSurfaceVariant)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            androidx.compose.material3.OutlinedButton(onClick = onChange) { Text("Change…") }
            if (custom) androidx.compose.material3.TextButton(onClick = onDefault) { Text("Default") }
        }
    }
}
