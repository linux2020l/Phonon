package org.phonon.ui

import androidx.compose.ui.graphics.asSkiaBitmap
import kotlinx.serialization.json.Json
import org.phonon.app.Core
import org.phonon.app.CoreReceiver
import org.phonon.app.MovieMaker
import org.phonon.app.RxListener
import org.phonon.app.VideoView
import org.phonon.app.openMovie
import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFails
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** A video file -> the small one -> sound -> shown while it arrives (DECISIONS E15). clip.mp4: 5 s, red, blue from 2.5 s. */
class VideoTest : RxRig() {
    private val clip = File("src/desktopTest/resources/clip.mp4")

    private fun red(b: ByteArray) = (b[0].toInt() and 255) > 150 && (b[2].toInt() and 255) < 90

    @Test
    fun windowsReadsTheFrames() = openMovie(clip).use { m ->
        assertEquals(listOf(640, 360), listOf(m.width, m.height))
        assertEquals(5.0, m.seconds, 0.1)
        assertTrue(red(m.frame(0.0, 64, 36)!!))
        val late = m.frame(3.0, 64, 36)!!
        assertTrue(!red(late) && late.size == 64 * 36 * 3)
        assertNull(m.frame(9.0, 64, 36))
    }

    @Test
    fun notAVideo() {
        val f = File(home, "text.mp4").apply { writeText("not a video") }
        assertFails { openMovie(f) }
        assertNull(MovieMaker.make(clip, "air-256qam") { false })
    }

    @Test
    fun playsWhileItArrives() {
        val made = assertNotNull(MovieMaker.make(clip, "extreme-16384qam") { true })
        assertEquals(5.0, made.seconds, 0.1)
        tx.encodeFile(made.ivf, "clip.ivf", false, "air-256qam")
        val sound = sent("air-256qam")
        decode(recording("video.wav", sound))
        until("the video's end") { VideoModel.ended }
        Thread.sleep(150)
        val v = assertNotNull(VideoModel.view)
        assertTrue(v.whole && !VideoModel.waiting && VideoModel.at > 4.8, "$v at ${VideoModel.at}")
        val c = assertNotNull(VideoModel.frame).asSkiaBitmap().getColor(5, 5)
        assertTrue(c and 255 > 150 && (c shr 16 and 255) < 90, "%x".format(c))
        assertTrue(saved().any { it.endsWith("clip.ivf") }, "${saved()}")
        VideoModel.again()
        until("again") { !VideoModel.ended }
        until("again to the end") { VideoModel.ended }
        // another content: the video goes
        decode(recording("text.wav", text("hello")))
        assertNull(VideoModel.frame)
        assertNull(VideoModel.view)
    }

    /** The first frame, before it is made and after; a look has its own size, and the file stays within the modem's rate. */
    @Test
    fun firstFrameAndLooks() {
        val noise = java.util.Random(7)
        val sizes = listOf("usual", "sharp", "smooth").map { look ->
            assertNotNull(MovieMaker.make(clip, "air-16qam", look) { true }).let { listOf(it.width, it.height, it.fps) }
        }
        assertEquals(listOf(listOf(192, 108, 8), listOf(256, 144, 5), listOf(160, 90, 12)), sizes)
        Core.str("video_begin", 160, 90, 10, 40_000)
        repeat(60) { Core.strWith("video_push", arrayOf(ByteArray(160 * 90 * 3).also(noise::nextBytes))) }
        val ivf = Core.bytes("video_finish")
        assertTrue(ivf.size in 20_000..30_100 + 1000, "${ivf.size}")
        assertEquals(160 to 90, assertNotNull(MovieMaker.first(ivf, "a.ivf")).let { it.width to it.height })
        val p = assertNotNull(MovieMaker.first(clip.readBytes(), "clip.mp4", 320))
        assertTrue(p.width == 320 && p.height == 180 && (p.argb[0] shr 16 and 255) > 150, "%x".format(p.argb[0]))
        assertFails { MovieMaker.first("no video".toByteArray(), "x.mp4") }
    }

    /** Every field of the core's answer has its place here, and the start can be shown long before the end. */
    @Test
    fun theStartIsReadyBeforeTheEnd() {
        // (noise does not compress: 4 s of it fill several blocks)
        val noise = java.util.Random(7)
        Core.str("video_begin", 160, 90, 10, 100_000)
        repeat(40) { Core.strWith("video_push", arrayOf(ByteArray(160 * 90 * 3).also(noise::nextBytes))) }
        tx.encodeFile(Core.bytes("video_finish"), "clip.ivf", false, "air-256qam")
        val sound = sent("air-256qam")
        val r = CoreReceiver(object : RxListener { override fun onEvent(kind: String, json: String) {} })
        try {
            assertNull(r.video())
            var partly = 0
            for (i in sound.indices step 9600) {
                r.feedPcm16(sound.copyOfRange(i, minOf(i + 9600, sound.size)))
                val v = r.video() ?: continue
                if (!v.whole && v.readyS > 1) partly++
            }
            assertTrue(partly > 0)
            assertEquals(0.0, assertNotNull(r.videoNext()).atS)
            Json { ignoreUnknownKeys = false }.decodeFromString<VideoView>(Core.rxCallStr(r.handle, "video", "[]"))
        } finally { r.close() }
    }
}
