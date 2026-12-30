package org.phonon.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import org.phonon.app.CoreModems
import org.phonon.app.ModeGroup
import org.phonon.app.ModemKind

/** A modem of the transmit list: its id, its label (with kbit/s), and its family tab. */
data class ModemChoice(val id: String, val label: String, val family: String, val group: String = "") {
    /** The modem's raw bit rate (kbit/s) from its label "name  (117.3 kbit/s, ...)"; null: analog / SSTV. */
    val rawKbps: Double? get() = Regex("""\(([\d.]+) kbit/s""").find(label)?.groupValues?.get(1)?.toDoubleOrNull()
    /** The name in the lists: the id ("air-16qam"), but a neural modem by its version,
     *  as its description says ("ML V2 (h16)", from the label "air-jscc-h16-ml  (NEURAL
     *  V2 (h16), newer: ...)"): two ids that differ in one letter told the user nothing.
     *  An SSTV mode without its "SSTV " (the author, 2026-12-05: it is in the SSTV section
     *  anyway; the receive side and the favourites keep it, see [shownName]). An FSK modem
     *  in capitals, "FSK16" (the author, 2026-12-18), the ultrasonic one "ultra-FSK16"; its
     *  id stays lowercase in files, logs and the core's texts. */
    val listName: String get() {
        val id = label.substringBefore("  (")
        if (family == "sstv") return id.removePrefix("SSTV ")
        if (ModemList.isFsk(id)) return ModemList.fskName(id, prefix = "ultra-")
        if (CoreModems.kind(id) != ModemKind.NEURAL) return id
        val inner = label.substringAfter("  (", "").substringBefore(", ").trim()
        // "ML", not "Neural" or "AI" (the author, 2026-12-05: AI reads as the large models)
        return if (inner.startsWith("NEURAL ")) "ML " + inner.removePrefix("NEURAL ") else id
    }
    /** The name in a list of [tab] ("digital", "sstv", "fav", ...): in the favourites, which
     *  mix every kind, an SSTV mode says that it is one. */
    fun shownName(tab: String): String = if (tab == "fav" && family == "sstv") "SSTV $listName" else ModemList.liveNameNow(id) ?: listName
    val rawText: String get() = rawKbps?.let {
        when {
            it >= 10 -> "%.0f kbit/s".format(java.util.Locale.US, it)
            it >= 1 -> "%.1f kbit/s".format(java.util.Locale.US, it)
            else -> "%.0f bit/s".format(java.util.Locale.US, it * 1000)   // the slow FSK: 500, 188, 63
        }
    } ?: ""
}

/** The recent row: 3 columns x 2 rows of fixed places (the author: at most two rows, and a
 *  modem keeps its place when chosen). */
const val RECENT_COLS = 3
const val RECENT_SLOTS = 6

/**
 * The transmit list: which modems it offers, their folders, rows and names, and what the user chose in it. The modem
 * itself ([TxModel.modem]) and what it can carry stay in TxModel.
 */
object ModemList {
    /** Our modems (by raw bit rate, fastest first) and the 40 SSTV modes, by family. */
    val modems: List<ModemChoice> by lazy {
        // by raw bit rate, fastest first (the author: the core's order is by the time for a
        // small file, which put 4096QAM third)
        // tabs (the author, 2026-11-29): Phonon = digital + the analog line scan, Neural = the networks
        CoreModems.choices().filter { it.first !in CoreModems.notOffered }.map { (id, l) -> ModemChoice(id, l, if (CoreModems.kind(id) == ModemKind.NEURAL) "neural" else "digital") }
            // (QPSK ×N and FSK: each a block of its own after the other modems, see blockTitles)
            .sortedWith(compareBy<ModemChoice> { if (isFsk(it.id)) 2 else if (isRepeated(it.id)) 1 else 0 }.thenByDescending { it.rawKbps ?: -1.0 }) +
            CoreModems.sstvChoices().map { (id, l, fam) -> ModemChoice(id, l, "sstv", fam) }
    }

