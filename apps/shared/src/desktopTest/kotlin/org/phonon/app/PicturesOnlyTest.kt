package org.phonon.app

import org.phonon.ui.TxModel
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/** The analog line scan, SSTV and the neural modems carry a picture only: for a file, text
 *  or voice the lists grey them out, and choosing such content takes the modem back. */
class PicturesOnlyTest {
    @Test
    fun aFileTakesTheModemBackFromAPictureOnlyOne() {
        val t = TxModel
        val (content, modem, family) = Triple(t.content, t.modem, t.family)
        try {
            t.content = "picture"
            t.modem = "narrow-qpsk"
            for (m in listOf("air-analog", "sstv-pd-120", "air-jscc-h16-ml", "narrow-qpsk", "air-16qam")) {
                assertTrue(t.canCarry(m), m)                    // a picture: any modem
            }
            t.family = "sstv"
            t.modem = "sstv-pd-120"
            for (kind in listOf("file", "text", "voice")) {
                t.content = kind
                assertEquals("narrow-qpsk", t.modem, kind)      // the last modem that carries any content
                assertEquals("digital", t.family, kind)
                for (m in listOf("air-analog", "sstv-pd-120", "air-jscc-c16-ml")) assertFalse(t.canCarry(m), "$kind $m")
                assertTrue(t.canCarry("air-16qam"), kind)
                t.content = "picture"
                t.modem = "air-analog"
            }
        } finally {
            t.content = content
            t.modem = modem
            t.family = family
        }
    }
}
