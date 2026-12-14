package org.phonon.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.clickable
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.phonon.app.RxStatusView
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.material3.OutlinedTextField
import androidx.compose.foundation.text.selection.SelectionContainer

/**
 * Receive (the mockup's rxScreen): Listen / Stop, the lamps and meters, the picture as it
 * arrives, the result, what was saved, the waterfall, the preamble log. A phone: one column
 * (buttons first); a wide window: three panes.
 */
@Composable
fun ReceiveScreen(wide: Boolean) {
    val m = RxModel
    val s = SettingsStore.current
    // a wide window (the author): the picture as tall as the window allows (the receive packet
    // map goes under it when it exists); beside it a column with the controls, the lamp strip,
    // the meters, the waterfall, then results and logs. The picture on the left by default, as
    // in ham radio programs (the author); Settings can put it on the right.
    if (wide) Row(Modifier.fillMaxSize().padding(16.dp), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        @Composable
        fun side() = Column(Modifier.width(440.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            RxButtons(); RxStatus(m.status, m.levelDb, s, waterfall = false)
            if (s.waterfall) ScopePanel(s, height = 200.dp)
            RxFileCard(); RxResultCard(); RxSaved(); RxLog()
        }
        if (s.pictureRight) side()
        // the picture about 60 % of the height, the packet map under it (the author)
        Column(Modifier.weight(1f).fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            RxPicture(Modifier.fillMaxWidth().weight(1.5f))
            Column(Modifier.fillMaxWidth().weight(1f).verticalScroll(rememberScrollState())) { RxPacketMap(always = true) }
        }
        if (!s.pictureRight) side()
    }
    else Panes(false, {
        RxButtons(); RxStatus(m.status, m.levelDb, s); RxPicture(); RxPacketMap(); RxFileCard(); RxResultCard(); RxSaved(); RxLog()
    })
}

@Composable
private fun RxButtons() {
    val m = RxModel
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        // Listen / Stop and Open recording side by side, Open greyed out while listening
        // (layout check L7: Open recording used to vanish while listening, to give the
        // status its space, and the whole screen jumped 48-56 px at Listen and at Stop;
        // one row keeps that space and nothing moves)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            if (m.listening) Button(onClick = { m.stop() }, enabled = !m.stopping, modifier = Modifier.weight(1f).height(56.dp),
                colors = ButtonDefaults.buttonColors(containerColor = LocalSignal.current.bad)) {
                Text(if (m.stopping) tr("Stopping…") else tr("Stop listening"), fontSize = 17.sp, fontWeight = FontWeight.SemiBold,
                    maxLines = 1)
            } else Button(onClick = { m.listen() }, modifier = Modifier.weight(1f).height(56.dp)) {
                Text(tr("Listen"), fontSize = 17.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
            }
            OutlinedButton(onClick = { m.openRecording() }, enabled = !m.listening, modifier = Modifier.height(56.dp)) {
                Text(tr("Open WAV…"), maxLines = 1)
            }
        }
        Hint(tr(m.statusLine))      // tr: the first line was made before the language loaded
    }
}

/** ok / warn / bad / off -> a colour; the word goes next to it (never colour alone). */
@Composable
internal fun lampColor(state: String): Color {
    val sig = LocalSignal.current
    return when (state) { "ok" -> sig.ok; "warn" -> sig.warn; "bad" -> sig.bad; else -> sig.faint }
}

