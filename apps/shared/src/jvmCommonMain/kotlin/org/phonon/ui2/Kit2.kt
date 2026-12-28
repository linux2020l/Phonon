package org.phonon.ui2

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.material3.Text
import androidx.compose.material3.Typography
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.verticalScroll
import androidx.compose.ui.Alignment
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.positionOnScreen
import androidx.compose.ui.unit.toSize
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.unit.TextUnit
import org.phonon.app.fontFromBytes
import org.phonon.ui.LocalSignal
import org.phonon.ui.RxModel
import org.phonon.ui.TxModel
import org.phonon.ui.UiHooks
import org.phonon.ui.tr

/*
 * UI v2's building blocks, from the mockup's CSS (docs/design/mockup/phonon_ui.html): an
 * instrument panel. Cards with a thin line, small upper-case headings, our own segments,
 * switches and buttons (not Material's look), IBM Plex Sans + Mono, icons drawn from the
 * mockup's SVG paths. The colours are the same tokens as the current UI (Theme.kt).
 */

/** IBM Plex, bundled (apps/fonts, SIL OFL 1.1). Loaded once, on first use; without the
 *  files (a test run) the system's sans / monospace stand in. */
object Plex {
    private fun family(files: List<Pair<String, FontWeight>>): FontFamily? {
        val fonts: List<Font> = files.mapNotNull { (name, w) ->
            runCatching { UiHooks.asset(name)?.let { fontFromBytes(name, it, w) } }.getOrNull()
        }
        return if (fonts.isEmpty()) null else FontFamily(fonts)
    }
    val sans: FontFamily by lazy {
        family(listOf("IBMPlexSans-Regular.ttf" to FontWeight.Normal, "IBMPlexSans-Medium.ttf" to FontWeight.Medium,
            "IBMPlexSans-SemiBold.ttf" to FontWeight.SemiBold, "IBMPlexSans-Bold.ttf" to FontWeight.Bold)) ?: FontFamily.Default
    }
    val mono: FontFamily by lazy {
        family(listOf("IBMPlexMono-Regular.ttf" to FontWeight.Normal, "IBMPlexMono-Medium.ttf" to FontWeight.Medium,
            "IBMPlexMono-SemiBold.ttf" to FontWeight.SemiBold)) ?: FontFamily.Monospace
    }
}

/** Numbers in columns: every digit the same width (the mockup's tabular-nums). */
private const val TNUM = "tnum"

/** Mono text style (values, file names, logs). */
fun monoStyle(size: Int = 12, weight: FontWeight = FontWeight.Normal, color: Color = Color.Unspecified) =
    TextStyle(fontFamily = Plex.mono, fontSize = size.sp, fontWeight = weight, color = color, fontFeatureSettings = TNUM)

/** Material's type scale, every style in Plex Sans: the screens of the current UI shown
 *  inside v2 (Transmit, Settings ... until they move) get the new type too. */
private fun plexTypography(): Typography {
    val t = Typography()
    val f = Plex.sans
    return Typography(
        displayLarge = t.displayLarge.copy(fontFamily = f), displayMedium = t.displayMedium.copy(fontFamily = f),
        displaySmall = t.displaySmall.copy(fontFamily = f), headlineLarge = t.headlineLarge.copy(fontFamily = f),
        headlineMedium = t.headlineMedium.copy(fontFamily = f), headlineSmall = t.headlineSmall.copy(fontFamily = f),
        titleLarge = t.titleLarge.copy(fontFamily = f), titleMedium = t.titleMedium.copy(fontFamily = f),
        titleSmall = t.titleSmall.copy(fontFamily = f), bodyLarge = t.bodyLarge.copy(fontFamily = f),
        bodyMedium = t.bodyMedium.copy(fontFamily = f), bodySmall = t.bodySmall.copy(fontFamily = f),
        labelLarge = t.labelLarge.copy(fontFamily = f), labelMedium = t.labelMedium.copy(fontFamily = f),
        labelSmall = t.labelSmall.copy(fontFamily = f),
    )
}

