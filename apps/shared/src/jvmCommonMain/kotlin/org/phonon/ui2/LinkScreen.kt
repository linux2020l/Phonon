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
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.derivedStateOf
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
import androidx.compose.ui.graphics.Outline
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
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
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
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
        if (t.chosen.isEmpty()) TalkHead(t, wide) else ChosenBar(t)
        if (!wide && LinkModel.view.again && Talks.same(LinkModel.view.partner, t.name)) CallAgain()
        ClearQuestion()
        if (!wide) SignalLine()
        if (LinkModel.error.isNotEmpty() && !wide) Notice(LinkModel.error, bad = true)
        Talk(t, Modifier.weight(1f), wide)
        Write(t)
    }
}

@Composable
private fun Back(onClick: () -> Unit) = Icon2(Ico.Chev, Modifier.size(40.dp).clip(RoundedCornerShape(12.dp)).semantics { contentDescription = tr("Back") }
    .clickable(onClick = onClick).padding(10.dp).rotate(180f))

/** Our call is said and we are silent: once more, or no more. */
@Composable
private fun CallAgain() = Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
    Btn2(tr("Call again"), { LinkModel.callAgain() }, Modifier.weight(1f), BtnKind.Primary)
    Btn2(tr("Stop calling"), { LinkModel.end() }, Modifier.weight(1f), BtnKind.Stop)
}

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
            Text(if (with && v.state == "linked") liveWords() else if (with && v.state == "calling") tr(if (v.rung) "ringing there" else if (v.again) "no answer yet" else "calling") else if (with && v.state == "answering") tr("Connecting…") else if (with) tr("Saying goodbye…")
                else wayWords(t.way),
                style = monoStyle(12, color = if (!with) tok().muted else if (v.sending) tok().air else tok().ok), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        when {
            // (silent after a call: both buttons are under the name)
            with && (v.state == "ending" || wide || v.again) -> {}
            with -> Btn2(when (v.state) { "calling" -> tr("Stop calling"); "answering" -> tr("Cancel"); else -> tr("End the link") }, { LinkModel.end() }, small = true)
            v.state == "idle" -> Btn2(tr("Call"), { LinkModel.call(t.name, t.way ?: LinkModel.AIR) }, kind = BtnKind.Primary, small = true,
                enabled = SettingsStore.current.linkName.isNotBlank() && !RxModel.stopping)
        }
        Box {
            var menu by remember { mutableStateOf(false) }
            Icon2(Ico.More, Modifier.size(40.dp).clip(RoundedCornerShape(12.dp)).semantics { contentDescription = tr("More") }.clickable { menu = true }.padding(10.dp), tok().muted)
            DropdownMenu(menu, { menu = false }) {
                val last = t.lines.lastOrNull { !it.hidden && !it.note }
                DropdownMenuItem({ Text(tr("Choose messages")) }, { menu = false; last?.let { t.chosen = setOf(it.n) } }, enabled = last != null)
                DropdownMenuItem({ Text(tr("Clear the chat")) }, { menu = false; LinkModel.clearing = t }, enabled = t.lines.any { !it.hidden })
                DropdownMenuItem({ Text(tr("Delete the talk")) }, { menu = false; asks = true }, enabled = !with)
            }
        }
    }
    if (asks) Question(trf("Delete the talk with %s, with its pictures and files?", t.name), null, 0, { asks = false }) { asks = false; LinkModel.remove(t) }
}

