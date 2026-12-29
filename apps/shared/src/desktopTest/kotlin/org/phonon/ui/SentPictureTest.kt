package org.phonon.ui

import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Surface
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asSkiaBitmap
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.runDesktopComposeUiTest
import org.phonon.app.LiveCamera
import org.phonon.app.Pixels
import org.phonon.app.PlatformImages
import java.io.File
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** The Picture tab's preview (small on the screen, whole in the viewer) and its photo (the test's own camera). */
@OptIn(ExperimentalTestApi::class)
class SentPictureTest {
    private val t = TxModel
    private val before = listOf(t.content, t.modem, t.codec)

    @AfterTest
    fun restore() {
        UiHooks.photoCamera = null
        PhotoTaker.hide()
        t.image = null; t.preview = null; t.picLabel = ""; t.editing = false
        t.content = before[0]; t.modem = before[1]; t.setPictureForm(codec = before[2])
    }

    private fun png(w: Int, h: Int) = PlatformImages.png(Pixels(w, h, IntArray(w * h) { (0xFF shl 24) or (it % w * 255 / w shl 16) or (it / w * 255 / h) }))

    @Test
    fun theScreenHoldsASmallOne() {
        val p = assertNotNull(SentPicture.take(png(5000, 3000)))
        assertEquals(1600 to 960, p.width to p.height)
        assertEquals(5000 to 3000, PlatformImages.bounds(SentPicture.file.readBytes()))
        // a small one stays as it is; what is no picture leaves nothing
        assertEquals(320, assertNotNull(SentPicture.take(png(320, 200))).width)
        assertNull(SentPicture.take(ByteArray(0)))
    }

    /** From the camera's window to the picture to be sent, its preview, and that one opened. */
    @Test
    fun aPhotoThenItsPreviewOpened() {
        var closed = false
        UiHooks.photoCamera = { done -> done(object : LiveCamera {
            override val width = 1920
            override val height = 1080
            override val error: String? = null
            override fun frame(w: Int, h: Int) = ByteArray(w * h * 3) { i -> if (i % 3 == 0) (i / 3 % w * 255 / w).toByte() else 90 }
            override fun close() { closed = true }
        }, "") }
        t.content = "picture"; t.image = null; t.modem = "air-16qam"; t.family = "digital"; t.setPictureForm(codec = "av1")
        t.sizeIdx = t.sizes.indexOfFirst { it.second.first == 0 || it.second.first >= 1920 }.coerceAtLeast(0)
        runDesktopComposeUiTest(1280, 760) {
            setContent { org.phonon.ui2.V2Theme { Surface(Modifier.fillMaxSize()) { TransmitDesktop() } } }
            onNodeWithText("Take photo").performClick()
            waitUntil(timeoutMillis = 10_000) { PhotoTaker.frame != null }
            waitForIdle()
            shot("photo_window")
            onAllNodesWithText("Take photo")[1].performClick()
            waitUntil(timeoutMillis = 10_000) { t.image != null && !PhotoTaker.open }
            assertEquals(1920 to 1080, PlatformImages.bounds(t.image!!))
            t.editing = false
            t.encode()
            waitUntil(timeoutMillis = 30_000) { t.preview != null && t.picLabel.isNotEmpty() }
            waitForIdle()
            shot("photo_preview")
            onNodeWithContentDescription("RX PREVIEW").performClick()
            waitForIdle()
            onNodeWithContentDescription("Close").assertExists()
            waitUntil(timeoutMillis = 10_000) { loaded() }
            waitForIdle()
            shot("photo_viewer")
            onAllNodesWithText("Delete").fetchSemanticsNodes().let { assertTrue(it.isEmpty()) }
            onNodeWithContentDescription("Close").performClick()
            waitForIdle()
            onNodeWithContentDescription("Close").assertDoesNotExist()
        }
        val end = System.currentTimeMillis() + 3000
        while (!closed && System.currentTimeMillis() < end) Thread.sleep(20)
        assertTrue(closed)
    }

    private fun loaded() = org.phonon.app.ThumbCache.previewCount() > 0

    private fun androidx.compose.ui.test.ComposeUiTest.shot(name: String) {
        val dir = System.getenv("PHONON_SHOT") ?: return
        val roots = onAllNodes(isRoot())
        for (i in 0 until roots.fetchSemanticsNodes().size)
            org.jetbrains.skia.Image.makeFromBitmap(roots[i].captureToImage().asSkiaBitmap()).use { img ->
                img.encodeToData()!!.use { d -> File(dir, "$name$i.png").also { it.parentFile.mkdirs() }.writeBytes(d.bytes) } }
    }
}