    /** A folder of the transmit list (ROADMAP 1 C+D): [key] as remembered in Settings
     *  ("ch:radio"), its [title] key (passed through tr()), its visible modems fastest first,
     *  and [chosen]: the modem a click on the folder picks (its last chosen one). */
    data class ModemFolder(val key: String, val title: String, val modems: List<ModemChoice>, val chosen: ModemChoice)

    // the channel folders in their order, and the modem each one starts with before the user
    // chose one in it (the author, 2026-12-10)
    private val channelFolders = listOf("radio" to "Radio", "close" to "Close range", "ultra" to "Ultrasound")
    private val channelDefaults = mapOf("ch:radio" to "narrow-bpsk", "ch:close" to "air-16qam", "ch:ultra" to "ultra-room-bpsk")
    // by modulation: the densest (fastest) first, as the modes inside (the author,
    // 2026-12-10), the analog line scan last
    private val modulationFolders = listOf("16384QAM", "4096QAM", "1024QAM", "256QAM", "64QAM", "16QAM", "QPSK", "BPSK", REPEATED, "FSK", "Analog")

    /** An FSK modem: fsk4, the M-FSK family fsk16 / fsk64 / fsk256 (mfsk.rs), its
     *  ultrasonic variant ultra-room-fsk16 / ultra-fsk64 / -fsk256 and its room variant room-fsk64 /
     *  -fsk256 (PROTOCOL 19.7). */
    internal fun isFsk(id: String): Boolean = CoreModems.kind(id).let { it == ModemKind.FSK4 || it == ModemKind.MFSK }

    /** The two for a phone at the speaker or a cable (DECISIONS B45). */
    internal fun isExtreme(id: String): Boolean = CoreModems.facts(id)?.profile == "extreme"

    /** QPSK with every bit sent N times (EXPERIMENT: the slow OFDM, slow.rs): room-qpsk-x3 .. -x23,
     *  ultra-qpsk-x3 .. -x21. Between QPSK and FSK: slower, heard at a weaker signal. */
    internal fun isRepeated(id: String): Boolean = CoreModems.kind(id) == ModemKind.REPEATED
    /** Their block's title and their folder by modulation. */
    private const val REPEATED = "QPSK ×N"

    /** An FSK modem's name in capitals: "fsk16" -> "FSK16"; an ultrasonic one with [prefix]
     *  before it ("ultra-FSK16" in the lists, "Ultra FSK16" in the FSK folder, nothing in the
     *  Ultrasound folder, whose title says it). */
    internal fun fskName(id: String, prefix: String): String {
        val profile = CoreModems.facts(id)?.profile.orEmpty()
        val tones = id.removePrefix("$profile-").uppercase()
        return when (profile) {
            // both: "ultra-room-FSK64" in the lists, "Ultra room FSK64" in the FSK folder, "Room
            // FSK64" in the Ultrasound folder
            "ultra-room" -> (when (prefix) { "" -> "Room "; "ultra-" -> "ultra-room-"; else -> prefix + "room " }) + tones
            "ultra" -> prefix + tones
            // the room variant the same way: "room-FSK64" in the lists, "Room FSK64" in the FSK
            // folder, nothing in Close range ([prefix] names the ultra one: said for room)
            "room" -> prefix.replace("ultra", "room").replace("Ultra", "Room") + tones
            else -> tones
        }
    }

    /** One modem in several settings (the author, 2026-12-28): one row of the list, a switch in Advanced ([modesOf]). The first is the
     *  usual one, the fastest, which bears a small movement; the others are slower and bear more. [name]: the row's
     *  name in a folder by channel and by modulation. On air and in the settings each stays the modem it is. */
    private fun groupOf(id: String): ModeGroup? = CoreModems.groups.firstOrNull { g -> g.modes.any { it.first == id } }

