package org.phonon.ui2

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.phonon.app.RxStatusView
import org.phonon.app.SignatureInfo
import org.phonon.ui.LampStrip
import org.phonon.ui.PacketCells
import org.phonon.ui.RxModel
import org.phonon.ui.Settings
import org.phonon.ui.SettingsStore
import org.phonon.ui.UiHooks
import org.phonon.ui.Waterfall
import org.phonon.ui.shareColor
import org.phonon.ui.tr
import org.phonon.ui.trf
import java.util.Locale

/**
 * Receive in UI v2 (the mockup's rxScreen in its look) on the same RxModel as the current
 * screen. Kept from the author's decisions: the lamp strip beside the waterfall (upright,
 * input at the foot), compact one-line meters, Open recording only while not listening; on
 * a wide window the picture large on the left (Settings: right) with the packet map under
 * it and one column beside it. New from the mockup: Listen / Stop as the big button with an
 * icon (on a phone in a dock at the bottom, under the thumb), scope surfaces with captions,
 * the SNR margin in words, a result card with an icon, the signature with a shield, the
 * saved list with icons, the preamble log behind a section that opens (phone).
 */
@Composable
fun ReceiveScreen2(wide: Boolean) {
    val m = RxModel
    val s = SettingsStore.current
    val t = tok()
    if (wide) Row(Modifier.fillMaxSize()) {
        @Composable
        fun side() = Column(Modifier.width(440.dp).fillMaxHeight().background(t.surface).verticalScroll(rememberScrollState())
            .padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Buttons(); Status(s, waterfall = false, raised = true, statusLine = false)
            if (s.waterfall) Waterfall(m.waterfall, s, Modifier.border(1.dp, t.scopeLine, RoundedCornerShape(10.dp)), height = 200.dp)
            FileCard(); ResultCard(); Saved(); Log()
        }
        if (s.pictureRight) { side(); VerticalDivider(color = t.line) }
        Column(Modifier.weight(1f).fillMaxHeight().padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Picture(Modifier.fillMaxWidth().weight(1.5f))
            Column(Modifier.fillMaxWidth().weight(1f).verticalScroll(rememberScrollState())) { PacketMap(always = true) }
        }
        if (!s.pictureRight) { VerticalDivider(color = t.line); side() }
    } else Column(Modifier.fillMaxSize()) {
        Column(Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()).padding(14.dp),
            horizontalAlignment = Alignment.CenterHorizontally) {
            Column(Modifier.widthIn(max = 720.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Status(s, waterfall = s.waterfall, statusLine = true)
                Picture(); PacketMap(); FileCard(); ResultCard(); Saved()
                Acc2(tr("Preamble log"), if (m.log.isEmpty()) "—" else trf("%d preambles", m.log.size)) { LogLines() }
            }
        }
        // the dock (the mockup's .dock): Listen / Stop always under the thumb
        Column(Modifier.fillMaxWidth().background(t.bg).padding(horizontal = 14.dp, vertical = 10.dp),
            horizontalAlignment = Alignment.CenterHorizontally) {
            Column(Modifier.widthIn(max = 720.dp)) { Buttons(line = false) }
        }
    }
}

/** Listen / Stop listening (xl, with an icon), Open recording while not listening. */
@Composable
private fun Buttons(line: Boolean = true) {
    val m = RxModel
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (m.listening) Btn2(if (m.stopping) tr("Stopping…") else tr("Stop listening"), { m.stop() }, Modifier.fillMaxWidth(),
            BtnKind.Stop, Ico.Stop, xl = true, enabled = !m.stopping)
        else Btn2(tr("Listen"), { m.listen() }, Modifier.fillMaxWidth(), BtnKind.Primary, Ico.Mic, xl = true)
        if (!m.listening) Btn2(tr("Open recording (WAV)"), { m.openRecording() }, Modifier.fillMaxWidth(), BtnKind.Ghost, Ico.File)
        if (line) Sub(tr(m.statusLine))
    }
}

/**
 * The status card: lamps (beside the waterfall when [waterfall]), the level and SNR meters,
 * the SNR margin in words, what is arriving.
 */
