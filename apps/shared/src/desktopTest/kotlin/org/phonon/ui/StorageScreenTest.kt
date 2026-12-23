package org.phonon.ui

import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.runDesktopComposeUiTest
import org.phonon.app.Pixels
import org.phonon.app.PlatformImages
import org.phonon.app.WavFileWriter
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import java.io.File
import java.nio.file.Files
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/** The Storage screen on a phone-wide and a PC-wide window, in both languages, on folders of its own. */
@OptIn(ExperimentalTestApi::class)
class StorageScreenTest {
    private lateinit var root: File
    private lateinit var rx: File
    private lateinit var wavs: File

    @BeforeTest
    fun folders() {
        root = Files.createTempDirectory("phonon-storage-ui").toFile()
        rx = File(root, "rx").apply { mkdirs() }
        wavs = File(root, "wav").apply { mkdirs() }
        val px = Pixels(64, 48).also { p -> for (i in p.argb.indices) p.argb[i] = (0xFF shl 24) or ((i % 64) * 4 shl 16) or ((i / 64) * 5 shl 8) or 0x80 }
        File(rx, "picture_001.png").writeBytes(PlatformImages.png(px))
        File(rx, "picture_partial_002.png").writeBytes(PlatformImages.png(px))
        File(rx, "hello.txt").writeText("Hello from the other side of the air gap")
        StorageModel.writeMeta(rx, "picture_001.png", ItemMeta(kind = "picture", line = "air-16qam, LDPC 2/3", snrDb = 14.2,
            signer = "UT1ABC", signature = "trusted"))
        File(rx, "picture_001.png").setLastModified(System.currentTimeMillis() - 60_000)
        WavFileWriter(File(wavs, "live_1.wav")).apply { write(ByteArray(48_000 * 2 * 3 / 2)); close() }      // 1.5 s
        SettingsStore.update { it.copy(receivedFolder = rx.path, wavFolder = wavs.path) }
        StorageNav.tab = StorageTab.Received
        StorageModel.say("")
    }

    @AfterTest
    fun restore() {
        SettingsStore.update { Settings() }
        Lang.code = "en"
        StorageNav.tab = StorageTab.Received
        root.deleteRecursively()
    }

    /** The app's own base (the page colour and the text colour the screens sit on). */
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

    private fun androidx.compose.ui.test.ComposeUiTest.listed(name: String) {
        waitUntil(timeoutMillis = 10_000) { storageListsAre(rx, wavs) && onAllNodesWithTextCount(name) > 0 }
    }

    private fun androidx.compose.ui.test.ComposeUiTest.onAllNodesWithTextCount(t: String) =
        onAllNodes(hasText(t, substring = true), useUnmergedTree = true).fetchSemanticsNodes(false).size

    @Test
    fun receivedListFiltersOpensAndDeletes() {
        for ((wide, w) in listOf(false to 420, true to 1400)) {
            // (a second round: the first one's delete took one file)
            if (!File(rx, "hello.txt").exists()) File(rx, "hello.txt").writeText("Hello again")
            runDesktopComposeUiTest(w, 1000) {
                setContent { Themed { StorageScreen(wide) } }
                listed("picture_001.png")
                waitForIdle()
                assertTrue(onAllNodesWithTextCount("picture_partial_002.png") > 0)
                assertTrue(onAllNodesWithTextCount("hello.txt") > 0)
                assertTrue(onAllNodesWithTextCount("partial") > 0, "the partial one says so")
                assertTrue(onAllNodesWithTextCount("UT1ABC") > 0, "the signer")
                shot(onRoot().captureToImage(), "storage_received_${if (wide) "wide" else "narrow"}_en.png")
                // the filter (the PC: chips; the phone: one button "All 3 ▾" and a menu, the
                // author 2026-12-21): Messages leaves only the .txt
                if (!wide) { onNodeWithText("All 3 ▾").performClick(); waitForIdle() }
                onNodeWithText("Messages 1").performClick(); waitForIdle()
                assertTrue(onAllNodesWithTextCount("hello.txt") > 0)
                assertTrue(onAllNodesWithTextCount("picture_001.png") == 0, "filtered out")
                if (!wide) { onNodeWithText("Messages 1 ▾").performClick(); waitForIdle() }
                onNodeWithText("All 3").performClick(); waitForIdle()
                // a tap opens its actions
                onNode(hasText("hello.txt"), useUnmergedTree = true).performClick(); waitForIdle()
                onNodeWithText("Delete").assertExists()
                shot(onRoot().captureToImage(), "storage_detail_${if (wide) "wide" else "narrow"}_en.png")
                onNodeWithText("Delete").performClick(); waitForIdle()
                onNodeWithText("Delete for good").performClick()
                waitUntil(timeoutMillis = 10_000) { !File(rx, "hello.txt").exists() }
                assertFalse(File(rx, "hello.txt").exists())
                assertTrue(File(rx, "picture_001.png").exists(), "only the chosen one")
                waitUntil(timeoutMillis = 10_000) { onAllNodesWithTextCount("hello.txt") == 0 || onAllNodesWithTextCount("deleted") > 0 }
            }
        }
    }

