package org.phonon.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.sin
import kotlin.math.sqrt

/** The five screens (docs/design/mockup/phonon_ui.html). */
enum class Screen(val title: String) {
    Transmit("Transmit"), Receive("Receive"), Channel("Channel"), Keys("Keys"), Settings("Settings")
}

/**
 * The whole app, for both platforms. [about] is the version line from the core
 * ("Phonon v0.2 · TX-5 · RX-10 · Rust core"). Wide windows (desktop, tablet landscape,
 * >= 840 dp) get a navigation rail and the panes side by side; a phone gets one column and a
 * bottom bar.
 */
@Composable
fun PhononApp(about: String, theme: ThemeMode = ThemeMode.System,
              content: @Composable (screen: Screen, wide: Boolean) -> Unit = { s, w -> Placeholder(s, w) }) {
    var screen by androidx.compose.runtime.saveable.rememberSaveable { mutableStateOf(Screen.Receive) }
    val dark = when (theme) { ThemeMode.System -> isSystemInDarkTheme(); ThemeMode.Dark -> true; ThemeMode.Light -> false }
    PhononTheme(dark) {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
            BoxWithConstraints(Modifier.fillMaxSize()) {
                val wide = maxWidth >= 840.dp
                Column(Modifier.fillMaxSize()) {
                    // the title bar carries nothing while receiving: on a phone Receive gets its
                    // pixels (the author); a wide window keeps it, so the rail never jumps
                    if (wide || screen != Screen.Receive) {
                        TopBar(about)
                        HorizontalDivider(color = MaterialTheme.colorScheme.outline)
                    }
                    if (wide) Row(Modifier.weight(1f)) {
                        NavigationRail(containerColor = MaterialTheme.colorScheme.surface) {
                            Screen.entries.forEach { s ->
                                NavigationRailItem(selected = s == screen, onClick = { screen = s },
                                    icon = { NavIcon(s) }, label = { Text(s.title) })
                            }
                        }
                        Box(Modifier.weight(1f).fillMaxSize()) { content(screen, true) }
                    } else {
                        Box(Modifier.weight(1f).fillMaxWidth()) { content(screen, false) }
                        NavigationBar(containerColor = MaterialTheme.colorScheme.surface) {
                            Screen.entries.forEach { s ->
                                NavigationBarItem(selected = s == screen, onClick = { screen = s },
                                    icon = { NavIcon(s) }, label = { Text(s.title) })
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun TopBar(about: String) {
    Row(Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surface).padding(horizontal = 16.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        PhononMark(Modifier.size(30.dp))
        Text("Phonon", fontWeight = FontWeight.Bold, fontSize = 18.sp)
        Text(about.removePrefix("Phonon ").removePrefix("v").let { "v$it" }, fontFamily = FontFamily.Monospace,
            fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** A screen not moved over yet (the redesign, step c). */
@Composable
fun Placeholder(screen: Screen, wide: Boolean) {
    Column(Modifier.fillMaxSize().padding(24.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(screen.title, style = MaterialTheme.typography.headlineSmall)
        Text("This screen moves here in the next steps (docs/design/mockup/phonon_ui.html). Layout: ${if (wide) "wide (rail + panes)" else "phone (one column)"}.",
            color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** The small app mark (the icon's small style: 4 dots and a raised-cosine pulse). */
@Composable
fun PhononMark(modifier: Modifier = Modifier) {
    val green = LocalSignal.current.phosphor
    Canvas(modifier) {
        val k = size.minDimension / 1024f
        drawRoundRect(Color(0xFF0B1510), cornerRadius = CornerRadius(230 * k))
        for (j in listOf(-1, 1)) for (i in listOf(-1, 1))
            drawCircle(green, 72 * k, Offset((512 + 190 * i) * k, (512 + 190 * j) * k))
        val p = Path()
        for (n in 0..120) {
            val x = -400.0 + 800.0 * n / 120
            val y = raisedCosine(x / 95) * sqrt(cos(PI * x / 800))
            val px = ((512 + x) * k).toFloat(); val py = ((512 - 300 * y) * k).toFloat()
            if (n == 0) p.moveTo(px, py) else p.lineTo(px, py)
        }
        drawPath(p, green, style = Stroke(66 * k, cap = StrokeCap.Round, join = StrokeJoin.Round))
    }
}

/** The raised-cosine pulse, roll-off 0.5 (docs/design/icon/make_icons.py). */
internal fun raisedCosine(t: Double, beta: Double = 0.5): Double {
    val den = 1 - (2 * beta * t) * (2 * beta * t)
    fun sinc(x: Double) = if (x == 0.0) 1.0 else sin(PI * x) / (PI * x)
    return if (abs(den) < 1e-9) PI / 4 * sinc(1 / (2 * beta)) else sinc(t) * cos(PI * beta * t) / den
}

@Composable
private fun NavIcon(s: Screen) {
    val c = androidx.compose.material3.LocalContentColor.current
    Canvas(Modifier.size(24.dp)) {
        val u = size.minDimension / 24f
        val st = Stroke(1.8f * u, cap = StrokeCap.Round, join = StrokeJoin.Round)
        fun line(vararg pts: Float) { val p = Path(); p.moveTo(pts[0] * u, pts[1] * u); var i = 2; while (i < pts.size) { p.lineTo(pts[i] * u, pts[i + 1] * u); i += 2 }; drawPath(p, c, style = st) }
        fun wave() { val p = Path(); p.moveTo(3 * u, 19 * u); for (n in 1..36) { val x = 3 + 18f * n / 36; p.lineTo(x * u, (19 - 1.6f * sin((x - 3) / 6f * 2 * PI.toFloat())) * u) }; drawPath(p, c, style = st) }
        when (s) {
            Screen.Transmit -> { line(12f, 15f, 12f, 3f); line(7f, 8f, 12f, 3f, 17f, 8f); wave() }
            Screen.Receive -> { line(12f, 3f, 12f, 15f); line(7f, 10f, 12f, 15f, 17f, 10f); wave() }
            Screen.Channel -> { line(4f, 20f, 4f, 15f); line(8f, 20f, 8f, 9f); line(12f, 20f, 12f, 12f); line(16f, 20f, 16f, 6f); line(20f, 20f, 20f, 11f) }
            Screen.Keys -> {                       // a key on the diagonal, its box centred on (12, 12):
                // the ring's edge meets the shaft on the same axis, the teeth square to it
                drawCircle(c, 4.2f * u, Offset(8.5f * u, 15.5f * u), style = st)
                line(11.5f, 12.5f, 20f, 4f); line(17f, 7f, 19.3f, 9.3f); line(14.5f, 9.5f, 16.3f, 11.3f)
            }
            Screen.Settings -> {                   // a gear: a ring and 8 teeth
                drawCircle(c, 3.2f * u, Offset(12 * u, 12 * u), style = st)
                drawCircle(c, 6.8f * u, Offset(12 * u, 12 * u), style = st)
                for (k in 0 until 8) {
                    val a = k * PI.toFloat() / 4
                    line(12 + 6.8f * cos(a), 12 + 6.8f * sin(a), 12 + 9.4f * cos(a), 12 + 9.4f * sin(a))
                }
            }
        }
    }
}
