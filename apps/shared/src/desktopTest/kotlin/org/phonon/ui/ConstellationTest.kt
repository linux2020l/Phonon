package org.phonon.ui

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.runDesktopComposeUiTest
import org.phonon.app.ConstellationView
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** The receive panel: waterfall or constellation, switched by a tap; nothing moves. */
@OptIn(ExperimentalTestApi::class)
class ConstellationTest {
    @AfterTest
    fun defaults() {
        SettingsStore.update { Settings() }
        RxModel.constellation = emptyList()
    }

    private fun view(modem: String, vararg p: Int) = ConstellationView(modem, 4, 20.0, p.toList())

    @Test
    fun theLastTwoBlocksOfOneModemAreShown() {
        val (a, b, c) = listOf(view("air-16qam", 1, 1), view("air-16qam", 2, 2), view("air-16qam", 3, 3))
        val two = withNewest(withNewest(emptyList(), a), b)
        assertEquals(listOf(b, a), two)
        assertEquals(two, withNewest(two, b))                // the same block again
        assertEquals(listOf(c, b), withNewest(two, c))
        val other = view("air-64qam", 4, 4)
        assertEquals(listOf(other), withNewest(two, other))
        assertEquals(emptyList(), withNewest(two, ConstellationView("fsk4")))
    }

    /** The points the decoder hardly trusts are the faint ones; with no trust told all are bright. */
    @Test
    fun weakPointsAreFaint() {
        assertEquals(listOf(listOf(0), emptyList(), listOf(2), emptyList(), listOf(1, 3)),
            shades(4, byteArrayOf(0, 255.toByte(), 128.toByte(), 210.toByte())))
        assertEquals(listOf(0, 1, 2), shades(3, ByteArray(0)).last())
    }

    /** A small M-FSK block: 16 symbols of 16 tones, an array at 0, two symbols picked wrong. */
    private fun mfskView(): ConstellationView {
        val n = 16; val m = 16
        val sent = List(n) { (it * 5) % m }
        val picked = sent.mapIndexed { i, t -> if (i == 9 || i == 12) (t + 3) % m else t }
        val levels = ByteArray(n * m) { i -> if (i % m == sent[i / m]) 230.toByte() else 20 }
        return ConstellationView("fsk16", symbols = org.phonon.app.SymbolMapView(m, n,
            kotlin.io.encoding.Base64.encode(levels), sent, picked, listOf(0)))
    }

    @Test
    fun anMfskBlockShowsItsSymbolMap() {
        val v = mfskView()
        assertEquals(2, v.symbols!!.wrong)
        // its map alone, whatever was shown
        assertEquals(listOf(v), withNewest(listOf(view("air-16qam", 1, 1)), v))
        runDesktopComposeUiTest(420, 1000) {
            SettingsStore.update { Settings(constellation = true) }
            RxModel.constellation = listOf(v)
            setContent { PhononTheme(true) { org.phonon.ui2.ReceiveScreen2(false) } }
            waitForIdle()
            onNode(hasText(trf("%d of %d symbols wrong (%.1f %%)", 2, 16, 12.5), substring = true), useUnmergedTree = true)
                .assertExists()
            // arriving: 6 of 16 symbols, no verdict yet
            val sm = v.symbols!!
            val lv = kotlin.io.encoding.Base64.decode(sm.levels).copyOf(6 * 16)
            RxModel.constellation = listOf(v.copy(symbols = sm.copy(levels = kotlin.io.encoding.Base64.encode(lv),
                sent = emptyList(), picked = sm.picked.take(6))))
            waitForIdle()
            onNode(hasText(trf("symbol %d of %d · decoding at the end", 6, 16), substring = true), useUnmergedTree = true)
                .assertExists()
            shot(onRoot().captureToImage(), "symbol_map_live.png")
        }
    }

    /** (PHONON_SHOT=<dir>: the screen as a PNG there, to look at; nothing by default) */
    private fun shot(img: androidx.compose.ui.graphics.ImageBitmap, name: String) {
        val dir = System.getenv("PHONON_SHOT") ?: return
        java.io.File(dir, name).writeBytes(org.jetbrains.skia.Image.makeFromBitmap(
            org.jetbrains.skia.Bitmap().also { b -> b.allocN32Pixels(img.width, img.height); val px = IntArray(img.width * img.height)
                img.readPixels(px); b.installPixels(org.jetbrains.skia.ImageInfo.makeN32Premul(img.width, img.height),
                    ByteArray(px.size * 4).also { bytes -> java.nio.ByteBuffer.wrap(bytes).order(java.nio.ByteOrder.LITTLE_ENDIAN).asIntBuffer().put(px) },
                    img.width * 4) }).encodeToData()!!.bytes)
    }

