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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.clickable
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.phonon.app.RxStatusView
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.material3.OutlinedTextField
import androidx.compose.foundation.text.selection.SelectionContainer

/**
 * Receive (the mockup's rxScreen): Listen / Stop, the lamps and meters, the picture as it
 * arrives, the result, what was saved, the waterfall, the preamble log. A phone: one column
 * (buttons first); a wide window: three panes.
 */
@Composable
fun ReceiveScreen(wide: Boolean) {
    val m = RxModel
    val s = SettingsStore.current
    // a wide window (the author): the picture as tall as the window allows; beside it a column with the controls, the lamp strip,
    // the meters, the waterfall, then results and logs. The picture on the left by default, as
    // in ham radio programs (the author); Settings can put it on the right.
    if (wide) Row(Modifier.fillMaxSize().padding(16.dp), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        @Composable
        fun side() = Column(Modifier.width(440.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            RxButtons(); RxStatus(m.status, m.levelDb, s, waterfall = false)
            if (s.waterfall) ScopePanel(s, height = 200.dp)
            RxFileCard(); RxResultCard(); RxSaved(); RxLog()
        }
        if (s.pictureRight) side()
        // the whole height: the packets are on the strip in the status card (the author,
        // 2026-12-14: the map under the picture showed them twice)
        RxPicture(Modifier.weight(1f).fillMaxHeight())
        if (!s.pictureRight) side()
    }
    // the phone: Listen / Stop pinned at the bottom (the author, 2026-12-15)
    else PhonePanes({ RxButtons() }) {
        RxStatus(m.status, m.levelDb, s); RxPicture(); RxFileCard(); RxResultCard(); RxSaved(); RxLog()
    }
}

@Composable
private fun RxButtons() {
    val m = RxModel
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        // Listen and Open WAV side by side; while listening they are one Stop, after it two
        // again, as Transmit and Send more on the transmit bar (the author, 2026-12-15). One
        // row of the same height either way (layout check L7: nothing jumps at Listen / Stop)
        if (m.listening) Button(onClick = { m.stop() }, enabled = !m.stopping, modifier = Modifier.fillMaxWidth().height(56.dp),
            colors = ButtonDefaults.buttonColors(containerColor = LocalSignal.current.bad)) {
            Text(if (m.stopping) tr("Stopping…") else tr("Stop listening"), fontSize = 17.sp, fontWeight = FontWeight.SemiBold,
                maxLines = 1)
        }
        else Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Button(onClick = { m.listen() }, modifier = Modifier.weight(1f).height(56.dp)) {
                Text(tr("Listen"), fontSize = 17.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
            }
            OutlinedButton(onClick = { m.openRecording() }, modifier = Modifier.height(56.dp), colors = barOutlinedColors()) {
                Text(tr("Open WAV…"), maxLines = 1)
            }
        }
        Hint(m.statusLine)
    }
}

/** ok / warn / bad / off -> a colour; the word goes next to it (never colour alone). */
@Composable
internal fun lampColor(state: String): Color {
    val sig = LocalSignal.current
    return when (state) { "ok" -> sig.ok; "warn" -> sig.warn; "bad" -> sig.bad; else -> sig.faint }
}

/**
 * The status card: the lamps in a column on the left, the waterfall beside them (what the
 * input hears and how far reception got, side by side), the level and SNR meters below.
 * With the waterfall off (Settings) the lamps stand in one row above the meters.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun RxStatus(st: RxStatusView?, level: Double?, s: Settings, waterfall: Boolean = s.waterfall) {
    Section(null) {
        // one strip of the stages; beside the waterfall it stands upright and fills from the
        // bottom (input at the foot, picture at the top, like a level meter; the author)
        if (waterfall) Row(Modifier.height(androidx.compose.foundation.layout.IntrinsicSize.Min),
            horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            LampStrip(st, vertical = true, modifier = Modifier.width(84.dp).fillMaxHeight())
            ScopePanel(s, Modifier.weight(1f), compact = true)
        } else LampStrip(st, vertical = false, modifier = Modifier.fillMaxWidth().height(30.dp))
        Meters(st, level)
        // the packets last: no text under them (the author, 2026-12-14: "packets x of K",
        // "complete" and the SNR lines repeated what the strip, the lamps and the meters
        // show, and took three lines of the screen)
        RxPacketStrip()
    }
}

/**
 * How far reception got (Phonon: input ... picture; SSTV: its own names) as ONE strip of
 * joined segments, each in its state's colour with its word inside (never colour alone).
 * Across: input on the left. Upright: input at the bottom, picture at the top.
 *
 * The core decides the states (rx_status.rs): an ended transmission's result holds 5 s,
 * then shows pale ("pale") until 20 s, then goes out. The last lamp is named by what
 * arrives ("content": picture, file, text, voice, encrypted). While a transmission
 * without a pilot is received ("pilot_merged") the pilot segment shrinks into input.
 * Every colour change fades in ~0.2 s, like an incandescent bulb, instead of blinking
 * (the author, 2026-12-02); the animations run only while something changes.
 */