/** Plex for everything inside (inside PhononTheme, which gives the colours). */
@Composable
fun V2Theme(content: @Composable () -> Unit) {
    val typo = remember { plexTypography() }
    // the corners of Material's own parts (text fields and menus: extraSmall; cards: medium)
    // as Kit2's: 10 / 12 / 14 / 22 dp instead of Material's 4 / 8 / 12 / 16
    val shapes = remember {
        androidx.compose.material3.Shapes(extraSmall = RoundedCornerShape(10.dp), small = RoundedCornerShape(12.dp),
            medium = RoundedCornerShape(14.dp), large = RoundedCornerShape(22.dp))
    }
    MaterialTheme(colorScheme = MaterialTheme.colorScheme, typography = typo, shapes = shapes) {
        // no colour here: a colour in the text style wins over LocalContentColor, and the words on
        // an accent button came out light on light (each Surface / button gives its own)
        ProvideTextStyle(TextStyle(fontFamily = Plex.sans, fontSize = 15.sp), content = content)
    }
}

/** The mockup's colour tokens by their CSS names (--line, --muted, --raised ...). */
@Immutable
data class Tok(
    val bg: Color, val surface: Color, val raised: Color, val line: Color, val fg: Color, val muted: Color,
    val faint: Color, val accent: Color, val onAccent: Color, val accentSoft: Color,
    val ok: Color, val warn: Color, val bad: Color, val air: Color,
    val scope: Color, val scopeLine: Color, val scopeFg: Color,
)

@Composable
fun tok(): Tok {
    val c = MaterialTheme.colorScheme
    val s = LocalSignal.current
    return Tok(c.background, c.surface, c.surfaceVariant, c.outline, c.onSurface, c.onSurfaceVariant, s.faint,
        c.primary, c.onPrimary, c.primaryContainer, s.ok, s.warn, s.bad, s.air, s.scope, s.scopeLine, s.scopeFg)
}

// ------------------------------------------------------------------ icons

/**
 * The mockup's icons (24 x 24 SVG paths, its `I` table) drawn as vectors. A pair = one
 * path and whether it is filled (else stroked, round ends). Circles and rounded rectangles
 * are written as arcs, since a path string has no <circle>.
 */
enum class Ico(val stroke: Float, vararg val paths: Pair<String, Boolean>) {
    Play(2f, "M7 4.5v15l13-7.5z" to true),
    Stop(2f, "M8 6h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2z" to true),
    Mic(2f, "M12 3a3 3 0 0 1 3 3v5a3 3 0 0 1-6 0V6a3 3 0 0 1 3-3z" to false, "M5 11a7 7 0 0 0 14 0M12 18v3" to false),
    Save(2f, "M12 3v12M7 10l5 5 5-5M4 20h16" to false),
    Plus(2f, "M12 5v14M5 12h14" to false),
    Warn(2f, "M12 3l10 18H2z" to false, "M12 10v5M12 18v.5" to false),
    Lock(2f, "M6 11h12a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2v-6a2 2 0 0 1 2-2z" to false, "M8 11V7a4 4 0 0 1 8 0v4" to false),
    Check(2.2f, "M2 12a10 10 0 1 0 20 0a10 10 0 1 0-20 0" to false, "M7 12.5l3.2 3L17 9" to false),
    Part(2.2f, "M2 12a10 10 0 1 0 20 0a10 10 0 1 0-20 0" to false, "M12 2a10 10 0 0 1 0 20z" to true),
    ShieldOk(2f, SHIELD to false, "M8.5 12l2.5 2.5 4.5-5" to false),
    ShieldQ(2f, SHIELD to false, "M9.8 9.5a2.3 2.3 0 1 1 3.2 2.1c-.7.3-1 .8-1 1.5M12 16.5v.3" to false),
    ShieldX(2f, SHIELD to false, "M9 9l6 6M15 9l-6 6" to false),
    ShieldW(2f, SHIELD to false, "M12 8v5M12 16v.3" to false),
    Img(1.8f, "M5 4h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z" to false,
        "M3 16l5-5 4 4 3-3 6 6" to false, "M14.4 9a1.6 1.6 0 1 0 3.2 0a1.6 1.6 0 1 0-3.2 0" to false),
    Pin(1.8f, "M12 21s-7-6.5-7-11.5a7 7 0 0 1 14 0c0 5-7 11.5-7 11.5z" to false, "M9.5 9.5a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0-5 0" to false),
    File(1.8f, "M6 2h8l5 5v15H6z" to false, "M14 2v5h5" to false),
    Chev(2.4f, "M9 4.5l7.5 7.5-7.5 7.5" to false),
    Wave(2f, "M3 12h3l3-7 4 14 3-7h5" to false),
    Trash(2f, "M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3" to false),
    Sort(2f, "M8 4v16M4 16l4 4 4-4M16 20V4M12 8l4-4 4 4" to false),
    Rows(2f, "M8 6h13M8 12h13M8 18h13M3.5 6h.5M3.5 12h.5M3.5 18h.5" to false),
    Grid(2f, "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z" to false),
    Send(2f, "M4 12h15M13 6l6 6-6 6" to false),
    Close(2.4f, "M6 6l12 12M18 6L6 18" to false),
    Clip(2f, "M20.5 11.5l-8.6 8.6a5.3 5.3 0 0 1-7.5-7.5l8.6-8.6a3.5 3.5 0 0 1 5 5l-8.6 8.6a1.8 1.8 0 0 1-2.5-2.5l7.9-7.9" to false),
    Reply(2f, "M10 6l-6 6 6 6M4 12h9a7 7 0 0 1 7 7" to false),
    Copy(2f, "M9 9h11v11H9z" to false, "M5 15H4V4h11v1" to false),
    Pen(2f, "M4 20h4L19.5 8.5l-4-4L4 16z" to false),
    More(2f, "M12 5v.5M12 12v.5M12 19v.5" to false),
    ;
    /** Parsed once (paths are only read when drawn). */
    internal val parsed: List<Pair<Path, Boolean>> by lazy {
        paths.map { (d, fill) -> PathParser().parsePathString(d).toPath() to fill }
    }
}
private const val SHIELD = "M12 2l8 3v6c0 5-3.5 9-8 11-4.5-2-8-6-8-11V5z"

