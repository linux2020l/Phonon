package org.phonon.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.items as gridItems
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.role
import org.phonon.app.ThumbCache
import org.phonon.ui2.BtnKind
import org.phonon.ui2.Btn2
import org.phonon.ui2.Ico
import org.phonon.ui2.Menu2
import org.phonon.ui2.MenuItem2
import org.phonon.ui2.Icon2
import org.phonon.ui2.Seg2
import org.phonon.ui2.Sub
import org.phonon.ui2.monoStyle
import org.phonon.ui2.tok
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/** Storage's inner tabs. Keys moved here from the bottom bar (the author, 2026-12-20). */
enum class StorageTab(val title: String) { Received("Received"), ToSend("To send"), Recordings("Recordings"), Keys("Keys") }

/** Outside the composition: another screen can open Storage on a tab (a signed message's
 *  "Trust this key" ... ), and the tab stays when the user comes back. */
object StorageNav {
    var tab by mutableStateOf(StorageTab.Received)
    /** How many times a list went back to its top (a new order, filter or view; the tests read it). */
    var scrollResets = 0
}

/**
 * Storage (the author, 2026-12-20; UA "Сховище"): what was received, the recordings, the
 * keys. A phone: one list, a tapped card opens in place (its preview and actions); a wide
 * window: the list on the left, the chosen item on the right.
 */
