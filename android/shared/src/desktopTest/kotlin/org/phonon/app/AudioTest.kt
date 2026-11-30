package org.phonon.app

import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** The PC's audio side without playing anything aloud: devices, the WAV writer, a recording fed back to the core. */
class AudioTest {
    @Test
    fun listsDevices() {
        assertTrue(AudioDevices.outputs().first().ref == null)    // "System default" first
        assertTrue(AudioDevices.inputs().isNotEmpty())
    }

    @Test
    fun feedPiecesAreAtLeast100msWhateverTheRecorderBlock() {
        val q = java.util.concurrent.LinkedBlockingQueue<ByteArray>()
        val ms10 = SAMPLE_RATE / 100 * 2                       // a 10 ms block (waterfall at 100 Hz)
        repeat(10) { i -> q.put(ByteArray(ms10) { i.toByte() }) }
        val p = takeFeedPiece(q, 50)!!
        assertEquals(10 * ms10, p.size)                          // ten blocks joined, in order
        assertEquals(0, p[0].toInt()); assertEquals(9, p[p.size - 1].toInt())
        // behind: 300 blocks wait -> one call takes up to 1 s of them
        repeat(300) { q.put(ByteArray(ms10)) }
        assertEquals(100 * ms10, takeFeedPiece(q, 50)!!.size)
        assertEquals(200, q.size)
        // the recorder stopped after 30 ms: what there is, not a wait for more
        q.clear(); repeat(3) { q.put(ByteArray(ms10)) }
        assertEquals(3 * ms10, takeFeedPiece(q, 50)!!.size)
        assertEquals(null, takeFeedPiece(q, 50))
        // a 100 ms block passes as it is
        q.put(ByteArray(10 * ms10)); assertEquals(10 * ms10, takeFeedPiece(q, 50)!!.size)
    }

    @Test
    fun wavWriterRoundTripsThroughTheReceiver() {
        // a text signal from the core, written as the recorder would (mono), decoded by the core
        Core.strWith("encode_file", arrayOf("CQ de N0CALL".toByteArray()), "message.txt", true, "air-16qam")
        Core.str("build", "air-16qam", "auto", 32, 0, -1.0, false, "", false, 0.0)
        val stereo = Core.bytes("signal_pcm16", "both", 0.8, false)
        val mono = ByteArray(stereo.size / 2)
        for (i in 0 until stereo.size / 4) { mono[2 * i] = stereo[4 * i]; mono[2 * i + 1] = stereo[4 * i + 1] }
        val f = File.createTempFile("phonon", ".wav")
        WavFileWriter(f).apply { write(mono.copyOf(mono.size / 2)); write(mono.copyOfRange(mono.size / 2, mono.size)); close() }
        assertEquals(44L + mono.size, f.length())
        val kinds = mutableListOf<String>()
        val h = Core.rxNew()
        try {
            Core.rxFeedWav(h, f.readBytes(), object : RxListener { override fun onEvent(kind: String, json: String) { kinds += kind } })
            assertTrue("done" in kinds || "object" in kinds, "events: $kinds")
        } finally {
            Core.rxFree(h); f.delete()
        }
        assertTrue(peakDb(mono) > -30.0, "peak ${peakDb(mono)} dBFS")
    }
}
