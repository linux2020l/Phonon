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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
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
            Button(enabled = !busy, onClick = { c.record() }) { Text(tr("Record probe")) }
            OutlinedButton(enabled = !busy, onClick = { c.play() }) { Text(tr("Play probe")) }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedButton(enabled = !busy, onClick = { c.record(self = true) }) { Text(tr("Self-test (this device)")) }
            OutlinedButton(enabled = !busy, onClick = { c.openRecording() }) { Text(tr("Open recording")) }
        }
        when (c.state) {
            "recording", "self" -> {
                Text(String.format(Locale.US, "Recording %.0f s · input %s", c.seconds,
                    c.level?.let { String.format(Locale.US, "%.0f dBFS", it) } ?: "–"), fontWeight = FontWeight.SemiBold)
                if (c.state == "recording") Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(enabled = c.seconds > ChannelModel.PROBE_S, onClick = { c.analyse() }) { Text(tr("Analyse now")) }
                    OutlinedButton(onClick = { c.cancel() }) { Text(tr("Cancel")) }
                }
            }
            "playing" -> OutlinedButton(onClick = { c.cancel() }) { Text(tr("Stop")) }
        }
        if (c.note.isNotEmpty()) Text(c.note, fontSize = 13.sp)
        Hint(tr("Self-test: this device's own speaker to its own microphone (a rough look). The speaker and level are Transmit's (Speaker) and Settings' (Audio)."))
    }
}

/** The verdict: the modems this path carries, fastest first among the safe ones. */
@Composable
private fun ChannelVerdict() {
    val r = ChannelModel.report ?: return
    val sig = LocalSignal.current
    val t = TxModel
    val order = t.modems.map { it.id }
    val modems = r["modems"]!!.jsonArray.map { it.jsonObject }
        .map { Triple(it["id"]!!.jsonPrimitive.content, it["margin"]!!.jsonPrimitive.double, it["eff"]!!.jsonPrimitive.double) }
    // fastest = the highest net data rate (overhead aside: a small picture's airtime is all
    // preamble and header); the core's table order fills in until the rates are known
    androidx.compose.runtime.LaunchedEffect(r) { ChannelModel.computeRates(modems.map { it.first }) }
    fun speed(id: String) = ChannelModel.rates[id]?.let { -it } ?: (1e9 + order.indexOf(id).let { i -> if (i < 0) 999 else i })
    val safe = modems.filter { it.second >= 3.0 }.sortedBy { speed(it.first) }
    Section(tr("Verdict")) {
        val best = safe.firstOrNull()
        if (best != null) {
            Text(trf("This path carries %s", best.first), fontSize = 20.sp, fontWeight = FontWeight.SemiBold, color = sig.ok)
            Text(String.format(Locale.US, "margin %+.1f dB · %d modem(s) with a safe margin (≥ 3 dB)", best.second, safe.size), fontSize = 13.sp)
            Button(onClick = { TxModel.modem = best.first; TxModel.family = "digital" }) { Text(trf("Use %s on Transmit", best.first)) }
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
        r["bands"]!!.jsonArray.map { it.jsonObject }.forEach { b ->
            Text(String.format(Locale.US, "%-6s %5.0f-%5.0f Hz  SNR %4.0f  echo %4.0f  → %4.0f dB",
                b["name"]!!.jsonPrimitive.content, b["lo"]!!.jsonPrimitive.double, b["hi"]!!.jsonPrimitive.double,
                b["snr"]!!.jsonPrimitive.double, b["sir"]!!.jsonPrimitive.double, b["eff"]!!.jsonPrimitive.double),
                fontSize = 12.sp, fontFamily = FontFamily.Monospace)
        }
        Text(String.format(Locale.US, "clock %+.0f ppm · tuning %+.1f Hz · input peak %.0f dBFS · noise %.0f dBFS (3 kHz)",
            r["clock_ppm"]!!.jsonPrimitive.double, r["freq_offset_hz"]!!.jsonPrimitive.double,
            r["peak_dbfs"]!!.jsonPrimitive.double, r["noise_dbfs_3k"]!!.jsonPrimitive.double), fontSize = 12.sp)
        r["warnings"]!!.jsonArray.forEach { Text(tr("⚠ ") + it.jsonPrimitive.content, fontSize = 12.sp, color = sig.warn) }
        Hint(tr("SNR: the band's signal over the noise floor; echo: the useful sound over the echo that comes too late for the modem's guard time; → both together."))
    }
}

/** The frequency response: dB (0 = its best) over a log frequency axis, 100 Hz - 22 kHz. */
@Composable
private fun ResponsePlot(r: JsonObject) {
    val sig = LocalSignal.current
    val pts = r["response"]!!.jsonArray.map { it.jsonArray.let { p -> p[0].jsonPrimitive.double to p[1].jsonPrimitive.double } }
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