@Composable
fun StorageScreen(wide: Boolean) {
    val m = StorageModel
    // read again on opening, and after each reception (RxModel.saved grows)
    LaunchedEffect(RxModel.saved.size) { m.refresh() }
    Column(Modifier.fillMaxSize().padding(horizontal = 12.dp).padding(top = 10.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Seg2(StorageTab.entries.map { it to tr(it.title) }, StorageNav.tab, { StorageNav.tab = it; m.say("") },
            Modifier.widthIn(max = 720.dp), small = true)
        Box(Modifier.weight(1f).fillMaxWidth()) {
            when (StorageNav.tab) {
                StorageTab.Received -> Received(wide)
                StorageTab.ToSend -> ToSend(wide)
                StorageTab.Recordings -> Recordings(wide)
                StorageTab.Keys -> KeysScreen(wide)
            }
        }
    }
}

private val stampFormat = SimpleDateFormat("yyyy-MM-dd HH:mm", Locale.US)
private fun stamp(t: Long): String = synchronized(stampFormat) { stampFormat.format(Date(t)) }

// ------------------------------------------------------------------ Received

@Composable
private fun Received(wide: Boolean) = ItemsTab(wide, StorageModel.received, outbox = false)

/** Files kept for later (Transmit's "Keep for later", a received item's "To send"). */
@Composable
private fun ToSend(wide: Boolean) = ItemsTab(wide, StorageModel.outbox, outbox = true)

/** The list of one folder with its filters and the chosen item: Received and To send are the
 *  same screen over two folders (the actions differ; To send also has "Add"). */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ItemsTab(wide: Boolean, all: List<StorageModel.Item>, outbox: Boolean) {
    val m = StorageModel
    var kind by rememberSaveable { mutableStateOf<StorageModel.Kind?>(null) }
    var sort by rememberSaveable { mutableStateOf(StorageModel.Sort.Newest) }
    var partial by rememberSaveable { mutableStateOf(false) }
    var chosen by rememberSaveable { mutableStateOf<String?>(null) }      // a file's path
    var viewing by rememberSaveable { mutableStateOf<String?>(null) }     // the picture open full-screen
    // the files picked by a long press (paths); it lives with this tab, so another tab starts clean
    var sel by remember { mutableStateOf(setOf<String>()) }
    val grid = SettingsStore.current.storageView == "grid"
    val dir = if (outbox) m.outboxDir else RxModel.receivedDir
    val shown = remember(all, kind, sort, partial) { StorageModel.shown(all, kind, sort, partial) }
    val pick = shown.firstOrNull { it.file.path == chosen }
    // (a file that left the folder drops out of the selection)
    val picked = all.filter { it.file.path in sel }
    // the talks of the two-way link, each as one entry: its pictures and files are in their context there
    // (the author, 2026-12-25)
    val talks = if (outbox || kind != null || partial) emptyList() else Talks.all
    val listState = rememberLazyListState()
    val gridState = rememberLazyGridState()
    // a new order, filter or view starts at the top: the old position showed the middle of a
    // different list (found on the phone walk, 2026-12-20)
    LaunchedEffect(kind, sort, partial, grid) {
        if (grid) gridState.scrollToItem(0) else listState.scrollToItem(0)
        StorageNav.scrollResets++
    }
    fun toggle(path: String) { sel = if (path in sel) sel - path else sel + path }
    fun tap(it: StorageModel.Item) {
        // picking: a tap toggles; else it opens
        if (sel.isNotEmpty()) toggle(it.file.path)
        else if (grid && !wide && it.kind == StorageModel.Kind.Picture) viewing = it.file.path
        else chosen = if (it.file.path == chosen) null else it.file.path
    }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        // one bar height for both, so the list does not jump when picking starts
        Box(Modifier.fillMaxWidth().height(BAR_H), contentAlignment = Alignment.CenterStart) {
            if (picked.isNotEmpty()) SelectBar(picked.size, picked.map { it.file }, canSend = true, compact = !wide, { sel = emptySet() }) {
                // (one queue add: the chosen ones in the order of the list)
                TxQueue.add(shown.filter { it.file.path in sel }.map { StorageModel.incoming(it.file) })
                m.say(TxQueue.note.ifEmpty { tr("Added to the queue") }, bad = TxQueue.note.isNotEmpty())
                sel = emptySet()
            }
            else Filters(!wide, all, kind, partial, { kind = it; partial = false }, { partial = it; if (it) kind = null }, sort, { sort = it },
                grid, { v -> SettingsStore.update { s -> s.copy(storageView = v) } })
        }
        if (outbox) Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Btn2(tr("Add"), { m.addFromPicker() }, icon = Ico.Plus, small = true)
            Sub(tr("your own files from the gallery or a folder"), Modifier.weight(1f))
        }
        NoteLine()
        if (all.isEmpty() && talks.isEmpty()) {
            Sub(if (outbox) trf("Nothing waiting to be sent. Use Keep for later on the Transmit screen, or To send on a received item. Kept in %s", dir.path)
                else trf("Nothing received yet. Pictures, messages, files and voice messages are saved in %s", dir.path))
            return@Column
        }
        Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            if (grid) LazyVerticalGrid(GridCells.Adaptive(if (wide) 120.dp else 100.dp), Modifier.weight(1f).fillMaxSize(), gridState,
                horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                gridItems(talks, key = { "talk " + it.dir.path }, span = { GridItemSpan(maxLineSpan) }) { TalkEntry(it) }
                gridItems(shown, key = { it.file.path }) { it ->
                    GridCell(it, it.file.path == chosen && sel.isEmpty(), it.file.path in sel,
                        onLong = { toggle(it.file.path) }) { tap(it) }
                }
                item(span = { GridItemSpan(maxLineSpan) }) { Sub(trf("In %s", dir.path), Modifier.padding(vertical = 6.dp), mono = true) }
            }
            else LazyColumn(Modifier.weight(1f).fillMaxSize(), state = listState, verticalArrangement = Arrangement.spacedBy(6.dp)) {
                items(talks, key = { "talk " + it.dir.path }) { TalkEntry(it) }
                items(shown, key = { it.file.path }) { it ->
                    val open = it.file.path == chosen
                    val on = it.file.path in sel
                    ItemCard(it, open && !wide && sel.isEmpty(), open && sel.isEmpty(), outbox, on,
                        onLong = { toggle(it.file.path) }, onOpen = { viewing = it.file.path }) { tap(it) }
                }
                item { Sub(trf("In %s", dir.path), Modifier.padding(vertical = 6.dp), mono = true) }
            }
            // the PC: the chosen one beside the list, as large as its half of the window
            if (wide) Column(Modifier.weight(1f).fillMaxSize().verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (pick == null) Sub(tr("Choose an item on the left: its preview and what to do with it come here."))
                else Detail(pick, big = true, outbox, onOpen = { viewing = pick.file.path }) { chosen = null }
            }
        }
    }
    // the phone's grid has no room for a card in place: a non-picture opens in a card of its own
    if (grid && !wide && pick != null && sel.isEmpty() && pick.kind != StorageModel.Kind.Picture) {
        androidx.compose.ui.window.Dialog(onDismissRequest = { chosen = null }) {
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(tok().surface).padding(14.dp)
                .verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                ItemInfo(pick, tok().fg, tok().muted, receiverLines = 3)
                Detail(pick, big = false, outbox, onOpen = {}) { chosen = null }
            }
        }
    }
    all.firstOrNull { it.file.path == viewing && it.kind == StorageModel.Kind.Picture }?.let {
        PictureViewer(it, outbox) { viewing = null }
    }
}

/** A talk in the list: what it holds; a tap opens it on the Link screen. */
@Composable
private fun TalkEntry(t: Talk) {
    val bytes by produceState(-1L, t.dir, t.lines.size) { value = withContext(Dispatchers.IO) { Talks.bytes(t) } }
    val words = listOf(trf("messages: %d", t.lines.count { it.kind != "note" }), trf("pictures: %d", t.lines.count { it.kind == "picture" }),
        if (bytes >= 0) StorageModel.size(bytes) else "").filter { it.isNotEmpty() }.joinToString(" · ")
    org.phonon.ui2.TalkRow(t, false, words) {
        org.phonon.ui2.LinkNav.channel = false
        LinkModel.open(t)
        AppNav.screen = Screen.Link
    }
}

private val BAR_H = 40.dp

/** All / Pictures / Messages / Files / Voice with their counts; then, apart (a divider, no chip
 *  look), the order (a tap turns it) and the List | Grid switch. The chips scroll in a row of
 *  their own: the order never covers one (it hid "Messages" and "Partial" on the phone). */