@Composable
internal fun LampStrip(st: RxStatusView?, vertical: Boolean, modifier: Modifier) {
    val names = LAMP_NAMES
    val content = st?.content ?: "picture"
    val labels = st?.labels ?: (names.dropLast(1) + content)
    val pale = st?.pale?.toSet() ?: emptySet()
    val merged = st?.pilotMerged == true
    // the strip itself is skipped while no lamp changes: a status comes up to 10 times a
    // second, mostly with a new SNR only (budget check: 6 segments composed again each time)
    LampStripOf(Lamps(names.map { st?.lamp(it) ?: "off" }, labels, pale, merged, st?.pictureShare?.toFloat() ?: 0f),
        vertical, modifier)
}

/**
 * Says "no height of my own" when a parent asks for intrinsic heights (a Row with
 * IntrinsicSize.Min): the upright lamp strip's words and spacing asked for more than a small
 * waterfall (154 dp vs 140), and while the pilot segment shrinks its weight goes to 0, and a
 * Column's intrinsic height divides a child's height by its weight: the strip stood the whole
 * screen high for a frame (live on the phone 2026-12-05, LampStripLayoutTest). Measuring is
 * unchanged: it still fills the height it is given.
 */
private object NoIntrinsicHeight : androidx.compose.ui.layout.LayoutModifier {
    override fun androidx.compose.ui.layout.MeasureScope.measure(
        measurable: androidx.compose.ui.layout.Measurable, constraints: androidx.compose.ui.unit.Constraints,
    ): androidx.compose.ui.layout.MeasureResult {
        val p = measurable.measure(constraints)
        return layout(p.width, p.height) { p.place(0, 0) }
    }
    override fun androidx.compose.ui.layout.IntrinsicMeasureScope.minIntrinsicHeight(
        measurable: androidx.compose.ui.layout.IntrinsicMeasurable, width: Int) = 0
    override fun androidx.compose.ui.layout.IntrinsicMeasureScope.maxIntrinsicHeight(
        measurable: androidx.compose.ui.layout.IntrinsicMeasurable, width: Int) = 0
}

private val LAMP_NAMES = listOf("input", "pilot", "preamble", "header", "data", "picture")

/** What the lamp strip shows; equal values = nothing to draw again. */
@androidx.compose.runtime.Immutable
internal data class Lamps(val states: List<String>, val labels: List<String>, val pale: Set<String>, val merged: Boolean,
                           /** the last lamp's fill while it is "warn" (content arriving), 0..1 */
                           val share: Float = 0f)

