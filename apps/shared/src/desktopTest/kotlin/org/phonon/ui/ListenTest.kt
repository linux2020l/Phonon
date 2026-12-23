package org.phonon.ui

import org.phonon.app.RxAudioQueue
import java.io.File
import java.io.RandomAccessFile
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** Listening, with a sound of the test's own in the microphone's place (audit a4-2, a4-3, S8). */
class ListenTest : RxRig() {
    /** Audit a4-8: an error in one piece of an opened recording ended its decoding there. */
    @Test
    fun anErrorInOnePieceDoesNotEndTheRecording() {
        val size = 40 * 65536 + 7
        fun run(bad: (Int) -> Boolean): Pair<Result<String?>, Int> {
            var i = 0
            var fed = 0
            val r = runCatching {
                RxModel.feedAll(java.io.ByteArrayInputStream(ByteArray(size)), { b -> if (bad(i++)) error("core panic") else fed += b.size }, { true }) {}
            }
            return r to fed
        }
        assertEquals(Result.success(null) to size, run { false })
        assertEquals(Result.success("core panic") to size - 2 * 65536, run { it == 3 || it == 9 })
        // not a WAV file (its first piece says so), or nothing but errors: ended, and said
        assertEquals(0, run { true }.also { assertTrue(it.first.isFailure) }.second)
        assertEquals(65536, run { it > 0 }.also { assertTrue(it.first.isFailure) }.second)
    }

    @AfterTest
    fun quietAgain() {
        if (RxModel.listening) stopListening()
        RxModel.wavMaxBytes = 2_000_000_000L
        RxModel.queue = RxAudioQueue({ File(home, "tmp") })
    }

    private fun listen(pcm: ByteArray): Sound {
        val s = Sound(pcm)
        RxModel.recorder = s
        RxModel.listen()
        assertTrue(RxModel.listening)
        return s
    }

    /** Audit S2: a call takes the microphone: Android gives silence and no error, and the screen said only
     *  "Listening…". Said while it lasts; listening goes on, and what comes after it is received. */
    @Test
    fun aMicrophoneTakenByACallIsSaid() {
        val words = tr("the microphone is silent: a call or another app uses it")
        val s = listen(quiet(1.0))
        until("listening") { "test sound" in RxModel.statusLine }
        assertTrue(words !in RxModel.statusLine, RxModel.statusLine)
        s.silenced = true
        until("said") { words in RxModel.statusLine && RxModel.statusLine.startsWith("Listening…") }
        s.silenced = false
        until("over") { words !in RxModel.statusLine }
        assertTrue(RxModel.listening && "test sound" in RxModel.statusLine, RxModel.statusLine)
        s.silenced = true
        until("said again") { words in RxModel.statusLine }
        stopListening()
        listen(quiet(1.0))                                 // (a new listening does not begin with it)
        assertTrue(words !in RxModel.statusLine, RxModel.statusLine)
    }

    private fun wavs() = File(home, "wav").listFiles().orEmpty().map { it.name }.sorted()

    /** "Decode" used to put the file's receiver where the microphone's sound went: both lost. */
    @Test
    fun decodingARecordingIsRefusedWhileListening() {
        val file = recording("file.wav", text("from the file"))
        listen(quiet(1.0) + text("from the microphone"))
        RxModel.decodeRecording(file)
        assertEquals(tr("Listening: stop it first, then decode the recording"), StorageModel.note)
        assertTrue(StorageModel.noteBad)
        until("the microphone's message") { RxModel.file?.message == "from the microphone" }
        assertTrue(RxModel.listening)
        stopListening()
        decode(file)
        assertEquals("from the file", RxModel.file?.message)
    }

    /** Listen pressed while a recording still decodes: only the listening is shown from then on. */
    @Test
    fun listeningTakesOverFromARecording() {
        val file = recording("file.wav", text("from the file") + quiet(60.0) + text("the end of the file"))
        RxModel.decodeRecording(file)
        Thread.sleep(60)
        val s = listen(quiet(1.0) + text("from the microphone") + quiet(2.0))
        until("the microphone's message") { RxModel.file?.message == "from the microphone" }
        until("all given") { s.given }
        Thread.sleep(1500)      // (the file's thread would have gone on by now)
        assertEquals("from the microphone", RxModel.file?.message)
        assertTrue(RxModel.statusLine.startsWith("Listening…"), RxModel.statusLine)
        assertEquals(1, saved().count { it.endsWith("message.txt") }, "${saved()}")
    }