@Composable
private fun Filters(compact: Boolean, all: List<StorageModel.Item>, kind: StorageModel.Kind?, partial: Boolean,
                    onKind: (StorageModel.Kind?) -> Unit, onPartial: (Boolean) -> Unit,
                    sort: StorageModel.Sort, onSort: (StorageModel.Sort) -> Unit,
                    grid: Boolean, onView: (String) -> Unit) {
    val t = tok()
    val counts = remember(all) { all.groupingBy { it.kind }.eachCount() }
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        // the choices: All, each kind with something in it (a kind with nothing in it is not
        // offered: it would show an empty list), Partial (kept to be filled in by the next
        // transmission) if any
        val np = all.count { !it.complete }
        val choices = buildList {
            add(Triple(trf("All %d", all.size), kind == null && !partial) { onKind(null) })
            StorageModel.Kind.entries.forEach { k ->
                val n = counts[k] ?: 0
                if (n > 0 || kind == k) add(Triple("${tr(k.label)} $n", kind == k) { onKind(k) })
            }
            if (np > 0 || partial) add(Triple("${tr("Partial")} $np", partial) { onPartial(!partial) })
        }
        if (compact) {
            // the phone: one button with the choice shown, the rest in a menu (the author,
            // 2026-12-21: the chips' row did not fit; the PC keeps the chips, it has the room)
            var open by remember { mutableStateOf(false) }
            Box(Modifier.weight(1f)) {
                val cur = choices.firstOrNull { it.second }?.first ?: choices.first().first
                Menu2(open, { open = false }, choices.map { (label, on, pick) -> MenuItem2(label, selected = on) { if (!on) pick() } }) {
                    Row(Modifier.heightIn(min = 34.dp).clip(RoundedCornerShape(17.dp)).background(t.accentSoft)
                        .clickable(onClickLabel = tr("Choose what to show")) { open = true }.padding(horizontal = 12.dp),
                        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text("$cur ▾", fontSize = 13.sp, fontWeight = FontWeight.SemiBold, color = t.fg, maxLines = 1, softWrap = false)
                    }
                }
            }
        } else Row(Modifier.weight(1f).horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            choices.forEach { (label, on, pick) -> Chip(label, on, pick) }
        }
        Box(Modifier.padding(horizontal = 6.dp).width(1.dp).height(24.dp).background(t.line))
        val next = StorageModel.Sort.entries[(sort.ordinal + 1) % StorageModel.Sort.entries.size]
        Row(Modifier.heightIn(min = BAR_H).clip(RoundedCornerShape(8.dp))
            .clickable(onClickLabel = trf("Sort: %s", tr(next.label))) { onSort(next) }.padding(horizontal = 6.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            Icon2(Ico.Sort, Modifier.size(16.dp), t.accent)
            Text(tr(sort.label) + if (sort == StorageModel.Sort.Oldest) " ↑" else " ↓", fontSize = 13.sp, color = t.accent,
                fontWeight = FontWeight.SemiBold, maxLines = 1, softWrap = false)
        }
        // ONE toggle (was two buttons, 68 dp: the chips got 34 dp back on a 420 dp phone). Like
        // Files and Photos on Android it shows the icon of the view a tap switches TO (a grid
        // while the list is shown), and says so to the screen reader ("Grid" / "List").
        val to = if (grid) "list" else "grid"
        ViewButton(if (grid) Ico.Rows else Ico.Grid, tr(if (grid) "List" else "Grid")) { onView(to) }
    }
}

@Composable
private fun ViewButton(ico: Ico, desc: String, onClick: () -> Unit) {
    val t = tok()
    Box(Modifier.size(width = 36.dp, height = 34.dp).clip(RoundedCornerShape(10.dp))
        .clickable(onClickLabel = desc, onClick = onClick).semantics { contentDescription = desc },
        contentAlignment = Alignment.Center) {
        Icon2(ico, Modifier.size(18.dp), t.accent)
    }
}

@Composable
private fun Chip(text: String, on: Boolean, onClick: () -> Unit) {
    val t = tok()
    val shape = RoundedCornerShape(50)
    Box(Modifier.heightIn(min = 34.dp).clip(shape).background(if (on) t.accentSoft else t.raised)
        .border(1.dp, if (on) t.accent else t.line, shape).clickable(onClick = onClick)
        .padding(horizontal = 12.dp, vertical = 7.dp), contentAlignment = Alignment.Center) {
        Text(text, fontSize = 13.sp, color = if (on) t.fg else t.muted, maxLines = 1, softWrap = false,
            fontWeight = if (on) FontWeight.SemiBold else FontWeight.Normal)
    }
}

/** What the last action did (or why it could not): one line, kept until the next. */
@Composable
private fun NoteLine() {
    val m = StorageModel
    if (m.note.isNotEmpty()) Text(m.note, fontSize = 13.sp, color = if (m.noteBad) tok().bad else tok().ok, maxLines = 2)
}