@Composable
private fun Status(s: Settings, waterfall: Boolean, raised: Boolean = false, statusLine: Boolean) {
    val m = RxModel
    val st = m.status
    val t = tok()
    Card2(raised = raised) {
        if (waterfall) Row(Modifier.height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            LampStrip(st, vertical = true, modifier = Modifier.width(84.dp).fillMaxHeight())
            Waterfall(m.waterfall, s, Modifier.weight(1f).border(1.dp, t.scopeLine, RoundedCornerShape(10.dp)), compact = true)
        } else LampStrip(st, vertical = false, modifier = Modifier.fillMaxWidth().height(30.dp))
        Meters(st, m.levelDb)
        SnrLine(st)
        st?.text?.takeIf { it.isNotEmpty() }?.let { Sub(it) }
        mfskLine(st)?.let { Text(it, style = monoStyle(13, FontWeight.Medium)) }
        st?.progress?.takeIf { it.isNotEmpty() }?.let {
            Text(it.substringAfter(" — "), style = monoStyle(13, FontWeight.Medium))
        }
        // a phone: the app's status line here (its buttons are in the dock below)
        if (statusLine) Sub(tr(m.statusLine))
    }
}

/**
 * The M-FSK start and progress line (ROADMAP 4; the core's rx_status): while a block's start
 * is seen early and nothing has decoded, "fsk256 · block in 26 s" (counting down to its
 * block's end, then "decoding the block"); while a transmission of several blocks arrives,
 * "block 3 of 12 · ~4:10 left". Null: neither.
 */
internal fun mfskLine(st: RxStatusView?): String? {
    st ?: return null
    st.hintModem?.let { m ->
        val s = st.hintInS ?: 0.0
        return if (s < 0.5) trf("%s · decoding the block…", m) else trf("%s · block in %d s", m, kotlin.math.ceil(s).toInt())
    }
    val b = st.blockNo ?: return null
    val n = st.blocksTotal?.takeIf { it > 1 } ?: return null
    val left = (st.leftS ?: 0.0).let { kotlin.math.round(it).toInt() }
    return trf("block %d of %d · ~%s left", b, n, String.format(Locale.US, "%d:%02d", left / 60, left % 60))
}

/** The two meters, one line each (the author): name, the bar (.bar with its zones), the value. */
@Composable
private fun Meters(st: RxStatusView?, level: Double?) {
    val t = tok()
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        // input level -60 ... 0 dBFS: hot from -12 (amber zone), clipping from -3 (red zone)
        Meter(tr("Level"), level?.let { String.format(Locale.US, "%.0f dBFS", it) } ?: "—") { w ->
            zone(-12.0, -3.0, t.warn.copy(alpha = 0.25f), w); zone(-3.0, 0.0, t.bad.copy(alpha = 0.35f), w)
            if (level != null) {
                val f = ((level + 60) / 60).coerceIn(0.0, 1.0).toFloat()
                drawRect(when { level > -3 -> t.bad; level < -50 -> t.faint; else -> t.ok }.copy(alpha = 0.85f),
                    size = Size(size.width * f, size.height))
            }
        }
        // SNR 0 ... 40 dB: grey up to what the modem needs, then the margin green (amber if < 3 dB)
        val snr = st?.snrDb
        val need = st?.needDb
        Meter(tr("SNR"), snr?.let { String.format(Locale.US, "%.1f dB", it) } ?: "—") { _ ->
            fun x(db: Double) = (size.width * (db / 40).coerceIn(0.0, 1.0)).toFloat()
            if (snr != null) {
                if (need == null) drawRect(t.ok, size = Size(x(snr), size.height))
                else {
                    drawRect(t.faint, size = Size(x(minOf(snr, need)), size.height))
                    if (snr > need) drawRect(if (snr - need >= 3) t.ok else t.warn, Offset(x(need), 0f),
                        Size(x(snr) - x(need), size.height))
                }
            }
            if (need != null) drawLine(t.fg, Offset(x(need), 0f), Offset(x(need), size.height), 2.dp.toPx())
        }
    }
}

