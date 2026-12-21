package org.phonon.app

import org.phonon.ui.TxModel
import java.io.File
import javax.imageio.IIOImage
import javax.imageio.ImageIO
import javax.imageio.ImageWriteParam
import java.awt.image.BufferedImage
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/**
 * Camera-sized pictures (6000 x 4000 and 8000 x 6000 JPEG, 15-19 MB) on the Transmit screen's
 * encode path, with a 512 MB heap (a phone's budget; the task `:shared:bigPicTest`, not part of
 * the default desktopTest: minutes, see build.gradle.kts). Report: out/ui-review/bigpic-REPORT.md.
 *
 *   .\gradlew.bat :shared:bigPicTest        (apps/, ~3-6 min)
 *
 * Checks (the author's "A-D", 2026-12-21): every size the list OFFERS encodes without an
 * OutOfMemoryError on the digital, analog and SSTV modems; a 1080p encode is under 1 s once the
 * master (one decode per picture) exists; a modem change that re-encodes decodes nothing again.
 */
class BigPicTest {
    private val tx = CoreTransmitter()
    @Volatile private var peak = 0L
    private fun used() = Runtime.getRuntime().let { it.totalMemory() - it.freeMemory() }

    /** A photo-like JPEG (smooth fields + noise: as large as a real photo's), made once and kept in build/. */
    private fun jpeg(w: Int, h: Int): ByteArray {
        val f = File("build/bigpic/photo2_${w}x$h.jpg")
        if (f.isFile) return f.readBytes()
        f.parentFile.mkdirs()
        val img = BufferedImage(w, h, BufferedImage.TYPE_3BYTE_BGR)
        val rnd = java.util.Random(7)
        val row = IntArray(w)
        // texture at three scales (1, 8 and 40 px), so a 4x smaller copy still has detail, as a real photo has
        val coarse = IntArray(w / 40 + 2) { rnd.nextInt(80) - 40 }
        var mid = IntArray(w / 8 + 2) { rnd.nextInt(60) - 30 }
        for (y in 0 until h) {
            if (y % 8 == 0) mid = IntArray(w / 8 + 2) { rnd.nextInt(60) - 30 }
            if (y % 40 == 0) for (i in coarse.indices) coarse[i] = rnd.nextInt(80) - 40
            for (x in 0 until w) {
                val tex = mid[x / 8] + coarse[x / 40]
                val r = (128 + 100 * Math.sin(x / 700.0) * Math.cos(y / 500.0) + rnd.nextInt(60) - 30 + tex).toInt().coerceIn(0, 255)
                val g = (128 + 100 * Math.sin((x + y) / 900.0) + rnd.nextInt(60) - 30 + tex).toInt().coerceIn(0, 255)
                val b = (90 + (x * 13 + y * 7) % 60 + rnd.nextInt(50) + tex).coerceIn(0, 255)
                row[x] = (r shl 16) or (g shl 8) or b
            }
            img.setRGB(0, y, w, 1, row, 0, w)
        }
        val writer = ImageIO.getImageWritersByFormatName("jpeg").next()
        val param = writer.defaultWriteParam.apply { compressionMode = ImageWriteParam.MODE_EXPLICIT; compressionQuality = 0.92f }
        f.outputStream().use { o -> ImageIO.createImageOutputStream(o).use { ios ->
            writer.output = ios; writer.write(null, IIOImage(img, null, null), param); writer.dispose() } }
        return f.readBytes()
    }

    private inline fun <T> measured(label: String, f: () -> T): T {
        System.gc(); val base = used(); peak = base
        val t0 = System.nanoTime()
        try { return f() } finally {
            println("BIGPIC %-62s %7.0f ms  heap +%4d MB".format(label, (System.nanoTime() - t0) / 1e6, (peak - base) shr 20))
        }
    }

    private fun sampler(): Thread = Thread {
        while (true) { val u = used(); if (u > peak) peak = u; try { Thread.sleep(2) } catch (e: InterruptedException) { return@Thread } }
    }.apply { isDaemon = true; start() }

    private fun size(name: String) = CorePictures.sizePresets().sizes.first { it.name == name }.limit.let { it[0] to it[1] }

    @Test
    fun theTestHasTheBudgetItAssumes() {
        if (System.getProperty("phonon.bigpic.heap") != null) return          // -PbigPicHeap: a bigger heap on purpose
        assertTrue(Runtime.getRuntime().maxMemory() < 700L shl 20, "run it as :shared:bigPicTest (512 MB heap), not desktopTest")
    }

