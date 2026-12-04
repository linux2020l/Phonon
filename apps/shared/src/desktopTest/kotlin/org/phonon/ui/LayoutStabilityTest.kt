package org.phonon.ui

import org.phonon.app.RxStatusView
import org.phonon.app.FileInfo
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ComposeUiTest
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.graphics.asSkiaBitmap
import androidx.compose.ui.test.runDesktopComposeUiTest
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.toSize
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import org.phonon.app.Pixels
import org.phonon.app.PlatformImages
import java.io.File
import kotlin.math.abs
import kotlin.reflect.KMutableProperty0
import kotlin.test.Test
import kotlin.test.assertTrue

/**
 * UI rework, automated check (2): RULES 5 "a panel's size and place never depend on
 * background work". A screen is drawn once and walked through the states a real session
 * passes (picked, encoding, building, built, playing, an error; listening, preamble, header,
 * a partial picture, complete, stopped). The states are set straight in the models, with
 * no core work, so every run is the same.
 *
 * After each step every element on screen that shows the SAME text in both states (a
 * button, a panel's title, a hint) must keep its rectangle to 0.5 px. An element whose
 * text changes (Transmit -> Stop) is not compared itself; what is around it is. Elements
 * that appear or vanish are listed in the report but not judged: the elements they push
 * are.
 *
 * The report goes to build/reports/layout-stability/SCREEN.txt, a picture of every state
 * to png/ beside it. A move that is accepted goes into knownMovers / knownSteps with its
 * reason.
 */
@OptIn(ExperimentalTestApi::class)
class LayoutStabilityTest {

    /** Elements (text prefix) that may move, with the reason (layout check L6, 2026-12-04). */
    private val knownMovers = mapOf(
        "PREAMBLE LOG" to "the last card: results, files and packets above it come with what arrives",
        "12:00:01  preamble" to "a line of the preamble log (the last card)",
        "No preambles yet." to "the preamble log's hint (the last card)",
    )

    /** Whole steps that may move things ("screen | from -> to"), with the reason. */
    private val knownSteps = mapOf(
        "Transmit phone | build failed -> crop open" to
            "the crop editor is a mode the user opens; on the phone the settings under it shift by its height",
        "Transmit phone | a build ends while cropping -> crop done" to "the crop editor closes (as above)",
    )

    @Test fun transmitPc() = check("Transmit PC", 1400, 900, txSteps()) { TransmitDesktop() }
    @Test fun transmitPhone() = check("Transmit phone", 412, 900, txSteps()) { CompactPhone { TransmitPhone() } }
    @Test fun receivePc() = check("Receive PC", 1400, 900, rxSteps()) { CompactUi { ReceiveScreen(true) } }
    @Test fun receivePhone() = check("Receive phone", 412, 900, rxSteps()) { CompactPhone { ReceiveScreen(false) } }
    @Test fun receiveFilePc() = check("Receive file PC", 1400, 900, rxFileSteps()) { CompactUi { ReceiveScreen(true) } }
    @Test fun receiveFilePhone() = check("Receive file phone", 412, 900, rxFileSteps()) { CompactPhone { ReceiveScreen(false) } }

    // ---- the states -------------------------------------------------------------------

    private class Step(val name: String, val set: () -> Unit)

    private val card: ByteArray by lazy {
        PlatformImages.png(Pixels(640, 480, IntArray(640 * 480) { 0xFF336699.toInt() }))
    }
    private val bitmap by lazy { PlatformImages.imageBitmap(Pixels(640, 480, IntArray(640 * 480) { 0xFF996633.toInt() })) }

