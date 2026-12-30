package org.phonon.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.phonon.app.CoreModems
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.double
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import java.util.Locale
import kotlin.math.ln

/**
 * Channel (ROADMAP 24): what does THIS sound path carry? One device plays the probe, the
 * other records it (or one device does both: the self-test); the core measures the path
 * and says, per modem, the SNR its band got against what the modem needs. The verdict: the
 * fastest modem with a safe margin, one tap to use it on Transmit.
 */
@Composable
fun ChannelScreen(wide: Boolean) {
    Panes(wide, { ChannelMeasure() }, { ChannelVerdict(); ChannelPath() })
}

@Composable
private fun ChannelMeasure() {
    val c = ChannelModel
    Section(tr("Measure the sound path")) {
        Hint(tr("The probe is 12.8 s of tones and a sweep. Put the two devices as you will use them (radio, room, cable), then: on the receiving one Record probe, on the sending one Play probe."))
        val busy = c.state != "idle"
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            // the page's two main actions, side by side, as large: Record in the accent (receiving),
            // Play in the "on air" orange of Transmit and Stop (the author, 2026-12-20)
            AppButton(enabled = !busy, onClick = { c.record() }, modifier = Modifier.weight(1f).height(52.dp), contentPadding = TIGHT) {
                OneLine(tr("Record probe"), 16.sp) }
            AppButton(enabled = !busy, onClick = { c.play() }, modifier = Modifier.weight(1f).height(52.dp), contentPadding = TIGHT,
                colors = androidx.compose.material3.ButtonDefaults.buttonColors(containerColor = LocalSignal.current.air,
                    contentColor = androidx.compose.ui.graphics.Color(0xFF1A0B00))) { OneLine(tr("Play probe"), 16.sp) }
        }
        // the other four in two even rows (on a phone "Open recording" wrapped to two lines and
        // made its row uneven); always there, greyed out when not in use (RULES 5)
        val recording = c.state == "recording"
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            AppOutlinedButton(enabled = !busy, onClick = { c.record(self = true) }, modifier = Modifier.weight(1f), contentPadding = TIGHT) { OneLine(tr("Self-test")) }
            AppOutlinedButton(enabled = !busy, onClick = { c.openRecording() }, modifier = Modifier.weight(1f), contentPadding = TIGHT) { OneLine(tr("Open recording")) }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            AppButton(enabled = recording && c.seconds > ChannelModel.PROBE_S, onClick = { c.analyse() }, modifier = Modifier.weight(1f), contentPadding = TIGHT) { OneLine(tr("Analyse now")) }
            AppOutlinedButton(enabled = recording || c.state == "playing", onClick = { c.cancel() }, modifier = Modifier.weight(1f), contentPadding = TIGHT) { OneLine(tr("Stop")) }
        }
        // the self-test's hint and the status share one place: the status needs its lines kept
        // (RULES 5), and while there is none they were an empty hole. The hint is always laid
        // out, only not drawn (nor read aloud) under a status, so the card's height never changes.
        val level = recording || c.state == "self"
        val status = level || c.note.isNotEmpty()
        Box {
            Box(if (status) Modifier.alpha(0f).clearAndSetSemantics { } else Modifier) {
                Hint(tr("Self-test: this device's own speaker to its own microphone (a rough look), with the output and level set on Transmit and in Settings."))
            }
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(if (level) String.format(Locale.US, "Recording %.0f s · input %s", c.seconds,
                    c.level?.let { String.format(Locale.US, "%.0f dBFS", it) } ?: "–") else "", fontWeight = FontWeight.SemiBold, maxLines = 1)
                Text(c.note, fontSize = 13.sp, minLines = 2)
            }
        }
    }
}

/** Less room at the sides than a button's own 24 dp: two in a row fit a phone in both languages. */
private val TIGHT = androidx.compose.foundation.layout.PaddingValues(horizontal = 8.dp, vertical = 8.dp)

@Composable
private fun OneLine(text: String, size: androidx.compose.ui.unit.TextUnit = androidx.compose.ui.unit.TextUnit.Unspecified) =
    Text(text, fontSize = size, maxLines = 1, softWrap = false, overflow = TextOverflow.Ellipsis)

