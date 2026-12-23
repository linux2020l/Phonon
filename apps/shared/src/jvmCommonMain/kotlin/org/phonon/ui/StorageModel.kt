package org.phonon.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import java.io.File
import java.io.RandomAccessFile

/** What the receiver knew about a saved item (Storage shows it): written beside it, in
 *  `<received>/.meta/<name>.json`, when it is saved. An item without one is still listed. */
@Serializable
data class ItemMeta(
    /** picture, message, file, voice */
    val kind: String = "",
    val complete: Boolean = true,
    /** parts received of [n] (a partial picture) */
    val parts: Int? = null,
    val n: Int? = null,
    /** the receiver's line: modem, FEC ("air-16qam, LDPC 2/3 ...") or "SSTV Robot 36" */
    val line: String = "",
    val snrDb: Double? = null,
    /** a signed item: who and the check ("trusted", "unknown", "changed", ...) */
    val signer: String = "",
    val signature: String = "",
)

/**
 * The Storage tab's data (the author, 2026-12-20): what was received (the received folder)
 * and what was recorded (the WAV folder). Read off the UI thread ([refresh]); the lists
 * are Compose state, set on the UI thread. The folders are the ones Settings names, so the
 * tab shows what the user sees in Explorer / the Files app.
 */
object StorageModel {
    enum class Kind(val label: String) { Picture("Pictures"), Message("Messages"), File("Files"), Voice("Voice") }
    enum class Sort(val label: String) { Newest("Newest"), Oldest("Oldest"), Largest("Largest") }

    data class Item(val file: File, val kind: Kind, val time: Long, val bytes: Long, val meta: ItemMeta?) {
        val name: String get() = file.name
        /** a partial picture: its own name says so even without the .meta file */
        val complete: Boolean get() = meta?.complete ?: !name.contains("_partial")
        /** parts received in % (a partial one with a .meta), else null */
        val percent: Int? get() = meta?.let { m -> if (!m.complete && (m.n ?: 0) > 0) 100 * (m.parts ?: 0) / m.n!! else null }
    }

    data class Recording(val file: File, val time: Long, val bytes: Long, val seconds: Double?)

    var received by mutableStateOf<List<Item>>(emptyList())
        private set
    var recordings by mutableStateOf<List<Recording>>(emptyList())
        private set
    /** "To send" (step b): files kept for a later transmission, in [outboxDir]. */
    var outbox by mutableStateOf<List<Item>>(emptyList())
        private set

    /** The To send folder. Tests point [outboxOverride] at a temp folder, so they never write
     *  into the user's data. */
    @Volatile var outboxOverride: File? = null
    val outboxDir: File get() = outboxOverride ?: File(org.phonon.app.appDataDir(), "outbox")
    /** a line for the screen: what an action did, or why it could not */
    var note by mutableStateOf("")
    var noteBad by mutableStateOf(false)

    private val json = Json { ignoreUnknownKeys = true; encodeDefaults = false }
    private val ui = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private val worker = org.phonon.app.LatestWorker("storage")

    /** Reads both folders again (a thread of its own; a newer call replaces a waiting one). */
    fun refresh(receivedDir: File = RxModel.receivedDir, recordDir: File = RxModel.recordDir, sendDir: File = outboxDir) {
        worker.submit {
            val r = scanReceived(receivedDir)
            val w = scanRecordings(recordDir)
            val o = scanOutbox(sendDir)
            ui.launch { received = r; recordings = w; outbox = o }
        }
    }

    fun say(text: String, bad: Boolean = false) { note = text; noteBad = bad }

    /** One thread for the actions that copy (Save to gallery: up to 100 MB), a short queue:
     *  more taps than it holds are refused with a line, never queued without end. */
    private val actions = java.util.concurrent.ThreadPoolExecutor(1, 1, 30, java.util.concurrent.TimeUnit.SECONDS,
        java.util.concurrent.ArrayBlockingQueue(4)) { r -> Thread(r, "storage-action").apply { isDaemon = true } }
        .apply { allowCoreThreadTimeOut(true) }

    /** [job] off the UI thread; its line (or its error) said on the screen, or given to
     *  [report] (the Transmit screen shows it on its own line). The lists are read again
     *  after it (a copy into To send changes them). */
    fun act(report: (String, Boolean) -> Unit = ::say, job: () -> String) {
        try {
            actions.execute {
                val r = runCatching(job)
                ui.launch {
                    r.onSuccess { report(it, false) }.onFailure { report(it.message ?: it.toString(), true) }
                    refresh()
                }
            }
        } catch (e: java.util.concurrent.RejectedExecutionException) {
            say(tr("Busy: wait for the last action to finish"), bad = true)
        }
    }

