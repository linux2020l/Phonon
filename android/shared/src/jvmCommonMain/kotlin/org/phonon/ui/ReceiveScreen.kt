package org.phonon.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonPrimitive

/**
 * Receive (the mockup's rxScreen): Listen / Stop, the lamps and meters, the picture as it
 * arrives, the result, what was saved, the waterfall, the preamble log. A phone: one column
 * (buttons first); a wide window: three panes.
 */
@Composable
fun ReceiveScreen(wide: Boolean) {
    val m = RxModel
    val s = SettingsStore.current
    if (wide) Panes(true, { RxButtons(); RxStatus(m.status, m.levelDb, s) },
        { RxPicture() },
        { RxResultCard(); RxSaved(); RxLog() })
    else Panes(false, {
        RxButtons(); RxStatus(m.status, m.levelDb, s); RxPicture(); RxResultCard(); RxSaved(); RxLog()
    })
}

@Composable
private fun RxButtons() {
    val m = RxModel
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (m.listening) Button(onClick = { m.stop() }, enabled = !m.stopping, modifier = Modifier.fillMaxWidth().height(56.dp),
            colors = ButtonDefaults.buttonColors(containerColor = LocalSignal.current.bad)) {
            Text(if (m.stopping) "Stopping…" else "Stop listening", fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
        } else Button(onClick = { m.listen() }, modifier = Modifier.fillMaxWidth().height(56.dp)) {
            Text("Listen", fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
        }
        OutlinedButton(onClick = { m.openRecording() }, enabled = !m.listening, modifier = Modifier.fillMaxWidth()) {
            Text("Open recording (WAV)")
        }
        Hint(m.statusLine)
    }
}

/** ok / warn / bad / off -> a colour; the word goes next to it (never colour alone). */
@Composable
private fun lampColor(state: String): Color {
    val sig = LocalSignal.current
    return when (state) { "ok" -> sig.ok; "warn" -> sig.warn; "bad" -> sig.bad; else -> sig.faint }
}

/**
 * The status card: the lamps in a column on the left, the waterfall beside them (what the
 * input hears and how far reception got, side by side), the level and SNR meters below. With
 * the waterfall off (Settings) the meters take its place next to the lamps.
 */
@Composable
fun RxStatus(st: JsonObject?, level: Double?, s: Settings) {
    Section(null) {
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
            Lamps(st)
            if (s.waterfall) Waterfall(RxModel.waterfall, s, Modifier.weight(1f), compact = true)
            else Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(10.dp)) { Meters(st, level) }
        }
        if (s.waterfall) Meters(st, level)
        st?.get("text")?.jsonPrimitive?.content?.takeIf { it.isNotEmpty() }?.let { Hint(it) }
        st?.get("progress")?.jsonPrimitive?.content?.takeIf { it.isNotEmpty() }?.let {
            Text(it, fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
        }
    }
}

/** How far reception got, top to bottom (Phonon: input ... picture; SSTV: its own names). */
@Composable
private fun Lamps(st: JsonObject?) {
    val names = listOf("input", "pilot", "preamble", "header", "data", "picture")
    val labels = st?.get("labels")?.jsonArray?.map { it.jsonPrimitive.content } ?: names
    Column(verticalArrangement = Arrangement.spacedBy(9.dp)) {
        names.forEachIndexed { i, n ->
            val state = st?.get(n)?.jsonPrimitive?.content ?: "off"
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Box(Modifier.size(11.dp).clip(CircleShape).background(lampColor(state)))
                Text(labels.getOrElse(i) { n }, fontSize = 13.sp)
            }
        }
    }
}

