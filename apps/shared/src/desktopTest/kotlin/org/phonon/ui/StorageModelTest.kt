package org.phonon.ui

import org.phonon.app.WavFileWriter
import java.io.File
import java.nio.file.Files
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** The Storage tab's data: what the folders hold, how it is told apart, filtered, sorted, removed. */
class StorageModelTest {
    private lateinit var dir: File

    @BeforeTest fun make() { dir = Files.createTempDirectory("phonon-storage").toFile() }
    @AfterTest fun clean() { dir.deleteRecursively() }

    private fun file(name: String, bytes: Int, ageSeconds: Long = 0): File =
        File(dir, name).apply { writeBytes(ByteArray(bytes) { 1 }); setLastModified(1_700_000_000_000L - ageSeconds * 1000) }

    @Test
    fun hiddenFilesAndTheMetaFolderAreNotListed() {
        file("a.webp", 10); file(".tmp_half", 5); file("note.txt", 3)
        StorageModel.writeMeta(dir, "a.webp", ItemMeta(kind = "picture"))
        File(dir, "sub").mkdirs()
        assertEquals(setOf("a.webp", "note.txt"), StorageModel.scanReceived(dir).map { it.name }.toSet())
    }

    @Test
    fun kindComesFromTheMetaThenFromTheName() {
        file("p.png", 4); file("v.opus", 4); file("m.txt", 4); file("f.zip", 4); file("odd.bin", 4)
        StorageModel.writeMeta(dir, "odd.bin", ItemMeta(kind = "picture"))   // the meta wins over ".bin"
        StorageModel.writeMeta(dir, "m.txt", ItemMeta(kind = "file"))        // ... and over ".txt"
        val k = StorageModel.scanReceived(dir).associate { it.name to it.kind }
        assertEquals(StorageModel.Kind.Picture, k["p.png"])
        assertEquals(StorageModel.Kind.Voice, k["v.opus"])
        assertEquals(StorageModel.Kind.File, k["m.txt"])
        assertEquals(StorageModel.Kind.File, k["f.zip"])
        assertEquals(StorageModel.Kind.Picture, k["odd.bin"])
        assertEquals(StorageModel.Kind.Message, StorageModel.kindOf("x.TXT", null))
    }

    @Test
    fun aPartialPictureIsToldByNameAndByMetaWithItsPercent() {
        file("pic_partial_1.webp", 4); file("pic.webp", 4); file("other.webp", 4)
        StorageModel.writeMeta(dir, "other.webp", ItemMeta(kind = "picture", complete = false, parts = 3, n = 12))
        StorageModel.writeMeta(dir, "pic.webp", ItemMeta(kind = "picture", complete = true))
        val by = StorageModel.scanReceived(dir).associateBy { it.name }
        assertFalse(by["pic_partial_1.webp"]!!.complete)
        assertNull(by["pic_partial_1.webp"]!!.percent, "no meta: no percent")
        assertTrue(by["pic.webp"]!!.complete)
        assertFalse(by["other.webp"]!!.complete)
        assertEquals(25, by["other.webp"]!!.percent)
    }

    @Test
    fun filterAndTheThreeSorts() {
        file("old_big.png", 300, ageSeconds = 300); file("mid.txt", 20, ageSeconds = 200); file("new_small.png", 5, ageSeconds = 100)
        val all = StorageModel.scanReceived(dir)
        assertEquals(listOf("new_small.png", "mid.txt", "old_big.png"), StorageModel.shown(all, null, StorageModel.Sort.Newest).map { it.name })
        assertEquals(listOf("old_big.png", "mid.txt", "new_small.png"), StorageModel.shown(all, null, StorageModel.Sort.Oldest).map { it.name })
        assertEquals(listOf("old_big.png", "mid.txt", "new_small.png"), StorageModel.shown(all, null, StorageModel.Sort.Largest).map { it.name })
        assertEquals(listOf("new_small.png", "old_big.png"), StorageModel.shown(all, StorageModel.Kind.Picture, StorageModel.Sort.Newest).map { it.name })
        assertEquals(listOf("old_big.png", "new_small.png"), StorageModel.shown(all, StorageModel.Kind.Picture, StorageModel.Sort.Largest).map { it.name })
        assertTrue(StorageModel.shown(all, StorageModel.Kind.Voice, StorageModel.Sort.Newest).isEmpty())
    }