/** The messages chosen: how many, and what can be done with them together. */
@Composable
private fun ChosenBar(t: Talk) {
    val clip = LocalClipboardManager.current
    val lines = t.lines.filter { it.n in t.chosen }
    val one = lines.singleOrNull()
    var asks by remember { mutableStateOf(false) }
    @Composable fun act(ico: Ico, name: String, f: () -> Unit) =
        Icon2(ico, Modifier.size(40.dp).clip(RoundedCornerShape(12.dp)).semantics { contentDescription = name }.clickable(onClick = f).padding(10.dp))
    fun over() { t.chosen = emptySet() }
    Row(Modifier.heightIn(min = 44.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        act(Ico.Close, tr("Cancel"), ::over)
        Text("${lines.size}", Modifier.weight(1f), fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
        if (one != null && canAnswer(one)) act(Ico.Reply, tr("Reply")) { over(); LinkModel.answerTo(one) }
        if (one != null && LinkModel.canChange(one)) act(Ico.Pen, tr("Edit")) { over(); LinkModel.change(one) }
        if (one != null && canSave(one)) act(Ico.Save, tr("Save as…")) { over(); LinkModel.saveAs(one) }
        val words = lines.filter { it.text.isNotEmpty() && it.kind != "file" }.joinToString("\n") { it.text }
        if (words.isNotEmpty()) act(Ico.Copy, tr("Copy")) {
            // (another program can hold the clipboard: no reason to fall)
            runCatching { clip.setText(AnnotatedString(words)) }.onFailure { LinkModel.trouble(tr("Not copied: the clipboard is busy")) }
            over()
        }
        act(Ico.Trash, tr("Delete")) { asks = true }
    }
    if (asks) DeleteQuestion(t, lines) { asks = false }
}

/** Messages away: here, or at the partner's too. */
@Composable
private fun DeleteQuestion(t: Talk, lines: List<LinkLine>, away: () -> Unit) =
    Question(if (lines.size == 1) tr("Delete the message?") else trf("Delete the messages: %d?", lines.size), if (lines.any(LinkModel::canDeleteThere)) trf("At %s too", t.name) else null, 0, away) { both ->
        away()
        LinkModel.delete(lines.mapTo(HashSet()) { it.n }, both)
    }

/** The whole chat: the button waits for 5 s, for there is no way back (the author, 2026-12-30). */
@Composable
private fun ClearQuestion() {
    val t = LinkModel.clearing ?: return
    Question(trf("Clear the chat with %s? All its messages, pictures and files are deleted.", t.name), trf("At %s too", t.name), CLEAR_WAITS_S, { LinkModel.clearing = null }) { both -> LinkModel.clear(t, both) }
}
private const val CLEAR_WAITS_S = 5

/** Yes or no; [also]: a tick beside it, off at first; the yes can be given after [wait] seconds. */
@Composable
private fun Question(words: String, also: String?, wait: Int, no: () -> Unit, yes: (Boolean) -> Unit) = Dialog(onDismissRequest = no) {
    var both by remember { mutableStateOf(false) }
    var left by remember { mutableStateOf(wait) }
    LaunchedEffect(Unit) { while (left > 0) { delay(1000); left-- } }
    Column(Modifier.widthIn(max = 420.dp).fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(tok().surface).padding(16.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
        Text(words, fontSize = 16.sp)
        if (also != null) Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp)).toggleable(both, role = Role.Checkbox) { both = it }.padding(vertical = 4.dp), verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Checkbox(both, null)
            Text(also)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Btn2(tr("Cancel"), no, Modifier.weight(1f))
            Btn2(if (left > 0) tr("Delete") + " ($left)" else tr("Delete"), { yes(both) }, Modifier.weight(1f), BtnKind.Stop, enabled = left == 0)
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
    "signal" -> tr("How it hears you")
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
                Text(if (v.rung) trf("Ringing at %s…", v.partner.ifEmpty { LinkModel.rang.ifEmpty { "?" } }) else if (v.again) tr("No answer yet")
                    else if (v.partner.isEmpty()) tr("Calling anybody…") else trf("Calling %s…", v.partner), fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
                if (v.again) CallAgain() else Btn2(tr("Stop calling"), { LinkModel.end() }, Modifier.fillMaxWidth(), BtnKind.Stop)
            }
            // (our answer is not a link yet: the caller may have given up, run 64)
            "answering" -> {
                Text(trf("Connecting to %s…", v.partner.ifEmpty { "?" }), fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
                if (v.answerWaits) Sub(tr("The answer goes after the next call: now it would sound over it."))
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
                    if (RxModel.byLink) Btn2(tr("Stop listening"), { RxModel.stop() }, Modifier.weight(1f), BtnKind.Stop)
                    else Btn2(tr("Wait for a call"), { RxModel.take(calls = true) { RxModel.listen(calls = true) } }, Modifier.weight(1f), BtnKind.Soft, enabled = s.linkName.isNotBlank())
                }
                if (LinkModel.said.isNotEmpty()) Text(LinkModel.said, fontSize = 15.sp)
                Sub(if (!RxModel.listening || s.linkName.isBlank()) tr("Not listening: nobody can call you")
                    else if (RxModel.forCalls) trf("Waiting for a call as %s: ", s.linkName) + waitWords(s.linkWaits)
                    else trf("The Receive tab is listening: you can be called as %s", s.linkName))
            }
        }
        if (LinkModel.error.isNotEmpty()) Notice(LinkModel.error, bad = true)
    }
}

