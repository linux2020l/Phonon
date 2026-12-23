package org.phonon.ui

import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.runDesktopComposeUiTest
import org.phonon.app.Pixels
import org.phonon.app.PlatformImages
import org.phonon.app.WavFileWriter
import java.io.File
import java.nio.file.Files
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/** Storage step c: the Partial chip, picking several items (long press), the recordings' limit on screen. */
@OptIn(ExperimentalTestApi::class)
class StorageSelectTest {
    private lateinit var root: File
    private lateinit var rx: File
    private lateinit var wavs: File

    @BeforeTest
    fun folders() {
        root = Files.createTempDirectory("phonon-select").toFile()
        rx = File(root, "rx").apply { mkdirs() }
        wavs = File(root, "wav").apply { mkdirs() }
        val px = Pixels(64, 48).also { p -> for (i in p.argb.indices) p.argb[i] = (0xFF shl 24) or ((i % 64) * 4 shl 16) or 0x80 }
        File(rx, "whole.png").writeBytes(PlatformImages.png(px))
        File(rx, "half_partial.png").writeBytes(PlatformImages.png(px))
        File(rx, "note.txt").writeText("note")
        File(rx, "other.txt").writeText("other")
        StorageModel.writeMeta(rx, "half_partial.png", ItemMeta(kind = "picture", complete = false, parts = 3, n = 8))
        for (n in listOf("live_1.wav", "live_2.wav")) WavFileWriter(File(wavs, n)).apply { write(ByteArray(48_000 * 2)); close() }
        SettingsStore.update { it.copy(receivedFolder = rx.path, wavFolder = wavs.path) }
        StorageModel.outboxOverride = File(root, "outbox")
        StorageNav.tab = StorageTab.Received
        StorageModel.say("")
        TxQueue.entries.clear(); TxQueue.note = ""
    }

    @AfterTest
    fun restore() {
        SettingsStore.update { Settings() }
        Lang.code = "en"
        StorageNav.tab = StorageTab.Received
        StorageModel.outboxOverride = null
        TxQueue.entries.clear(); TxQueue.note = ""
        root.deleteRecursively()
    }

