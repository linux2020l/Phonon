package org.phonon.ui

import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Surface
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asSkiaBitmap
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.runDesktopComposeUiTest
import org.phonon.app.AudioDevice
import org.phonon.app.LiveCamera
import org.phonon.app.PcmFeed
import org.phonon.app.PcmSink
import org.phonon.app.Player
import java.io.ByteArrayOutputStream
import java.io.File
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** The camera live on air and seen at the other end (DECISIONS E17). The camera and the sound card are the test's own. */
@OptIn(ExperimentalTestApi::class)
class LiveCameraTest : RxRig() {
    private val before = TxModel.modem to TxModel.content

    /** Blue, turning red slowly. */
    private class Fake : LiveCamera {
        override val width = 640
        override val height = 360
        @Volatile override var error: String? = null
        @Volatile var closed = false
        private var n = 0
        override fun frame(w: Int, h: Int): ByteArray {
            n++
            return ByteArray(w * h * 3) { i -> when (i % 3) { 0 -> minOf(3 * n, 200); 1 -> 30; else -> 160 }.toByte() }
        }
        override fun close() { closed = true }
    }

    /** Takes the sound as a sound card does: 100 ms each 100 ms. */
    private class Card : PcmSink {
        val heard = ByteArrayOutputStream()
        @Volatile override var playing = false
        override val framesPlayed get() = heard.size() / 2L
        override fun play(feed: PcmFeed, device: AudioDevice?, onEnd: (error: String?) -> Unit) {
            playing = true
            kotlin.concurrent.thread(isDaemon = true) {
                val t0 = System.nanoTime()
                while (playing) {
                    val p = feed.next() ?: break
                    synchronized(heard) { for (i in 0 until p.size / 4) heard.write(p, 4 * i, 2) }
                    val ahead = framesPlayed * 1_000_000_000 / 48000 - (System.nanoTime() - t0)
                    if (ahead > 0) Thread.sleep(ahead / 1_000_000)
                }
                playing = false
                onEnd(null)
            }
        }
        override fun stop() { playing = false }
    }

    private val camera = Fake()
    private val card = Card()

    @AfterTest
    fun restore() {
        CameraModel.stop()
        CameraModel.hide()
        until("off") { !CameraModel.on && !CameraModel.ready }
        CameraModel.note = ""
        UiHooks.camera = null
        CameraModel.output = { Player() }
        TxModel.modem = before.first; TxModel.content = before.second
        TxModel.pendingWarning = null
        RxModel.post { LiveModel.reset() }
    }

    private fun shot(img: androidx.compose.ui.graphics.ImageBitmap, name: String) {
        val dir = System.getenv("PHONON_SHOT") ?: return
        val px = IntArray(img.width * img.height).also { img.readPixels(it) }
        val b = java.awt.image.BufferedImage(img.width, img.height, java.awt.image.BufferedImage.TYPE_INT_RGB)
        b.setRGB(0, 0, img.width, img.height, px, 0, img.width)
        javax.imageio.ImageIO.write(b, "png", File(dir, name).also { it.parentFile.mkdirs() })
    }

    /** The PC's Transmit with it: seen, no Paste, nothing on air. */
    @Test
    fun onThePc() {
        UiHooks.camera = { done -> done(camera, "") }
        TxModel.content = "text"; TxModel.modem = "air-16qam"; TxModel.family = "digital"
        runDesktopComposeUiTest(1280, 760) {
            setContent { org.phonon.ui2.V2Theme { Surface(Modifier.fillMaxSize()) { TransmitDesktop() } } }
            onNodeWithText("Live").performClick()
            waitUntil(timeoutMillis = 10_000) { CameraModel.frame != null && "kbit/s" in CameraModel.note && CameraModel.fits != null }
            waitForIdle()
            assertTrue(onAllNodesWithText("Live 16QAM").fetchSemanticsNodes().isNotEmpty())
            onNodeWithText("Paste").assertDoesNotExist()
            assertTrue(!CameraModel.on && !TxModel.playing)
            shot(onRoot().captureToImage(), "camera_pc.png")
        }
    }