    // --- the .meta files ---

    fun metaFile(dir: File, name: String) = File(File(dir, ".meta"), "$name.json")

    /** Beside a saved item; a failure only loses what Storage shows about it (logged). */
    fun writeMeta(dir: File, name: String, meta: ItemMeta) {
        runCatching {
            val f = metaFile(dir, name)
            f.parentFile.mkdirs()
            f.writeText(json.encodeToString(ItemMeta.serializer(), meta))
        }.onFailure { org.phonon.app.AppLog.error("storage meta", it) }
    }

    private fun readMeta(dir: File, name: String): ItemMeta? {
        val f = metaFile(dir, name)
        if (!f.isFile || f.length() > 64_000) return null        // (not ours if that big)
        return runCatching { json.decodeFromString(ItemMeta.serializer(), f.readText()) }.getOrNull()
    }

    // --- reading the folders ---

    private val PICTURE = setOf("webp", "png", "jpg", "jpeg", "gif", "bmp", "heic", "heif", "tif", "tiff")
    private val VOICE = setOf("opus", "ogg", "oga", "m4a", "mp3", "aac")

    /** Whether a received file may be given to the system's player: by its NAME, which the sender
     *  chose. "Open" on a PC runs a script as gladly as it plays a sound, so only the two endings a
     *  voice message has (audit a2-1). */
    fun canPlay(name: String): Boolean = name.substringAfterLast('.', "").lowercase() in setOf("opus", "ogg")

    /** The meta's kind, else by the name: a picture, a voice message, a text (.txt) or a file. */
    fun kindOf(name: String, meta: ItemMeta?): Kind = when (meta?.kind) {
        "picture" -> Kind.Picture
        "message" -> Kind.Message
        "voice" -> Kind.Voice
        "file" -> Kind.File
        else -> when (name.substringAfterLast('.', "").lowercase()) {
            in PICTURE -> Kind.Picture
            in VOICE -> Kind.Voice
            "txt" -> Kind.Message
            else -> Kind.File
        }
    }

    private val DATED = Regex("^\\d{4}-\\d{2}-\\d{2}_\\d{2}-\\d{2}-\\d{2}_(.+)$")
    private val OWN_PICTURE = Regex("(_complete|_partial_\\d+of\\d+)( \\(\\d+\\))?\\.\\w+$|^sstv-")

    /**
     * What a card calls an item. The receiver's own names are a date, a size and a modem, all
     * of which stand on the lines below, so the name was only cut in the middle: a picture, a
     * message and a voice message are called by their kind instead. A file's name came over
     * the air: it is shown, without the date put in front. Any other name (the user's own
     * file) stays as it is. An opened card shows the whole file name.
     */
    fun title(name: String, kind: Kind): String {
        val rest = DATED.find(name)?.groupValues?.get(1) ?: return name
        return when {
            kind == Kind.Picture && OWN_PICTURE.containsMatchIn(rest) -> tr("Picture")
            kind == Kind.Message && rest.startsWith("message") -> tr("Message")
            kind == Kind.Voice && rest.startsWith("voice_") -> tr("Voice")
            else -> rest
        }
    }

    /** The received folder's files (not its hidden ones: .meta, a half-written ".tmp"). */
    fun scanReceived(dir: File): List<Item> =
        (dir.listFiles() ?: emptyArray()).filter { it.isFile && !it.name.startsWith(".") }.map { f ->
            val meta = readMeta(dir, f.name)
            Item(f, kindOf(f.name, meta), f.lastModified(), f.length(), meta)
        }.sortedByDescending { it.time }

    /** The To send folder: the same kind of list; no .meta (a kept file is told by its extension). */
    fun scanOutbox(dir: File): List<Item> =
        (dir.listFiles() ?: emptyArray()).filter { it.isFile && !it.name.startsWith(".") }.map { f ->
            Item(f, kindOf(f.name, null), f.lastModified(), f.length(), null)
        }.sortedByDescending { it.time }

