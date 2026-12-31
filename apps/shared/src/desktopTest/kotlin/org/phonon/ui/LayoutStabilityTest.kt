package org.phonon.ui

import org.phonon.app.RxStatusView
import org.phonon.app.FileInfo
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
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
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.platform.ClipboardManager
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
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
        "Preamble log" to "the phone's folded preamble log, the last card (as PREAMBLE LOG on the PC)",
        "12:00:01  preamble" to "a line of the preamble log (the last card)",
        "b.zip" to "a failed file of the queue: its name makes room for the error inside its own row",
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
    @Test fun receivePc() = check("Receive PC", 1400, 900, rxSteps()) { CompactUi { org.phonon.ui2.ReceiveScreen2(true) } }
    @Test fun receivePhone() = check("Receive phone", 412, 900, rxSteps()) { CompactPhone { org.phonon.ui2.ReceiveScreen2(false) } }
    @Test fun receiveFilePc() = check("Receive file PC", 1400, 900, rxFileSteps()) { CompactUi { org.phonon.ui2.ReceiveScreen2(true) } }
    @Test fun receiveFilePhone() = check("Receive file phone", 412, 900, rxFileSteps()) { CompactPhone { org.phonon.ui2.ReceiveScreen2(false) } }

    @Test fun transmitTextPc() = check("Transmit text PC", 1400, 900, textSteps()) { TransmitDesktop() }
    @Test fun transmitTextPhone() = check("Transmit text phone", 412, 900, textSteps()) { CompactPhone { TransmitPhone() } }
    @Test fun transmitFilePc() = check("Transmit file PC", 1400, 900, fileSteps()) { TransmitDesktop() }
    @Test fun transmitFilePhone() = check("Transmit file phone", 412, 900, fileSteps()) { CompactPhone { TransmitPhone() } }
    @Test fun transmitVoicePc() = check("Transmit voice PC", 1400, 900, voiceSteps()) { TransmitDesktop() }
    @Test fun transmitVoicePhone() = check("Transmit voice phone", 412, 900, voiceSteps()) { CompactPhone { TransmitPhone() } }
    @Test fun transmitQueuePc() = check("Transmit queue PC", 1400, 900, queueSteps()) { TransmitDesktop() }
    @Test fun transmitQueuePhone() = check("Transmit queue phone", 412, 900, queueSteps()) { CompactPhone { TransmitPhone() } }
    @Test fun channelPc() = check("Channel PC", 1400, 900, channelSteps()) { ChannelScreen(true) }
    @Test fun channelPhone() = check("Channel phone", 412, 900, channelSteps()) { CompactPhone { ChannelScreen(false) } }
    @Test fun settingsPc() = check("Settings PC", 1400, 900, settingsSteps()) { SettingsScreen(true, "test") }
    @Test fun settingsPhone() = check("Settings phone", 412, 900, settingsSteps()) { CompactPhone { SettingsScreen(false, "test") } }
    @Test fun personalPc() = check("Personalisation PC", 1400, 900, personalSteps()) { SettingsScreen(true, "test") }
    @Test fun personalPhone() = check("Personalisation phone", 412, 900, personalSteps()) { CompactPhone { SettingsScreen(false, "test") } }
    @Test fun keysPc() = withKeys { check("Keys PC", 1400, 900, keysSteps()) { KeysScreen(true) } }
    @Test fun keysPhone() = withKeys { check("Keys phone", 412, 900, keysSteps()) { CompactPhone { KeysScreen(false) } } }

    // ---- the states -------------------------------------------------------------------

    /**
     * One state of the screen. [set] changes the models; [act] uses the screen itself (a
     * click). [under]: the USER did this step at the element with this text (a switch that
     * opens its settings): what stands below that element may move, the element itself and
     * everything above it may not.
     */
    private class Step(val name: String, val under: String? = null, val act: (ComposeUiTest.() -> Unit)? = null,
                       val set: () -> Unit = {})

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
            // codec 4: the suggestion on the preview, its settings in the places of AV1's
            Step("looks like a document") { t.bwHint = 2.9 },
            Step("black and white") { t.bwHint = null; t.setPictureForm(codec = "bw") },
            Step("larger than AV1") { t.cropHint = true },
            Step("AV1 again") { t.cropHint = false; t.setPictureForm(codec = "av1") },
            Step("build failed") {
                t.building = false; t.builtKey = null; t.failedKey = t.key(); t.plan = "Error: test failure"
            },
            // C3: the crop editor is open and a build ends (its map, for the settings in force)
            Step("crop open") { t.failedKey = null; t.plan = ""; t.editing = true },
            Step("a build ends while cropping") { t.builtKey = t.key(); t.plan = "air-16qam · 14.0 s · 2 blocks" },
            Step("crop done") { t.editing = false },
        )
    }

    /** The transmit screen empty, with this kind of content chosen. */
    private fun txReset(kind: String) {
        txSteps().first().set()
        val t = TxModel
        t.content = kind; t.text = ""; t.file = null; t.fileName = ""; t.voice = null; t.voiceName = ""
        t.voiceSeconds = 0.0; t.recordingVoice = false; t.voiceNote = ""; t.incomingNote = ""; t.keptNote = ""
        Airtimes.seconds.clear(); TxQueue.entries.clear(); TxQueue.note = ""; TxQueue.running = false
    }

    /** From the content chosen to sent: the same for a text, a file and a voice message. */
    private fun sendSteps(info: String): List<Step> {
        val t = TxModel
        return listOf(
            Step("encoding") { t.encoding = true },
            Step("encoded") { t.encoding = false; t.info = info },
            Step("a long airtime is known") { Airtimes.seconds["air-16qam"] = 1500.0 },
            Step("building") { t.building = true },
            Step("built") {
                t.building = false
                t.mapRows = listOf(MapRowTx(0, "file", 12, 16))
                t.blocks = listOf(TxBlockUi(0.0, 4.0, (0 until 16).map { 0 to it }))
                t.airtime = 4.0; t.plan = "air-16qam · 4.0 s · 1 block · 16 packets"; t.builtKey = t.key()
            },
            Step("playing") { t.playing = true; t.playingAirtime = 4.0; t.position = 1.0 },
            Step("played") { t.playing = false; t.position = 0.0; t.playNote = "Sent: 4.0 s." },
            Step("changed (rebuilding)") { t.grey = !t.grey; t.building = true },
            Step("build failed") {
                t.building = false; t.builtKey = null; t.failedKey = t.key(); t.plan = "Error: test failure"
            },
        )
    }

    private fun textSteps() = listOf(
        Step("empty") { txReset("text") },
        Step("typed") { TxModel.text = "73 de TEST1" },
    ) + sendSteps("11 bytes") + Step("a second line") { TxModel.text = "73 de TEST1\nGL" }

    private fun fileSteps() = listOf(
        Step("empty") { txReset("file") },
        Step("picked") { TxModel.file = ByteArray(4200); TxModel.fileName = "notes.txt" },
    ) + sendSteps("4.2 kB, sent as 2.9 kB")

    private fun voiceSteps() = listOf(
        Step("empty") { txReset("voice") },
        Step("recording") { TxModel.recordingVoice = true },
        Step("recorded") {
            TxModel.recordingVoice = false; TxModel.voice = ByteArray(3000); TxModel.voiceName = "voice.opus"
            TxModel.voiceSeconds = 4.2
        },
    ) + sendSteps("3.0 kB")

    /** Three files in the queue, sent one by one; the second fails. */
    private fun queueSteps(): List<Step> {
        val q = TxQueue
        fun set(i: Int, s: QState, note: String = "") { q.entries[i].state = s; q.entries[i].note = note }
        return listOf(
            Step("waiting") {
                txReset("picture")
                listOf("a.png", "b.zip", "c.txt").forEach { n ->
                    q.entries.add(QueueEntry(Incoming.Item(n, 24_000) { ByteArray(0).inputStream() }))
                }
            },
            Step("preparing") { q.running = true; set(0, QState.Preparing) },
            Step("sending") { set(0, QState.Sending); q.entries[0].airtime = 14.0; q.entries[0].played = 3.0 },
            Step("the next one is prepared") { set(0, QState.Sent); set(1, QState.Preparing) },
            Step("it fails") { set(1, QState.Failed, "Cannot encode: test failure") },
            Step("the last one is prepared") { set(2, QState.Preparing) },
            Step("the last one is sent") { set(2, QState.Sending); q.entries[2].airtime = 9.0 },
            Step("finished") { set(2, QState.Sent); q.running = false },
        )
    }

    private fun channelSteps(): List<Step> {
        val c = ChannelModel
        // (ids the core does not know: no rates are worked out behind the test's back)
        val ids = listOf("test-a" to 9.0, "test-b" to 5.0, "test-c" to 1.0, "test-d" to -4.0)
        val report = org.phonon.app.ProbeView(clockPpm = 12.0, peakDbfs = -9.0, noiseDbfs3k = -61.0,
            bands = listOf(org.phonon.app.ProbeBand(name = "air", lo = 1000.0, hi = 11000.0, snr = 31.0, sir = 28.0, eff = 26.0)),
            response = (0..40).map { listOf(100.0 * Math.pow(220.0, it / 40.0), -it / 4.0) },
            modems = ids.map { (id, m) -> org.phonon.app.ModemMargin(id = id, eff = 26.0, margin = m) })
        return listOf(
            Step("idle") { c.state = "idle"; c.note = ""; c.report = null; c.level = null; c.seconds = 0.0; c.rates = emptyMap() },
            Step("playing") { c.state = "playing"; c.note = "Playing the probe (12.8 s)…" },
            Step("played") { c.state = "idle"; c.note = "Probe played. The other device analyses its recording." },
            Step("recording") {
                c.state = "recording"
                c.note = "Recording: start the probe on the other device now (Channel → Play probe)."
            },
            Step("sound comes in") { c.seconds = 3.0; c.level = -14.0 },
            Step("analysing") { c.state = "analysing"; c.note = "Analysing…" },
            // (the speeds come with the report: they used to come one by one and re-sort the list)
            Step("the verdict") {
                c.state = "idle"; c.note = ""; c.report = report
                c.rates = mapOf("test-a" to 9_000.0, "test-b" to 30_000.0, "test-c" to 60_000.0, "test-d" to 90_000.0)
            },
            Step("another measurement") { c.state = "playing"; c.note = "Playing the probe (12.8 s)…" },
            Step("self-test") { c.state = "self"; c.report = null; c.note = "Self-test: playing and recording on this device…" },
            Step("no probe found") {
                c.state = "idle"; c.note = "No probe found in the recording (too quiet). Was it playing, and loud enough?"
            },
        )
    }

    private fun settingsSteps(): List<Step> {
        fun set(f: (Settings) -> Settings) = SettingsStore.update(f)
        return listOf(
            Step("defaults") { SettingsNav.personal = false; set { Settings() }; UiHooks.pickFolder = { _, cb -> cb(null) } },
            // work elsewhere in the app changes nothing here
            Step("listening and sending") { RxModel.listening = true; TxModel.playing = true; TxModel.encoding = true },
            Step("stopped") { RxModel.listening = false; TxModel.playing = false; TxModel.encoding = false },
            Step("callsign on the picture", under = "Callsign on the picture") {
                set { it.copy(callsignOnPicture = true, callsign = "TEST1") }
            },
            Step("a mode family opened", under = "ML modems", act = { press("ML modems") }),
            Step("its modes hidden") { set { s -> s.copy(hidden = ModemList.modems.filter { it.family == "neural" }.map { it.id }.toSet()) } },
            Step("a folder chosen", under = "Received pictures and files") { set { it.copy(receivedFolder = "C:/received") } },
            Step("light theme") { set { it.copy(theme = "Light") } },
        )
    }

    private fun personalSteps(): List<Step> {
        fun set(f: (Settings) -> Settings) = SettingsStore.update(f)
        return listOf(
            Step("defaults") { SettingsNav.personal = true; set { Settings() } },
            Step("waterfall off", under = "the spectrum over time") { set { it.copy(waterfall = false) } },
            Step("waterfall on", under = "the spectrum over time") { set { it.copy(waterfall = true) } },
            Step("another look") { set { it.copy(look = "xray", simpleIcon = true) } },
            Step("light") { set { it.copy(theme = "Light") } },
        )
    }

    private var friend = ""                      // the line of somebody else's key

    private fun keysSteps() = listOf(
        Step("no key"),
        Step("a callsign typed", act = { onNode(hasSetTextAction() and hasText("Callsign")).performTextInput("TEST1") }),
        Step("key made", under = "MY KEY", act = { press("Make key") }),
        Step("copied", act = { press("Copy my key") }),
        Step("a wrong key added", act = {
            onNode(hasSetTextAction() and hasText("CALLSIGN KEY", substring = true)).performTextInput("TEST2 nonsense")
            press("Trust")
        }),
        Step("a right one typed", act = {
            onNode(hasSetTextAction() and hasText("CALLSIGN KEY", substring = true)).performTextReplacement(friend)
        }),
        Step("trusted", under = "TRUSTED KEYS", act = { press("Trust") }),
        Step("remove asked", act = { press("Remove") }),
        Step("kept", act = { press("Keep") }),
    )

    /** A key folder of the test's own, and a second person's key line. */
    private fun withKeys(body: () -> Unit) {
        fun home() = java.nio.file.Files.createTempDirectory("keys").toString()
        org.phonon.app.CoreStation.setHome(home())
        org.phonon.app.CoreKeys.make("TEST2")
        friend = org.phonon.app.CoreKeys.mine()!!.line
        org.phonon.app.CoreStation.setHome(home())
        body()
    }

    /** A click without scrolling to the element (a scroll would move everything). */
    private fun ComposeUiTest.press(text: String) {
        onNodeWithText(text).performSemanticsAction(SemanticsActions.OnClick)
    }

    /** The real clipboard is not touched (RULES 1). */
    private val clipboard = object : ClipboardManager {
        override fun getText(): AnnotatedString? = null
        override fun setText(annotatedString: AnnotatedString) {}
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
        m.listening = false; m.stopping = false; m.statusLine = ""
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
            // a text message: its text in the picture's panel (the author, 2026-12-18), the
            // panel keeps its size
            Step("a text message") {
                m.file = FileInfo(name = "message.txt", size = 241, parts = 1, n = 1, complete = true, crcOk = true,
                    text = true, message = "The cause is the channel: at the far end of the room the tones fade one by one. " +
                        "A second line to see how it wraps, and a third one to fill the panel.")
                m.result = RxResult("Message received", true, listOf("message.txt · 241 B"))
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
                    CompositionLocalProvider(LocalDensity provides Density(1f), LocalClipboardManager provides clipboard) {
                        // (the app's theme and background, so the pictures look like the app)
                        PhononTheme(true) { org.phonon.ui2.V2Theme {
                            Surface(Modifier.size(DpSize(w.dp, h.dp)), color = MaterialTheme.colorScheme.background) { content() }
                        } }
                    }
                }
                waitForIdle()
                var before = anchors()
                var prev = steps.first().name
                for (s in steps.drop(1)) {
                    runOnIdle { s.set() }
                    s.act?.invoke(this)
                    waitForIdle()
                    val after = anchors()
                    val changed = before.keys.filter { it in after && !same(before[it]!!, after[it]!!) }
                    // a word set bold (a lit lamp, the selected tab) is a pixel or two wider in
                    // the same row: listed, not judged
                    val (jit, moving) = changed.partition { jitter(before[it]!!, after[it]!!) }
                    // a step of the user's: what stands under the element used may move
                    val from = s.under?.let { u -> before.entries.firstOrNull { it.key.contains(u) }?.value?.top
                        ?: error("$screen, ${s.name}: no '$u' on screen") }
                    val (ok, real) = moving.partition { k ->
                        knownMovers.keys.any { k.startsWith(it) } || from != null && before[k]!!.top > from + 0.5f }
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
            t::playing, t::mapRows, t::blocks, t::moreBlocks, t::builtKey, t::failedKey, t::plan, t::playNote, t::airtime,
            t::playingAirtime, t::position, t::quality, t::modem, t::family, t::encrypt, t::grey, t::mode, t::bwHint, t::cropHint,
            t::text, t::file, t::fileName, t::voice, t::voiceName, t::voiceSeconds, t::recordingVoice, t::voiceNote,
            t::incomingNote, t::keptNote, t::keptBad, TxQueue::running, TxQueue::note, UiHooks::pickFolder,
            ChannelModel::state, ChannelModel::note, ChannelModel::seconds, ChannelModel::level, ChannelModel::report,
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
        Airtimes.seconds.clear(); TxQueue.entries.clear(); ChannelModel.rates = emptyMap()
        SettingsStore.update { Settings() }
    }
}

