package org.phonon.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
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
        if (t.image == null) UiHooks.testCard()?.let { t.image = it; t.imageName = "test card" }
        if (t.sizeIdx < 0) t.sizeIdx = t.defaultSize
    }
    // the content follows its settings at once (encoding one picture is quick); the pause
    // makes a burst of changes cost one encode; the signal waits for Build
    LaunchedEffect(t.content, t.image, t.file, t.text, t.voice, t.edit, t.stamp(), t.sizeIdx, t.mode, t.quality.toInt(), t.grey, t.modem) {
        delay(300)
        t.encode()
    }
    if (wide) Panes(true, { TxPresets(); TxContent(true) }, { TxModems() }, { TxActions(); TxPacketMap(); TxAdvanced() })
    else Panes(false, { TxPresets(); TxContent(); TxModems(); TxActions(); TxPacketMap(); TxAdvanced() })
}

@Composable
private fun TxPresets() {
    val t = TxModel
    Section("Where the sound goes") {
        Segmented(null, PRESETS.map { it.third to it.second }, t.modem) { m ->
            t.modem = m
            t.family = "digital"
        }
        Hint(when (t.modem) {
            "narrow-bpsk" -> "Radio: a walkie-talkie or SSB, the most robust."
            "room-16qam" -> "Room: speaker to microphone across a room."
            "air-16qam" -> "Close: phone next to the speaker, fast."
            "ultra-16qam" -> "Ultrasound: 17-20 kHz, nearly silent to people (experimental)."
            else -> "Modem chosen below."
        })
    }
}

@Composable
private fun TxContent(wide: Boolean = false) {
    val t = TxModel
    val sig = LocalSignal.current
    Section(null) {
        Segmented("What to send", listOf("picture" to "Picture", "file" to "File", "text" to "Text", "voice" to "Voice"), t.content) { t.content = it }
        when (t.content) {
            "picture" -> {
                val img = t.image
                if (t.editing && img != null) CropEditor(img) { t.editing = false }
                else Box((if (wide) Modifier.fillMaxWidth().height(210.dp) else Modifier.fillMaxWidth().aspectRatio(4f / 3f))
                    .clip(RoundedCornerShape(10.dp)).background(sig.scope),
                    contentAlignment = Alignment.Center) {
                    val p = t.preview
                    if (p != null) Image(p, null, Modifier.fillMaxSize(), contentScale = ContentScale.Fit,
                        filterQuality = FilterQuality.Medium)
                    else Text("Pick a picture", color = sig.scopeFg)
                    Text("RX PREVIEW", fontSize = 10.sp, color = sig.scopeFg,
                        modifier = Modifier.align(Alignment.BottomStart).background(sig.scope.copy(alpha = 0.7f)).padding(6.dp))
                }
                Text(t.info, fontSize = 12.sp, fontFamily = FontFamily.Monospace)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(onClick = { UiHooks.openFile("image/*") { b, n -> if (b != null) t.post { t.setImage(b, n ?: "picture") } } }) {
                        Text("Pick picture")
                    }
                    OutlinedButton(onClick = { UiHooks.testCard()?.let { t.setImage(it, "test card", crop = false) } }) { Text("Test card") }
                    if (img != null && !t.editing) OutlinedButton(onClick = { t.editing = true }) {
                        Text(if (t.edit.identity) "Crop" else "Crop ✓")
                    }
                }
                if (!t.modem.startsWith("sstv-")) {
                    Dropdown("Size limit", t.sizes.indices.map { it to t.sizes[it].first }, t.sizeIdx.coerceAtLeast(0), { t.sizeIdx = it })
                    if (!t.analogLike) Dropdown("Mode", listOf("whole" to "whole picture", "hybrid" to "hybrid (preview + 2×2 tiles)",
                        "tiles" to "2×2 tiles", "strips" to "4 strips (top down)"), t.mode, { t.mode = it })
                    LabeledSlider(if (t.modem.endsWith("-analog")) "Detail sent" else "WebP quality", t.quality, 5f..100f,
                        shown = { "${it.toInt()}" }) { t.quality = it }
                    SwitchRow("Greyscale", "about a third smaller", t.grey) { t.grey = it }
                } else Hint("SSTV: the mode fixes size and quality; the picture is cropped to fit.")
            }
            "file" -> {
                Text(if (t.file == null) "No file chosen" else t.fileName, fontWeight = FontWeight.SemiBold)
                if (t.info.isNotEmpty() && t.file != null) Text(t.info, fontSize = 12.sp, fontFamily = FontFamily.Monospace)
                Button(onClick = { UiHooks.openFile("*/*") { b, n -> if (b != null) { t.file = b; t.fileName = n ?: "file" } } }) {
                    Text("Pick file")
                }
            }
            "voice" -> {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(onClick = { t.toggleVoice() }) { Text(if (t.recordingVoice) "■  Stop recording" else "●  Record") }
                    OutlinedButton(enabled = t.voice != null && !t.recordingVoice, onClick = { t.playVoice() }) { Text("▶  Play") }
                }
                Text(when {
                    t.recordingVoice -> "Recording… press Stop recording when done."
                    t.voiceNote.isNotEmpty() -> t.voiceNote
                    t.voice == null -> "Record a voice message (Opus, ~0.8 kB per second of speech)."
                    else -> String.format(Locale.US, "%.1f s recorded · ", t.voiceSeconds) + t.info
                }, fontSize = 12.sp, fontFamily = FontFamily.Monospace)
            }
            else -> {
                OutlinedTextField(t.text, { t.text = it }, Modifier.fillMaxWidth().heightIn(min = 120.dp),
                    label = { Text("Message") })
                if (t.info.isNotEmpty() && t.text.isNotBlank()) Text(t.info, fontSize = 12.sp, fontFamily = FontFamily.Monospace)
            }
        }
    }
}

