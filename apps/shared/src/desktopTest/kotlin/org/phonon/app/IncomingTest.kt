package org.phonon.app

import org.phonon.ui.Incoming
import org.phonon.ui.IncomingContent
import java.io.InputStream
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/** Content from outside (drop, paste, share): what counts as a picture, and the size limit. */
class IncomingTest {
    /** A stream of n zero bytes, made as it is read (no n-byte array). */
    private fun zeros(n: Long) = object : InputStream() {
        var left = n
        override fun read(): Int = if (left-- > 0) 0 else -1
        override fun read(b: ByteArray, off: Int, len: Int): Int {
            if (left <= 0) return -1
            val k = minOf(len.toLong(), left).toInt()
            java.util.Arrays.fill(b, off, off + k, 0)
            left -= k
            return k
        }
    }

    @Test
    fun picturesByNameOrType() {
        assertTrue(IncomingContent.isPicture("Photo.JPG"))
        assertTrue(IncomingContent.isPicture("a.b.webp"))
        assertFalse(IncomingContent.isPicture("notes.txt"))
        assertFalse(IncomingContent.isPicture("png"))                          // no extension
        // Android: a gallery picture shared with no extension in its name
        assertTrue(IncomingContent.isPicture(Incoming.Item("IMG_2041", 10, "image/jpeg") { zeros(10) }))
        assertFalse(IncomingContent.isPicture(Incoming.Item("IMG_2041", 10, "application/pdf") { zeros(10) }))
    }

    @Test
    fun readsWholeBelowTheLimit() {
        val data = ByteArray(200_000) { (it * 7).toByte() }
        assertContentEquals(data, IncomingContent.read(Incoming.Item("x.bin", data.size.toLong()) { data.inputStream() }))
        assertContentEquals(data, IncomingContent.read(Incoming.Item("x.bin", -1) { data.inputStream() }))   // size unknown
    }

    @Test
    fun refusesAboveTheLimitWithoutReadingIt() {
        var opened = false
        assertFailsWith<IllegalArgumentException> {
            IncomingContent.read(Incoming.Item("film.mkv", IncomingContent.MAX_BYTES + 1) { opened = true; zeros(1) })
        }
        assertFalse(opened, "a file over the limit by its size is not even opened")
        // size unknown: the read stops one byte past the limit
        assertFailsWith<IllegalArgumentException> {
            IncomingContent.read(Incoming.Item("stream", -1) { zeros(IncomingContent.MAX_BYTES + 1) })
        }
    }
}
