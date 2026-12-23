package org.phonon.app

import java.io.ByteArrayOutputStream
import java.nio.file.Files
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertTrue

/**
 * SignalPlayback without a sound card: a silent sink collects what would be played. It must
 * be the whole signal (signal_pcm16) byte for byte, built ahead in memory or, when the memory
 * cap is too small, on disk; a beacon repeats it with the gap in between.
 */
class PlaybackTest {
    private val tx = CoreTransmitter()
    private class Sink(private val stopAfter: Int = Int.MAX_VALUE) : PcmSink {
        val out = ByteArrayOutputStream()
        @Volatile private var stop = false
        @Volatile override var playing = false
        override val framesPlayed: Long get() = out.size() / 4L
        override fun play(feed: PcmFeed, device: AudioDevice?, onEnd: (error: String?) -> Unit) {
            stop = false
            playing = true
            thread {
                var n = 0
                while (!stop && n < stopAfter) {
                    val p = feed.next() ?: break
                    out.write(p)
                    n++
                }
                playing = false
                onEnd(null)
            }
        }
        override fun stop() { stop = true }
    }

    private fun build(modem: String) {
        tx.encodeFile(ByteArray(6000) { (it * 13).toByte() }, "data.bin", false, modem)
        tx.build(BuildOptions(modem))
    }

    private fun run(sink: Sink, cap: Long, loop: Boolean = false): Sink {
        val done = CountDownLatch(1)
        var error: String? = null
        SignalPlayback(tx, sink, Files.createTempDirectory("phonon").toFile(), cap)
            .start("both", 0.8, false, null, loop = loop, loopGapS = 0.5, onEnd = { done.countDown() },
                   onError = { error = it })
        assertTrue(done.await(120, TimeUnit.SECONDS), "playback did not end")
        assertTrue(error == null, "error: $error")
        return sink
    }

    @Test
    fun inMemoryEqualsTheWholeSignal() {
        build("narrow-qpsk")
        val whole = tx.signalPcm16("both", 0.8, false)
        assertContentEquals(whole, run(Sink(), 512L shl 20).out.toByteArray())
    }

    /** A signal shorter than the speed probe (an fsk16 text, 1.98 s; without the end sound,
     *  which makes it 2.38 s since TX-25) plays whole, once and as a beacon (the producer
     *  read on after the probe had reached the end: "signal_open first"; 2026-12-18). */
    @Test
    fun aSignalShorterThanTheProbePlays() {
        tx.encodeFile("CQ".toByteArray(), "message.txt", true, "fsk16")    // a typed text: the short block
        tx.build(BuildOptions("fsk16", endSound = false))
        val whole = tx.signalPcm16("both", 0.8, false)
        assertTrue(whole.size / 4 < SignalPlayback.PROBE_S * SAMPLE_RATE, "not shorter: ${whole.size / 4} frames")
        assertContentEquals(whole, run(Sink(), 512L shl 20).out.toByteArray())
        assertContentEquals(whole, run(Sink(), 0L).out.toByteArray())       // on disk
        val gap = ByteArray((0.5 * SAMPLE_RATE).toInt() * 4)
        val got = run(Sink(stopAfter = 60), 512L shl 20, loop = true).out.toByteArray()
        assertContentEquals(whole + gap + whole, got.copyOf(2 * whole.size + gap.size))
    }

    @Test
    fun onDiskWhenTheMemoryCapIsTooSmall() {
        build("narrow-qpsk")
        val whole = tx.signalPcm16("both", 0.8, false)
        // a cap of 1 byte: nothing may be built ahead in memory, so the file path is taken
        // (only when the device is slower than real time; force it by a cap below any need)
        assertContentEquals(whole, run(Sink(), 0L).out.toByteArray())
    }

    /** A sink that keeps each play() apart (its own buffer and stop flag); the first one
     *  plays slowly, as a sound card does. */
    private class RunsSink : PcmSink {
        class Run { val out = ByteArrayOutputStream(); @Volatile var stop = false }
        val runs = java.util.Collections.synchronizedList(mutableListOf<Run>())
        @Volatile private var cur = Run()
        @Volatile override var playing = false
        override val framesPlayed: Long get() = cur.out.size() / 4L
        override fun play(feed: PcmFeed, device: AudioDevice?, onEnd: (error: String?) -> Unit) {
            val r = Run()
            cur = r
            val slow = runs.isEmpty()
            runs += r
            playing = true
            thread {
                while (!r.stop) {
                    val p = feed.next() ?: break
                    r.out.write(p)
                    if (slow) Thread.sleep(2)
                }
                playing = false
                onEnd(null)
            }
        }
        override fun stop() { cur.stop = true }
    }

