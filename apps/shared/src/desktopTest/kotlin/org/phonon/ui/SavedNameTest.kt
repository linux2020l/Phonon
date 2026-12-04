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

    /** The transmission's WAV samples (without the header). */
    private fun sound(modem: String, quality: Int): ByteArray {
        Pictures.encodePicture(tx, File("../../samples/test_card.png").readBytes(), "whole", 1, 1, 192, 144, quality, false, modem)
        tx.build(BuildOptions(modem))
        val f = File.createTempFile("name", ".wav")
        try {
            tx.signalSave(f.path, "left", 0.8, false)
            header = f.readBytes().copyOf(44)
            return f.readBytes().drop(44).toByteArray()
        } finally { f.delete() }
    }
    private var header = ByteArray(0)

    @Test
    fun eachPictureIsSavedUnderItsOwnModem() {
        val data = sound("air-16qam", 40) + ByteArray(48000 * 4 * 2) + sound("air-qpsk", 60) + ByteArray(48000 * 4 * 2)
        val sizes = ByteBuffer.wrap(header).order(ByteOrder.LITTLE_ENDIAN)
        sizes.putInt(4, data.size + 36); sizes.putInt(40, data.size)
        val wav = header + data
        val hook = UiHooks.openStream
        val before = RxModel.receivedDir.list()?.toSet() ?: emptySet()
        try {
            UiHooks.openStream = { _, cb -> cb(wav.inputStream(), "two.wav", wav.size.toLong()) }
            RxModel.openRecording()
            fun new() = (RxModel.receivedDir.list()?.toSet() ?: emptySet()) - before
            val until = System.currentTimeMillis() + 60_000
            while (new().size < 2 && System.currentTimeMillis() < until) Thread.sleep(50)
            assertEquals(listOf("air-16qam", "air-qpsk"), new().map { it.split("_")[3] }.sorted())
        } finally { UiHooks.openStream = hook }
    }
}