    @Test
    fun filmedAndSeen() {
        UiHooks.camera = { done -> done(camera, "") }
        CameraModel.output = { card }
        TxModel.content = "text"; TxModel.modem = "air-16qam"; TxModel.family = "digital"
        runDesktopComposeUiTest(412, 1100) {
            setContent { org.phonon.ui2.V2Theme { Surface(Modifier.fillMaxSize()) { TransmitScreen(false) } } }
            onNodeWithText("Live").performClick()
            // seen, and nothing on air until Transmit
            waitUntil(timeoutMillis = 10_000) { CameraModel.frame != null && "kbit/s" in CameraModel.note && CameraModel.fits != null }
            waitForIdle()
            assertTrue(!CameraModel.on && !TxModel.playing && !TxModel.canCarry("fsk64") && TxModel.canCarry("air-16qam"))
            shot(onRoot().captureToImage(), "camera_before.png")
            onNodeWithText("Transmit").performClick()
            TxModel.pendingWarning?.let { TxModel.pendingWarning = null; it.second() }
            until("some blocks", 25_000) { waitForIdle(); Regex("([6-9]) blocks").containsMatchIn(CameraModel.note) }
            assertTrue(TxModel.playing && CameraModel.on && assertNotNull(CameraModel.frame).width > 100)
            assertEquals("Live", Notices.sending()?.title)
            waitForIdle()
            shot(onRoot().captureToImage(), "camera_on.png")
            TxModel.stop()
            waitUntil(timeoutMillis = 5_000) { !CameraModel.on }
            // still seen; another content: closed
            assertTrue(CameraModel.ready && !camera.closed)
            onNodeWithText("Text").performClick()
            waitUntil(timeoutMillis = 5_000) { !CameraModel.ready }
        }
        assertTrue(camera.closed && !TxModel.playing)
        decode(recording("live.wav", synchronized(card.heard) { card.heard.toByteArray() }))
        until("a frame") { LiveModel.frame != null }
        until("the last block") { RxModel.post { }; (LiveModel.view?.blocks ?: 0) >= 4 }
        val v = assertNotNull(LiveModel.view)
        assertTrue(v.lost == 0 && v.width == assertNotNull(LiveModel.frame).width, "$v")
        val c = assertNotNull(LiveModel.frame).asSkiaBitmap().getColor(20, 20)
        assertTrue(c and 255 in 130..190 && (c shr 8 and 255) < 60, "%x".format(c))
        assertNull(RxModel.result)
        assertTrue(saved().isEmpty(), "${saved()}")
        runDesktopComposeUiTest(412, 1100) {
            setContent { org.phonon.ui2.V2Theme { Surface(Modifier.fillMaxSize()) { org.phonon.ui2.ReceiveScreen2(false) } } }
            onNodeWithText("Live 16QAM", substring = true).assertExists()
            shot(onRoot().captureToImage(), "camera_seen.png")
        }
        // another content: the camera's picture goes
        decode(recording("text.wav", text("hello")))
        assertNull(LiveModel.frame)
    }

    /** The camera is taken away: said, off air, nothing left open. */
    @Test
    fun aCameraTakenAway() {
        UiHooks.camera = { done -> done(camera, "") }
        CameraModel.output = { card }
        TxModel.modem = "air-16qam"
        CameraModel.show()
        until("seen") { CameraModel.ready }
        CameraModel.start(checked = true)
        until("on air") { CameraModel.on }
        camera.error = "taken"
        until("off air") { !CameraModel.on && !CameraModel.ready }
        assertTrue("taken" in CameraModel.note && camera.closed && !TxModel.playing, CameraModel.note)
        CameraModel.hide()
        UiHooks.camera = { done -> done(null, "no") }
        CameraModel.show()
        until("why") { CameraModel.note == "no" }
        assertNull(CameraModel.plan("fsk64"))
        assertNull(CameraModel.plan("narrow-64qam"))
        assertNotNull(CameraModel.plan("air-qpsk"))
    }
}
