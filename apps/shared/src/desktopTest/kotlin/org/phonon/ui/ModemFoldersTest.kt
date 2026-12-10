package org.phonon.ui

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** The transmit list's folders (ROADMAP 1 C+D): every mode in exactly one folder of its tab,
 *  a click on a folder picks its last chosen mode, the defaults the author agreed. */
class ModemFoldersTest {
    private val t = TxModel

    @Test
    fun everyModeIsInExactlyOneFolder() {
        for (byModulation in listOf(false, true)) {
            val s = Settings(groupByModulation = byModulation)
            for (tab in listOf("digital", "sstv")) {
                val folders = t.folders(tab, s)!!
                val inFolders = folders.flatMap { f -> f.modems.map { it.id } }
                val all = t.modems.filter { it.family == tab }.map { it.id }
                assertEquals(all.sorted(), inFolders.sorted(), "$tab, by modulation $byModulation")
                assertEquals(inFolders.size, inFolders.toSet().size, "$tab: a mode in two folders")
            }
        }
        assertNull(t.folders("neural"))
        assertNull(t.folders("fav"))
    }

    @Test
    fun channelFoldersInTheAgreedOrderWithTheirDefaults() {
        val fs = t.folders("digital", Settings())!!
        assertEquals(listOf("ch:radio", "ch:room", "ch:close", "ch:ultra"), fs.map { it.key })
        assertEquals(listOf("narrow-bpsk", "room-qpsk", "air-16qam", "ultra-bpsk"), fs.map { it.chosen.id })
        val radio = fs[0].modems.map { it.id }
        assertEquals("narrow-4096qam", radio.first())          // fastest first
        assertEquals("fsk4", radio.last())
        assertTrue("air-analog" in fs[2].modems.map { it.id } && "air-1024qam-lo64" in fs[2].modems.map { it.id })
        val byMod = t.folders("digital", Settings(groupByModulation = true))!!
        assertEquals("mod:4096QAM", byMod.first().key)      // densest first, as the modes inside
        assertEquals("mod:Analog", byMod.last().key)
        assertTrue("air-1024qam-lo64" in byMod.first { it.key == "mod:1024QAM" }.modems.map { it.id })
        assertTrue(t.folders("sstv", Settings())!!.size >= 8)  // Martin, Scottie, PD, ...
    }

    @Test
    fun aFolderRemembersItsLastModeAndAClickPicksIt() {
        val (modem, content) = t.modem to t.content
        try {
            t.content = "picture"
            t.pick("room-64qam")
            t.pick("narrow-16qam")
            val s = SettingsStore.current
            assertEquals("room-64qam", s.folderModems["ch:room"])
            assertEquals("narrow-16qam", s.folderModems["mod:16QAM"])   // both groupings remember
            val room = t.folders("digital")!!.first { it.key == "ch:room" }
            assertEquals("room-64qam", room.chosen.id)
            t.pickFolder(room)
            assertEquals("room-64qam", t.modem)
            // the open folder's modes and each closed one's chosen get a time on air
            val air = t.airtimeList("digital").map { it.id }
            assertTrue(air.containsAll(room.modems.map { it.id }) && "narrow-16qam" in air && "air-16qam" in air, "$air")
            assertTrue("narrow-64qam" !in air)
            // a click on the open folder closes it (the modem stays); a pick opens it again
            val folders = t.folders("digital")!!
            assertEquals("ch:room", t.openFolder(folders))
            t.clickFolder(room, open = true)
            assertNull(t.openFolder(folders))
            assertEquals("room-64qam", t.modem)
            assertTrue(t.airtimeList("digital").none { it.id == "room-qpsk" }, "closed: only its chosen")
            t.clickFolder(room, open = false)
            assertEquals("ch:room", t.openFolder(folders))
            // a file: the analog line scan cannot carry it, the click takes the fastest that can
            t.pick("air-analog")
            t.content = "file"
            t.pickFolder(t.folders("digital")!!.first { it.key == "ch:close" })
            assertEquals("air-4096qam", t.modem)
        } finally {
            t.content = content
            t.modem = modem
        }
    }
}
