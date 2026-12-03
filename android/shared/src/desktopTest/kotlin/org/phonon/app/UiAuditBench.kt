package org.phonon.app

import org.phonon.ui.Settings
import org.phonon.ui.WaterfallModel
import kotlin.test.Test

/** UI audit (2026-12-04): what the UI's parts cost, measured. Opens the microphone, so only
 *  on request: PHONON_AUDIT=1 .\gradlew.bat :shared:desktopTest --tests "org.phonon.app.UiAuditBench" */
class UiAuditBench {
    private fun asked() = org.junit.Assume.assumeTrue("PHONON_AUDIT=1", System.getenv("PHONON_AUDIT") == "1")

    private fun pcm(seconds: Double): ByteArray {
        val n = (48000 * seconds).toInt()
        val r = java.util.Random(1)
        val b = ByteArray(n * 2)
        for (i in 0 until n) {
            val v = (Math.sin(i * 0.1) * 8000 + r.nextGaussian() * 2000).toInt().coerceIn(-32768, 32767)
            b[2 * i] = v.toByte(); b[2 * i + 1] = (v shr 8).toByte()
        }
        return b
    }

    private fun ms(f: () -> Unit): Double { val t = System.nanoTime(); f(); return (System.nanoTime() - t) / 1e6 }

    /** How evenly Java Sound hands the microphone's 40 ms blocks over (as Recorder reads them). */
    @Test
    fun micTiming() {
        asked()
        val fmt = javax.sound.sampled.AudioFormat(48000f, 16, 1, true, false)
        val l = runCatching { javax.sound.sampled.AudioSystem.getTargetDataLine(fmt) }.getOrNull()
            ?: return println("AUDIT mic: no input")
        l.close()
        for (bufMs in listOf(1000, 200, 160, 120, 100)) {
            val line = javax.sound.sampled.AudioSystem.getTargetDataLine(fmt)
            line.open(fmt, 48000 * 2 * bufMs / 1000); line.start()
            val block = ByteArray(48000 * 40 / 1000 * 2)
            val times = ArrayList<Double>()
            val t0 = System.nanoTime()
            var overrun = 0
            while (times.size < 250) {                        // 10 s
                var got = 0
                while (got < block.size) got += maxOf(0, line.read(block, got, block.size - got))
                if (line.available() >= line.bufferSize) overrun++
                times.add((System.nanoTime() - t0) / 1e6)
            }
            val real = line.bufferSize
            line.stop(); line.close()
            val gaps = times.zipWithNext { a, b -> b - a }.drop(5)
            println("AUDIT mic buffer %d ms (got %d ms): gaps median %.0f / max %.0f ms, bursts (gap < 2 ms) %d of %d, full buffer %d"
                .format(bufMs, real * 1000 / 96000, gaps.sorted()[gaps.size / 2], gaps.max(), gaps.count { it < 2 }, gaps.size, overrun))
        }
    }

    /** What one crop change costs on Transmit: the encode, then the airtime of every modem. */
    @Test
    fun cropChange() {
        asked()
        val w = 4000; val h = 3000                       // a phone photo
        val rnd = java.util.Random(7)
        val px = IntArray(w * h) { i -> val x = i % w; val y = i / w
            val r = (128 + 100 * Math.sin(x / 700.0) * Math.cos(y / 500.0) + rnd.nextInt(40) - 20).toInt().coerceIn(0, 255)
            (0xFF shl 24) or (r shl 16) or ((x * 255 / w) shl 8) or (y * 255 / h) }
        val src = PlatformImages.png(Pixels(w, h, px))
        val modems = kotlinx.serialization.json.Json.parseToJsonElement(Core.str("modem_choices")).let { it as kotlinx.serialization.json.JsonArray }
            .map { (it as kotlinx.serialization.json.JsonArray)[0].toString().trim('"') }
        for (crop in listOf(0f, 0.01f, 0.02f, 0.03f)) {
            val e = PicEdit(l = crop, t = crop, r = 1 - crop, b = 1 - crop)
            val te = ms { Pictures.encodePicture(src, "whole", 1, 1, 1280, 720, 70, false, "air-16qam", e) }
            var n = 0
            val ta = ms { for (m in modems) runCatching { Core.str("airtime", m) }.onSuccess { n++ } }
            println("AUDIT crop %.2f: encode %.0f ms, airtimes %d modems %.0f ms".format(crop, te, n, ta))
        }
        val te = ms { repeat(5) { Pictures.editorView(src, PicEdit()) } }
        println("AUDIT editorView (the crop screen's picture): %.0f ms".format(te / 5))
    }

