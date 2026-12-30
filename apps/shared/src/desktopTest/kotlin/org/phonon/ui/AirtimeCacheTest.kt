package org.phonon.ui

import kotlinx.serialization.json.JsonPrimitive
import org.phonon.app.ContentSet
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/** The airtimes stay while the encoded content keeps its shape (a modem change that did not
 *  change it) and only the unknown ones are computed (the author, 2026-12-15: every modem
 *  change recomputed the whole list). */
class AirtimeCacheTest {
    private val t = TxModel

    @AfterTest
    fun restore() { Airtimes.seconds.clear() }

    private fun set(bytes: Long) = ContentSet(sent = listOf(640, 480), bytes = bytes,
        parts = listOf(listOf(JsonPrimitive("picture"), JsonPrimitive(bytes))), sizeText = "AV1")

    @Test
    fun sameShapeKeepsTheAirtimes() {
        Airtimes.keepOrClear(set(1000))
        Airtimes.seconds["air-16qam"] = 12.0
        Airtimes.keepOrClear(set(1000))                    // re-encoded for another modem, same shape
        assertEquals(12.0, Airtimes.seconds["air-16qam"])
        Airtimes.keepOrClear(set(1200))                    // another shape: they go
        assertTrue(Airtimes.seconds.isEmpty())
    }

    @Test
    fun onlyTheUnknownAreComputed() {
        val list = ModemList.modems.take(3)
        list.forEach { Airtimes.seconds[it.id] = 1.0 }
        Airtimes.compute(list)                             // all known: nothing to do
        assertFalse(Airtimes.pending)
        assertEquals(list.map { 1.0 }, list.map { Airtimes.seconds[it.id] })
    }
}
