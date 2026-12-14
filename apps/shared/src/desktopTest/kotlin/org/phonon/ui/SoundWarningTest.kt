package org.phonon.ui

import kotlin.test.Test
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** Before a transmission that would not be heard: the chosen output gone, or the volume at 0
 *  (TxModel.soundWarning; the author, 2026-12-15). The device list and volume are passed in:
 *  the test never touches the real sound devices (RULES 1). */
class SoundWarningTest {
    private val t = TxModel
    private val outs = listOf("System default", "Speakers (Realtek)")

    @Test
    fun nothingWhenAllIsWell() {
        assertNull(t.soundWarning(Settings(outputDevice = "Speakers (Realtek)"), outs, silent = false))
        assertNull(t.soundWarning(Settings(), outs, silent = null))           // the PC: volume unknown
    }

    @Test
    fun outputGone() {
        val w = t.soundWarning(Settings(outputDevice = "USB audio: Cable"), outs, silent = false)
        assertNotNull(w); assertTrue("USB audio: Cable" in w, w)
    }

    @Test
    fun volumeZero() {
        assertNotNull(t.soundWarning(Settings(), outs, silent = true))
    }
}
