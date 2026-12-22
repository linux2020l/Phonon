package org.phonon.ui

import org.phonon.app.RxEvent
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/** What the receive screen shows of kept packets (the core's whole.rs, DECISIONS D7). */
class KeptPacketsTest {
    private fun kept(json: String) = RxEvent.parse("memory", json) as RxEvent.Memory

    /** A "memory" event replaces its parts' rows: packets cut otherwise (a repeat with another
     *  FEC) are never drawn among the old ones; the other parts' rows stay. */
    @Test
    fun aRowStartsAgainWithItsOwnPackets() {
        val m = RxModel
        m.showKept(kept("""{"packets":4,"cells":[[0,0],[0,1],[1,0],[1,12]],"rows":[[0,"preview",5],[1,"tile",10]]}"""))
        assertEquals(MapRowRx(1, "tile", 10, 13), m.mapRows[1])      // (packet 12: the row is that long)
        assertTrue(m.received(0, 1) && m.received(1, 12))
        m.showKept(kept("""{"packets":1,"cells":[[1,3]],"rows":[[1,"tile",20]]}"""))
        assertEquals(MapRowRx(1, "tile", 20, 20), m.mapRows[1])
        assertTrue(m.received(1, 3) && m.received(0, 0) && m.received(0, 1))
        assertFalse(m.received(1, 0) || m.received(1, 12), "a packet of the other cut stayed")
        m.showKept(kept("""{"packets":0,"cells":[],"rows":[[0,"preview",5],[1,"tile",10]]}"""))
        assertFalse(m.received(0, 0) || m.received(1, 3))
    }

    /** All parts came but are not what was sent: the card says so, not "0 of 1 parts". */
    @Test
    fun aDamagedReceptionIsSaid() {
        val done = RxEvent.parse("done", """{"ok":false,"complete":0,"n":1,"damaged":true,"text":"x"}""") as RxEvent.Done
        assertEquals(tr("Damaged, send it again"), RxModel.doneTitle(done, "Picture"))
        val partly = RxEvent.parse("done", """{"ok":false,"complete":1,"n":3,"text":"x"}""") as RxEvent.Done
        assertEquals(trf("%d of %d parts", 1, 3), RxModel.doneTitle(partly, "Picture"))
    }
}
