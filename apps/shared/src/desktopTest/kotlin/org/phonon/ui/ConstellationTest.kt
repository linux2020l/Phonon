package org.phonon.ui

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.runDesktopComposeUiTest
import org.phonon.app.ConstellationView
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** The receive panel: waterfall or constellation, switched by a tap; nothing moves. */
@OptIn(ExperimentalTestApi::class)
class ConstellationTest {
    @AfterTest
    fun defaults() {
        SettingsStore.update { Settings() }
        RxModel.constellation = emptyList()
    }

    private fun view(modem: String, vararg p: Int) = ConstellationView(modem, 4, 20.0, p.toList())

    @Test
    fun theLastTwoBlocksOfOneModemAreShown() {
        val (a, b, c) = listOf(view("air-16qam", 1, 1), view("air-16qam", 2, 2), view("air-16qam", 3, 3))
        val two = withNewest(withNewest(emptyList(), a), b)
        assertEquals(listOf(b, a), two)
        assertEquals(two, withNewest(two, b))                // the same block again
        assertEquals(listOf(c, b), withNewest(two, c))
        val other = view("air-64qam", 4, 4)
        assertEquals(listOf(other), withNewest(two, other))
        assertEquals(emptyList(), withNewest(two, ConstellationView("fsk4")))
    }

    @Test
    fun everyPointStaysOnThePlot() {
        for (levels in listOf(2, 4, 8, 64)) {
            val outer = onPlot(1000f, levels)
            val step = 2 * outer / (levels - 1)
            assertEquals(1f, outer + step / 2, 1e-4f, "$levels levels: half a step around the outer points")
            assertEquals(1f, onPlot(32767f, levels))
            assertEquals(-1f, onPlot(-32768f, levels))
        }
        assertEquals(listOf("16QAM", "1024QAM", "QPSK"),
            listOf("ultra-16qam", "air-1024qam-lo64", "narrow-qpsk").map(::modulationOf))
    }

    @Test
    fun aTapSwitchesAndNothingMoves() {
        for ((wide, w) in listOf(false to 420, true to 1400)) runDesktopComposeUiTest(w, 1000) {
            SettingsStore.update { Settings() }
            setContent { PhononTheme(true) { org.phonon.ui2.ReceiveScreen2(wide) } }
            val panel = onNode(SemanticsMatcher("the panel") {
                it.config.getOrNull(SemanticsActions.OnClick)?.label == tr("Switch waterfall / constellation") })
            val before = panel.fetchSemanticsNode().boundsInRoot
            panel.performClick()
            waitForIdle()
            assertTrue(SettingsStore.current.constellation)
            assertEquals(before, panel.fetchSemanticsNode().boundsInRoot, "wide=$wide: empty")
            RxModel.constellation = listOf(view("air-16qam", 1000, 1000, -333, 333))
            waitForIdle()
            onNode(hasText("16QAM", substring = true), useUnmergedTree = true).assertExists()
            assertEquals(before, panel.fetchSemanticsNode().boundsInRoot, "wide=$wide: with points")
            panel.performClick()
            waitForIdle()
            assertEquals(false, SettingsStore.current.constellation)
        }
    }
}
