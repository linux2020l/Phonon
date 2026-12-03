package org.phonon.app

import androidx.compose.foundation.layout.size
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.runComposeUiTest
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import org.phonon.ui.MapRowTx
import org.phonon.ui.PhononTheme
import org.phonon.ui.TransmitDesktop
import org.phonon.ui.TxModel
import kotlin.test.Test
import kotlin.test.assertEquals

/**
 * UI rework C3 (RULES 5), the author's bug: on the PC the crop editor shrank by itself; the
 * packet map came back after every automatic build and took half of the editor's column.
 * Here the Transmit screen is drawn with the editor open, then a build "finishes" (a map
 * and the key of the current settings): the editor's Done button must not move.
 */
@OptIn(ExperimentalTestApi::class)
class CropLayoutTest {
    @Test
    fun aFinishedBuildDoesNotMoveTheEditor() = runComposeUiTest {
        val t = TxModel
        val before = listOf(t.image, t.editing, t.content, t.mapRows, t.builtKey)
        try {
            t.content = "picture"
            t.image = PlatformImages.png(Pixels(400, 300, IntArray(400 * 300) { 0xFF336699.toInt() }))
            t.mapRows = emptyList(); t.builtKey = null
            t.editing = true
            setContent {
                androidx.compose.runtime.CompositionLocalProvider(
                    androidx.compose.ui.platform.LocalDensity provides Density(1f)) {
                    androidx.compose.foundation.layout.Box(androidx.compose.ui.Modifier.size(DpSize(1400.dp, 900.dp))) {
                        PhononTheme(true) { TransmitDesktop() }
                    }
                }
            }
            waitForIdle()
            val done = onNodeWithText("Done")
            val y0 = done.fetchSemanticsNode().boundsInRoot.top
            // a build ends: its map, for the settings in force
            runOnIdle {
                t.mapRows = listOf(MapRowTx(0, "pic", 40, 48), MapRowTx(1, "pic2", 40, 48))
                t.builtKey = t.key()
            }
            waitForIdle()
            val y1 = done.fetchSemanticsNode().boundsInRoot.top
            assertEquals(y0, y1, "the crop editor moved when a build finished")
        } finally {
            t.image = before[0] as ByteArray?; t.editing = before[1] as Boolean; t.content = before[2] as String
            @Suppress("UNCHECKED_CAST") run { t.mapRows = before[3] as List<MapRowTx> }
            @Suppress("UNCHECKED_CAST") run { t.builtKey = before[4] as List<Any?>? }
        }
    }
}