    @Test
    fun aRecordingThatCannotBeMadeIsSaidAtOnce() {
        File(home, "wav").writeText("a file, not a folder")
        SettingsStore.update { it.copy(saveAudio = true) }
        listen(quiet(1.0))
        until("said") { "audio not saved: " in RxModel.statusLine && RxModel.statusLine.startsWith("Listening…") }
        stopListening()
        assertTrue("audio not saved: " in RxModel.statusLine && "audio saved" !in RxModel.statusLine, RxModel.statusLine)
    }

    /** The disk fails in the middle: said, and listening goes on. (Windows: a range of the file
     *  locked by another handle makes a write to it fail, as a full disk does.) */
    @Test
    fun aRecordingThatStopsIsSaid() {
        if (!System.getProperty("os.name").startsWith("Windows")) return
        SettingsStore.update { it.copy(saveAudio = true) }
        listen(quiet(1.0))
        until("a recording") { wavs().isNotEmpty() }
        RandomAccessFile(File(home, "wav/${wavs()[0]}"), "rw").use { f ->
            f.channel.lock(0, Long.MAX_VALUE, false).use {
                until("said") { "audio not saved: " in RxModel.statusLine }
            }
        }
        assertTrue(RxModel.listening && RxModel.statusLine.startsWith("Listening…"), RxModel.statusLine)
        stopListening()
        assertTrue("audio not saved: " in RxModel.statusLine, RxModel.statusLine)
    }

    /** A long listening goes on in a new file (2 GB; here 3 s), nothing lost between them. */
    @Test
    fun aLongRecordingGoesOnInANewFile() {
        SettingsStore.update { it.copy(saveAudio = true) }
        RxModel.wavMaxBytes = 3 * 96_000L
        val pcm = quiet(8.0)
        val s = listen(pcm)
        until("all given") { s.given }
        stopListening()
        val names = wavs()
        assertTrue(names.size >= 3 && names.all { StorageModel.isLive(it) }, "$names")
        assertTrue(names.all { it in RxModel.statusLine }, RxModel.statusLine)
        val sizes = names.map { File(home, "wav/$it").length() - 44 }
        assertTrue(sizes.all { it <= RxModel.wavMaxBytes } && sizes.sum() >= pcm.size, "$sizes")
    }

    /** The oldest recordings go over the limit, and it is said. */
    @Test
    fun theLimitSaysWhatItDeleted() {
        File(home, "wav").mkdirs()
        for ((i, n) in listOf("live_20261201_100000.wav", "live_20261201_110000.wav", "signal.wav").withIndex()) File(home, "wav/$n").let { f ->
            RandomAccessFile(f, "rw").use { it.setLength(700_000_000L) }        // (sparse: no real disk used)
            f.setLastModified(System.currentTimeMillis() - (10 - i) * 3_600_000L)
        }
        SettingsStore.update { it.copy(saveAudio = true, keepRecordingsGb = 1) }
        listen(quiet(1.0))
        until("said") { trf("%d old recordings deleted (over %d GB)", 1, 1) in RxModel.statusLine }
        assertTrue("signal.wav" in wavs() && "live_20261201_110000.wav" in wavs() && "live_20261201_100000.wav" !in wavs(), "${wavs()}")
        stopListening()
        assertTrue(trf("%d old recordings deleted (over %d GB)", 1, 1) in RxModel.statusLine, RxModel.statusLine)
    }

    /** The waiting sound has nowhere to go: listening ends and says why (it said "Listening" for ever). */
    @Test
    fun aFullDiskEndsTheListening() {
        val inTheWay = File(home, "tmp").apply { writeText("a file, not a folder") }
        RxModel.queue = RxAudioQueue({ inTheWay }, ramLimit = 4000)
        listen(quiet(1.0))
        until("the end") { !RxModel.listening }
        assertTrue("the waiting sound could not be kept: " in RxModel.statusLine, RxModel.statusLine)
    }
}
