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

    private fun tmpDir() = kotlin.io.path.createTempDirectory("rxq").toFile()

    @Test
    fun feedPiecesAreAtLeast100msWhateverTheRecorderBlock() {
        val q = RxAudioQueue({ tmpDir() })
        val ms10 = SAMPLE_RATE / 100 * 2                       // a 10 ms block (waterfall at 100 Hz)
        repeat(10) { i -> q.put(ByteArray(ms10) { i.toByte() }) }
        val p = q.takePiece(50)!!
        assertEquals(10 * ms10, p.size)                          // ten blocks joined, in order
        assertEquals(0, p[0].toInt()); assertEquals(9, p[p.size - 1].toInt())
        // behind: 300 blocks wait -> one call takes up to 1 s of them
        repeat(300) { q.put(ByteArray(ms10)) }
        assertEquals(100 * ms10, q.takePiece(50)!!.size)
        assertEquals(200L * ms10, q.queuedBytes())
        assertEquals(2.0, q.lagSeconds(), 1e-9)
        // the recorder stopped after 30 ms: what there is, not a wait for more
        q.clear(); repeat(3) { q.put(ByteArray(ms10)) }
        assertEquals(3 * ms10, q.takePiece(50)!!.size)
        assertEquals(null, q.takePiece(50))
        // a 100 ms block passes as it is
        q.put(ByteArray(10 * ms10)); assertEquals(10 * ms10, q.takePiece(50)!!.size)
    }

    @Test
    fun audioBeyondTheMemoryLimitWaitsOnDiskInOrder() {
        val dir = tmpDir()
        val ms10 = SAMPLE_RATE / 100 * 2
        val q = RxAudioQueue({ dir }, ramLimit = 5L * ms10)        // 50 ms in memory, the rest on disk
        // 3 s of audio whose every 16-bit sample is its own index: any loss or reordering shows
        val n = 300
        fun block(i: Int) = ByteArray(ms10).also { b ->
            for (j in 0 until ms10 / 2) { val v = i * (ms10 / 2) + j; b[2 * j] = v.toByte(); b[2 * j + 1] = (v shr 8).toByte() }
        }
        repeat(n) { q.put(block(it)) }
        assertTrue(q.usedDisk)
        assertEquals(1, dir.listFiles()!!.count { it.name.startsWith("rx_spill") })
        assertEquals(n.toLong() * ms10, q.queuedBytes())
        val got = java.io.ByteArrayOutputStream()
        // read half, then more audio arrives (it must queue behind the disk part), read the rest
        while (got.size() < n / 2 * ms10) got.write(q.takePiece(50)!!)
        repeat(20) { q.put(block(n + it)) }
        while (true) got.write(q.takePiece(50) ?: break)
        val all = got.toByteArray()
        assertEquals((n + 20) * ms10, all.size)
        for (k in 0 until all.size / 2) {
            val v = (all[2 * k].toInt() and 0xff) or ((all[2 * k + 1].toInt() and 0xff) shl 8)
            assertEquals(k and 0xffff, v, "sample $k")
        }
        // read to its end: the file is emptied and new audio waits in memory again
        q.put(block(0)); assertEquals(ms10.toLong(), q.queuedBytes())
        q.clear()
        assertEquals(0, dir.listFiles()!!.count { it.name.startsWith("rx_spill") })   // deleted
    }

    @Test
    fun theReceiverSpoolsItsAudioToFilesAndRemovesThem() {
        // a text signal, fed as the recorder would (16-bit mono), with the audio on disk
        Core.strWith("encode_file", arrayOf("CQ de N0CALL".toByteArray()), "message.txt", true, "air-16qam")
        Core.str("build", "air-16qam", "auto", 32, 0, -1.0, false, "", false, 0.0)
        val stereo = Core.bytes("signal_pcm16", "both", 0.8, false)
        val mono = ByteArray(stereo.size / 2)
        for (i in 0 until stereo.size / 4) { mono[2 * i] = stereo[4 * i]; mono[2 * i + 1] = stereo[4 * i + 1] }
        val dir = tmpDir()
        var done = ""
        val rx = CoreReceiver(object : RxListener {
            override fun onEvent(kind: String, json: String) { if (kind == "done") done = json }
        })
        rx.spool(dir, "i16")
        var i = 0
        while (i < mono.size) { rx.feedPcm16(mono.copyOfRange(i, minOf(mono.size, i + 9600))); i += 9600 }
        assertTrue(dir.listFiles()!!.any { it.name.startsWith("rx_") && it.name.endsWith(".pcm") }, "audio on disk")
        rx.feedPcm16(ByteArray(48000 * 2 * 3))
        rx.flush()
        assertTrue(done.contains("\"ok\":true"), done)
        rx.close()
        assertEquals(0, dir.listFiles()!!.size, "the files go with the receiver")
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

    /** P6: a recording opened piece by piece (rxFeedWavChunk, odd sizes, then rxFeedWavEnd)
     *  gives the same events as the whole file (rxFeedWav). */
    @Test
    fun aRecordingFedInPiecesGivesTheSameEvents() {
        Core.strWith("encode_file", arrayOf("CQ de N0CALL".toByteArray()), "message.txt", true, "air-16qam")
        Core.str("build", "air-16qam", "auto", 32, 0, -1.0, false, "", false, 0.0)
        val stereo = Core.bytes("signal_pcm16", "both", 0.8, false)
        val mono = ByteArray(stereo.size / 2)
        for (i in 0 until stereo.size / 4) { mono[2 * i] = stereo[4 * i]; mono[2 * i + 1] = stereo[4 * i + 1] }
        val f = File.createTempFile("phonon", ".wav")
        WavFileWriter(f).apply { write(mono); close() }
        val wav = f.readBytes()
        f.delete()
        fun events(feed: (Long, RxListener) -> Unit): List<Pair<String, String>> {
            val out = mutableListOf<Pair<String, String>>()
            val h = Core.rxNew()
            try {
                feed(h, object : RxListener { override fun onEvent(kind: String, json: String) { out += kind to json } })
            } finally {
                Core.rxFree(h)
            }
            return out
        }
        val whole = events { h, l -> Core.rxFeedWav(h, wav, l) }
        val pieces = events { h, l ->
            var i = 0
            while (i < wav.size) {
                val n = minOf(7777, wav.size - i)
                Core.rxFeedWavChunk(h, wav.copyOfRange(i, i + n), l)
                i += n
            }
            Core.rxFeedWavEnd(h, l)
        }
        assertTrue(whole.any { it.first == "done" }, "events: ${whole.map { it.first }}")
        assertEquals(whole.map { it.first }, pieces.map { it.first })
    }
}
