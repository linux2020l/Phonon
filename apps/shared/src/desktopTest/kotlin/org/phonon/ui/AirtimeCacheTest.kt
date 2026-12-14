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
    fun restore() { t.airtimes.clear() }

    private fun set(bytes: Long) = ContentSet(sent = listOf(640, 480), bytes = bytes,
        parts = listOf(listOf(JsonPrimitive("picture"), JsonPrimitive(bytes))), sizeText = "AV1")

    @Test
    fun sameShapeKeepsTheAirtimes() {
        t.keepOrClearAirtimes(set(1000))
        t.airtimes["air-16qam"] = 12.0
        t.keepOrClearAirtimes(set(1000))                    // re-encoded for another modem, same shape
        assertEquals(12.0, t.airtimes["air-16qam"])
        t.keepOrClearAirtimes(set(1200))                    // another shape: they go
        assertTrue(t.airtimes.isEmpty())
    }

    @Test
    fun onlyTheUnknownAreComputed() {
        val list = t.modems.take(3)
        list.forEach { t.airtimes[it.id] = 1.0 }
        t.computeAirtimes(list)                             // all known: nothing to do
        assertFalse(t.airtimesPending)
        assertEquals(list.map { 1.0 }, list.map { t.airtimes[it.id] })
    }
}
