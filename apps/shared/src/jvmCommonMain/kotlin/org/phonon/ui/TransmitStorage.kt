package org.phonon.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import org.phonon.ui2.BtnKind
import org.phonon.ui2.Btn2
import org.phonon.ui2.Sub
import org.phonon.ui2.monoStyle
import org.phonon.ui2.tok
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * The line under "What to send": what a dropped / pasted / shared item did to the screen (red,
 * an error) or what "Keep for later" did (green when kept). One line in one place for both
 * Transmit layouts; empty when there is nothing to say (as before).
 */
@Composable
fun IncomingNoteLine() {
    val t = TxModel
    if (t.incomingNote.isNotEmpty()) Text(t.incomingNote, fontSize = 13.sp, color = MaterialTheme.colorScheme.error)
    else if (t.keptNote.isNotEmpty()) Text(t.keptNote, fontSize = 13.sp, maxLines = 2,
        color = if (t.keptBad) MaterialTheme.colorScheme.error else tok().ok)
}

private val rowStamp = SimpleDateFormat("yyyy-MM-dd HH:mm", Locale.US)

/**
 * "From Storage": a list of what To send holds, then what was Received, of the kind the
 * Transmit screen wants ([pictures]: only pictures; else everything). A tap takes the item as
 * if it had been picked ([IncomingContent.accept]) and closes. The folders are read again on
 * opening (off the UI thread), so a file kept a second ago is there.
 */
@Composable
fun FromStorageDialog(pictures: Boolean, onClose: () -> Unit) {
    val m = StorageModel
    val t = tok()
    LaunchedEffect(Unit) { m.refresh() }
    fun fits(i: StorageModel.Item) = !pictures || i.kind == StorageModel.Kind.Picture
    val outbox = m.outbox.filter(::fits)
    val received = m.received.filter(::fits)
    // at most ~70 % of the window's height (a long list scrolls inside)
    val windowH = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.height.toDp() }
    val maxH = if (windowH > 0.dp) windowH * 0.7f else 520.dp
    Dialog(onDismissRequest = onClose) {
        Surface(Modifier.fillMaxWidth().widthIn(max = 520.dp).heightIn(max = maxH), shape = RoundedCornerShape(16.dp), color = t.surface) {
            Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(tr("From Storage"), fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
                if (outbox.isEmpty() && received.isEmpty()) Sub(
                    if (pictures) tr("No pictures in Storage yet") else tr("Nothing in Storage yet"))
                LazyColumn(Modifier.weight(1f, fill = false), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (outbox.isNotEmpty()) item("h-out") { Sub(tr("To send")) }
                    items(outbox, key = { "o" + it.file.path }) { PickRow(it, onClose) }
                    if (received.isNotEmpty()) item("h-rx") { Sub(tr("Received")) }
                    items(received, key = { "r" + it.file.path }) { PickRow(it, onClose) }
                }
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                    Btn2(tr("Cancel"), onClose, kind = BtnKind.Ghost, small = true)
                }
            }
        }
    }
}

/** A compact row: thumb, name, time · size. */
@Composable
private fun PickRow(it: StorageModel.Item, onClose: () -> Unit) {
    val t = tok()
    val shape = RoundedCornerShape(10.dp)
    Row(Modifier.fillMaxWidth().clip(shape).background(t.raised).border(1.dp, t.line, shape)
        .clickable { IncomingContent.accept(Incoming.Files(listOf(StorageModel.incoming(it.file)))); onClose() }.padding(6.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Thumb(it, 40)
        Column(Modifier.weight(1f)) {
            Text(it.name, style = monoStyle(12), maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(synchronized(rowStamp) { rowStamp.format(Date(it.time)) } + " · " + StorageModel.size(it.bytes),
                style = monoStyle(11, color = t.muted), maxLines = 1)
        }
    }
}
