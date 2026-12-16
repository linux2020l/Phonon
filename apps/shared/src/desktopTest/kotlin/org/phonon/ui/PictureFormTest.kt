package org.phonon.ui

import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/** The picture's form as three choices (codec, preview, strips) kept in TxModel.mode, and
 *  the picture settings remembered between starts (the author, 2026-12-15). */
class PictureFormTest {
    private val t = TxModel

    @AfterTest
    fun restore() {
        t.mode = "av1-4p"; t.quality = 50f; t.sizeIdx = -1; t.dark = 15f; t.clean = false
        SettingsStore.update { Settings() }
    }

    @Test
    fun choicesMakeTheModeString() {
        t.mode = "av1-4p"
        assertTrue(t.av1 && t.preview1st); assertEquals(4, t.strips)
        t.setPictureForm(strips = 8); assertEquals("av1-8p", t.mode)
        t.setPictureForm(preview = false); assertEquals("av1-8", t.mode)
        t.setPictureForm(strips = 1); assertEquals("av1", t.mode)
        t.setPictureForm(preview = true); assertEquals("av1-1p", t.mode)
        assertEquals(1, t.strips)
    }

    /** WebP is the whole picture only; back to AV1, the preview and strips are as they were. */
    @Test
    fun webpAndBack() {
        t.mode = "av1-2p"
        t.setPictureForm(codec = "webp")
        assertEquals("whole", t.mode)
        assertFalse(t.av1 || t.preview1st); assertEquals(1, t.strips)
        t.setPictureForm(codec = "av1")
        assertEquals("av1-2p", t.mode)
    }

    /** Black and white: 8 strips at first, no preview; each codec keeps its own strips; its
     *  threshold and median are remembered too. */
    @Test
    fun blackAndWhite() {
        t.mode = "av1-2p"
        t.setPictureForm(codec = "bw"); assertEquals("bw-8", t.mode)
        assertTrue(t.bw && !t.preview1st); assertEquals(8, t.strips)
        t.setPictureForm(strips = 1); assertEquals("bw-1", t.mode)
        t.dark = 22f; t.clean = true
        t.rememberPicture()
        val saved = SettingsStore.current
        t.setPictureForm(codec = "av1"); assertEquals("av1-2p", t.mode)
        t.setPictureForm(codec = "bw"); assertEquals("bw-1", t.mode)
        t.setPictureForm(strips = 8)
        t.mode = "av1-4p"; t.dark = 15f; t.clean = false
        t.restorePicture(saved)
        assertEquals("bw-1", t.mode); assertEquals(22f, t.dark); assertTrue(t.clean)
    }

    /** The suggestions: AV1 of a document offers black and white; black and white larger
     *  than AV1 was offers the crop, but not for another picture. */
    @Test
    fun suggestions() {
        val before = t.content to t.modem
        try {
            t.content = "picture"; t.modem = "air-16qam"; t.mode = "av1-4p"
            t.suggestCodec(org.phonon.app.ContentSet(bytes = 3000, bilevelBytes = 1000))
            assertEquals(3.0, t.bwHint); assertFalse(t.cropHint)
            t.setPictureForm(codec = "bw")
            t.suggestCodec(org.phonon.app.ContentSet(bytes = 1000))
            assertTrue(t.bwHint == null && !t.cropHint)
            t.suggestCodec(org.phonon.app.ContentSet(bytes = 3500))
            assertTrue(t.cropHint)
            t.sizeIdx = 0       // (another size: the AV1 bytes known are not its own)
            t.suggestCodec(org.phonon.app.ContentSet(bytes = 3500))
            assertFalse(t.cropHint)
        } finally { t.content = before.first; t.modem = before.second }
    }

    @Test
    fun rememberedAndRestored() {
        t.mode = "av1-8"; t.quality = 70f
        t.sizeIdx = t.sizes.indexOfFirst { it.first.startsWith("720p") }
        t.rememberPicture()
        val saved = SettingsStore.current
        t.mode = "av1-4p"; t.quality = 50f; t.sizeIdx = -1
        t.restorePicture(saved)
        assertEquals("av1-8", t.mode)
        assertEquals(70f, t.quality)
        assertTrue(t.sizes[t.sizeIdx].first.startsWith("720p"))
    }

    /** A mode no longer offered (WebP tiles) or a strips count not in the list stays out. */
    @Test
    fun oldModesNotRestored() {
        for (old in listOf("tiles", "hybrid", "strips", "av1-3")) {
            t.mode = "av1-4p"
            t.restorePicture(Settings(lastPictureMode = old))
            assertEquals("av1-4p", t.mode, old)
        }
    }
}