    /** [name] made safe as a file name (no folder parts, no characters Windows refuses). */
    fun safeName(name: String): String {
        val n = name.substringAfterLast('/').substringAfterLast('\\').replace(Regex("[<>:\"|?*\\u0000-\\u001f]"), "_").trim().trimStart('.')
        return shortName(n).ifEmpty { "file" }
    }

    /** At most 120 characters and 200 bytes of UTF-8, the extension kept (the core's safe_name): Android takes
     *  names up to 255 bytes, a date and "(1)" come on top. */
    private fun shortName(n: String): String {
        val dot = n.lastIndexOf('.')
        val ext = if (dot > 0 && n.length - dot - 1 in 1..10) n.substring(dot) else ""
        val stem = StringBuilder()
        var bytes = ext.toByteArray().size
        var chars = ext.length
        for (c in n.dropLast(ext.length).codePoints().toArray()) {
            val s = String(Character.toChars(c))            // (a character outside the BMP is never cut in two)
            bytes += s.toByteArray().size
            if (++chars > 120 || bytes > 200) return stem.trimEnd(' ', '.').toString() + ext
            stem.append(s)
        }
        return n
    }

    /** A file in [dir] that does not exist yet: [name], else "name (1).ext", "name (2).ext", ... */
    fun freeFile(dir: File, name: String): File {
        var f = File(dir, name)
        val dot = name.lastIndexOf('.')
        val base = if (dot > 0) name.substring(0, dot) else name
        val ext = if (dot > 0) name.substring(dot) else ""
        var i = 1
        while (f.exists()) { f = File(dir, "$base ($i)$ext"); i++ }
        return f
    }

    /** Puts [bytes] into To send as [name], never over a file there; the name it got. */
    fun keep(name: String, bytes: ByteArray, dir: File = outboxDir): String {
        dir.mkdirs()
        val f = freeFile(dir, safeName(name))
        org.phonon.app.writeWhole(f, bytes)             // (never seen half-written, and not left so by a killed app)
        return f.name
    }

    /** A copy of [src] in To send (kept under its own name, never over a file there). */
    fun copyToOutbox(src: File, dir: File = outboxDir): String {
        dir.mkdirs()
        val f = freeFile(dir, safeName(src.name))
        // under a hidden name first, then renamed: the lists skip names with a dot in front, so
        // a half-copied file is never shown or queued (a test caught an empty one)
        val part = File(dir, ".copy_" + f.name)
        src.copyTo(part, overwrite = true)
        if (!part.renameTo(f)) { part.delete(); throw java.io.IOException("cannot create ${f.name}") }
        return f.name
    }

    /**
     * "Add" on To send (the author, 2026-12-21): the user's own files from the gallery / the
     * file dialog. Several at once where the platform's picker allows ([UiHooks.openFiles]),
     * else one. Each is copied (off the UI thread, through [act]) under its own name, never over
     * a file there, and a file over [IncomingContent.MAX_BYTES] is refused with its name.
     */
    fun addFromPicker() {
        val many = UiHooks.openFiles
        if (many != null) many("*/*") { items -> if (items.isNotEmpty()) addItems(items) }
        else UiHooks.openFile("*/*") { b, n ->
            if (b != null) addItems(listOf(Incoming.Item(n ?: "file", b.size.toLong()) { b.inputStream() }))
        }
    }

    private fun addItems(items: List<Incoming.Item>, dir: File = outboxDir) = act {
        val bad = ArrayList<String>()
        var done = 0
        for (it in items) runCatching { copyIntoOutbox(it, dir) }.onSuccess { done++ }.onFailure { e -> bad.add(e.message ?: it.name) }
        if (done == 0 && bad.isNotEmpty()) throw Exception(bad.first())
        trf("Added to To send: %d", done) + if (bad.isEmpty()) "" else " (" + bad.joinToString("; ") + ")"
    }

    /** One picked item into [dir]: a stream copy (never the whole file in memory) under a hidden
     *  name first, then renamed (as [copyToOutbox]); more than [IncomingContent.MAX_BYTES]: refused. */
    fun copyIntoOutbox(item: Incoming.Item, dir: File = outboxDir): String {
        if (item.size > IncomingContent.MAX_BYTES) throw IllegalArgumentException(trf("%s is larger than 100 MB: it cannot be sent", item.name))
        dir.mkdirs()
        val f = freeFile(dir, safeName(item.name))
        val part = File(dir, ".copy_" + f.name)
        try {
            item.open().use { input ->
                part.outputStream().use { out ->
                    val buf = ByteArray(65536)
                    var total = 0L
                    while (true) {
                        val n = input.read(buf)
                        if (n < 0) break
                        total += n
                        if (total > IncomingContent.MAX_BYTES) throw IllegalArgumentException(trf("%s is larger than 100 MB: it cannot be sent", item.name))
                        out.write(buf, 0, n)
                    }
                }
            }
            if (!part.renameTo(f)) throw java.io.IOException("cannot create ${f.name}")
        } finally { part.delete() }
        return f.name
    }

