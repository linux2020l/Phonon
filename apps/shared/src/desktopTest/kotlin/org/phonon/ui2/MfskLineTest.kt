package org.phonon.ui2

import org.phonon.app.RxStatusView
import kotlin.test.Test
import kotlin.test.assertEquals

/** The M-FSK start and progress line under the meters (ROADMAP 4, the core's DESIGN E72). */
class MfskLineTest {
    @Test
    fun hintThenBlocks() {
        assertEquals(null, mfskLine(null))
        assertEquals(null, mfskLine(RxStatusView()))
        // a start seen early: counting down to its block's end, then decoding it
        assertEquals("fsk256 · block in 26 s", mfskLine(RxStatusView(hintModem = "fsk256", hintInS = 25.3)))
        assertEquals("fsk256 · decoding the block…", mfskLine(RxStatusView(hintModem = "fsk256", hintInS = 0.0)))
        // its blocks: which one, of how many, the time left as m:ss
        assertEquals("block 3 of 12 · ~4:10 left",
            mfskLine(RxStatusView(blockNo = 3, blocksTotal = 12, leftS = 249.6)))
        // how many is not known yet (up to 3 blocks: never)
        assertEquals("block 2", mfskLine(RxStatusView(blockNo = 2)))
        // a transmission of one block: nothing to count
        assertEquals(null, mfskLine(RxStatusView(blockNo = 1, blocksTotal = 1, leftS = 0.0)))
    }
}