/**
 * The status card: the lamps in a column on the left, the waterfall beside them (what the
 * input hears and how far reception got, side by side), the level and SNR meters below.
 * With the waterfall off (Settings) the lamps stand in one row above the meters.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun RxStatus(st: RxStatusView?, level: Double?, s: Settings, waterfall: Boolean = s.waterfall) {
    Section(null) {
        // one strip of the stages; beside the waterfall it stands upright and fills from the
        // bottom (input at the foot, picture at the top, like a level meter; the author)
        if (waterfall) Row(Modifier.height(androidx.compose.foundation.layout.IntrinsicSize.Min),
            horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            LampStrip(st, vertical = true, modifier = Modifier.width(84.dp).fillMaxHeight())
            ScopePanel(s, Modifier.weight(1f), compact = true)
        } else LampStrip(st, vertical = false, modifier = Modifier.fillMaxWidth().height(30.dp))
        Meters(st, level)
        RxPacketStrip()
        // the SNR text (2 lines) and what is arriving (1 line) keep their lines when empty:
        // layout check L5, they came with the header and pushed the waterfall / picture down
        Text(st?.text ?: "", style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant, minLines = 2, maxLines = 2,
            overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
        // what is arriving and how far; its name and size are on the picture's caption
        Text(st?.progress?.substringAfter(" — ") ?: "", fontWeight = FontWeight.SemiBold,
            fontSize = 14.sp, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
    }
}

/**
 * How far reception got (Phonon: input ... picture; SSTV: its own names) as ONE strip of
 * joined segments, each in its state's colour with its word inside (never colour alone).
 * Across: input on the left. Upright: input at the bottom, picture at the top.
 *
 * The core decides the states (rx_status.rs): an ended transmission's result holds 5 s,
 * then shows pale ("pale") until 20 s, then goes out. The last lamp is named by what
 * arrives ("content": picture, file, text, voice, encrypted). While a transmission
 * without a pilot is received ("pilot_merged") the pilot segment shrinks into input.
 * Every colour change fades in ~0.2 s, like an incandescent bulb, instead of blinking
 * (the author, 2026-12-02); the animations run only while something changes.
 */
@Composable
internal fun LampStrip(st: RxStatusView?, vertical: Boolean, modifier: Modifier) {
    val names = LAMP_NAMES
    val content = st?.content ?: "picture"
    val labels = st?.labels ?: (names.dropLast(1) + content)
    val pale = st?.pale?.toSet() ?: emptySet()
    val merged = st?.pilotMerged == true
    // the strip itself is skipped while no lamp changes: a status comes up to 10 times a
    // second, mostly with a new SNR only (budget check: 6 segments composed again each time)
    LampStripOf(Lamps(names.map { st?.lamp(it) ?: "off" }, labels, pale, merged, st?.pictureShare?.toFloat() ?: 0f),
        vertical, modifier)
}

/**
 * Says "no height of my own" when a parent asks for intrinsic heights (a Row with
 * IntrinsicSize.Min): the upright lamp strip's words and spacing asked for more than a small
 * waterfall (154 dp vs 140), and while the pilot segment shrinks its weight goes to 0, and a
 * Column's intrinsic height divides a child's height by its weight: the strip stood the whole
 * screen high for a frame (live on the phone 2026-12-05, LampStripLayoutTest). Measuring is
 * unchanged: it still fills the height it is given.
 */
private object NoIntrinsicHeight : androidx.compose.ui.layout.LayoutModifier {
    override fun androidx.compose.ui.layout.MeasureScope.measure(
        measurable: androidx.compose.ui.layout.Measurable, constraints: androidx.compose.ui.unit.Constraints,
    ): androidx.compose.ui.layout.MeasureResult {
        val p = measurable.measure(constraints)
        return layout(p.width, p.height) { p.place(0, 0) }
    }
    override fun androidx.compose.ui.layout.IntrinsicMeasureScope.minIntrinsicHeight(
        measurable: androidx.compose.ui.layout.IntrinsicMeasurable, width: Int) = 0
    override fun androidx.compose.ui.layout.IntrinsicMeasureScope.maxIntrinsicHeight(
        measurable: androidx.compose.ui.layout.IntrinsicMeasurable, width: Int) = 0
}

private val LAMP_NAMES = listOf("input", "pilot", "preamble", "header", "data", "picture")

/** What the lamp strip shows; equal values = nothing to draw again. */
@androidx.compose.runtime.Immutable
internal data class Lamps(val states: List<String>, val labels: List<String>, val pale: Set<String>, val merged: Boolean,
                           /** the last lamp's fill while it is "warn" (content arriving), 0..1 */
                           val share: Float = 0f)

