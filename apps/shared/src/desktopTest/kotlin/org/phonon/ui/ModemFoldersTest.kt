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
        // every FSK in Radio (the author, 2026-12-17), slower than its OFDM: one block at the end,
        // the line "FSK" above its first
        val fsk = listOf("fsk4", "fsk16", "fsk64", "fsk256")
        assertEquals(fsk.sorted(), radio.takeLast(4).sorted())
        assertEquals("fsk256", radio.last())
        assertEquals(mapOf(radio[radio.size - 4] to "FSK"), t.blockTitles(fs[0]))
        // the room FSK (PROTOCOL 19.7) in Room, after its OFDM, the line above them
        val room = fs[1].modems.map { it.id }
        val rfsk = listOf("room-fsk64", "room-fsk256")
        // wide-room (EXPERIMENT) there too, the faster ones above room's
        assertEquals(listOf("wide-room-1024qam" to "1024QAM wide", "wide-room-256qam" to "256QAM wide", "wide-room-64qam" to "64QAM wide", "wide-room-16qam" to "16QAM wide", "wide-room-qpsk" to "QPSK wide",
            "room-move-qpsk" to "QPSK move", "room-qpsk" to "QPSK", "room-bpsk" to "BPSK", "room-firm-qpsk" to "QPSK firm"), fs[1].modems.take(9).map { it.id to t.nameInFolder(fs[1], it) })
        assertEquals(rfsk, room.takeLast(2))
        // QPSK with every bit repeated (EXPERIMENT; the author, 2026-12-25: set apart as FSK is) before them
        assertEquals(listOf("room-qpsk-x3", "room-qpsk-x6", "room-qpsk-x11", "room-qpsk-x23"), room.dropLast(2).takeLast(4))
        assertEquals(mapOf("room-qpsk-x3" to "QPSK ×N", "room-fsk64" to "FSK"), t.blockTitles(fs[1]))
        // the ultrasonic FSK in Ultrasound, after its OFDM, the line above them too
        val ultra = fs[3].modems.map { it.id }
        val ufsk = listOf("ultra-room-fsk16", "ultra-fsk64", "ultra-room-fsk64", "ultra-fsk256")
        assertEquals(ufsk, ultra.takeLast(4))
        assertEquals(listOf("ultra-qpsk-x3", "ultra-qpsk-x5", "ultra-qpsk-x11", "ultra-qpsk-x21"), ultra.dropLast(4).takeLast(4))
        assertEquals(mapOf("ultra-qpsk-x3" to "QPSK ×N", "ultra-room-fsk16" to "FSK"), t.blockTitles(fs[3]))
        assertTrue("air-analog" in fs[2].modems.map { it.id } && "air-1024qam-lo64" in fs[2].modems.map { it.id })
        val byMod = t.folders("digital", Settings(groupByModulation = true))!!
        assertEquals("mod:4096QAM", byMod.first().key)      // densest first, as the modes inside
        assertEquals("mod:Analog", byMod.last().key)
        val fskFolder = byMod.first { it.key == "mod:FSK" }
        assertEquals((fsk + ufsk + rfsk).sorted(), fskFolder.modems.map { it.id }.sorted())
        assertTrue(t.blockTitles(fskFolder).isEmpty())      // all FSK: no line
        val repeated = byMod.first { it.key == "mod:QPSK ×N" }
        assertEquals(8, repeated.modems.size)
        assertTrue(t.blockTitles(repeated).isEmpty())
        assertTrue("air-1024qam-lo64" in byMod.first { it.key == "mod:1024QAM" }.modems.map { it.id })
        assertTrue(t.folders("sstv", Settings())!!.size >= 8)  // Martin, Scottie, PD, ...
    }

    @Test
    fun tapsPickThenOpenThenClose() {
        val (modem, content) = t.modem to t.content
        try {
            t.content = "picture"
            t.pick("wide-room-64qam")
            t.pick("narrow-16qam")
            val s = SettingsStore.current
            assertEquals("wide-room-64qam", s.folderModems["ch:room"])
            assertEquals("narrow-16qam", s.folderModems["mod:16QAM"])   // both groupings remember
            assertEquals("narrow-16qam", s.lastModem)                   // taken again at the start
            val folders = t.folders("digital")!!
            val room = folders.first { it.key == "ch:room" }
            assertEquals("wide-room-64qam", room.chosen.id)
            t.openedFolder = null
            // 1st tap on a folder without the modem: its last mode picked, nothing opens
            t.clickFolder(room, open = false)
            assertEquals("wide-room-64qam", t.modem)
            assertNull(t.openFolder(folders))
            // closed folders: only each one's chosen gets a time on air
            assertTrue(t.airtimeList("digital").none { it.id == "room-qpsk" })
            // 2nd tap (it holds the modem now): it opens, the modem stays
            t.clickFolder(room, open = false)
            assertEquals("ch:room", t.openFolder(folders))
            assertEquals("wide-room-64qam", t.modem)
            assertTrue(t.airtimeList("digital").map { it.id }.containsAll(room.modems.map { it.id }))
            // a mode chosen inside keeps it open; a tap on its row closes it
            t.pick("room-qpsk")
            assertEquals("ch:room", t.openFolder(folders))
            t.clickFolder(room, open = true)
            assertNull(t.openFolder(folders))
            // the start takes the last modem again, its tab, all closed
            t.family = "sstv"
            t.modem = "air-16qam"
            t.restoreModem()
            assertEquals("room-qpsk" to "digital", t.modem to t.family)
            // a file: the analog line scan cannot carry it, the tap takes the fastest that can
            t.pick("air-analog")
            t.content = "file"
            t.clickFolder(t.folders("digital")!!.first { it.key == "ch:close" }, open = false)
            assertEquals("air-4096qam", t.modem)
        } finally {
            t.content = content
            t.modem = modem
        }
    }

    @Test
    fun aFolderRowSaysOnlyWhatItsTitleDoesNot() {
        val ch = t.folders("digital", Settings())!!
        val mod = t.folders("digital", Settings(groupByModulation = true))!!
        fun name(fs: List<TxModel.ModemFolder>, key: String, id: String) =
            fs.first { it.key == key }.let { f -> t.nameInFolder(f, f.modems.first { it.id == id }) }
        assertEquals("16QAM", name(ch, "ch:radio", "narrow-16qam"))
        assertEquals("FSK4", name(ch, "ch:radio", "fsk4"))
        assertEquals("FSK16", name(ch, "ch:radio", "fsk16"))
        assertEquals("QPSK ×3", name(ch, "ch:ultra", "ultra-qpsk-x3"))
        assertEquals("QPSK ×23", name(ch, "ch:room", "room-qpsk-x23"))
        assertEquals("Ultra ×11", name(mod, "mod:QPSK ×N", "ultra-qpsk-x11"))
        assertEquals("FSK256", name(mod, "mod:FSK", "fsk256"))
        assertEquals("FSK64", name(ch, "ch:ultra", "ultra-fsk64"))
        assertEquals("Ultra FSK64", name(mod, "mod:FSK", "ultra-fsk64"))
        assertEquals("ultra-room-FSK16", t.modems.first { it.id == "ultra-room-fsk16" }.listName)
        // the core takes no other error correction for them: the screens must not offer one
        for (id in listOf("fsk16", "ultra-fsk64", "room-fsk256", "ultra-room-fsk16", "ultra-room-fsk64")) assertTrue(t.fecFixed(id), id)
        assertTrue(!t.fecFixed("fsk4") && !t.fecFixed("room-qpsk"))
        assertEquals("FSK64", name(ch, "ch:room", "room-fsk64"))
        assertEquals("Room FSK256", name(mod, "mod:FSK", "room-fsk256"))
        assertEquals("room-FSK64", t.modems.first { it.id == "room-fsk64" }.listName)
        // the ultra room variants (DECISIONS B24)
        assertEquals("Room FSK64", name(ch, "ch:ultra", "ultra-room-fsk64"))
        assertEquals("Ultra room FSK64", name(mod, "mod:FSK", "ultra-room-fsk64"))
        assertEquals("ultra-room-FSK64", t.modems.first { it.id == "ultra-room-fsk64" }.listName)
        assertEquals("QPSK room", name(ch, "ch:ultra", "ultra-room-qpsk"))
        assertEquals("Ultra room", name(mod, "mod:QPSK", "ultra-room-qpsk"))
        assertEquals("1024QAM lo64", name(ch, "ch:close", "air-1024qam-lo64"))
        assertEquals("Room", name(mod, "mod:QPSK", "room-qpsk"))
        assertEquals("Wide room", name(mod, "mod:64QAM", "wide-room-64qam"))
        assertEquals("Room move", name(mod, "mod:QPSK", "room-move-qpsk"))
        assertEquals("BPSK move", name(ch, "ch:ultra", "ultra-move-bpsk"))
        assertEquals("Air lo64", name(mod, "mod:1024QAM", "air-1024qam-lo64"))
        assertEquals("Air", name(mod, "mod:Analog", "air-analog"))
        // the slow FSK's raw rate in bit/s (the label's "0.062 kbit/s" would read "0.1")
        assertEquals("62 bit/s", t.modems.first { it.id == "fsk256" }.rawText)
        assertEquals("500 bit/s", t.modems.first { it.id == "fsk4" }.rawText)
        val pd = t.folders("sstv", Settings())!!.first { it.key == "sstv:PD" }
        assertEquals("120", t.nameInFolder(pd, pd.modems.first { it.id == "sstv-pd-120" }))
    }
}