@Composable
internal fun LampStripOf(lamps: Lamps, vertical: Boolean, modifier: Modifier) {
    val names = LAMP_NAMES
    val (states, labels, pale, merged, share) = lamps
    // 1 = the pilot segment shown, 0 = merged into input (input takes its share)
    val pilotShare by animateFloatAsState(if (merged) 0f else 1f, tween(250), label = "pilot")
    val sig = LocalSignal.current
    val idle = MaterialTheme.colorScheme.surfaceVariant
    val order = if (vertical) names.indices.reversed() else names.indices
    @Composable
    fun segment(i: Int, m: Modifier) {
        val state = states[i]
        val lit = state != "off"
        val faint = names[i] in pale
        val target = when {
            !lit -> idle
            faint -> lerp(lampColor(state), idle, 0.6f)
            else -> lampColor(state)
        }
        val ink = Color(0xFF06110B)
        // the last lamp while its content arrives: lit only up to the share received (upright
        // from the bottom like a level meter, across from the left), the rest unlit; the
        // word stays on top (the author, 2026-12-14). Its fill moves like the colours, ~0.2 s.
        val filling = i == names.lastIndex && state == "warn" && !faint
        // when filling begins the fill jumps to the share at once: animated from the full lamp
        // it ran down from full for 0.2 s at every start (the author, 2026-12-14); from then
        // on it moves like the colours
        val fillA = androidx.compose.runtime.remember { androidx.compose.animation.core.Animatable(1f) }
        androidx.compose.runtime.LaunchedEffect(filling) { fillA.snapTo(if (filling) share.coerceIn(0f, 1f) else 1f) }
        androidx.compose.runtime.LaunchedEffect(share) { if (filling) fillA.animateTo(share.coerceIn(0f, 1f), tween(220)) }
        val fill = fillA.value
        val bg by animateColorAsState(target, tween(220), label = "lamp")
        // a filling lamp is partly unlit: the theme's text colour reads on both parts
        val text = MaterialTheme.colorScheme.onSurface
        val fg by animateColorAsState(when { !lit -> sig.faint; faint -> ink.copy(alpha = 0.55f); filling -> text; else -> ink },
            tween(220), label = "word")
        val lampBox = if (fill >= 1f) m.background(bg) else m.background(idle).drawBehind {
            if (vertical) drawRect(bg, Offset(0f, size.height * (1f - fill)), Size(size.width, size.height * fill))
            else drawRect(bg, Offset.Zero, Size(size.width * fill, size.height))
        }
        Box(lampBox, contentAlignment = Alignment.Center) {
            Text(lampWord(labels.getOrElse(i) { names[i] }), fontSize = 11.sp, maxLines = 1, softWrap = false,
                fontWeight = if (lit && !faint) FontWeight.SemiBold else FontWeight.Normal, color = fg)
        }
    }
    // the weight of each segment: input grows by what the pilot gives up
    fun share(i: Int) = when (i) { 0 -> 2f - pilotShare; 1 -> pilotShare; else -> 1f }
    val shape = RoundedCornerShape(8.dp)
    // upright, it takes the height of what stands beside it (the waterfall) and never sets it
    if (vertical) Column(modifier.then(NoIntrinsicHeight).clip(shape), verticalArrangement = Arrangement.spacedBy(2.dp)) {
        order.forEach { i -> key(i) { if (share(i) > 0.01f) segment(i, Modifier.weight(share(i)).fillMaxWidth()) } }
    } else Row(modifier.clip(shape), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
        order.forEach { i -> key(i) { if (share(i) > 0.01f) segment(i, Modifier.weight(share(i)).fillMaxHeight()) } }
    }
}

@Composable
private fun Meters(st: RxStatusView?, level: Double?) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        // input level: the bar spans -60 (silent) ... 0 dBFS; above -3 = clipping (red)
        Meter("Level", level?.let { String.format(java.util.Locale.US, "%.0f dBFS", it) } ?: "—",
            frac = level?.let { ((it + 60) / 60).toFloat() } ?: 0f, mark = null,
            color = if (level != null && level > -3) LocalSignal.current.bad else if (level != null && level < -50)
                LocalSignal.current.faint else LocalSignal.current.ok)
        // SNR 0 ... 40 dB; the line = what the transmission's modem needs
        val snr = st?.snrDb
        val need = st?.needDb
        Meter("SNR", snr?.let { String.format(java.util.Locale.US, "%.1f dB", it) } ?: "—",
            frac = snr?.let { (it / 40).toFloat() } ?: 0f, mark = need?.let { (it / 40).toFloat() },
            color = if (snr != null && need != null && snr < need) LocalSignal.current.warn else LocalSignal.current.ok)
    }
}

