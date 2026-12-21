package org.phonon.ui

import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasScrollToIndexAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.runDesktopComposeUiTest
import org.phonon.app.DiskCache
import org.phonon.app.Pixels
import org.phonon.app.PlatformImages
import org.phonon.app.ThumbCache
import java.io.File
import java.nio.file.Files
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/**
 * The gallery batch (2026-12-20/21): the thumbnail cache (disk + memory), the List | Grid
 * switch, the full-screen viewer, the order / filter changes going back to the top, a card that
 * opens without a second jump, "Add" on To send, and a small picture enlarged by a whole factor.
 * Every folder is the test's own (the received, outbox and cache folders).
 */
@OptIn(ExperimentalTestApi::class)
class StorageGalleryTest {
    private lateinit var root: File
    private lateinit var rx: File

    private fun gradient(w: Int, h: Int) = Pixels(w, h).also { p ->
        for (i in p.argb.indices) p.argb[i] = (0xFF shl 24) or ((i % w) * 255 / w shl 16) or ((i / w) * 255 / h shl 8) or 0x40
    }

    @BeforeTest
    fun folders() {
        root = Files.createTempDirectory("phonon-gallery").toFile()
        rx = File(root, "rx").apply { mkdirs() }
        StorageModel.outboxOverride = File(root, "outbox")
        ThumbCache.dirOverride = File(root, "thumbs")
        ThumbCache.clearMemory()
        SettingsStore.update { it.copy(receivedFolder = rx.path, wavFolder = File(root, "wav").path) }
        StorageNav.tab = StorageTab.Received
        StorageModel.say("")
    }

