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
        SettingsStore.update { Settings() }
    }

    @AfterTest
    fun restore() {
        t.content = content; t.modem = modem
        SettingsStore.update { Settings() }
    }

    private fun shown() = t.recentChoices().map { it.id }

    @Test
    fun newestFirstWithoutRepeats() {
        assertEquals(emptyList(), shown(), "nothing before the first choice")
        for (id in listOf("air-16qam", "room-16qam", "narrow-bpsk", "air-16qam")) t.pick(id)
        assertEquals("air-16qam", t.modem)
        assertEquals(listOf("air-16qam", "narrow-bpsk", "room-16qam"), shown())
    }

    @Test
    fun keepsAFewAndShowsThree() {
        val ids = t.modems.filter { !t.picturesOnly(it.id) }.map { it.id }.take(RECENT_KEPT + 2)
        ids.forEach { t.pick(it) }
        assertEquals(RECENT_KEPT, SettingsStore.current.recentModems.size)
        assertEquals(ids.reversed().take(RECENT_SHOWN), shown())
    }

    /** A file cannot go with a picture-only modem: the row skips it and shows an older one. */
    @Test
    fun onlyModemsThatCarryTheContent() {
        val ml = t.modems.first { it.id.endsWith("-ml") }.id
        for (id in listOf("narrow-bpsk", "room-16qam", "air-16qam", ml)) t.pick(id)
        t.content = "picture"
        assertEquals(listOf(ml, "air-16qam", "room-16qam"), shown())
        t.content = "file"
        assertEquals(listOf("air-16qam", "room-16qam", "narrow-bpsk"), shown())
    }

    @Test
    fun hiddenModemsAndTheSwitch() {
        for (id in listOf("room-16qam", "air-16qam")) t.pick(id)
        SettingsStore.update { it.copy(hidden = setOf("air-16qam")) }
        assertEquals(listOf("room-16qam"), shown())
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