@Composable
fun Icon2(ico: Ico, modifier: Modifier = Modifier.size(20.dp), color: Color = androidx.compose.material3.LocalContentColor.current) {
    Canvas(modifier) {
        val k = size.minDimension / 24f
        scale(k, k, pivot = Offset.Zero) {
            ico.parsed.forEach { (p, fill) ->
                if (fill) drawPath(p, color)
                else drawPath(p, color, style = Stroke(ico.stroke, cap = StrokeCap.Round, join = StrokeJoin.Round))
            }
        }
    }
}

// ------------------------------------------------------------------ text

/** The small upper-case heading of a card (.h). */
@Composable
fun H(text: String, modifier: Modifier = Modifier) {
    Text(text.uppercase(), modifier, fontSize = 11.sp, fontWeight = FontWeight.SemiBold, letterSpacing = 1.sp,
        color = tok().muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
}

/** A muted line (.sub). */
@Composable
fun Sub(text: String, modifier: Modifier = Modifier, mono: Boolean = false) {
    if (mono) Text(text, modifier, style = monoStyle(12, color = tok().muted))
    else Text(text, modifier, fontSize = 13.sp, color = tok().muted, lineHeight = 18.sp)
}

// ------------------------------------------------------------------ containers

private val R_S = RoundedCornerShape(8.dp)
private val R_M = RoundedCornerShape(14.dp)

/** A card (.card): surface, a thin line, 14 dp corners, a heading with something at its right. */
@Composable
fun Card2(title: String? = null, modifier: Modifier = Modifier, raised: Boolean = false,
          trailing: (@Composable RowScope.() -> Unit)? = null, content: @Composable ColumnScope.() -> Unit) {
    val t = tok()
    Column(modifier.fillMaxWidth().clip(R_M).background(if (raised) t.raised else t.surface).border(1.dp, t.line, R_M)
        .padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        if (title != null || trailing != null) Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (title != null) H(title, Modifier.weight(1f)) else Spacer(Modifier.weight(1f))
            trailing?.invoke(this)
        }
        content()
    }
}

/**
 * A section that opens and closes (details.acc): a chevron that turns, the title, and on the
 * right a short summary of what is inside ("built-in mic · saving audio"), so a closed one
 * still tells its state.
 */