    /** Stop, then Send again at once: the second signal plays whole and without an error
     *  (one stop flag for all starts let the first start's producer read on from the second
     *  signal: pieces lost, or "signal_open first" when it reached the end; 2026-12-02). */
    @Test
    fun stopThenSendPlaysTheWholeNewSignal() {
        build("narrow-qpsk")
        val whole = tx.signalPcm16("both", 0.8, false)
        val sink = RunsSink()
        val pb = SignalPlayback(tx, sink, Files.createTempDirectory("phonon").toFile(), 512L shl 20)
        var error: String? = null
        pb.start("both", 0.8, false, null, onEnd = {}, onError = { error = it })
        val t0 = System.nanoTime()
        while ((sink.runs.isEmpty() || sink.runs[0].out.size() < 4 * 4800) && System.nanoTime() - t0 < 60e9) Thread.sleep(5)
        val done = CountDownLatch(1)
        pb.start("both", 0.8, false, null, onEnd = { done.countDown() }, onError = { error = it })
        assertTrue(done.await(120, TimeUnit.SECONDS), "the second playback did not end")
        assertTrue(error == null, "error: $error")
        assertContentEquals(whole, sink.runs.last().out.toByteArray())
    }

    /** An output that cannot be opened, or that is gone after [pieces] pieces. */
    private class BadSink(private val pieces: Int) : PcmSink {
        override val playing = false
        override val framesPlayed = 0L
        override fun play(feed: PcmFeed, device: AudioDevice?, onEnd: (error: String?) -> Unit) {
            if (pieces == 0) throw javax.sound.sampled.LineUnavailableException("the output is in use")
            thread { repeat(pieces) { feed.next() }; onEnd("the output went away") }
        }
        override fun stop() {}
    }

    /** Audit a4-9, S10: the thread that builds the signal, and the file it was built into, stayed when the
     *  output could not be opened; one that broke off counted as an ordinary end. */
    @Test
    fun aBadOutputLeavesNothingBehind() {
        fun building() = Thread.getAllStackTraces().keys.filter { it.name == "signal-build" }.toSet()
        build("narrow-qpsk")
        val before = building()                 // (another test's, just ending)
        for ((pieces, why) in listOf(0 to "the output is in use", 5 to "the output went away")) for (cap in listOf(512L shl 20, 0L)) {
            val dir = Files.createTempDirectory("phonon").toFile()
            val done = CountDownLatch(1)
            val errors = java.util.Collections.synchronizedList(mutableListOf<String>())
            SignalPlayback(tx, BadSink(pieces), dir, cap).start("both", 0.8, false, null, loop = true,
                onEnd = { done.countDown() }, onError = { errors += it })
            assertTrue(done.await(60, TimeUnit.SECONDS), "no end: $why, cap $cap")
            kotlin.test.assertEquals(listOf(why), errors.toList())
            val t0 = System.nanoTime()
            while ((building() - before).isNotEmpty() && System.nanoTime() - t0 < 3e9) Thread.sleep(20)
            kotlin.test.assertEquals(emptySet(), building() - before, "threads left: $why, cap $cap")
            kotlin.test.assertEquals(emptyList(), dir.list()!!.toList(), "files left: $why")
        }
    }

    /** Audit S10: an output takes a piece in parts; one that takes nothing is gone, unless it was stopped. */
    @Test
    fun anOutputThatTakesNothingIsAnError() {
        val got = ByteArrayOutputStream()
        val data = ByteArray(1000) { it.toByte() }
        fun some(from: Int, n: Int) = minOf(n, 300).also { got.write(data, from, it) }
        kotlin.test.assertEquals(1000, writeAll(data, { false }, ::some))
        assertContentEquals(data, got.toByteArray())
        for (r in listOf(0, -6)) {
            val e = runCatching { writeAll(data, { false }) { from, _ -> if (from < 600) 300 else r } }.exceptionOrNull()
            assertTrue(e is java.io.IOException, "$e")
        }
        var stopped = false
        kotlin.test.assertEquals(300, writeAll(data, { stopped }) { from, _ -> if (from == 0) 300 else { stopped = true; 0 } })
    }

    /** Audit S11: what a killed app left of a signal built on disk goes at the start; nothing else does. */
    @Test
    fun oldSignalsAreSwept() {
        val dir = Files.createTempDirectory("phonon").toFile()
        val old = java.io.File.createTempFile("phonon-signal", ".pcm", dir).apply { writeBytes(ByteArray(100)) }
        val others = listOf("phonon-signal.pcm", "phonon-signal12.pcm.txt", "my phonon-signal1.pcm", "voice.opus").map { java.io.File(dir, it).apply { writeText("x") } }
        SignalPlayback.sweep(dir)
        assertTrue(!old.exists() && others.all { it.exists() }, "${dir.list()!!.toList()}")
        SignalPlayback.sweep(java.io.File(dir, "not there"))
        dir.deleteRecursively()
    }

    @Test
    fun beaconRepeatsWithTheGap() {
        build("air-16qam")
        val whole = tx.signalPcm16("both", 0.8, false)
        val got = run(Sink(stopAfter = 120), 512L shl 20, loop = true).out.toByteArray()
        // at least two rounds: signal, 0.5 s of silence, the signal again
        val gap = ByteArray((0.5 * SAMPLE_RATE).toInt() * 4)
        assertTrue(got.size >= 2 * whole.size + gap.size, "only ${got.size} bytes")
        assertContentEquals(whole + gap + whole, got.copyOf(2 * whole.size + gap.size))
    }
}