    /** The settings of modem [id] to switch between (id -> title), without those hidden in Settings; empty: it has one. */
    fun modesOf(id: String): List<Pair<String, String>> =
        groupOf(id)?.modes?.filter { it.first == id || it.first !in SettingsStore.current.hidden }?.takeIf { it.size > 1 } ?: emptyList()

    /** A row of an open folder: the modem it shows and picks, and the settings to switch between (id -> title; empty: only one). */
    class ModemRow(val modem: ModemChoice, val modes: List<Pair<String, String>>)

    /** The rows of an open folder: a group's modems in one, at the place of its fastest. It shows the chosen one, else
     *  the folder's last choice, else the usual one. One hidden in Settings is not in the switch. */
    fun rows(f: ModemFolder): List<ModemRow> {
        val done = HashSet<ModeGroup>()
        return f.modems.mapNotNull { m ->
            val g = groupOf(m.id) ?: return@mapNotNull ModemRow(m, emptyList())
            if (!done.add(g)) return@mapNotNull null
            val modes = g.modes.filter { (id, _) -> f.modems.any { it.id == id } }
            val id = listOf(TxModel.modem, f.chosen.id).firstOrNull { x -> modes.any { it.first == x } } ?: modes.first().first
            ModemRow(f.modems.first { it.id == id }, if (modes.size > 1) modes else emptyList())
        }
    }

    /** The channel folder of a Phonon modem: every audible FSK and narrow = Radio, every
     *  ultra (its FSK too) = Ultrasound, all that goes through the air (air, extreme, room with its FSK) = Close range: the
     *  Room folder is gone (the author, 2026-12-30). */
    private fun channelOf(id: String): String = CoreModems.facts(id)?.place ?: "close"

    /** The modulation folder of a Phonon modem ("air-1024qam-lo64" -> 1024QAM, by its main one). */
    private fun modulationFolderOf(id: String): String = when {
        isFsk(id) -> "FSK"
        isRepeated(id) -> REPEATED
        CoreModems.kind(id) == ModemKind.ANALOG -> "Analog"
        else -> modulationOf(id)
    }

    /** The Settings keys of the folders a modem is in: both Phonon groupings (so switching
     *  the grouping finds the last choice too), or its SSTV family; none for ML. */
    internal fun folderKeys(m: ModemChoice): List<String> = when (m.family) {
        "digital" -> listOf("ch:" + channelOf(m.id), "mod:" + modulationFolderOf(m.id))
        "sstv" -> listOf("sstv:" + m.group)
        else -> emptyList()
    }

    /** The folders of a tab, or null for a flat list (ML, ★). Hidden modems leave them; a
     *  folder with nothing left is not shown. */
    fun folders(tab: String, s: Settings = SettingsStore.current): List<ModemFolder>? {
        val visible = modems.filter { it.family == tab && it.id !in s.hidden }
        val groups: List<Pair<String, String>> = when (tab) {
            "digital" -> if (s.groupByModulation) modulationFolders.map { "mod:$it" to it }
                         else channelFolders.map { (k, t) -> "ch:$k" to t }
            "sstv" -> visible.map { it.group }.distinct().map { "sstv:$it" to it }
            else -> return null
        }
        return groups.mapNotNull { (key, title) ->
            val inIt = visible.filter { key in folderKeys(it) }
            if (inIt.isEmpty()) return@mapNotNull null
            val want = s.folderModems[key] ?: channelDefaults[key]
            // (a last choice that has moved to another folder: this one's default again)
            ModemFolder(key, title, inIt, inIt.firstOrNull { it.id == want } ?: inIt.firstOrNull { it.id == channelDefaults[key] } ?: inIt.first())
        }
    }