@Composable
fun Acc2(title: String, value: String, startOpen: Boolean = false, content: @Composable ColumnScope.() -> Unit) {
    val t = tok()
    var open by rememberSaveable(title) { mutableStateOf(startOpen) }
    val turn by animateFloatAsState(if (open) 90f else 0f, tween(150), label = "chev")
    Column(Modifier.fillMaxWidth().clip(R_M).background(t.surface).border(1.dp, t.line, R_M)) {
        Row(Modifier.fillMaxWidth().heightIn(min = 50.dp).clickable { open = !open }.padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Icon2(Ico.Chev, Modifier.size(16.dp).rotate(turn), t.muted)
            Text(title, fontWeight = FontWeight.SemiBold)
            Text(value, Modifier.weight(1f), style = monoStyle(12, color = t.muted), maxLines = 1,
                overflow = TextOverflow.Ellipsis, textAlign = androidx.compose.ui.text.style.TextAlign.End)
        }
        if (open) Column(Modifier.padding(start = 14.dp, end = 14.dp, bottom = 14.dp, top = 2.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp), content = content)
    }
}

/** A "scope" surface (.scope): stays dark in both themes, like the icon; a mono caption. */
@Composable
fun Scope(modifier: Modifier = Modifier, caption: String? = null, content: @Composable androidx.compose.foundation.layout.BoxScope.() -> Unit) {
    val t = tok()
    Box(modifier.clip(R_M).background(t.scope).border(1.dp, t.scopeLine, R_M), contentAlignment = Alignment.Center) {
        content()
        if (!caption.isNullOrEmpty()) Text(caption, Modifier.align(Alignment.TopStart).padding(horizontal = 10.dp, vertical = 8.dp)
            .background(t.scope.copy(alpha = 0.6f), R_S).padding(horizontal = 4.dp),
            style = monoStyle(11, color = t.scopeFg.copy(alpha = 0.85f)), letterSpacing = 0.5.sp)
    }
}

/** Name / value rows (.kv): the name muted on the left, the value in mono on the right. */
@Composable
fun Kv(rows: List<Pair<String, String>>) {
    val t = tok()
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        rows.forEach { (k, v) ->
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                Text(k, fontSize = 13.sp, color = t.muted)
                Text(v, Modifier.weight(1f), style = monoStyle(13), textAlign = androidx.compose.ui.text.style.TextAlign.End)
            }
        }
    }
}

