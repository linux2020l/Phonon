package org.phonon.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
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
import androidx.compose.foundation.lazy.LazyColumn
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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.phonon.ui2.BtnKind
import org.phonon.ui2.Btn2
import org.phonon.ui2.Ico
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
            Modifier.widthIn(max = 720.dp))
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
 *  same screen over two folders (the actions differ). */
@Composable
private fun ItemsTab(wide: Boolean, all: List<StorageModel.Item>, outbox: Boolean) {
    val m = StorageModel
    var kind by rememberSaveable { mutableStateOf<StorageModel.Kind?>(null) }
    var sort by rememberSaveable { mutableStateOf(StorageModel.Sort.Newest) }
    var chosen by rememberSaveable { mutableStateOf<String?>(null) }      // a file's path
    val dir = if (outbox) m.outboxDir else RxModel.receivedDir
    val shown = remember(all, kind, sort) { StorageModel.shown(all, kind, sort) }
    val pick = shown.firstOrNull { it.file.path == chosen }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Filters(all, kind, { kind = it }, sort, { sort = it })
        NoteLine()
        if (all.isEmpty()) {
            Sub(if (outbox) trf("Nothing waiting to be sent. Use Keep for later on the Transmit screen, or To send on a received item. Kept in %s", dir.path)
                else trf("Nothing received yet. Pictures, messages, files and voice messages are saved in %s", dir.path))
            return@Column
        }
        Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            LazyColumn(Modifier.weight(1f).fillMaxSize(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                items(shown, key = { it.file.path }) { it ->
                    val open = it.file.path == chosen
                    ItemCard(it, open && !wide, open, outbox) { chosen = if (open) null else it.file.path }
                }
                item { Sub(trf("In %s", dir.path), Modifier.padding(vertical = 6.dp), mono = true) }
            }
            // the PC: the chosen one beside the list, as large as its half of the window
            if (wide) Column(Modifier.weight(1f).fillMaxSize().verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (pick == null) Sub(tr("Choose an item on the left: its preview and what to do with it come here."))
                else Detail(pick, big = true, outbox) { chosen = null }
            }
        }
    }
}

/** All / Pictures / Messages / Files / Voice with their counts, then the order (a tap turns it). */
@Composable
private fun Filters(all: List<StorageModel.Item>, kind: StorageModel.Kind?, onKind: (StorageModel.Kind?) -> Unit,
                    sort: StorageModel.Sort, onSort: (StorageModel.Sort) -> Unit) {
    val counts = remember(all) { all.groupingBy { it.kind }.eachCount() }
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(Modifier.weight(1f).horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Chip(trf("All %d", all.size), kind == null) { onKind(null) }
            // (a kind with nothing in it is not offered: a chip that shows an empty list)
            StorageModel.Kind.entries.forEach { k ->
                val n = counts[k] ?: 0
                if (n > 0 || kind == k) Chip("${tr(k.label)} $n", kind == k) { onKind(k) }
            }
        }
        val next = StorageModel.Sort.entries[(sort.ordinal + 1) % StorageModel.Sort.entries.size]
        Chip("⇅ " + tr(sort.label), false, onClickLabel = trf("Sort: %s", tr(next.label))) { onSort(next) }
    }
}