    @Test
    fun everyOfferedSizeEncodes() {
        val s = sampler()
        try {
            val t = TxModel
            val sizes = t.sizes
            val modems = listOf("air-16qam", "ultra-bpsk", "fsk16").filter { m -> CoreModems.choices().any { it.first == m } } +
                CoreModems.choices().map { it.first }.filter { it.endsWith("-analog") }.take(1) +
                CoreModems.sstvChoices().map { it.first }.take(1)
            println("BIGPIC maxMemory ${Runtime.getRuntime().maxMemory() shr 20} MB, budget ${Pictures.pixelBudget() / 1_000_000} Mpx, modems $modems")
            val failures = mutableListOf<String>()
            for ((pw, ph) in listOf(6000 to 4000, 8000 to 6000)) {
                val bytes = jpeg(pw, ph)
                println("BIGPIC picture ${pw}x$ph, ${bytes.size shr 10} kB")
                t.image = bytes; t.edit = PicEdit(); t.content = "picture"
                Pictures.releaseMaster()
                for (m in modems) {
                    t.modem = m
                    val off = t.sizeDisabled()
                    println("BIGPIC ${pw}x$ph $m: disabled " + off.keys.sorted().joinToString { sizes[it].first.substringBefore(' ') })
                    for (i in sizes.indices) {
                        if (i in off) continue
                        val (bw, bh) = sizes[i].second
                        val label = "${pw}x$ph $m ${sizes[i].first.substringBefore(' ')}"
                        // the app's default is AV1; the WebP "whole" is the tile / part path (the auto-grid)
                        val modes = if (m.startsWith("sstv-") || m.endsWith("-analog")) listOf("whole")
                                    else if (bw <= 1920) listOf("whole", "av1-4p") else listOf("whole")
                        for (mode in modes) {
                            runCatching { measured("$label $mode") {
                                Pictures.encodePicture(tx, bytes, mode, 1, 1, bw, bh, 50, false, m, keep = true)
                            } }.onFailure { e ->
                                val msg = (e.message ?: e.toString()).lineSequence().first().take(140)
                                // a modem's own limit ("too large even as 15x15 tiles") is not a memory failure
                                if (e is OutOfMemoryError || !msg.contains("too large")) failures += "$label $mode: ${e::class.simpleName} $msg"
                                else println("BIGPIC    limit: $label $mode: $msg")
                            }
                        }
                    }
                }
            }
            assertTrue(failures.isEmpty(), failures.joinToString("\n"))
        } finally { s.interrupt(); Pictures.releaseMaster() }
    }

    @Test
    fun aFullHdEncodeIsFastOnceTheMasterExists() {
        val s = sampler()
        try {
            val bytes = jpeg(6000, 4000)
            val (bw, bh) = size("1080p")
            Pictures.releaseMaster()
            measured("first 1080p encode (decodes the master)") { Pictures.encodePicture(tx, bytes, "whole", 1, 1, bw, bh, 50, false, "air-16qam", keep = true) }
            var best = Long.MAX_VALUE
            for (m in listOf("air-16qam", "ultra-bpsk", "fsk16")) {
                val t0 = System.nanoTime()
                measured("1080p again on $m (from the master)") { Pictures.encodePicture(tx, bytes, "whole", 1, 1, bw, bh, 50, false, m, keep = true) }
                best = minOf(best, System.nanoTime() - t0)
            }
            assertTrue(best < 1_000_000_000L, "a 1080p encode from the master takes ${best / 1_000_000} ms (limit 1000)")
        } finally { s.interrupt(); Pictures.releaseMaster() }
    }

    @Test
    fun aModemChangeAndTheAutoGridDecodeNothingAgain() {
        val bytes = jpeg(6000, 4000)
        val (bw, bh) = size("2160p")
        Pictures.releaseMaster()
        val d0 = Pictures.masterDecodes.get()
        // air-16qam and ultra-bpsk have different part limits: the grid differs, the picture is the same
        assertTrue(CorePictures.objectLimit("air-16qam") != CorePictures.objectLimit("ultra-bpsk"), "the test needs two limits")
        val a = Pictures.encodePicture(tx, bytes, "whole", 1, 1, bw, bh, 70, false, "air-16qam", keep = true)
        val d1 = Pictures.masterDecodes.get()
        assertEquals(d0 + 1, d1, "one decode for the first encode, however many auto-grid rounds it took (grid ${a.autoGrid})")
        val b = Pictures.encodePicture(tx, bytes, "whole", 1, 1, bw, bh, 70, false, "ultra-bpsk", keep = true)
        println("BIGPIC grids: air-16qam ${a.autoGrid}, ultra-bpsk ${b.autoGrid}")
        assertEquals(d1, Pictures.masterDecodes.get(), "a modem change with another object limit decodes nothing")
        // the crop editor's view comes from the same master, turn and mirror included
        val e = PicEdit().turned().mirroredH()
        assertTrue(Pictures.editorView(bytes, e, keep = true) != null)
        assertTrue(Pictures.editorView(bytes, e.turned(), keep = true) != null)
        assertEquals(d1, Pictures.masterDecodes.get(), "the crop editor decodes nothing either")
        // another picture replaces the master; the first is decoded again
        val other = jpeg(8000, 6000)
        Pictures.encodePicture(tx, other, "whole", 1, 1, 1920, 1080, 50, false, "air-16qam", keep = true)
        assertEquals(d1 + 1, Pictures.masterDecodes.get())
        Pictures.releaseMaster()
    }
}