    private fun txSteps(): List<Step> {
        val t = TxModel
        return listOf(
            Step("empty") {
                t.content = "picture"; t.image = null; t.imageName = ""; t.preview = null; t.info = ""
                t.editing = false; t.encoding = false; t.building = false; t.playing = false
                t.mapRows = emptyList(); t.blocks = emptyList(); t.builtKey = null; t.failedKey = null
                t.plan = ""; t.playNote = ""; t.airtime = 0.0; t.playingAirtime = 0.0; t.position = 0.0
                t.quality = 50f; t.modem = "air-16qam"; t.family = "digital"; t.encrypt = false
            },
            Step("picked") { t.image = card; t.imageName = "card.png" },
            Step("encoding") { t.encoding = true },
            Step("encoded") {
                t.encoding = false; t.preview = bitmap; t.info = "640×480 → 640×480 · 18.2 kB · WebP 50"
            },
            Step("building") { t.building = true },
            Step("built") {
                t.building = false
                t.mapRows = listOf(MapRowTx(0, "pic", 40, 48), MapRowTx(1, "pic2", 12, 16))
                t.blocks = listOf(TxBlockUi(0.0, 7.0, (0 until 24).map { 0 to it }),
                    TxBlockUi(7.0, 14.0, (24 until 48).map { 0 to it } + (0 until 16).map { 1 to it }))
                t.airtime = 14.0; t.plan = "air-16qam · 14.0 s · 2 blocks · 64 packets"; t.builtKey = t.key()
            },
            Step("playing") { t.playing = true; t.playingAirtime = 14.0; t.position = 5.0 },
            Step("played") { t.playing = false; t.position = 0.0; t.playNote = "Sent: 14.0 s." },
            Step("changed (rebuilding)") { t.quality = 80f; t.building = true },
            Step("build failed") {
                t.building = false; t.builtKey = null; t.failedKey = t.key(); t.plan = "Error: test failure"
            },
            // C3: the crop editor is open and a build ends (its map, for the settings in force)
            Step("crop open") { t.failedKey = null; t.plan = ""; t.editing = true },
            Step("a build ends while cropping") { t.builtKey = t.key(); t.plan = "air-16qam · 14.0 s · 2 blocks" },
            Step("crop done") { t.editing = false },
        )
    }

    private fun status(vararg lit: Pair<String, String>, snr: Double? = null, progress: String = ""): RxStatusView {
        fun l(n: String) = lit.firstOrNull { it.first == n }?.second ?: "off"
        return RxStatusView(input = l("input"), pilot = l("pilot"), preamble = l("preamble"), header = l("header"),
            data = l("data"), picture = l("picture"), snrDb = snr, needDb = snr?.let { 14.0 },
            text = snr?.let { "SNR %.1f dB (needs ~14 for air-16qam: margin %+.1f)".format(java.util.Locale.US, it, it - 14) } ?: "",
            progress = progress)
    }

    private fun rxReset() {
        val m = RxModel
        m.listening = false; m.stopping = false; m.statusLine = "Press Listen and put the device next to the radio's speaker."
        m.levelDb = null; m.status = null; m.picture = null; m.caption = ""; m.result = null
        m.file = null; m.savedFile = null; m.voicePath = null
        m.log.clear(); m.saved.clear(); m.mapRows.clear(); m.mapCells.clear(); m.mapVersion++
    }

    private fun rxSteps(): List<Step> {
        val m = RxModel
        return listOf(
            Step("idle") { rxReset() },
            Step("listening") {
                m.listening = true; m.statusLine = "Listening…"; m.levelDb = -32.0; m.status = status("input" to "ok")
            },
            Step("preamble") {
                m.status = status("input" to "ok", "pilot" to "ok", "preamble" to "ok", snr = 21.0)
                m.log.add(0, "12:00:01  preamble  air-16qam  df +0.4 Hz")
            },
            Step("header") {
                m.status = status("input" to "ok", "pilot" to "ok", "preamble" to "ok", "header" to "ok", snr = 21.0,
                    progress = "air-16qam — picture, 18 kB")
                m.mapRows[0] = MapRowRx(0, "pic", 40, 40); m.mapVersion++
            },
            Step("partial picture") {
                m.status = status("input" to "ok", "pilot" to "ok", "preamble" to "ok", "header" to "ok", "data" to "ok",
                    "picture" to "warn", snr = 20.0, progress = "air-16qam — picture, 18 kB: 22 of 40")
                for (i in 0 until 22) m.mapCells.add(i.toLong())
                m.mapRows[0] = MapRowRx(0, "pic", 40, 40); m.mapVersion++
                m.picture = bitmap; m.caption = "picture 640×480 · 18 kB"
            },
            Step("complete") {
                m.status = status("input" to "ok", "pilot" to "ok", "preamble" to "ok", "header" to "ok", "data" to "ok",
                    "picture" to "ok", snr = 20.0, progress = "air-16qam — picture, 18 kB: complete")
                for (i in 0 until 44) m.mapCells.add(i.toLong())
                m.mapRows[0] = MapRowRx(0, "pic", 40, 44); m.mapVersion++
                m.result = RxResult("Picture received", true, listOf("air-16qam · 14.0 s · SNR 20 dB", "18 kB · CRC OK"))
                m.saved.add(0, SavedItem("2026-12-04_12-00-15_received.webp", true))
            },
            Step("stopping") { m.stopping = true },
            Step("stopped") { m.listening = false; m.stopping = false; m.statusLine = "Stopped after 40 s" },
            Step("next listen") {
                m.listening = true; m.statusLine = "Listening…"; m.status = status("input" to "ok")
            },
        )
    }