@Composable
internal fun LampStripOf(lamps: Lamps, vertical: Boolean, modifier: Modifier) {
    val names = LAMP_NAMES
    val (states, labels, pale, merged, share) = lamps
    // 1 = the pilot segment shown, 0 = merged into input (input takes its share)
    val pilotShare by animateFloatAsState(if (merged) 0f else 1f, tween(250), label = "pilot")
    val sig = LocalSignal.current
    val idle = MaterialTheme.colorScheme.surfaceVariant
    val order = if (vertical) names.indices.reversed() else names.indices
    @Composable
    fun segment(i: Int, m: Modifier) {
        val state = states[i]
        val lit = state != "off"
        val faint = names[i] in pale
        val target = when {
            !lit -> idle
            faint -> lerp(lampColor(state), idle, 0.6f)
            else -> lampColor(state)
        }
        val ink = Color(0xFF06110B)
        // the last lamp while its content arrives: lit only up to the share received (upright
        // from the bottom like a level meter, across from the left), the rest unlit; the
        // word stays on top (the author, 2026-12-14). Its fill moves like the colours, ~0.2 s.
        val filling = i == names.lastIndex && state == "warn" && !faint
        val fill by animateFloatAsState(if (filling) share.coerceIn(0f, 1f) else 1f, tween(220), label = "fill")
        val bg by animateColorAsState(target, tween(220), label = "lamp")
        // a filling lamp is partly unlit: the theme's text colour reads on both parts
        val text = MaterialTheme.colorScheme.onSurface
        val fg by animateColorAsState(when { !lit -> sig.faint; faint -> ink.copy(alpha = 0.55f); filling -> text; else -> ink },
            tween(220), label = "word")
        val lampBox = if (fill >= 1f) m.background(bg) else m.background(idle).drawBehind {
            if (vertical) drawRect(bg, Offset(0f, size.height * (1f - fill)), Size(size.width, size.height * fill))
            else drawRect(bg, Offset.Zero, Size(size.width * fill, size.height))
        }
        Box(lampBox, contentAlignment = Alignment.Center) {
            Text(lampWord(labels.getOrElse(i) { names[i] }), fontSize = 11.sp, maxLines = 1, softWrap = false,
                fontWeight = if (lit && !faint) FontWeight.SemiBold else FontWeight.Normal, color = fg)
        }
    }
    // the weight of each segment: input grows by what the pilot gives up
    fun share(i: Int) = when (i) { 0 -> 2f - pilotShare; 1 -> pilotShare; else -> 1f }
    val shape = RoundedCornerShape(8.dp)
    // upright, it takes the height of what stands beside it (the waterfall) and never sets it
    if (vertical) Column(modifier.then(NoIntrinsicHeight).clip(shape), verticalArrangement = Arrangement.spacedBy(2.dp)) {
        order.forEach { i -> key(i) { if (share(i) > 0.01f) segment(i, Modifier.weight(share(i)).fillMaxWidth()) } }
    } else Row(modifier.clip(shape), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
        order.forEach { i -> key(i) { if (share(i) > 0.01f) segment(i, Modifier.weight(share(i)).fillMaxHeight()) } }
    }
}

@Composable
private fun Meters(st: RxStatusView?, level: Double?) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        // input level: the bar spans -60 (silent) ... 0 dBFS; above -3 = clipping (red)
        Meter("Level", level?.let { String.format(java.util.Locale.US, "%.0f dBFS", it) } ?: "—",
            frac = level?.let { ((it + 60) / 60).toFloat() } ?: 0f, mark = null,
            color = if (level != null && level > -3) LocalSignal.current.bad else if (level != null && level < -50)
                LocalSignal.current.faint else LocalSignal.current.ok)
        // SNR 0 ... 40 dB; the line = what the transmission's modem needs
        val snr = st?.snrDb
        val need = st?.needDb
        Meter("SNR", snr?.let { String.format(java.util.Locale.US, "%.1f dB", it) } ?: "—",
            frac = snr?.let { (it / 40).toFloat() } ?: 0f, mark = need?.let { (it / 40).toFloat() },
            color = if (snr != null && need != null && snr < need) LocalSignal.current.warn else LocalSignal.current.ok)
    }
}

