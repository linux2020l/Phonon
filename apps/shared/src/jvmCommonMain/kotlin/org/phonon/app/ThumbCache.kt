package org.phonon.app

import androidx.compose.ui.graphics.ImageBitmap
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import java.io.File
import java.security.MessageDigest
import java.util.concurrent.atomic.AtomicInteger

/**
 * A folder of small files with a byte cap, the least recently used leaving first.
 *
 * "Used" is the file's modification time: a hit touches it (at most once a minute, so a
 * list scrolled over again does not write the disk for every card). The total is counted
 * once, then kept up to date; going over [maxBytes] deletes the oldest down to 90 % of it,
 * so the next trim is a few hundred puts away. A write goes under a hidden name and is
 * renamed (a half-written file is never read). The lock is held only for those short file
 * operations; readers read the returned file outside it, and a file trimmed meanwhile is
 * just a miss.
 */
class DiskCache(val dir: File, val maxBytes: Long) {
    private var total = -1L

    /** [ext]: "webp" for a thumb, "dim" for a picture's size (a few bytes beside its thumb). */
    private fun file(key: String, ext: String = "webp"): File {
        require(key.isNotEmpty() && key.all { it.isLetterOrDigit() || it == '_' }) { "bad cache key" }
        require(ext.all { it.isLetterOrDigit() }) { "bad cache extension" }
        return File(dir, "$key.$ext")
    }

    private fun counted(): Long {
        if (total < 0) total = (dir.listFiles() ?: emptyArray()).filter { it.isFile && !it.name.startsWith(".") }.sumOf { it.length() }
        return total
    }

    /** The cached file for [key] (touched), or null. */
    @Synchronized
    fun get(key: String, now: Long = System.currentTimeMillis(), ext: String = "webp"): File? {
        val f = file(key, ext)
        if (!f.isFile) return null
        if (now - f.lastModified() > 60_000) f.setLastModified(now)
        return f
    }

    /** Stores [bytes] under [key], then trims to the cap. */
    @Synchronized
    fun put(key: String, bytes: ByteArray, ext: String = "webp") {
        dir.mkdirs()
        val f = file(key, ext)
        val before = if (f.isFile) f.length() else 0L
        val part = File(dir, ".part_" + f.name)
        part.writeBytes(bytes)
        if (f.isFile) f.delete()
        if (!part.renameTo(f)) { part.delete(); throw java.io.IOException("cannot create ${f.name}") }
        total = counted() - before + bytes.size
        if (total > maxBytes) trim()
    }

    /** Bytes held now. */
    @Synchronized fun bytes(): Long = counted()

    @Synchronized
    fun clear() {
        (dir.listFiles() ?: emptyArray()).forEach { it.delete() }
        total = 0
    }

    private fun trim() {
        val goal = maxBytes / 10 * 9
        val files = (dir.listFiles() ?: emptyArray()).filter { it.isFile && !it.name.startsWith(".") }.sortedBy { it.lastModified() }
        var left = files.sumOf { it.length() }
        for (f in files) {
            if (left <= goal) break
            val n = f.length()
            if (f.delete()) left -= n
        }
        total = left
    }
}

/**
 * Pictures for the screens, made small (the author, 2026-12-20: "show and cache thumbnails,
 * do not hold the whole picture in memory for a thumbnail").
 *
 * - [thumb]: ~256 px, made once per picture: WebP in `<app folder>/cache/thumbs` (100 MB cap,
 *   [DiskCache]), keyed by a hash of path + modification time + length (an edited or replaced
 *   file is a new key). In memory only a small LRU of these bitmaps, bounded by count AND bytes.
 * - [preview]: a bigger one (the card's preview, the full-screen viewer, up to 4096 px): not
 *   written to disk (too big to be worth it), a few kept in memory by bytes.
 *
 * The source is decoded subsampled (Android: a power-of-2 sample, never the full bitmap; the
 * PC's Skia has no subsampled WebP, so there the full decode is transient, then shrunk). Work
 * runs on [dispatcher], two threads at most, never the UI thread; a card leaving the screen
 * cancels its request.
 *
 * (Coil 3 was looked at first and not taken: for a local file it caches in memory only, with
 * no thumbnail on disk, and it adds okio + its own pipeline for what is one small class here;
 * DECISIONS entry in the batch report.)
 */