    /** [f] as something the Transmit screen can take (read only when it is used). */
    fun incoming(f: File) = Incoming.Item(f.name, f.length()) { f.inputStream() }

    fun scanRecordings(dir: File): List<Recording> =
        (dir.listFiles() ?: emptyArray()).filter { it.isFile && it.name.lowercase().endsWith(".wav") }
            .map { Recording(it, it.lastModified(), it.length(), wavSeconds(it)) }
            .sortedByDescending { it.time }

    /**
     * A WAV's length from its header: the "fmt " chunk's byte rate and the "data" chunk's
     * size. A recording still being written (or cut off) says 0 or 0xFFFFFFFF there: then
     * the bytes the file holds after the header. Null: not a WAV this reads.
     */
    fun wavSeconds(f: File): Double? = runCatching {
        RandomAccessFile(f, "r").use { raf ->
            fun u32(): Long { val b = ByteArray(4); raf.readFully(b); return (b[0].toLong() and 255) or ((b[1].toLong() and 255) shl 8) or
                ((b[2].toLong() and 255) shl 16) or ((b[3].toLong() and 255) shl 24) }
            fun tag(): String { val b = ByteArray(4); raf.readFully(b); return String(b, Charsets.US_ASCII) }
            if (tag() != "RIFF") return@use null
            u32()
            if (tag() != "WAVE") return@use null
            var byteRate = 0L
            // the chunks in turn (at most 16: a WAV has a few; a broken header must not loop)
            repeat(16) {
                if (raf.filePointer + 8 > raf.length()) return@use null
                val id = tag()
                val size = u32()
                when (id) {
                    "fmt " -> {
                        val start = raf.filePointer
                        raf.seek(start + 8)
                        byteRate = u32()
                        raf.seek(start + size + (size and 1))
                    }
                    "data" -> {
                        if (byteRate <= 0) return@use null
                        val left = raf.length() - raf.filePointer
                        val bytes = if (size == 0L || size == 0xFFFFFFFFL || size > left) left else size
                        return@use bytes.toDouble() / byteRate
                    }
                    else -> raf.seek(raf.filePointer + size + (size and 1))
                }
            }
            null
        }
    }.getOrNull()

    // --- the list on screen ---

    /** [kind] null: all; [partialOnly]: only the incomplete ones (the Partial chip). */
    fun shown(items: List<Item>, kind: Kind?, sort: Sort, partialOnly: Boolean = false): List<Item> {
        val k = items.filter { (kind == null || it.kind == kind) && (!partialOnly || !it.complete) }
        return when (sort) {
            Sort.Newest -> k.sortedByDescending { it.time }
            Sort.Oldest -> k.sortedBy { it.time }
            Sort.Largest -> k.sortedByDescending { it.bytes }
        }
    }

    /** The item and its .meta file; false: it could not be removed (it is still there). */
    fun delete(f: File): Boolean {
        if (f.exists() && !f.delete()) return false
        metaFile(f.parentFile ?: return true, f.name).delete()
        return true
    }

    // --- the recordings' size limit (Settings: keepRecordingsGb) ---

    /**
     * Which recordings to delete so the total fits [limitBytes]: the OLDEST first, never [keep]
     * (the file being written now) and never one modified within the last minute of [nowMs]
     * (a recording still being finished, or one the user just made). [limitBytes] <= 0: no
     * limit, nothing. Pure: the caller deletes (and the total counts every file, [keep] too).
     */
    fun overLimit(files: List<Recording>, limitBytes: Long, keep: File?, nowMs: Long): List<File> {
        if (limitBytes <= 0) return emptyList()
        var total = files.sumOf { it.bytes }
        val out = ArrayList<File>()
        for (r in files.sortedBy { it.time }) {
            if (total <= limitBytes) break
            if (r.file == keep || r.time > nowMs - 60_000) continue
            out.add(r.file)
            total -= r.bytes
        }
        return out
    }

