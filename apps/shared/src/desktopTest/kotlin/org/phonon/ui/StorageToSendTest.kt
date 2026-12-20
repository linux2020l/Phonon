package org.phonon.ui

import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.ComposeUiTest
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.runDesktopComposeUiTest
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import org.phonon.app.Pixels
import org.phonon.app.PlatformImages
import java.io.File
import java.nio.file.Files
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

/**
 * Storage step b: "Keep for later" on Transmit, the To send tab, "From Storage". All on
 * folders of the test's own (the received folder from Settings, the outbox overridden), the
 * queue emptied after; no sound, no clipboard, no user files.
 */
@OptIn(ExperimentalTestApi::class)
class StorageToSendTest {
    private lateinit var root: File
    private lateinit var rx: File
    private lateinit var box: File
    private lateinit var pngBytes: ByteArray

    @BeforeTest
    fun folders() {
        root = Files.createTempDirectory("phonon-tosend").toFile()
        rx = File(root, "rx").apply { mkdirs() }
        box = File(root, "outbox")
        val px = Pixels(64, 48).also { p -> for (i in p.argb.indices) p.argb[i] = (0xFF shl 24) or ((i % 64) * 4 shl 16) or ((i / 64) * 5 shl 8) or 0x80 }
        pngBytes = PlatformImages.png(px)
        File(rx, "got_picture.png").writeBytes(pngBytes)
        File(rx, "got_note.txt").writeText("a received note")
        SettingsStore.update { it.copy(receivedFolder = rx.path, wavFolder = File(root, "wav").path) }
        StorageModel.outboxOverride = box
        StorageNav.tab = StorageTab.ToSend
        StorageModel.say("")
        TxModel.keptNote = ""; TxModel.incomingNote = ""
        TxQueue.entries.clear(); TxQueue.note = ""
    }

    @AfterTest
    fun restore() {
        SettingsStore.update { Settings() }
        Lang.code = "en"
        StorageNav.tab = StorageTab.Received
        StorageModel.outboxOverride = null
        TxQueue.entries.clear(); TxQueue.note = ""
        TxModel.keptNote = ""; TxModel.incomingNote = ""
        TxModel.content = "picture"; TxModel.image = null; TxModel.imageName = ""
        TxModel.file = null; TxModel.fileName = ""; TxModel.text = ""
        AppNav.screen = Screen.Receive
        root.deleteRecursively()
    }

