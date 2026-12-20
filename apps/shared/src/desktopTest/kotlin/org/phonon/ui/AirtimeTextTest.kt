package org.phonon.ui

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** The airtime written for people under the transmit buttons (the author, 2026-12-20). */
class AirtimeTextTest {
    @Test
    fun human() {
        assertEquals("45 s", humanAirtime(44.6))
        assertEquals("2 min 14 s", humanAirtime(134.2))
        assertEquals("1 h 3 min", humanAirtime(3790.0))
        assertEquals("Airtime 2 min 14 s (980 bit/s of air-16qam)\nx",
            humanPlan("Airtime 134.2 s (980 bit/s of air-16qam)\nx"))
        // a text without the core's airtime stays as it is
        assertEquals("Building…", humanPlan("Building…"))
    }

    @Test
    fun clock() {
        assertEquals("0:12", clockText(12.7))
        assertEquals("2:14", clockText(134.2))
        assertEquals("1:02:05", clockText(3725.0))
        assertTrue(clockText(-1.0) == "0:00")
    }
}