/** One line: a short name, the bar, the value. */
@Composable
private fun Meter(title: String, value: String, frac: Float, mark: Float?, color: Color) {
    val track = MaterialTheme.colorScheme.surfaceVariant
    val markColor = MaterialTheme.colorScheme.onSurface
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(title, fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.width(40.dp))
        Canvas(Modifier.weight(1f).height(10.dp).clip(RoundedCornerShape(5.dp))) {
            drawRect(track)
            drawRect(color, size = Size(size.width * frac.coerceIn(0f, 1f), size.height))
            if (mark != null) {
                val x = size.width * mark.coerceIn(0f, 1f)
                drawLine(markColor, Offset(x, 0f), Offset(x, size.height), 3f)
            }
        }
        Text(value, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, fontFamily = FontFamily.Monospace,
            textAlign = TextAlign.End, modifier = Modifier.width(76.dp))
    }
}

@Composable
private fun RxPicture(size: Modifier = Modifier.fillMaxWidth().aspectRatio(4f / 3f)) {
    val m = RxModel
    val sig = LocalSignal.current
    // the area stays when a file or a message arrives instead of a picture (layout check L8:
    // it vanished and the packet map jumped up by its height); it names what is arriving,
    // the file card below has the details
    val f = m.file
    Box(size.clip(RoundedCornerShape(10.dp)).background(sig.scope),
        contentAlignment = Alignment.Center) {
        val pic = m.picture
        // a text message received complete: the text itself here, not only its file's name
        // (the author, 2026-12-18: the panel said "message.txt", the text was in a card
        // below it); it scrolls in the panel, the tag at the bottom leaves its last line free
        // a long one shows as it arrives, grey until it is complete and checked (ROADMAP 4)
        val message = f?.message?.takeIf { f.text == true && pic == null && it.isNotEmpty() }
        val arriving = f?.complete != true
        if (pic != null) Image(pic, null, Modifier.fillMaxSize(), contentScale = ContentScale.Fit,
            filterQuality = FilterQuality.Medium)
        else if (message != null) SelectionContainer(Modifier.fillMaxSize()) {   // long press: copy it
            Text(message, Modifier.fillMaxSize().verticalScroll(rememberScrollState())
                .padding(start = 16.dp, end = 16.dp, top = 14.dp, bottom = 32.dp),
                fontSize = 17.sp, color = if (arriving) sig.scopeFg else Color.White)
        }
        else Text(when {
            f != null -> f.name?.takeIf { it.isNotEmpty() } ?: tr("a file")
            m.listening -> tr("Listening… nothing received yet.")
            else -> tr("Press Listen and put the device next to the radio's speaker.")
        }, color = sig.scopeFg, textAlign = TextAlign.Center, modifier = Modifier.padding(24.dp))
        FrontLine(Modifier.matchParentSize())      // also before any of the picture is drawn
        if (m.caption.isNotEmpty()) PicTag(m.caption.uppercase(), Modifier.align(Alignment.BottomStart))
        // save it where you choose, right on the picture (the result card's button is often out of sight)
        if (pic != null) PicTag(tr("Save…"), Modifier.align(Alignment.TopEnd), onClick = { m.savePictureAs() })
    }
}

/**
 * Two lines over the part now arriving (the author, 2026-12-14), across its width (a tile:
 * with a thin frame around it): amber where its exact rows end (above it: received; below:
 * the preview or the decoder's guess), and a thin white one creeping ahead of it as in
 * MMSSTV, where its data is landing now. Led by the packets, not by the drawing (that came a macroblock row and
 * a drawing late): the part's top + (highest source packet + 1) / K of its height, and
 * between packets it moves on at their measured pace, at most one burst (a block) ahead.
 * WebP bytes are not spread evenly over the rows, so it never stands above the rows already
 * shown exact (RxModel.fronts). A new part: it jumps there. Only drawn: a frame clock
 * redraws the canvas while packets come, nothing is composed again.
 */