/** The name, then time · size · (a picture) its pixels · partial %, the modem and code with the
 *  SNR, the signer (a card, the viewer). [showDims] false: the caller shows the pixels itself.
 *  [short]: a closed card, [StorageModel.title] instead of the whole file name (one line both). */
@Composable
internal fun ItemInfo(it: StorageModel.Item, fg: Color, muted: Color, receiverLines: Int, showName: Boolean = true,
                      showDims: Boolean = true, short: Boolean = false) {
    val t = tok()
    val dims = if (showDims) pictureSize(it) else null
    Column(verticalArrangement = Arrangement.spacedBy(1.dp)) {
        // one line, the middle cut (the end says modem and complete / partial); never wrapped mid-word
        if (showName) Text(if (short) StorageModel.title(it.name, it.kind) else it.name, style = monoStyle(12, color = fg), maxLines = 1, softWrap = false,
            overflow = TextOverflow.MiddleEllipsis)
        // (a partial one: this line in amber and a badge on its thumb; the word did not fit on a phone)
        Text(stamp(it.time) + " · " + StorageModel.size(it.bytes) + (dims?.let { d -> " · " + StorageModel.dims(d) } ?: ""),
            style = monoStyle(11, color = if (it.complete) muted else t.warn), maxLines = 1)
        val meta = it.meta
        val line = meta?.line?.let(StorageModel::shortLine) ?: ""
        if (meta != null && (line.isNotEmpty() || meta.snrDb != null)) Text(
            listOfNotNull(line.takeIf { l -> l.isNotEmpty() }, meta.snrDb?.let { s -> String.format(Locale.US, "%.1f dB", s) })
                .joinToString(" · "), style = monoStyle(11, color = muted), maxLines = receiverLines, overflow = TextOverflow.Ellipsis)
        if (meta != null && meta.signer.isNotEmpty()) Signer(meta)
    }
}

/** A picture's upright size (w, h), read off the UI thread (in memory at once when known); null
 *  for any other kind and until it is read. */
@Composable
internal fun pictureSize(it: StorageModel.Item): Pair<Int, Int>? {
    if (it.kind != StorageModel.Kind.Picture) return null
    val s by produceState(ThumbCache.peekSize(it.file), it.file.path, it.time) {
        if (value == null) value = withContext(ThumbCache.dispatcher) { runCatching { ThumbCache.size(it.file) }.getOrNull() }
    }
    return s
}

/** A card: thumb or kind icon, name, time · size · partial %, the receiver's line, the signer. */
@Composable
@OptIn(ExperimentalFoundationApi::class)
private fun ItemCard(it: StorageModel.Item, expanded: Boolean, chosen: Boolean, outbox: Boolean, selected: Boolean,
                     onLong: () -> Unit, onOpen: () -> Unit, onTap: () -> Unit) {
    val t = tok()
    val shape = RoundedCornerShape(12.dp)
    Column(Modifier.fillMaxWidth().clip(shape).background(if (selected) t.accentSoft else t.surface)
        .border(if (selected) 2.dp else 1.dp, if (chosen || selected) t.accent else t.line, shape)
        .combinedClickable(onLongClickLabel = tr("Choose several"), onLongClick = onLong, onClick = onTap).padding(8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp)) {
        // a message's text read while its card is on the screen, for its opening (MessageText)
        if (it.kind == StorageModel.Kind.Message) LaunchedEffect(it.file.path, it.time) {
            withContext(Dispatchers.IO) { MessageText.load(it.file, it.time) }
        }
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Box { Thumb(it, 72); if (!it.complete) PartBadge(it, Modifier.align(Alignment.TopStart)) }
            // (an opened card shows the receiver's line on two lines: it was cut)
            Box(Modifier.weight(1f)) { ItemInfo(it, t.fg, t.muted, receiverLines = if (expanded || chosen) 2 else 1,
                short = !expanded && !chosen) }
            if (selected) Icon2(Ico.Check, Modifier.size(24.dp), t.accent)
        }
        if (expanded) Detail(it, big = false, outbox, onOpen) { }
    }
}

/** A grid tile: a square thumb (cropped) or the kind's icon with the name; a partial one has a
 *  badge, a picked one a tint and a check mark. */
