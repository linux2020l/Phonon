package org.phonon.ui

import org.phonon.app.BuildOptions
import org.phonon.app.CoreTransmitter
import org.phonon.app.Pictures
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.test.Test
import kotlin.test.assertEquals

/**
 * Found live (2026-12-04, phone): several transmissions heard in one listening were all saved
 * under the FIRST one's modem. Two pictures by two modems, one after another in one recording.
 */
class SavedNameTest {
    private val tx = CoreTransmitter()

    /** The samples of a transmission made by [content] (without the WAV header). */
    private fun sound(modem: String, content: () -> Unit): ByteArray {
        content()
        tx.build(BuildOptions(modem))
        val f = File.createTempFile("name", ".wav")
        try {
            tx.signalSave(f.path, "left", 0.8, false)
            val b = f.readBytes()
            header = b.copyOf(44)
            return b.copyOfRange(44, b.size)
        } finally { f.delete() }
    }
    private fun picture(modem: String, quality: Int) = sound(modem) {
        Pictures.encodePicture(tx, File("../../samples/test_card.png").readBytes(), "whole", 1, 1, 192, 144, quality, false, modem)
    }
    private fun textFile() = sound("air-16qam") { tx.encodeFile(ByteArray(600) { (it * 7).toByte() }, "notes.bin", false, "air-16qam") }

    /** Plays the parts one after another as one recording into Receive, until [done]. */
    private fun hear(vararg parts: ByteArray, done: () -> Boolean) {
        val gap = ByteArray(48000 * 4 * 2)
        val data = parts.fold(ByteArray(0)) { all, p -> all + p + gap }
        val sizes = ByteBuffer.wrap(header).order(ByteOrder.LITTLE_ENDIAN)
        sizes.putInt(4, data.size + 36); sizes.putInt(40, data.size)
        val wav = header + data
        val hook = UiHooks.openStream
        try {
            UiHooks.openStream = { _, cb -> cb(wav.inputStream(), "two.wav", wav.size.toLong()) }
            // openRecording clears these only in its first batch: the last test's would end the wait
            RxModel.result = null; RxModel.file = null; RxModel.picture = null
            RxModel.openRecording()
            val until = System.currentTimeMillis() + 60_000
            while (!done() && System.currentTimeMillis() < until) Thread.sleep(50)
        } finally { UiHooks.openStream = hook }
    }
    private var header = ByteArray(0)

    @Test
    fun eachPictureIsSavedUnderItsOwnModem() {
        // (files only: in a folder just made, the first picture brings the service folder .meta with it; and not the
        // hidden ".NAME.part", which is renamed between two looks at the folder: Files.kt)
        fun files() = RxModel.receivedDir.listFiles().orEmpty().filter { it.isFile && !it.name.startsWith(".") }.map { it.name }.toSet()
        val before = files()
        fun new() = files() - before
        hear(picture("air-16qam", 40), picture("air-qpsk", 60)) { new().size >= 2 }
        assertEquals(listOf("air-16qam", "air-qpsk"), new().map { it.split("_")[3] }.sorted())
    }

    /** Also found live: a file came after a picture, and the old picture stayed under its name. */
    @Test
    fun aFileDoesNotShowThePictureBeforeIt() {
        val captions = mutableSetOf<String>()
        hear(picture("air-16qam", 45), textFile()) {
            captions += RxModel.caption
            RxModel.file?.complete == true && RxModel.result?.title?.startsWith("File") == true
        }
        Thread.sleep(300)
        // live run 43: "receiving · 1x0" under a file, its layout's numbers shown as a picture's size
        assertEquals(emptyList(), captions.filter { "1x0" in it })
        assertEquals("receiving", receivingCaption(""))
        assertEquals("receiving · 192x144", receivingCaption("192x144"))
        assertEquals("notes.bin", RxModel.file?.name)
        assertEquals(null, RxModel.picture)
    }

    /** ... and the other way round: the old file's card beside a new picture. */
    @Test
    fun aPictureDoesNotShowTheFileBeforeIt() {
        hear(textFile(), picture("air-16qam", 50)) { RxModel.result?.title?.startsWith("Picture") == true }
        Thread.sleep(300)
        assertEquals(null, RxModel.file)
        assertEquals(true, RxModel.picture != null)
    }
}