/** One line: a short name, the bar, the value. */
@Composable
private fun Meter(title: String, value: String, frac: Float, mark: Float?, color: Color) {
    val track = MaterialTheme.colorScheme.surfaceVariant
    val markColor = MaterialTheme.colorScheme.onSurface
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(title, fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.width(40.dp))
        Canvas(Modifier.weight(1f).height(10.dp).clip(RoundedCornerShape(5.dp))) {
            drawRect(track)
            drawRect(color, size = Size(size.width * frac.coerceIn(0f, 1f), size.height))
            if (mark != null) {
                val x = size.width * mark.coerceIn(0f, 1f)
                drawLine(markColor, Offset(x, 0f), Offset(x, size.height), 3f)
            }
        }
        Text(value, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, fontFamily = FontFamily.Monospace,
            textAlign = TextAlign.End, modifier = Modifier.width(76.dp))
    }
}

@Composable
private fun RxPicture(size: Modifier = Modifier.fillMaxWidth().aspectRatio(4f / 3f)) {
    val m = RxModel
    val sig = LocalSignal.current
    // the area stays when a file or a message arrives instead of a picture (layout check L8:
    // it vanished and the packet map jumped up by its height); it names what is arriving,
    // the file card below has the details
    val f = m.file
    Box(size.clip(RoundedCornerShape(10.dp)).background(sig.scope),
        contentAlignment = Alignment.Center) {
        val pic = m.picture
        if (pic != null) Image(pic, null, Modifier.fillMaxSize(), contentScale = ContentScale.Fit,
            filterQuality = FilterQuality.Medium)
        else Text(when {
            f != null -> f.name?.takeIf { it.isNotEmpty() } ?: tr("a file")
            m.listening -> tr("Listening… nothing received yet.")
            else -> tr("Press Listen and put the device next to the radio's speaker.")
        }, color = sig.scopeFg, textAlign = TextAlign.Center, modifier = Modifier.padding(24.dp))
        if (m.caption.isNotEmpty()) Text(m.caption.uppercase(), fontSize = 10.sp, color = sig.scopeFg,
            modifier = Modifier.align(Alignment.BottomStart).background(sig.scope.copy(alpha = 0.7f)).padding(6.dp))
        // save it where you choose, right on the picture (the result card's button is often out of sight)
        if (pic != null) androidx.compose.material3.FilledTonalButton(onClick = { m.savePictureAs() },
            modifier = Modifier.align(Alignment.TopEnd).padding(8.dp)) { Text(tr("Save…"), fontSize = 13.sp) }
    }
}

/** A receive map cell's colour for packets from..until of row [r]: received in its FEC-margin
 *  colour (lighter from K on: repair packets), grey not (yet); several packets per cell: the
 *  shade says how many arrived, the colour the worst margin among them. */
private fun rxCellColor(sig: Signal, faint: Color): (MapRowRx, Int, Int) -> Color {
    val m = RxModel
    // margin class -> colour (-1: kept from an earlier transmission, not known: green)
    val some = shareColor(sig.ok, sig.warn, 0.5f)
    fun col(c: Int) = when (c) { 2 -> sig.warn; 1 -> some; else -> sig.ok }
    return { r, from, until ->
        if (until - from == 1) {
            val c = col(m.margin(r.obj, from))
            if (m.received(r.obj, from)) (if (from < r.k) c else c.copy(alpha = 0.55f)) else faint
        } else {
            val got = (from until until).filter { m.received(r.obj, it) }
            shareColor(faint, col(got.maxOfOrNull { m.margin(r.obj, it) } ?: 0), got.size.toFloat() / (until - from))
        }
    }
}

/**
 * The packets in one strip of fixed height under the SNR meter (the author, 2026-12-14): the
 * parts side by side, each as wide as its packets, a gap at each part's K. Always there,
 * empty before a transmission, so the status card never changes its height (layout check
 * L5); the full map with its rows and counts stays below the picture, and the progress line
 * says "packets x of K needed". The packets are read while DRAWING only: a new packet
 * redraws this canvas and composes nothing (RULES 5 budget, RecomposeBudgetTest).
 */