    @androidx.compose.runtime.Composable
    private fun Themed(content: @androidx.compose.runtime.Composable () -> Unit) = PhononTheme(true) {
        androidx.compose.material3.Surface(Modifier.fillMaxSize(), color = org.phonon.ui2.tok().bg) { content() }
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

    private fun androidx.compose.ui.test.ComposeUiTest.count(t: String) =
        onAllNodes(hasText(t, substring = true), useUnmergedTree = true).fetchSemanticsNodes(false).size

    private fun androidx.compose.ui.test.ComposeUiTest.listed(t: String) =
        waitUntil(timeoutMillis = 10_000) { storageListsAre(rx, wavs) && count(t) > 0 }

    private fun androidx.compose.ui.test.ComposeUiTest.longPress(name: String) {
        onNode(hasText(name), useUnmergedTree = true).performTouchInput { longClick() }; waitForIdle()
    }

    private fun androidx.compose.ui.test.ComposeUiTest.tap(name: String) {
        onNode(hasText(name), useUnmergedTree = true).performClick(); waitForIdle()
    }

    @Test
    fun partialChipFiltersAndDetailSaysHowMuch() = runDesktopComposeUiTest(420, 1000) {
        setContent { Themed { StorageScreen(false) } }
        listed("half_partial.png")
        // a partial one: a badge on its thumb, with how much arrived (the word left the line)
        assertTrue(onAllNodes(androidx.compose.ui.test.hasContentDescription("partial 37 %"), useUnmergedTree = true)
            .fetchSemanticsNodes().isNotEmpty(), "the badge")
        // (the phone: the filter is one button and a menu, the author 2026-12-21)
        onNodeWithText("All 4 ▾").performClick(); waitForIdle()
        onNodeWithText("Partial 1").performClick(); waitForIdle()
        assertEquals(0, count("whole.png"), "a complete one is filtered out")
        assertTrue(count("half_partial.png") > 0)
        tap("half_partial.png")
        assertTrue(count("Partial: 37 %") > 0, "3 of 8 parts = 37 %")
        onNodeWithText("Partial 1 ▾").performClick(); waitForIdle()
        onNodeWithText("All 4").performClick(); waitForIdle()
        assertTrue(count("whole.png") > 0)
    }

    @Test
    fun noPartialChipWhenEverythingIsComplete() = runDesktopComposeUiTest(420, 1000) {
        File(rx, "half_partial.png").delete(); StorageModel.metaFile(rx, "half_partial.png").delete()
        setContent { Themed { StorageScreen(false) } }
        listed("whole.png")
        assertEquals(0, count("Partial"), "no chip for a kind nobody has")
    }

    @Test
    fun longPressPicksTapsToggleAndSendAllQueuesTheChosen() = runDesktopComposeUiTest(420, 1000) {
        setContent { Themed { StorageScreen(false) } }
        listed("note.txt")
        longPress("note.txt")
        assertTrue(count("1 chosen") > 0, "long press starts picking")
        assertEquals(0, count("All 4 ▾"), "the bar replaces the filter row")
        tap("other.txt")
        assertTrue(count("2 chosen") > 0)
        tap("other.txt")
        assertTrue(count("1 chosen") > 0, "a tap toggles off")
        tap("other.txt")
        shot(onRoot().captureToImage(), "select_received_narrow_en.png")
        onNodeWithContentDescription("Actions").performClick(); waitForIdle()   // the phone: the actions are in a menu
        onNodeWithText("Send all").performClick(); waitForIdle()
        assertEquals(setOf("note.txt", "other.txt"), TxQueue.entries.map { it.item.name }.toSet())
        assertEquals(0, count("chosen"), "picking ends after Send all")
    }

    @Test
    fun cancelClearsAndDeleteRemovesExactlyTheChosen() = runDesktopComposeUiTest(420, 1000) {
        setContent { Themed { StorageScreen(false) } }
        listed("note.txt")
        longPress("note.txt"); onNodeWithContentDescription("Cancel").performClick(); waitForIdle()
        assertEquals(0, count("chosen")); assertTrue(File(rx, "note.txt").exists())
        longPress("note.txt"); tap("other.txt")
        onNodeWithContentDescription("Actions").performClick(); waitForIdle()
        onNodeWithText("Delete").performClick(); waitForIdle()
        assertTrue(File(rx, "note.txt").exists(), "asked again first")
        onNodeWithText("Delete 2 for good").performClick()
        waitUntil(timeoutMillis = 10_000) { !File(rx, "note.txt").exists() && !File(rx, "other.txt").exists() }
        assertTrue(File(rx, "whole.png").exists() && File(rx, "half_partial.png").exists(), "only the chosen ones")
        assertTrue(StorageModel.metaFile(rx, "half_partial.png").exists())
        waitUntil(timeoutMillis = 10_000) { count("note.txt") == 0 }
        assertEquals(0, count("chosen"))
    }

    @Test
    fun selectionEndsWithTheTab() = runDesktopComposeUiTest(420, 1000) {
        setContent { Themed { StorageScreen(false) } }
        listed("note.txt")
        longPress("note.txt")
        assertTrue(count("1 chosen") > 0)
        onNodeWithText("Recordings").performClick(); waitForIdle()
        listed("live_1.wav")
        assertEquals(0, count("chosen"))
        onNodeWithText("Received").performClick(); waitForIdle()
        listed("note.txt")
        assertEquals(0, count("chosen"), "a fresh tab")
    }

    @Test
    fun recordingsPickDeleteAndShowTheLimit() {
        for ((lang, w) in listOf("en" to 420, "uk" to 420, "en" to 1400)) runDesktopComposeUiTest(w, 1000) {
            Lang.code = lang
            SettingsStore.update { it.copy(keepRecordingsGb = 5) }
            StorageNav.tab = StorageTab.Recordings
            setContent { Themed { StorageScreen(w > 800) } }
            listed("live_1.wav")
            assertTrue(count(if (lang == "en") "2 recordings · 192.0 kB of 5 GB" else "Записів: 2 · 192.0 kB із 5 GB") > 0 ||
                count(if (lang == "en") "of 5 GB" else "із 5 GB") > 0, "the header names the limit")
            shot(onRoot().captureToImage(), "select_recordings_${w}_$lang.png")
            SettingsStore.update { it.copy(keepRecordingsGb = 0) }; waitForIdle()
            assertTrue(count(if (lang == "en") "no limit" else "без обмеження") > 0)
        }
        runDesktopComposeUiTest(420, 1000) {
            Lang.code = "en"
            StorageNav.tab = StorageTab.Recordings
            setContent { Themed { StorageScreen(false) } }
            listed("live_1.wav")
            longPress("live_1.wav")
            assertEquals(0, count("Send all"), "recordings are not sent")
            shot(onRoot().captureToImage(), "select_recordings_bar_en.png")
            onNodeWithContentDescription("Actions").performClick(); waitForIdle()
            onNodeWithText("Delete").performClick(); waitForIdle()
            onNodeWithText("Delete 1 for good").performClick()
            waitUntil(timeoutMillis = 10_000) { !File(wavs, "live_1.wav").exists() }
            assertTrue(File(wavs, "live_2.wav").exists())
            assertFalse(File(wavs, "live_1.wav").exists())
        }
    }

    @Test
    fun selectionBarOnTheUkrainianAndWideScreens() {
        for ((lang, w) in listOf("uk" to 420, "en" to 1400, "uk" to 1400)) runDesktopComposeUiTest(w, 1000) {
            Lang.code = lang
            setContent { Themed { StorageScreen(w > 800) } }
            listed("note.txt")
            longPress("note.txt"); tap("other.txt")
            shot(onRoot().captureToImage(), "select_received_${w}_$lang.png")
            assertTrue(count(if (lang == "en") "2 chosen" else "Вибрано: 2") > 0)
        }
    }

    @Test
    fun settingsLimitRowForLooking() = runDesktopComposeUiTest(420, 2600) {
        Lang.code = "uk"
        setContent { Themed { SettingsScreen(false, "test") } }
        waitUntil(timeoutMillis = 10_000) { count("Зберігати записи до") > 0 }
        shot(onRoot().captureToImage(), "settings_limit_narrow_uk.png")
    }
}
