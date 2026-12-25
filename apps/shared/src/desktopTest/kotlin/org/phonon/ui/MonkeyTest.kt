package org.phonon.ui

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ComposeUiTest
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.runDesktopComposeUiTest
import androidx.compose.ui.unit.Density
import java.io.File
import java.util.Collections
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertTrue
import kotlin.test.fail

/**
 * UI rework, automated check (3): a monkey. The whole app (PhononMain, every screen) on
 * the real core, and a fixed-seed sequence of random clicks on whatever is enabled, now
 * and then a few letters typed into a text field, and a change of screen every 25 steps.
 * It fails on an exception in the UI or in any thread, and on a step that does not settle.
 *
 * Nothing that makes sound, opens the microphone or a system dialog is pressed (DENY), the
 * language stays English (the deny list is in English). As a safety net the run stops as
 * soon as anything plays or listens. The steps are written to build/reports/monkey/, so a
 * failure is replayed with the same seed. More steps: -Pmonkey=N (default 300 per window),
 * another sequence: -PmonkeySeed=N.
 * The tests have a home of their own (build.gradle.kts), so settings and keys the monkey
 * changes are not the author's.
 */
@OptIn(ExperimentalTestApi::class)
class MonkeyTest {
    private val steps = System.getProperty("phonon.monkey")?.toIntOrNull() ?: 300

    /** Texts never pressed: sound out, microphone, the language. */
    private val deny = setOf(
        "Transmit", "Transmit (beacon)", "Send more", "Self-test: listen while sending", "Self-test",
        "Listen", "●  Record", "▶  Play", "▶  Play voice message", "▶", "Play probe", "Record probe",
        "Українська",
        "Call", "Wait for a call", "Answer",
        // the system clipboard is the author's: never written by a test
        "Copy my key", "Copied ✓",
        // its dialog writes the clipboard, opens the browser and the file manager
        "Report a problem",
    )

    /** Another random sequence: -PmonkeySeed=N (added to the fixed seeds). */
    private val seedOffset = System.getProperty("phonon.monkey.seed")?.toIntOrNull() ?: 0

    @Test fun pc() = run("pc", 1400, 900, seed = 1 + seedOffset)
    @Test fun phone() = run("phone", 412, 860, seed = 2 + seedOffset)

    private fun run(name: String, w: Int, h: Int, seed: Int) {
        val log = Collections.synchronizedList(mutableListOf<String>())
        val errors = Collections.synchronizedList(mutableListOf<String>())
        val oldHandler = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { t, e -> errors += "thread ${t.name}: ${e.stackTraceToString().take(1500)}" }
        val card = UiHooks.testCard; val asset = UiHooks.asset
        UiHooks.testCard = { File("../../samples/test_card.png").readBytes() }
        UiHooks.asset = { n -> File("../../samples/$n").takeIf { it.exists() }?.readBytes() }
        val rnd = Random(seed)
        // a home of its own (this class runs in its own JVM): the settings, keys and pictures
        // the monkey leaves behind reach no other test
        val home = File("build/test-home-monkey/$name").apply { deleteRecursively(); mkdirs() }
        System.setProperty("user.home", home.absolutePath)
        try {
            // runTest allows 60 s per test (testTimeout is not honoured here): a long run is
            // done in windows of 400 steps; the random sequence and the models go on, only the
            // window is opened again
            var i = 0
            while (i < steps && errors.isEmpty()) {
                val end = minOf(steps, i + 400)
                runDesktopComposeUiTest(w, h) {
                    setContent {
                        CompositionLocalProvider(LocalDensity provides Density(1f)) { PhononMain("monkey") }
                    }
                    waitForIdle()
                    while (i < end) {
                        if (i % 25 == 0) {
                            val s = Screen.entries[(i / 25) % Screen.entries.size]
                            log += "$i: screen $s"
                            runOnIdle { AppNav.screen = s }
                        } else act(i, rnd, log)
                        waitForIdle()
                        safetyNet(i, log)
                        i++
                        if (errors.isNotEmpty()) break
                    }
                }
            }
        } catch (e: Throwable) {
            errors += "step ${log.lastOrNull()}: ${e.stackTraceToString().take(3000)}"
        } finally {
            Thread.setDefaultUncaughtExceptionHandler(oldHandler)
            UiHooks.testCard = card; UiHooks.asset = asset
            TxModel.stop(); RxModel.stop()
            val f = File("build/reports/monkey/$name.txt")
            f.parentFile.mkdirs()
            f.writeText("seed $seed, ${w}×$h, $steps steps\n" + log.joinToString("\n") +
                (if (errors.isEmpty()) "\nOK" else "\nERRORS:\n" + errors.joinToString("\n\n")))
        }
        assertTrue(errors.isEmpty(), "monkey ($name, seed $seed) failed; steps in build/reports/monkey/$name.txt:\n" +
            errors.joinToString("\n\n"))
    }