/** A part of the level bar between two dBFS values (-60 ... 0). */
private fun androidx.compose.ui.graphics.drawscope.DrawScope.zone(from: Double, to: Double, c: Color, w: Float) {
    val a = ((from + 60) / 60 * w).toFloat(); val b = ((to + 60) / 60 * w).toFloat()
    drawRect(c, Offset(a, 0f), Size(b - a, size.height))
}

@Composable
private fun Meter(name: String, value: String, draw: androidx.compose.ui.graphics.drawscope.DrawScope.(Float) -> Unit) {
    val t = tok()
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(name, fontSize = 12.sp, color = t.muted, modifier = Modifier.width(40.dp))
        val shape = RoundedCornerShape(6.dp)
        Canvas(Modifier.weight(1f).height(12.dp).clip(shape).background(t.raised).border(1.dp, t.line, shape)) { draw(size.width) }
        Text(value, style = monoStyle(13, FontWeight.Medium), textAlign = TextAlign.End, modifier = Modifier.width(80.dp))
    }
}

/** "SNR 22.5 dB · air-16qam needs ~11 · margin +11.5" (the mockup's .snrline). */
@Composable
private fun SnrLine(st: RxStatusView?) {
    val snr = st?.snrDb ?: return
    val need = st.needDb ?: return
    val modem = st.modem
    val margin = snr - need
    val t = tok()
    Text(trf("%s needs ~%s dB · margin %s dB", modem, String.format(Locale.US, "%.0f", need),
        String.format(Locale.US, "%+.1f", margin)),
        style = monoStyle(12, color = if (margin >= 3) t.muted else t.warn))
}

/** The picture on a scope surface: its caption top-left, Save… top-right. */
@Composable
private fun Picture(size: Modifier = Modifier.fillMaxWidth().aspectRatio(4f / 3f)) {
    val m = RxModel
    val t = tok()
    if (m.picture == null && m.file != null) return
    Scope(size, caption = m.caption.uppercase().ifEmpty { null }) {
        val pic = m.picture
        if (pic != null) Image(pic, null, Modifier.fillMaxSize().padding(2.dp), contentScale = ContentScale.Fit,
            filterQuality = FilterQuality.Medium)
        else Text(if (m.listening) tr("Listening… nothing received yet.") else tr("Press Listen and put the device next to the radio's speaker."),
            style = monoStyle(13, color = t.scopeFg.copy(alpha = 0.75f)), textAlign = TextAlign.Center, modifier = Modifier.padding(24.dp))
        if (pic != null) Btn2(tr("Save…"), { m.savePictureAs() }, Modifier.align(Alignment.TopEnd).padding(8.dp),
            BtnKind.Plain, Ico.Save, small = true)
    }
}

/**
 * The packet map (.pmap): a row per part, a cell per packet; a gap after the K-th cell
 * (any K rebuild the part). Received = the accent, paler for repair packets; not yet = an
 * outline. (The FEC-effort shades come with the core's per-codeword report, ROADMAP.)
 */
@Composable
private fun PacketMap(always: Boolean = false) {
    val m = RxModel
    @Suppress("UNUSED_VARIABLE") val v = m.mapVersion
    val rows = m.mapRows.values.sortedBy { it.obj }
    if (rows.isEmpty() && !always) return
    val t = tok()
    val got = rows.sumOf { r -> (0 until r.n).count { m.received(r.obj, it) } }
    val done = rows.count { r -> (0 until r.n).count { m.received(r.obj, it) } >= r.k }
    Card2(tr("Packet map"), trailing = {
        if (rows.isNotEmpty()) Text(trf("%d received · %d / %d parts", got, done, rows.size), style = monoStyle(12, color = t.muted))
    }) {
        if (rows.isEmpty()) Sub(tr("The packets of a transmission appear here as they arrive."))
        rows.forEach { r ->
            val have = (0 until r.n).count { m.received(r.obj, it) }
            Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Column(Modifier.width(76.dp)) {
                    Text(r.label + if (have >= r.k) " ✓" else "", style = monoStyle(11, FontWeight.Medium,
                        if (have >= r.k) t.ok else t.fg))
                    Text("K ${r.k} of ${r.n}", style = monoStyle(11, color = t.muted))
                }
                PacketCells(r.n, SettingsStore.current.packetGrid, { from, until ->
                    if (until - from == 1) {
                        if (m.received(r.obj, from)) (if (from < r.k) t.accent else t.accent.copy(alpha = 0.5f)) else t.raised
                    } else shareColor(t.raised, t.accent, (from until until).count { m.received(r.obj, it) }.toFloat() / (until - from))
                }, Modifier.weight(1f), split = r.k)
            }
        }
        if (rows.isNotEmpty()) Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
            Swatch(t.raised, tr("not yet")); Swatch(t.accent, tr("received")); Swatch(t.accent.copy(alpha = 0.5f), tr("repair"))
        }
        if (rows.isNotEmpty()) Sub(tr("Any K packets of a part rebuild it."))
    }
}

