package org.phonon.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asSkiaBitmap
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.runComposeUiTest
import androidx.compose.ui.unit.dp
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/**
 * UI rework C2: new rows reach the screen by a redraw alone. The waterfall's state is read
 * while drawing, so a row must change the pixels on screen without composing the
 * waterfall (its labels, layout) again.
 */
@OptIn(ExperimentalTestApi::class)
class WaterfallDrawTest {
    @Test
    fun aRowRedrawsWithoutRecomposing() = runComposeUiTest {
        val m = WaterfallModel()
        val s = Settings(fftSize = 2048, waterfallRowsPerS = 25, waterfallColours = "theme")   // (a loud tone is bright green in it)
        setContent {
            PhononTheme(true) {
                Box(Modifier.size(600.dp, 300.dp)) {
                    Waterfall(m, s)
                }
            }
        }
        waitForIdle()
        fun bright(): Int { val p = onRoot().captureToImage().toPixelMap(); var n = 0
            for (y in 0 until p.height step 2) for (x in 0 until p.width step 2) { val c = p[x, y]; if (c.green > 0.6f) n++ }; return n }
        val before = bright()
        val composed = UiCounters.waterfall
        // a loud 3 kHz tone, 2 s
        val tone = ByteArray(96000 * 2).also { b -> for (i in 0 until 96000) {
            val v = (20000 * Math.sin(2 * Math.PI * 3000 * i / 48000.0)).toInt(); b[2 * i] = v.toByte(); b[2 * i + 1] = (v shr 8).toByte() } }
        runOnIdle { m.push(tone, s) }
        waitForIdle()
        val after = bright()
        assertTrue(after > before + 20, "no new rows on screen ($before -> $after bright pixels)")
        assertEquals(composed, UiCounters.waterfall, "the waterfall was composed again for new rows")
    }

    /** 20 pictures a second are native memory that Java's collector does not see: the one before is freed at once (E94). */
    @Test
    fun aNewRowFreesThePictureBefore() {
        val m = WaterfallModel()
        val s = Settings(fftSize = 2048, waterfallRowsPerS = 20)
        m.push(ByteArray(9600), s)
        val first = m.bitmap()
        assertTrue(first === m.bitmap() && !first.asSkiaBitmap().isClosed, "no new row: the same picture")
        m.push(ByteArray(9600), s)
        val second = m.bitmap()
        assertTrue(first !== second && first.asSkiaBitmap().isClosed && !second.asSkiaBitmap().isClosed)
    }
}
