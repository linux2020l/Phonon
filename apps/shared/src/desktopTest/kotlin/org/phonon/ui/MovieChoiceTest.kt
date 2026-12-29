package org.phonon.ui

import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Surface
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.runDesktopComposeUiTest
import java.io.File
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertTrue

/** Transmit with a video as the file: made for the modem, shown, made again for another look (DECISIONS E15). */
@OptIn(ExperimentalTestApi::class)
class MovieChoiceTest {
    private val t = TxModel
    private val before = t.modem to t.content

    @AfterTest
    fun restore() {
        t.file = null; t.fileName = ""; t.movieNote = ""; t.movieLook = "usual"; t.modem = before.first; t.content = before.second
    }

    private fun shot(img: androidx.compose.ui.graphics.ImageBitmap, name: String) {
        val dir = System.getenv("PHONON_SHOT") ?: return
        val px = IntArray(img.width * img.height).also { img.readPixels(it) }
        val b = java.awt.image.BufferedImage(img.width, img.height, java.awt.image.BufferedImage.TYPE_INT_RGB)
        b.setRGB(0, 0, img.width, img.height, px, 0, img.width)
        javax.imageio.ImageIO.write(b, "png", File(dir, name).also { it.parentFile.mkdirs() })
    }

    private fun walk(w: Int, h: Int, name: String, screen: @androidx.compose.runtime.Composable () -> Unit) = runDesktopComposeUiTest(w, h) {
        t.content = "file"; t.modem = "air-16qam"
        t.file = File("src/desktopTest/resources/clip.mp4").readBytes(); t.fileName = "clip.mp4"
        setContent { org.phonon.ui2.V2Theme { Surface(Modifier.fillMaxSize()) { screen() } } }
        onNodeWithText("Make a small video", substring = true).performClick()
        waitUntil(timeoutMillis = 60_000) { t.movieIsMade() }
        Thread.sleep(1000)      // (the first frame, read on another thread)
        waitForIdle()
        assertTrue(onAllNodes(hasText("Make it again", substring = true)).fetchSemanticsNodes().isEmpty())
        onNodeWithText("Sharper").performClick()
        waitForIdle()
        onNodeWithText("Make it again", substring = true).assertExists()
        shot(onRoot().captureToImage(), name)
        // the same source once more, not the small one
        onNodeWithText("Make it again", substring = true).performClick()
        waitUntil(timeoutMillis = 60_000) { t.movieIsMade() && "256" in t.movieNote }
    }

    @Test
    fun onThePc() = walk(1200, 800, "movie_pc.png") { TransmitDesktop() }

    @Test
    fun onThePhone() = walk(412, 1100, "movie_phone.png") { TransmitScreen(false) }
}