    /** One random action: a click on an enabled element, sometimes text into a field. */
    private fun ComposeUiTest.act(i: Int, rnd: Random, log: MutableList<String>) {
        val nodes = onAllNodes(SemanticsMatcher("any") { true }).fetchSemanticsNodes()
        val fields = nodes.filter { it.config.contains(SemanticsActions.SetText) && enabled(it) }
        if (fields.isNotEmpty() && rnd.nextInt(8) == 0) {
            val n = fields[rnd.nextInt(fields.size)]
            val text = listOf("a", "CQ de TEST", "12345", " ", "пароль").let { it[rnd.nextInt(it.size)] }
            log += "$i: type '$text' into ${label(n)}"
            onAllNodes(SemanticsMatcher("node ${n.id}") { it.id == n.id })[0].performTextInput(text)
            return
        }
        // a click lands at the node's centre: one under the phone's pinned bottom bar (2026-12-15)
        // would press the bar's button instead (Transmit), and a user would scroll it up first
        val bar = nodes.firstOrNull { it.config.getOrNull(androidx.compose.ui.semantics.SemanticsProperties.TestTag) == BOTTOM_BAR_TAG }
        fun hidden(n: androidx.compose.ui.semantics.SemanticsNode): Boolean {
            if (bar == null) return false
            var p: androidx.compose.ui.semantics.SemanticsNode? = n
            while (p != null) { if (p.id == bar.id) return false; p = p.parent }
            return bar.boundsInRoot.contains(n.boundsInRoot.center)
        }
        val clickable = nodes.filter { it.config.contains(SemanticsActions.OnClick) && enabled(it) && allowed(label(it)) && !hidden(it) }
        if (clickable.isEmpty()) { log += "$i: nothing to click"; return }
        val n = clickable[rnd.nextInt(clickable.size)]
        log += "$i: click ${label(n)}"
        try {
            onAllNodes(SemanticsMatcher("node ${n.id}") { it.id == n.id })[0].performClick()
        } catch (e: AssertionError) {
            // the element left between choosing it and the click (Storage reads its folders again
            // on a worker thread right after the screen opens, and a chip of a kind with nothing
            // left goes): a user's finger meets the same, and nothing is wrong. Anything else fails.
            if (e.message?.contains("Can't retrieve node") != true) throw e
            log += "$i:   (it was gone)"
        }
    }

    /** Not on the deny list, not a web link (it would open the browser), not a screen's tab
     *  (the screens change every 25 steps; clicking tabs took a quarter of the clicks). */
    // (a button may carry a time after two spaces since 2026-12-15: "Transmit  ~42 s")
    private fun allowed(label: String) = label.substringBefore("  ") !in deny && "github.com" !in label && "://" !in label &&
        Screen.entries.none { it.title == label }

    private fun enabled(n: SemanticsNode) = !n.config.contains(SemanticsProperties.Disabled)

    private fun label(n: SemanticsNode): String =
        (n.config.getOrNull(SemanticsProperties.Text)?.joinToString(" ") { it.text }
            ?: n.config.getOrNull(SemanticsProperties.ContentDescription)?.joinToString(" ")
            ?: "#${n.id}").take(60)

    /** Something plays or listens: a deny entry is missing. Stop it and fail. */
    private fun safetyNet(i: Int, log: List<String>) {
        val what = when {
            TxModel.playing -> "TxModel.playing"
            RxModel.listening -> "RxModel.listening"
            LinkModel.active || LinkModel.sending -> "LinkModel ${LinkModel.view.state}"
            ChannelModel.state in setOf("playing", "recording", "self") -> "ChannelModel.${ChannelModel.state}"
            else -> return
        }
        TxModel.stop(); RxModel.stop()
        fail("step $i (${log.lastOrNull()}) started sound: $what; add its text to DENY")
    }
}
