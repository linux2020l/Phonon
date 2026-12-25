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
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.clickable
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

/** The screens. The shell that shows them is UI v2's (ui2/Shell2.kt: PhononApp2; UI v1's
 *  PhononApp removed 2026-12-20). */
enum class Screen(val title: String) {
    Transmit("Transmit"), Receive("Receive"), Link("Link"), Channel("Channel"), Storage("Storage"), Settings("Settings")
}

/** The screen shown, outside the composition: content dropped, pasted or shared into the
 *  app switches to Transmit, and the PC's Ctrl+V acts only on Transmit. One app, one
 *  window: a plain object (it survives a phone's turn as the models do). */
object AppNav {
    var screen by mutableStateOf(Screen.Receive)
}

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
internal fun NavIcon(s: Screen) {
    val c = androidx.compose.material3.LocalContentColor.current
    Canvas(Modifier.size(24.dp)) {
        val u = size.minDimension / 24f
        val st = Stroke(1.8f * u, cap = StrokeCap.Round, join = StrokeJoin.Round)
        fun line(vararg pts: Float) { val p = Path(); p.moveTo(pts[0] * u, pts[1] * u); var i = 2; while (i < pts.size) { p.lineTo(pts[i] * u, pts[i + 1] * u); i += 2 }; drawPath(p, c, style = st) }
        // the mockup's wave, one and a half calm periods (three small ones were a ripple)
        fun wave() {
            val p = Path()
            p.moveTo(3 * u, 19 * u)
            for ((x, y) in listOf(3f to 16.5f, 9f to 21.5f, 15f to 16.5f))
                p.cubicTo((x + 2) * u, y * u, (x + 4) * u, y * u, (x + 6) * u, 19 * u)
            drawPath(p, c, style = st)
        }
        when (s) {
            Screen.Transmit -> { line(12f, 15f, 12f, 3f); line(7f, 8f, 12f, 3f, 17f, 8f); wave() }
            Screen.Receive -> { line(12f, 3f, 12f, 15f); line(7f, 10f, 12f, 15f, 17f, 10f); wave() }
            // two arrows, there and back
            Screen.Link -> { line(4f, 8.5f, 20f, 8.5f); line(16f, 4.5f, 20f, 8.5f, 16f, 12.5f); line(20f, 16.5f, 4f, 16.5f); line(8f, 12.5f, 4f, 16.5f, 8f, 20.5f) }
            Screen.Channel -> { line(4f, 20f, 4f, 15f); line(8f, 20f, 8f, 9f); line(12f, 20f, 12f, 12f); line(16f, 20f, 16f, 6f); line(20f, 20f, 20f, 11f) }
            Screen.Storage -> {                    // an archive box: the lid, the box, a handle slot
                // (Keys, its inner tab now, had this place: the author, 2026-12-20)
                drawRoundRect(c, Offset(3f * u, 4f * u), androidx.compose.ui.geometry.Size(18f * u, 5f * u),
                    androidx.compose.ui.geometry.CornerRadius(1.2f * u), style = st)
                line(5f, 9f, 5f, 18.5f, 6.5f, 20f, 17.5f, 20f, 19f, 18.5f, 19f, 9f)
                line(10f, 13f, 14f, 13f)
            }
            Screen.Settings -> {                   // a gear: 8 teeth on a closed outline, a hole
                // (was a ring with 8 spokes, which read as a sun: the author, 2026-12-20). Each
                // tooth narrows from its root (radius 7) to its tip (9.6); the outline is one path.
                val p = Path()
                for (k in 0 until 8) {
                    val a = PI.toFloat() / 8 + k * PI.toFloat() / 4
                    for ((i, rd) in listOf(7f to -0.30f, 9.6f to -0.17f, 9.6f to 0.17f, 7f to 0.30f).withIndex()) {
                        val (r, da) = rd
                        val x = (12 + r * cos(a + da)) * u
                        val y = (12 + r * sin(a + da)) * u
                        if (k == 0 && i == 0) p.moveTo(x, y) else p.lineTo(x, y)
                    }
                }
                p.close()
                drawPath(p, c, style = st)
                drawCircle(c, 3f * u, Offset(12 * u, 12 * u), style = st)
            }
        }
    }
}