@Composable
private fun androidx.compose.foundation.layout.BoxScope.FrontLine(modifier: Modifier) {
    val m = RxModel
    // an AV1 picture with a preview (layout 5; the author, 2026-12-14): ONE still white line
    // where the exact rows end, the preview below it; it moves only when more rows are exact
    m.fronts.values.firstOrNull { it.fixed }?.let { f ->
        Canvas(modifier) {
            val s = minOf(size.width / f.w, size.height / f.h)
            val ox = (size.width - f.w * s) / 2
            val oy = (size.height - f.h * s) / 2
            val y = oy + f.y * s
            drawLine(Color.Black.copy(alpha = 0.6f), Offset(ox, y), Offset(ox + f.w * s, y), 3.dp.toPx())
            drawLine(Color.White, Offset(ox, y), Offset(ox + f.w * s, y), 1.dp.toPx())
        }
        return
    }
    val front = m.fronts[m.arriving] ?: return
    // the clock the line moves by: every frame while packets come (up to 2 s after the
    // last), then it stands still and the loop only looks four times a second
    val clock = androidx.compose.runtime.produceState(System.currentTimeMillis(), front.obj) {
        while (true) {
            if (System.currentTimeMillis() - m.lastPacketAt < 2000)
                androidx.compose.runtime.withFrameMillis { value = System.currentTimeMillis() }
            else kotlinx.coroutines.delay(250)
        }
    }
    val line = LocalSignal.current.warn          // amber: arriving now, as the lamp
    Canvas(modifier) {
        val now = clock.value
        val (l, top, r, b) = front.box
        val k = m.mapRows[front.obj]?.k ?: 0
        val src = m.sourceTop(front.obj)
        val landing = if (k <= 0) 0f else {
            val ahead = if (src >= k) 0f else (m.packetRate * (now - m.lastPacketAt)).coerceIn(0f, m.aheadCap.toFloat())
            ((src + ahead) / k).coerceIn(0f, 1f)
        }
        val exact = front.y.toFloat()
        val yPic = maxOf(exact, top + (b - top) * landing)
        // the picture's place in the box (ContentScale.Fit: scaled to fit, centred)
        val s = minOf(size.width / front.w, size.height / front.h)
        val ox = (size.width - front.w * s) / 2
        val oy = (size.height - front.h * s) / 2
        if (r - l < front.w || b - top < front.h) drawRect(line.copy(alpha = 0.6f), Offset(ox + l * s, oy + top * s),
            Size((r - l) * s, (b - top) * s), style = androidx.compose.ui.graphics.drawscope.Stroke(1.dp.toPx()))
        fun y(v: Float) = oy + v.coerceIn(top.toFloat(), b.toFloat()) * s
        // each with a dark edge under it: it reads on a bright picture too
        if (exact > top) {                       // (nothing of the part exact yet: only the white one)
            val ye = y(exact)
            drawLine(Color.Black.copy(alpha = 0.5f), Offset(ox + l * s, ye), Offset(ox + r * s, ye), 4.dp.toPx())
            drawLine(line, Offset(ox + l * s, ye), Offset(ox + r * s, ye), 2.dp.toPx())
        }
        val yr = y(yPic)
        drawLine(Color.Black.copy(alpha = 0.6f), Offset(ox + l * s, yr), Offset(ox + r * s, yr), 3.dp.toPx())
        drawLine(Color.White, Offset(ox + l * s, yr), Offset(ox + r * s, yr), 1.dp.toPx())
    }
}

/** A receive map cell's colour for packets from..until of row [r]: received in its FEC-margin
 *  colour, pale when it came after its part had K packets already (not needed: RxModel.late;
 *  a repair packet that was needed stays bright, the author 2026-12-15), grey not (yet);
 *  several packets per cell: the shade says how many arrived (a late one counts a third),
 *  the colour the worst margin among them. */
private fun rxCellColor(sig: Signal, faint: Color): (MapRowRx, Int, Int) -> Color {
    val m = RxModel
    // margin class -> colour (-1: kept from an earlier transmission, not known: green)
    val some = shareColor(sig.ok, sig.warn, 0.5f)
    fun col(c: Int) = when (c) { 2 -> sig.warn; 1 -> some; else -> sig.ok }
    return { r, from, until ->
        if (until - from == 1) {
            val c = col(m.margin(r.obj, from))
            if (m.received(r.obj, from)) (if (m.late(r.obj, from)) c.copy(alpha = 0.3f) else c) else faint
        } else {
            val got = (from until until).filter { m.received(r.obj, it) }
            val weight = got.sumOf { if (m.late(r.obj, it)) 0.3 else 1.0 }
            shareColor(faint, col(got.maxOfOrNull { m.margin(r.obj, it) } ?: 0), (weight / (until - from)).toFloat())
        }
    }
}