    @AfterTest
    fun restore() {
        SettingsStore.update { Settings() }
        Lang.code = "en"
        StorageNav.tab = StorageTab.Received
        StorageModel.outboxOverride = null
        ThumbCache.dirOverride = null
        ThumbCache.diskMaxBytes = 100L shl 20
        UiHooks.openFiles = null
        root.deleteRecursively()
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

    @androidx.compose.runtime.Composable
    private fun Themed(content: @androidx.compose.runtime.Composable () -> Unit) = PhononTheme(true) {
        androidx.compose.material3.Surface(Modifier.fillMaxSize(), color = org.phonon.ui2.tok().bg) { content() }
    }

    // ---- the cache

    @Test
    fun diskCacheHoldsItsCapAndDropsTheLeastRecentlyUsed() {
        val c = DiskCache(File(root, "dc"), 10_000)
        c.put("a", ByteArray(4000)); c.put("b", ByteArray(4000))
        File(root, "dc/a.webp").setLastModified(1_000_000)        // a: long unused
        File(root, "dc/b.webp").setLastModified(2_000_000)
        c.get("b")                                                // (a hit touches it)
        c.put("c", ByteArray(4000))                               // 12 000 > 10 000: the oldest goes
        assertNull(c.get("a"), "the least recently used left")
        assertNotNull(c.get("b")); assertNotNull(c.get("c"))
        assertTrue(c.bytes() <= 10_000, "under the cap: ${c.bytes()}")
        repeat(20) { c.put("k$it", ByteArray(3000)) }
        assertTrue(c.bytes() <= 10_000, "still under the cap: ${c.bytes()}")
    }

    @Test
    fun aBigPictureIsDecodedOnceAndItsThumbComesFromDiskAfter() {
        val f = File(rx, "big.png"); f.writeBytes(PlatformImages.png(gradient(6000, 4000)))
        val before = ThumbCache.sourceDecodes.get()
        val a = assertNotNull(ThumbCache.thumb(f))
        assertTrue(maxOf(a.width, a.height) <= 256 && maxOf(a.width, a.height) >= 128, "a thumb, not the picture: ${a.width}x${a.height}")
        assertEquals(before + 1, ThumbCache.sourceDecodes.get())
        assertEquals(1, ThumbCache.diskCache().dir.listFiles()!!.count { it.name.endsWith(".webp") })
        ThumbCache.clearMemory()
        val b = assertNotNull(ThumbCache.thumb(f))
        assertEquals(before + 1, ThumbCache.sourceDecodes.get(), "the second request is the disk cache's: no decode of the source")
        assertEquals(a.width, b.width)
        // even without the source (the cache is keyed by path, time and size, but a hit needs no read of it)
        val kept = f.readBytes(); f.delete(); f.writeBytes(kept)   // (same size, new time: a new key)
        ThumbCache.clearMemory()
        assertNotNull(ThumbCache.thumb(f))
        assertEquals(before + 2, ThumbCache.sourceDecodes.get(), "a changed file is made again")
    }

    @Test
    fun thumbsOnDiskStayUnderTheCapAndMemoryIsBounded() {
        ThumbCache.diskMaxBytes = 6_000
        repeat(12) { i ->
            val f = File(rx, "p$i.png"); f.writeBytes(PlatformImages.png(gradient(200 + i, 150)))
            assertNotNull(ThumbCache.thumb(f))
        }
        assertTrue(ThumbCache.diskCache().bytes() <= 6_000, "disk ${ThumbCache.diskCache().bytes()}")
        assertTrue(ThumbCache.memoryCount() <= 200)
    }

    @Test
    fun aSmallPictureIsEnlargedByAWholeFactorAndABigOneFits() {
        // 144 x 144 in a phone's preview box (1000 x 1400 px): 6x, crisp
        val f = pixelFit(144f, 144f, 1000f, 1400f)
        assertTrue(f >= 3f && f == Math.floor(f.toDouble()).toFloat(), "whole and >= 3x: $f")
        assertEquals(androidx.compose.ui.graphics.FilterQuality.None, fitQuality(144f, 144f, 1000f, 1400f))
        // the PC's half window (680 x 640): still 4x
        assertTrue(pixelFit(144f, 144f, 680f, 640f) >= 4f)
        // 4000 x 3000 (decoded to 1280 x 960): never beyond the box
        val g = pixelFit(1280f, 960f, 1000f, 1400f)
        assertTrue(1280f * g <= 1000f + 0.5f && 960f * g <= 1400f, "fits: $g")
        assertEquals(androidx.compose.ui.graphics.FilterQuality.Medium, fitQuality(1280f, 960f, 1000f, 1400f))
        // and the decoder really keeps a big source to the cap
        val src = File(rx, "huge.png"); src.writeBytes(PlatformImages.png(gradient(4000, 3000)))
        val p = assertNotNull(ThumbCache.preview(src, 1280))
        assertTrue(maxOf(p.width, p.height) <= 1280, "${p.width}x${p.height}")
    }

    // ---- the screens

    @Test
    fun listGridSwitchIsRememberedAndTheViewerOpensAndCloses() {
        File(rx, "pic.png").writeBytes(PlatformImages.png(gradient(144, 144)))
        File(rx, "note.txt").writeText("hello")
        runDesktopComposeUiTest(420, 900) {
            setContent { Themed { StorageScreen(false) } }
            waitUntil(timeoutMillis = 10_000) { count("pic.png") > 0 }
            onNodeWithContentDescription("List").assertDoesNotExist()      // (one toggle: only the view a tap switches TO)
            onNodeWithContentDescription("Grid").performClick(); waitForIdle()
            onNodeWithContentDescription("Grid").assertDoesNotExist()
            assertEquals("grid", SettingsStore.current.storageView)
            assertTrue(File(org.phonon.app.appDataDir(), "settings.json").readText().contains("\"grid\""), "saved")
            waitUntil(timeoutMillis = 10_000) { ThumbCache.memoryCount() > 0 }
            waitForIdle()
            shot(onRoot().captureToImage(), "gallery_grid_narrow_en.png")
            // a tap on a picture opens it full-screen
            onNode(hasContentDescription("pic.png")).performClick(); waitForIdle()
            onNodeWithContentDescription("Close").assertExists()
            waitUntil(timeoutMillis = 10_000) { ThumbCache.previewCount() > 0 }
            waitForIdle()
            shot(onAllRoots(), "gallery_viewer_narrow_en.png")
            onNodeWithContentDescription("Close").performClick(); waitForIdle()
            onNodeWithContentDescription("Close").assertDoesNotExist()
            onNodeWithContentDescription("List").performClick(); waitForIdle()
            assertEquals("list", SettingsStore.current.storageView)
        }
    }

    private fun androidx.compose.ui.test.ComposeUiTest.onAllRoots(): androidx.compose.ui.graphics.ImageBitmap =
        onAllNodes(androidx.compose.ui.test.isRoot()).let { it[it.fetchSemanticsNodes().size - 1].captureToImage() }

    @Test
    fun anotherOrderStartsAtTheTop() {
        repeat(30) { i -> File(rx, "f_%02d.txt".format(i)).also { it.writeText("x"); it.setLastModified(1_700_000_000_000 + i * 60_000L) } }
        runDesktopComposeUiTest(420, 600) {
            setContent { Themed { StorageScreen(false) } }
            waitUntil(timeoutMillis = 10_000) { count("f_29.txt") > 0 }
            onNode(hasScrollToIndexAction()).performScrollToIndex(25); waitForIdle()
            assertEquals(0, count("f_29.txt"), "scrolled away from the newest")
            val resets = StorageNav.scrollResets
            onNodeWithText("Newest ↓").performClick(); waitForIdle()
            assertTrue(StorageNav.scrollResets > resets, "the list went back to the top")
            assertTrue(count("f_00.txt") > 0, "Oldest first, from its top")
            shot(onRoot().captureToImage(), "gallery_sort_narrow_en.png")
        }
    }

    @Test
    fun anOpenedCardDoesNotMoveWhenItsPreviewArrives() {
        File(rx, "p.png").writeBytes(PlatformImages.png(gradient(90, 60)))
        runDesktopComposeUiTest(420, 1000) {
            setContent { Themed { StorageScreen(false) } }
            waitUntil(timeoutMillis = 10_000) { ThumbCache.memoryCount() > 0 }
            waitForIdle()
            onNode(hasText("p.png"), useUnmergedTree = true).performClick(); waitForIdle()
            val first = onNodeWithText("Delete").getBoundsInRoot()
            waitUntil(timeoutMillis = 10_000) { ThumbCache.previewCount() > 0 }
            waitForIdle()
            assertEquals(first, onNodeWithText("Delete").getBoundsInRoot(), "the big picture changed nothing around it")
        }
    }

    @Test
    fun addPutsOwnFilesIntoToSendNeverOverAnotherAndRefusesTheTooBig() {
        val items = listOf(
            Incoming.Item("mine.txt", 5) { "hello".byteInputStream() },
            Incoming.Item("huge.bin", IncomingContent.MAX_BYTES + 1) { error("must not be read") })
        UiHooks.openFiles = { _, cb -> cb(items) }
        StorageModel.addFromPicker()
        waitFor { File(StorageModel.outboxDir, "mine.txt").exists() }
        assertEquals("hello", File(StorageModel.outboxDir, "mine.txt").readText())
        assertTrue(!File(StorageModel.outboxDir, "huge.bin").exists())
        StorageModel.addFromPicker()                                   // the same name again
        waitFor { File(StorageModel.outboxDir, "mine (1).txt").exists() }
        assertEquals("hello", File(StorageModel.outboxDir, "mine.txt").readText(), "the first is untouched")
        // without a several-files picker: the one-file picker is used
        UiHooks.openFiles = null
        val one = UiHooks.openFile
        try {
            UiHooks.openFile = { _, cb -> cb("one".toByteArray(), "single.txt") }
            StorageModel.addFromPicker()
            waitFor { File(StorageModel.outboxDir, "single.txt").exists() }
        } finally { UiHooks.openFile = one }
    }

    private fun waitFor(what: () -> Boolean) {
        val end = System.currentTimeMillis() + 10_000
        while (!what() && System.currentTimeMillis() < end) Thread.sleep(20)
        assertTrue(what(), "timed out")
    }

    /** A picture's pixels (the author, 2026-12-21): read once, kept beside its thumb on disk. */
    @Test
    fun aPictureSizeIsReadOnceAndKeptOnDisk() {
        val f = File(rx, "p.png").apply { writeBytes(PlatformImages.png(gradient(90, 60))) }
        assertEquals(90 to 60, ThumbCache.size(f))
        assertEquals(90 to 60, ThumbCache.peekSize(f), "in memory now")
        assertEquals(1, ThumbCache.diskCache().dir.listFiles()!!.count { it.name.endsWith(".dim") })
        ThumbCache.clearMemory()
        assertNull(ThumbCache.peekSize(f))
        assertEquals(90 to 60, ThumbCache.size(f), "from the .dim file")
        assertNull(ThumbCache.size(File(rx, "note.txt").apply { writeText("x") }), "not a picture")
        assertNull(ThumbCache.parseSize("garbage"))
    }

    /** The pixels on a list card, on a grid tile and in the viewer's bottom corner. */
    @Test
    fun thePictureSizeIsShownInTheListTheGridAndTheViewer() {
        File(rx, "p.png").writeBytes(PlatformImages.png(gradient(90, 60)))
        runDesktopComposeUiTest(420, 1000) {
            setContent { Themed { StorageScreen(false) } }
            waitUntil(timeoutMillis = 10_000) { count("90×60") > 0 }
            shot(onRoot().captureToImage(), "gallery_dims_list_narrow_en.png")
            SettingsStore.update { it.copy(storageView = "grid") }
            waitForIdle()
            waitUntil(timeoutMillis = 10_000) { count("90×60") > 0 }
            shot(onRoot().captureToImage(), "gallery_dims_grid_narrow_en.png")
            onAllNodes(hasContentDescription("p.png"))[0].performClick(); waitForIdle()
            waitUntil(timeoutMillis = 10_000) { ThumbCache.previewCount() > 0 }
            waitForIdle()
            shot(onAllRoots(), "gallery_dims_viewer_narrow_en.png")
        }
    }

    /** The opened card's picture is drawn at its final size from the first frame: the thumb
     *  standing in is not bigger than the picture that comes (the author, 2026-12-21: it was). */
    @Test
    fun anOpenedPictureKeepsItsSizeWhenTheBigOneComes() {
        File(rx, "p.png").writeBytes(PlatformImages.png(gradient(90, 60)))
        runDesktopComposeUiTest(420, 1000) {
            setContent { Themed { StorageScreen(false) } }
            waitUntil(timeoutMillis = 10_000) { ThumbCache.memoryCount() > 0 && ThumbCache.peekSize(File(rx, "p.png")) != null }
            waitForIdle()
            fun biggest() = onAllNodes(hasContentDescription("p.png"), useUnmergedTree = true).fetchSemanticsNodes()
                .maxOf { it.boundsInRoot.width }
            onNode(hasText("p.png"), useUnmergedTree = true).performClick(); waitForIdle()
            val first = biggest()
            waitUntil(timeoutMillis = 10_000) { ThumbCache.previewCount() > 0 }
            waitForIdle()
            assertEquals(first, biggest(), "the same size before and after the big picture")
        }
    }

    /** A message opens with its text in the first frame: read while its card was on the
     *  screen, so the buttons under it never move (the author, 2026-12-21: they jumped). */
    @Test
    fun anOpenedMessageDoesNotMoveWhenItsTextArrives() {
        val f = File(rx, "note.txt").apply { writeText("Hello\nfrom the other side\nof the air gap") }
        runDesktopComposeUiTest(420, 1000) {
            setContent { Themed { StorageScreen(false) } }
            waitUntil(timeoutMillis = 10_000) { MessageText.peek(f, f.lastModified()) != null }
            waitForIdle()
            mainClock.autoAdvance = false
            onNode(hasText("note.txt"), useUnmergedTree = true).performClick()
            mainClock.advanceTimeByFrame()
            val first = onNodeWithText("Delete").getBoundsInRoot()
            assertTrue(count("from the other side") > 0, "the text in the first frame")
            mainClock.autoAdvance = true
            Thread.sleep(300); waitForIdle()
            assertEquals(first, onNodeWithText("Delete").getBoundsInRoot(), "nothing moved")
        }
    }
}
