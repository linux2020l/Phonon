package org.phonon.app

import org.phonon.ui.TxModel
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotEquals

/** A modem change re-encodes the content only when the encoding depends on it
 *  (TxModel.encodeShape; the author, 2026-12-15: Full HD AV1 re-encoded on every modem tap). */
class EncodeShapeTest {
    @Test
    fun onlyWhatTheEncodingUsesCounts() {
        val t = TxModel
        val before = Pair(t.content, t.mode)
        try {
            t.content = "picture"
            t.mode = "av1-4"
            // AV1: cut into parts at build, so every digital modem has the same shape
            assertEquals(t.encodeShape("air-bpsk"), t.encodeShape("air-4096qam"))
            // the kinds still differ
            assertNotEquals(t.encodeShape("air-bpsk"), t.encodeShape("air-analog"))
            assertNotEquals(t.encodeShape("air-bpsk"), t.encodeShape("air-jscc-c16-ml"))
            assertNotEquals(t.encodeShape("sstv-robot-36"), t.encodeShape("sstv-martin-m1"))
            assertEquals(t.encodeShape("air-analog"), "analog")

            // WebP and files: the symbol size (the part limit), read from the core
            t.mode = "tiles"
            assertEquals(CorePictures.objectLimit("air-bpsk"), t.encodeShape("air-bpsk"))
            assertEquals(t.encodeShape("air-16qam") == t.encodeShape("air-256qam"),
                CorePictures.objectLimit("air-16qam") == CorePictures.objectLimit("air-256qam"))
            t.content = "file"
            assertEquals(CorePictures.objectLimit("air-bpsk"), t.encodeShape("air-bpsk"))
        } finally {
            t.content = before.first; t.mode = before.second
        }
    }
}