object ThumbCache {
    const val THUMB_PX = 256
    private const val MEM_THUMBS = 200
    private const val MEM_THUMB_BYTES = 24L shl 20
    private const val MEM_PREVIEWS = 4
    private const val MEM_PREVIEW_BYTES = 48L shl 20
    private const val MAX_SOURCE = 150L shl 20

    /** Tests point these at a folder of their own / a small cap. */
    @Volatile var dirOverride: File? = null
    @Volatile var diskMaxBytes: Long = 100L shl 20
    private var disk: DiskCache? = null

    @Synchronized
    fun diskCache(): DiskCache {
        val d = dirOverride ?: File(appDataDir(), "cache/thumbs")
        val cur = disk
        if (cur != null && cur.dir == d && cur.maxBytes == diskMaxBytes) return cur
        return DiskCache(d, diskMaxBytes).also { disk = it }
    }

    /** At most two decodes at once (a list of 50 cards must not start 50 decoders). */
    @OptIn(ExperimentalCoroutinesApi::class)
    val dispatcher: CoroutineDispatcher = Dispatchers.IO.limitedParallelism(2)

    /** For tests: how many sources were decoded (a disk hit decodes none). */
    val sourceDecodes = AtomicInteger()

    private class Lru(val maxCount: Int, val maxBytes: Long) {
        val map = LinkedHashMap<String, ImageBitmap>(16, 0.75f, true)
        var bytes = 0L
        fun get(k: String): ImageBitmap? = synchronized(this) { map[k] }
        fun put(k: String, b: ImageBitmap) = synchronized(this) {
            val size = b.width.toLong() * b.height * 4
            if (size > maxBytes) return
            map.put(k, b)?.let { bytes -= it.width.toLong() * it.height * 4 }
            bytes += size
            val it = map.entries.iterator()
            while ((map.size > maxCount || bytes > maxBytes) && it.hasNext()) {
                val e = it.next()
                if (e.key == k) continue
                bytes -= e.value.width.toLong() * e.value.height * 4
                it.remove()
            }
        }
        fun count() = synchronized(this) { map.size }
        fun clear() = synchronized(this) { map.clear(); bytes = 0 }
    }
    private val thumbs = Lru(MEM_THUMBS, MEM_THUMB_BYTES)
    private val previews = Lru(MEM_PREVIEWS, MEM_PREVIEW_BYTES)
    private val failed = object : LinkedHashMap<String, Boolean>(16, 0.75f, true) {
        override fun removeEldestEntry(e: MutableMap.MutableEntry<String, Boolean>?) = size > 256
    }

    /** Each picture's upright size (w, h) by key: a few bytes each, so many are kept. */
    private val sizes = object : LinkedHashMap<String, Pair<Int, Int>>(64, 0.75f, true) {
        override fun removeEldestEntry(e: MutableMap.MutableEntry<String, Pair<Int, Int>>?) = size > 2048
    }

    fun memoryCount() = thumbs.count()
    fun previewCount() = previews.count()
    fun clearMemory() { thumbs.clear(); previews.clear(); synchronized(failed) { failed.clear() }; synchronized(sizes) { sizes.clear() } }

    private fun key(f: File): String {
        val raw = "v1|${f.absolutePath}|${f.lastModified()}|${f.length()}"
        return MessageDigest.getInstance("SHA-1").digest(raw.toByteArray()).joinToString("") { "%02x".format(it) }
    }

    /** What is in memory already (no work): the viewer's stand-in while the big one loads. */
    fun peek(f: File): ImageBitmap? = thumbs.get(key(f))

    /** width / height of what is known about [f] without any work (its thumb in memory): a card
     *  that opens reserves its preview's final shape at once, so nothing jumps when the big one comes. */
    fun aspect(f: File): Float? = peek(f)?.let { it.width.toFloat() / it.height }

    /** The picture's upright size if it is known without any work (in memory), else null. */
    fun peekSize(f: File): Pair<Int, Int>? = synchronized(sizes) { sizes[key(f)] }