    /** fsk16's real block size (538 symbols, columns under 1 dp on a phone), 12 % wrong: the
     *  verdict is there; the marks are looked at on PHONON_SHOT's picture (the author,
     *  2026-12-20: the old 1.5 dp marks could hardly be seen). */
    @Test
    fun aDenseDecodedMapStillShowsItsWrongSymbols() {
        val n = 538; val m = 16
        val rnd = java.util.Random(7)
        val sent = List(n) { rnd.nextInt(m) }
        val picked = sent.map { t -> if (rnd.nextInt(100) < 12) (t + 1 + rnd.nextInt(m - 1)) % m else t }
        val levels = ByteArray(n * m) { i -> if (i % m == sent[i / m]) (150 + rnd.nextInt(90)).toByte() else rnd.nextInt(70).toByte() }
        val v = ConstellationView("fsk16", symbols = org.phonon.app.SymbolMapView(m, n,
            kotlin.io.encoding.Base64.encode(levels), sent, picked, listOf(0, 269)))
        val w = v.symbols!!.wrong
        assertTrue(w in 40..90, "$w wrong")
        runDesktopComposeUiTest(420, 1000) {
            SettingsStore.update { Settings(constellation = true) }
            RxModel.constellation = listOf(v)
            setContent { PhononTheme(true) { org.phonon.ui2.ReceiveScreen2(false) } }
            waitForIdle()
            onNode(hasText(trf("%d of %d symbols wrong (%.1f %%)", w, n, 100.0 * w / n), substring = true), useUnmergedTree = true)
                .assertExists()
            shot(onRoot().captureToImage(), "symbol_map_dense.png")
        }
    }

    @Test
    fun everyPointStaysOnThePlot() {
        for (levels in listOf(2, 4, 8, 64)) {
            val outer = onPlot(1000f, levels)
            val step = 2 * outer / (levels - 1)
            assertEquals(1f, outer + step / 2, 1e-4f, "$levels levels: half a step around the outer points")
            assertEquals(1f, onPlot(32767f, levels))
            assertEquals(-1f, onPlot(-32768f, levels))
        }
        assertEquals(listOf("16QAM", "1024QAM", "QPSK"),
            listOf("ultra-16qam", "air-1024qam-lo64", "narrow-qpsk").map(::modulationOf))
    }

    @Test
    fun aTapSwitchesAndNothingMoves() {
        for ((wide, w) in listOf(false to 420, true to 1400)) runDesktopComposeUiTest(w, 1000) {
            SettingsStore.update { Settings() }
            setContent { PhononTheme(true) { org.phonon.ui2.ReceiveScreen2(wide) } }
            val panel = onNode(SemanticsMatcher("the panel") {
                it.config.getOrNull(SemanticsActions.OnClick)?.label == tr("Switch waterfall / constellation") })
            val before = panel.fetchSemanticsNode().boundsInRoot
            panel.performClick()
            waitForIdle()
            assertTrue(SettingsStore.current.constellation)
            assertEquals(before, panel.fetchSemanticsNode().boundsInRoot, "wide=$wide: empty")
            RxModel.constellation = listOf(view("air-16qam", 1000, 1000, -333, 333))
            waitForIdle()
            onNode(hasText("16QAM", substring = true), useUnmergedTree = true).assertExists()
            assertEquals(before, panel.fetchSemanticsNode().boundsInRoot, "wide=$wide: with points")
            panel.performClick()
            waitForIdle()
            assertEquals(false, SettingsStore.current.constellation)
        }
    }

    /** Errors by the tone sent (the author, 2026-12-21, in place of the symbol map). */
    @Test
    fun errorsAreCountedByTheToneSent() {
        val m = mfskView().symbols!!
        val bars = toneErrors(m)
        assertEquals(16, bars.size)
        assertEquals(16, bars.sumOf { it.sent })
        // symbols 9 and 12 were sent on tones 45 % 16 = 13 and 60 % 16 = 12
        assertEquals(listOf(12, 13), bars.filter { it.wrong > 0 }.map { it.lo })
        // 256 tones: merged into 64 bars of 4
        val big = org.phonon.app.SymbolMapView(256, 4, "", listOf(0, 3, 4, 255), listOf(0, 1, 4, 255), emptyList())
        val b = toneErrors(big)
        assertEquals(64, b.size)
        assertEquals(ToneBar(0, 3, 2, 1), b[0])
        assertEquals(ToneBar(252, 255, 1, 0), b[63])
        assertEquals(emptyList(), toneErrors(big.copy(sent = emptyList())), "nothing before it decodes")
    }

    /** The last block's error count stays on the waterfall (the panel not switched). */
    @Test
    fun theWaterfallShowsTheLastBlocksErrors() = runDesktopComposeUiTest(420, 1000) {
        SettingsStore.update { Settings(constellation = false) }
        RxModel.mfskErrors = MfskErrors("fsk16", 2, 16)
        try {
            setContent { PhononTheme(true) { org.phonon.ui2.ReceiveScreen2(false) } }
            waitForIdle()
            onNode(hasText(trf("%d/%d wrong (%.1f %%)", 2, 16, 12.5), substring = true), useUnmergedTree = true).assertExists()
            shot(onRoot().captureToImage(), "mfsk_errors_waterfall.png")
            // switched by hand: the errors by tone
            RxModel.constellation = listOf(mfskView())
            SettingsStore.update { it.copy(constellation = true) }
            waitForIdle()
            onNode(hasText(tr("by tone"), substring = true), useUnmergedTree = true).assertExists()
            shot(onRoot().captureToImage(), "mfsk_errors_by_tone.png")
        } finally { RxModel.mfskErrors = null; RxModel.constellation = emptyList(); SettingsStore.update { Settings() } }
    }
}
