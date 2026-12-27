package org.phonon.ui

import org.phonon.app.CoreKeys
import java.io.File
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

/** What was received is saved, or it is said that it was not and it is kept at hand (audit a4-4, R4-1, a5-10). */
class ReceivedSaveTest : RxRig() {
    /** What "Save file as…" gives: its name and bytes. */
    private fun savedAs(): Pair<String, ByteArray> {
        var got: Pair<String, ByteArray>? = null
        val before = UiHooks.saveFile
        UiHooks.saveFile = { name, _, bytes, done -> got = name to bytes; done("") }
        try {
            RxModel.saveFileAs()
            until("save file as") { got != null }
        } finally { UiHooks.saveFile = before }
        return got!!
    }

    /** The received folder cannot be made (a stick pulled out; here a file stands in its place). */
    @Test
    fun aFileNotSavedIsSaidAndSavedLater() {
        val data = ByteArray(1500) { (it * 7).toByte() }
        received.writeText("a file, not a folder")
        // (twice: the same file heard again must not hide that it is not saved)
        decode(recording("in.wav", file("report.bin", data) + quiet(2.0) + sent("air-16qam")))
        val r = assertNotNull(RxModel.result)
        assertTrue(r.ok && r.bad.startsWith("Not saved: "), r.toString())
        assertTrue(r.lines.none { it.startsWith("Saved") } && RxModel.saved.isEmpty(), r.toString())
        assertTrue(!RxModel.file?.saveError.isNullOrEmpty())
        val (name, bytes) = savedAs()
        assertEquals("report.bin", name)
        assertContentEquals(data, bytes)
        // another folder chosen in Settings (or the space is there again)
        assertTrue(received.delete())
        RxModel.saveAgain()
        until("saved again") { RxModel.result?.bad == "" }
        assertEquals(1, saved().size)
        assertTrue(saved()[0].endsWith("_report.bin"), "${saved()}")
        assertContentEquals(data, File(received, saved()[0]).readBytes())
        assertEquals(saved(), RxModel.saved.map { it.name })
        assertEquals(null, RxModel.file?.saveError)
    }

    /** Audit a2-1: a "voice message" named as a script had a Play button, which opened it. */
    @Test
    fun onlyAVoiceMessageCanBePlayed() {
        val played = mutableListOf<String>()
        val before = UiHooks.playAudio
        UiHooks.playAudio = { played += it }
        try {
            for ((name, can) in listOf("voice_1.opus" to true, "note.OGG" to true, "voice_2.vbs" to false, "x.opus.js" to false, "opus" to false)) {
                tx.encodeFile(ByteArray(300) { it.toByte() }, name, false, "air-16qam", isVoice = true)
                decode(recording("in.wav", sent("air-16qam")))
                assertTrue(RxModel.file?.voice == true && RxModel.saved[0].name.endsWith("_$name"), "$name: ${RxModel.saved.toList()}")
                assertEquals(can, RxModel.voicePath != null, name)
                assertEquals(can, StorageModel.canPlay(RxModel.saved[0].name), name)
            }
            assertTrue(played.isEmpty())
        } finally { UiHooks.playAudio = before }
    }

    @Test
    fun aPictureNotSavedIsSaidAndSavedLater() {
        received.writeText("a file, not a folder")
        decode(recording("in.wav", picture()))
        val r = assertNotNull(RxModel.result)
        assertTrue(r.ok && r.bad.startsWith("Not saved: ") && RxModel.saved.isEmpty(), r.toString())
        RxModel.saveAgain()             // (nothing changed: still said)
        Thread.sleep(300)
        assertTrue(RxModel.result!!.bad.startsWith("Not saved: "))
        assertTrue(received.delete())
        RxModel.saveAgain()
        until("saved again") { RxModel.result?.bad == "" }
        assertTrue(saved().single().contains("_160x120_air-16qam_complete."), "${saved()}")
        assertEquals("picture", StorageModel.scanReceived(received).single().meta?.kind)
    }

    /** A transmission cut off: the card is not green and the file's name says "partial" (audit a5-8). */
    @Test
    fun anIncompletePictureIsNotShownAsComplete() {
        val s = picture(320, 240, parts = 2, depth = 24)
        decode(recording("cut.wav", s.copyOf(s.size * 6 / 10 / 2 * 2)))
        val r = assertNotNull(RxModel.result)
        assertTrue(!r.ok, r.toString())
        assertTrue(Regex(".*_320x240_air-16qam_partial_[1-3]of4\\..*").matches(saved().single()), "${saved()}")
        assertEquals(false, RxModel.saved.single().ok)
        decode(recording("whole.wav", s))
        assertTrue(RxModel.result!!.ok && saved().any { "_complete." in it }, "${RxModel.result} ${saved()}")
    }

    /** Audit S13: a beacon heard badly saved a copy of the same partial picture each round. */
    @Test
    fun theSamePartialPictureIsSavedOnce() {
        val s = picture(320, 240, parts = 2, depth = 24)
        fun part(share: Int) = recording("part$share.wav", s.copyOf(s.size * share / 100 / 2 * 2))
        repeat(3) { i ->
            decode(part(45))
            val name = saved().single()
            assertTrue("_partial_" in name, name)
            assertEquals(listOf(name), RxModel.saved.map { it.name })
            assertTrue(RxModel.result!!.lines.contains(trf(if (i == 0) "Saved: %s" else "The same as already saved: %s", name)), "${RxModel.result}")
        }
        decode(part(75))                                   // more of it: a new file, the first one stays
        assertEquals(2, saved().size, "${saved()}")
        assertTrue(received.listFiles()!!.all { it.isDirectory || it.delete() })
        decode(part(75))                                   // deleted by the user: saved again
        assertEquals(1, saved().size, "${saved()}")
    }

    /** Two files of one name: both kept, each with its own bytes. */
    @Test
    fun aFileNeverReplacesAnother() {
        for (i in 1..2) decode(recording("in$i.wav", file("a.bin", ByteArray(300) { (it * i).toByte() })))
        assertEquals(2, saved().size, "${saved()}")
        assertEquals(setOf(1, 2), saved().map { File(received, it).readBytes()[1].toInt() }.toSet())
        assertTrue(RxModel.result!!.bad.isEmpty() && RxModel.result!!.ok)
    }

    /** "Trust this key" used to lose the saved file's place: its Save button said "Nothing to save yet". */
    @Test
    fun trustingTheSignerKeepsTheFile() {
        CoreKeys.make("N0CALL")
        decode(recording("in.wav", file("a.bin", ByteArray(300) { it.toByte() }, sign = true)))
        val sig = assertNotNull(RxModel.file?.signature)
        assertEquals("unknown", sig.status)
        val before = saved()
        RxModel.trustSigner(sig.line)
        until("trusted") { RxModel.file?.signature?.status == "trusted" }
        Thread.sleep(150)
        assertTrue(File(assertNotNull(RxModel.savedFile)).isFile)
        assertEquals(before, saved())
        assertEquals(1, RxModel.saved.size)
        assertEquals("a.bin", savedAs().first)
    }
}