/** A notice (.notice): amber, or red for [bad], with the warning sign. */
@Composable
fun Notice(text: String, bad: Boolean = false, modifier: Modifier = Modifier) {
    val t = tok()
    val c = if (bad) t.bad else t.warn
    Row(modifier.fillMaxWidth().clip(R_S).background(c.copy(alpha = 0.10f)).border(1.dp, c, R_S).padding(horizontal = 11.dp, vertical = 9.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Icon2(Ico.Warn, Modifier.size(18.dp).offset(y = 1.dp), c)
        Text(text, fontSize = 13.sp, lineHeight = 18.sp)
    }
}

// ------------------------------------------------------------------ controls

enum class BtnKind { Primary, Soft, Stop, Plain, Ghost }

/**
 * A button (.btn): 48 dp (xl: 60 dp, 18 sp), 12 dp corners, an icon before the word.
 * Primary = the accent; Soft = the accent's tint, a second main action beside a Primary one; Stop = the "on air" orange (the mockup's .btn.stop); Ghost = only
 * the line.
 */
@Composable
fun Btn2(text: String, onClick: () -> Unit, modifier: Modifier = Modifier, kind: BtnKind = BtnKind.Plain,
         icon: Ico? = null, xl: Boolean = false, small: Boolean = false, enabled: Boolean = true) {
    val t = tok()
    val (bg, fg, edge) = when (kind) {
        BtnKind.Primary -> Triple(t.accent, t.onAccent, t.accent)
        BtnKind.Soft -> Triple(t.accentSoft, t.accent, t.accent)
        BtnKind.Stop -> Triple(t.air, Color(0xFF1A0B00), t.air)
        BtnKind.Plain -> Triple(t.raised, t.fg, t.line)
        BtnKind.Ghost -> Triple(Color.Transparent, t.fg, t.line)
    }
    val shape = RoundedCornerShape(if (xl) 16.dp else 12.dp)
    Row(modifier.alpha(if (enabled) 1f else 0.45f)
        .heightIn(min = when { xl -> 60.dp; small -> 36.dp; else -> 48.dp })
        .clip(shape).background(bg).border(1.dp, edge, shape).clickable(enabled = enabled, onClick = onClick)
        .padding(horizontal = if (small) 12.dp else 16.dp, vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically) {
        if (icon != null) Icon2(icon, Modifier.size(if (small) 16.dp else 20.dp), fg)
        Text(text, color = fg, fontWeight = FontWeight.SemiBold, fontSize = when { xl -> 18.sp; small -> 13.sp; else -> 15.sp },
            maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/**
 * A one-line label a little too wide for its place is drawn smaller, down to 3/4 of its size
 * (then its own "…" takes over): a tab's word stays whole in every language ("Картинка" was
 * cut to "Карти…" where "Picture" fits). Done while placing, so it needs no second pass and
 * works under IntrinsicSize parents.
 */
internal fun Modifier.shrinkToFit(): Modifier = layout { m, c ->
    if (!c.hasBoundedWidth) { val p = m.measure(c); return@layout layout(p.width, p.height) { p.place(0, 0) } }
    val p = m.measure(c.copy(minWidth = 0, maxWidth = (c.maxWidth / 0.75f).toInt()))
    val w = minOf(p.width, c.maxWidth)
    val k = if (p.width > 0) w.toFloat() / p.width else 1f
    layout(w, p.height) { p.placeWithLayer((w - p.width) / 2, 0) { scaleX = k; scaleY = k } }
}

/** One of a few (.seg): a raised track, the chosen one lifted onto the surface. */
@Composable
fun <T> Seg2(options: List<Pair<T, String>>, selected: T, onSelect: (T) -> Unit, modifier: Modifier = Modifier,
             small: Boolean = false, height: androidx.compose.ui.unit.Dp = 42.dp) {
    val t = tok()
    Row(modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(t.raised).border(1.dp, t.line, RoundedCornerShape(12.dp))
        .padding(3.dp), horizontalArrangement = Arrangement.spacedBy(3.dp)) {
        options.forEach { (v, label) ->
            val on = v == selected
            val shape = RoundedCornerShape(9.dp)
            Box(Modifier.weight(1f).heightIn(min = height).clip(shape)
                .then(if (on) Modifier.background(t.surface).border(1.dp, t.line, shape) else Modifier)
                .clickable { onSelect(v) }.padding(horizontal = if (small) 2.dp else 6.dp, vertical = if (height < 42.dp) 2.dp else 8.dp), contentAlignment = Alignment.Center) {
                // small: the Storage tabs (four on a phone: "Recordings" was cut to "Recordi…" at 15 sp)
                Text(label, Modifier.shrinkToFit(), color = if (on) t.fg else t.muted, fontWeight = FontWeight.Medium, maxLines = 1,
                    fontSize = if (small) 13.sp else TextUnit.Unspecified, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

/** A switch with its title and a line of explanation (.switch): our own track and knob. */
@Composable
fun Switch2(title: String, small: String?, checked: Boolean, onChange: (Boolean) -> Unit) {
    val t = tok()
    val x by animateFloatAsState(if (checked) 18f else 0f, tween(150), label = "knob")
    Row(Modifier.fillMaxWidth().heightIn(min = 44.dp).clickable { onChange(!checked) }, verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Box(Modifier.width(46.dp).heightIn(min = 28.dp).clip(CircleShape).background(if (checked) t.accent else t.line)) {
            Box(Modifier.padding(3.dp).offset(x = x.dp).size(22.dp).clip(CircleShape).background(if (checked) t.onAccent else t.fg))
        }
        Column(Modifier.weight(1f)) {
            Text(title)
            if (small != null) Text(small, fontSize = 13.sp, color = t.muted, lineHeight = 17.sp)
        }
    }
}

/** Just the switch's track and knob (Kit2's look), for a row that lays out its own words. */
@Composable
fun SwitchTrack(checked: Boolean) {
    val t = tok()
    val x by animateFloatAsState(if (checked) 18f else 0f, tween(150), label = "knob")
    Box(Modifier.width(46.dp).heightIn(min = 28.dp).clip(CircleShape).background(if (checked) t.accent else t.line)) {
        Box(Modifier.padding(3.dp).offset(x = x.dp).size(22.dp).clip(CircleShape).background(if (checked) t.onAccent else t.fg))
    }
}

private const val BLINK_STEP_MS = 100L

/** 1 -> 0.25 -> 1 in 1.2 s, ten steps a second. Not an endless animation: that one draws the window (on the PC all of it)
 *  at every frame of the screen, 165 a second, as long as we listen. Each step waits for a frame: a phone's app in the
 *  background has none, so nothing ticks there. */
@Composable
private fun blink(): androidx.compose.runtime.FloatState {
    val a = remember { androidx.compose.runtime.mutableFloatStateOf(1f) }
    androidx.compose.runtime.LaunchedEffect(Unit) {
        while (true) {
            androidx.compose.animation.core.withInfiniteAnimationFrameMillis { t ->
                a.floatValue = 0.25f + 0.75f * kotlin.math.abs(t % 1200 - 600) / 600f
            }
            kotlinx.coroutines.delay(BLINK_STEP_MS)
        }
    }
    return a
}

/** The status pill in the top bar: Idle, Listening (green) or On air (orange), blinking. */
@Composable
fun StatusPill() {
    val t = tok()
    val onAir = !TxModel.speakerFree
    val listening = RxModel.listening
    val c = when { onAir -> t.air; listening -> t.ok; else -> t.muted }
    val label = when { onAir -> tr("On air"); listening -> tr("Listening"); else -> tr("Idle") }
    Row(Modifier.clip(CircleShape).border(1.dp, if (onAir || listening) c else t.line, CircleShape)
        .padding(horizontal = 10.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        // the dot blinks only while something happens (read in the draw phase: no recomposition)
        val dot = Modifier.size(8.dp)
        if (onAir || listening) {
            val a = blink()
            Box(dot.graphicsLayer { alpha = a.floatValue }.clip(CircleShape).background(c))
        } else Box(dot.clip(CircleShape).background(c))
        Text(label.uppercase(), style = monoStyle(12, FontWeight.SemiBold, c), letterSpacing = 0.7.sp, maxLines = 1,
            softWrap = false)
    }
}

// ------------------------------------------------------------------ menu

/** One line of a [Menu2]: its text, whether it is the current choice (accent and a check
 *  mark), [danger] (red: Delete), [enabled]. */
class MenuItem2(val text: String, val selected: Boolean = false, val danger: Boolean = false,
                val enabled: Boolean = true, val onClick: () -> Unit)

/**
 * A drop-down menu in the app's own style (the author, 2026-12-21: Material's menu melted into
 * the dark background and was not in our square style): the window dimmed behind it (black
 * 45 %; no blur: a blur redraws the screen behind every frame and exists on Android 12+ only),
 * the menu on the raised colour with an accent line, the corners of [Seg2] (12 dp outside,
 * 9 dp a line), lines 44 dp high for a finger.
 *
 * Put it in a Box with the button that opens it ([anchor]): the menu opens under the anchor,
 * left edges together, moved left or up when the window has no room. A tap on the dim or
 * Back / Esc closes it ([onDismiss]).
 */
@Composable
fun Menu2(open: Boolean, onDismiss: () -> Unit, items: List<MenuItem2>, anchor: @Composable () -> Unit) {
    val t = tok()
    MenuFrame2(open, onDismiss, anchor = anchor) {
        items.forEach { m ->
            val inner = RoundedCornerShape(9.dp)
            val fg = when { !m.enabled -> t.faint; m.danger -> t.bad; m.selected -> t.accent; else -> t.fg }
            Row(Modifier.fillMaxWidth().heightIn(min = 44.dp).clip(inner)
                .then(if (m.selected) Modifier.background(t.accentSoft) else Modifier)
                .clickable(enabled = m.enabled) { onDismiss(); m.onClick() }
                .padding(horizontal = 12.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(m.text, fontSize = 15.sp, color = fg,
                    fontWeight = if (m.selected) FontWeight.SemiBold else FontWeight.Normal, maxLines = 1,
                    overflow = TextOverflow.Ellipsis)
                Spacer(Modifier.weight(1f))
                // (the check's room kept on every line: the width does not change with the choice)
                Box(Modifier.size(18.dp)) { if (m.selected) Icon2(Ico.Check, Modifier.size(18.dp), t.accent) }
            }
        }
    }
}

/**
 * [Menu2]'s frame with any content (the modem list on Transmit: folders, airtimes): the dimmed
 * window, the raised panel with its accent line, placed under [anchor]. [matchAnchor]: as wide
 * as the anchor (else as its widest line, 180..320 dp); at most [maxHeight] high, then it scrolls.
 */
@Composable
fun MenuFrame2(open: Boolean, onDismiss: () -> Unit, matchAnchor: Boolean = false,
               maxHeight: androidx.compose.ui.unit.Dp = androidx.compose.ui.unit.Dp.Unspecified,
               anchor: @Composable () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val t = tok()
    // where the anchor is ON THE SCREEN (px): the popup is a window of its own, whose origin
    // is not the app's (on the phone it starts under the status bar), so both are measured
    // on the screen and the menu is placed by the difference
    var at by remember { mutableStateOf(androidx.compose.ui.geometry.Rect.Zero) }
    Box(Modifier.onGloballyPositioned { c ->
        at = androidx.compose.ui.geometry.Rect(c.positionOnScreen(), c.size.toSize())
    }) { anchor() }
    if (!open) return
    androidx.compose.ui.window.Popup(
        popupPositionProvider = WindowOrigin,
        onDismissRequest = onDismiss,
        properties = androidx.compose.ui.window.PopupProperties(focusable = true)) {
        val gap = with(androidx.compose.ui.platform.LocalDensity.current) { 4.dp.roundToPx() }
        var origin by remember { mutableStateOf<Offset?>(null) }
        androidx.compose.ui.layout.Layout(modifier = Modifier.onGloballyPositioned { origin = it.positionOnScreen() }, content = {
            // the dim: the whole window; a tap on it closes the menu
            Box(Modifier.background(Color.Black.copy(alpha = 0.45f))
                .pointerInput(Unit) { detectTapGestures { onDismiss() } })
            val shape = RoundedCornerShape(12.dp)
            val sized = if (matchAnchor) Modifier else
                Modifier.width(androidx.compose.foundation.layout.IntrinsicSize.Max).widthIn(min = 180.dp, max = 320.dp)
            Column(sized.heightIn(max = maxHeight).clip(shape).background(t.raised)
                .border(1.dp, t.accent.copy(alpha = 0.7f), shape).padding(4.dp)
                .verticalScroll(androidx.compose.foundation.rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(2.dp), content = content)
        }) { ms, c ->
            val w = c.maxWidth; val h = c.maxHeight
            val dim = ms[0].measure(androidx.compose.ui.unit.Constraints.fixed(w, h))
            val o = origin
            // (until the popup knows where it is on the screen: the menu is not drawn, one frame)
            val a = if (o == null) androidx.compose.ui.geometry.Rect.Zero else at.translate(-o)
            val mw = a.width.toInt().coerceIn(1, w)
            val menu = ms[1].measure(if (matchAnchor) androidx.compose.ui.unit.Constraints(mw, mw, 0, h)
                                     else androidx.compose.ui.unit.Constraints(maxWidth = w, maxHeight = h))
            // under the anchor, left edges together; moved left / up (above the anchor) when
            // the window has no room
            val x = a.left.toInt().coerceAtMost(w - menu.width - gap).coerceAtLeast(if (matchAnchor) 0 else gap)
            val below = a.bottom.toInt() + gap
            val y = if (below + menu.height <= h) below
                    else (a.top.toInt() - gap - menu.height).coerceAtLeast(gap)
            layout(w, h) { dim.place(0, 0); if (o != null) menu.place(x, y) }
        }
    }
}

/** A popup at the window's top-left corner, as large as the window (the menu's dim). */
private object WindowOrigin : androidx.compose.ui.window.PopupPositionProvider {
    override fun calculatePosition(anchorBounds: androidx.compose.ui.unit.IntRect, windowSize: androidx.compose.ui.unit.IntSize,
                                   layoutDirection: androidx.compose.ui.unit.LayoutDirection,
                                   popupContentSize: androidx.compose.ui.unit.IntSize) = androidx.compose.ui.unit.IntOffset.Zero
}
