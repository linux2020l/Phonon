package org.phonon.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import org.phonon.app.AppLog
import org.phonon.app.appDataDir
import java.io.File
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit

/** A line of a talk as `talk.jsonl` keeps it, one JSON a line. A line that changed is written again under the same
 *  number, and the last one counts: a file only grows at its end, so nothing in it is lost if the app dies. */
@Serializable
internal data class KeptLine(
    val n: Long,
    val kind: String = "",
    val mine: Boolean = false,
    val text: String = "",
    val at: Long = 0,
    val id: Int = -1,
    val state: String = "",
    val why: String = "",
    val modem: String = "",
    val size: List<Int> = listOf(0, 0),
    /** a file in the talk's folder: its name */
    val file: String = "",
    /** ours, not delivered yet: what it is made from again, in the talk's folder too; a picture: how */
    val source: String = "",
    val form: PicForm = PicForm(),
    val gone: Boolean = false,
    val air: Int = -1,
    val re: Long = 0,
    val edited: Boolean = false,
    val mark: Int = -1,
    val own: Boolean = true,
    /** how it came: its packets, [LinkLine.map] */
    val of: Int = 0,
    val map: String = "",
)

/** What was said with one partner, in all the links with them: their name, the lines, the folder with the pictures and files. */
class Talk internal constructor(name: String, val dir: File) {
    /** as the partner writes it itself (the same one in other letters' case) */
    var name by mutableStateOf(name)
        internal set
    /** the newest [Talks.SHOWN_MAX] of them */
    val lines = mutableStateListOf<LinkLine>()
    /** the last link's ladder (LinkModel.RADIO, AIR, ULTRA): the next call goes the same way */
    var way by mutableStateOf<Int?>(null)
        internal set
    /** typed and not sent yet: it stays when the user looks at another talk */
    var typed by mutableStateOf("")
    /** the message that what is typed answers, or changes (one of the two) */
    var answers by mutableStateOf<LinkLine?>(null)
    var edits by mutableStateOf<LinkLine?>(null)
    /** the last line that says something; for the list of talks */
    val last: LinkLine? get() = lines.lastOrNull { !it.note && !it.hidden } ?: lines.lastOrNull { !it.hidden }
    /** The message with number [key], ours or the partner's: the numbers come round again, the last one is meant. */
    internal fun named(key: Int, mine: Boolean) = if (key < 0) null else lines.lastOrNull { it.mine == mine && it.key == key && !it.hidden && !it.note }
    /** the messages chosen to be taken away or copied together: their numbers; empty: nobody chooses */
    var chosen by mutableStateOf(emptySet<Long>())
    val at: Long get() = lines.lastOrNull()?.at ?: 0
}

/**
 * The talks (the author, 2026-12-25: "as in Telegram", and an old one goes on without typing anything): one for each
 * partner, in `talks/` of the app's folder, a folder each: `talk.jsonl` and the pictures and files. Plain text, as the
 * received files are.
 *
 * The lists change on the UI thread only; the disk is written by one thread of its own, in order.
 */
object Talks {
    /** Lines a talk shows (the file keeps all). */
    const val SHOWN_MAX = 500
    /** Pictures a talk holds in memory, ~2 MB each (LinkModel.PHOTO_PX): about what a screen shows; the others are read from their files. */
    private const val PHOTOS_KEPT = 4
    private const val FILE = "talk.jsonl"
    private val json = Json { ignoreUnknownKeys = true; encodeDefaults = false }

    /** (a test has its own) */
    internal var root: () -> File = { File(appDataDir(), "talks") }

    /** The newest first. */
    val all = mutableStateListOf<Talk>()
    var loaded by mutableStateOf(false)
        private set

    /** One thread. A full queue makes the caller write itself: later, never lost and never endless. */
    private val disk = ThreadPoolExecutor(1, 1, 30, TimeUnit.SECONDS, ArrayBlockingQueue(500), { r -> Thread(r, "talks").apply { isDaemon = true } },
        ThreadPoolExecutor.CallerRunsPolicy()).apply { allowCoreThreadTimeOut(true) }

