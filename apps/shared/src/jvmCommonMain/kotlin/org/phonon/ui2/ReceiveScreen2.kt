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
import org.phonon.ui.FrontLine
import org.phonon.ui.LampStrip
import org.phonon.ui.PicTag
import org.phonon.ui.RxModel
import org.phonon.ui.RxPacketStrip
import org.phonon.ui.ScopePanel
import org.phonon.ui.Settings
import org.phonon.ui.SettingsStore
import org.phonon.ui.StorageModel
import org.phonon.ui.UiHooks
import org.phonon.ui.LiveModel
import org.phonon.ui.VideoModel
import org.phonon.ui.tr
import org.phonon.ui.trf
import java.util.Locale

/**
 * Receive: Listen / Stop, the status card (lamps beside the waterfall, the meters, the
 * packet strip), the picture as it arrives, the file / result / saved cards, the preamble
 * log. UI v2's look (Kit2) with the layout the author decided in UI v1 (removed 2026-12-20,
 * ROADMAP 1 "UI v2 the only one"):
 * - Listen and Open WAV in one row, Stop alone in the same height (layout check L7);
 * - no lines under the meters (they repeated the lamps, the author 2026-12-14) except the
 *   M-FSK line, which takes the status line's place while it says "Listening…";
 * - the packets as a strip in the status card (FEC-margin colours, late ones pale, "K/N"),
 *   not a card of their own; on a wide window the picture the whole height (2026-12-14);
 * - the picture's panel stays when a file or a text arrives (L8); a text message is shown
 *   in it, grey while it arrives (2026-12-18); the lines over the arriving part;
 * - a tap on the panel switches the waterfall and the constellation (ScopePanel).
 * Kept from v2: the dock on a phone, the shield of a signature, the saved list's icons, the
 * preamble log folded on a phone.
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
            Buttons(); Status(s, waterfall = false, raised = true)
            if (s.waterfall) ScopePanel(s, Modifier.border(1.dp, t.scopeLine, RoundedCornerShape(10.dp)), height = 200.dp)
            FileCard(); ResultCard(); Saved(); Log()
        }
        if (s.pictureRight) { side(); VerticalDivider(color = t.line) }
        // the whole height: the packets are on the strip in the status card
        Box(Modifier.weight(1f).fillMaxHeight().padding(16.dp)) { Picture(Modifier.fillMaxSize()) }
        if (!s.pictureRight) { VerticalDivider(color = t.line); side() }
    } else Column(Modifier.fillMaxSize()) {
        Column(Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()).padding(14.dp),
            horizontalAlignment = Alignment.CenterHorizontally) {
            Column(Modifier.widthIn(max = 720.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Status(s, waterfall = s.waterfall)
                Picture(); FileCard(); ResultCard(); Saved()
                LogFolded()
            }
        }
        // the dock: Listen / Stop always under the thumb (the author, 2026-12-15), at the
        // height of Transmit on its bar: the same padding, the line above the button as the
        // packet strip is there (the author, 2026-12-20: "on one level")
        Column(Modifier.fillMaxWidth().background(t.bg).padding(horizontal = 12.dp, vertical = 8.dp),
            horizontalAlignment = Alignment.CenterHorizontally) {
            Column(Modifier.widthIn(max = 720.dp)) { Buttons() }
        }
    }
}

/**
 * Listen and Open WAV side by side; while listening one Stop of the same height (as Transmit
 * and Send more on the transmit bar, the author 2026-12-15: nothing jumps at Listen / Stop).
 * Above them the status line, or the M-FSK line while the status only says "Listening…"
 * (above: the button then sits at the bottom, level with Transmit on its bar).
 */
@Composable
private fun Buttons() {
    val m = RxModel
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        StatusText()
        if (m.listening && !m.byLink) Btn2(if (m.stopping) tr("Stopping…") else tr("Stop listening"), { m.stop() }, Modifier.fillMaxWidth(),
            BtnKind.Stop, Ico.Stop, xl = true, enabled = !m.stopping)
        else Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Btn2(tr("Listen"), { m.take(calls = false) { m.listen() } }, Modifier.weight(1f), BtnKind.Primary, Ico.Mic, xl = true)
            Btn2(tr("Open WAV…"), { m.openRecording() }, kind = BtnKind.Ghost, icon = Ico.File, xl = true)
        }
    }
}

/** The status line, or the M-FSK line in its place (one line of the same height either way). */
@Composable
private fun StatusText() {
    val m = RxModel
    val t = tok()
    val mfsk = mfskLine(m.status)?.takeIf { m.listening && m.statusLine.startsWith(tr("Listening…")) }
    if (mfsk != null) Text(mfsk, style = monoStyle(13, FontWeight.Medium), lineHeight = 18.sp)
    else Text(m.statusLine, fontSize = 13.sp, color = t.muted, lineHeight = 18.sp)
}

