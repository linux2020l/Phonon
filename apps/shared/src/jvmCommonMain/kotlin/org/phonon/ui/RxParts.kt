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

/*
 * The receive screen's own drawings, kept from UI v1 when it was removed (ROADMAP 1 "UI v2
 * the only one", 2026-12-20): the lamp strip, the lines over the arriving picture part and
 * the packet strip. UI v2's ReceiveScreen2 lays them out; they read RxModel while drawing.
 */

/** ok / warn / bad / off -> a colour; the word goes next to it (never colour alone). */
@Composable
internal fun lampColor(state: String): Color {
    val sig = LocalSignal.current
    return when (state) { "ok" -> sig.ok; "warn" -> sig.warn; "bad" -> sig.bad; else -> sig.faint }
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
internal fun androidx.compose.foundation.layout.BoxScope.FrontLine(modifier: Modifier) {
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
internal fun RxPacketStrip() {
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