/**
 * The packets in one strip of fixed height under the SNR meter (the author, 2026-12-14): the
 * parts side by side, each as wide as its packets, a gap at each part's K with a small
 * "412/495" under it where it fits (K of N: the packets that part needs of all sent, as on the transmit screen; repair packets after it,
 * lighter). Always there, empty before a transmission, so the status card never changes its
 * height (layout check L5). The packets are read while DRAWING only: a new
 * packet redraws this canvas and composes nothing (RULES 5 budget, RecomposeBudgetTest).
 */
@Composable
private fun RxPacketStrip() {
    val m = RxModel
    val sig = LocalSignal.current
    val faint = MaterialTheme.colorScheme.surfaceVariant
    val cellColor = rxCellColor(sig, faint)
    // "412/495" measured once per value (a text layout per draw would cost on every packet;
    // a transmission has a few parts, so the cache stays tiny; cleared if N keeps changing)
    val measurer = androidx.compose.ui.text.rememberTextMeasurer()
    val kColor = MaterialTheme.colorScheme.onSurfaceVariant
    val kLabels = androidx.compose.runtime.remember(measurer, kColor) {
        HashMap<Pair<Int, Int>, androidx.compose.ui.text.TextLayoutResult>()
    }
    fun kLabel(k: Int, n: Int) = kLabels.also { if (it.size > 64) it.clear() }.getOrPut(k to n) {
        measurer.measure("$k/$n", androidx.compose.ui.text.TextStyle(fontSize = 9.sp, color = kColor))
    }
    androidx.compose.foundation.Canvas(Modifier.fillMaxWidth().height(24.dp)) {
        @Suppress("UNUSED_VARIABLE") val v = m.mapVersion       // redraw on new packets
        val strip = 12.dp.toPx()
        val rows = m.mapRows.values.sortedBy { it.obj }
        if (rows.isEmpty()) { drawRect(faint, size = Size(size.width, strip)); return@Canvas }
        val between = 4.dp.toPx()
        val room = size.width - between * (rows.size - 1)
        val total = rows.sumOf { it.n.coerceAtLeast(1) }.toFloat()
        // every part at least this wide (a preview of 2-6 packets beside a picture of
        // hundreds was a few pixels, narrower than its K gap: no cells, no "K")
        val least = minOf(12.dp.toPx(), room / rows.size)
        val spread = room - least * rows.size
        var lastLabelEnd = Float.NEGATIVE_INFINITY
        var x = 0f
        rows.forEach { r ->
            val w = least + spread * r.n.coerceAtLeast(1) / total
            val gapX = drawPacketStrip(x, w, r.n, r.k, strip) { from, until -> cellColor(r, from, until) }
            // "412/495" under the gap (kept inside the strip), unless it would touch the one
            // before (many narrow parts)
            val label = kLabel(r.k, r.n)
            val labelW = label.size.width.toFloat()
            val left = maxOf(gapX - labelW / 2, x).coerceAtMost(size.width - labelW)
            if (!gapX.isNaN() && left > lastLabelEnd + 2.dp.toPx() && left >= 0f) {
                drawText(label, topLeft = Offset(left, strip + 1.dp.toPx()))
                lastLabelEnd = left + labelW
            }
            x += w + between
        }
    }
}

@Composable
private fun RxResultCard() {
    val r = RxModel.result ?: return
    val sig = LocalSignal.current
    Section(null) {
        Text(r.title, fontSize = 20.sp, fontWeight = FontWeight.SemiBold, color = if (r.ok) sig.ok else sig.warn)
        r.lines.forEach { Text(it, fontSize = 13.sp, fontFamily = FontFamily.Monospace) }
        if (RxModel.picture != null) OutlinedButton(onClick = { RxModel.savePictureAs() }) { Text(tr("Save picture as…")) }
        if (!r.ok && RxModel.listening) Hint(tr("Still listening: the next transmission of this picture (again, Send more, a beacon) fills in what is missing."))
    }
}