    @Test
    fun deleteRemovesTheFileAndItsMeta() {
        val f = file("gone.png", 8)
        StorageModel.writeMeta(dir, "gone.png", ItemMeta(kind = "picture"))
        assertTrue(StorageModel.metaFile(dir, "gone.png").isFile)
        assertTrue(StorageModel.delete(f))
        assertFalse(f.exists()); assertFalse(StorageModel.metaFile(dir, "gone.png").exists())
        assertTrue(StorageModel.delete(f), "already gone: nothing to do, not a failure")
    }

    @Test
    fun metaRoundTripsAndABrokenOneIsIgnored() {
        file("s.txt", 3); file("b.txt", 3)
        val m = ItemMeta(kind = "message", complete = true, line = "air-16qam, LDPC 2/3", snrDb = 12.5, signer = "UT1ABC", signature = "trusted")
        StorageModel.writeMeta(dir, "s.txt", m)
        StorageModel.metaFile(dir, "b.txt").apply { parentFile.mkdirs(); writeText("{not json") }
        val by = StorageModel.scanReceived(dir).associateBy { it.name }
        assertEquals(m, by["s.txt"]!!.meta)
        assertNull(by["b.txt"]!!.meta, "a broken .meta only loses the details")
        assertEquals(StorageModel.Kind.Message, by["b.txt"]!!.kind)
    }

    @Test
    fun wavLengthFromTheHeader() {
        val f = File(dir, "a.wav")
        val w = WavFileWriter(f)
        w.write(ByteArray(48_000 * 2 * 3 / 2))              // 1.5 s of 16-bit mono at 48 kHz
        w.close()
        val s = assertNotNull(StorageModel.wavSeconds(f))
        assertEquals(1.5, s, 0.01)
        // a recording still being written: the data size says 0 -> the bytes the file holds
        val live = File(dir, "live.wav")
        live.writeBytes(f.readBytes().also { for (i in 40..43) it[i] = 0 })
        assertEquals(1.5, assertNotNull(StorageModel.wavSeconds(live)), 0.01)
        val ff = File(dir, "ff.wav")
        ff.writeBytes(f.readBytes().also { for (i in 40..43) it[i] = 0xFF.toByte() })
        assertEquals(1.5, assertNotNull(StorageModel.wavSeconds(ff)), 0.01)
        val notWav = file("x.wav", 100)
        assertNull(StorageModel.wavSeconds(notWav))
        assertNull(StorageModel.wavSeconds(File(dir, "missing.wav")))
        // the recordings list keeps only .wav files, with the length
        file("other.txt", 3)
        val r = StorageModel.scanRecordings(dir).associateBy { it.file.name }
        assertEquals(setOf("a.wav", "live.wav", "ff.wav", "x.wav"), r.keys)
        assertEquals(1.5, r["a.wav"]!!.seconds!!, 0.01)
        assertNull(r["x.wav"]!!.seconds)
    }

    @Test
    fun sizeAndDurationTexts() {
        assertEquals("120 B", StorageModel.size(120))
        assertEquals("830 kB", StorageModel.size(830_400))
        assertEquals("2.4 MB", StorageModel.size(2_400_000))
        assertEquals("0:00", StorageModel.duration(0.4))
        assertEquals("3:07", StorageModel.duration(187.0))
        assertEquals("1:02:40", StorageModel.duration(3760.0))
    }

    // --- step b: To send (the outbox) ---