    /** In an open folder, the lines that set a block of modes apart: the modem a line goes above
     *  -> its title. "FSK" (the author, 2026-12-17) and "QPSK ×N" (the author, 2026-12-25): the
     *  first of its kind after another kind; none when the folder holds one kind only (by
     *  modulation each kind has its own folder). [modems] keeps each kind together. */
    fun blockTitles(f: ModemFolder): Map<String, String> =
        listOf<Pair<String, (String) -> Boolean>>(REPEATED to ::isRepeated, "FSK" to ::isFsk).mapNotNull { (title, of) ->
            val i = f.modems.indexOfFirst { of(it.id) }
            if (i > 0) f.modems[i].id to title else null
        }.toMap()

    /** The folder the user opened (its modes listed to choose from); null = all closed, as
     *  after a start. */
    var openedFolder by mutableStateOf<String?>(null)

    /** The open folder of [folders], if it is one of them. */
    fun openFolder(folders: List<ModemFolder>): String? = openedFolder?.takeIf { k -> folders.any { it.key == k } }

    /** A tap on a folder's row (the author, 2026-12-10): a folder that does not hold the
     *  modem picks its last chosen one; the folder holding it (filled) opens; an open one
     *  closes. One open at a time. */
    fun clickFolder(f: ModemFolder, open: Boolean) {
        when {
            open -> openedFolder = null
            f.modems.any { it.id == TxModel.modem } -> openedFolder = f.key
            else -> { openedFolder = null; pickFolder(f) }
        }
    }

    /** A modem's name in its folder's row, without what the folder's title already says
     *  (the author: "4096QAM  Room", "Radio  16QAM"): by channel the modulation, by
     *  modulation the profile, in an SSTV family the mode ("PD" -> "120"). */
    fun nameInFolder(f: ModemFolder, m: ModemChoice): String {
        val id = m.id
        liveNameNow(id)?.let { return it }
        groupOf(id)?.takeIf { !f.key.startsWith("sstv:") }?.let { g ->
            val base = if (f.key.startsWith("ch:")) g.byChannel else g.byModulation
            return if (id == g.modes[0].first) base else base + " · " + tr(g.modes.first { it.first == id }.second)
        }
        return when {
            f.key.startsWith("ch:") -> when {
                isFsk(id) -> fskName(id, prefix = "")
                CoreModems.kind(id) == ModemKind.ANALOG -> tr("Analog")
                isRepeated(id) -> "QPSK ×" + id.substringAfter("-x")
                // (beside air's of the same density: the name says which one it is)
                else -> modemParts(id).let { p -> (listOf(p[1].uppercase()) + listOf("eXtreme").filter { isExtreme(id) } + p.drop(2)).joinToString(" ") }
            }
            f.key.startsWith("mod:") -> if (isFsk(id)) fskName(id, prefix = "Ultra ")
                else if (isRepeated(id)) (if (channelOf(id) == "ultra") "Ultra ×" else "Room ×") + id.substringAfter("-x") else modemParts(id).let { p ->
                // (one ultrasonic modem of each density is in the lists: "ultra room" says no more than "ultra")
                (listOf(if (isExtreme(id)) "eXtreme" else p[0].removeSuffix(" room").replaceFirstChar { it.uppercase() }) + p.drop(2).filter { it != "analog" }).joinToString(" ")
            }
            else -> m.listName.removePrefix(m.group).trim().trimStart('-').ifEmpty { m.listName }
        }
    }

    /** The modem chosen last time (Settings.lastModem) and its tab, at the app's start; all
     *  folders closed. A modem that is gone or hidden leaves the default. */
    fun restoreModem(s: Settings = SettingsStore.current) {
        val m = modems.firstOrNull { it.id == s.lastModem && it.id !in s.hidden } ?: return
        TxModel.modem = m.id
        TxModel.family = m.family
        openedFolder = null
    }