/** The verdict: the modems this path carries, fastest first among the safe ones. */
@Composable
private fun ChannelVerdict() {
    val r = ChannelModel.report ?: return
    val sig = LocalSignal.current
    val t = TxModel
    val order = ModemList.modems.map { it.id }
    val modems = r.modems.filter { it.id !in CoreModems.notOffered }.map { Triple(it.id, it.margin, it.eff) }
    // fastest = the highest net data rate (overhead aside: a small picture's airtime is all
    // preamble and header); the rates come with the report, so the list is never re-sorted
    fun speed(id: String) = ChannelModel.rates[id]?.let { -it } ?: (1e9 + order.indexOf(id).let { i -> if (i < 0) 999 else i })
    val safe = modems.filter { it.second >= 3.0 }.sortedBy { speed(it.first) }
    Section(tr("Verdict")) {
        val best = safe.firstOrNull()
        if (best != null) {
            Text(trf("This path carries %s", best.first), fontSize = 20.sp, fontWeight = FontWeight.SemiBold, color = sig.ok)
            Text(String.format(Locale.US, "margin %+.1f dB · %d modem(s) with a safe margin (≥ 3 dB)", best.second, safe.size), fontSize = 13.sp)
            AppButton(onClick = { ModemList.pick(best.first); TxModel.family = "digital" }) { Text(trf("Use %s on Transmit", best.first)) }
        } else {
            Text(tr("No modem has a safe margin on this path"), fontSize = 18.sp, fontWeight = FontWeight.SemiBold, color = sig.bad)
            Hint(tr("Move the devices closer, turn the volume up (below clipping), use a cable or another band."))
        }
        // every modem: ok (≥ 3 dB), marginal (0..3), no
        modems.sortedBy { speed(it.first) }.forEach { (id, margin, eff) ->
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                val (col, word) = when { margin >= 3 -> sig.ok to tr("ok"); margin >= 0 -> sig.warn to tr("marginal"); else -> sig.bad to tr("no") }
                Box(Modifier.size(9.dp).clip(CircleShape).background(col))
                Text(id, fontSize = 13.sp, fontFamily = FontFamily.Monospace, modifier = Modifier.weight(1f))
                Text(ChannelModel.rates[id]?.let { String.format(Locale.US, "%.1f kbit/s  ", it / 1000) } ?: "", fontSize = 12.sp,
                    fontFamily = FontFamily.Monospace, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Text(String.format(Locale.US, "%.0f dB  %+.0f  %s", eff, margin, word), fontSize = 12.sp,
                    fontFamily = FontFamily.Monospace, color = col)
            }
        }
        Hint(tr("Fastest first: the net data rate with the modem's defaults. The SNR its band measured (noise and echo together) against what the modem needs (the receive SNR bar's marks). A rough guide: a live test decides."))
    }
}

/** The path itself: response, bands, clock, level, warnings. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ChannelPath() {
    val r = ChannelModel.report ?: return
    val sig = LocalSignal.current
    Section(tr("The path")) {
        ResponsePlot(r)
        r.bands.forEach { b ->
            Text(String.format(Locale.US, "%-6s %5.0f-%5.0f Hz  SNR %4.0f  echo %4.0f  → %4.0f dB",
                b.name, b.lo, b.hi, b.snr, b.sir, b.eff),
                fontSize = 12.sp, fontFamily = FontFamily.Monospace)
        }
        Text(String.format(Locale.US, "clock %+.0f ppm · tuning %+.1f Hz · input peak %.0f dBFS · noise %.0f dBFS (3 kHz)",
            r.clockPpm, r.freqOffsetHz, r.peakDbfs, r.noiseDbfs3k), fontSize = 12.sp)
        r.warnings.forEach { Text(tr("⚠ ") + it, fontSize = 12.sp, color = sig.warn) }
        Hint(tr("SNR: the band's signal over the noise floor; echo: the useful sound over the echo that comes too late for the modem's guard time; → both together."))
    }
}

/** The frequency response: dB (0 = its best) over a log frequency axis, 100 Hz - 22 kHz. */
@Composable
private fun ResponsePlot(r: org.phonon.app.ProbeView) {
    val sig = LocalSignal.current
    val pts = r.response.map { it[0] to it[1] }
    if (pts.size < 2) return
    val top = pts.maxOf { it.second }
    Column {
        Canvas(Modifier.fillMaxWidth().height(160.dp).clip(RoundedCornerShape(10.dp)).background(sig.scope)) {
            val (f0, f1) = 100.0 to 22000.0
            fun x(f: Double) = (size.width * ln(f / f0) / ln(f1 / f0)).toFloat()
            fun y(db: Double) = (size.height * ((top - db).coerceIn(0.0, 50.0) / 50.0)).toFloat()
            // grid: 100, 1k, 10k Hz; every 10 dB
            listOf(100.0, 300.0, 1000.0, 3000.0, 10000.0).forEach { f ->
                drawLine(sig.scopeLine, Offset(x(f), 0f), Offset(x(f), size.height))
            }
            for (d in 10..40 step 10) drawLine(sig.scopeLine, Offset(0f, y(top - d)), Offset(size.width, y(top - d)))
            val p = Path()
            pts.forEachIndexed { i, (f, db) -> if (i == 0) p.moveTo(x(f), y(db)) else p.lineTo(x(f), y(db)) }
            drawPath(p, sig.phosphor, style = Stroke(2f))
        }
        // each label under its frequency on the log axis (the last one ends at the edge)
        val marks = listOf(100.0 to tr("100 Hz"), 300.0 to tr("300"), 1000.0 to tr("1k"), 3000.0 to tr("3k"), 10000.0 to tr("10k"), 22000.0 to tr("22k"))
        androidx.compose.ui.layout.Layout({
            marks.forEach { Text(it.second, fontSize = 10.sp, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        }, Modifier.fillMaxWidth()) { ms, c ->
            val ps = ms.map { it.measure(c.copy(minWidth = 0)) }
            val w = c.maxWidth
            layout(w, ps.maxOf { it.height }) {
                ps.forEachIndexed { i, p ->
                    val at = (w * ln(marks[i].first / 100.0) / ln(220.0)).toInt()
                    p.place((at - if (i == 0) 0 else p.width / 2).coerceIn(0, w - p.width), 0)
                }
            }
        }
        Hint(tr("Response, 0 to -50 dB below its best (grid every 10 dB)."))
    }
}
