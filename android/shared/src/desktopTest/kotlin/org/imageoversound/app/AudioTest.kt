package org.imageoversound.app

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
