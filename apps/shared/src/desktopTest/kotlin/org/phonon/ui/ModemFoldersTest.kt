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
                val folders = ModemList.folders(tab, s)!!
                val inFolders = folders.flatMap { f -> f.modems.map { it.id } }
                val all = ModemList.modems.filter { it.family == tab }.map { it.id }
                assertEquals(all.sorted(), inFolders.sorted(), "$tab, by modulation $byModulation")
                assertEquals(inFolders.size, inFolders.toSet().size, "$tab: a mode in two folders")
            }
        }
        assertNull(ModemList.folders("neural"))
        assertNull(ModemList.folders("fav"))
    }

    @Test
    fun channelFoldersInTheAgreedOrderWithTheirDefaults() {
        val fs = ModemList.folders("digital", Settings())!!
        assertEquals(listOf("ch:radio", "ch:close", "ch:ultra"), fs.map { it.key })
        assertEquals(listOf("narrow-bpsk", "air-16qam", "ultra-room-bpsk"), fs.map { it.chosen.id })
        val radio = fs[0].modems.map { it.id }
        assertEquals("narrow-4096qam", radio.first())          // fastest first
        // every FSK in Radio (the author, 2026-12-17), slower than its OFDM: one block at the end,
        // the line "FSK" above its first
        val fsk = listOf("fsk4", "fsk16", "fsk64", "fsk256")
        assertEquals(fsk.sorted(), radio.takeLast(4).sorted())
        assertEquals("fsk256", radio.last())
        assertEquals(mapOf(radio[radio.size - 4] to "FSK"), ModemList.blockTitles(fs[0]))
        // the room modems in Close range, the Room folder gone (the author, 2026-12-30): by speed after air's, the slow ones
        // in their blocks at the end
        val close = fs[1].modems.map { it.id }
        val rfsk = listOf("room-fsk64", "room-fsk256")
        val qpsk = close.indexOf("air-qpsk")
        assertEquals(listOf("air-qpsk" to "QPSK", "room-move-16qam" to "16QAM · Movement", "air-bpsk" to "BPSK", "room-move-qpsk" to "QPSK · Movement",
            "room-qpsk" to "QPSK · Echo", "room-bpsk" to "BPSK · Echo", "room-firm-qpsk" to "QPSK · Sturdy"), fs[1].modems.drop(qpsk).take(7).map { it.id to ModemList.nameInFolder(fs[1], it) })
        assertEquals(rfsk, close.takeLast(2))
        // QPSK with every bit repeated (EXPERIMENT; the author, 2026-12-25: set apart as FSK is) before them
        assertEquals(listOf("room-qpsk-x3", "room-qpsk-x6", "room-qpsk-x11", "room-qpsk-x23"), close.dropLast(2).takeLast(4))
        assertEquals(mapOf("room-qpsk-x3" to "QPSK ×N", "room-fsk64" to "FSK"), ModemList.blockTitles(fs[1]))
        // the ultrasonic FSK in Ultrasound, after its OFDM, the line above them too
        val ultra = fs[2].modems.map { it.id }
        val ufsk = listOf("ultra-room-fsk16", "ultra-fsk64", "ultra-room-fsk64", "ultra-fsk256")
        assertEquals(ufsk, ultra.takeLast(4))
        assertEquals(listOf("ultra-qpsk-x3", "ultra-qpsk-x5", "ultra-qpsk-x11", "ultra-qpsk-x21"), ultra.dropLast(4).takeLast(4))
        assertEquals(mapOf("ultra-qpsk-x3" to "QPSK ×N", "ultra-room-fsk16" to "FSK"), ModemList.blockTitles(fs[2]))
        assertEquals(listOf("extreme-16384qam", "extreme-4096qam", "air-4096qam"), fs[1].modems.take(3).map { it.id })
        assertTrue("air-analog" in close && "air-1024qam-lo64" in close)
        val byMod = ModemList.folders("digital", Settings(groupByModulation = true))!!
        assertEquals("mod:16384QAM", byMod.first().key)      // densest first, as the modes inside
        assertEquals("mod:Analog", byMod.last().key)
        val fskFolder = byMod.first { it.key == "mod:FSK" }
        assertEquals((fsk + ufsk + rfsk).sorted(), fskFolder.modems.map { it.id }.sorted())
        assertTrue(ModemList.blockTitles(fskFolder).isEmpty())      // all FSK: no line
        val repeated = byMod.first { it.key == "mod:QPSK ×N" }
        assertEquals(8, repeated.modems.size)
        assertTrue(ModemList.blockTitles(repeated).isEmpty())
        assertTrue("air-1024qam-lo64" in byMod.first { it.key == "mod:1024QAM" }.modems.map { it.id })
        assertTrue(ModemList.folders("sstv", Settings())!!.size >= 8)  // Martin, Scottie, PD, ...
    }

    @Test
    fun tapsPickThenOpenThenClose() {
        val (modem, content) = t.modem to t.content
        try {
            t.content = "picture"
            ModemList.pick("room-bpsk")
            ModemList.pick("narrow-16qam")
            val s = SettingsStore.current
            assertEquals("room-bpsk", s.folderModems["ch:close"])
            assertEquals("narrow-16qam", s.folderModems["mod:16QAM"])   // both groupings remember
            assertEquals("narrow-16qam", s.lastModem)                   // taken again at the start
            val folders = ModemList.folders("digital")!!
            val room = folders.first { it.key == "ch:close" }
            assertEquals("room-bpsk", room.chosen.id)
            ModemList.openedFolder = null
            // 1st tap on a folder without the modem: its last mode picked, nothing opens
            ModemList.clickFolder(room, open = false)
            assertEquals("room-bpsk", t.modem)
            assertNull(ModemList.openFolder(folders))
            // closed folders: only each one's chosen gets a time on air
            assertTrue(ModemList.airtimeList("digital").none { it.id == "room-qpsk" })
            // 2nd tap (it holds the modem now): it opens, the modem stays
            ModemList.clickFolder(room, open = false)
            assertEquals("ch:close", ModemList.openFolder(folders))
            assertEquals("room-bpsk", t.modem)
            assertTrue(ModemList.airtimeList("digital").map { it.id }.containsAll(room.modems.map { it.id }))
            // a mode chosen inside keeps it open; a tap on its row closes it
            ModemList.pick("room-qpsk")
            assertEquals("ch:close", ModemList.openFolder(folders))
            ModemList.clickFolder(room, open = true)
            assertNull(ModemList.openFolder(folders))
            // the start takes the last modem again, its tab, all closed
            t.family = "sstv"
            t.modem = "air-16qam"
            ModemList.restoreModem()
            assertEquals("room-qpsk" to "digital", t.modem to t.family)
            // a file: the analog line scan cannot carry it, the tap takes the fastest that can (not an extreme one)
            ModemList.pick("air-analog")
            t.content = "file"
            t.modem = "narrow-16qam"
            ModemList.clickFolder(ModemList.folders("digital")!!.first { it.key == "ch:close" }, open = false)
            assertEquals("air-4096qam", t.modem)
        } finally {
            t.content = content
            t.modem = modem
        }
    }

    /** One modem in several settings is one row with a switch (the author, 2026-12-28). */
    @Test
    fun theSettingsOfAModemAreOneRow() {
        val modem = t.modem
        try {
            t.modem = "air-16qam"
            fun room(s: Settings = Settings()) = ModemList.folders("digital", s)!!.first { it.key == "ch:close" }
            val r = ModemList.rows(room()).let { x -> x.drop(x.indexOfFirst { it.modem.id == "air-qpsk" }) }
            // the usual one shown, the fastest; the others in the switch and in no row of their own
            assertEquals("air-qpsk", r[0].modem.id)
            assertEquals(listOf("air-qpsk", "room-move-qpsk", "room-qpsk", "room-firm-qpsk"), r[0].modes.map { it.first })
            assertEquals("air-bpsk" to listOf("air-bpsk", "room-bpsk"), r[1].let { x -> x.modem.id to x.modes.map { it.first } })
            assertTrue(r.drop(1).none { x -> r[0].modes.any { it.first == x.modem.id } })
            // no modem is lost: every one of the folder is a row or in a switch
            assertEquals(room().modems.map { it.id }.toSet(), ModemList.rows(room()).flatMap { x -> x.modes.map { it.first } + x.modem.id }.toSet())
            // the chosen setting is the one shown; else the folder's last one
            t.modem = "room-firm-qpsk"
            assertEquals("room-firm-qpsk", ModemList.rows(room()).first { x -> x.modes.any { it.first == "air-qpsk" } }.modem.id)
            t.modem = "air-16qam"
            assertEquals("room-qpsk", ModemList.rows(room(Settings(folderModems = mapOf("ch:close" to "room-qpsk")))).first { x -> x.modes.any { it.first == "air-qpsk" } }.modem.id)
            // hidden ones leave the switch; one alone needs none
            val one = ModemList.rows(room(Settings(hidden = setOf("air-qpsk", "room-move-qpsk", "room-qpsk")))).first { it.modem.id == "room-firm-qpsk" }
            assertTrue(one.modes.isEmpty())
            val close = ModemList.rows(ModemList.folders("digital", Settings())!!.first { it.key == "ch:close" }).filter { it.modes.isNotEmpty() }
            assertEquals(listOf(listOf("air-4096qam", "extreme-4096qam"), listOf("air-16qam", "room-move-16qam"),
                listOf("air-qpsk", "room-move-qpsk", "room-qpsk", "room-firm-qpsk"), listOf("air-bpsk", "room-bpsk")), close.map { x -> x.modes.map { it.first } })
            assertEquals("air-4096qam", close[0].modem.id, "an extreme one is only picked by hand")
            // ultrasound: the long symbol for the echo, the short one for movement; the denser ones have one kind
            val ultra = ModemList.rows(ModemList.folders("digital", Settings())!!.first { it.key == "ch:ultra" })
            assertEquals(listOf("16qam", "qpsk", "bpsk").map { listOf("ultra-room-$it", "ultra-$it") }, ultra.filter { it.modes.isNotEmpty() }.map { x -> x.modes.map { it.first } })
            val dense = listOf("ultra-room-4096qam", "ultra-room-1024qam", "ultra-room-256qam", "ultra-room-64qam")
            assertEquals(dense, ultra.map { it.modem.id }.filter { it in dense })
            assertTrue(ModemList.modems.none { it.id in org.phonon.app.CoreModems.notOffered })
            // (they are the core's still: another device may send them)
            assertTrue(org.phonon.app.CoreModems.choices().map { it.first }.containsAll(org.phonon.app.CoreModems.notOffered))
            // the folder a modem has left: its default, not its densest
            assertEquals("air-16qam", ModemList.folders("digital", Settings(folderModems = mapOf("ch:close" to "ultra-qpsk")))!!.first { it.key == "ch:close" }.chosen.id)
        } finally { t.modem = modem }
    }

    @Test
    fun aFolderRowSaysOnlyWhatItsTitleDoesNot() {
        val ch = ModemList.folders("digital", Settings())!!
        val mod = ModemList.folders("digital", Settings(groupByModulation = true))!!
        fun name(fs: List<ModemList.ModemFolder>, key: String, id: String) =
            fs.first { it.key == key }.let { f -> ModemList.nameInFolder(f, f.modems.first { it.id == id }) }
        assertEquals("16QAM", name(ch, "ch:radio", "narrow-16qam"))
        assertEquals("FSK4", name(ch, "ch:radio", "fsk4"))
        assertEquals("FSK16", name(ch, "ch:radio", "fsk16"))
        assertEquals("QPSK ×3", name(ch, "ch:ultra", "ultra-qpsk-x3"))
        assertEquals("QPSK ×23", name(ch, "ch:close", "room-qpsk-x23"))
        assertEquals("Ultra ×11", name(mod, "mod:QPSK ×N", "ultra-qpsk-x11"))
        assertEquals("FSK256", name(mod, "mod:FSK", "fsk256"))
        assertEquals("FSK64", name(ch, "ch:ultra", "ultra-fsk64"))
        assertEquals("Ultra FSK64", name(mod, "mod:FSK", "ultra-fsk64"))
        assertEquals("ultra-room-FSK16", ModemList.modems.first { it.id == "ultra-room-fsk16" }.listName)
        // the core takes no other error correction for them: the screens must not offer one
        for (id in listOf("fsk16", "ultra-fsk64", "room-fsk256", "ultra-room-fsk16", "ultra-room-fsk64", "room-qpsk-x3", "ultra-qpsk-x21")) assertTrue(t.fecFixed(id), id)
        assertTrue(!t.fecFixed("fsk4") && !t.fecFixed("room-qpsk"))
        assertEquals("FSK64", name(ch, "ch:close", "room-fsk64"))
        assertEquals("Room FSK256", name(mod, "mod:FSK", "room-fsk256"))
        assertEquals("room-FSK64", ModemList.modems.first { it.id == "room-fsk64" }.listName)
        // the ultra room variants (DECISIONS B24)
        assertEquals("Room FSK64", name(ch, "ch:ultra", "ultra-room-fsk64"))
        assertEquals("Ultra room FSK64", name(mod, "mod:FSK", "ultra-room-fsk64"))
        assertEquals("ultra-room-FSK64", ModemList.modems.first { it.id == "ultra-room-fsk64" }.listName)
        assertEquals("QPSK", name(ch, "ch:ultra", "ultra-room-qpsk"))
        assertEquals("Ultra", name(mod, "mod:QPSK", "ultra-room-qpsk"))
        assertEquals("Ultra", name(mod, "mod:64QAM", "ultra-room-64qam"))
        assertEquals("1024QAM lo64", name(ch, "ch:close", "air-1024qam-lo64"))
        assertEquals(listOf("16384QAM eXtreme", "4096QAM · eXtreme", "4096QAM"), listOf("extreme-16384qam", "extreme-4096qam", "air-4096qam").map { name(ch, "ch:close", it) })
        assertEquals("Air · eXtreme", name(mod, "mod:4096QAM", "extreme-4096qam"))
        assertEquals("Air · Echo", name(mod, "mod:QPSK", "room-qpsk"))
        assertEquals("Air", name(mod, "mod:QPSK", "air-qpsk"))
        assertEquals(listOf("Live QPSK", "Live QPSK · Echo", "Live 1024QAM lo64", "Live 4096QAM · eXtreme", "Live 16384QAM"),
            listOf("air-qpsk", "room-qpsk", "air-1024qam-lo64", "extreme-4096qam", "extreme-16384qam").map(ModemList::liveName))
        assertEquals("Air", name(mod, "mod:64QAM", "air-64qam"))
        assertEquals("Air · Movement", name(mod, "mod:QPSK", "room-move-qpsk"))
        assertEquals("16QAM · Movement", name(ch, "ch:close", "room-move-16qam"))
        assertEquals("BPSK · Movement", name(ch, "ch:ultra", "ultra-bpsk"))
        assertEquals("Air lo64", name(mod, "mod:1024QAM", "air-1024qam-lo64"))
        assertEquals("Air", name(mod, "mod:Analog", "air-analog"))
        // the slow FSK's raw rate in bit/s (the label's "0.062 kbit/s" would read "0.1")
        assertEquals("62 bit/s", ModemList.modems.first { it.id == "fsk256" }.rawText)
        assertEquals("500 bit/s", ModemList.modems.first { it.id == "fsk4" }.rawText)
        val pd = ModemList.folders("sstv", Settings())!!.first { it.key == "sstv:PD" }
        assertEquals("120", ModemList.nameInFolder(pd, pd.modems.first { it.id == "sstv-pd-120" }))
    }
}