@Composable
private fun Chip(text: String, on: Boolean, onClickLabel: String? = null, onClick: () -> Unit) {
    val t = tok()
    val shape = RoundedCornerShape(50)
    Box(Modifier.heightIn(min = 34.dp).clip(shape).background(if (on) t.accentSoft else t.raised)
        .border(1.dp, if (on) t.accent else t.line, shape).clickable(onClickLabel = onClickLabel, onClick = onClick)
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

/** A card: thumb or kind icon, name, time · size · partial %, the receiver's line, the signer. */
@Composable
private fun ItemCard(it: StorageModel.Item, expanded: Boolean, chosen: Boolean, outbox: Boolean, onTap: () -> Unit) {
    val t = tok()
    val shape = RoundedCornerShape(12.dp)
    Column(Modifier.fillMaxWidth().clip(shape).background(t.surface)
        .border(1.dp, if (chosen) t.accent else t.line, shape).clickable(onClick = onTap).padding(8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Thumb(it, 52)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
                Text(it.name, style = monoStyle(12), maxLines = 1, overflow = TextOverflow.Ellipsis)
                val part = if (it.complete) "" else " · " + (it.percent?.let { p -> trf("partial %d %%", p) } ?: tr("partial"))
                Text(stamp(it.time) + " · " + StorageModel.size(it.bytes) + part, style = monoStyle(11, color = if (it.complete) t.muted else t.warn),
                    maxLines = 1)
                val meta = it.meta
                if (meta != null && (meta.line.isNotEmpty() || meta.snrDb != null)) Text(
                    listOfNotNull(meta.line.takeIf { l -> l.isNotEmpty() }, meta.snrDb?.let { s -> String.format(Locale.US, "%.1f dB", s) })
                        .joinToString(" · "), style = monoStyle(11, color = t.muted), maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (meta != null && meta.signer.isNotEmpty()) Signer(meta)
            }
        }
        if (expanded) Detail(it, big = false, outbox) { }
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

/** A picture's thumb (read off the UI thread, then kept), else the kind's icon in a box. */
@Composable
internal fun Thumb(it: StorageModel.Item, sizeDp: Int) {
    val t = tok()
    val box = Modifier.size(sizeDp.dp).clip(RoundedCornerShape(8.dp)).background(t.raised)
    if (it.kind == StorageModel.Kind.Picture) {
        val img by produceState<ImageBitmap?>(null, it.file.path, it.time) {
            value = withContext(Dispatchers.IO) { runCatching { StorageModel.thumb(it.file) }.getOrNull() }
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
        Icon2(ico, Modifier.size((sizeDp / 2).dp), if (it.complete) t.muted else t.warn)
    }
}

/** The chosen item: a large preview (a picture, a message's text) and what can be done. */
@Composable
private fun Detail(it: StorageModel.Item, big: Boolean, outbox: Boolean, onGone: () -> Unit) {
    val t = tok()
    when (it.kind) {
        StorageModel.Kind.Picture -> {
            val img by produceState<ImageBitmap?>(null, it.file.path, it.time) {
                value = withContext(Dispatchers.IO) { runCatching { StorageModel.thumb(it.file, if (big) 1200 else 640) }.getOrNull() }
            }
            img?.let { b -> Image(b, it.name, Modifier.fillMaxWidth().heightIn(max = if (big) 640.dp else 320.dp)
                .clip(RoundedCornerShape(8.dp)).background(t.scope), contentScale = ContentScale.Fit) }
        }
        StorageModel.Kind.Message -> {
            // (a message is small; a big .txt someone sent as a file shows its start)
            val text by produceState("", it.file.path, it.time) {
                value = withContext(Dispatchers.IO) { runCatching { readStart(it.file, 8000) }.getOrDefault("") }
            }
            if (text.isNotEmpty()) SelectionContainer {
                Text(text, fontSize = 14.sp, modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp))
                    .background(t.raised).padding(10.dp), maxLines = if (big) Int.MAX_VALUE else 12, overflow = TextOverflow.Ellipsis)
            }
        }
        else -> {}
    }
    if (big) Text(it.name, style = monoStyle(12), modifier = Modifier.fillMaxWidth())
    Actions(it.file, it.kind, onGone, outbox = outbox)
}

private fun readStart(f: File, chars: Int): String = f.bufferedReader().use { r ->
    val buf = CharArray(chars)
    val n = r.read(buf)
    if (n <= 0) "" else String(buf, 0, n) + if (n == chars) "…" else ""
}

/** Send (to Transmit), Add to queue / To send, Save to gallery, Share / Show in folder, Play, Delete (asked again). */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Actions(f: File, kind: StorageModel.Kind?, onGone: () -> Unit, decode: Boolean = false, outbox: Boolean = false) {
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
        if (!outbox && kind != null && !decode) Btn2(tr("To send"), {
            m.act { trf("Kept in To send: %s", StorageModel.copyToOutbox(f)) }
        }, small = true)
        if (kind == StorageModel.Kind.Voice) Btn2(tr("Play"), { UiHooks.playAudio(f.path) }, icon = Ico.Play, small = true)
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

@Composable
private fun Recordings(wide: Boolean) {
    val m = StorageModel
    val t = tok()
    var chosen by rememberSaveable { mutableStateOf<String?>(null) }
    val all = m.recordings
    Column(Modifier.widthIn(max = 720.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(trf("%d recordings · %s", all.size, StorageModel.size(all.sumOf { it.bytes })), style = monoStyle(12, color = t.muted))
        NoteLine()
        if (all.isEmpty()) {
            Sub(trf("No recordings. With Settings → Save audio on, each listening is recorded into %s", RxModel.recordDir.path))
            return@Column
        }
        LazyColumn(Modifier.weight(1f).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            items(all, key = { it.file.path }) { r ->
                val open = r.file.path == chosen
                val shape = RoundedCornerShape(12.dp)
                Column(Modifier.fillMaxWidth().clip(shape).background(t.surface)
                    .border(1.dp, if (open) t.accent else t.line, shape)
                    .clickable { chosen = if (open) null else r.file.path }.padding(10.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        Icon2(Ico.Wave, Modifier.size(22.dp), t.muted)
                        Column(Modifier.weight(1f)) {
                            Text(r.file.name, style = monoStyle(12), maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text(stamp(r.time) + " · " + (r.seconds?.let { StorageModel.duration(it) } ?: "?") + " · " +
                                StorageModel.size(r.bytes), style = monoStyle(11, color = t.muted), maxLines = 1)
                        }
                    }
                    if (open) Actions(r.file, null, { chosen = null }, decode = true)
                }
            }
            item { Sub(trf("In %s", RxModel.recordDir.path), Modifier.padding(vertical = 6.dp), mono = true) }
        }
    }
}