@Composable
private fun TxModems() {
    val t = TxModel
    val s = SettingsStore.current
    val fams = listOf("digital" to "Phonon", "analog" to "Analog", "sstv" to "SSTV", "fav" to "★")
    val list = t.modems.filter { m ->
        if (t.family == "fav") m.id in s.favourites else m.family == t.family && m.id !in s.hidden
    }
    LaunchedEffect(t.family, t.encodeVersion) { t.computeAirtimes(list) }
    Section("Modem") {
        Segmented(null, fams, t.family) { t.family = it }
        if (list.isEmpty()) Hint(if (t.family == "fav") "Star a modem (☆) to keep it here." else "All modes of this family are hidden (Settings).")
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
        Column(Modifier.heightIn(max = (52 * s.modemRows).dp).nestedScroll(edge).verticalScroll(rememberScrollState())) {
            list.forEach { m ->
                val sel = m.id == t.modem
                Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp))
                    .background(if (sel) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surface)
                    .clickable { t.modem = m.id }.padding(horizontal = 4.dp, vertical = 2.dp),
                    verticalAlignment = Alignment.CenterVertically) {
                    RadioButton(selected = sel, onClick = { t.modem = m.id })
                    Text(m.label.substringBefore("  ("), Modifier.weight(1f), fontSize = 14.sp)
                    Text(t.airtimes[m.id]?.let { airtimeText(it) } ?: "…", fontSize = 12.sp,
                        fontFamily = FontFamily.Monospace, textAlign = TextAlign.End, modifier = Modifier.width(64.dp))
                    val fav = m.id in s.favourites
                    Text(if (fav) "★" else "☆", fontSize = 20.sp, color = if (fav) LocalSignal.current.warn else MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.clickable {
                            SettingsStore.update { it.copy(favourites = if (fav) it.favourites - m.id else it.favourites + m.id) }
                        }.padding(8.dp))
                }
            }
        }
        Hint("Time on air for this content with each modem's defaults.")
    }
}

private fun airtimeText(s: Double): String = when {
    s < 60 -> String.format(Locale.US, "%.0f s", s)
    s < 3600 -> String.format(Locale.US, "%d:%02d", (s / 60).toInt(), (s % 60).toInt())
    else -> String.format(Locale.US, "%.1f h", s / 3600)
}