@Composable
private fun RxPacketStrip() {
    val m = RxModel
    val sig = LocalSignal.current
    val faint = MaterialTheme.colorScheme.surfaceVariant
    val cellColor = rxCellColor(sig, faint)
    androidx.compose.foundation.Canvas(Modifier.fillMaxWidth().height(12.dp)) {
        @Suppress("UNUSED_VARIABLE") val v = m.mapVersion       // redraw on new packets
        val rows = m.mapRows.values.sortedBy { it.obj }
        if (rows.isEmpty()) { drawRect(faint); return@Canvas }
        val between = 4.dp.toPx()
        val room = size.width - between * (rows.size - 1)
        val total = rows.sumOf { it.n.coerceAtLeast(1) }.toFloat()
        var x = 0f
        rows.forEach { r ->
            val w = room * r.n.coerceAtLeast(1) / total
            drawPacketStrip(x, w, r.n, r.k) { from, until -> cellColor(r, from, until) }
            x += w + between
        }
    }
}

/**
 * The receive packet map: a row per object (picture part, file part), a cell per packet:
 * received (lighter: repair packets beyond the first K, after a gap), grey not (yet). The colour of a
 * received one: how easily its error correction decoded it (green easily, yellow-green with
 * some margin, yellow at the edge; RxModel.margin). K of the
 * cells are enough to rebuild the part. [always]: shown empty too (the PC keeps its place).
 */
@Composable
private fun RxPacketMap(always: Boolean = false) {
    val m = RxModel
    @Suppress("UNUSED_VARIABLE") val v = m.mapVersion       // redraw on new packets
    val rows = m.mapRows.values.sortedBy { it.obj }
    if (rows.isEmpty() && !always) return
    val sig = LocalSignal.current
    val cellColor = rxCellColor(sig, MaterialTheme.colorScheme.surfaceVariant)
    Section(tr("Packets")) {
        if (rows.isEmpty()) Hint(tr("The packets of a transmission appear here as they arrive."))
        rows.forEach { r ->
            val got = (0 until r.n).count { m.received(r.obj, it) }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(r.label, fontSize = 11.sp, fontFamily = FontFamily.Monospace, modifier = Modifier.width(56.dp))
                PacketCells(r.n, SettingsStore.current.packetGrid, { from, until -> cellColor(r, from, until) },
                    Modifier.weight(1f), split = r.k)
                // received of the slots drawn, and K: any K rebuild the part
                Text("$got/${r.n} · K ${r.k}", fontSize = 11.sp, fontFamily = FontFamily.Monospace,
                    color = if (got >= r.k) sig.ok else MaterialTheme.colorScheme.onSurface)
            }
        }
        if (rows.isNotEmpty()) Hint(tr("Received: green decoded easily, yellow-green with some margin, yellow at the edge (lighter, after the gap: repair packets) · grey: not yet. Any K of a part rebuild it. Very many packets: a cell stands for several, its shade for how many arrived, its colour for the worst."))
    }
}

@Composable
private fun RxResultCard() {
    val r = RxModel.result ?: return
    val sig = LocalSignal.current
    Section(null) {
        Text(r.title, fontSize = 20.sp, fontWeight = FontWeight.SemiBold, color = if (r.ok) sig.ok else sig.warn)
        r.lines.forEach { Text(it, fontSize = 13.sp, fontFamily = FontFamily.Monospace) }
        if (RxModel.picture != null) OutlinedButton(onClick = { RxModel.savePictureAs() }) { Text(tr("Save picture as…")) }
        if (!r.ok && RxModel.listening) Hint(tr("Still listening: the next transmission of this picture (again, Send more, a beacon) fills in what is missing."))
    }
}

