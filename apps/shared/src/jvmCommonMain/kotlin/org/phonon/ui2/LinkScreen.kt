package org.phonon.ui2

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isCtrlPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import org.phonon.ui.FrontLine
import org.phonon.ui.LinkLine
import org.phonon.ui.LinkModel
import org.phonon.ui.PictureViewer
import org.phonon.ui.RxModel
import org.phonon.ui.RxPacketStrip
import org.phonon.ui.Settings
import org.phonon.ui.SettingsStore
import org.phonon.ui.StorageModel
import org.phonon.ui.fieldHeight
import org.phonon.ui.tr
import org.phonon.ui.trf
import java.io.File

/**
 * The two-way link (EXPERIMENT exp/two-way): a call or the talk, one screen. A phone: what goes on at the top, the
 * talk under it, what to send at the bottom; the PC: the talk on the right. With a PTT pressed by hand a banner says
 * when to press it, large enough to be seen from a distance.
 */
@Composable
fun LinkScreen(wide: Boolean) {
    if (wide) Row(Modifier.fillMaxSize().padding(16.dp), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Column(Modifier.width(400.dp).fillMaxHeight().verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Ptt(); NowCard(); Setup()
        }
        Column(Modifier.weight(1f).fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Talk(Modifier.weight(1f), wide); Write()
        }
    } else Column(Modifier.fillMaxSize().padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Ptt(); NowCard()
        Talk(Modifier.weight(1f), wide) { if (!LinkModel.active) Setup() }
        Write()
    }
}

/** "X calls": over any screen, until it is answered or the caller gives up. */
@Composable
fun RingingCard(modifier: Modifier = Modifier) {
    val v = LinkModel.view
    if (v.state != "ringing") return
    val t = tok()
    val shape = RoundedCornerShape(14.dp)
    Column(modifier.padding(12.dp).widthIn(max = 520.dp).fillMaxWidth().clip(shape).background(t.raised).border(2.dp, t.accent, shape).padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(trf("%s calls", v.partner), Modifier.weight(1f), fontSize = 20.sp, fontWeight = FontWeight.SemiBold)
            Text(if (v.kind == LinkModel.RADIO) tr("by radio") else tr("through the air"), style = monoStyle(12, color = t.muted))
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Btn2(tr("Answer"), { LinkModel.answer() }, Modifier.weight(1f), BtnKind.Primary)
            Btn2(tr("Ignore"), { LinkModel.ignore() }, Modifier.weight(1f))
        }
    }
}

/** The hand on the PTT: when to press it and when to let it go. */
@Composable
private fun Ptt() {
    val s = SettingsStore.current
    val v = LinkModel.view
    if (!s.linkRadio || !s.linkHand || !LinkModel.active) return
    val t = tok()
    val shape = RoundedCornerShape(14.dp)
    Box(Modifier.fillMaxWidth().height(76.dp).clip(shape).background(if (v.ptt) t.air else t.surface)
        .border(1.dp, if (v.ptt) t.air else t.ok, shape), contentAlignment = Alignment.Center) {
        Text(if (v.ptt) tr("PRESS THE PTT") else tr("Release the PTT: listening"), fontSize = if (v.ptt) 26.sp else 18.sp,
            fontWeight = FontWeight.Bold, color = if (v.ptt) Color(0xFF1A0B00) else t.ok, maxLines = 1)
    }
}

