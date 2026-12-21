package org.phonon.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.runDesktopComposeUiTest
import org.phonon.app.CoreModems
import org.phonon.app.Pixels
import org.phonon.app.PicEdit
import org.phonon.app.PlatformImages
import java.io.File
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/**
 * The size list and memory (the author, 2026-12-21): a size the picture cannot be sent at on this
 * modem is LISTED, greyed with its reason, not hidden and not failing seconds into an encode. Here
 * the analog line scan's cap (4,194,304 pixels) on a 6000 x 4000 picture; the heap-based cap is
 * the same code with another number (BigPicTest checks it on a 512 MB heap).
 */
@OptIn(ExperimentalTestApi::class)
class SizeListTest {
    private val t = TxModel
    private val before = t.modem

    @AfterTest
    fun restore() {
        t.image = null; t.edit = PicEdit(); t.sizeIdx = -1; t.modem = before; Lang.code = "en"
        SettingsStore.update { Settings() }
    }

    private fun bigPicture() {
        val p = Pixels(6000, 4000).also { p -> for (i in p.argb.indices) p.argb[i] = (0xFF shl 24) or ((i % 6000) * 255 / 6000 shl 16) or ((i / 6000) * 255 / 4000 shl 8) or 0x40 }
        t.content = "picture"; t.image = PlatformImages.png(p); t.edit = PicEdit()
        SettingsStore.update { it.copy(bigSizes = true) }
    }

    private fun shot(img: androidx.compose.ui.graphics.ImageBitmap, name: String) {
        val dir = System.getenv("PHONON_SHOT") ?: return
        File(dir).mkdirs()
        File(dir, name).writeBytes(org.jetbrains.skia.Image.makeFromBitmap(
            org.jetbrains.skia.Bitmap().also { b -> b.allocN32Pixels(img.width, img.height); val px = IntArray(img.width * img.height)
                img.readPixels(px); b.installPixels(org.jetbrains.skia.ImageInfo.makeN32Premul(img.width, img.height),
                    ByteArray(px.size * 4).also { bytes -> java.nio.ByteBuffer.wrap(bytes).order(java.nio.ByteOrder.LITTLE_ENDIAN).asIntBuffer().put(px) },
                    img.width * 4) }).encodeToData()!!.bytes)
    }

    @Test
    fun analogCapGreysTheLargeSizesAndTheShownOneFollows() {
        bigPicture()
        val analog = CoreModems.choices().map { it.first }.first { it.endsWith("-analog") }
        t.modem = "air-16qam"
        assertEquals(emptyMap(), t.sizeDisabled(), "a digital modem on a PC heap: nothing greyed")
        t.modem = analog
        val off = t.sizeDisabled()
        val names = off.keys.map { t.sizes[it].first.substringBefore(' ') }.toSet()
        assertEquals(setOf("2160p", "4320p", "original"), names, "analog: 3840x2560 = 9.8 Mpx and up are over 4.19 Mpx; 1440p (2160x1440) is not")
        assertTrue(off.values.all { "analog" in it })
        // the choice made before stays kept for the other modems, but is not shown
        t.sizeIdx = t.sizes.indexOfFirst { it.first.startsWith("original") }
        assertTrue(t.sizes[t.shownSizeIdx()].first.startsWith("1440p"), "shown: the largest that fits, ${t.sizes[t.shownSizeIdx()].first}")
        t.modem = "air-16qam"
        assertTrue(t.sizes[t.shownSizeIdx()].first.startsWith("original"), "the digital modem has it back")
    }

    private fun greyedList(lang: String, shotName: String) = runDesktopComposeUiTest(420, 700) {
        bigPicture()
        t.modem = CoreModems.choices().map { it.first }.first { it.endsWith("-analog") }
        t.sizeIdx = t.sizes.indexOfFirst { it.first.startsWith("1440p") }
        Lang.code = lang
        setContent { PhononTheme(true) { androidx.compose.material3.Surface(Modifier.fillMaxSize(), color = org.phonon.ui2.tok().bg) {
            Column { Dropdown(tr("Size limit"), t.sizeChoices(), t.shownSizeIdx(), { t.sizeIdx = it }, disabled = t.sizeDisabled()) }
        } } }
        onNodeWithText(tr("Size limit"), substring = true, useUnmergedTree = true).performClick(); waitForIdle()
        val reason = tr("too large for the analog line scan (up to 4.2 Mpx)")
        assertTrue(onAllNodes(hasText(reason), useUnmergedTree = true).fetchSemanticsNodes().size >= 3, "the reason is shown under each greyed size")
        onAllNodes(hasText("2160p", substring = true))[0].assertIsNotEnabled()
        val chosen = t.sizeIdx
        onAllNodes(hasText("2160p", substring = true))[0].performClick(); waitForIdle()
        assertEquals(chosen, t.sizeIdx, "a greyed size cannot be chosen")
        shot(onAllRoots(), shotName)
    }

    private fun androidx.compose.ui.test.ComposeUiTest.onAllRoots(): androidx.compose.ui.graphics.ImageBitmap =
        onAllNodes(androidx.compose.ui.test.isRoot()).let { it[it.fetchSemanticsNodes().size - 1].captureToImage() }

    @Test fun theListShowsAGreyedChoiceWithItsReasonEn() = greyedList("en", "size_list_narrow_en.png")
    @Test fun theListShowsAGreyedChoiceWithItsReasonUk() = greyedList("uk", "size_list_narrow_uk.png")
}