    /** A file arrives instead of a picture (the file card instead of the picture area). */
    private fun rxFileSteps(): List<Step> {
        val m = RxModel
        fun info(parts: Int, complete: Boolean) =
            FileInfo(name = "notes.txt", size = 4200, parts = parts, n = 3, complete = complete, crcOk = complete)
        return listOf(
            Step("idle") { rxReset() },
            Step("listening") { m.listening = true; m.statusLine = "Listening…"; m.status = status("input" to "ok") },
            Step("header") {
                m.status = status("input" to "ok", "preamble" to "ok", "header" to "ok", snr = 18.0,
                    progress = "narrow-qpsk — file, 4.2 kB")
                m.mapRows[0] = MapRowRx(0, "file", 12, 12); m.mapVersion++
            },
            Step("file arriving") { m.file = info(1, false) },
            Step("file complete") {
                m.file = info(3, true); m.savedFile = "x"
                m.result = RxResult("File received", true, listOf("notes.txt · 4.2 kB · CRC OK"))
            },
        )
    }

    // ---- the check ----------------------------------------------------------------------

    /** The phone's touch targets stay (no CompactUi), only the density is pinned to 1. */
    @Composable private fun CompactPhone(content: @Composable () -> Unit) = content()

    private fun check(screen: String, w: Int, h: Int, steps: List<Step>, content: @Composable () -> Unit) {
        val saved = saveModels()
        val report = StringBuilder("== $screen (${w}×$h dp)\n")
        val moves = mutableListOf<String>()
        try {
            runDesktopComposeUiTest(w, h) {
                runOnIdle { steps.first().set() }
                setContent {
                    CompositionLocalProvider(LocalDensity provides Density(1f)) {
                        Box(Modifier.size(DpSize(w.dp, h.dp))) { PhononTheme(true) { content() } }
                    }
                }
                waitForIdle()
                var before = anchors()
                var prev = steps.first().name
                for (s in steps.drop(1)) {
                    runOnIdle { s.set() }
                    waitForIdle()
                    val after = anchors()
                    val changed = before.keys.filter { it in after && !same(before[it]!!, after[it]!!) }
                    // a word set bold (a lit lamp, the selected tab) is a pixel or two wider in
                    // the same row: listed, not judged
                    val (jit, moving) = changed.partition { jitter(before[it]!!, after[it]!!) }
                    val (ok, real) = moving.partition { k -> knownMovers.keys.any { k.startsWith(it) } }
                    val moved = real.map { k -> "'${k.substringBefore('#').take(40)}' ${delta(before[k]!!, after[k]!!)}" }
                    val came = after.keys.filter { it !in before }.map { it.substringBefore('#').take(30) }
                    val went = before.keys.filter { it !in after }.map { it.substringBefore('#').take(30) }
                    val key = "$screen | $prev -> ${s.name}"
                    report.append("$prev -> ${s.name}: ")
                    report.append(if (moved.isEmpty()) "stable" else "${moved.size} MOVED")
                    if (came.isNotEmpty()) report.append("; appeared ${came.size}: ${came.take(4)}")
                    if (went.isNotEmpty()) report.append("; vanished ${went.size}: ${went.take(4)}")
                    if (ok.isNotEmpty()) report.append("; accepted ${ok.size}: ${ok.map { it.substringBefore('#').take(30) }.take(3)}")
                    if (jit.isNotEmpty()) report.append("; font jitter ${jit.size}: ${jit.map { it.substringBefore('#') }.take(4)}")
                    report.append('\n')
                    moved.take(6).forEach { report.append("     $it\n") }
                    if (moved.size > 6) report.append("     … ${moved.size - 6} more\n")
                    if (moved.isNotEmpty() && key !in knownSteps) moves += "$key: ${moved.size} moved, e.g. ${moved.first()}"
                    shot(screen, steps.indexOf(s), s.name)
                    before = after; prev = s.name
                }
            }
        } finally {
            restoreModels(saved)
            writeReport(screen, report.toString())
        }
        assertTrue(moves.isEmpty(), "layout moved with the state (RULES 5):\n" + moves.joinToString("\n"))
    }