    @Test
    fun outboxScanListsByExtensionWithoutMeta() {
        file("a.jpg", 10); file("n.txt", 3); file("z.zip", 7); file(".hidden", 2)
        val k = StorageModel.scanOutbox(dir).associate { it.name to it.kind }
        assertEquals(mapOf("a.jpg" to StorageModel.Kind.Picture, "n.txt" to StorageModel.Kind.Message, "z.zip" to StorageModel.Kind.File), k)
        assertTrue(StorageModel.scanOutbox(File(dir, "missing")).isEmpty(), "no folder yet: an empty list")
    }

    @Test
    fun keepNeverOverwritesAndNamesTheCopyWithASuffix() {
        val box = File(dir, "outbox")
        assertEquals("pic.png", StorageModel.keep("pic.png", byteArrayOf(1), box))
        assertEquals("pic (1).png", StorageModel.keep("pic.png", byteArrayOf(2), box))
        assertEquals("pic (2).png", StorageModel.keep("pic.png", byteArrayOf(3), box))
        assertEquals("noext", StorageModel.keep("noext", byteArrayOf(4), box))
        assertEquals("noext (1)", StorageModel.keep("noext", byteArrayOf(5), box))
        assertEquals(1, File(box, "pic.png").readBytes()[0].toInt(), "the first file is untouched")
        assertEquals(2, File(box, "pic (1).png").readBytes()[0].toInt())
        // a copy of a file likewise; the source stays
        val src = file("src.bin", 6)
        assertEquals("src.bin", StorageModel.copyToOutbox(src, box))
        assertEquals("src (1).bin", StorageModel.copyToOutbox(src, box))
        assertTrue(src.exists())
    }

    @Test
    fun unsafeNamesLoseTheirFolderPartAndForbiddenCharacters() {
        assertEquals("evil.txt", StorageModel.safeName("../../evil.txt"))
        assertEquals("evil.txt", StorageModel.safeName("C:\\x\\evil.txt"))
        assertEquals("a_b.txt", StorageModel.safeName("a:b.txt"))
        assertEquals("file", StorageModel.safeName("..."))
        // long names keep their extension and fit 200 bytes (Android: 255 with a date in front)
        assertEquals("ї".repeat(98) + ".pdf", StorageModel.safeName("ї".repeat(130) + ".pdf"))
        assertEquals("x".repeat(115) + ".jpeg", StorageModel.safeName("x".repeat(300) + ".jpeg"))
        assertEquals("\uD83D\uDE00".repeat(50), StorageModel.safeName("\uD83D\uDE00".repeat(80)))
        assertEquals("ї".repeat(98) + ".pdf", StorageModel.safeName("ї".repeat(98) + ".pdf"))
    }

    @Test
    fun keptNamesComeFromTheContent() {
        assertEquals("Hello_world_73.txt", TxModel.textName("Hello, world! 73"))
        assertTrue(TxModel.textName("!!! ???").startsWith("message_"))
        val png = byteArrayOf(0x89.toByte(), 'P'.code.toByte(), 'N'.code.toByte(), 'G'.code.toByte())
        assertEquals("photo.png", TxModel.pictureName("photo", png))
        assertEquals("photo.jpeg", TxModel.pictureName("photo.jpeg", png), "its own picture extension stays")
        assertEquals("shot.jpg", TxModel.pictureName("shot", byteArrayOf(0xFF.toByte(), 0xD8.toByte(), 0xFF.toByte(), 0)))
    }
}

/** The recordings' size limit: which files go, oldest first, never the open or a fresh one. */
class RecordingsLimitTest {
    private val now = 1_700_000_000_000L
    private fun rec(name: String, bytes: Long, agoMin: Long) = StorageModel.Recording(File(name), now - agoMin * 60_000, bytes, null)

    @Test
    fun oldestGoFirstUntilItFits() {
        val files = listOf(rec("new.wav", 100, 10), rec("old.wav", 100, 300), rec("mid.wav", 100, 100))
        assertEquals(listOf("old.wav"), StorageModel.overLimit(files, 250, null, now).map { it.name })
        assertEquals(listOf("old.wav", "mid.wav"), StorageModel.overLimit(files, 150, null, now).map { it.name })
        assertTrue(StorageModel.overLimit(files, 300, null, now).isEmpty(), "exactly the limit fits")
    }