    /** A click on a folder: its last chosen modem, or, when that one cannot carry the
     *  content (the analog line scan and a file), the fastest one in it that can. Never an extreme one: it passes only
     *  with the phone at the speaker, so it is taken only when the user takes it. */
    fun pickFolder(f: ModemFolder) {
        val m = f.chosen.takeIf { TxModel.canCarry(it.id) } ?: f.modems.firstOrNull { TxModel.canCarry(it.id) && !isExtreme(it.id) } ?: return
        pick(m.id)
    }

    private fun keys(id: String): List<String> = modems.firstOrNull { it.id == id }?.let(::folderKeys).orEmpty()

    /** The modems whose time on air a tab shows: a flat list's all, of folders the open
     *  one's (the one holding the modem) and each closed one's chosen. */
    fun airtimeList(tab: String, s: Settings = SettingsStore.current): List<ModemChoice> {
        val fs = folders(tab, s) ?: return modems.filter {
            if (tab == "fav") it.id in s.favourites else it.family == tab && it.id !in s.hidden
        }
        val open = openFolder(fs)
        return fs.flatMap { f -> if (f.key == open) f.modems else listOf(f.chosen) }
    }

    /** The user chose [id] (a list, the recent row, the channel test): it becomes the modem
     *  and is remembered for the recent row. Not in the [modem] setter: the app also sets
     *  the modem itself (a file falls back to the last modem that carries one), and that is
     *  no choice of the user's. */
    fun pick(id: String) {
        TxModel.modem = id
        // a modem chosen elsewhere (the recent row, another folder): the open folder closes
        // unless it holds it
        if (openedFolder != null && keys(id).none { it == openedFolder }) openedFolder = null
        val s = SettingsStore.current
        // its folders remember it (a click on the folder picks it again), the app the modem
        val fresh = keys(id).filter { s.folderModems[it] != id }
        if (fresh.isEmpty() && s.lastModem == id && s.recentUse.firstOrNull() == id && id in s.recentModems) return    // nothing to save
        SettingsStore.update { it.copy(recentModems = placeRecent(it.recentModems, it.recentUse, id),
            recentUse = (listOf(id) + (it.recentUse - id)).take(RECENT_SLOTS * 2),
            folderModems = it.folderModems + fresh.associateWith { id }, lastModem = id) }
    }

    /** The row's places after choosing [id]: a modem already there keeps its place; a new
     *  one takes the first free place, or, all [RECENT_SLOTS] taken, the place of the one
     *  used longest ago ([use]: newest first; a place's modem missing from it counts as the
     *  oldest). Places, not an order: the row never moves under the finger. */
    internal fun placeRecent(slots: List<String>, use: List<String>, id: String): List<String> {
        if (id in slots) return slots
        if (slots.size < RECENT_SLOTS) return slots + id
        val oldest = slots.maxBy { s -> use.indexOf(s).let { if (it < 0) Int.MAX_VALUE else it } }
        return slots.map { if (it == oldest) id else it }
    }

    /** The recent row (Transmit, phone and tablet): the remembered modems in their places,
     *  those that still exist and are not hidden; empty when Settings turn the row off. A
     *  modem that cannot carry the content now stays in its place, greyed (canCarry). */
    fun recentChoices(): List<ModemChoice> {
        val s = SettingsStore.current
        if (!s.recentRow) return emptyList()
        return s.recentModems.filter { it !in s.hidden }
            .mapNotNull { id -> modems.firstOrNull { it.id == id } }.take(RECENT_SLOTS)
    }

    /** A modem's name while it carries live video ("Live 16QAM"): the same modem, but a mode of its own on air (DECISIONS E17). */
    fun liveName(id: String): String = "Live " + modulationOf(id) + modemParts(id).drop(2).joinToString("") { " $it" } +
        (groupOf(id)?.modes?.drop(1)?.firstOrNull { it.first == id }?.let { " · " + tr(it.second) } ?: "")

    /** [liveName] on the Live tab, for the modems that can; else null. */
    internal fun liveNameNow(id: String): String? = if (TxModel.content == "camera" && CameraModel.fits?.contains(id) == true) liveName(id) else null
}