    /** A picture of each state, to look at (build/reports/layout-stability/png). */
    private fun ComposeUiTest.shot(screen: String, i: Int, step: String) {
        val img = onRoot().captureToImage().asSkiaBitmap()
        val data = org.jetbrains.skia.Image.makeFromBitmap(img).encodeToData(org.jetbrains.skia.EncodedImageFormat.PNG) ?: return
        val f = File("build/reports/layout-stability/png/${screen.replace(' ', '_')}_%02d_${step.replace(' ', '_')}.png".format(i))
        f.parentFile.mkdirs()
        f.writeBytes(data.bytes)
    }

    /** Every element with text: its text (+ #n among equal texts, in tree order) -> its rectangle. */
    private fun ComposeUiTest.anchors(): Map<String, Rect> {
        val all = onAllNodes(SemanticsMatcher("any") { true }).fetchSemanticsNodes().mapNotNull { n ->
            val text = (n.config.getOrNull(SemanticsProperties.Text)?.joinToString(" ") { it.text } ?: "") +
                (n.config.getOrNull(SemanticsProperties.EditableText)?.text?.let { " [$it]" } ?: "")
            // unclipped: an element scrolled out of view keeps its real place and size
            if (text.isBlank()) null else text to Rect(n.positionInRoot, n.size.toSize())
        }
        // a text shown twice ("—" of the level and of the SNR) cannot be told apart between
        // two states: only texts shown once are compared
        val count = all.groupingBy { it.first }.eachCount()
        return all.filter { count[it.first] == 1 }.associate { "${it.first}#1" to it.second }
    }

    private fun same(a: Rect, b: Rect) =
        abs(a.left - b.left) < 0.5f && abs(a.top - b.top) < 0.5f && abs(a.width - b.width) < 0.5f && abs(a.height - b.height) < 0.5f

    private fun jitter(a: Rect, b: Rect) = abs(a.top - b.top) < 0.5f && abs(a.height - b.height) < 0.5f &&
        abs(a.left - b.left) <= 3f && abs(a.width - b.width) <= 3f

    private fun delta(a: Rect, b: Rect): String = buildList {
        fun d(name: String, x: Float, y: Float) { if (abs(y - x) >= 0.5f) add("$name %+.0f".format(y - x)) }
        d("x", a.left, b.left); d("y", a.top, b.top); d("w", a.width, b.width); d("h", a.height, b.height)
    }.joinToString(" ")

    private fun writeReport(screen: String, text: String) {
        // (the tests run in apps/shared)
        val f = File("build/reports/layout-stability/${screen.replace(' ', '_')}.txt")
        f.parentFile.mkdirs()
        f.writeText(text)
        println(text)
    }

    // ---- the models are shared objects: put back what the steps changed ------------------

    private fun props(): List<KMutableProperty0<*>> {
        val t = TxModel; val m = RxModel
        return listOf(t::content, t::image, t::imageName, t::preview, t::info, t::editing, t::encoding, t::building,
            t::playing, t::mapRows, t::blocks, t::builtKey, t::failedKey, t::plan, t::playNote, t::airtime,
            t::playingAirtime, t::position, t::quality, t::modem, t::family, t::encrypt,
            m::listening, m::stopping, m::statusLine, m::levelDb, m::status, m::picture, m::caption, m::result,
            m::file, m::savedFile, m::voicePath)
    }

    private fun saveModels(): List<Any?> = props().map { it.get() } +
        listOf(RxModel.log.toList(), RxModel.saved.toList(), RxModel.mapRows.toMap(), RxModel.mapCells.toSet())

    @Suppress("UNCHECKED_CAST")
    private fun restoreModels(v: List<Any?>) {
        val p = props()
        p.forEachIndexed { i, prop -> (prop as KMutableProperty0<Any?>).set(v[i]) }
        val m = RxModel
        m.log.clear(); m.log.addAll(v[p.size] as List<String>)
        m.saved.clear(); m.saved.addAll(v[p.size + 1] as List<SavedItem>)
        m.mapRows.clear(); m.mapRows.putAll(v[p.size + 2] as Map<Int, MapRowRx>)
        m.mapCells.clear(); m.mapCells.addAll(v[p.size + 3] as Set<Long>)
        m.mapVersion++
    }
}