    @Test
    fun theOpenFileAndTheFreshOnesStayAndZeroMeansNoLimit() {
        val files = listOf(rec("now.wav", 100, 0), rec("old_open.wav", 100, 300), rec("old.wav", 100, 200))
        // the open one is the oldest, yet kept; the fresh one (under a minute) is kept too
        assertEquals(listOf("old.wav"), StorageModel.overLimit(files, 10, File("old_open.wav"), now).map { it.name })
        assertTrue(StorageModel.overLimit(files, 0, null, now).isEmpty(), "0 = no limit")
        assertTrue(StorageModel.overLimit(files, -1, null, now).isEmpty())
    }

    @Test
    fun trimDeletesOnDiskOnlyItsOwnRecordingsAndOnTheWorker() {
        val dir = Files.createTempDirectory("phonon-trim").toFile()
        try {
            val now0 = System.currentTimeMillis()
            // 1 GB limit: three sparse 0.6 GB files (no real disk used), the oldest two must go
            fun big(name: String, ageMin: Long) = File(dir, name).apply {
                java.io.RandomAccessFile(this, "rw").use { it.setLength(600_000_000L) }; setLastModified(now0 - ageMin * 60_000)
            }
            val a = big("live_20261201_100000.wav", 300); val b = big("live_20261201_110000_2.wav", 200)
            val c = big("live_20261201_120000.wav", 100)
            // older than all of them, and the user's own: a "Save WAV", a recording given a name, a copy, a song
            val others = listOf("signal.wav", "live_20261130_090000 (Oksana).wav", "live_from_the_park.wav", "live_20261130_090000 (1).wav", "song.WAV")
                .map { big(it, 999) } + File(dir, "notes.txt").apply { writeText("x"); setLastModified(now0 - 999 * 60_000) }
            val gone = StorageModel.trimNow(dir, 1, c, now0)
            // 1.8 GB: a goes (1.2 GB left, still over), then b (0.6 GB); c is the open one, kept
            assertEquals(listOf(a.name, b.name), gone.map { it.name })
            assertFalse(a.exists()); assertFalse(b.exists())
            assertTrue(c.exists(), "the open one stays"); assertTrue(others.all { it.exists() }, "only the app's own recordings")
            assertEquals(0, StorageModel.trimNow(dir, 0, c, now0).size, "0 = no limit")
            // the worker does the same off this thread
            val d = big("live_20261201_080000.wav", 400)
            var told = 0
            StorageModel.trimRecordings(dir, 1, c) { told = it }
            val end = System.currentTimeMillis() + 10_000
            while (told == 0 && System.currentTimeMillis() < end) Thread.sleep(20)
            assertFalse(d.exists()); assertEquals(1, told)
            assertTrue(c.exists())
        } finally { dir.deleteRecursively() }
    }

    @Test
    fun theLimitChoiceIsSavedInTheSettings() {
        try {
            assertEquals(0, Settings().keepRecordingsGb, "no limit by default (the author, 2026-12-23)")
            // (every settings file saved since 2026-12-20 holds the old default: it does not count as a choice)
            val old = File(System.getProperty("user.home"), "old_settings.json").apply { writeText("{\"recordingsLimitGb\": 5}") }
            assertEquals(0, SettingsStore.read(old).keepRecordingsGb)
            SettingsStore.update { it.copy(keepRecordingsGb = 20) }
            assertEquals(20, SettingsStore.current.keepRecordingsGb)
            val json = kotlinx.serialization.json.Json { ignoreUnknownKeys = true; encodeDefaults = true }
            val back = json.decodeFromString(Settings.serializer(), json.encodeToString(Settings.serializer(), SettingsStore.current))
            assertEquals(20, back.keepRecordingsGb)
        } finally { SettingsStore.update { Settings() } }
    }

