package org.phonon.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** The size of a file for the queue list ("2.4 MB", "830 kB"; "" unknown). */
internal fun sizeText(n: Long): String = when {
    n < 0 -> ""
    n >= 1_000_000 -> String.format(java.util.Locale.US, "%.1f MB", n / 1e6)
    n >= 1_000 -> "${n / 1000} kB"
    else -> "$n B"
}

private fun mark(s: QState): String = when (s) {
    QState.Waiting -> "·"; QState.Preparing -> "…"; QState.Sending -> "▶"
    QState.Sent -> "✓"; QState.Failed -> "✗"; QState.Stopped -> "■"
}

/** How far the file on air is, in its size's place (on its own: it changes 5 times a second). */
@Composable
private fun QueueTime(e: QueueEntry) {
    Text(String.format(java.util.Locale.US, "%.0f / %.0f s", minOf(e.played, e.airtime), e.airtime), fontSize = 12.sp,
        fontFamily = FontFamily.Monospace, color = LocalSignal.current.ok)
}

/**
 * The transmit queue (several files, each its own transmission), shown on Transmit while it
 * holds any: one line per file (state, name, size, its error), Send queue / Stop queue and
 * Clear. [desk]: the PC's compact widgets.
 */
@Composable
fun QueuePanel(desk: Boolean) {
    val q = TxQueue
    if (q.entries.isEmpty()) return
    val sig = LocalSignal.current
    val body: @Composable () -> Unit = {
        Column(Modifier.fillMaxWidth().heightIn(max = if (desk) 180.dp else 240.dp).verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(2.dp)) {
            q.entries.toList().forEach { e ->
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(mark(e.state), Modifier.width(16.dp), fontSize = 14.sp, color = when (e.state) {
                        QState.Sent -> sig.ok; QState.Failed -> sig.bad; else -> MaterialTheme.colorScheme.onSurface })
                    Column(Modifier.weight(1f)) {
                        // (two tight lines fit the row's height: an error does not push the rows below)
                        Text(e.item.name, fontSize = 13.sp, lineHeight = 18.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        if (e.note.isNotEmpty()) Text(e.note, fontSize = 11.sp, lineHeight = 14.sp, color = sig.bad)
                    }
                    if (e.state == QState.Sending) QueueTime(e)
                    else Text(sizeText(e.item.size), fontSize = 12.sp, fontFamily = FontFamily.Monospace,
                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                    // (always there, greyed out while the file is on its way: RULES 5)
                    AppTextButton(onClick = { q.remove(e) }, enabled = e.state != QState.Preparing && e.state != QState.Sending) {
                        Text("✕", fontSize = 12.sp) }
                }
            }
        }
        if (q.note.isNotEmpty()) Text(q.note, fontSize = 12.sp, color = sig.bad)
        val waiting = q.waiting()
        val canStart = !q.running && waiting > 0 && !TxModel.playing && !TxModel.keyMissing()
        val start = { q.start(SettingsStore.current.queueGapS.toDouble()) }
        val labels = listOf(tr("Stop queue"), trf("Send queue (%d)", TxQueue.MAX_ITEMS))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            if (desk) {
                if (q.running) DeskButton(tr("Stop queue"), { q.stop() }, color = sig.bad, others = labels)
                else DeskButton(trf("Send queue (%d)", waiting), start, enabled = canStart, primary = true, others = labels)
                DeskButton(tr("Clear"), { q.clear() }, enabled = !q.running)
            } else {
                if (q.running) AppButton(onClick = { q.stop() }) { StableText(tr("Stop queue"), labels) }
                else AppButton(onClick = start, enabled = canStart) { StableText(trf("Send queue (%d)", waiting), labels) }
                AppOutlinedButton(onClick = { q.clear() }, enabled = !q.running) { Text(tr("Clear")) }
            }
        }
        Hint(trf("Each file is its own transmission with the settings below as they are at Send queue; %d s between them (Settings).",
            SettingsStore.current.queueGapS))
    }
    val title = trf("Queue: %d files", q.entries.size)
    if (desk) Panel(title) { body() } else Section(title) { body() }
}
