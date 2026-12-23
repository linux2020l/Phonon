package org.phonon.ui

import org.phonon.app.AudioDevice
import org.phonon.app.PcmFeed
import org.phonon.app.PcmSink
import org.phonon.app.PcmSource
import java.io.InputStream
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** The channel test's faults (audit S9, S12), with silent outputs and inputs of the test's own. */
class ChannelModelTest : RxRig() {
    private val c = ChannelModel
    private val realOut = c.player
    private val realIn = c.recorder
    private val realOpen = UiHooks.openStream

    /** An output that cannot be opened ([broken]), or one that breaks off after its first piece. */
    private class Bad(private val broken: Boolean) : PcmSink {
        override val playing = false
        override val framesPlayed = 0L
        var plays = 0
        override fun play(feed: PcmFeed, device: AudioDevice?, onEnd: (error: String?) -> Unit) {
            plays++
            if (broken) throw javax.sound.sampled.LineUnavailableException("the output is in use")
            feed.next()
            onEnd("the output went away")
        }
        override fun stop() {}
    }

    private class Quiet : PcmSource {
        override val levelDb = -90.0
        override val lostMs = 0.0
        override val inUse = "test"
        var stopped = false
        override fun start(source: Int, device: AudioDevice?, onChunk: (ByteArray) -> Unit, onError: (String) -> Unit) {}
        override fun stop() { stopped = true }
    }

    @AfterTest
    fun back() {
        c.player = realOut; c.recorder = realIn
        UiHooks.openStream = realOpen
        c.state = "idle"; c.note = ""
    }

    @Test
    fun aProbeThatCannotBePlayedIsSaid() {
        for ((broken, why) in listOf(true to "the output is in use", false to "the output went away")) {
            val out = Bad(broken)
            c.player = out
            for (i in 1..2) {               // (pressed again: it tries again)
                c.note = ""
                c.play()
                until("said") { c.note == trf("Cannot play the probe: %s", why) }
                assertEquals("idle", c.state)
                assertEquals(i, out.plays)
            }
        }
    }

    /** Its recording holds no probe: nothing is analysed, the microphone is let go. */
    @Test
    fun aSelfTestWithoutAnOutputEnds() {
        val mic = Quiet()
        c.player = Bad(true)
        c.recorder = mic
        c.record(self = true)
        until("said") { c.note == trf("Cannot play the probe: %s", "the output is in use") }
        assertEquals("idle", c.state)
        assertTrue(mic.stopped)
    }

    /** A file over the limit: said, and not read to its end, also when its size is not known before. */
    @Test
    fun aBigRecordingIsRefusedWithWords() {
        val limit = ChannelModel.MAX_FILE
        for (known in listOf(true, false)) {
            var read = 0L
            var closed = false
            val endless = object : InputStream() {
                override fun read() = 0
                override fun read(b: ByteArray, off: Int, len: Int): Int { read += len; return len }
                override fun close() { closed = true }
            }
            c.note = ""
            UiHooks.openStream = { _, cb -> cb(endless, "long.wav", if (known) 3_000_000_000L else -1L) }
            c.openRecording()
            until("said") { c.note == trf("The recording is too big (over %d MB): cut it to a minute or two around the probe.", 24) }
            assertEquals("idle", c.state)
            assertTrue(closed && read <= if (known) 0 else limit + 65536, "$read bytes read")
        }
    }

    /** A small one is analysed as before. */
    @Test
    fun aRecordingOfTheProbeIsAnalysed() {
        val s = org.phonon.app.CoreProbe.pcm16("both", 0.5)
        val mono = ByteArray(s.size / 2)
        for (i in 0 until s.size / 4) { mono[2 * i] = s[4 * i]; mono[2 * i + 1] = s[4 * i + 1] }
        val f = recording("probe.wav", mono)
        UiHooks.openStream = { _, cb -> cb(f.inputStream(), f.name, f.length()) }
        c.report = null
        c.openRecording()
        until("a report") { c.report != null }
        assertEquals("" to "idle", c.note to c.state)
    }
}