private fun waitWords(kind: Int): String = if (kind < 0) tr("in every way") else wayWords(kind)

private fun wayWords(kind: Int?): String = when (kind) { LinkModel.RADIO -> tr("by radio"); LinkModel.ULTRA -> tr("by ultrasound"); else -> tr("through the air") }

/** Linked: what goes on now. */
private fun liveWords(): String {
    val v = LinkModel.view
    val i = v.incoming
    return when {
        v.sending -> tr("Sending") + " · " + LinkModel.onAir
        i != null && i.of > 0 && i.missing > 0 -> trf("Receiving: %d %%", 100 * (i.of - i.missing) / i.of) + " · " + i.modem + snr()
        i != null -> tr("Receiving") + " · " + i.modem + snr()
        else -> tr("Listening") + if (v.closesS > 0) " · " + trf("%s left", "%d:%02d".format(v.closesS / 60, v.closesS % 60)) else ""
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
        Labelled(tr("Close a silent link after")) {
            val radio = s.linkWay == LinkModel.RADIO
            Seg2(LinkModel.CLOSES.withIndex().filter { !radio || it.value > 0 }.map { (i, m) -> i to if (m == 0) tr("never") else "$m " + tr("min") },
                if (radio) minOf(s.linkCloses, LinkModel.CLOSES.size - 2) else s.linkCloses, { v -> set { it.copy(linkCloses = v) } })
        }
        Sub(tr("The shorter time of the two stations holds."))
        Labelled(tr("Wait for calls")) {
            Seg2(listOf(-1 to tr("In every way"), LinkModel.AIR to tr("Air"), LinkModel.RADIO to tr("Radio"), LinkModel.ULTRA to tr("Ultrasound")), s.linkWaits, { v -> set { it.copy(linkWaits = v) } })
        }
        Sub(tr("One way: less work for the device, and a call made another way is not heard."))
        // (by radio nothing goes out without the user's hand)
        if (s.linkWay != LinkModel.RADIO) Switch2(tr("Say that it rings"), tr("a call here is answered by a short sound at once: the caller knows that you are being called"), s.linkRings) { v ->
            set { it.copy(linkRings = v) }
        }
        if (s.linkWay != LinkModel.RADIO) Labelled(tr("Receipt that all has come")) {
            Seg2(listOf(5 to "0.9 " + tr("s"), 4 to "0.72 " + tr("s"), 0 to "1.4 " + tr("s")), s.linkReceipts, { v -> set { it.copy(linkReceipts = v) } })
        }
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
        LazyColumn(Modifier.fillMaxSize(), list) {
            itemsIndexed(lines, key = { _, l -> l.n }) { i, l ->
                Column(Modifier.padding(top = if (i == 0) 0.dp else if (together(lines[i - 1], l)) 2.dp else 8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    val d = day(l.at)
                    if (i == 0 || day(lines[i - 1].at) != d) Text(d, Modifier.fillMaxWidth(), fontSize = 13.sp, color = tok().muted, textAlign = TextAlign.Center)
                    val to = if (l.re != 0L) lines.indexOfFirst { it.n == l.re } else -1
                    Said(l, lines.getOrNull(to), { scope.launch { list.animateScrollToItem(to) } }, LinkModel.talk === t, wide, photo, if (wide) photo else photo + 100.dp, i == lines.size - 1 || !together(l, lines[i + 1]), t) { viewing = l.file }
                }
            }
        }
        Arrived(t, lines, list, Modifier.align(Alignment.TopCenter)) { to -> scope.launch { list.animateScrollToItem(to) } }
    }
    viewing?.let { path ->
        val f = File(path)
        PictureViewer(remember(path) { StorageModel.Item(f, StorageModel.Kind.Picture, f.lastModified(), f.length(), null) }, outbox = false) { viewing = null }
    }
}

/** Said one after another by one side: they stand close, and the last one has the tail. */
private fun together(a: LinkLine, b: LinkLine) = !a.note && !b.note && a.mine == b.mine && b.at - a.at < 5 * 60_000 && day(a.at) == day(b.at)

/** A picture or a file is whole above what is seen (its place was kept, and the talk went on under it): a tap goes to it. */
@Composable
private fun Arrived(t: Talk, lines: List<LinkLine>, list: LazyListState, modifier: Modifier, go: (Int) -> Unit) {
    var came by remember(t) { mutableStateOf<Long?>(null) }
    LaunchedEffect(t, list) {
        var open = emptySet<Long>()
        snapshotFlow { t.lines.filter { !it.mine && (it.kind == "picture" || it.kind == "file") }.map { it.n to it.state } }.collect { now ->
            now.lastOrNull { it.second.isEmpty() && it.first in open }?.let { came = it.first }
            open = now.filter { it.second.isNotEmpty() }.mapTo(HashSet()) { it.first }
        }
    }
    val at = came?.let { n -> lines.indexOfFirst { it.n == n } } ?: return
    val above by remember(at) { derivedStateOf { at < list.firstVisibleItemIndex } }
    LaunchedEffect(at, above) { if (at < 0 || !above) came = null }
    if (at < 0 || !above) return
    val c = tok()
    Row(modifier.padding(top = 6.dp).clip(CircleShape).background(c.accent).clickable { came = null; go(at) }.padding(horizontal = 14.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Icon2(Ico.Chev, Modifier.size(16.dp).rotate(-90f), c.onAccent)
        Text(tr(if (lines[at].kind == "picture") "Picture received" else "File received"), color = c.onAccent, fontWeight = FontWeight.SemiBold)
    }
}

/** A line and what can be done with it: a tap opens the menu, on a PC the right button (the left one selects words there); a picture opens by a
 *  tap. A long touch chooses it, and then a tap chooses more, as in Telegram: what a picture's menu has is in the bar over the talk. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Said(l: LinkLine, to: LinkLine?, onQuote: () -> Unit, here: Boolean, wide: Boolean, w: Dp, h: Dp, tail: Boolean, t: Talk, onOpen: () -> Unit) {
    if (l.note) return Line(l, null, {}, here, false, w, h, false, Modifier, onOpen)
    val choosing = t.chosen.isNotEmpty()
    val chosen = l.n in t.chosen
    fun choose() { t.chosen = if (chosen) t.chosen - l.n else t.chosen + l.n }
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
    }.combinedClickable(onLongClickLabel = tr("Choose the message"), onLongClick = ::choose,
        onClickLabel = if (opens) tr("Open") else null, onClick = { if (opens) onOpen() else if (!wide) menu = true })
    // a swipe to the left answers it, as in Telegram (on a PC the mouse selects words there: the menu)
    var pulled by remember { mutableFloatStateOf(0f) }
    val far = with(LocalDensity.current) { SWIPE.toPx() }
    val swipe = if (wide || !canAnswer(l)) Modifier else Modifier.draggable(rememberDraggableState { pulled = (pulled + it).coerceIn(-far * 1.3f, 0f) }, Orientation.Horizontal,
        onDragStopped = { if (pulled <= -far) LinkModel.answerTo(l); pulled = 0f })
    Box(Modifier.fillMaxWidth().background(if (chosen) tok().accent.copy(alpha = 0.18f) else Color.Transparent).then(if (choosing) Modifier else swipe), contentAlignment = if (l.mine) Alignment.TopEnd else Alignment.TopStart) {
        if (pulled < 0) Icon2(Ico.Reply, Modifier.align(Alignment.CenterEnd).padding(end = 12.dp).size(24.dp).alpha(minOf(1f, -pulled / far)), color = if (pulled <= -far) tok().accent else tok().muted)
        Box(Modifier.offset { IntOffset(pulled.roundToInt(), 0) }) { Line(l, to, onQuote, here, wide, w, h, tail, taps, onOpen) }
        Box(Modifier.align(if (l.mine) Alignment.BottomEnd else Alignment.BottomStart)) { LineMenu(l, menu, { deleting = true }, ::choose) { menu = false } }
        // (over the line: nothing in it is tapped while messages are being chosen)
        if (choosing) Box(Modifier.matchParentSize().semantics { contentDescription = tr("Choose the message"); selected = chosen }.clickable(onClick = ::choose))
    }
    if (deleting) DeleteQuestion(t, listOf(l)) { deleting = false }
}

/** So far a message is pulled to be answered. */
private val SWIPE = 56.dp

/** A picture or a file of the partner's that is here. */
private fun canSave(l: LinkLine) = !l.mine && l.file.isNotEmpty() && l.state.isEmpty()

/** There is something to answer: not a part of a message. */
private fun canAnswer(l: LinkLine) = l.state !in setOf("coming", "stopped", "soon") && l.kind != "signal"

@Composable
private fun LineMenu(l: LinkLine, open: Boolean, onDelete: () -> Unit, onChoose: () -> Unit, away: () -> Unit) {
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
        if (l.state == "failed") item(tr("Send again"), Ico.Send) { LinkModel.again(l) }
        item(tr("Choose"), Ico.Check, onChoose)
        when {
            l.state == "coming" -> {}
            goes -> item(if (l.state == "sending") tr("Stop sending") else tr("Do not send"), Ico.Close) { LinkModel.drop(l) }
            else -> item(tr("Delete"), Ico.Trash, onDelete)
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
private fun Line(l: LinkLine, to: LinkLine?, onQuote: () -> Unit, here: Boolean, wide: Boolean, w: Dp, h: Dp, tail: Boolean, taps: Modifier, onOpen: () -> Unit) {
    val t = tok()
    if (l.note) {
        Text("${l.time}  ${l.text}", Modifier.fillMaxWidth().padding(horizontal = 8.dp), fontSize = 13.sp, color = t.muted)
        return
    }
    val shape = RoundedCornerShape(16.dp)
    val photo = l.kind == "picture" && l.size.all { it > 0 }
    Row(Modifier.fillMaxWidth(), horizontalArrangement = if (l.mine) Arrangement.End else Arrangement.Start) {
        if (photo && !l.mine) Spacer(Modifier.width(TAIL))
        if (photo) {
            val size = photoSize(l.size[0], l.size[1], w, h)
            Column(Modifier.width(size.width).clip(shape).background(if (l.mine) t.accentSoft else t.surface).then(taps)) {
                if (to != null) Box(Modifier.padding(8.dp)) { Quote(to, onQuote) }
                var how by remember { mutableStateOf(false) }
                Photo(l, here, size) { how = !how }
                if (how) Box(Modifier.padding(horizontal = 10.dp, vertical = 6.dp)) { HowItCame(l) }
                if (l.state == "coming" || l.state == "sending") Box(Modifier.padding(start = 10.dp, end = 10.dp, top = 6.dp)) { Packets(l) }
                if (l.text.isNotEmpty()) Box(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 7.dp)) { WordsAndFoot(l.text, wide) { Foot(l, here) { how = !how } } }
                if (l.state == "failed") Box(Modifier.padding(8.dp)) { Again(l) }
            }
            if (l.mine) Spacer(Modifier.width(TAIL))
        } else Column(Modifier.widthIn(min = 72.dp, max = if (wide) 460.dp else 330.dp).clip(Bubble(l.mine, tail)).background(if (l.mine) t.accentSoft else t.surface)
            .then(taps).padding(start = if (l.mine) 12.dp else 12.dp + TAIL, end = if (l.mine) 12.dp + TAIL else 12.dp, top = 7.dp, bottom = 7.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            if (to != null) Quote(to, onQuote)
            val place = if (l.kind == "text") Place.of(l.text) else null
            when (l.kind) {
                "text" -> place?.let { PlaceCard(it, l.mine) }
                "signal" -> { Head(Ico.Wave, tr("How it hears you")); Text(l.text, fontSize = 14.sp) }
                "picture" -> Head(Ico.Img, l.text.ifEmpty { tr("Picture") })
                else -> Head(Ico.File, l.text.ifEmpty { tr("A message or a file is coming") })
            }
            if (l.kind == "file" && canSave(l)) Btn2(tr("Save as…"), { LinkModel.saveAs(l) }, Modifier.fillMaxWidth())
            var how by remember { mutableStateOf(false) }
            if (l.state == "coming" || l.state == "sending" && l.of > 0) Packets(l)
            else if (how) HowItCame(l)
            if (l.kind == "text" && place == null) WordsAndFoot(l.text, wide) { Foot(l, here) { how = !how } } else Box(Modifier.align(Alignment.End)) { Foot(l, here) { how = !how } }
            if (l.state == "failed") Again(l)
        }
    }
}

/** So far the tail of a message's shape sticks out; every line leaves it room, so all of them stand in one column. */
private val TAIL = 7.dp

/** A message's shape, as Telegram has it (the author's example, 2026-12-30): round, with a tail at the outer corner of the last one in a row. */
private class Bubble(private val mine: Boolean, private val tail: Boolean) : Shape {
    override fun createOutline(size: Size, layoutDirection: LayoutDirection, density: Density): Outline = with(density) {
        val out = TAIL.toPx()
        val r = minOf(17.dp.toPx(), size.height / 2)
        // (as for ours, the tail on the right; the partner's is its mirror)
        val x = { v: Float -> if (mine) v else size.width - v }
        val right = size.width - out
        val h = size.height
        Outline.Generic(Path().apply {
            moveTo(x(r), 0f)
            lineTo(x(right - r), 0f)
            quadraticTo(x(right), 0f, x(right), r)
            if (tail) {
                lineTo(x(right), h - r)
                quadraticTo(x(right), h - out * 0.6f, x(size.width), h)
                lineTo(x(right - r * 0.4f), h)
            } else {
                lineTo(x(right), h - r)
                quadraticTo(x(right), h, x(right - r), h)
            }
            lineTo(x(r), h)
            quadraticTo(x(0f), h, x(0f), h - r)
            lineTo(x(0f), r)
            quadraticTo(x(0f), 0f, x(r), 0f)
            close()
        })
    }
}

/** The words, and when and how they went at the end of their last row if there is room, else under them. */
@Composable
private fun WordsAndFoot(text: String, wide: Boolean, foot: @Composable () -> Unit) {
    val rows = remember { arrayOfNulls<TextLayoutResult>(1) }
    Layout({
        val words = @Composable { Text(text, fontSize = 16.sp, onTextLayout = { rows[0] = it }) }
        // (on a PC a part of the words can be selected; on a phone a touch is the menu's)
        if (wide) SelectionContainer { words() } else Box { words() }
        Box { foot() }
    }) { (w, f), c ->
        val free = c.copy(minWidth = 0, minHeight = 0)
        val under = f.measure(free)
        val words = w.measure(free)
        val last = rows[0]?.run { getLineRight(lineCount - 1).roundToInt() } ?: words.width
        val beside = last + 10.dp.roundToPx() + under.width
        val fits = beside <= c.maxWidth
        val width = maxOf(words.width, if (fits) beside else under.width, c.minWidth)
        val height = if (fits) maxOf(words.height, under.height) else words.height + under.height
        layout(width, height) { words.place(0, 0); under.place(width - under.width, height - under.height) }
    }
}

/** The partner did not answer for it, or it could not be made ready: once more as it is. */
@Composable
private fun Again(l: LinkLine) = Btn2(tr("Send again"), { LinkModel.again(l) }, Modifier.fillMaxWidth(), small = true, icon = Ico.Send)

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
        Text(footWords(l, here), Modifier.weight(1f, fill = false).showsHow(l, onHow), style = monoStyle(11, color = if (l.state == "failed") t.bad else t.muted))
        Ticks(l, t.muted, t.ok)
        TakeBack(l, t.muted)
    }
}

private fun footWords(l: LinkLine, here: Boolean) = listOf(if (l.edited) tr("edited") else "", l.modem, stateWords(l, here), l.time).filter { it.isNotEmpty() }.joinToString(" · ")

/** One: it was sent, the partner has not answered yet; two: the partner has it. */
@Composable
private fun Ticks(l: LinkLine, sent: Color, here: Color) {
    val n = if (!l.mine) 0 else if (l.state == "delivered") 2 else if (l.state == "sending" && l.packets == 0 && !LinkModel.view.sending) 1 else 0
    if (n == 0) return
    val name = if (n == 2) tr("delivered") else tr("sent")
    Canvas(Modifier.size(if (n == 2) 17.dp else 12.dp, 11.dp).semantics { contentDescription = name }) {
        for (i in 0 until n) {
            val x = i * 5.dp.toPx()
            val p = Path().apply { moveTo(x + 1.dp.toPx(), size.height * 0.55f); lineTo(x + 4.dp.toPx(), size.height * 0.88f); lineTo(x + 11.dp.toPx(), size.height * 0.12f) }
            drawPath(p, if (n == 2) here else sent, style = Stroke(1.6.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round))
        }
    }
}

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
            else withContext(ThumbCache.dispatcher) { runCatching { ThumbCache.preview(File(l.file), LinkModel.PHOTO_PX) }.getOrNull() }
    }
    val p = l.picture ?: kept
    Box(Modifier.size(size).background(tok().raised)) {
        if (p != null) Image(p, l.text.ifEmpty { tr("Picture") }, Modifier.matchParentSize(), contentScale = ContentScale.Crop)
        else Box(Modifier.matchParentSize(), contentAlignment = Alignment.Center) { Head(Ico.Img, if (l.state == "coming" || l.state == "soon") tr("A picture is coming") else tr("Picture")) }
        if (l.state == "coming" && p != null) FrontLine(Modifier.matchParentSize())
        if (l.text.isEmpty()) Row(Modifier.align(Alignment.BottomEnd).padding(6.dp).clip(RoundedCornerShape(10.dp)).background(Color(0x99000000)).showsHow(l, onHow)
            .padding(horizontal = 8.dp, vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(footWords(l, here), style = monoStyle(11, color = if (l.state == "failed") Color(0xFFFF9A8F) else Color.White))
            Box(Modifier.padding(start = 6.dp)) { Ticks(l, Color.White, Color(0xFF8BE0A4)) }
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

private fun stateWords(l: LinkLine, here: Boolean): String = if (LinkModel.leaving(l)) (if (here && LinkModel.linked) tr("deleting…") else tr("goes away at the next link")) else when (l.state) {
    "waiting" -> if (here && LinkModel.linked) tr("next") else tr("waits for a link")
    "sending" -> if (l.of > 0) trf("arrived %d %%", 100 * (l.of - l.missing) / l.of) else tr("sending")
    // (the two ticks say it)
    "delivered" -> ""
    "soon" -> tr("after the messages")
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
    val commands = if (t.edits == null) LinkModel.Command.like(t.typed) else emptyList()
    fun send() {
        // (the first of the list is put into the field; whole, it is run)
        if (commands.isNotEmpty() && LinkModel.Command.of(t.typed.trim()) == null) { t.typed = commands.first().word; return }
        val s = t.typed
        t.typed = ""
        LinkModel.sendText(s)
    }
    if (commands.isNotEmpty()) Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(tok().surface).border(1.dp, tok().line, RoundedCornerShape(12.dp))) {
        commands.forEach { c ->
            Row(Modifier.fillMaxWidth().clickable { t.typed = ""; LinkModel.sendText(c.word) }.padding(horizontal = 14.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(c.word, style = monoStyle(14, color = tok().accent))
                Text(tr(c.what), Modifier.weight(1f), fontSize = 13.sp, color = tok().muted, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
        }
    }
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