@Composable
@OptIn(ExperimentalFoundationApi::class)
private fun GridCell(it: StorageModel.Item, chosen: Boolean, selected: Boolean, onLong: () -> Unit, onTap: () -> Unit) {
    val t = tok()
    val shape = RoundedCornerShape(10.dp)
    Box(Modifier.fillMaxWidth().aspectRatio(1f).clip(shape).background(t.raised)
        .border(if (selected || chosen) 2.dp else 1.dp, if (selected || chosen) t.accent else t.line, shape)
        .combinedClickable(onLongClickLabel = tr("Choose several"), onLongClick = onLong, onClick = onTap)
        .semantics { contentDescription = it.name }) {
        ThumbBox(it, Modifier.fillMaxSize(), 40, round = false)
        if (it.kind != StorageModel.Kind.Picture) Text(StorageModel.title(it.name, it.kind), Modifier.align(Alignment.BottomCenter)
            .fillMaxWidth().padding(horizontal = 4.dp, vertical = 3.dp), style = monoStyle(10, color = t.muted), maxLines = 1,
            softWrap = false, overflow = TextOverflow.MiddleEllipsis, textAlign = androidx.compose.ui.text.style.TextAlign.Center)
        // a picture's pixels in the corner (the author, 2026-12-21), on a dark patch to read on any picture
        pictureSize(it)?.let { d ->
            Text(StorageModel.dims(d), Modifier.align(Alignment.BottomEnd).padding(4.dp).clip(RoundedCornerShape(4.dp))
                .background(Color(0xB0000000)).padding(horizontal = 4.dp, vertical = 1.dp),
                style = monoStyle(10, color = Color.White), maxLines = 1, softWrap = false)
        }
        if (!it.complete) PartBadge(it, Modifier.align(Alignment.TopStart))
        if (selected) {
            Box(Modifier.fillMaxSize().background(t.accent.copy(alpha = 0.25f)))
            Box(Modifier.align(Alignment.TopEnd).padding(4.dp).clip(CircleShape).background(t.surface).padding(1.dp)) {
                Icon2(Ico.Check, Modifier.size(22.dp), t.accent)
            }
        }
    }
}

/** A partial item's badge on its thumb: the half-circle and how much arrived ("◐ 37 %"); its
 *  name for screen readers says "partial 37 %". */
@Composable
private fun PartBadge(it: StorageModel.Item, modifier: Modifier) {
    val t = tok()
    val p = it.percent
    Row(modifier.padding(3.dp).clip(RoundedCornerShape(9.dp)).background(Color(0xB0000000))
        .semantics(mergeDescendants = true) { contentDescription = p?.let { v -> trf("partial %d %%", v) } ?: tr("partial") }
        .padding(horizontal = 3.dp, vertical = 2.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(2.dp)) {
        Icon2(Ico.Part, Modifier.size(13.dp), t.warn)
        if (p != null) Text("$p %", style = monoStyle(10, color = t.warn), maxLines = 1, softWrap = false)
    }
}

/** A small round button with its name for screen readers (and for a test: the name is also its text). */
@Composable
internal fun IconBtn(ico: Ico, desc: String, tint: Color = tok().fg, onClick: () -> Unit) {
    Box(Modifier.size(BAR_H).clip(RoundedCornerShape(10.dp)).clickable(onClickLabel = desc, role = Role.Button, onClick = onClick)
        .semantics { contentDescription = desc }, contentAlignment = Alignment.Center) {
        Icon2(ico, Modifier.size(22.dp), tint)
    }
}

/**
 * What replaces the filter row while files are picked: "N chosen" and the actions on all of
 * them. The phone ([compact]): one line, "N chosen", a menu button (Send all, Save to gallery,
 * Delete) and a cross; a wide window keeps the buttons in a row. Deleting is asked again
 * ("Delete N for good") and runs off the UI thread through StorageModel.act (one job for all, so
 * the 4-place action queue is not used up); so does Save to gallery.
 */
@Composable
private fun SelectBar(count: Int, files: List<File>, canSend: Boolean, compact: Boolean, onCancel: () -> Unit, onSend: () -> Unit) {
    val m = StorageModel
    var asking by remember { mutableStateOf(false) }
    var menu by remember { mutableStateOf(false) }
    val gallery = UiHooks.saveToGallery
    fun saveAll() {
        val list = files.toList()
        m.act {
            var done = 0
            try { list.forEach { f -> gallery!!(f); done++ } }
            catch (e: Exception) { throw Exception(trf("Not saved: %s", e.message ?: e.toString()) + " (" + done + "/" + list.size + ")", e) }
            trf("%d saved", done)
        }
        onCancel()
    }
    fun deleteAll() {
        asking = false
        val list = files.toList()
        m.act {
            val failed = list.count { f -> !StorageModel.delete(f) }
            if (failed > 0) throw Exception(trf("Cannot delete %d files", failed))
            trf("%d deleted", list.size)
        }
        onCancel()
    }
    val cancel = tr("Cancel")
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(trf("%d chosen", count), Modifier.weight(1f), fontSize = 13.sp, fontWeight = FontWeight.SemiBold, color = tok().fg,
            maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (asking) {
            Btn2(tr("Keep"), { asking = false }, small = true)
            Btn2(trf("Delete %d for good", count), { deleteAll() }, kind = BtnKind.Stop, small = true)
        } else if (compact) {
            Menu2(menu, { menu = false }, listOfNotNull(
                if (canSend) MenuItem2(tr("Send all")) { onSend() } else null,
                if (canSend && gallery != null) MenuItem2(tr("Save to gallery")) { saveAll() } else null,
                MenuItem2(tr("Delete"), danger = true) { asking = true })) {
                IconBtn(Ico.More, tr("Actions")) { menu = true }
            }
            IconBtn(Ico.Close, cancel, onClick = onCancel)
        } else {
            if (canSend) Btn2(tr("Send all"), onSend, kind = BtnKind.Primary, icon = Ico.Play, small = true)
            if (canSend && gallery != null) Btn2(tr("Save to gallery"), { saveAll() }, icon = Ico.Save, small = true)
            Btn2(tr("Delete"), { asking = true }, kind = BtnKind.Ghost, small = true)
            // a cross, not the word (its name stays for screen readers)
            IconBtn(Ico.Close, cancel, onClick = onCancel)
        }
    }
}

/** "✓ N0CALL" in green when trusted, amber when not known, red when the check failed. */
@Composable
private fun Signer(meta: ItemMeta) {
    val t = tok()
    val (ico, c) = when (meta.signature) {
        "trusted" -> Ico.ShieldOk to t.ok
        "unknown" -> Ico.ShieldQ to t.warn
        "", "unsigned" -> Ico.ShieldW to t.muted
        else -> Ico.ShieldX to t.bad
    }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        Icon2(ico, Modifier.size(14.dp), c)
        Text(meta.signer + (if (meta.signature == "trusted") "" else " · " + tr(meta.signature)), fontSize = 12.sp, color = c, maxLines = 1)
    }
}