@Composable
private fun Swatch(c: Color, label: String) {
    val t = tok()
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        Box(Modifier.size(10.dp).clip(RoundedCornerShape(2.dp)).background(c).border(1.dp, t.line, RoundedCornerShape(2.dp)))
        Text(label, fontSize = 11.sp, color = t.muted)
    }
}

/** The result (.result): an icon and a big title, the details in mono, Save picture as. */
@Composable
private fun ResultCard() {
    val r = RxModel.result ?: return
    val t = tok()
    Card2 {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Icon2(if (r.ok) Ico.Check else Ico.Part, Modifier.size(26.dp), if (r.ok) t.ok else t.warn)
            Text(r.title, fontSize = 20.sp, fontWeight = FontWeight.SemiBold, lineHeight = 25.sp)
        }
        r.lines.forEach { Text(it, style = monoStyle(12, color = t.muted)) }
        if (RxModel.picture != null) Btn2(tr("Save picture as…"), { RxModel.savePictureAs() }, Modifier.fillMaxWidth(),
            BtnKind.Primary, Ico.Save)
        if (!r.ok && RxModel.listening) Sub(tr("Still listening: the next transmission of this picture (again, Send more, a beacon) fills in what is missing."))
    }
}

/** What was saved (the "received while you were away" list), with an icon per kind. */
@Composable
private fun Saved() {
    val items = RxModel.saved
    if (items.isEmpty()) return
    val t = tok()
    Card2(tr("Received · auto-saved"), trailing = { Text("${items.size}", style = monoStyle(12, color = t.muted)) }) {
        items.take(12).forEach {
            val voice = it.name.endsWith(".opus") || it.name.endsWith(".ogg")
            val pic = Regex("""\.(webp|png|jpe?g)$""", RegexOption.IGNORE_CASE).containsMatchIn(it.name)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Icon2(if (pic) Ico.Img else Ico.File, Modifier.size(16.dp), if (it.ok) t.ok else t.warn)
                Text(it.name, style = monoStyle(12), modifier = Modifier.weight(1f))
                if (voice) Icon2(Ico.Play, Modifier.size(28.dp).clip(RoundedCornerShape(6.dp))
                    .clickable { UiHooks.playAudio(java.io.File(RxModel.receivedDir, it.name).path) }.padding(5.dp), t.accent)
            }
        }
        Sub(trf("In %s", RxModel.receivedDir.path))
    }
}

/** The preamble log in a card (the PC). */
@Composable
private fun Log() {
    Card2(tr("Preamble log · newest first")) { LogLines() }
}