    /**
     * The picture's upright size in pixels (EXIF turn applied: what the screen shows), or null
     * (not a picture). Read once from the file's header and kept beside its thumb on disk (a
     * ".dim" file of a few bytes), so a list shown again reads no picture. Blocking: call it on
     * [dispatcher].
     */
    fun size(f: File): Pair<Int, Int>? {
        val k = key(f)
        synchronized(sizes) { sizes[k] }?.let { return it }
        val known = runCatching { diskCache().get(k, ext = "dim")?.readText() }.getOrNull()?.let(::parseSize)
        val s = known ?: run {
            if (!f.isFile || f.length() > MAX_SOURCE) return null
            val bytes = runCatching { f.readBytes() }.getOrNull() ?: return null
            uprightSize(bytes)?.also { rememberSize(k, it) }
        } ?: return null
        synchronized(sizes) { sizes[k] = s }
        return s
    }

    internal fun parseSize(t: String): Pair<Int, Int>? {
        val (w, h) = t.trim().split('x').mapNotNull { it.toIntOrNull() }.takeIf { it.size == 2 } ?: return null
        return if (w > 0 && h > 0) w to h else null
    }

    /** (w, h) as shown: an EXIF turn of 90 degrees (orientations 5-8) swaps them. */
    private fun uprightSize(bytes: ByteArray): Pair<Int, Int>? {
        val (w, h) = PlatformImages.bounds(bytes) ?: return null
        return if (PlatformImages.orientation(bytes) in 5..8) h to w else w to h
    }

    private fun rememberSize(k: String, s: Pair<Int, Int>) {
        // (known already: no second disk write; a preview decodes the same file again)
        if (synchronized(sizes) { sizes.put(k, s) } == s) return
        runCatching { diskCache().put(k, "${s.first}x${s.second}".toByteArray(), ext = "dim") }
            .onFailure { AppLog.error("thumb cache", it) }
    }

    /** The ~256 px thumbnail of [f], or null (not a picture / unreadable). Blocking: call it on [dispatcher]. */
    fun thumb(f: File): ImageBitmap? {
        val k = key(f)
        thumbs.get(k)?.let { return it }
        if (synchronized(failed) { failed[k] == true }) return null
        val bmp = fromDisk(k) ?: make(f, k)
        if (bmp == null) synchronized(failed) { failed[k] = true } else thumbs.put(k, bmp)
        return bmp
    }

    private fun fromDisk(k: String): ImageBitmap? {
        val cached = diskCache().get(k) ?: return null
        val p = runCatching { PlatformImages.decode(cached.readBytes(), 1) }.getOrNull()
        if (p == null) { cached.delete(); return null }        // (a damaged file: made again)
        return PlatformImages.imageBitmap(p)
    }

    private fun make(f: File, k: String): ImageBitmap? {
        val p = decodeSmall(f, THUMB_PX, k) ?: return null
        runCatching { diskCache().put(k, PlatformImages.webp(p, 80)) }
            .onFailure { AppLog.error("thumb cache", it) }       // (a full disk: the thumb still shows)
        return PlatformImages.imageBitmap(p)
    }

    /** [f] upright, shrunk to [maxSide] on its longest side: the bytes are read once and the
     *  picture decoded subsampled (Pictures.editorView), never as the full bitmap on Android. */
    private fun decodeSmall(f: File, maxSide: Int, k: String = key(f)): Pixels? {
        if (!f.isFile || f.length() > MAX_SOURCE) return null
        val bytes = runCatching { f.readBytes() }.getOrNull() ?: return null
        // (not a picture: no decode); the bytes are here anyway, so its size is kept for free
        uprightSize(bytes)?.let { rememberSize(k, it) } ?: return null
        sourceDecodes.incrementAndGet()
        return runCatching { Pictures.editorView(bytes, PicEdit(), maxSide) }.getOrNull()
    }

    /** [f] up to [maxSide] px (the card's preview 1280, the viewer 4096). Blocking: call it on [dispatcher]. */
    fun preview(f: File, maxSide: Int): ImageBitmap? {
        val k = key(f) + "_$maxSide"
        previews.get(k)?.let { return it }
        val bmp = decodeSmall(f, maxSide)?.let { PlatformImages.imageBitmap(it) } ?: return null
        previews.put(k, bmp)
        return bmp
    }
}