/** A picture's thumb ([sizeDp] square), else the kind's icon in a box. */
@Composable
internal fun Thumb(it: StorageModel.Item, sizeDp: Int) = ThumbBox(it, Modifier.size(sizeDp.dp), sizeDp)

/**
 * The thumb from [ThumbCache] (memory, else disk, else made once from the picture): asked on its
 * own two-thread dispatcher, so a list of cards never decodes on the UI thread, and a card that
 * scrolls away cancels its request (produceState). What is in memory shows at once.
 */
@Composable
internal fun ThumbBox(it: StorageModel.Item, modifier: Modifier, iconDp: Int, round: Boolean = true) {
    val t = tok()
    val box = modifier.then(if (round) Modifier.clip(RoundedCornerShape(8.dp)) else Modifier).background(t.raised)
    if (it.kind == StorageModel.Kind.Picture) {
        val img by produceState<ImageBitmap?>(ThumbCache.peek(it.file), it.file.path, it.time) {
            if (value == null) value = withContext(ThumbCache.dispatcher) { runCatching { ThumbCache.thumb(it.file) }.getOrNull() }
        }
        img?.let { b -> Image(b, it.name, box, contentScale = ContentScale.Crop); return }
    }
    Box(box, contentAlignment = Alignment.Center) {
        val ico = when (it.kind) {
            StorageModel.Kind.Picture -> Ico.Img
            StorageModel.Kind.Voice -> Ico.Mic
            StorageModel.Kind.Message -> Ico.File
            StorageModel.Kind.File -> Ico.File
        }
        Icon2(ico, Modifier.size((iconDp / 2).dp), if (it.complete) t.muted else t.warn)
    }
}

/** The chosen item: a large preview (a picture, a message's text) and what can be done. A tap
 *  on a picture opens it full-screen ([onOpen]). */