/**
 * The status card: the lamps (beside the waterfall when [waterfall], upright, input at the
 * foot), the level and SNR meters, the packet strip last (fixed height, so the card never
 * changes its height: layout check L5).
 */
@Composable
private fun Status(s: Settings, waterfall: Boolean, raised: Boolean = false) {
    val m = RxModel
    val st = m.status
    val t = tok()
    Card2(raised = raised) {
        if (waterfall) Row(Modifier.height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            LampStrip(st, vertical = true, modifier = Modifier.width(84.dp).fillMaxHeight())
            ScopePanel(s, Modifier.weight(1f).border(1.dp, t.scopeLine, RoundedCornerShape(10.dp)), compact = true)
        } else LampStrip(st, vertical = false, modifier = Modifier.fillMaxWidth().height(30.dp))
        Meters(st, m.levelDb)
        RxPacketStrip()
    }
}

/**
 * The M-FSK start and progress line (ROADMAP 4; the core's rx_status): while a block's start
 * is seen early and nothing has decoded, "fsk256 · block in 26 s" (counting down to its
 * block's end, then "decoding the block"); while a transmission of several blocks arrives,
 * "block 3 of 12 · ~4:10 left" ("block 2" until how many is known). Null: neither.
 */
internal fun mfskLine(st: RxStatusView?): String? {
    st ?: return null
    st.hintModem?.let { m ->
        val s = st.hintInS ?: 0.0
        return if (s < 0.5) trf("%s · decoding the block…", m) else trf("%s · block in %d s", m, kotlin.math.ceil(s).toInt())
    }
    val b = st.blockNo ?: return null
    val n = st.blocksTotal ?: return trf("block %d", b)     // how many: not heard yet
    if (n <= 1) return null
    val left = (st.leftS ?: 0.0).let { kotlin.math.round(it).toInt() }
    return trf("block %d of %d · ~%s left", b, n, String.format(Locale.US, "%d:%02d", left / 60, left % 60))
}

/** The two meters, one line each (the author): name, the bar (.bar with its zones), the value. */
@Composable
internal fun Meters(st: RxStatusView?, level: Double?) {
    val t = tok()
    val loud = RxModel.tooLoud
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        // input level -60 ... 0 dBFS: hot from -12 (amber zone), clipping from -3 (red zone)
        Meter(tr("Level"), if (loud) tr("Too loud") else level?.let { String.format(Locale.US, "%.0f dBFS", it) } ?: "—", loud) { w ->
            zone(-12.0, -3.0, t.warn.copy(alpha = 0.25f), w); zone(-3.0, 0.0, t.bad.copy(alpha = 0.35f), w)
            if (level != null) {
                val f = ((level + 60) / 60).coerceIn(0.0, 1.0).toFloat()
                drawRect(when { loud || level > -3 -> t.bad; level < -50 -> t.faint; else -> t.ok }.copy(alpha = 0.85f),
                    size = Size(size.width * f, size.height))
            }
        }
        // SNR 0 ... 40 dB: grey up to what the modem needs, then the margin green (amber if < 3 dB)
        // (a frame of the two-way link heard last: its own, and no need to compare with)
        val snr = RxModel.heardDb()
        val need = st?.needDb?.takeIf { snr == st.snrDb }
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
private fun Meter(name: String, value: String, bad: Boolean = false, draw: androidx.compose.ui.graphics.drawscope.DrawScope.(Float) -> Unit) {
    val t = tok()
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(name, fontSize = 12.sp, color = t.muted, modifier = Modifier.width(40.dp))
        val shape = RoundedCornerShape(6.dp)
        Canvas(Modifier.weight(1f).height(12.dp).clip(shape).background(t.raised).border(1.dp, t.line, shape)) { draw(size.width) }
        Text(value, style = if (bad) monoStyle(13, FontWeight.Medium, t.bad) else monoStyle(13, FontWeight.Medium), textAlign = TextAlign.End, maxLines = 1, modifier = Modifier.width(80.dp))
    }
}

/**
 * The picture on a scope surface, as it arrives, with the lines over the part arriving now
 * (FrontLine). The panel stays when a file or a message arrives instead (layout check L8):
 * it names the file, or shows the text message itself, grey while it arrives, white once
 * it is complete and checked (the author, 2026-12-18); long press copies it. The caption at
 * the bottom left, Save… at the top right, as tags that read on any picture (2026-12-15).
 */
