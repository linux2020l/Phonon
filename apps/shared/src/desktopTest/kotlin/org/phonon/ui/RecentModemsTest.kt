package org.phonon.ui

import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals

/** The recent-modems row on Transmit (it replaced the "Where the sound goes" presets). */
class RecentModemsTest {
    private val t = TxModel
    private var modem = ""
    private var content = ""

    @BeforeTest
    fun setUp() {
        modem = t.modem; content = t.content
        SettingsStore.update { Settings(recentRow = true) }      // (off by default since 2026-12-15: the row is what is tested)
    }

    @AfterTest
    fun restore() {
        t.content = content; t.modem = modem
        SettingsStore.update { Settings() }
    }

    private fun shown() = ModemList.recentChoices().map { it.id }

    /** A modem keeps its place when chosen again (the author: the row must not move). */
    @Test
    fun placesStayPut() {
        assertEquals(emptyList(), shown(), "nothing before the first choice")
        for (id in listOf("air-16qam", "room-qpsk", "narrow-bpsk", "air-16qam", "narrow-bpsk")) ModemList.pick(id)
        assertEquals("narrow-bpsk", t.modem)
        assertEquals(listOf("air-16qam", "room-qpsk", "narrow-bpsk"), shown())
    }

    /** At most two rows: a seventh modem takes the place of the one used longest ago. */
    @Test
    fun aNewModemTakesTheOldestPlace() {
        val ids = ModemList.modems.filter { !t.picturesOnly(it.id) }.map { it.id }.take(RECENT_SLOTS + 1)
        ids.take(RECENT_SLOTS).forEach { ModemList.pick(it) }
        ModemList.pick(ids[0])                                   // the first one used again: now ids[1] is the oldest
        ModemList.pick(ids[RECENT_SLOTS])
        val want = ids.take(RECENT_SLOTS).toMutableList().also { it[1] = ids[RECENT_SLOTS] }
        assertEquals(want, shown())
        assertEquals(RECENT_SLOTS, SettingsStore.current.recentModems.size)
    }

    /** A file cannot go with a picture-only modem: it stays in its place, greyed. */
    @Test
    fun modemsThatCannotCarryStayInPlace() {
        val ml = ModemList.modems.first { it.id.endsWith("-ml") }.id
        for (id in listOf("narrow-bpsk", ml, "air-16qam")) ModemList.pick(id)
        t.content = "file"
        assertEquals(listOf("narrow-bpsk", ml, "air-16qam"), shown())
        assertEquals(listOf(true, false, true), shown().map { t.canCarry(it) })
    }

    @Test
    fun hiddenModemsAndTheSwitch() {
        for (id in listOf("room-qpsk", "air-16qam")) ModemList.pick(id)
        SettingsStore.update { it.copy(hidden = setOf("air-16qam")) }
        assertEquals(listOf("room-qpsk"), shown())
        SettingsStore.update { it.copy(recentRow = false) }
        assertEquals(emptyList(), shown(), "Settings turn the row off")
    }

    /** The app's own change of modem (a file falls back to a data modem) is no choice. */
    @Test
    fun onlyTheUsersChoicesCount() {
        t.modem = "ultra-16qam"
        assertEquals(emptyList(), SettingsStore.current.recentModems)
    }
}
