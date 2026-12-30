package org.phonon.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.ComposeUiTest
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.runDesktopComposeUiTest
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.graphics.asSkiaBitmap
import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals

/** The settings of one modem (CoreModems.groups): a switch in Advanced, on the PC and on the phone, not in the list.
 *  PHONON_SHOTS=FOLDER keeps a picture of each, to look at. */
@OptIn(ExperimentalTestApi::class)
class ModeSwitchTest {
    private fun ComposeUiTest.shot(name: String) {
        val dir = System.getenv("PHONON_SHOTS") ?: return
        val roots = onAllNodes(isRoot())
        for (i in 0 until roots.fetchSemanticsNodes().size)
            org.jetbrains.skia.Image.makeFromBitmap(roots[i].captureToImage().asSkiaBitmap()).use { img ->
                img.encodeToData()!!.use { File(dir, "$name$i.png").writeBytes(it.bytes) } }
    }

    /** (it can be below the edge) */
    private fun ComposeUiTest.press(mode: String) {
        val n = onAllNodesWithText(mode)[0]
        n.performScrollTo()
        n.performClick()
    }

    private fun check(name: String, w: Int, h: Int, opened: String = "ch:close", usual: String = "air-qpsk", move: String = "room-move-qpsk", mode: String = "Рух", screen: @Composable () -> Unit) = runDesktopComposeUiTest(w, h) {
        val t = TxModel
        val (modem, family, folder) = Triple(t.modem, t.family, ModemList.openedFolder)
        val lang = Lang.code
        try {
            Lang.code = "uk"
            t.content = "text"
            t.family = "digital"
            t.modem = usual
            ModemList.openedFolder = opened
            setContent { CompositionLocalProvider(LocalDensity provides Density(1f)) {
                Box(Modifier.size(w.dp, h.dp)) { PhononTheme(true) { screen() } } } }
            waitForIdle()
            onAllNodesWithText(mode).assertCountEquals(0)
            onNodeWithText("Додатково").performScrollTo().performClick()
            waitForIdle()
            shot(name + "_usual")
            press(mode)
            waitForIdle()
            assertEquals(move, t.modem)
            shot(name + "_move")
            press("Звичайний")
            waitForIdle()
            assertEquals(usual, t.modem)
        } finally {
            t.modem = modem; t.family = family; ModemList.openedFolder = folder; t.content = "picture"
            Lang.code = lang
        }
    }

    @Test fun pc() = check("pc", 1400, 900) { TransmitDesktop() }

    @Test fun ultrasound() = check("ultra", 1400, 900, "ch:ultra", "ultra-room-16qam", "ultra-16qam") { TransmitDesktop() }

    @Test fun dense() = check("dense", 1400, 900, "ch:close", "air-4096qam", "extreme-4096qam", "eXtreme") { TransmitDesktop() }

    /** (high enough for all of it: a row only just scrolled into view lies under the bar with the buttons) */
    @Test fun phone() = check("phone", 412, 1300) { CompactUi { TransmitPhone() } }
}