@Composable
private fun Picture(size: Modifier = Modifier.fillMaxWidth().aspectRatio(4f / 3f)) {
    val m = RxModel
    val t = tok()
    val f = m.file
    Scope(size) {
        val live = LiveModel.view
        val film = LiveModel.frame ?: VideoModel.frame
        val pic = m.picture
        val message = f?.message?.takeIf { f.text == true && pic == null && it.isNotEmpty() }
        val arriving = f?.complete != true
        if (film != null || pic != null) Image(film ?: pic!!, null, Modifier.fillMaxSize().padding(2.dp), contentScale = ContentScale.Fit,
            filterQuality = FilterQuality.Medium)
        else if (message != null) SelectionContainer(Modifier.fillMaxSize()) {
            // (the tag at the bottom leaves its last line free)
            Text(message, Modifier.fillMaxSize().verticalScroll(rememberScrollState())
                .padding(start = 16.dp, end = 16.dp, top = 14.dp, bottom = 32.dp),
                fontSize = 17.sp, lineHeight = 25.sp, color = if (arriving) t.scopeFg else Color.White)
        }
        else Text(when {
            live != null -> tr("Live: the first frames come")
            VideoModel.view != null -> trf("Video: starts with %.0f s received", VideoModel.LEAD_S)
            f != null -> f.name?.takeIf { it.isNotEmpty() } ?: tr("a file")
            m.listening -> tr("Listening… nothing received yet.")
            else -> tr("Press Listen and put the device next to the radio's speaker.")
        }, style = monoStyle(13, color = t.scopeFg.copy(alpha = 0.75f)), textAlign = TextAlign.Center, modifier = Modifier.padding(24.dp))
        FrontLine(Modifier.matchParentSize())      // also before any of the picture is drawn
        val v = VideoModel.view
        if (live != null) PicTag(liveLine(live), Modifier.align(Alignment.BottomStart))
        else if (v != null) PicTag(videoLine(v), Modifier.align(Alignment.BottomStart))
        else if (m.caption.isNotEmpty()) PicTag(m.caption.uppercase(), Modifier.align(Alignment.BottomStart))
        if (VideoModel.ended) PicTag(tr("Play again"), Modifier.align(Alignment.TopEnd), onClick = { VideoModel.again() })
        if (pic != null) PicTag(tr("Save…"), Modifier.align(Alignment.TopEnd), onClick = { m.savePictureAs() })
    }
}

/** "Live 16QAM · 192×108 · 12 blocks, 1 lost"; after its end "LIVE, ended" in the name's place. */
private fun liveLine(v: org.phonon.app.LiveView): String =
    (if (LiveModel.over) tr("LIVE, ended") else org.phonon.ui.ModemList.liveName(v.modem)) + " · ${v.width}×${v.height} · " +
        (if (v.lost == 0) trf("%d blocks", v.blocks) else trf("%d blocks, %d lost", v.blocks, v.lost))

/** "0:05 / 0:20 · received to 0:12"; while it waits for more: "… · waiting". */
private fun videoLine(v: org.phonon.app.VideoView): String {
    fun t(s: Double) = "%d:%02d".format(s.toInt() / 60, s.toInt() % 60)
    return "${t(VideoModel.at)} / ${t(v.seconds)}" + when {
        VideoModel.waiting -> " · " + tr("waiting for more")
        v.whole -> ""
        else -> " · " + trf("received to %s", t(v.readyS))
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
        if (r.bad.isNotEmpty()) Notice(r.bad, bad = true)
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
            val voice = StorageModel.canPlay(it.name)
            val pic = Regex("""\.(webp|png|jpe?g)$""", RegexOption.IGNORE_CASE).containsMatchIn(it.name)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Icon2(if (pic) Ico.Img else Ico.File, Modifier.size(16.dp), if (it.ok) t.ok else t.warn)
                Text(it.name, style = monoStyle(12), modifier = Modifier.weight(1f), maxLines = 1, softWrap = false,
                    overflow = androidx.compose.ui.text.style.TextOverflow.MiddleEllipsis)
                if (voice) Icon2(Ico.Play, Modifier.size(28.dp).clip(RoundedCornerShape(6.dp))
                    .clickable { UiHooks.playAudio(java.io.File(RxModel.receivedDir, it.name).path) }.padding(5.dp), t.accent)
            }
        }
        Sub(trf("In %s", RxModel.receivedDir.path))
    }
}

/** The preamble log behind a section that opens (a phone). Its own composable: a new line
 *  then composes this section only, not the screen (RecomposeBudgetTest). */
@Composable
private fun LogFolded() {
    val m = RxModel
    Acc2(tr("Preamble log"), if (m.log.isEmpty()) "—" else trf("%d preambles", m.log.size)) { LogLines() }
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
    // a text message shown in the panel with nothing to go with it: no empty card
    if (f.text == true && f.complete == true && f.locked != true && f.bad.isNullOrEmpty()
        && m.savedFile == null && f.saveError == null && f.signature == null) return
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
            // a text message: its text is in the picture's panel; here only what goes with it
            // (save it elsewhere, who signed it)
            f.text == true -> if (f.messageCut == true) Sub(tr("A long text: its start is shown, all of it is in the saved file."))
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
                    else if (f.saveError == null) Sub(tr("Voice message: in the received folder."))
                }
            }
        }
        if (f.complete == true && (m.savedFile != null || f.saveError != null)) Btn2(tr(if (f.text == true) "Save message as…" else "Save file as…"),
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