@Composable
private fun Detail(it: StorageModel.Item, big: Boolean, outbox: Boolean, onOpen: () -> Unit, onGone: () -> Unit) {
    val t = tok()
    when (it.kind) {
        StorageModel.Kind.Picture -> {
            // the preview's room is kept from the first frame (its shape from the thumb in memory,
            // else 4:3): the big picture arriving later changes nothing around it. At most 60 % of
            // the window's height.
            val windowH = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.height.toDp() }
            val maxH = if (windowH > 0.dp) windowH * 0.6f else 400.dp
            val dims = pictureSize(it)
            val aspect = remember(it.file.path, it.time, dims) {
                dims?.let { d -> d.first.toFloat() / d.second } ?: ThumbCache.aspect(it.file) ?: (4f / 3f)
            }
            var big by remember(it.file.path, it.time) { mutableStateOf<ImageBitmap?>(null) }
            LaunchedEffect(it.file.path, it.time) {
                big = withContext(ThumbCache.dispatcher) { runCatching { ThumbCache.preview(it.file, 1280) }.getOrNull() }
            }
            val img = big ?: ThumbCache.peek(it.file)
            BoxWithConstraints(Modifier.fillMaxWidth().heightIn(max = maxH).aspectRatio(aspect).clip(RoundedCornerShape(8.dp)).background(t.scope)
                .clickable(onClickLabel = tr("Open full screen"), onClick = onOpen), contentAlignment = Alignment.Center) {
                val b = img ?: return@BoxWithConstraints
                // the size the picture is drawn at, worked out from its REAL pixels (a small one
                // enlarged by a whole factor, a big one fitted): the thumb standing in is drawn at
                // that same size, so nothing jumps when the big one comes (the author, 2026-12-21:
                // the thumb filled the box, then the 2x picture came in smaller)
                val bw = constraints.maxWidth.toFloat(); val bh = constraints.maxHeight.toFloat()
                val d = dims
                if (d == null) {
                    Image(b, it.name, Modifier.fillMaxSize(), contentScale = ContentScale.Fit, filterQuality = FilterQuality.Medium)
                } else {
                    val f = pixelFit(d.first.toFloat(), d.second.toFloat(), bw, bh)
                    val density = LocalDensity.current
                    val sz = with(density) { androidx.compose.ui.unit.DpSize((d.first * f).toDp(), (d.second * f).toDp()) }
                    Image(b, it.name, Modifier.size(sz), contentScale = ContentScale.FillBounds,
                        filterQuality = if (big != null && f >= 2f) FilterQuality.None else FilterQuality.Medium)
                }
            }
        }
        StorageModel.Kind.Message -> {
            // (a message is small; a big .txt someone sent as a file shows its start)
            // from the cache when the card was on the screen before (the usual case): the text is
            // there in the first frame and nothing below it moves (the author, 2026-12-21)
            val text by produceState(MessageText.peek(it.file, it.time) ?: "", it.file.path, it.time) {
                if (value.isEmpty()) value = withContext(Dispatchers.IO) { MessageText.load(it.file, it.time) }
            }
            if (text.isNotEmpty()) SelectionContainer {
                Text(text, fontSize = 14.sp, modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp))
                    .background(t.raised).padding(10.dp), maxLines = if (big) Int.MAX_VALUE else 12, overflow = TextOverflow.Ellipsis)
            }
        }
        else -> {}
    }
    if (!it.complete && it.kind == StorageModel.Kind.Picture) {
        // a partial picture is kept on purpose: the next transmission of it fills in the rest
        Text(if (RxModel.listening) tr("Kept: the next transmission of this picture fills in what is missing")
             else it.percent?.let { p -> trf("Partial: %d %%", p) } ?: tr("Partial"),
            fontSize = 13.sp, color = t.warn)
    }
    Actions(it.file, it.kind, onGone, outbox = outbox)
}

/**
 * The start of each message shown lately (at most [MAX] of 8000 characters: ~1 MB at worst),
 * read off the UI thread while its card is on the screen, so that opening the card shows the
 * text at once instead of growing a moment later (it pushed the buttons down). Keyed by path
 * and time: an edited file is read again.
 */
internal object MessageText {
    private const val MAX = 64
    private val map = object : LinkedHashMap<String, String>(16, 0.75f, true) {
        override fun removeEldestEntry(e: MutableMap.MutableEntry<String, String>?) = size > MAX
    }
    private fun key(f: File, time: Long) = "${f.path}|$time"
    fun peek(f: File, time: Long): String? = synchronized(map) { map[key(f, time)] }
    /** Blocking (a file read): call it on Dispatchers.IO. */
    fun load(f: File, time: Long): String {
        peek(f, time)?.let { return it }
        val t = runCatching { readStart(f, 8000) }.getOrDefault("")
        synchronized(map) { map[key(f, time)] = t }
        return t
    }
}

private fun readStart(f: File, chars: Int): String = f.bufferedReader().use { r ->
    val buf = CharArray(chars)
    val n = r.read(buf)
    if (n <= 0) "" else String(buf, 0, n) + if (n == chars) "…" else ""
}

/** Send (to Transmit), Add to queue / To send, Save to gallery, Share / Show in folder, Play, Delete (asked again). */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun Actions(f: File, kind: StorageModel.Kind?, onGone: () -> Unit, decode: Boolean = false, outbox: Boolean = false) {
    val m = StorageModel
    var asking by remember(f.path) { mutableStateOf(false) }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        if (asking) {
            // a second tap: a deleted item is gone for good (no bin in the app)
            Btn2(tr("Keep"), { asking = false }, small = true)
            Btn2(tr("Delete for good"), {
                asking = false
                if (StorageModel.delete(f)) { m.say(trf("%s deleted", f.name)); onGone() }
                else m.say(trf("Cannot delete %s", f.name), bad = true)
                m.refresh()
            }, kind = BtnKind.Stop, small = true)
            return@FlowRow
        }
        if (decode) Btn2(tr("Decode"), { RxModel.decodeRecording(f) }, kind = BtnKind.Primary, icon = Ico.Wave, small = true)
        if (kind != null) Btn2(tr("Send"), {
            IncomingContent.accept(Incoming.Files(listOf(Incoming.Item(f.name, f.length()) { f.inputStream() })))
        }, kind = BtnKind.Primary, icon = Ico.Play, small = true)
        if (outbox) Btn2(tr("Add to queue"), {
            TxQueue.add(listOf(StorageModel.incoming(f)))
            m.say(TxQueue.note.ifEmpty { tr("Added to the queue") }, bad = TxQueue.note.isNotEmpty())
        }, icon = Ico.Play, small = true)
        // a received item: a copy for later (the original stays in Received)
        // (named as Transmit's button, not as the tab: "Вихідні" read as a place, not an action)
        if (!outbox && kind != null && !decode) Btn2(tr("Keep for later"), {
            m.act { trf("Kept in To send: %s", StorageModel.copyToOutbox(f)) }
        }, small = true)
        if (kind == StorageModel.Kind.Voice && StorageModel.canPlay(f.name)) Btn2(tr("Play"), { UiHooks.playAudio(f.path) }, icon = Ico.Play, small = true)
        UiHooks.saveToGallery?.let { save ->
            if (kind != null) Btn2(tr("Save to gallery"), {
                m.act { try { save(f) } catch (e: Exception) { throw Exception(trf("Not saved: %s", e.message ?: e.toString()), e) } }
            }, icon = Ico.Save, small = true)
        }
        UiHooks.shareFile?.let { share ->
            // the phone: the share sheet; the PC: Explorer with the file chosen (no gallery there)
            Btn2(if (UiHooks.saveToGallery != null) tr("Share") else tr("Show in folder"), {
                runCatching { share(f, mimeOf(f.name)) }.onFailure { e -> m.say(e.message ?: e.toString(), bad = true) }
            }, small = true)
        }
        Btn2(tr("Delete"), { asking = true }, kind = BtnKind.Ghost, small = true)
    }
}

