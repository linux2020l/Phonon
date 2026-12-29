package org.phonon.ui

import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Surface
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asSkiaBitmap
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.captureToImage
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

/** The camera live on air and seen at the other end (DECISIONS E16). The camera and the sound card are the test's own. */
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
        until("off") { !CameraModel.on }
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

    @Test
    fun filmedAndSeen() {
        UiHooks.camera = { done -> done(camera, "") }
        CameraModel.output = { card }
        TxModel.content = "file"; TxModel.modem = "air-16qam"
        runDesktopComposeUiTest(412, 1100) {
            setContent { org.phonon.ui2.V2Theme { Surface(Modifier.fillMaxSize()) { TransmitScreen(false) } } }
            waitUntil(timeoutMillis = 10_000) { onAllNodes(androidx.compose.ui.test.hasText("until you stop it", substring = true)).fetchSemanticsNodes().isNotEmpty() }
            shot(onRoot().captureToImage(), "camera_before.png")
            onNodeWithText("Live camera").performClick()
            TxModel.pendingWarning?.let { TxModel.pendingWarning = null; it.second() }
            until("two pieces", 20_000) { waitForIdle(); "2 pieces" in CameraModel.note }
            assertTrue(TxModel.playing && CameraModel.on && assertNotNull(CameraModel.frame).width > 100)
            assertEquals("Live camera", Notices.sending()?.title)
            waitForIdle()
            shot(onRoot().captureToImage(), "camera_on.png")
            TxModel.stop()
            waitUntil(timeoutMillis = 5_000) { !CameraModel.on }
        }
        assertTrue(camera.closed && !TxModel.playing)
        decode(recording("live.wav", synchronized(card.heard) { card.heard.toByteArray() }))
        until("a frame") { LiveModel.frame != null }
        until("the last piece") { RxModel.post { }; (LiveModel.view?.pieces ?: 0) >= 2 }
        val v = assertNotNull(LiveModel.view)
        // (stopped in the middle of the third piece)
        assertTrue(v.lost <= 1 && v.width == assertNotNull(LiveModel.frame).width, "$v")
        val c = assertNotNull(LiveModel.frame).asSkiaBitmap().getColor(20, 20)
        assertTrue(c and 255 in 130..190 && (c shr 8 and 255) < 60, "%x".format(c))
        assertNull(RxModel.result)
        assertTrue(saved().isEmpty(), "${saved()}")
        runDesktopComposeUiTest(412, 1100) {
            setContent { org.phonon.ui2.V2Theme { Surface(Modifier.fillMaxSize()) { org.phonon.ui2.ReceiveScreen2(false) } } }
            onNodeWithText("LIVE", substring = true).assertExists()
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
        CameraModel.start(checked = true)
        until("on air") { CameraModel.on }
        camera.error = "taken"
        until("off air") { !CameraModel.on }
        assertTrue("taken" in CameraModel.note && camera.closed && !TxModel.playing, CameraModel.note)
        UiHooks.camera = { done -> done(null, "no") }
        CameraModel.start(checked = true)
        until("why") { CameraModel.note == "no" }
        assertNull(CameraModel.plan("fsk64"))
        assertNotNull(CameraModel.plan("narrow-64qam"))
    }
}