@Composable
private fun TxActions() {
    val t = TxModel
    val upToDate = t.builtKey == t.key()
    val hasSource = when (t.content) { "picture" -> t.image != null; "file" -> t.file != null; "voice" -> t.voice != null && !t.recordingVoice; else -> t.text.isNotBlank() }
    val keyMissing = t.encrypt && t.passphrase.isEmpty() && !t.analogLike
    Section(null) {
        if (t.playing) Button(onClick = { t.stop() }, modifier = Modifier.fillMaxWidth().height(56.dp),
            colors = ButtonDefaults.buttonColors(containerColor = LocalSignal.current.bad)) {
            Text("Stop", fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
        } else Button(onClick = { if (upToDate) t.play() else t.build() },
            enabled = hasSource && !keyMissing && !t.building, modifier = Modifier.fillMaxWidth().height(56.dp)) {
            Text(if (t.building) "Building…" else if (upToDate) (if (t.beacon) "Transmit (beacon)" else "Transmit") else "Build signal",
                fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedButton(onClick = { t.play(more = true) }, enabled = upToDate && !t.playing && !t.analogLike,
                modifier = Modifier.weight(1f)) { Text("Send more") }
            OutlinedButton(onClick = { t.saveWav() }, enabled = upToDate && !t.playing, modifier = Modifier.weight(1f)) {
                Text("Save WAV")
            }
        }
        // self-test: listen on this device while it transmits (full duplex)
        OutlinedButton(onClick = { RxModel.listen(); if (upToDate) t.play() }, enabled = upToDate && !t.playing && !RxModel.listening,
            modifier = Modifier.fillMaxWidth()) { Text("Self-test: listen while sending") }
        if (keyMissing) Hint("Encryption is on: enter a passphrase (Advanced).")
        Text(if (upToDate || t.building) t.plan else if (t.builtKey != null) "Settings changed: press Build signal." else "",
            fontSize = 12.sp, fontFamily = FontFamily.Monospace)
        val total = if (t.playingAirtime > 0) t.playingAirtime else t.airtime
        if (t.playing && total > 0) {
            LinearProgressIndicator(progress = { (minOf(t.position, total) / total).toFloat() }, modifier = Modifier.fillMaxWidth())
            Text(String.format(Locale.US, "%.1f / %.1f s", minOf(t.position, total), total), fontSize = 12.sp)
        }
        if (t.playNote.isNotEmpty()) Hint(t.playNote)
    }
}

@Composable
private fun TxAdvanced() {
    val t = TxModel
    var open by remember { mutableStateOf(false) }
    Section(null) {
        Row(Modifier.fillMaxWidth().clickable { open = !open }, verticalAlignment = Alignment.CenterVertically) {
            Text("Advanced", Modifier.weight(1f), fontWeight = FontWeight.SemiBold)
            Text(if (open) "▲" else "▼")
        }
        if (open) {
            SwitchRow("Beacon", "repeat until Stop (a picture for whoever tunes in)", t.beacon) { t.beacon = it }
            Segmented("Speaker", listOf("both" to "Both", "left" to "Left", "right" to "Right"), t.speaker) { t.speaker = it }
            Hint("16QAM and denser: one speaker (two cancel each other at some frequencies).")
            LabeledSlider("Level", SettingsStore.current.level, 0.05f..2f, shown = { "${(it * 100).toInt()} %" }) { v ->
                SettingsStore.update { it.copy(level = v) } }
            if (!t.analogLike) {
                Dropdown("Error correction", listOf("auto" to "auto (by modem)", "ldpc12" to "LDPC 1/2 (robust)",
                    "ldpc23" to "LDPC 2/3", "ldpc" to "LDPC 7/8 (fast)", "rs" to "Reed-Solomon (old)"), t.fec, { t.fec = it })
                LabeledSlider("Repair packets", if (t.repair < 0) 10f else t.repair, 0f..100f, 19,
                    shown = { if (t.repair < 0) "auto" else "${it.toInt()} %" }) { t.repair = it }
                if (t.repair >= 0) OutlinedButton(onClick = { t.repair = -1f }) { Text("Repair: back to auto") }
                Dropdown("Interleaving depth", listOf(0 to "auto (by modem)", 1 to "1", 4 to "4", 8 to "8", 16 to "16",
                    24 to "24", 48 to "48"), t.depth, { t.depth = it })
                Dropdown("Band", listOf("own" to "the modem's own band", "1000-2000" to "1000-2000 Hz (narrow radio filter)",
                    "300-2700" to "300-2700 Hz (SSB / voice channel)"), t.band, { t.band = it })
                SwitchRow("Encrypt", "with a passphrase: NOT allowed on amateur bands", t.encrypt) { t.encrypt = it }
                if (t.encrypt) OutlinedTextField(t.passphrase, { t.passphrase = it }, Modifier.fillMaxWidth(),
                    label = { Text("Passphrase") }, singleLine = true, visualTransformation = PasswordVisualTransformation())
                val k = remember { t.keyInfo() }
                SwitchRow("Sign", if (k.isEmpty()) "make a signing key first (Keys)" else "with my callsign: legal on amateur bands",
                    t.sign && k.isNotEmpty()) { if (k.isNotEmpty()) t.sign = it }
            }
        }
    }
}


/** The packets of the built signal: grey not sent, green sent, amber on air now (follows
 *  the playback position). One row per object (picture part / file part). */
@Composable
private fun TxPacketMap() {
    val t = TxModel
    if (t.mapRows.isEmpty() || t.builtKey != t.key()) return
    val sig = LocalSignal.current
    val faint = MaterialTheme.colorScheme.surfaceVariant
    val pos = if (t.playing && t.moreRound == 0) t.position else -1.0
    val state = HashMap<Pair<Int, Int>, Int>()            // 1 sent, 2 on air
    if (pos >= 0) for (b in t.blocks) {
        val c = when { b.end <= pos -> 1; b.start <= pos -> 2; else -> break }
        b.packets.forEach { state[it] = c }
    }
    Section("Packets") {
        t.mapRows.forEach { r ->
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(r.label, fontSize = 11.sp, fontFamily = FontFamily.Monospace, modifier = Modifier.width(56.dp))
                androidx.compose.foundation.Canvas(Modifier.weight(1f).height(12.dp)) {
                    val n = r.n.coerceAtLeast(1)
                    val w = size.width / n
                    for (e in 0 until n) {
                        val c = when (state[r.obj to e]) { 1 -> sig.ok; 2 -> sig.air; else -> faint }
                        drawRect(c, androidx.compose.ui.geometry.Offset(e * w, 0f),
                            androidx.compose.ui.geometry.Size((w - 1f).coerceAtLeast(1f), size.height))
                    }
                }
                Text("${r.k}/${r.n}", fontSize = 11.sp, fontFamily = FontFamily.Monospace)
            }
        }
        Hint("Grey: not sent yet · green: sent · amber: on air. K of N are needed per part.")
    }
}