@Composable
private fun RxSaved() {
    val items = RxModel.saved
    if (items.isEmpty()) return
    val sig = LocalSignal.current
    Section(tr("Received · auto-saved")) {
        items.take(12).forEach {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.size(8.dp).clip(CircleShape).background(if (it.ok) sig.ok else sig.warn))
                Text(it.name, fontSize = 12.sp, fontFamily = FontFamily.Monospace, modifier = Modifier.weight(1f))
                // a voice message plays from the list too
                if (it.name.endsWith(".opus") || it.name.endsWith(".ogg")) Text(tr("▶"), fontSize = 18.sp,
                    modifier = Modifier.clickable { UiHooks.playAudio(java.io.File(RxModel.receivedDir, it.name).path) }.padding(horizontal = 8.dp))
            }
        }
        Hint(trf("In %s", RxModel.receivedDir.path))
    }
}

@Composable
private fun RxLog() {
    Section(tr("Preamble log · newest first")) {
        if (RxModel.log.isEmpty()) Hint(tr("No preambles yet."))
        Column(Modifier.heightIn(max = 260.dp)) {
            RxModel.log.take(20).forEach { Text(it, fontSize = 11.sp, fontFamily = FontFamily.Monospace) }
        }
    }
}


/**
 * A file, a text message or encrypted / signed content: the passphrase field, the message,
 * the file's name and size, and who signed it (green trusted, amber unknown key, red
 * otherwise: colour AND words).
 */
@Composable
private fun RxFileCard() {
    val m = RxModel
    val f = m.file ?: return
    val sig = LocalSignal.current
    val size = f.size ?: 0
    val sizeText = when {
        size < 1000 -> "$size B"
        size < 1_000_000 -> String.format(java.util.Locale.US, "%.1f kB", size / 1000.0)
        else -> String.format(java.util.Locale.US, "%.2f MB", size / 1e6)
    }
    Section(null) {
        when {
            f.locked == true -> {
                Text(tr("Encrypted · received complete"), fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
                Hint(if (f.wrong == true) tr("Wrong passphrase (or the data was changed): check it with the sender and try again.")
                     else tr("It opens only with the sender's passphrase."))
                OutlinedTextField(m.passphrase, { m.passphrase = it }, Modifier.fillMaxWidth(),
                    label = { Text(tr("Passphrase")) }, singleLine = true,
                    visualTransformation = PasswordVisualTransformation())
                Button(onClick = { m.openSealed() }, enabled = !m.opening && m.passphrase.isNotEmpty()) {
                    Text(if (m.opening) tr("Opening…") else tr("Open"))
                }
            }
            !f.bad.isNullOrEmpty() -> Text(trf("Received, but it cannot be opened: %s", f.bad), color = sig.bad)
            f.complete != true -> Text(trf("Receiving %s%s: %d of %d part(s)",
                if (f.sealed == true) tr("an encrypted file") else if (f.text == true) tr("a text message") else (f.name ?: "").ifEmpty { tr("a file") },
                if (size > 0) ", $sizeText" else "",
                f.parts ?: 0, f.n ?: 0),
                fontWeight = FontWeight.SemiBold)
            f.text == true -> SelectionContainer {          // long press: copy the message
                Text(f.message ?: "", fontSize = 17.sp)
            }
            else -> {
                Text(f.name ?: "", fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
                Text(sizeText + (if (f.crcOk == true) "" else "  ·  CRC MISMATCH: damaged"),
                    color = if (f.crcOk == true) MaterialTheme.colorScheme.onSurface else sig.bad)
                if (f.voice == true) {
                    val p = m.voicePath
                    if (p != null) Button(onClick = { UiHooks.playAudio(p) }) { Text(tr("▶  Play voice message")) }
                    else Hint(tr("Voice message: in the received folder."))
                }
            }
        }
        // already in the received folder; "Save as…" puts a copy where you choose
        if (f.complete == true && m.savedFile != null) OutlinedButton(onClick = { m.saveFileAs() }) {
            Text(tr(if (f.text == true) "Save message as…" else "Save file as…"))
        }
        f.signature?.let { s ->
            Text(s.text, color = when (s.status) {
                "trusted" -> sig.ok; "unknown" -> sig.warn; else -> sig.bad })
            if (s.status == "unknown") OutlinedButton(onClick = { m.trustSigner(s.line) }) {
                Text(tr("Trust this key"))
            }
        }
    }
}