    /** Storage shows the modem and the code only (the author, 2026-12-21); SSTV as it was. */
    @Test
    fun theReceiverLineIsCutToModemAndCode() {
        assertEquals("air-16qam · LDPC 2/3", StorageModel.shortLine(
            "air-16qam, LDPC 2/3, depth 4; 3 preambles, 3 headers, codewords 120/120, offset +0.12 Hz"))
        assertEquals("fsk16 · LDPC 1/2", StorageModel.shortLine("fsk16, LDPC 1/2, depth 1"))
        assertEquals("air-qpsk", StorageModel.shortLine("air-qpsk, none, depth 1; 1 preambles"))
        assertEquals("SSTV Robot 36", StorageModel.shortLine("SSTV Robot 36"))
        assertEquals("", StorageModel.shortLine(""))
        assertEquals("1920×1080", StorageModel.dims(1920 to 1080))
    }

    /** A card's name: the kind for the receiver's own names, a file's real name without the date. */
    @Test fun cardTitles() {
        val d = "2026-12-21_22-06-30_"
        fun t(name: String, k: StorageModel.Kind) = StorageModel.title(name, k)
        assertEquals("Picture", t(d + "1920x1080_narrow-16qam_partial_1of2.png", StorageModel.Kind.Picture))
        assertEquals("Picture", t(d + "640x480_ultra-16qam_complete (1).webp", StorageModel.Kind.Picture))
        assertEquals("Picture", t(d + "sstv-robot36.png", StorageModel.Kind.Picture))
        assertEquals("Message", t(d + "message.txt", StorageModel.Kind.Message))
        assertEquals("Voice", t(d + "voice_20261221_220000.opus", StorageModel.Kind.Voice))
        assertEquals("report.pdf", t(d + "report.pdf", StorageModel.Kind.File), "a file's name came over the air")
        assertEquals("cat.png", t(d + "cat.png", StorageModel.Kind.Picture), "not the receiver's own name")
        assertEquals("my photo.png", t("my photo.png", StorageModel.Kind.Picture), "the user's own file")
    }

    /** The name a file goes on air with: nothing of it but a real extension, unless allowed. */
    @Test fun airNames() {
        assertFalse(Settings().sendFileNames, "off by default")
        fun off(n: String) = TxModel.airName(n, false)
        assertEquals("my report.pdf", TxModel.airName("my report.pdf", true))
        assertEquals("file.pdf", off("my report.PDF"))
        assertEquals("file.gz", off("backup.tar.gz"))
        assertEquals("file.7z", off("a.7z"))
        assertEquals("file.kicad_pcb", off("radio.kicad_pcb"))
        assertEquals("file", off("README"))
        assertEquals("file", off(""))
        assertEquals("file", off("report.Smith"), "a surname is not an extension")
        assertEquals("file", off("\u0437\u0432\u0456\u0442.\u041f\u0435\u0442\u0440"), "nor a Cyrillic one")
        assertEquals("file", off("report.2026"), "nor a year")
    }

    /** The switch changes what is encoded and built: the signal is made again, and only for a file. */
    @Test fun theNameSwitchMakesTheSignalAgain() {
        val (c, n, f) = Triple(TxModel.content, TxModel.fileName, TxModel.file)
        val saved = SettingsStore.current
        try {
            TxModel.file = byteArrayOf(1, 2, 3); TxModel.fileName = "my report.pdf"
            for (content in listOf("file", "text")) {
                TxModel.content = content
                SettingsStore.update { it.copy(sendFileNames = false) }
                val enc = TxModel.encodeKey(); val key = TxModel.key()
                if (content == "file") assertEquals("my report.pdf \u2192 file.pdf", TxModel.fileLabel())
                SettingsStore.update { it.copy(sendFileNames = true) }
                if (content == "file") assertEquals("my report.pdf", TxModel.fileLabel())
                assertEquals(content == "text", enc == TxModel.encodeKey(), content)
                assertEquals(content == "text", key == TxModel.key(), content)
            }
        } finally {
            SettingsStore.update { saved }
            TxModel.content = c; TxModel.fileName = n; TxModel.file = f
        }
    }
}