    /** Reads what is kept, once; [then] on the UI thread. */
    fun load(then: () -> Unit = {}) {
        if (loaded) return then()
        val dir = root()
        disk.execute {
            val read = dir.listFiles { f -> f.isDirectory }.orEmpty().mapNotNull { d ->
                runCatching { read(d) }.onFailure { AppLog.error("talk", it) }.getOrNull()
            }
            RxModel.post {
                if (!loaded) {
                    // (one begun meanwhile stays)
                    for ((t, lines) in read) {
                        val here = find(t.name) ?: t.also(all::add)
                        here.lines.addAll(0, lines.filter { l -> here.lines.none { it.n == l.n } })
                        if (here.way == null) here.way = t.way
                    }
                    all.sortByDescending { it.at }
                    loaded = true
                }
                then()
            }
        }
    }

    /** Forget what is in memory (a test's folder is another one). */
    internal fun reset() { all.clear(); loaded = false }

    /** Everything asked for so far is on the disk (a test reads it). */
    internal fun written() = disk.submit {}.get()

    private fun read(d: File): Pair<Talk, List<LinkLine>>? {
        val f = File(d, FILE)
        if (!f.isFile) return null
        val kept = LinkedHashMap<Long, KeptLine>()
        var name = ""
        var way: Int? = null
        f.useLines { all ->
            for (s in all) {
                // (the last one may be cut short: the app died while writing it)
                val k = runCatching { json.decodeFromString(KeptLine.serializer(), s) }.getOrNull() ?: continue
                when {
                    k.kind == "name" -> name = k.text
                    k.kind == "way" -> way = k.id
                    k.gone -> kept.remove(k.n)
                    else -> kept[k.n] = k
                }
            }
        }
        if (name.isEmpty()) return null
        return Talk(name, d).also { it.way = way } to kept.values.toList().takeLast(SHOWN_MAX).map { line(it, d) }
    }

    private fun line(k: KeptLine, dir: File): LinkLine {
        fun path(name: String) = if (name.isEmpty()) "" else File(dir, File(name).name).path
        return LinkLine(k.n, k.kind, k.mine, k.text, k.at, k.id, k.state, k.why, modem = k.modem, size = k.size, file = path(k.file),
            source = path(k.source), form = k.form, air = k.air, re = k.re, edited = k.edited, mark = k.mark, own = k.own, of = k.of, map = k.map)
    }

    fun same(a: String, b: String) = a.trim().lowercase() == b.trim().lowercase()

    fun find(name: String): Talk? = all.firstOrNull { same(it.name, name) }

    /** The talk with [name], a new one if there is none. */
    fun with(name: String): Talk {
        find(name)?.let { t ->
            if (t.name != name.trim() && name.isNotBlank()) { t.name = name.trim(); write(t, KeptLine(0, "name", text = t.name)) }
            return t
        }
        val t = Talk(name.trim(), folder(name))
        all.add(0, t)
        // (it was on the disk and is not read yet: its name once more does no harm)
        write(t, KeptLine(0, "name", text = t.name))
        return t
    }

    /** The partner's folder: letters and digits of the name as they are, the rest by their code. Upper and lower case
     *  are one name, as the core has it. */
    internal fun folder(name: String): File = File(root(), name.trim().lowercase().map { c ->
        if (c in 'a'..'z' || c in '0'..'9' || c == '-') "$c" else "_%04x".format(c.code)
    }.joinToString("").ifEmpty { "_" })

    internal fun way(t: Talk, kind: Int) {
        if (t.way == kind) return
        t.way = kind
        write(t, KeptLine(0, "way", id = kind))
    }

    /** What of a line is worth keeping: not how far it has got. */
    private fun kept(l: LinkLine) = KeptLine(l.n, l.kind, l.mine, l.text, l.at, if (l.mine) -1 else l.id,
        when (l.state) { "preparing", "sending" -> "waiting"; "coming", "soon" -> "stopped"; else -> l.state }, l.why, l.modem, l.size, File(l.file).name, File(l.source).name, l.form,
        air = l.air, re = l.re, edited = l.edited, mark = l.mark, own = l.own,
        of = if (hasCome(l)) l.of else 0, map = if (hasCome(l)) l.map else "")

