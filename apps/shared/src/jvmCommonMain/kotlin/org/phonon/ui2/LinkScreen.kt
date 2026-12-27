package org.phonon.ui2

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.LazyListLayoutInfo
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isCtrlPressed
import androidx.compose.ui.input.key.isShiftPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.isSecondaryPressed
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.phonon.app.ThumbCache
import org.phonon.ui.AppTextButton
import org.phonon.ui.CLEAN_NOTE
import org.phonon.ui.CODECS
import org.phonon.ui.ChannelScreen
import org.phonon.ui.DARK
import org.phonon.ui.Dropdown
import org.phonon.ui.FrontLine
import org.phonon.ui.LabeledSlider
import org.phonon.ui.Lang
import org.phonon.ui.LinkDraft
import org.phonon.ui.LinkLine
import org.phonon.ui.LinkModel
import org.phonon.ui.PicForm
import org.phonon.ui.PicTag
import org.phonon.ui.PictureViewer
import org.phonon.ui.Place
import org.phonon.ui.RxModel
import org.phonon.ui.RxPacketStrip
import org.phonon.ui.Settings
import org.phonon.ui.SettingsStore
import org.phonon.ui.StorageModel
import org.phonon.ui.SwitchRow
import org.phonon.ui.Talk
import org.phonon.ui.Talks
import org.phonon.ui.drawPacketStrip
import org.phonon.ui.fieldHeight
import org.phonon.ui.isDesktop
import org.phonon.ui.UiHooks
import org.phonon.ui.tr
import org.phonon.ui.trf
import java.io.File
import kotlin.math.roundToInt

/** The Link tab's place outside the composition (it stays when the user comes back). */
object LinkNav {
    /** the channel's measurement instead of the talks (it was a tab of its own; the author, 2026-12-25: into this one) */
    var channel by mutableStateOf(false)
}

/**
 * The two-way link (EXPERIMENT exp/two-way), like a messenger: the talks and whom to call; a tapped talk opens. A
 * phone: one of the two; the PC: the talks on the left, the open one on the right. With a PTT pressed by hand a
 * banner says when to press it, large enough to be seen from a distance.
 */
@Composable
fun LinkScreen(wide: Boolean) {
    LaunchedEffect(Unit) { Talks.load() }
    if (LinkNav.channel) return Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(start = 12.dp, end = 12.dp, top = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Back { LinkNav.channel = false }
            Text(tr("Channel"), fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
        }
        Box(Modifier.weight(1f)) { ChannelScreen(wide) }
    }
    val open = LinkModel.open
    if (wide) Row(Modifier.fillMaxSize().padding(16.dp), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Column(Modifier.width(400.dp).fillMaxHeight().verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Ptt(); NowCard(); SignalCard(); TalkList(); Setup(); ChannelRow()
        }
        if (open != null) Column(Modifier.weight(1f).fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(8.dp)) { OpenTalk(open, true) }
        else Box(Modifier.weight(1f).fillMaxHeight(), contentAlignment = Alignment.Center) { Sub(tr("Choose a talk on the left, or call somebody.")) }
    } else if (open != null) Column(Modifier.fillMaxSize().padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) { Ptt(); OpenTalk(open, false) }
    else Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(12.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Ptt(); NowCard(); TalkList(); Setup(); ChannelRow()
    }
}

@Composable
private fun ColumnScope.OpenTalk(t: Talk, wide: Boolean) {
    // (a talk of its own: the scroll, the typed words)
    key(t) {
        TalkHead(t, wide)
        if (!wide) SignalLine()
        if (LinkModel.error.isNotEmpty() && !wide) Notice(LinkModel.error, bad = true)
        Talk(t, Modifier.weight(1f), wide)
        Write(t)
    }
}

@Composable
private fun Back(onClick: () -> Unit) = Icon2(Ico.Chev, Modifier.size(40.dp).clip(RoundedCornerShape(12.dp)).semantics { contentDescription = tr("Back") }
    .clickable(onClick = onClick).padding(10.dp).rotate(180f))