@Composable
private fun RxSaved() {
    val items = RxModel.saved
    if (items.isEmpty()) return
    val sig = LocalSignal.current
    Section(tr("Received · auto-saved")) {
        items.take(12).forEach {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.size(8.dp).clip(CircleShape).background(if (it.ok) sig.ok else sig.warn))
                Text(it.name, fontSize = 12.sp, fontFamily = FontFamily.Monospace, modifier = Modifier.weight(1f))
                // a voice message plays from the list too
                if (it.name.endsWith(".opus") || it.name.endsWith(".ogg")) Text(tr("▶"), fontSize = 18.sp,
                    modifier = Modifier.clickable { UiHooks.playAudio(java.io.File(RxModel.receivedDir, it.name).path) }.padding(horizontal = 8.dp))
            }
        }
        Hint(trf("In %s", RxModel.receivedDir.path))
    }
}

@Composable
private fun RxLog() {
    Section(tr("Preamble log · newest first")) {
        if (RxModel.log.isEmpty()) Hint(tr("No preambles yet."))
        Column(Modifier.heightIn(max = 260.dp)) {
            RxModel.log.take(20).forEach { Text(it, fontSize = 11.sp, fontFamily = FontFamily.Monospace) }
        }
    }
}


/**
 * A file, a text message or encrypted / signed content: the passphrase field, the message,
 * the file's name and size, and who signed it (green trusted, amber unknown key, red
 * otherwise: colour AND words).
 */
@Composable
private fun RxFileCard() {
    val m = RxModel
    val f = m.file ?: return
    // a text message shown in the panel with nothing to go with it: no empty card
    if (f.text == true && f.complete == true && f.locked != true && f.bad.isNullOrEmpty()
        && m.savedFile == null && f.signature == null) return
    val sig = LocalSignal.current
    val size = f.size ?: 0
    val sizeText = when {
        size < 1000 -> "$size B"
        size < 1_000_000 -> String.format(java.util.Locale.US, "%.1f kB", size / 1000.0)
        else -> String.format(java.util.Locale.US, "%.2f MB", size / 1e6)
    }
    Section(null) {
        when {
            f.locked == true -> {
                Text(tr("Encrypted · received complete"), fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
                Hint(if (f.wrong == true) tr("Wrong passphrase (or the data was changed): check it with the sender and try again.")
                     else tr("It opens only with the sender's passphrase."))
                OutlinedTextField(m.passphrase, { m.passphrase = it }, Modifier.fillMaxWidth(),
                    label = { Text(tr("Passphrase")) }, singleLine = true,
                    visualTransformation = PasswordVisualTransformation())
                Button(onClick = { m.openSealed() }, enabled = !m.opening && m.passphrase.isNotEmpty()) {
                    Text(if (m.opening) tr("Opening…") else tr("Open"))
                }
            }
            !f.bad.isNullOrEmpty() -> Text(trf("Received, but it cannot be opened: %s", f.bad), color = sig.bad)
            f.complete != true -> Text(trf("Receiving %s%s: %d of %d part(s)",
                if (f.sealed == true) tr("an encrypted file") else if (f.text == true) tr("a text message") else (f.name ?: "").ifEmpty { tr("a file") },
                if (size > 0) ", $sizeText" else "",
                f.parts ?: 0, f.n ?: 0),
                fontWeight = FontWeight.SemiBold)
            // a text message: its text is in the picture's panel (RxPicture); here only what
            // goes with it (save it elsewhere, who signed it)
            f.text == true -> {}
            else -> {
                Text(f.name ?: "", fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
                Text(sizeText + (if (f.crcOk == true) "" else "  ·  CRC MISMATCH: damaged"),
                    color = if (f.crcOk == true) MaterialTheme.colorScheme.onSurface else sig.bad)
                if (f.voice == true) {
                    val p = m.voicePath
                    if (p != null) Button(onClick = { UiHooks.playAudio(p) }) { Text(tr("▶  Play voice message")) }
                    else Hint(tr("Voice message: in the received folder."))
                }
            }
        }
        // already in the received folder; "Save as…" puts a copy where you choose
        if (f.complete == true && m.savedFile != null) OutlinedButton(onClick = { m.saveFileAs() }) {
            Text(tr(if (f.text == true) "Save message as…" else "Save file as…"))
        }
        f.signature?.let { s ->
            Text(s.text, color = when (s.status) {
                "trusted" -> sig.ok; "unknown" -> sig.warn; else -> sig.bad })
            if (s.status == "unknown") OutlinedButton(onClick = { m.trustSigner(s.line) }) {
                Text(tr("Trust this key"))
            }
        }
    }
}