    @Test
    fun recordingsShowTheirLengthAndKeysTabOpens() {
        for ((wide, w) in listOf(false to 420, true to 1400)) runDesktopComposeUiTest(w, 1000) {
            setContent { Themed { StorageScreen(wide) } }
            waitForIdle()
            onNodeWithText("Recordings").performClick()
            listed("live_1.wav")
            assertTrue(onAllNodesWithTextCount("0:01") > 0, "1.5 s is 0:01")
            onNode(hasText("live_1.wav"), useUnmergedTree = true).performClick(); waitForIdle()
            onNodeWithText("Decode").assertExists()
            shot(onRoot().captureToImage(), "storage_recordings_${if (wide) "wide" else "narrow"}_en.png")
            onNodeWithText("Keys").performClick(); waitForIdle()
            onNode(hasText("My key", substring = true, ignoreCase = true), useUnmergedTree = true).assertExists()
            shot(onRoot().captureToImage(), "storage_keys_${if (wide) "wide" else "narrow"}_en.png")
        }
    }

    /** The receiver's own long names: a closed card says the kind, an opened one the whole name. */
    @Test
    fun closedCardsShowShortNames() = runDesktopComposeUiTest(420, 1000) {
        val name = "2026-12-21_22-11-13_message.txt"
        File(rx, name).writeText("Hello")
        File(rx, "2026-12-21_22-12-00_report.pdf").writeText("x")
        setContent { Themed { StorageScreen(false) } }
        listed("report.pdf")
        fun exact(t: String) = onAllNodes(hasText(t), useUnmergedTree = true).fetchSemanticsNodes(false).size
        assertTrue(exact("Message") > 0 && exact("report.pdf") > 0, "short names")
        assertTrue(exact(name) == 0, "not the whole name")
        shot(onRoot().captureToImage(), "storage_titles_narrow_en.png")
        onNode(hasText("Message"), useUnmergedTree = true).performClick(); waitForIdle()
        assertTrue(exact(name) > 0, "the whole name once opened")
        shot(onRoot().captureToImage(), "storage_titles_open_narrow_en.png")
    }

    /** Channel's buttons: whole words on a phone, in both languages. */
    @Test
    fun channelButtonsFitAPhone() {
        for (lang in listOf("en", "uk")) runDesktopComposeUiTest(384, 900) {
            Lang.code = lang
            setContent { Themed { ChannelScreen(false) } }
            waitForIdle()
            shot(onRoot().captureToImage(), "channel_narrow_$lang.png")
            for (t in listOf("Record probe", "Play probe", "Self-test", "Open recording", "Analyse now", "Stop")) {
                val out = mutableListOf<androidx.compose.ui.text.TextLayoutResult>()
                val node = onNode(hasText(tr(t)), useUnmergedTree = true).fetchSemanticsNode()
                node.config[androidx.compose.ui.semantics.SemanticsActions.GetTextLayoutResult].action!!(out)
                // (a cut text is laid out narrower than its own natural width)
                val need = out.single().multiParagraph.intrinsics.maxIntrinsicWidth
                assertTrue(need <= node.size.width + 1f, "$lang: ${tr(t)} is cut: needs $need, has ${node.size.width}")
            }
        }
    }