@Composable
private fun LogLines() {
    val t = tok()
    if (RxModel.log.isEmpty()) Sub(tr("No preambles yet."))
    Column(Modifier.heightIn(max = 260.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        RxModel.log.take(20).forEachIndexed { i, line ->
            Text(line, style = monoStyle(11, color = if (i == 0) t.fg else t.muted), lineHeight = 17.sp)
        }
    }
}

/**
 * A file, a text message or encrypted / signed content: the passphrase, the message, the
 * file's name and size, and the signature as the mockup's .sig box (a shield: tick =
 * trusted, ? = unknown key, ! = another key for this callsign, x = invalid).
 */
@Composable
private fun FileCard() {
    val m = RxModel
    val f = m.file ?: return
    val t = tok()
    val size = f.size ?: 0
    val sizeText = when {
        size < 1000 -> "$size B"
        size < 1_000_000 -> String.format(Locale.US, "%.1f kB", size / 1000.0)
        else -> String.format(Locale.US, "%.2f MB", size / 1e6)
    }
    Card2 {
        when {
            f.locked == true -> {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Icon2(Ico.Lock, Modifier.size(26.dp), t.fg)
                    Text(tr("Encrypted · received complete"), fontSize = 20.sp, fontWeight = FontWeight.SemiBold)
                }
                if (f.wrong == true) Notice(tr("Wrong passphrase (or the data was changed): check it with the sender and try again."), bad = true)
                else Sub(tr("It opens only with the sender's passphrase."))
                OutlinedTextField(m.passphrase, { m.passphrase = it }, Modifier.fillMaxWidth(),
                    label = { Text(tr("Passphrase")) }, singleLine = true, visualTransformation = PasswordVisualTransformation())
                Btn2(if (m.opening) tr("Opening…") else tr("Open"), { m.openSealed() }, Modifier.fillMaxWidth(), BtnKind.Primary,
                    enabled = !m.opening && m.passphrase.isNotEmpty())
            }
            !f.bad.isNullOrEmpty() -> Notice(trf("Received, but it cannot be opened: %s", f.bad), bad = true)
            f.complete != true -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Icon2(Ico.File, Modifier.size(22.dp), t.muted)
                Text(trf("Receiving %s%s: %d of %d part(s)",
                    if (f.sealed == true) tr("an encrypted file") else if (f.text == true) tr("a text message") else (f.name ?: "").ifEmpty { tr("a file") },
                    if (size > 0) ", $sizeText" else "",
                    f.parts ?: 0, f.n ?: 0), fontWeight = FontWeight.SemiBold)
            }
            f.text == true -> SelectionContainer {          // long press: copy the message
                Text(f.message ?: "", Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp)).background(t.raised)
                    .border(1.dp, t.line, RoundedCornerShape(8.dp)).padding(12.dp), fontSize = 16.sp, lineHeight = 24.sp)
            }
            else -> {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Icon2(Ico.File, Modifier.size(40.dp), t.accent)
                    Column(Modifier.weight(1f)) {
                        Text(f.name ?: "", fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
                        Text(sizeText + (if (f.crcOk == true) "" else "  ·  CRC MISMATCH: damaged"),
                            style = monoStyle(12, color = if (f.crcOk == true) t.muted else t.bad))
                    }
                }
                if (f.voice == true) {
                    val p = m.voicePath
                    if (p != null) Btn2(tr("Play voice message"), { UiHooks.playAudio(p) }, Modifier.fillMaxWidth(), BtnKind.Primary, Ico.Play)
                    else Sub(tr("Voice message: in the received folder."))
                }
            }
        }
        if (f.complete == true && m.savedFile != null) Btn2(tr(if (f.text == true) "Save message as…" else "Save file as…"),
            { m.saveFileAs() }, Modifier.fillMaxWidth(), BtnKind.Plain, Ico.Save)
        f.signature?.let { Signature(it) }
    }
}

@Composable
private fun Signature(s: SignatureInfo) {
    val t = tok()
    val status = s.status
    val (ico, c) = when (status) {
        "trusted" -> Ico.ShieldOk to t.ok
        "unknown" -> Ico.ShieldQ to t.warn
        "mismatch" -> Ico.ShieldW to t.warn
        else -> Ico.ShieldX to t.bad
    }
    val shape = RoundedCornerShape(8.dp)
    Row(Modifier.fillMaxWidth().clip(shape).background(if (status == "trusted" || status == "unknown" || status == "mismatch")
            Color.Transparent else c.copy(alpha = 0.08f)).border(1.dp, c, shape).padding(10.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Icon2(ico, Modifier.size(24.dp), c)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(s.text, fontSize = 13.sp, lineHeight = 18.sp)
            if (status == "unknown") Btn2(tr("Trust this key"), { RxModel.trustSigner(s.line) },
                kind = BtnKind.Plain, small = true)
        }
    }
}
