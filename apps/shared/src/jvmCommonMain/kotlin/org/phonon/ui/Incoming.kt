package org.phonon.ui

import java.io.InputStream
import kotlin.concurrent.thread

/**
 * Content that comes into the app from outside the transmit screen's own buttons: dropped
 * on the PC's window, pasted (the Paste button, Ctrl+V on the PC) or shared to the app
 * (Android's "Share -> Phonon"). The platform shells turn what they get into one of these;
 * [IncomingContent.accept] decides what it becomes on the transmit screen.
 */
sealed class Incoming {
    /** A file, not read yet: its name, its size in bytes (-1 = unknown) and how to open it;
     *  its MIME type when the system tells it (Android: a picture shared from the gallery
     *  may have no extension in its name). Read only when it is used, and only below
     *  [IncomingContent.MAX_BYTES]. */
    data class Item(val name: String, val size: Long, val mime: String? = null, val open: () -> InputStream)

    /** One or more files (several: the queue). */
    data class Files(val items: List<Item>) : Incoming()

    /** A picture without a file behind it (copied from a browser or an editor): PNG bytes. */
    class Picture(val png: ByteArray, val name: String) : Incoming()

    /** Text (selected text dragged or copied). */
    data class Text(val text: String) : Incoming()
}

object IncomingContent {
    /** The core's file limit (filedata MAX_FILE_BYTES): a bigger file is refused before
     *  it is read, so a dropped film never fills the memory. */
    const val MAX_BYTES = 100_000_000L

    private val PICTURE_EXT = setOf("jpg", "jpeg", "png", "webp", "heic", "heif", "bmp", "gif", "tif", "tiff")

    /** A picture by its name: it goes as a picture (resized, WebP), not as a file. */
    fun isPicture(name: String): Boolean = name.substringAfterLast('.', "").lowercase() in PICTURE_EXT

    /** A picture by its MIME type, else by its name. */
    fun isPicture(item: Incoming.Item): Boolean = item.mime?.startsWith("image/") == true || isPicture(item.name)

    /** Reads an item whole, refusing it above MAX_BYTES (also when its size was unknown:
     *  the read stops one byte past the limit). */
    fun read(item: Incoming.Item): ByteArray {
        if (item.size > MAX_BYTES) throw IllegalArgumentException(tooBig(item.name))
        item.open().use { input ->
            val out = java.io.ByteArrayOutputStream(if (item.size in 1..MAX_BYTES) item.size.toInt() else 65536)
            val buf = ByteArray(65536)
            var total = 0L
            while (true) {
                val n = input.read(buf)
                if (n < 0) break
                total += n
                if (total > MAX_BYTES) throw IllegalArgumentException(tooBig(item.name))
                out.write(buf, 0, n)
            }
            return out.toByteArray()
        }
    }

    private fun tooBig(name: String) = trf("%s is larger than 100 MB: it cannot be sent", name)

    /**
     * What arrived becomes the transmit screen's content (picture, file or text), and the
     * app switches to Transmit. Files are read on a worker thread (a big file must not stall
     * the UI). Several files go to the queue ([TxQueue]).
     */
    fun accept(inc: Incoming) {
        val t = TxModel
        AppNav.screen = Screen.Transmit
        t.incomingNote = ""
        t.keptNote = ""
        when (inc) {
            is Incoming.Text -> { t.content = "text"; t.text = inc.text }
            is Incoming.Picture -> { t.content = "picture"; t.setImage(inc.png, inc.name) }
            is Incoming.Files -> when {
                inc.items.isEmpty() -> {}
                inc.items.size == 1 -> acceptOne(inc.items[0])
                else -> TxQueue.add(inc.items)          // several: each its own transmission
            }
        }
    }

    /** The Pick picture / Pick file buttons: one file, or several (to the queue) where the
     *  platform's picker allows it. */
    fun pick(mime: String) {
        val many = UiHooks.openFiles
        if (many != null) many(mime) { items -> if (items.isNotEmpty()) TxModel.post { accept(Incoming.Files(items)) } }
        else UiHooks.openFile(mime) { b, n ->
            if (b != null) TxModel.post {
                val name = n ?: if (mime.startsWith("image")) "picture" else "file"
                accept(Incoming.Files(listOf(Incoming.Item(name, b.size.toLong(), mime.takeIf { it.startsWith("image") }) { b.inputStream() })))
            }
        }
    }

    /** The Paste button and the PC's Ctrl+V: the clipboard's content, if any. */
    fun paste() {
        val c = try { UiHooks.clipboard() } catch (e: Exception) {
            TxModel.incomingNote = trf("Cannot read the clipboard: %s", e.message ?: e.toString()); return
        }
        if (c == null) TxModel.incomingNote = tr("Nothing to paste: copy a picture, a file or text first")
        else accept(c)
    }

    private fun acceptOne(item: Incoming.Item) {
        val t = TxModel
        thread(name = "incoming", isDaemon = true) {
            val bytes = runCatching { read(item) }
            t.post {
                bytes.onSuccess { b ->
                    if (isPicture(item)) { t.content = "picture"; t.setImage(b, item.name) }
                    else { t.content = "file"; t.file = b; t.fileName = item.name; t.movieNote = "" }
                }.onFailure { t.incomingNote = it.message ?: trf("Cannot read %s", item.name) }
            }
        }
    }
}