    /** Texts from the core and the device list, in Ukrainian; file and device names stay. */
    @Test
    fun coreTextsAreTranslated() {
        Lang.code = "uk"
        assertEquals("my notes.txt: 45 B, в ефірі 65 B, частин: 1", contentLine("my notes.txt: 45 B, on air 65 B, 1 part(s)"))
        assertEquals("Текстове повідомлення: 1.2 kB, в ефірі 700 B (zlib), частин: 2\nx",
            contentLine("Text message: 1.2 kB, on air 700 B (zlib), 2 part(s)\nx"))
        assertEquals("anything else", contentLine("anything else"))
        assertEquals("Типовий системний", deviceName("System default"))
        assertEquals("Speakers (USB)", deviceName("Speakers (USB)"))
        assertEquals("5 с", airtimeText(5.2)); assertEquals("20:53", airtimeText(1253.0))
        Lang.code = "en"
        val line = "a.bin: 45 B, on air 65 B, 1 part(s)"
        assertEquals(line, contentLine(line)); assertEquals("5 s", airtimeText(5.2))
    }

    /** Four tabs on a phone: every word whole (drawn smaller when it must), in Ukrainian too. */
    @Test
    fun tabsKeepWholeWords() = runDesktopComposeUiTest(300, 120) {
        val words = listOf("Картинка", "Файл", "Текст", "Голос")
        setContent { Themed { org.phonon.ui2.Seg2(words.map { it to it }, "Файл", { }) } }
        waitForIdle()
        shot(onRoot().captureToImage(), "tabs_uk.png")
        for (w in words) {
            val out = mutableListOf<androidx.compose.ui.text.TextLayoutResult>()
            onNode(hasText(w), useUnmergedTree = true).fetchSemanticsNode()
                .config[androidx.compose.ui.semantics.SemanticsActions.GetTextLayoutResult].action!!(out)
            assertFalse(out.single().isLineEllipsized(0), "$w is cut")
        }
    }

    @Test
    fun ukrainianScreensForLookingAt() {
        for ((wide, w) in listOf(false to 420, true to 1400)) runDesktopComposeUiTest(w, 1000) {
            Lang.code = "uk"
            setContent { Themed { StorageScreen(wide) } }
            listed("picture_001.png")
            waitForIdle()
            val tag = if (wide) "wide" else "narrow"
            onNode(hasText("picture_001.png"), useUnmergedTree = true).performClick(); waitForIdle()
            shot(onRoot().captureToImage(), "storage_received_${tag}_uk.png")
            StorageNav.tab = StorageTab.Recordings; waitForIdle()
            listed("live_1.wav")
            onNode(hasText("live_1.wav"), useUnmergedTree = true).performClick(); waitForIdle()
            shot(onRoot().captureToImage(), "storage_recordings_${tag}_uk.png")
            StorageNav.tab = StorageTab.Keys; waitForIdle()
            shot(onRoot().captureToImage(), "storage_keys_${tag}_uk.png")
            StorageNav.tab = StorageTab.Received
        }
    }

    @Test
    fun emptyFoldersSayWhere() {
        File(rx, "picture_001.png").delete(); File(rx, "picture_partial_002.png").delete(); File(rx, "hello.txt").delete()
        runDesktopComposeUiTest(420, 800) {
            setContent { Themed { StorageScreen(false) } }
            waitUntil(timeoutMillis = 10_000) { onAllNodesWithTextCount("Nothing received yet") > 0 }
            shot(onRoot().captureToImage(), "storage_empty_narrow_en.png")
        }
    }
}
