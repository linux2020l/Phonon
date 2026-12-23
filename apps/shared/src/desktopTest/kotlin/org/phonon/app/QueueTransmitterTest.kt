package org.phonon.app

import org.phonon.ui.Incoming
import org.phonon.ui.PictureSettings
import org.phonon.ui.QueueSettings
import org.phonon.ui.QueueTransmitter
import org.phonon.ui.TxModel
import java.io.ByteArrayOutputStream
import kotlin.concurrent.thread
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** The queue's own transmitter (DECISIONS I2 4b), with the real core and a silent sink. */
class QueueTransmitterTest {
    /** Collects what would be played, as fast as it comes. */
    private class Sink : PcmSink {
        val out = ByteArrayOutputStream()
        @Volatile private var stop = false
        @Volatile override var playing = false
        override val framesPlayed: Long get() = out.size() / 4L
        override fun play(feed: PcmFeed, device: AudioDevice?, onEnd: (error: String?) -> Unit) {
            stop = false
            playing = true
            thread {
                while (!stop) out.write(feed.next() ?: break)
                playing = false
                onEnd(null)
            }
        }
        override fun stop() { stop = true }
    }

    private fun settings(keyMissing: Boolean = false, fileNames: Boolean = true, output: String = "") = QueueSettings(PictureSettings("whole", 320 to 240, 50, false, null),
        "air-16qam", BuildOptions("air-16qam"), "air-16qam", BuildOptions("air-16qam"), "both", 0.8, output, keyMissing, fileNames)

    private fun item(name: String, data: ByteArray) = Incoming.Item(name, data.size.toLong()) { data.inputStream() }

    /** What the sound carries: the file's name and bytes. */
    private fun receive(stereo: ByteArray): Pair<String, ByteArray> {
        val mono = ByteArray(stereo.size / 2)
        for (i in 0 until stereo.size / 4) { mono[2 * i] = stereo[4 * i]; mono[2 * i + 1] = stereo[4 * i + 1] }
        val dir = kotlin.io.path.createTempDirectory("queue").toFile()
        val rx = CoreReceiver(object : RxListener { override fun onEvent(kind: String, json: String) {} })
        try {
            rx.feedPcm16(mono)
            rx.feedPcm16(ByteArray(SAMPLE_RATE * 2))
            rx.flush()
            return rx.fileInfo(dir.path, "").name.orEmpty() to rx.fileBytes()
        } finally { rx.close(); dir.deleteRecursively() }
    }

    /** The screen's content changed after the queue prepared its file: the queue still sends
     *  its own (it used to send what the screen held), and the screen keeps its own. */
    @Test
    fun theScreenAndTheQueueDoNotTouchEachOther() {
        val sink = Sink()
        val q = QueueTransmitter({ settings() }, { sink })
        val data = ByteArray(700) { (it * 31).toByte() }
        q.begin()
        try {
            assertNull(q.prepare(item("queued.bin", data)))
            TxModel.tx.encodeFile(ByteArray(3000) { (it * it).toByte() }, "draft.bin", false, "air-16qam")
            val draft = TxModel.tx.build(BuildOptions("air-16qam")).airtime
            assertNull(q.send { _, _ -> })
            val (name, bytes) = receive(sink.out.toByteArray())
            assertEquals("queued.bin", name)
            assertTrue(data.contentEquals(bytes), "${bytes.size} bytes")
            assertEquals(draft, TxModel.tx.signalOpen("both", 0.8, false).seconds, 0.01)
        } finally { q.end() }
    }

    /** "Send file names" off (the default): the receiver gets the bytes and the kind, not the name. */
    @Test
    fun theFilesNameStaysHome() {
        val sink = Sink()
        val q = QueueTransmitter({ settings(fileNames = false) }, { sink })
        val data = ByteArray(300) { (it * 17).toByte() }
        q.begin()
        try {
            assertNull(q.prepare(item("John Smith contract.pdf", data)))
            assertNull(q.send { _, _ -> })
        } finally { q.end() }
        val (name, bytes) = receive(sink.out.toByteArray())
        assertEquals("file.pdf", name)
        assertTrue(data.contentEquals(bytes), "${bytes.size} bytes")
    }

    /** Encryption on, no passphrase: the file is refused, not sent in the clear. */
    @Test
    fun nothingGoesInTheClearWhenThePassphraseIsMissing() {
        val q = QueueTransmitter({ settings(keyMissing = true) }, { Sink() })
        q.begin()
        try { assertNotNull(q.prepare(item("secret.txt", ByteArray(10)))) } finally { q.end() }
    }

    /** Audit S10: the output is gone in the middle: the file is not "sent". */
    @Test
    fun anOutputThatBreaksOffIsAnError() {
        val sink = object : PcmSink {
            override val playing = false
            override val framesPlayed = 0L
            override fun play(feed: PcmFeed, device: AudioDevice?, onEnd: (error: String?) -> Unit) { thread { feed.next(); onEnd("gone") } }
            override fun stop() {}
        }
        val q = QueueTransmitter({ settings() }, { sink })
        q.begin()
        try {
            assertNull(q.prepare(item("a.bin", ByteArray(60_000) { (it * it * 7).toByte() })))
            assertEquals("gone", q.send { _, _ -> })
        } finally { q.end() }
    }

    /** The chosen output is unplugged between two files: an error, not the system's default output.
     *  One that was not there from the start plays there, as the Transmit screen says. */
    @Test
    fun anOutputGoneBetweenTwoFilesIsAnError() {
        val sink = Sink()
        var there = listOf(AudioDevice(null, SYSTEM_DEFAULT), AudioDevice(null, "Cable"))
        fun sendOne(q: QueueTransmitter): String? {
            assertNull(q.prepare(item("a.bin", ByteArray(100))))
            return q.send { _, _ -> }
        }
        val q = QueueTransmitter({ settings(output = "Cable") }, { sink }, { there })
        q.begin()
        try {
            assertNull(sendOne(q))
            val played = sink.out.size()
            assertTrue(played > 0)
            there = there.take(1)
            assertNotNull(sendOne(q))
            assertEquals(played, sink.out.size(), "nothing went to the default output")
        } finally { q.end() }
        q.begin()
        try { assertNull(sendOne(q)) } finally { q.end() }
    }

    /** Stop pressed just before the sound starts: it does not play to its end. */
    @Test
    fun stopBeforeTheStartIsNotLost() {
        val sink = Sink()
        val q = QueueTransmitter({ settings() }, { sink })
        q.begin()
        try {
            assertNull(q.prepare(item("a.bin", ByteArray(60_000) { (it * it * 7).toByte() })))
            q.stop()
            q.send { _, _ -> }
            assertEquals(0, sink.out.size())
        } finally { q.end() }
    }
}
