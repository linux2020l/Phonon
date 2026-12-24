package org.phonon.app

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.size
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.runComposeUiTest
import androidx.compose.ui.unit.dp
import org.phonon.ui.CropEditor
import org.phonon.ui.PhononTheme
import org.phonon.ui.TxModel
import kotlin.math.abs
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/**
 * A picture for classic SSTV (the author, 2026-12-24: it was cut to the mode's frame without a
 * word): it goes whole on black, and fills the frame when cropped to the mode's own ratio.
 */
@OptIn(ExperimentalTestApi::class)
class SstvFrameTest {
    private val colour = 0xFFE08040.toInt()
    private fun picture(w: Int, h: Int) = PlatformImages.png(Pixels(w, h, IntArray(w * h) { colour }))

    /** Where the picture lies in the frame that would be sent: (left, top, width, height). */
    private fun place(w: Int, h: Int, modem: String, edit: PicEdit = PicEdit()): List<Int> {
        val tx = CoreTransmitter()
        val frame = try {
            PlatformImages.decode(Pictures.encodePicture(tx, picture(w, h), "whole", 1, 1, 640, 480, 50, false, modem, edit).previewPng())!!
        } finally { tx.close() }
        assertEquals(CorePictures.sstvSize(modem), frame.width to frame.height)
        val lit = { x: Int, y: Int -> (frame[x, y] shr 16) and 255 > 100 }
        val xs = (0 until frame.width).filter { x -> (0 until frame.height).any { lit(x, it) } }
        val ys = (0 until frame.height).filter { y -> (0 until frame.width).any { lit(it, y) } }
        // black around it, not some other colour
        if (xs.first() > 0) assertEquals(0, frame[0, frame.height / 2] and 0xFFFFFF)
        if (ys.first() > 0) assertEquals(0, frame[frame.width / 2, 0] and 0xFFFFFF)
        return listOf(xs.first(), ys.first(), xs.size, ys.size)
    }

    @Test
    fun wholeOnBlack() {
        assertEquals(listOf(40, 0, 240, 240), place(736, 736, "sstv-robot-36"), "square")
        assertEquals(listOf(100, 0, 120, 240), place(300, 600, "sstv-robot-36"), "tall")
        assertEquals(listOf(0, 30, 320, 180), place(1920, 1080, "sstv-robot-36"), "wide")
        assertEquals(listOf(0, 0, 320, 240), place(800, 600, "sstv-robot-36"), "the frame's own ratio")
        assertEquals(listOf(0, 8, 320, 240), place(80, 60, "sstv-martin-m1"), "a small one grows, 5:4 frame")
    }

    @Test
    fun noLineOfBlackAfterACropToTheRatio() {
        // whole pixels: 737 x 552.75 cannot be exact
        assertEquals(320 to 240, Pictures.sstvFit(737, 552, 320, 240))
        assertEquals(320 to 240, Pictures.sstvFit(101, 75, 320, 240))
        assertEquals(1 to 240, Pictures.sstvFit(1, 5000, 320, 240))
    }

    /** The editor offers the mode's ratio only for SSTV, and it fills the frame, a tall photo too. */
    @Test
    fun theEditorFillsTheFrame() {
        for ((w, h) in listOf(736 to 736, 300 to 600, 1920 to 1080)) runComposeUiTest {
            val t = TxModel
            val before = listOf(t.content, t.modem, t.family, t.edit, t.editing)
            try {
                t.content = "picture"; t.edit = PicEdit(); t.modem = "narrow-qpsk"
                val bytes = picture(w, h)
                setContent { PhononTheme(true) { Column(Modifier.size(700.dp, 900.dp)) { CropEditor(bytes) } } }
                waitUntil(timeoutMillis = 10_000) { onAllNodesWithText("…").fetchSemanticsNodes().isEmpty() }
                onAllNodesWithText("SSTV").assertCountEquals(0)
                runOnIdle { t.family = "sstv"; t.modem = "sstv-martin-m1" }
                waitForIdle()
                onNodeWithText("SSTV").performClick()
                onNodeWithText("Done").performClick()
                waitForIdle()
                val e = t.edit
                assertTrue(abs((e.r - e.l) * w / ((e.b - e.t) * h) - 1.25f) < 0.01f, "$w x $h: $e")
                assertEquals(listOf(0, 0, 320, 256), place(w, h, "sstv-martin-m1", e), "$w x $h")
            } finally {
                t.content = before[0] as String; t.modem = before[1] as String; t.family = before[2] as String
                t.edit = before[3] as PicEdit; t.editing = before[4] as Boolean
            }
        }
    }
}
