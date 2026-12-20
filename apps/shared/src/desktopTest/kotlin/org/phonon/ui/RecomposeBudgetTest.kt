package org.phonon.ui

import org.phonon.app.RxStatusView
import org.phonon.app.FileInfo
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Composer
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.CompositionTracer
import androidx.compose.runtime.InternalComposeTracingApi
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.runDesktopComposeUiTest
import androidx.compose.ui.unit.Density
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import org.phonon.app.Pixels
import org.phonon.app.PlatformImages
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger
import kotlin.reflect.KMutableProperty0
import kotlin.test.Test
import kotlin.test.assertTrue

/**
 * UI rework, automated check (4): what a frequent change costs in composition. Compose's
 * own tracer (the compiler puts a trace call into every composable function) counts which
 * functions run again after one change: a playback position, an input level, a status, a
 * new packet, one airtime. Each has a budget (about 1.5x what it costs now) and a list of
 * functions that must not run for it. Before the budget fixes (2026-12-04): one airtime
 * composed the whole modem list (189 calls, now 15: a row reads its own value through
 * derivedStateOf), a status every lamp segment (145, now 46: LampStripOf skips equal
 * lamps), a quality step on the phone the whole content section (273, now 102).
 * Report: build/reports/recompose-budget.
 */
@OptIn(ExperimentalTestApi::class, InternalComposeTracingApi::class)
class RecomposeBudgetTest {

    /** Function name (as the compiler names it) -> how many times it ran. */
    private val calls = ConcurrentHashMap<String, AtomicInteger>()

    private val tracer = object : CompositionTracer {
        override fun isTraceInProgress() = true
        override fun traceEventStart(key: Int, dirty1: Int, dirty2: Int, info: String) {
            calls.computeIfAbsent(info.substringBefore(" (")) { AtomicInteger() }.incrementAndGet()
        }
        override fun traceEventEnd() {}
    }
    private val off = object : CompositionTracer {
        override fun isTraceInProgress() = false
        override fun traceEventStart(key: Int, dirty1: Int, dirty2: Int, info: String) {}
        override fun traceEventEnd() {}
    }

    /** One change; [budget]: at most this many composable calls (about 1.5x the measured
     *  count); [never]: functions of ours that must not run for it. */
    private class Step(val name: String, val budget: Int, val never: List<String> = emptyList(), val set: () -> Unit)

    private val bitmap by lazy { PlatformImages.imageBitmap(Pixels(640, 480, IntArray(640 * 480) { 0xFF996633.toInt() })) }

    @Test fun transmitPc() = measure("Transmit PC", 1400, 900, txSetup, txSteps) { TransmitDesktop() }
    @Test fun transmitPhone() = measure("Transmit phone", 412, 900, txSetup, txSteps) { TransmitPhone() }
    @Test fun receivePc() = measure("Receive PC", 1400, 900, rxSetup, rxSteps) { CompactUi { org.phonon.ui2.ReceiveScreen2(true) } }
    @Test fun receivePhone() = measure("Receive phone", 412, 900, rxSetup, rxSteps) { org.phonon.ui2.ReceiveScreen2(false) }

    private val txSetup: () -> Unit = {
        val t = TxModel
        t.content = "picture"; t.editing = false; t.encoding = false; t.building = false
        t.image = PlatformImages.png(Pixels(64, 48, IntArray(64 * 48) { 0xFF336699.toInt() })); t.preview = bitmap
        t.info = "640×480 → 640×480 · 18.2 kB"; t.modem = "air-16qam"; t.family = "digital"; t.quality = 50f
        t.mapRows = listOf(MapRowTx(0, "pic", 40, 48), MapRowTx(1, "pic2", 12, 16))
        t.blocks = listOf(TxBlockUi(0.0, 7.0, (0 until 24).map { 0 to it }),
            TxBlockUi(7.0, 14.0, (24 until 48).map { 0 to it } + (0 until 16).map { 1 to it }))
        t.airtime = 14.0; t.plan = "air-16qam · 14.0 s"; t.builtKey = t.key(); t.playNote = ""
        t.playing = true; t.playingAirtime = 14.0; t.position = 5.0
    }
    private val txSteps = listOf(
        Step("position +0.1 s", 45, listOf("TxModemTable", "TxModems", "TxContentSettings", "TxContent", "TxMainArea", "TxToolbar")) { TxModel.position += 0.1 },
        Step("position into the next block", 45, listOf("TxModemTable", "TxModems", "TxContentSettings", "TxMainArea")) { TxModel.position = 7.5 },
        Step("one airtime arrives", 25, listOf("DeskModemRow", "PhoneModemRow").map { "$it@2" }) { TxModel.airtimes["air-qpsk"] = (TxModel.airtimes["air-qpsk"] ?: 30.0) + 1 },
        Step("play note", 10) { TxModel.playNote = "note ${System.nanoTime()}" },
        Step("quality 50 -> 51", 150, listOf("TxModemTable", "TxModems", "TxContent", "Dropdown")) { TxModel.quality = 51f },
    )