    @androidx.compose.runtime.Composable
    private fun Themed(w: Int, h: Int, content: @androidx.compose.runtime.Composable () -> Unit) =
        CompositionLocalProvider(LocalDensity provides Density(1f)) {
            PhononTheme(true) { org.phonon.ui2.V2Theme {
                Surface(Modifier.size(DpSize(w.dp, h.dp)), color = MaterialTheme.colorScheme.background) { content() }
            } }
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

    private fun ComposeUiTest.count(t: String) =
        onAllNodes(hasText(t, substring = true), useUnmergedTree = true).fetchSemanticsNodes(false).size

    private fun ComposeUiTest.listed(t: String) = waitUntil(timeoutMillis = 10_000) { count(t) > 0 }

    @Test
    fun keepForLaterPictureAndTextLandInToSendWithTheOriginalBytes() {
        runDesktopComposeUiTest(420, 900) {
            setContent { Themed(420, 900) { TransmitPhone() } }
            // a picked picture: the ORIGINAL bytes (not the encoded WebP) are what is kept
            runOnIdle { TxModel.content = "picture"; TxModel.setImage(pngBytes, "my photo.png", crop = false) }
            waitForIdle()
            onNodeWithText("Keep for later").performClick()
            waitUntil(timeoutMillis = 10_000) { File(box, "my photo.png").exists() }
            assertContentEquals(pngBytes, File(box, "my photo.png").readBytes())
            listed("Kept in To send: my photo.png")
            // a second tap never overwrites
            onNodeWithText("Keep for later").performClick()
            waitUntil(timeoutMillis = 10_000) { File(box, "my photo (1).png").exists() }
            // a text: named from its first words
            runOnIdle { TxModel.content = "text"; TxModel.text = "Meet at the bridge, 18:00" }
            waitForIdle()
            onNodeWithText("Keep for later").performClick()
            waitUntil(timeoutMillis = 10_000) { File(box, "Meet_at_the_bridge_18.txt").exists() }
            assertEquals("Meet at the bridge, 18:00", File(box, "Meet_at_the_bridge_18.txt").readText())
            // a file keeps its name and bytes
            runOnIdle { TxModel.content = "file"; TxModel.file = byteArrayOf(9, 8, 7); TxModel.fileName = "data.bin" }
            waitForIdle()
            onNodeWithText("Keep for later").performClick()
            waitUntil(timeoutMillis = 10_000) { File(box, "data.bin").exists() }
            assertContentEquals(byteArrayOf(9, 8, 7), File(box, "data.bin").readBytes())
            // ... and the To send list reads them
            StorageModel.refresh()
            waitUntil(timeoutMillis = 10_000) { StorageModel.outbox.size == 4 }
        }
    }

    @Test
    fun keepForLaterOnThePcLayoutToo() {
        runDesktopComposeUiTest(1400, 900) {
            setContent { Themed(1400, 900) { TransmitDesktop() } }
            runOnIdle { TxModel.content = "picture"; TxModel.setImage(pngBytes, "pc.png", crop = false) }
            waitForIdle()
            onNodeWithText("Keep for later").performClick()
            waitUntil(timeoutMillis = 10_000) { File(box, "pc.png").exists() }
            assertContentEquals(pngBytes, File(box, "pc.png").readBytes())
        }
    }

    @Test
    fun nothingToKeepSaysSoAndWritesNothing() {
        runOnMain {
            TxModel.content = "text"; TxModel.text = "  "
            assertTrue(!TxModel.canKeep)
            TxModel.keepForLater()
            assertTrue(TxModel.keptBad)
            assertTrue(!box.exists() || box.listFiles()!!.isEmpty())
        }
    }

    private fun runOnMain(block: () -> Unit) = block()

    @Test
    fun fromStoragePicksAReceivedPicture() {
        runDesktopComposeUiTest(420, 900) {
            runOnIdle { TxModel.content = "picture"; TxModel.image = null; AppNav.screen = Screen.Receive }
            setContent { Themed(420, 900) { TransmitPhone() } }
            waitForIdle()
            onNodeWithText("From Storage").performClick()
            listed("got_picture.png")
            // pictures only: the note is not offered for picture content
            assertEquals(0, count("got_note.txt"))
            shot(onAllNodes(isRoot())[0].captureToImage(), "from_storage_narrow_en.png")
            onNode(hasText("got_picture.png"), useUnmergedTree = true).performClick()
            waitUntil(timeoutMillis = 10_000) { TxModel.image != null }
            assertEquals("picture", TxModel.content)
            assertEquals("got_picture.png", TxModel.imageName)
            assertContentEquals(pngBytes, TxModel.image)
            assertEquals(Screen.Transmit, AppNav.screen)
            assertEquals(0, count("got_picture.png"), "the dialog is closed")
        }
    }

    @Test
    fun fromStorageOffersToSendFirstAndEverythingForAFile() {
        File(box.apply { mkdirs() }, "queued.zip").writeBytes(ByteArray(10))
        runDesktopComposeUiTest(420, 900) {
            runOnIdle { TxModel.content = "file"; TxModel.file = null }
            setContent { Themed(420, 900) { TransmitPhone() } }
            waitForIdle()
            onNodeWithText("From Storage").performClick()
            listed("queued.zip"); listed("got_note.txt"); listed("got_picture.png")
            onNode(hasText("queued.zip"), useUnmergedTree = true).performClick()
            waitUntil(timeoutMillis = 10_000) { TxModel.file != null }
            assertEquals("file", TxModel.content)
            assertEquals("queued.zip", TxModel.fileName)
            assertEquals(10, TxModel.file!!.size)
        }
    }

    @Test
    fun toSendTabListsAddsToQueueAndDeletes() {
        File(box.apply { mkdirs() }, "later.txt").writeText("later")
        runDesktopComposeUiTest(420, 900) {
            setContent { Themed(420, 900) { StorageScreen(false) } }
            listed("later.txt")
            shot(onRoot().captureToImage(), "tosend_narrow_en.png")
            onNode(hasText("later.txt"), useUnmergedTree = true).performClick(); waitForIdle()
            shot(onRoot().captureToImage(), "tosend_detail_narrow_en.png")
            onNodeWithText("Add to queue").performClick(); waitForIdle()
            assertEquals(1, TxQueue.entries.size)
            assertEquals("later.txt", TxQueue.entries[0].item.name)
            listed("Added to the queue")
            onNodeWithText("Delete").performClick(); waitForIdle()
            onNodeWithText("Delete for good").performClick()
            waitUntil(timeoutMillis = 10_000) { !File(box, "later.txt").exists() }
        }
    }

    @Test
    fun aReceivedItemCopiesIntoToSendAndStaysInReceived() {
        runDesktopComposeUiTest(420, 900) {
            runOnIdle { StorageNav.tab = StorageTab.Received }
            setContent { Themed(420, 900) { StorageScreen(false) } }
            listed("got_note.txt")
            onNode(hasText("got_note.txt"), useUnmergedTree = true).performClick(); waitForIdle()
            // (the tab's own title "To send" is there too: the action is the second one)
            val actions = onAllNodes(hasText("To send"), useUnmergedTree = true).fetchSemanticsNodes(false).size
            assertTrue(actions >= 2, "the tab and the action")
            onAllNodes(hasText("To send"))[1].performClick()
            waitUntil(timeoutMillis = 10_000) { File(box, "got_note.txt").exists() }
            assertEquals("a received note", File(box, "got_note.txt").readText())
            assertTrue(File(rx, "got_note.txt").exists(), "the original stays")
            listed("Kept in To send: got_note.txt")
        }
    }

    @Test
    fun screenshotsForLookingAt() {
        File(box.apply { mkdirs() }, "later.png").writeBytes(pngBytes)
        File(box, "memo.txt").writeText("later")
        for (lang in listOf("en", "uk")) {
            runDesktopComposeUiTest(420, 900) {
                Lang.code = lang
                runOnIdle { TxModel.content = "picture"; TxModel.setImage(pngBytes, "x.png", crop = false) }
                setContent { Themed(420, 900) { TransmitPhone() } }
                waitForIdle()
                shot(onRoot().captureToImage(), "transmit_picture_narrow_$lang.png")
                onNodeWithText(tr("From Storage")).performClick()
                listed("later.png")
                waitForIdle()
                shot(onAllNodes(isRoot())[0].captureToImage(), "from_storage_narrow_$lang.png")
                shot(onAllNodes(isRoot())[1].captureToImage(), "from_storage_narrow_dialog_$lang.png")
            }
            runDesktopComposeUiTest(1400, 900) {
                Lang.code = lang
                setContent { Themed(1400, 900) { TransmitDesktop() } }
                waitForIdle()
                shot(onRoot().captureToImage(), "transmit_picture_wide_$lang.png")
            }
            for ((wide, w) in listOf(false to 420, true to 1400)) runDesktopComposeUiTest(w, 900) {
                Lang.code = lang
                StorageNav.tab = StorageTab.ToSend
                setContent { Themed(w, 900) { StorageScreen(wide) } }
                listed("later.png")
                waitForIdle()
                shot(onRoot().captureToImage(), "tosend_${if (wide) "wide" else "narrow"}_$lang.png")
            }
        }
    }
}