/** With whom, what goes on, the call: no name to type. */
@Composable
private fun TalkHead(t: Talk, wide: Boolean) {
    val v = LinkModel.view
    val with = LinkModel.active && Talks.same(v.partner, t.name)
    var asks by remember { mutableStateOf(false) }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        if (!wide) Back { LinkModel.open(null) }
        Column(Modifier.weight(1f)) {
            Text(t.name, fontSize = 18.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(if (with && v.state == "linked") liveWords() else if (with && v.state == "calling") tr("calling") else if (with && v.state == "answering") tr("Connecting…") else if (with) tr("Saying goodbye…")
                else wayWords(t.way),
                style = monoStyle(12, color = if (!with) tok().muted else if (v.sending) tok().air else tok().ok), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        when {
            with && v.state == "ending" || with && wide -> {}
            with -> Btn2(when (v.state) { "calling" -> tr("Stop calling"); "answering" -> tr("Cancel"); else -> tr("End the link") }, { LinkModel.end() }, small = true)
            v.state == "idle" -> {
                Btn2(tr("Call"), { LinkModel.call(t.name, t.way ?: LinkModel.AIR) }, kind = BtnKind.Primary, small = true,
                    enabled = SettingsStore.current.linkName.isNotBlank() && !RxModel.stopping)
                Icon2(Ico.Trash, Modifier.size(40.dp).clip(RoundedCornerShape(12.dp)).semantics { contentDescription = tr("Delete the talk") }
                    .clickable { asks = true }.padding(10.dp), tok().muted)
            }
        }
    }
    if (asks) Dialog(onDismissRequest = { asks = false }) {
        Column(Modifier.widthIn(max = 420.dp).fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(tok().surface).padding(16.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Text(trf("Delete the talk with %s, with its pictures and files?", t.name), fontSize = 16.sp)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Btn2(tr("Cancel"), { asks = false }, Modifier.weight(1f))
                Btn2(tr("Delete"), { asks = false; LinkModel.remove(t) }, Modifier.weight(1f), BtnKind.Stop)
            }
        }
    }
}

/** The talks, the newest first. */
@Composable
private fun TalkList() {
    val all = Talks.all
    if (all.isEmpty()) return
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        all.forEach { t -> TalkRow(t, t === LinkModel.open) { LinkModel.open(t) } }
    }
}

/** One talk in a list: the name, the last words, when. [more]: a line under them (Storage: what it holds). */
@Composable
internal fun TalkRow(t: Talk, chosen: Boolean, more: String = "", onClick: () -> Unit) {
    val c = tok()
    val shape = RoundedCornerShape(12.dp)
    val l = t.last
    val waits = t.lines.count { it.mine && !it.hidden && (it.state == "waiting" || it.state == "sending") }
    Row(Modifier.fillMaxWidth().clip(shape).background(if (chosen) c.accentSoft else c.surface).border(1.dp, if (chosen) c.accent else c.line, shape)
        .clickable(onClick = onClick).padding(horizontal = 12.dp, vertical = 9.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Box(Modifier.size(38.dp).clip(CircleShape).background(c.raised), contentAlignment = Alignment.Center) {
            Text(t.name.take(1).uppercase(), fontSize = 17.sp, fontWeight = FontWeight.SemiBold, color = c.accent)
        }
        Column(Modifier.weight(1f)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(t.name, Modifier.weight(1f), fontSize = 16.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (l != null) Text(if (day(l.at) == day(System.currentTimeMillis())) l.time else day(l.at), style = monoStyle(11, color = c.muted))
            }
            Text((if (waits > 0) trf("waits: %d", waits) + " · " else "") + (if (l == null) "" else (if (l.mine) tr("You") + ": " else "") + lineWords(l)),
                fontSize = 13.sp, color = c.muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (more.isNotEmpty()) Text(more, style = monoStyle(11, color = c.muted), maxLines = 1)
        }
    }
}

private fun lineWords(l: LinkLine) = when (l.kind) {
    "text" -> Place.of(l.text)?.let { tr("Place") + ": ${it.degrees}" } ?: l.text
    "picture" -> tr("Picture") + if (l.text.isNotEmpty()) ": ${l.text}" else ""
    else -> l.text.ifEmpty { tr("File") }
}.replace('\n', ' ')

/** "25 December", with the year if it is another one. */
private fun day(at: Long): String {
    val now = java.util.Calendar.getInstance().get(java.util.Calendar.YEAR)
    val year = java.util.Calendar.getInstance().apply { timeInMillis = at }.get(java.util.Calendar.YEAR)
    return java.text.SimpleDateFormat(if (year == now) "d MMMM" else "d MMMM yyyy", java.util.Locale.forLanguageTag(if (Lang.code == "uk") "uk" else "en")).format(java.util.Date(at))
}

@Composable
private fun ChannelRow() {
    val t = tok()
    val shape = RoundedCornerShape(14.dp)
    Row(Modifier.fillMaxWidth().clip(shape).background(t.surface).border(1.dp, t.line, shape).clickable { LinkNav.channel = true }.padding(14.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Icon2(Ico.Wave, color = t.accent)
        Column(Modifier.weight(1f)) { Text(tr("Channel"), fontWeight = FontWeight.SemiBold); Sub(tr("Measure the sound path")) }
        Icon2(Ico.Chev, Modifier.size(16.dp), t.muted)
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
            Text(wayWords(v.kind) + if (v.leftS > 0) " · ${v.leftS} " + tr("s") else "", style = monoStyle(12, color = t.muted))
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
    // (a call given up: no link any more, and one goodbye to say)
    if (s.linkWay != LinkModel.RADIO || !s.linkHand || !LinkModel.active && !v.ptt) return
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
            // (our answer is not a link yet: the caller may have given up, run 64)
            "answering" -> {
                Text(trf("Connecting to %s…", v.partner.ifEmpty { "?" }), fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
                Btn2(tr("Cancel"), { LinkModel.end() }, Modifier.fillMaxWidth(), BtnKind.Stop)
            }
            "linked" -> Row(Modifier.clickable { LinkModel.talk?.let { LinkModel.open(it) } }, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Column(Modifier.weight(1f)) {
                    Text(v.partner.ifEmpty { "?" }, fontSize = 18.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
                    Text(liveWords(), style = monoStyle(12, color = if (v.sending) t.air else t.ok), maxLines = 1, overflow = TextOverflow.Ellipsis)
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
                Seg2(listOf(LinkModel.AIR to tr("Through the air"), LinkModel.RADIO to tr("By radio"), LinkModel.ULTRA to tr("Ultrasound")), s.linkWay, { w ->
                    SettingsStore.update { it.copy(linkWay = w) }
                    LinkModel.settingsChanged()
                })
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Btn2(tr("Call"), { LinkModel.call(to) }, Modifier.weight(1f), BtnKind.Primary, enabled = s.linkName.isNotBlank() && v.state == "idle" && !RxModel.stopping)
                    // (the same place and width for both words: nothing jumps)
                    if (RxModel.listening) Btn2(tr("Stop listening"), { RxModel.stop() }, Modifier.weight(1f), BtnKind.Stop)
                    else Btn2(tr("Wait for a call"), { RxModel.listen() }, Modifier.weight(1f), BtnKind.Soft, enabled = s.linkName.isNotBlank())
                }
                if (LinkModel.said.isNotEmpty()) Text(LinkModel.said, fontSize = 15.sp)
                Sub(if (RxModel.listening && s.linkName.isNotBlank()) trf("Listening: you can be called as %s", s.linkName) else tr("Not listening: nobody can call you"))
            }
        }
        if (LinkModel.error.isNotEmpty()) Notice(LinkModel.error, bad = true)
    }
}

private fun wayWords(kind: Int?): String = when (kind) { LinkModel.RADIO -> tr("by radio"); LinkModel.ULTRA -> tr("by ultrasound"); else -> tr("through the air") }

/** Linked: what goes on now. */
private fun liveWords(): String {
    val v = LinkModel.view
    val i = v.incoming
    return when {
        v.sending -> tr("Sending") + " · " + LinkModel.onAir
        i != null && i.of > 0 && i.missing > 0 -> trf("Receiving: %d %%", 100 * (i.of - i.missing) / i.of) + " · " + i.modem + snr()
        i != null -> tr("Receiving") + " · " + i.modem + snr()
        else -> tr("Listening") + if (v.closesS > 0) " · " + trf("closes in %s", "%d:%02d".format(v.closesS / 60, v.closesS % 60)) else ""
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
    Acc2(tr("Link settings"), listOf(s.linkName, if (s.linkWay == LinkModel.RADIO) (if (s.linkHand) "PTT" else "VOX") + " ${s.linkPauseS} " + tr("s") else "")
        .filter { it.isNotBlank() }.joinToString(" · ")) {
        NameField()
        if (s.linkWay == LinkModel.RADIO) {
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

/**
 * The talk stays at its very end while its user is there or nearly: a new line, a picture that grows in its line, the phone's keyboard
 * that takes half of the screen. Who has gone up to read is left alone, until they write or send something themselves.
 */
@Composable
private fun FollowTheEnd(t: Talk, lines: List<LinkLine>, list: LazyListState) {
    var follows by remember(t) { mutableStateOf(true) }
    // (the line's number: a line of ours that only changes its state is nothing new)
    val ours = lines.lastOrNull { it.mine }?.n ?: 0L
    var seen by remember(t) { mutableStateOf(ours) }
    if (ours > seen) { seen = ours; follows = true }
    var typed by remember(t) { mutableStateOf(t.typed) }
    if (t.typed != typed) {
        // (an earlier message that is being changed is what its writer looks at)
        if (t.typed.isNotEmpty() && t.edits == null) follows = true
        typed = t.typed
    }
    // (only the user's own scrolling says where they want to be: a new line below is no scrolling)
    LaunchedEffect(t, list) { snapshotFlow { list.isScrollInProgress }.drop(1).collect { if (!it) follows = nearEnd(list.layoutInfo) } }
    // (written or sent, from wherever the list was)
    LaunchedEffect(t, list, ours, typed) { if (follows) toEnd(list) }
    LaunchedEffect(t, list) {
        // (what is in the list has changed, or its place on the screen; not that it was scrolled a little)
        // (the last line's number too: a long text takes the place of its "coming" line, and the count stays, run 62)
        var was: Pair<List<Any?>, Map<Any, Int>>? = null
        snapshotFlow { list.layoutInfo.run { listOf(totalItemsCount, viewportSize.height, t.lines.lastOrNull { !it.hidden }?.n) to visibleItemsInfo.associate { it.key to it.size } } }.collect { now ->
            val old = was
            was = now
            val changed = old == null || old.first != now.first || now.second.any { (line, size) -> old.second[line].let { it != null && it != size } }
            if (changed && follows && !list.isScrollInProgress) toEnd(list)
        }
    }
}

/** (asked for, done at the next layout: a change is often told of in the middle of one) */
private fun toEnd(list: LazyListState) {
    val n = list.layoutInfo.totalItemsCount
    if (n > 0) list.requestScrollToItem(n - 1, Int.MAX_VALUE / 2)
}

/** At most half a screen above the end, by the height of the lines that are seen. */
private fun nearEnd(i: LazyListLayoutInfo): Boolean {
    val last = i.visibleItemsInfo.lastOrNull() ?: return true
    val below = last.offset + last.size - i.viewportEndOffset + (i.totalItemsCount - 1 - last.index) * (i.visibleItemsInfo.sumOf { it.size } / i.visibleItemsInfo.size)
    return below <= i.viewportSize.height / 2
}

/** The lines, the newest at the bottom; the days apart. */
@Composable
private fun Talk(t: Talk, modifier: Modifier, wide: Boolean) {
    val lines = t.lines.filter { !it.hidden }
    val list = rememberLazyListState(maxOf(0, lines.size - 1))
    val scope = rememberCoroutineScope()
    var viewing by rememberSaveable { mutableStateOf<String?>(null) }     // the picture open full-screen: its file
    FollowTheEnd(t, lines, list)
    BoxWithConstraints(modifier.fillMaxWidth()) {
        // a picture's width, as in Telegram: about 0.7 of a phone's screen, at most 430 on a PC
        val photo = if (wide) minOf(430.dp, maxWidth * 0.8f) else maxWidth * 0.76f
        LazyColumn(Modifier.fillMaxSize(), list, verticalArrangement = Arrangement.spacedBy(8.dp)) {
            itemsIndexed(lines, key = { _, l -> l.n }) { i, l ->
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    val d = day(l.at)
                    if (i == 0 || day(lines[i - 1].at) != d) Text(d, Modifier.fillMaxWidth(), fontSize = 13.sp, color = tok().muted, textAlign = TextAlign.Center)
                    val to = if (l.re != 0L) lines.indexOfFirst { it.n == l.re } else -1
                    Said(l, lines.getOrNull(to), { scope.launch { list.animateScrollToItem(to) } }, LinkModel.talk === t, wide, photo, if (wide) photo else photo + 100.dp) { viewing = l.file }
                }
            }
        }
    }
    viewing?.let { path ->
        val f = File(path)
        PictureViewer(remember(path) { StorageModel.Item(f, StorageModel.Kind.Picture, f.lastModified(), f.length(), null) }, outbox = false) { viewing = null }
    }
}

/** A line and what can be done with it: a tap or a long touch opens the menu, on a PC the right button (the left one selects
 *  words there); a picture opens by a tap, so its menu is by a long touch. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Said(l: LinkLine, to: LinkLine?, onQuote: () -> Unit, here: Boolean, wide: Boolean, w: Dp, h: Dp, onOpen: () -> Unit) {
    if (l.note) return Line(l, null, {}, here, false, w, h, Modifier, onOpen)
    var menu by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    val opens = l.file.isNotEmpty() && l.kind == "picture"
    val taps = Modifier.pointerInput(Unit) {
        awaitPointerEventScope {
            while (true) {
                val e = awaitPointerEvent(PointerEventPass.Initial)
                if (e.buttons.isSecondaryPressed) { e.changes.forEach { it.consume() }; menu = true }
            }
        }
    }.combinedClickable(onLongClickLabel = tr("What to do with the message"), onLongClick = { menu = true },
        onClickLabel = if (opens) tr("Open") else null, onClick = { if (opens) onOpen() else if (!wide) menu = true })
    // a swipe to the left answers it, as in Telegram (on a PC the mouse selects words there: the menu)
    var pulled by remember { mutableFloatStateOf(0f) }
    val far = with(LocalDensity.current) { SWIPE.toPx() }
    val swipe = if (wide || !canAnswer(l)) Modifier else Modifier.draggable(rememberDraggableState { pulled = (pulled + it).coerceIn(-far * 1.3f, 0f) }, Orientation.Horizontal,
        onDragStopped = { if (pulled <= -far) LinkModel.answerTo(l); pulled = 0f })
    Box(Modifier.fillMaxWidth().then(swipe), contentAlignment = if (l.mine) Alignment.TopEnd else Alignment.TopStart) {
        if (pulled < 0) Icon2(Ico.Reply, Modifier.align(Alignment.CenterEnd).padding(end = 12.dp).size(24.dp).alpha(minOf(1f, -pulled / far)), color = if (pulled <= -far) tok().accent else tok().muted)
        Box(Modifier.offset { IntOffset(pulled.roundToInt(), 0) }) { Line(l, to, onQuote, here, wide, w, h, taps, onOpen) }
        Box(Modifier.align(if (l.mine) Alignment.BottomEnd else Alignment.BottomStart)) { LineMenu(l, menu, { deleting = true }) { menu = false } }
    }
    if (deleting) AlertDialog({ deleting = false }, title = { Text(tr("Delete the message?")) },
        text = { LinkModel.open?.let { Text(trf(if (l.mine && l.state == "delivered") "It goes away here and at %s." else "It goes away here, at %s it stays.", it.name)) } },
        confirmButton = { AppTextButton(onClick = { deleting = false; LinkModel.delete(l) }) { Text(tr("Delete")) } },
        dismissButton = { AppTextButton(onClick = { deleting = false }) { Text(tr("Cancel")) } })
}

/** So far a message is pulled to be answered. */
private val SWIPE = 56.dp

/** A picture or a file of the partner's that is here. */
private fun canSave(l: LinkLine) = !l.mine && l.file.isNotEmpty() && l.state.isEmpty()

/** There is something to answer: not a part of a message. */
private fun canAnswer(l: LinkLine) = l.state != "coming" && l.state != "stopped"

@Composable
private fun LineMenu(l: LinkLine, open: Boolean, onDelete: () -> Unit, away: () -> Unit) {
    val clip = LocalClipboardManager.current
    DropdownMenu(open, away) {
        @Composable fun item(words: String, ico: Ico, f: () -> Unit) = DropdownMenuItem({ Text(words) }, { away(); f() }, leadingIcon = { Icon2(ico) })
        val goes = l.mine && (l.state == "waiting" || l.state == "sending")
        if (canAnswer(l)) item(tr("Reply"), Ico.Reply) { LinkModel.answerTo(l) }
        if (l.text.isNotEmpty() && l.kind != "file") item(tr("Copy"), Ico.Copy) {
            // (another program can hold the clipboard: no reason to fall)
            runCatching { clip.setText(AnnotatedString(l.text)) }.onFailure { LinkModel.trouble(tr("Not copied: the clipboard is busy")) }
        }
        if (canSave(l)) item(tr("Save as…"), Ico.Save) { LinkModel.saveAs(l) }
        if (LinkModel.canChange(l)) item(tr("Edit"), Ico.Pen) { LinkModel.change(l) }
        when {
            l.state == "coming" -> {}
            goes -> item(if (l.state == "sending") tr("Stop sending") else tr("Do not send"), Ico.Close) { LinkModel.drop(l) }
            l.mine && l.state == "delivered" -> item(tr("Delete for both"), Ico.Trash, onDelete)
            else -> item(tr("Delete here"), Ico.Trash, onDelete)
        }
    }
}

/** The message that a line answers, in short: a tap goes to it. */
@Composable
private fun Quote(l: LinkLine, onClick: () -> Unit) {
    val t = tok()
    Row(Modifier.clip(RoundedCornerShape(6.dp)).background(t.raised).clickable(onClick = onClick).height(IntrinsicSize.Min), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.width(3.dp).fillMaxHeight().background(t.accent))
        Text(lineWords(l), Modifier.padding(horizontal = 8.dp, vertical = 4.dp), fontSize = 13.sp, color = t.muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** One line; a picture is at most [w] x [h]. [here]: its talk is the link's; [to]: the line it answers. */
@Composable
private fun Line(l: LinkLine, to: LinkLine?, onQuote: () -> Unit, here: Boolean, wide: Boolean, w: Dp, h: Dp, taps: Modifier, onOpen: () -> Unit) {
    val t = tok()
    if (l.note) {
        Text("${l.time}  ${l.text}", Modifier.fillMaxWidth().padding(horizontal = 8.dp), fontSize = 13.sp, color = t.muted)
        return
    }
    val shape = RoundedCornerShape(16.dp)
    val photo = l.kind == "picture" && l.size.all { it > 0 }
    Row(Modifier.fillMaxWidth(), horizontalArrangement = if (l.mine) Arrangement.End else Arrangement.Start) {
        if (photo) {
            val size = photoSize(l.size[0], l.size[1], w, h)
            Column(Modifier.width(size.width).clip(shape).background(if (l.mine) t.accentSoft else t.surface).then(taps)) {
                if (to != null) Box(Modifier.padding(8.dp)) { Quote(to, onQuote) }
                var how by remember { mutableStateOf(false) }
                Photo(l, here, size) { how = !how }
                if (how) Box(Modifier.padding(horizontal = 10.dp, vertical = 6.dp)) { HowItCame(l) }
                if (l.state == "coming" || l.state == "sending") Box(Modifier.padding(start = 10.dp, end = 10.dp, top = 6.dp)) { Packets(l) }
                if (l.text.isNotEmpty()) Column(Modifier.padding(horizontal = 12.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Words(l.text, wide)
                    Foot(l, here) { how = !how }
                }
            }
        } else Column(Modifier.widthIn(min = 96.dp, max = 320.dp).clip(shape).background(if (l.mine) t.accentSoft else t.surface)
            .border(1.dp, t.line, shape).then(taps).padding(horizontal = 12.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            if (to != null) Quote(to, onQuote)
            when (l.kind) {
                "text" -> Place.of(l.text)?.let { PlaceCard(it, l.mine) } ?: Words(l.text, wide)
                "picture" -> Head(Ico.Img, l.text.ifEmpty { tr("Picture") })
                else -> Head(Ico.File, l.text.ifEmpty { tr("A message or a file is coming") })
            }
            if (l.kind == "file" && canSave(l)) Btn2(tr("Save as…"), { LinkModel.saveAs(l) }, Modifier.fillMaxWidth())
            var how by remember { mutableStateOf(false) }
            if (l.state == "coming" || l.state == "sending" && l.of > 0) Packets(l)
            else if (how) HowItCame(l)
            Foot(l, here) { how = !how }
        }
    }
}

/** A place: where, how exactly, and how far from us, if we have asked for our own place since the start. */
@Composable
private fun PlaceCard(p: Place, mine: Boolean) = Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
    Head(Ico.Pin, p.degrees.replace(",", ", "))
    val far = LinkModel.here?.takeIf { !mine }?.let { Place.way(it, p) } ?: ""
    val words = listOf(far, p.error?.let { "±$it " + tr("m") } ?: "").filter { it.isNotEmpty() }.joinToString(" · ")
    if (words.isNotEmpty()) Text(words, style = monoStyle(12, color = tok().muted))
    UiHooks.showPlace?.let { show -> Btn2(tr("On the map"), { if (!show(p)) LinkModel.trouble(tr("There is no map program")) }, Modifier.fillMaxWidth()) }
}

/** Our place before it goes: it is sent by a tap, once. */
@Composable
private fun PlaceSheet() {
    if (!LinkModel.placing) return
    val t = tok()
    Dialog(onDismissRequest = { LinkModel.placeAway() }) {
        Column(Modifier.widthIn(max = 480.dp).fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(t.surface).padding(14.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            val p = LinkModel.here
            Head(Ico.Pin, tr("My place"))
            Text(when {
                p != null -> p.degrees.replace(",", ", ") + (p.error?.let { " · ±$it " + tr("m") } ?: "")
                LinkModel.placeWhy.isNotEmpty() -> LinkModel.placeWhy
                else -> tr("looking for it, up to half a minute")
            }, style = monoStyle(13, color = if (LinkModel.placeWhy.isNotEmpty()) t.bad else t.fg))
            Notice(tr("It goes unencrypted: everybody in range can read it."))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Btn2(tr("Cancel"), { LinkModel.placeAway() }, Modifier.weight(1f))
                if (LinkModel.placeWhy.isNotEmpty()) Btn2(tr("Try again"), { LinkModel.askPlace() }, Modifier.weight(1f))
                else Btn2(tr("Send"), { LinkModel.sendPlace() }, Modifier.weight(1f), BtnKind.Primary, icon = Ico.Send, enabled = p != null)
            }
        }
    }
}

/** On a PC a part of the words can be selected; on a phone a touch is the menu's. */
@Composable
private fun Words(text: String, wide: Boolean) = if (wide) SelectionContainer { Text(text, fontSize = 16.sp) } else Text(text, fontSize = 16.sp)

/** The packets of what comes now (the map is the receiver's: there is one), or what the partner has of ours. */
@Composable
private fun Packets(l: LinkLine) = when {
    l.mine -> SentStrip(l)
    l.of > 0 -> RxPacketStrip()
    else -> Spacer(Modifier.height(24.dp))
}

/** Ours on its way: green, what the partner said it has; orange, what sounds now or has sounded since; and under them how much
 *  of this burst is played (all of its packets may be repair ones, which have no place among the cells). */
@Composable
private fun SentStrip(l: LinkLine) {
    val t = tok()
    var played by remember { mutableFloatStateOf(0f) }
    LaunchedEffect(l.packets, l.first) { while (l.packets > 0) { played = LinkModel.played; delay(200) } }
    val n = if (l.cells.isEmpty()) l.of.coerceIn(1, 104) else l.cells.length
    Canvas(Modifier.fillMaxWidth().height(16.dp).semantics { contentDescription = tr("What has arrived") }) {
        val until = l.first + (l.packets * played).toInt()
        drawPacketStrip(0f, size.width, n, 0, 11.dp.toPx()) { c, _ ->
            val from = c * l.of / n
            when {
                l.cells.getOrNull(c) == '1' -> t.ok
                l.packets > 0 && from >= l.first && (c + 1) * l.of / n <= until && l.of > 0 -> t.air
                else -> t.line
            }
        }
        val y = 13.dp.toPx()
        drawRect(t.line, Offset(0f, y), Size(size.width, 2.dp.toPx()))
        if (l.packets > 0) drawRect(t.air, Offset(0f, y), Size(size.width * played, 2.dp.toPx()))
    }
}

/** How it came, after a tap on its time and modem: green, what came at once; orange, what was lost and made up for later. */
@Composable
private fun HowItCame(l: LinkLine) {
    val t = tok()
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Canvas(Modifier.fillMaxWidth().height(11.dp)) {
            drawPacketStrip(0f, size.width, l.map.length, 0) { c, _ -> if (l.map[c] == '1') t.ok else t.air }
        }
        Text(trf("Packets: %d", l.of) + " · " + if ('2' in l.map) tr("orange: by a repeat") else tr("all at once"), fontSize = 12.sp, color = t.muted)
    }
}

/** A tap shows how the message came, if that is known. */
private fun Modifier.showsHow(l: LinkLine, onHow: () -> Unit) =
    if (l.map.isEmpty() || l.state !in setOf("", "delivered")) this else clickable(onClickLabel = tr("How it came"), onClick = onHow)

/** When, with what modem, how far; what waits can be taken back. */
@Composable
private fun Foot(l: LinkLine, here: Boolean, onHow: () -> Unit) {
    val t = tok()
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(footWords(l, here), Modifier.weight(1f, fill = false).showsHow(l, onHow), style = monoStyle(11, color = when (l.state) { "failed" -> t.bad; "delivered" -> t.ok; else -> t.muted }))
        TakeBack(l, t.muted)
    }
}

private fun footWords(l: LinkLine, here: Boolean) = listOf(l.time, if (l.edited) tr("edited") else "", l.modem, stateWords(l, here)).filter { it.isNotEmpty() }.joinToString(" · ")

@Composable
private fun TakeBack(l: LinkLine, color: Color) {
    if (l.state == "waiting" || l.state == "sending") Icon2(Ico.Close, Modifier.size(28.dp).clip(RoundedCornerShape(8.dp))
        .semantics { contentDescription = if (l.state == "sending") tr("Stop sending") else tr("Do not send") }.clickable { LinkModel.drop(l) }.padding(8.dp), color)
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
private fun Photo(l: LinkLine, here: Boolean, size: DpSize, onHow: () -> Unit) {
    // (one of an earlier link is read from its file, off the UI thread)
    val kept by produceState<ImageBitmap?>(null, l.file, l.picture == null) {
        value = if (l.picture != null || l.file.isEmpty()) null
            else withContext(ThumbCache.dispatcher) { runCatching { ThumbCache.preview(File(l.file), 640) }.getOrNull() }
    }
    val p = l.picture ?: kept
    Box(Modifier.size(size).background(tok().raised)) {
        if (p != null) Image(p, l.text.ifEmpty { tr("Picture") }, Modifier.matchParentSize(), contentScale = ContentScale.Crop)
        else Box(Modifier.matchParentSize(), contentAlignment = Alignment.Center) { Head(Ico.Img, if (l.state == "coming") tr("A picture is coming") else tr("Picture")) }
        if (l.state == "coming" && p != null) FrontLine(Modifier.matchParentSize())
        if (l.text.isEmpty()) Row(Modifier.align(Alignment.BottomEnd).padding(6.dp).clip(RoundedCornerShape(10.dp)).background(Color(0x99000000)).showsHow(l, onHow)
            .padding(horizontal = 8.dp, vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(footWords(l, here), style = monoStyle(11, color = if (l.state == "failed") Color(0xFFFF9A8F) else Color.White))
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
    val ready = d.length > 0
    fun send() { if (ready) LinkModel.sendDraft(words) }
    Dialog(onDismissRequest = { LinkModel.draftAway() }) {
        Column(Modifier.widthIn(max = 480.dp).fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(t.surface).verticalScroll(rememberScrollState())
            .padding(14.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Box(Modifier.fillMaxWidth().height(260.dp).clip(RoundedCornerShape(12.dp)).background(t.raised), contentAlignment = Alignment.Center) {
                d.picture?.let { Image(it, tr("Picture"), Modifier.matchParentSize(), contentScale = ContentScale.Fit) }
                if (d.picture == null && d.error.isEmpty()) Text(tr("preparing"), color = t.muted)
                d.asDocument?.let { times -> PicTag(trf("Looks like a document: 1-bit is %.1f× shorter. Tap to switch", times), Modifier.align(Alignment.TopEnd)) {
                    LinkModel.draftForm { it.copy(bw = true) } } }
            }
            DraftForm(d)
            // (one line all the time: nothing jumps)
            Text(if (ready) listOf(d.size.joinToString("x"), StorageModel.size(d.length), LinkModel.seconds(d.length)?.let(::about) ?: "")
                .filter { it.isNotEmpty() }.joinToString(" · ") else if (d.error.isEmpty()) tr("preparing") else "", style = monoStyle(12, color = t.muted), maxLines = 1)
            if (d.error.isNotEmpty()) Notice(d.error, bad = true)
            WordsField(words, { words = LinkModel.captionOf(it) }, tr("Caption"), 4, Modifier.fillMaxWidth()) { send() }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Btn2(tr("Cancel"), { LinkModel.draftAway() }, Modifier.weight(1f))
                Btn2(tr("Send"), { send() }, Modifier.weight(1f), BtnKind.Primary, icon = Ico.Send, enabled = ready)
            }
        }
    }
}

/** How a picture is encoded, as in Transmit (the author, 2026-12-26: AV1 or 1-bit, the quality by a slider, no WebP). Not here: strips and
 *  the preview, for the link brings all of a picture anyway, and the error correction, which the link chooses. Both codecs
 *  have a slider and a switch in the same places: nothing jumps. */
@Composable
private fun DraftForm(d: LinkDraft) {
    val f = SettingsStore.current.linkForm
    fun set(change: (PicForm) -> PicForm) = LinkModel.draftForm(change)
    Seg2(CODECS.filter { it.first != "webp" }.map { (c, name) -> (c == "bw") to tr(name) }, f.bw, { bw -> set { it.copy(bw = bw) } })
    Dropdown(tr("Size limit"), LinkModel.pictureSizes(), f.size, { size -> set { it.copy(size = size) } }, disabled = d.tooLarge)
    if (f.bw) {
        LabeledSlider(tr("Threshold (less = more black)"), f.dark.toFloat(), DARK, shown = { "${it.toInt()} %" }) { v -> set { it.copy(dark = v.toInt()) } }
        FormSwitch { SwitchRow(tr("Clean"), tr(CLEAN_NOTE), f.clean) { on -> set { it.copy(clean = on) } } }
    } else {
        LabeledSlider(tr("Quality"), f.quality.toFloat(), 5f..100f, shown = { "${it.toInt()}" }) { v -> set { it.copy(quality = v.toInt()) } }
        FormSwitch { SwitchRow(tr("Greyscale"), tr("about a third smaller"), f.grey) { on -> set { it.copy(grey = on) } } }
    }
}

/** Room for a note of two lines, as Clean's is on a phone: the other codec's switch is as high. */
@Composable
private fun FormSwitch(content: @Composable () -> Unit) = Box(Modifier.fillMaxWidth().heightIn(min = 60.dp), contentAlignment = Alignment.CenterStart) { content() }

/** "about 40 s": the modem can change on the way. */
private fun about(s: Double): String = trf("about %s", if (s < 90) "${((s + 4) / 5).toInt() * 5} " + tr("s") else "${(s / 60 + 0.5).toInt()} " + tr("min"))

/** A field for words. On the PC as in Telegram (the author, 2026-12-26): Enter sends, Shift+Enter is a new line. On the phone
 *  Enter is a new line, the arrow (or a keyboard's Ctrl+Enter) sends. */
@Composable
private fun WordsField(words: String, onWords: (String) -> Unit, hint: String, maxLines: Int, modifier: Modifier, send: () -> Unit) {
    // (with the cursor: Compose gives Shift+Enter no meaning, so the new line is put there by us)
    var at by remember { mutableStateOf(TextFieldValue(words, TextRange(words.length))) }
    // (changed from outside: sent, another message to change, or cut to what fits)
    if (at.text != words) at = TextFieldValue(words, TextRange(minOf(at.selection.end, words.length).let { if (it == at.text.length) words.length else it }))
    fun set(v: TextFieldValue) { at = v; if (v.text != words) onWords(v.text) }
    OutlinedTextField(at, ::set, modifier.onPreviewKeyEvent { e ->
        val enter = e.key == Key.Enter || e.key == Key.NumPadEnter
        val line = enter && isDesktop && e.isShiftPressed && !e.isCtrlPressed
        val sends = enter && !line && (isDesktop || e.isCtrlPressed)
        if (e.type == KeyEventType.KeyDown) {
            if (line) at.selection.let { s -> set(TextFieldValue(at.text.replaceRange(s.min, s.max, "\n"), TextRange(s.min + 1))) }
            if (sends) send()
        }
        line || sends
    }, placeholder = { Text(hint) }, maxLines = maxLines)
}

/** How well the last reception was heard. */
private fun snr() = RxModel.status?.snrDb?.let { String.format(java.util.Locale.US, " · %.1f dB", it) } ?: ""

@Composable
private fun Head(ico: Ico, text: String) = Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
    Icon2(ico, color = tok().accent)
    Text(text, maxLines = 2, overflow = TextOverflow.Ellipsis)
}

private fun stateWords(l: LinkLine, here: Boolean): String = when (l.state) {
    "waiting" -> if (here && LinkModel.linked) tr("next") else tr("waits for a link")
    "sending" -> if (l.of > 0) trf("arrived %d %%", 100 * (l.of - l.missing) / l.of) else tr("sending")
    "delivered" -> tr("delivered")
    "coming" -> if (l.of > 0) "${100 * (l.of - l.missing) / l.of} %" else tr("coming")
    // (a text goes between two parts of it)
    "stopped" -> if (here && LinkModel.linked) tr("not whole: goes on in a moment") else tr("not whole: goes on at the next link")
    "failed" -> tr("not sent") + if (l.why.isNotEmpty() && l.why != tr("not sent")) ": ${l.why}" else ""
    else -> ""
}

/** What to send: without a link it waits for one. */
@Composable
private fun Write(t: Talk) {
    DraftSheet()
    PlaceSheet()
    fun send() { LinkModel.sendText(t.typed); t.typed = "" }
    (t.edits ?: t.answers)?.let { l ->
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Icon2(if (t.edits != null) Ico.Pen else Ico.Reply, color = tok().accent)
            Column(Modifier.weight(1f)) {
                Text(if (t.edits != null) tr("Changing the message") else tr("Reply to"), fontSize = 12.sp, color = tok().accent)
                Text(lineWords(l), fontSize = 13.sp, color = tok().muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Icon2(Ico.Close, Modifier.size(36.dp).clip(RoundedCornerShape(8.dp)).semantics { contentDescription = tr("Cancel") }.clickable { LinkModel.justWrite() }.padding(10.dp), tok().muted)
        }
    }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Box {
            var open by remember { mutableStateOf(false) }
            IconBtn(Ico.Clip, tr("Attach"), true) { open = true }
            DropdownMenu(open, { open = false }) {
                DropdownMenuItem({ Text(tr("Picture")) }, { open = false; LinkModel.pickPicture() }, leadingIcon = { Icon2(Ico.Img) })
                DropdownMenuItem({ Text(tr("File")) }, { open = false; LinkModel.pickFile() }, leadingIcon = { Icon2(Ico.File) })
                if (UiHooks.place != null) DropdownMenuItem({ Text(tr("My place")) }, { open = false; LinkModel.askPlace() }, leadingIcon = { Icon2(Ico.Pin) })
            }
        }
        WordsField(t.typed, { t.typed = it }, tr("Message"), 6, Modifier.weight(1f)) { if (t.typed.isNotBlank()) send() }
        IconBtn(Ico.Send, tr("Send the message"), t.typed.isNotBlank()) { send() }
    }
}

@Composable
private fun IconBtn(ico: Ico, name: String, enabled: Boolean, onClick: () -> Unit) {
    val t = tok()
    val shape = RoundedCornerShape(12.dp)
    Box(Modifier.size(48.dp).alpha(if (enabled) 1f else 0.45f).clip(shape).background(t.raised).border(1.dp, t.line, shape)
        .semantics { contentDescription = name }.clickable(enabled = enabled, onClick = onClick), contentAlignment = Alignment.Center) { Icon2(ico) }
}