    /** Is any sound lost with a small line buffer? 30 s per size, frames read vs the wall
     *  clock (a sound card's clock is within ~100 ppm: 0.003 s in 30 s; a lost block is 0.04 s).
     *  The reading thread also does what the recorder's callback does today (WAV write, peak,
     *  the waterfall) to see whether that is enough to overrun. */
    @Test
    fun micLoss() {
        asked()
        val fmt = javax.sound.sampled.AudioFormat(48000f, 16, 1, true, false)
        val wf = org.phonon.ui.WaterfallModel()
        val st = Settings(fftSize = 8192, waterfallRowsPerS = 20)
        for (bufMs in listOf(100, 160, 1000)) {
            val line = javax.sound.sampled.AudioSystem.getTargetDataLine(fmt)
            line.open(fmt, 48000 * 2 * bufMs / 1000); line.start()
            val block = ByteArray(48000 * 40 / 1000 * 2)
            val wav = java.io.File.createTempFile("audit", ".wav"); val w = WavFileWriter(wav)
            fun readBlock() { var got = 0; while (got < block.size) got += maxOf(0, line.read(block, got, block.size - got)) }
            repeat(25) { readBlock() }                          // 1 s warm-up
            while (line.available() > 0) line.read(block, 0, minOf(block.size, line.available() / 2 * 2))
            val t0 = System.nanoTime(); var frames = 0L; var maxGap = 0.0; var last = t0
            while (System.nanoTime() - t0 < 30_000_000_000L) {
                readBlock(); frames += block.size / 2
                val now = System.nanoTime(); maxGap = maxOf(maxGap, (now - last) / 1e6); last = now
                w.write(block); peakDb(block); wf.push(block, st)
            }
            val secs = (System.nanoTime() - t0) / 1e9
            val missing = secs * 48000 - frames - line.available() / 2
            line.stop(); line.close(); w.close(); wav.delete()
            println("AUDIT mic loss buffer %d ms: %.2f s, missing %.0f frames = %.1f ms, max gap between blocks %.0f ms"
                .format(bufMs, secs, missing, missing / 48.0, maxGap))
        }
    }

    /** After C1: the real Recorder (100 ms line, the pump) with Receive's work on each block
     *  (WAV, peak, the waterfall at FFT 8192), 60 s: how evenly blocks come, and any loss. */
    @Test
    fun recorderAfter() {
        asked()
        recorderBlockMs = 40
        val wf = org.phonon.ui.WaterfallModel()
        val st = Settings(fftSize = 8192, waterfallRowsPerS = 20)
        val wav = java.io.File.createTempFile("audit", ".wav"); val w = WavFileWriter(wav)
        var frames = 0L; var t0 = 0L
        val r = Recorder()
        r.start(0, null, { b ->
            if (t0 == 0L) t0 = System.nanoTime() - 40_000_000L     // the first block = 40 ms heard
            frames += b.size / 2; w.write(b); peakDb(b); wf.push(b, st)
        }) { println("AUDIT recorder error: $it") }
        Thread.sleep(60_000)
        val secs = (System.nanoTime() - t0) / 1e9
        r.stop(); Thread.sleep(300); w.close(); wav.delete()
        println("AUDIT recorder after C1: %.1f s, frames vs clock %.0f ms, pump lost %.0f ms"
            .format(secs, (secs * 48000 - frames) / 48.0, r.lostMs))
    }

    @Test
    fun waterfall() {
        asked()
        for (fft in listOf(2048, 8192)) {
            val s = Settings(fftSize = fft, waterfallRowsPerS = 20)
            val m = WaterfallModel()
            val block = pcm(0.04)                       // a 40 ms recorder block (25 per s)
            repeat(200) { m.push(block, s) }            // warm up (JIT)
            val blocks = 250                            // 10 s of audio
            val t = ms { repeat(blocks) { m.push(block, s) } }
            println("AUDIT push fft=$fft: %.1f ms per 1 s of audio (%.1f %% of one core)".format(t / 10, t / 10 / 10))
        }
        val m = WaterfallModel()
        repeat(50) { PlatformImages.imageBitmap(m.pixels()) }
        val n = 200
        val t = ms { repeat(n) { PlatformImages.imageBitmap(m.pixels()) } }
        println("AUDIT pixels()+imageBitmap: %.2f ms per frame".format(t / n))
    }
}
