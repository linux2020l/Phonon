package org.phonon.ui

import org.phonon.app.appDataDir
import java.io.File
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/** settings.json (audit a4-6, a5-8). One test: the store loads once in a process. */
class SettingsFileTest {
    @Test
    fun savedSettingsAreReadAndABrokenFileIsKept() {
        val file = File(appDataDir(), "settings.json")
        file.writeText("""{"language": "uk", "idleStopH": 8, "notAFieldAnyMore": 1}""")
        // a change before anything was read must not write the defaults over the file
        SettingsStore.update { it.copy(level = 0.5f) }
        val s = SettingsStore.current
        assertEquals(listOf("uk", 8, 0.5f), listOf(s.language, s.idleStopH, s.level))
        assertEquals(s, SettingsStore.read(file))
        assertFalse(SettingsStore.damaged)
        assertEquals(emptyList(), file.parentFile.list()!!.filter { it.endsWith(".part") })

        // cut short, empty, zeros (what a power loss leaves): the defaults, said, the old file kept
        val whole = file.readBytes()
        val dir = File(System.getProperty("user.home"), "bad").apply { mkdirs() }
        for (bad in listOf(whole.copyOf(whole.size / 2), ByteArray(0), ByteArray(whole.size))) {
            SettingsStore.damaged = false
            val f = File(dir, "settings.json").apply { writeBytes(bad) }
            assertEquals(Settings(), SettingsStore.read(f))
            assertTrue(SettingsStore.damaged)
            assertContentEquals(bad, File(dir, "settings.bad.json").readBytes())
        }
        SettingsStore.damaged = false
        assertEquals(Settings(), SettingsStore.read(File(dir, "none.json")))
        assertFalse(SettingsStore.damaged, "no file yet: nothing to say")
    }

    /** Encryption on with no passphrase is noticed on Transmit (audit a5-8). */
    @Test
    fun aMissingPassphraseIsNoticed() {
        TxModel.encrypt = true
        TxModel.passphrase = ""
        assertTrue(TxModel.keyMissing())
        TxModel.passphrase = "secret"
        assertFalse(TxModel.keyMissing())
        TxModel.encrypt = false
        TxModel.passphrase = ""
        assertFalse(TxModel.keyMissing())
    }
}