    private val trimmer = org.phonon.app.LatestWorker("recordings-trim")

    /** Trims the WAV folder to [limitGb] when a live recording starts: on a thread of its own
     *  (a folder of many large files must not be walked on the UI thread). [deleted]: how
     *  many went, told on that thread. */
    fun trimRecordings(dir: File, limitGb: Int, keep: File?, deleted: (Int) -> Unit = {}) {
        if (limitGb <= 0) return
        trimmer.submit {
            val n = trimNow(dir, limitGb, keep).size
            if (n > 0) { deleted(n); refresh() }
        }
    }

    /** A file the recorder made and nobody renamed (RxModel.newWav): only these are counted
     *  and deleted by the limit. A "Save WAV" file, a recording given a name and any other
     *  sound in that folder are the user's own (audit a4-3: the limit deleted them). */
    fun isLive(name: String) = Regex("""live_\d{8}_\d{6}(_\d+)?\.wav""").matches(name)

    /** The work of [trimRecordings] on the calling thread; the files it deleted. Each is logged. */
    fun trimNow(dir: File, limitGb: Int, keep: File?, nowMs: Long = System.currentTimeMillis()): List<File> {
        if (limitGb <= 0) return emptyList()
        // (only the sizes and times: the headers are not read)
        val files = (dir.listFiles() ?: emptyArray()).filter { it.isFile && isLive(it.name) }
            .map { Recording(it, it.lastModified(), it.length(), null) }
        val gone = ArrayList<File>()
        for (f in overLimit(files, limitGb * 1_000_000_000L, keep, nowMs)) {
            if (f.delete()) { gone.add(f); org.phonon.app.AppLog.event("recordings over the $limitGb GB limit: deleted ${f.name}") }
            else org.phonon.app.AppLog.event("recordings over the $limitGb GB limit: cannot delete ${f.name}")
        }
        return gone
    }

    // --- names and times ---

    private val LIVE = Regex("""^live_(\d{4})(\d{2})(\d{2})_(\d{2})(\d{2})(\d{2})""")

    /** When a recording STARTED: from its name live_YYYYMMDD_HHMMSS (the recorder made it when
     *  listening began), else the file's last write minus its length (the file's time is its end). */
    fun recordingStart(name: String, mtime: Long, seconds: Double?): Long {
        LIVE.find(name)?.let { m ->
            val v = m.groupValues.drop(1).map { it.toInt() }
            runCatching {
                return java.time.LocalDateTime.of(v[0], v[1], v[2], v[3], v[4], v[5])
                    .atZone(java.time.ZoneId.systemDefault()).toInstant().toEpochMilli()
            }
        }
        return mtime - ((seconds ?: 0.0) * 1000).toLong()
    }

    /**
     * The receiver's line as Storage shows it: the modem and the code only (the author,
     * 2026-12-21: the rest is noise there). "air-16qam, LDPC 2/3, depth 4; 3 preambles, ..."
     * -> "air-16qam · LDPC 2/3"; "SSTV Robot 36" stays. Done when shown, so items saved
     * before this read the same.
     */
    fun shortLine(line: String): String {
        if (line.startsWith("SSTV")) return line.substringBefore(',').trim()
        val parts = line.substringBefore(';').split(',').map { it.trim() }
        return listOfNotNull(parts.firstOrNull()?.takeIf { it.isNotEmpty() },
            parts.getOrNull(1)?.takeIf { it.startsWith("LDPC") }).joinToString(" · ")
    }

    /** "1920×1080" */
    fun dims(s: Pair<Int, Int>): String = "${s.first}×${s.second}"

    /** "2.4 MB", "830 kB", "120 B". */
    fun size(bytes: Long): String = when {
        bytes >= 1_000_000_000 -> String.format(java.util.Locale.US, "%.1f GB", bytes / 1e9)
        bytes >= 1_000_000 -> String.format(java.util.Locale.US, "%.1f MB", bytes / 1e6)
        bytes >= 1_000 -> "${bytes / 1000} kB"
        else -> "$bytes B"
    }

    /** "3:07", "1:02:40". */
    fun duration(s: Double): String {
        val t = s.toLong()
        return if (t >= 3600) String.format(java.util.Locale.US, "%d:%02d:%02d", t / 3600, t / 60 % 60, t % 60)
        else String.format(java.util.Locale.US, "%d:%02d", t / 60, t % 60)
    }
}
