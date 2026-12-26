package org.phonon.ui2

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.phonon.ui.PointsPanel
import org.phonon.ui.RxModel
import org.phonon.ui.SettingsStore
import org.phonon.ui.Waterfall
import org.phonon.ui.tr
import java.util.Locale

/*
 * What the receiver hears, beside a talk of the two-way link (the author, 2026-12-26): the Receive screen's own meters,
 * waterfall and constellation. The PC has room for a card; a phone has one line above the talk, and a sheet by a tap on it.
 */

private fun snrWords() = RxModel.heardDb()?.let { String.format(Locale.US, "%.1f dB", it) } ?: "—"

/** The PC's card under the link's: folded or not, as it was left. */
@Composable
internal fun SignalCard() {
    if (!RxModel.listening) return
    val s = SettingsStore.current
    val t = tok()
    val shape = RoundedCornerShape(14.dp)
    Column(Modifier.fillMaxWidth().clip(shape).background(t.surface).border(1.dp, t.line, shape)) {
        Row(Modifier.fillMaxWidth().heightIn(min = 46.dp).clickable { SettingsStore.update { it.copy(linkSignal = !s.linkSignal) } }.padding(horizontal = 14.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Icon2(Ico.Chev, Modifier.size(16.dp).rotate(if (s.linkSignal) 90f else 0f), t.muted)
            Text(tr("Signal"), Modifier.weight(1f), fontWeight = FontWeight.SemiBold)
            if (!s.linkSignal) { LevelBar(Modifier.width(80.dp)); Text(snrWords(), style = monoStyle(12, color = t.muted)) }
        }
        if (s.linkSignal) Column(Modifier.padding(start = 14.dp, end = 14.dp, bottom = 14.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Meters(RxModel.status, RxModel.levelDb)
            if (s.waterfall) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Waterfall(RxModel.waterfall, s, Modifier.weight(1f).border(1.dp, t.scopeLine, RoundedCornerShape(10.dp)), compact = true, height = 126.dp)
                PointsPanel(Modifier.width(130.dp).height(if (s.spectrumPlot) 198.dp else 162.dp), s.colours)
            }
        }
    }
}

/** A phone's line above the talk: the level and the SNR heard last; a tap opens the rest. */
@Composable
internal fun SignalLine() {
    if (!RxModel.listening) return
    val t = tok()
    var open by remember { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth().height(32.dp).clip(RoundedCornerShape(10.dp)).clickable(onClickLabel = tr("Signal")) { open = true }.padding(horizontal = 10.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Text(if (RxModel.tooLoud) tr("Too loud") else tr("Level"), fontSize = 12.sp, color = if (RxModel.tooLoud) t.bad else t.muted, maxLines = 1)
        LevelBar(Modifier.weight(1f))
        Text("SNR " + snrWords(), style = monoStyle(12, color = t.muted), maxLines = 1)
        Icon2(Ico.Chev, Modifier.size(14.dp).rotate(90f), t.muted)
    }
    if (open) SignalSheet { open = false }
}

/** From the bottom over the talk; a swipe down, a tap outside or Back closes it. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SignalSheet(onClose: () -> Unit) {
    val s = SettingsStore.current
    val t = tok()
    ModalBottomSheet(onClose, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true), containerColor = t.surface, contentColor = t.fg) {
        Column(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, bottom = 24.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Meters(RxModel.status, RxModel.levelDb)
            if (s.waterfall) {
                Waterfall(RxModel.waterfall, s, Modifier.border(1.dp, t.scopeLine, RoundedCornerShape(10.dp)), compact = true)
                PointsPanel(Modifier.fillMaxWidth().height(200.dp), s.colours)
            }
        }
    }
}

/** The level alone, -60 ... 0 dBFS; red while the microphone is overloaded. */
@Composable
private fun LevelBar(modifier: Modifier) {
    val t = tok()
    val level = RxModel.levelDb
    val loud = RxModel.tooLoud
    val shape = RoundedCornerShape(4.dp)
    Box(modifier.height(8.dp).clip(shape).background(t.raised).border(1.dp, if (loud) t.bad else t.line, shape)) {
        Canvas(Modifier.fillMaxWidth().height(8.dp)) {
            val f = (((level ?: -60.0) + 60) / 60).coerceIn(0.0, 1.0).toFloat()
            drawRect(if (loud) t.bad else t.ok, size = Size(size.width * f, size.height), alpha = 0.85f)
        }
    }
}
