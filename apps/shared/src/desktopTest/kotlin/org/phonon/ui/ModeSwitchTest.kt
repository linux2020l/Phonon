package org.phonon.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.ComposeUiTest
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.runComposeUiTest
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.graphics.asSkiaBitmap
import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals

/** The settings of one modem (TxModel.modeGroups): a switch under its row, on the PC and in the phone's list.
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

    private fun check(name: String, w: Int, h: Int, open: ComposeUiTest.() -> Unit, screen: @Composable () -> Unit) = runComposeUiTest {
        val t = TxModel
        val (modem, family, folder) = Triple(t.modem, t.family, t.openedFolder)
        val lang = Lang.code
        try {
            Lang.code = "uk"
            t.content = "text"
            t.family = "digital"
            t.modem = "air-qpsk"
            t.openedFolder = "ch:room"
            setContent { CompositionLocalProvider(LocalDensity provides Density(1f)) {
                Box(Modifier.size(w.dp, h.dp)) { PhononTheme(true) { screen() } } } }
            waitForIdle()
            open()
            waitForIdle()
            shot(name + "_usual")
            onNodeWithText("Рух").performClick()
            waitForIdle()
            assertEquals("room-move-qpsk", t.modem)
            if (name == "pc") {
                shot(name + "_move")
                onNodeWithText("Звичайний").performClick()
                waitForIdle()
                assertEquals("air-qpsk", t.modem)
            }
        } finally {
            t.modem = modem; t.family = family; t.openedFolder = folder; t.content = "picture"
            Lang.code = lang
        }
    }

    @Test fun pc() = check("pc", 1400, 900, {}) { TransmitDesktop() }

    @Test fun phone() = check("phone", 412, 900, { onNodeWithText("МОДЕМ").performClick() }) { CompactUi { TransmitPhone() } }
}