/** The MIME type a share needs (the receiving app picks by it). */
fun mimeOf(name: String): String = when (name.substringAfterLast('.', "").lowercase()) {
    "webp" -> "image/webp"; "png" -> "image/png"; "jpg", "jpeg" -> "image/jpeg"; "gif" -> "image/gif"
    "txt" -> "text/plain"; "opus", "ogg", "oga" -> "audio/ogg"; "wav" -> "audio/wav"; "pdf" -> "application/pdf"
    "zip" -> "application/zip"
    else -> "application/octet-stream"
}

// ------------------------------------------------------------------ Recordings

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Recordings(wide: Boolean) {
    val m = StorageModel
    val t = tok()
    var chosen by rememberSaveable { mutableStateOf<String?>(null) }
    var sel by remember { mutableStateOf(setOf<String>()) }
    val all = m.recordings
    val picked = all.filter { it.file.path in sel }
    val limit = SettingsStore.current.keepRecordingsGb
    Column(Modifier.widthIn(max = 720.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Box(Modifier.fillMaxWidth().height(BAR_H), contentAlignment = Alignment.CenterStart) {
            if (picked.isNotEmpty()) SelectBar(picked.size, picked.map { it.file }, canSend = false, compact = !wide, { sel = emptySet() }) { }
            // (the limit counts the app's own recordings only: StorageModel.isLive)
            else Text(if (limit > 0) trf("%d recordings · %s of %s", all.size,
                      StorageModel.size(all.filter { StorageModel.isLive(it.file.name) }.sumOf { it.bytes }), "$limit GB")
                  else trf("%d recordings · %s · no limit", all.size, StorageModel.size(all.sumOf { it.bytes })),
            style = monoStyle(12, color = t.muted))
        }
        NoteLine()
        if (all.isEmpty()) {
            Sub(trf("No recordings. With Settings → Save audio on, each listening is recorded into %s", RxModel.recordDir.path))
            return@Column
        }
        LazyColumn(Modifier.weight(1f).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            items(all, key = { it.file.path }) { r ->
                val open = r.file.path == chosen && sel.isEmpty()
                val on = r.file.path in sel
                val shape = RoundedCornerShape(12.dp)
                Column(Modifier.fillMaxWidth().clip(shape).background(if (on) t.accentSoft else t.surface)
                    .border(if (on) 2.dp else 1.dp, if (open || on) t.accent else t.line, shape)
                    .combinedClickable(onLongClickLabel = tr("Choose several"),
                        onLongClick = { sel = if (on) sel - r.file.path else sel + r.file.path }) {
                        if (sel.isNotEmpty()) sel = if (on) sel - r.file.path else sel + r.file.path
                        else chosen = if (open) null else r.file.path
                    }.padding(10.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        Icon2(Ico.Wave, Modifier.size(22.dp), t.muted)
                        Column(Modifier.weight(1f)) {
                            Text(r.file.name, style = monoStyle(12), maxLines = 1, softWrap = false, overflow = TextOverflow.MiddleEllipsis)
                            Text(stamp(StorageModel.recordingStart(r.file.name, r.time, r.seconds)) + " · " + (r.seconds?.let { StorageModel.duration(it) } ?: "?") + " · " +
                                StorageModel.size(r.bytes), style = monoStyle(11, color = t.muted), maxLines = 1)
                        }
                        if (on) Icon2(Ico.Check, Modifier.size(24.dp), t.accent)
                    }
                    if (open) Actions(r.file, null, { chosen = null }, decode = true)
                }
            }
            item { Sub(trf("In %s", RxModel.recordDir.path), Modifier.padding(vertical = 6.dp), mono = true) }
        }
    }
}