@Composable
private fun Meters(st: JsonObject?, level: Double?) {
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        // input level: -60 silent ... -12 hot ... -3 clipping
        Meter("Input level", level?.let { String.format(java.util.Locale.US, "%.0f dBFS", it) } ?: "—",
            frac = level?.let { ((it + 60) / 60).toFloat() } ?: 0f, mark = null,
            color = if (level != null && level > -3) LocalSignal.current.bad else if (level != null && level < -50)
                LocalSignal.current.faint else LocalSignal.current.ok, scale = listOf("−60 silent", "−12 hot", "−3 clip"))
        val snr = st?.get("snr_db")?.jsonPrimitive?.doubleOrNull
        val need = st?.get("need_db")?.jsonPrimitive?.doubleOrNull
        Meter("SNR and what the modem needs", snr?.let { String.format(java.util.Locale.US, "%.1f dB", it) } ?: "—",
            frac = snr?.let { (it / 40).toFloat() } ?: 0f, mark = need?.let { (it / 40).toFloat() },
            color = if (snr != null && need != null && snr < need) LocalSignal.current.warn else LocalSignal.current.ok,
            scale = listOf("0", "10", "20", "30", "40 dB"))
    }
}

@Composable
private fun Meter(title: String, value: String, frac: Float, mark: Float?, color: Color, scale: List<String>) {
    val sig = LocalSignal.current
    val track = MaterialTheme.colorScheme.surfaceVariant
    val markColor = MaterialTheme.colorScheme.onSurface
    Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            Text(title, fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Text(value, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, fontFamily = FontFamily.Monospace)
        }
        Canvas(Modifier.fillMaxWidth().height(10.dp).clip(RoundedCornerShape(5.dp))) {
            drawRect(track)
            drawRect(color, size = Size(size.width * frac.coerceIn(0f, 1f), size.height))
            if (mark != null) {
                val x = size.width * mark.coerceIn(0f, 1f)
                drawLine(markColor, Offset(x, 0f), Offset(x, size.height), 3f)
            }
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            scale.forEach { Text(it, fontSize = 10.sp, color = sig.faint) }
        }
    }
}

@Composable
private fun RxPicture() {
    val m = RxModel
    val sig = LocalSignal.current
    Box(Modifier.fillMaxWidth().aspectRatio(4f / 3f).clip(RoundedCornerShape(10.dp)).background(sig.scope),
        contentAlignment = Alignment.Center) {
        val pic = m.picture
        if (pic != null) Image(pic, null, Modifier.fillMaxSize(), contentScale = ContentScale.Fit,
            filterQuality = FilterQuality.Medium)
        else Text(if (m.listening) "Listening… nothing received yet." else "Press Listen and put the device next to the radio's speaker.",
            color = sig.scopeFg, textAlign = TextAlign.Center, modifier = Modifier.padding(24.dp))
        if (m.caption.isNotEmpty()) Text(m.caption.uppercase(), fontSize = 10.sp, color = sig.scopeFg,
            modifier = Modifier.align(Alignment.BottomStart).background(sig.scope.copy(alpha = 0.7f)).padding(6.dp))
    }
}

@Composable
private fun RxResultCard() {
    val r = RxModel.result ?: return
    val sig = LocalSignal.current
    Section(null) {
        Text(r.title, fontSize = 20.sp, fontWeight = FontWeight.SemiBold, color = if (r.ok) sig.ok else sig.warn)
        r.lines.forEach { Text(it, fontSize = 13.sp, fontFamily = FontFamily.Monospace) }
        if (!r.ok && RxModel.listening) Hint("Still listening: the next transmission of this picture (again, Send more, a beacon) fills in what is missing.")
    }
}

@Composable
private fun RxSaved() {
    val items = RxModel.saved
    if (items.isEmpty()) return
    val sig = LocalSignal.current
    Section("Received · auto-saved") {
        items.take(12).forEach {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.size(8.dp).clip(CircleShape).background(if (it.ok) sig.ok else sig.warn))
                Text(it.name, fontSize = 12.sp, fontFamily = FontFamily.Monospace)
            }
        }
        Hint("In ${RxModel.receivedDir.path}")
    }
}

@Composable
private fun RxLog() {
    Section("Preamble log · newest first") {
        if (RxModel.log.isEmpty()) Hint("No preambles yet.")
        Column(Modifier.heightIn(max = 260.dp)) {
            RxModel.log.take(20).forEach { Text(it, fontSize = 11.sp, fontFamily = FontFamily.Monospace) }
        }
    }
}