    private fun hasCome(l: LinkLine) = l.state == "delivered" || l.state == ""

    internal fun add(t: Talk, l: LinkLine) {
        t.lines.add(l)
        if (t.lines.size > SHOWN_MAX) t.lines.removeAt(0)
        // (a picture that is on the disk need not be in the memory too: the last few only)
        if (l.kind == "picture") t.lines.indices.filter { t.lines[it].picture != null && t.lines[it].file.isNotEmpty() }.dropLast(PHOTOS_KEPT)
            .forEach { t.lines[it] = t.lines[it].copy(picture = null) }
        write(t, kept(l))
        // (the talk just spoken in is the first)
        if (all.firstOrNull() !== t && all.remove(t)) all.add(0, t)
    }

    /** Line [i] of [t] is [l] from now on. */
    internal fun set(t: Talk, i: Int, l: LinkLine) {
        val old = kept(t.lines[i])
        t.lines[i] = l
        if (kept(l) != old) write(t, kept(l))
    }

    /** Lines away for good, with their files. */
    fun remove(t: Talk, l: LinkLine) {
        if (!t.lines.removeAll { it.n == l.n }) return
        write(t, KeptLine(l.n, gone = true))
        disk.execute { listOf(l.file, l.source).filter { it.isNotEmpty() }.forEach { File(it).delete() } }
    }

    /** Lines [gone] away for good, with their files, and out of the talk's file too: what our user takes away is not to be read there. With [all]: every
     *  line but those that are shown now, the ones too old to be shown too. */
    fun erase(t: Talk, gone: Collection<LinkLine>, all: Boolean = false) {
        val ns = gone.mapTo(HashSet()) { it.n }
        t.lines.removeAll { it.n in ns }
        t.chosen -= ns
        val stay = if (all) t.lines.mapTo(HashSet()) { it.n } else null
        disk.execute {
            val f = File(t.dir, FILE)
            if (!f.isFile) return@execute
            try {
                val files = HashSet<String>()
                val used = HashSet<String>()
                val left = StringBuilder()
                f.useLines { lines ->
                    for (s in lines) {
                        val k = runCatching { json.decodeFromString(KeptLine.serializer(), s) }.getOrNull() ?: continue
                        val away = k.kind != "name" && k.kind != "way" && (k.n in ns || stay != null && k.n !in stay)
                        (if (away) files else used) += listOf(k.file, k.source)
                        if (!away) left.append(s).append('\n')
                    }
                }
                org.phonon.app.writeWhole(f, left.toString().toByteArray())
                (files - used).filter { it.isNotEmpty() }.forEach { File(t.dir, File(it).name).delete() }
            } catch (e: java.io.IOException) {
                AppLog.error("talk", e)
                RxModel.post { LinkModel.notKept(e.message ?: "$e") }
            }
        }
    }

    /** The whole talk away, with its pictures and files. */
    fun remove(t: Talk) {
        all.remove(t)
        disk.execute { if (!t.dir.deleteRecursively()) AppLog.error("talk", "not all of it was deleted") }
    }

    private fun write(t: Talk, k: KeptLine) = disk.execute {
        try {
            t.dir.mkdirs()
            File(t.dir, FILE).appendText(json.encodeToString(KeptLine.serializer(), k) + "\n")
        } catch (e: java.io.IOException) {
            AppLog.error("talk", e)
            RxModel.post { LinkModel.notKept(e.message ?: "$e") }
        }
    }

    /** [bytes] as a file of [dir], never over another. Off the UI thread. */
    internal fun save(dir: File, name: String, bytes: ByteArray): File {
        dir.mkdirs()
        return StorageModel.freeFile(dir, StorageModel.safeName(name)).also { org.phonon.app.writeWhole(it, bytes) }
    }

    /** Bytes on the disk. Off the UI thread. */
    fun bytes(t: Talk): Long = t.dir.listFiles().orEmpty().sumOf { it.length() }
}
