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
        t.mode = "av1-4p"; t.quality = 50f; t.sizeIdx = -1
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
        t.setPictureForm(av1 = false)
        assertEquals("whole", t.mode)
        assertFalse(t.av1 || t.preview1st); assertEquals(1, t.strips)
        t.setPictureForm(av1 = true)
        assertEquals("av1-2p", t.mode)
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