    private fun status(snr: Double) = RxStatusView(input = "ok", pilot = "ok", preamble = "ok", header = "ok",
        data = "ok", picture = "warn", snrDb = snr, needDb = 14.0, text = "SNR $snr dB",
        progress = "air-16qam — picture, 18 kB: 22 of 40")
    private val rxSetup: () -> Unit = {
        val m = RxModel
        m.listening = true; m.stopping = false; m.statusLine = "Listening…"; m.levelDb = -32.0; m.status = status(20.0)
        m.picture = bitmap; m.caption = "picture 640×480"; m.result = null; m.file = null
        m.mapRows.clear(); m.mapCells.clear(); m.mapRows[0] = MapRowRx(0, "pic", 40, 40)
        for (i in 0 until 20) m.mapCells.add(i.toLong())
        m.mapVersion++
        m.log.clear(); m.log.add("12:00:01  preamble  air-16qam")
    }
    // (UI v2's names: org.phonon.ui2.*; the lamp strip and the packet strip are org.phonon.ui's)
    private val S = "org.phonon.ui2.Status"
    private val P = "org.phonon.ui2.Picture"
    private val L = listOf("org.phonon.ui2.LogFolded", "org.phonon.ui2.LogLines")
    private val rxSteps = listOf(
        Step("level -32 -> -31 dBFS", 60, listOf("LampStrip", P, "RxPacketStrip") + L) { RxModel.levelDb = (RxModel.levelDb ?: -32.0) + 1 },
        Step("status: SNR 20.0 -> 20.1", 70, listOf("LampStripOf", "LampStrip.segment", P, "RxPacketStrip")) { RxModel.status = status(20.1) },
        Step("one packet arrives", 20, listOf(S, P) + L) { RxModel.mapCells.add(25L); RxModel.mapVersion++ },
        // 25: on a phone the folded log's header (chevron, title, "2 preambles") composes again
        Step("a log line", 25, listOf(S, P, "RxPacketStrip")) { RxModel.log.add(0, "12:00:02  preamble  air-16qam") },
        Step("the picture grows", 10, listOf(S, "RxPacketStrip")) { RxModel.picture = PlatformImages.imageBitmap(Pixels(640, 480, IntArray(640 * 480))) },
    )

    private fun measure(screen: String, w: Int, h: Int, setup: () -> Unit, steps: List<Step>, content: @Composable () -> Unit) {
        val saved = props().map { it.get() }
        val report = StringBuilder("== $screen (${w}×$h dp)\n")
        val over = mutableListOf<String>()
        try {
            runDesktopComposeUiTest(w, h) {
                runOnIdle { setup() }
                setContent {
                    CompositionLocalProvider(LocalDensity provides Density(1f)) { PhononTheme(true) { org.phonon.ui2.V2Theme { content() } } }
                }
                waitForIdle()
                // the airtimes of the modem table are computed in the background after the
                // first composition; their end (airtimesPending -> false) redraws the table.
                // Measured inside a step it would be charged to that step (a race: the first
                // step failed now and then), so the steps start once they are in.
                waitUntil(timeoutMillis = 20_000) { !TxModel.airtimesPending }
                waitForIdle()
                for (s in steps) {
                    Composer.setTracer(tracer)
                    calls.clear()
                    runOnIdle { s.set() }
                    waitForIdle()
                    Composer.setTracer(off)
                    val total = calls.values.sumOf { it.get() }
                    val ours = calls.entries.filter { it.key.startsWith("org.phonon") }
                        .sortedByDescending { it.value.get() }.map { "${it.key.removePrefix("org.phonon.ui.")} ${it.value.get()}" }
                    report.append("${s.name}: $total composable calls (budget ${s.budget}); ours: $ours\n")
                    if (total > s.budget) over += "$screen | ${s.name}: $total composable calls, budget ${s.budget}"
                    // "name@n": the function may run, but fewer than n times (default 1: never)
                    for (n in s.never) {
                        val (name, limit) = n.split('@').let { it[0] to (it.getOrNull(1)?.toInt() ?: 1) }
                        val ran = calls.entries.filter { it.key.removePrefix("org.phonon.ui.") == name }.sumOf { it.value.get() }
                        if (ran >= limit) over += "$screen | ${s.name}: $name ran $ran times"
                    }
                }
            }
        } finally {
            Composer.setTracer(off)
            @Suppress("UNCHECKED_CAST") props().forEachIndexed { i, p -> (p as KMutableProperty0<Any?>).set(saved[i]) }
            val f = File("build/reports/recompose-budget/${screen.replace(' ', '_')}.txt")
            f.parentFile.mkdirs(); f.writeText(report.toString())
            println(report)
        }
        assertTrue(over.isEmpty(), "composition over budget (RULES 5):\n" + over.joinToString("\n"))
    }

    private fun props(): List<KMutableProperty0<*>> {
        val t = TxModel; val m = RxModel
        return listOf(t::content, t::image, t::preview, t::info, t::editing, t::encoding, t::building, t::playing,
            t::mapRows, t::blocks, t::moreBlocks, t::builtKey, t::plan, t::playNote, t::airtime, t::playingAirtime, t::position,
            t::quality, t::modem, t::family,
            m::listening, m::stopping, m::statusLine, m::levelDb, m::status, m::picture, m::caption, m::result, m::file)
    }
}
