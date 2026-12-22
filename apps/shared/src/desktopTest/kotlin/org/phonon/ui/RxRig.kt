package org.phonon.ui

import org.phonon.app.BuildOptions
import org.phonon.app.CoreStation
import org.phonon.app.CoreTransmitter
import org.phonon.app.Pictures
import org.phonon.app.WavFileWriter
import java.io.File
import java.util.Locale
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.assertTrue

/**
 * What the tests of the receive model share: transmissions as 48 kHz mono 16-bit sound, a
 * folder of the test's own (under the tests' home, never the user's), a recording decoded
 * through [RxModel] and waited for. No sound device is opened.
 */
abstract class RxRig {
    protected val tx = CoreTransmitter()
    protected lateinit var home: File
    protected val received get() = File(home, "received")

    @BeforeTest
    fun ownFolders() {
        home = File(System.getProperty("user.home"), "rig/${javaClass.simpleName}").apply { deleteRecursively(); mkdirs() }
        CoreStation.setHome(File(home, "keys").path)
        SettingsStore.update { Settings(receivedFolder = received.path, wavFolder = File(home, "wav").path) }
        RxModel.saved.clear()
    }

    @AfterTest
    fun away() {
        home.deleteRecursively()
    }

    protected fun sent(modem: String, sign: Boolean = false): ByteArray {
        tx.build(BuildOptions(modem, sign = sign))
        val s = tx.signalPcm16("both", 0.5, false)
        val m = ByteArray(s.size / 2)
        for (i in 0 until s.size / 4) { m[2 * i] = s[4 * i]; m[2 * i + 1] = s[4 * i + 1] }
        return m
    }

    protected fun file(name: String, data: ByteArray, sign: Boolean = false): ByteArray {
        tx.encodeFile(data, name, false, "air-16qam")
        return sent("air-16qam", sign)
    }

    protected fun text(t: String): ByteArray {
        tx.encodeFile(t.toByteArray(), "message.txt", true, "air-16qam")
        return sent("air-16qam")
    }

    protected fun picture(w: Int = 160, h: Int = 120): ByteArray {
        val card = File("../../samples/test_card.png").readBytes()      // (the tests run in apps/shared)
        Pictures.encodePicture(tx, card, "whole", 1, 1, w, h, 40, false, "air-16qam")
        return sent("air-16qam")
    }

    protected fun quiet(s: Double) = ByteArray((s * 48000).toInt() * 2)

    /** [pcm] with a second of quiet around it, as a recording. */
    protected fun recording(name: String, pcm: ByteArray): File =
        File(home, name).also { f -> WavFileWriter(f).run { write(quiet(1.0) + pcm + quiet(2.0)); close() } }

    protected fun until(what: String, ms: Long = 30_000, f: () -> Boolean) {
        val t = System.nanoTime()
        while (!f()) {
            assertTrue((System.nanoTime() - t) / 1e6 < ms, "$what: not in %.0f s (\"%s\")".format(Locale.US, ms / 1e3, RxModel.statusLine))
            Thread.sleep(20)
        }
    }

    protected fun decode(f: File) {
        RxModel.statusLine = ""
        RxModel.decodeRecording(f)
        until("decode ${f.name}") { RxModel.statusLine == tr("Recording decoded") }
        Thread.sleep(150)       // (the last changes are applied with the next batch, 50 ms)
    }

    /** The files in the received folder (not .meta, not a half-written one). */
    protected fun saved() = received.listFiles().orEmpty().filter { it.isFile }.map { it.name }.sorted()
}