/** Nothing: whom to call; calling; linked: with whom, how fast, what goes on. */
@Composable
private fun NowCard() {
    val s = SettingsStore.current
    val v = LinkModel.view
    val t = tok()
    var to by rememberSaveable { mutableStateOf("") }
    Card2 {
        when (v.state) {
            "calling" -> {
                Text(if (v.partner.isEmpty()) tr("Calling anybody…") else trf("Calling %s…", v.partner), fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
                Btn2(tr("Stop calling"), { LinkModel.end() }, Modifier.fillMaxWidth(), BtnKind.Stop)
            }
            "linked" -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Column(Modifier.weight(1f)) {
                    Text(v.partner.ifEmpty { "?" }, fontSize = 18.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
                    val i = v.incoming
                    Text(when {
                        v.sending -> tr("Sending") + " · " + LinkModel.onAir
                        i != null && i.of > 0 && i.missing > 0 -> trf("Receiving: %d %%", 100 * (i.of - i.missing) / i.of) + " · " + i.modem + snr()
                        i != null -> tr("Receiving") + " · " + i.modem + snr()
                        else -> tr("Listening")
                    }, style = monoStyle(12, color = if (v.sending) t.air else t.ok), maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                Btn2(tr("End the link"), { LinkModel.end() }, small = true)
            }
            "ending" -> Text(tr("Saying goodbye…"), fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
            else -> {
                // (it stays until the typing is over: gone with the first letter, it took the keyboard with it)
                var asks by remember { mutableStateOf(s.linkName.isBlank()) }
                if (asks || s.linkName.isBlank()) {
                    Sub(tr("Give your station a name first: the other one sees who calls."))
                    NameField { asks = true; if (!it && SettingsStore.current.linkName.isNotBlank()) asks = false }
                }
                OutlinedTextField(to, { to = it.take(LinkModel.NAME_MAX) }, fieldHeight.fillMaxWidth(),
                    label = { Text(tr("Whom to call (empty: anybody)")) }, singleLine = true)
                Seg2(listOf(false to tr("Through the air"), true to tr("By radio")), s.linkRadio, { r ->
                    SettingsStore.update { it.copy(linkRadio = r) }
                    LinkModel.settingsChanged()
                })
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Btn2(tr("Call"), { LinkModel.call(to) }, Modifier.weight(1f), BtnKind.Primary, enabled = s.linkName.isNotBlank() && v.state == "idle" && !RxModel.stopping)
                    // (the same place and width for both words: nothing jumps)
                    if (RxModel.listening) Btn2(tr("Stop listening"), { RxModel.stop() }, Modifier.weight(1f))
                    else Btn2(tr("Wait for a call"), { RxModel.listen() }, Modifier.weight(1f), BtnKind.Soft, enabled = s.linkName.isNotBlank())
                }
                Sub(if (RxModel.listening && s.linkName.isNotBlank()) trf("Listening: you can be called as %s", s.linkName) else tr("Not listening: nobody can call you"))
            }
        }
        if (LinkModel.error.isNotEmpty()) Notice(LinkModel.error, bad = true)
    }
}

@Composable
private fun NameField(focus: (Boolean) -> Unit = {}) = OutlinedTextField(SettingsStore.current.linkName, { n ->
    SettingsStore.update { it.copy(linkName = n.take(LinkModel.NAME_MAX)) }
    LinkModel.settingsChanged()
}, fieldHeight.fillMaxWidth().onFocusChanged { focus(it.isFocused) }, label = { Text(trf("Your name, up to %d letters", LinkModel.NAME_MAX)) }, singleLine = true)

/** What rarely changes: the name, the radio's ways. */
@Composable
private fun Setup() {
    val s = SettingsStore.current
    fun set(f: (Settings) -> Settings) { SettingsStore.update(f); LinkModel.settingsChanged() }
    Acc2(tr("Link settings"), listOf(s.linkName, if (s.linkRadio) (if (s.linkHand) "PTT" else "VOX") + " ${s.linkPauseS} " + tr("s") else "")
        .filter { it.isNotBlank() }.joinToString(" · ")) {
        NameField()
        if (s.linkRadio) {
            Labelled(tr("How the radio is switched to transmit")) {
                Seg2(listOf(true to tr("PTT by hand"), false to "VOX"), s.linkHand, { v -> set { it.copy(linkHand = v) } })
            }
            Labelled(tr("Pause before a reply, for the hand and the radio")) {
                Seg2(listOf(1, 2, 3, 5).map { it to "$it " + tr("s") }, s.linkPauseS, { v -> set { it.copy(linkPauseS = v) } })
            }
            Sub(tr("The two stations agree on the longer pause of theirs. With VOX a tone goes first and opens the radio."))
        }
    }
}

@Composable
private fun Labelled(label: String, content: @Composable () -> Unit) = Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
    Text(label, fontSize = 13.sp, color = tok().muted)
    content()
}

/** The talk, the newest at the bottom; [above]: scrolls with it. */
@Composable
private fun Talk(modifier: Modifier, wide: Boolean, above: (@Composable () -> Unit)? = null) {
    val lines = LinkModel.lines
    val list = rememberLazyListState()
    val first = if (above != null) 1 else 0
    var viewing by rememberSaveable { mutableStateOf<String?>(null) }     // the picture open full-screen: its file
    LaunchedEffect(lines.lastOrNull()?.n) { if (lines.isNotEmpty()) list.scrollToItem(first + lines.size - 1) }
    BoxWithConstraints(modifier.fillMaxWidth()) {
        // a picture's width, as in Telegram: about 0.7 of a phone's screen, at most 430 on a PC
        val photo = if (wide) minOf(430.dp, maxWidth * 0.8f) else maxWidth * 0.76f
        LazyColumn(Modifier.fillMaxSize(), list, verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (above != null) item { above() }
            items(lines, key = { it.n }) { l -> Line(l, photo, if (wide) photo else photo + 100.dp) { viewing = l.file } }
        }
    }
    viewing?.let { path ->
        val f = File(path)
        PictureViewer(remember(path) { StorageModel.Item(f, StorageModel.Kind.Picture, f.lastModified(), f.length(), null) }, outbox = false) { viewing = null }
    }
}

/** One line; a picture is at most [w] x [h]. */
@Composable
private fun Line(l: LinkLine, w: Dp, h: Dp, onOpen: () -> Unit) {
    val t = tok()
    if (l.kind == "note") {
        Text("${l.time}  ${l.text}", Modifier.fillMaxWidth().padding(horizontal = 8.dp), fontSize = 13.sp, color = t.muted)
        return
    }
    val shape = RoundedCornerShape(16.dp)
    val photo = l.kind == "picture" && l.size.all { it > 0 }
    Row(Modifier.fillMaxWidth(), horizontalArrangement = if (l.mine) Arrangement.End else Arrangement.Start) {
        if (photo) {
            val size = photoSize(l.size[0], l.size[1], w, h)
            Column(Modifier.width(size.width).clip(shape).background(if (l.mine) t.accentSoft else t.surface)) {
                Photo(l, size, onOpen)
                if (l.state == "coming") Box(Modifier.padding(start = 10.dp, end = 10.dp, top = 6.dp)) { Packets(l) }
                if (l.text.isNotEmpty()) Column(Modifier.padding(horizontal = 12.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    SelectionContainer { Text(l.text, fontSize = 16.sp) }
                    Foot(l)
                }
            }
        } else Column(Modifier.widthIn(min = 96.dp, max = 320.dp).clip(shape).background(if (l.mine) t.accentSoft else t.surface)
            .border(1.dp, t.line, shape).padding(horizontal = 12.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            when (l.kind) {
                "text" -> SelectionContainer { Text(l.text, fontSize = 16.sp) }
                "picture" -> Head(Ico.Img, l.text.ifEmpty { tr("Picture") })
                else -> Head(Ico.File, l.text.ifEmpty { tr("A message or a file is coming") })
            }
            if (l.state == "coming") Packets(l)
            Foot(l)
        }
    }
}

/** The packets of what comes now (the map is the receiver's: there is one). */
@Composable
private fun Packets(l: LinkLine) { if (l.of > 0) RxPacketStrip() else Spacer(Modifier.height(24.dp)) }

/** When, with what modem, how far; what waits can be taken back. */
@Composable
private fun Foot(l: LinkLine) {
    val t = tok()
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(footWords(l), Modifier.weight(1f, fill = false), style = monoStyle(11, color = when (l.state) { "failed" -> t.bad; "delivered" -> t.ok; else -> t.muted }))
        TakeBack(l, t.muted)
    }
}

private fun footWords(l: LinkLine) = listOf(l.time, l.modem, stateWords(l)).filter { it.isNotEmpty() }.joinToString(" · ")

@Composable
private fun TakeBack(l: LinkLine, color: Color) {
    if (l.state == "waiting" && l.id >= 0) Icon2(Ico.Close, Modifier.size(28.dp).clip(RoundedCornerShape(8.dp))
        .semantics { contentDescription = tr("Do not send") }.clickable { LinkModel.drop(l) }.padding(8.dp), color)
}

/** A picture in its own shape, as large as [w] x [h] lets it, small ones too; a very long or very narrow one is cut at
 *  its sides (whole when opened). */
internal fun photoSize(pw: Int, ph: Int, w: Dp, h: Dp): DpSize {
    val k = minOf(w / pw, h / ph)
    return DpSize((k * pw).coerceIn(minOf(PHOTO_MIN_W, w), w), (k * ph).coerceIn(PHOTO_MIN_H, h))
}
/** Room for the words on it. */
private val PHOTO_MIN_W = 200.dp
private val PHOTO_MIN_H = 100.dp

/** A picture edge to edge; one that comes: its place, then the preview, then its exact rows down to the line. What the
 *  foot says lies on its corner, or under the caption if there is one. */
@Composable
private fun Photo(l: LinkLine, size: DpSize, onOpen: () -> Unit) {
    val p = l.picture
    val opens = l.file.isNotEmpty()
    Box(Modifier.size(size).background(tok().raised).clickable(enabled = opens, onClickLabel = tr("Open"), onClick = onOpen)) {
        if (p != null) Image(p, l.text.ifEmpty { tr("Picture") }, Modifier.matchParentSize(), contentScale = ContentScale.Crop)
        else Box(Modifier.matchParentSize(), contentAlignment = Alignment.Center) { Head(Ico.Img, tr("A picture is coming")) }
        if (l.state == "coming" && p != null) FrontLine(Modifier.matchParentSize())
        if (l.text.isEmpty()) Row(Modifier.align(Alignment.BottomEnd).padding(6.dp).clip(RoundedCornerShape(10.dp)).background(Color(0x99000000))
            .padding(horizontal = 8.dp, vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(footWords(l), style = monoStyle(11, color = if (l.state == "failed") Color(0xFFFF9A8F) else Color.White))
            TakeBack(l, Color.White)
        }
    }
}

/** Before a picture goes: how it will look there, its caption, its size and how long that takes. */
@Composable
private fun DraftSheet() {
    val d = LinkModel.draft ?: return
    var words by rememberSaveable(d) { mutableStateOf("") }
    val t = tok()
    val ready = d.length > 0 && LinkModel.linked && !LinkModel.preparing
    fun send() { if (ready) LinkModel.sendDraft(words) }
    Dialog(onDismissRequest = { LinkModel.draftAway() }) {
        Column(Modifier.widthIn(max = 480.dp).fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(t.surface).verticalScroll(rememberScrollState())
            .padding(14.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Box(Modifier.fillMaxWidth().height(260.dp).clip(RoundedCornerShape(12.dp)).background(t.raised), contentAlignment = Alignment.Center) {
                d.picture?.let { Image(it, tr("Picture"), Modifier.matchParentSize(), contentScale = ContentScale.Fit) }
                if (d.length == 0L && d.error.isEmpty()) Text(tr("preparing"), color = t.muted)
            }
            Seg2(LinkModel.PICTURE_SIZES.map { it to it }, SettingsStore.current.linkPicture, { LinkModel.draftSize(it) })
            // (one line all the time: nothing jumps)
            Text(if (d.length > 0) listOf(d.size.joinToString("x"), StorageModel.size(d.length), LinkModel.seconds(d.length)?.let(::about) ?: "")
                .filter { it.isNotEmpty() }.joinToString(" · ") else "", style = monoStyle(12, color = t.muted), maxLines = 1)
            if (d.error.isNotEmpty()) Notice(d.error, bad = true)
            OutlinedTextField(words, { words = LinkModel.captionOf(it) }, Modifier.fillMaxWidth().sendsOnCtrlEnter { send() },
                placeholder = { Text(tr("Caption")) }, maxLines = 4)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Btn2(tr("Cancel"), { LinkModel.draftAway() }, Modifier.weight(1f))
                Btn2(tr("Send"), { send() }, Modifier.weight(1f), BtnKind.Primary, icon = Ico.Send, enabled = ready)
            }
        }
    }
}

/** "about 40 s": the modem can change on the way. */
private fun about(s: Double): String = trf("about %s", if (s < 90) "${((s + 4) / 5).toInt() * 5} " + tr("s") else "${(s / 60 + 0.5).toInt()} " + tr("min"))

/** (the author: Enter is a new line, Ctrl+Enter or the arrow sends) */
private fun Modifier.sendsOnCtrlEnter(send: () -> Unit) = onPreviewKeyEvent { e ->
    val sends = e.isCtrlPressed && (e.key == Key.Enter || e.key == Key.NumPadEnter)
    if (sends && e.type == KeyEventType.KeyDown) send()
    sends
}

/** How well the last reception was heard. */
private fun snr() = RxModel.status?.snrDb?.let { String.format(java.util.Locale.US, " · %.1f dB", it) } ?: ""

@Composable
private fun Head(ico: Ico, text: String) = Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
    Icon2(ico, color = tok().accent)
    Text(text, maxLines = 2, overflow = TextOverflow.Ellipsis)
}

private fun stateWords(l: LinkLine): String = when (l.state) {
    "preparing" -> tr("preparing")
    "waiting" -> if (LinkModel.linked && l.to.equals(LinkModel.view.partner, ignoreCase = true)) tr("next") else if (l.to.isEmpty()) tr("waiting") else trf("waits for a link with %s", l.to)
    "sending" -> if (l.of > 0) trf("arrived %d %%", 100 * (l.of - l.missing) / l.of) else tr("sending")
    "delivered" -> tr("delivered")
    "coming" -> if (l.of > 0) "${100 * (l.of - l.missing) / l.of} %" else tr("coming")
    "stopped" -> tr("not whole: goes on at the next link")
    "failed" -> tr("not sent") + if (l.why.isNotEmpty() && l.why != tr("not sent")) ": ${l.why}" else ""
    else -> ""
}

/** What to send: only while linked. */
@Composable
private fun Write() {
    if (!LinkModel.linked) return
    DraftSheet()
    var text by rememberSaveable { mutableStateOf("") }
    fun send() { LinkModel.sendText(text); text = "" }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Box {
            var open by remember { mutableStateOf(false) }
            IconBtn(Ico.Clip, tr("Attach"), !LinkModel.preparing) { open = true }
            DropdownMenu(open, { open = false }) {
                DropdownMenuItem({ Text(tr("Picture")) }, { open = false; LinkModel.pickPicture() }, leadingIcon = { Icon2(Ico.Img) })
                DropdownMenuItem({ Text(tr("File")) }, { open = false; LinkModel.pickFile() }, leadingIcon = { Icon2(Ico.File) })
            }
        }
        OutlinedTextField(text, { text = it }, Modifier.weight(1f).sendsOnCtrlEnter { if (text.isNotBlank()) send() }, placeholder = { Text(tr("Message")) }, maxLines = 6)
        IconBtn(Ico.Send, tr("Send the message"), text.isNotBlank()) { send() }
    }
}

@Composable
private fun IconBtn(ico: Ico, name: String, enabled: Boolean, onClick: () -> Unit) {
    val t = tok()
    val shape = RoundedCornerShape(12.dp)
    Box(Modifier.size(48.dp).alpha(if (enabled) 1f else 0.45f).clip(shape).background(t.raised).border(1.dp, t.line, shape)
        .semantics { contentDescription = name }.clickable(enabled = enabled, onClick = onClick), contentAlignment = Alignment.Center) { Icon2(ico) }
}
