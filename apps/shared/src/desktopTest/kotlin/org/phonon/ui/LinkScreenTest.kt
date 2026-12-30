package org.phonon.ui

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.ComposeUiTest
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performMouseInput
import androidx.compose.ui.test.click
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.rightClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.test.runDesktopComposeUiTest
import androidx.compose.ui.test.withKeyDown
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import org.phonon.app.LinkItem
import org.phonon.app.LinkView
import org.phonon.app.PictureFront
import org.phonon.app.Pixels
import org.phonon.app.PlatformImages
import org.phonon.app.RxEvent
import java.io.File
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** The Link screen in its states, phone and PC; the pictures are for the eye (build/reports/link). */
@OptIn(ExperimentalTestApi::class)
class LinkScreenTest : RxRig() {
    @AfterTest
    fun over() {
        LinkModel.view = LinkView()
        LinkModel.open(null)
        Talks.reset()
        Talks.root = { File(org.phonon.app.appDataDir(), "talks") }
        AppNav.screen = Screen.Receive
    }

    @kotlin.test.BeforeTest
    fun own() { Talks.root = { File(home, "talks") } }

    private val lines get() = Talks.with("Ivan").lines
    /** Today, at that time. */
    private fun at(h: Int, m: Int) = java.util.Calendar.getInstance().apply { set(java.util.Calendar.HOUR_OF_DAY, h); set(java.util.Calendar.MINUTE, m) }.timeInMillis

    /** One state, drawn; [see] looks at it. */
    private fun shot(name: String, w: Int = 412, h: Int = 860, screen: Screen = Screen.Link, see: ComposeUiTest.() -> Unit = {}) =
        runDesktopComposeUiTest(w * 2, h * 2) {
            AppNav.screen = screen
            setContent { CompositionLocalProvider(LocalDensity provides Density(2f)) { PhononMain("test") } }
            waitForIdle()
            see()
            val img = onAllNodes(isRoot()).onLast().captureToImage()        // (a sheet is a root of its own)
            val px = IntArray(img.width * img.height).also { img.readPixels(it) }
            File("build/reports/link").mkdirs()
            File("build/reports/link/$name.png").writeBytes(PlatformImages.png(Pixels(img.width, img.height, px)))
        }

    @Test
    fun photoSizes() {
        fun size(w: Int, h: Int) = org.phonon.ui2.photoSize(w, h, 300.dp, 400.dp).let { Math.round(it.width.value) to Math.round(it.height.value) }
        assertEquals(300 to 225, size(640, 480))
        assertEquals(size(640, 480), size(64, 48), "a small one is as large")
        assertEquals(225 to 400, size(480, 854))
        assertEquals(listOf(300 to 100, 200 to 400), listOf(size(4000, 100), size(100, 4000)), "a very long one is cut")
    }

    private fun talk() {
        val card = PlatformImages.imageBitmap(PlatformImages.decode(File("../../samples/test_card.png").readBytes())!!)
        lines.clear()
        lines += listOf(
            LinkLine(1, "note", false, trf("You called %s: linked", "Ivan"), at(14, 2)),
            LinkLine(2, "text", true, "Привіт! Чуєш мене?", at(14, 2), 5, "delivered"),
            LinkLine(3, "text", false, "Так, чую добре. Надішли, будь ласка, фото антени.", at(14, 3)),
            LinkLine(4, "picture", true, "", at(14, 4), 6, "sending", missing = 30, of = 120, picture = card, modem = "air-16qam", size = listOf(320, 240)),
            LinkLine(5, "file", true, "file.pdf", at(14, 4), 7, "waiting"),
            LinkLine(6, "text", true, "Не дійшло", at(13, 10), 8, "failed", why = tr("not sent")))
    }

    private fun linked(sending: Boolean) = LinkView("linked", "Ivan", LinkModel.RADIO, "narrow-16qam", sending = sending,
        items = listOf(LinkItem(6, "antenna.jpg", 30, 120, "Ivan"), LinkItem(7, "file.pdf", 0, 0, "Ivan")),
        incoming = if (sending) null else LinkItem(9, "", 12, 40))

    /** The talk is at its very end for who is there, also when a line below grows; who reads higher up is left there until they write. */
    @Test
    fun theEndOfTheTalk() = runDesktopComposeUiTest(824, 1720) {
        SettingsStore.update { it.copy(updateAsked = true, updateCheck = false, betaNoticeSeen = "test", linkName = "Olha") }
        AppNav.screen = Screen.Link
        lines.clear()
        for (i in 1L..40L) lines += LinkLine(i, "text", i % 2 == 0L, "line $i.", at(12, 0), i.toInt(), if (i % 2 == 0L) "delivered" else "")
        LinkModel.open(Talks.with("Ivan"))
        setContent { CompositionLocalProvider(LocalDensity provides Density(2f)) { PhononMain("test") } }
        waitForIdle()
        // (where a line ends, the part of it out of sight too)
        fun low(text: String) = onNodeWithText(text, substring = true).fetchSemanticsNode().let { it.positionInRoot.y + it.size.height }
        fun seen(text: String) = onAllNodesWithText(text, substring = true).fetchSemanticsNodes().any { it.boundsInRoot.height > 0 }
        val end = low("line 40.")
        fun says(n: Long, mine: Boolean, words: String) { lines += LinkLine(n, "text", mine, words, at(12, 1), n.toInt(), if (mine) "waiting" else ""); waitForIdle() }
        says(41, false, "came 41")
        assertEquals(end, low("came 41"), 1f, "at the end: it goes on with what comes")
        // (run 62: a long text amid a picture takes the place of its own short "coming" line: as many lines as before)
        lines[lines.lastIndex] = LinkLine(141, "text", false, "b\n".repeat(20) + "whole 41", at(12, 1), 41, "")
        waitForIdle()
        assertEquals(end, low("whole 41"), 1f, "a longer line in the place of another")
        lines[lines.lastIndex] = lines.last().copy(text = "a\n".repeat(20) + "tall 41")
        waitForIdle()
        assertEquals(end, low("tall 41"), 1f, "a line that grew, to its end")
        onAllNodes(isRoot()).onLast().performMouseInput { moveTo(Offset(300f, 500f)); scroll(-1f) }
        waitForIdle()
        assertTrue(low("tall 41") > end + 5 || !seen("tall 41"), "a little higher: it is not pulled back")
        repeat(20) { onAllNodes(isRoot()).onLast().performMouseInput { moveTo(Offset(300f, 500f)); scroll(-3f) }; waitForIdle() }
        val before = (1..40).filter { seen("line $it.") }
        assertTrue(before.isNotEmpty() && !seen("tall 41"), "$before")
        says(42, false, "came 42")
        assertTrue(!seen("came 42") && (1..40).filter { seen("line $it.") } == before, "who reads higher up stays there")
        onNodeWithText(tr("Message")).performTextInput("w")
        waitForIdle()
        assertEquals(end, low("came 42"), 30f, "who begins to write is at the end")
        repeat(20) { onAllNodes(isRoot()).onLast().performMouseInput { moveTo(Offset(300f, 500f)); scroll(-3f) }; waitForIdle() }
        assertTrue(!seen("came 42"))
        says(43, true, "mine 43")
        assertTrue(seen("mine 43"), "who sends too")
    }

    /** A silent link: one line says when the partner was there last, a new one only after a message; the time to its end above. */
    @Test
    fun theBeacon() = shot("12_beacon") {
        fun beacons() = lines.filter { it.kind == "beacon" }
        talk()
        LinkModel.open(Talks.with("Ivan"))
        LinkModel.view = LinkView("linked", "Ivan", LinkModel.AIR, "room-qpsk", closesS = 872)
        LinkModel.beacon(Talks.with("Ivan"))
        val first = beacons().single()
        Thread.sleep(5)
        LinkModel.beacon(Talks.with("Ivan"))
        assertTrue(beacons().single().let { it.n == first.n && it.at > first.at }, "the same line, a later time")
        lines += LinkLine(first.n + 1000, "text", false, "Я тут", at(14, 30))
        LinkModel.beacon(Talks.with("Ivan"))
        assertEquals(listOf("beacon", "text", "beacon"), lines.takeLast(3).map { it.kind })
        waitForIdle()
        onAllNodesWithText(trf("Beacon: %s is there", "Ivan"), substring = true).onLast().assertExists()
        onNodeWithText(trf("%s left", "14:32"), substring = true).assertExists()
        LinkModel.view = LinkModel.view.copy(closesS = 0, sending = true)
        waitForIdle()
        onNodeWithText(trf("%s left", ""), substring = true).assertDoesNotExist()
        LinkModel.view = LinkModel.view.copy(closesS = 872, sending = false)
        waitForIdle()
    }

    /** Run 50 (2026-12-25): the first letter closed the field, and no key sent a message on the PC. */
    @Test
    fun theKeyboard() = runDesktopComposeUiTest(824, 1720) {
        SettingsStore.update { it.copy(updateAsked = true, updateCheck = false, betaNoticeSeen = "test") }
        AppNav.screen = Screen.Link
        setContent { CompositionLocalProvider(LocalDensity provides Density(2f)) { PhononMain("test") } }
        waitForIdle()
        val name = trf("Your name, up to %d letters", LinkModel.NAME_MAX)
        onNodeWithText(name).performClick()
        for (c in listOf("R", "e", "y")) onNodeWithText(name).performTextInput(c)
        assertEquals("Rey", SettingsStore.current.linkName)
        onNodeWithText(name).assertIsFocused()
        LinkModel.open(Talks.with("Ivan"))
        waitForIdle()
        val field = onNodeWithText(tr("Message"))
        field.performClick()
        field.performTextInput("one")
        val typed = onNodeWithText("one")
        typed.performKeyInput { withKeyDown(Key.ShiftLeft) { pressKey(Key.Enter) } }
        assertEquals(0, lines.count { it.mine }, "Shift+Enter is a new line")
        onNodeWithText("one\n").performTextInput("two")
        // (in the middle too, over what is selected, and the cursor stays after it)
        onNodeWithText("one\ntwo").performKeyInput { repeat(3) { pressKey(Key.DirectionLeft) }; withKeyDown(Key.ShiftLeft) { pressKey(Key.DirectionLeft); pressKey(Key.Enter) } }
        onNodeWithText("one\ntwo").performTextInput("2")
        onNodeWithText("one\n2two").performKeyInput { pressKey(Key.Backspace) }
        onNodeWithText("one\ntwo").performKeyInput { pressKey(Key.Enter) }
        waitForIdle()
        assertEquals(listOf("one\ntwo"), lines.filter { it.mine }.map { it.text })
        onNodeWithText(tr("Message")).assertExists()
        // typed and not sent: still there after a look at another talk
        onNodeWithText(tr("Message")).performTextInput("three")
        LinkModel.open(Talks.with("Olena"))
        waitForIdle()
        onNodeWithText("three").assertDoesNotExist()
        LinkModel.open(Talks.with("Ivan"))
        waitForIdle()
        onNodeWithText("three").assertExists()
    }

    /** Which tab listens: said on the Link tab; the other one's button asks first, and offers no Stop of what is not its own. */
    @Test
    fun whoListens() {
        SettingsStore.update { it.copy(updateAsked = true, updateCheck = false, betaNoticeSeen = "test", language = "uk", linkName = "Оля") }
        try {
            RxModel.listening = true
            shot("33_receive_listens") {
                onNodeWithText(tr("Stop listening")).assertDoesNotExist()
                onNodeWithText(tr("Wait for a call")).performScrollTo().performClick()
                waitForIdle()
                onNodeWithText(tr("The Receive tab is listening")).assertExists()
            }
            RxModel.keepAsItIs()
            LinkModel.view = linked(false)
            shot("34_link_listens", screen = Screen.Receive) {
                onNodeWithText(tr("Listen")).performClick()
                waitForIdle()
                onNodeWithText(tr("There is a link now")).assertExists()
                onNodeWithText(tr("Cancel")).performClick()
                waitForIdle()
                assertEquals(null to true, RxModel.switch to RxModel.listening)
                onNodeWithText(tr("Listen")).performClick()
                waitForIdle()
            }
        } finally { RxModel.keepAsItIs(); RxModel.listening = false }
    }

    /** What the receiver hears: a card on the PC, a line and a sheet on the phone; a loud microphone in red; the waterfall
     *  is worked out only while it is seen. */
    @Test
    fun theSignal() {
        SettingsStore.update { it.copy(updateAsked = true, updateCheck = false, betaNoticeSeen = "test", language = "uk", linkName = "Оля") }
        talk()
        LinkModel.view = linked(false).copy(kind = LinkModel.AIR)
        LinkModel.open(Talks.with("Ivan"))
        val noise = java.util.Random(1)
        fun pcm(peak: Int, n: Int = 4800) = ByteArray(2 * n).also { b -> for (i in 0 until n) { val v = (peak * noise.nextGaussian() / 3).toInt().coerceIn(-32768, 32767); b[2 * i] = v.toByte(); b[2 * i + 1] = (v shr 8).toByte() } }
        try {
            RxModel.listening = true
            RxModel.levelDb = -18.0
            RxModel.status = org.phonon.app.RxStatusView(snrDb = 17.4, needDb = 11.0)
            RxModel.constellation = listOf(org.phonon.app.ConstellationView("air-16qam", 4, 17.4,
                List(800) { ((noise.nextInt(4) * 2 - 3) * 333 + noise.nextGaussian() * 60).toInt() }))
            repeat(80) { RxModel.waterfall.push(pcm(3000), SettingsStore.current) }
            assertEquals(0, RxModel.pointsSeen)
            shot("30_signal_pc", 1280, 900) {
                assertEquals(1, RxModel.pointsSeen)
                onNodeWithText("17.4 dB").assertExists()
                onNodeWithText(tr("Signal")).performClick()
                waitForIdle()
                assertEquals(false to 0, SettingsStore.current.linkSignal to RxModel.pointsSeen, "folded: nobody sees it")
                onNodeWithText(tr("Signal")).performClick()
                waitForIdle()
            }
            shot("31_signal_line") {
                onNodeWithText("SNR 17.4 dB").assertExists()
                assertEquals(0, RxModel.pointsSeen, "a phone shows it only when asked")
            }
            // (a peak alone is no overload)
            RxModel.loud(pcm(3000).also { it[0] = -1; it[1] = 127 }, 0)
            assertEquals(false, RxModel.tooLoud)
            RxModel.loud(pcm(90000), 1_000_000_000L)
            RxModel.loud(pcm(3000), 3_000_000_000L)
            assertEquals(true, RxModel.tooLoud, "it stays long enough to be seen")
            shot("32_signal_sheet") {
                onNodeWithText(tr("Too loud")).performClick()
                waitForIdle()
                assertEquals(1, RxModel.pointsSeen)
            }
            assertEquals(0, RxModel.pointsSeen)
            RxModel.loud(pcm(3000), 5_000_000_000L)
            assertEquals(false, RxModel.tooLoud)
            LinkModel.view = LinkModel.view.copy(sending = true)
            RxModel.loud(pcm(90000), 6_000_000_000L)
            assertEquals(false, RxModel.tooLoud, "our own speaker")
        } finally {
            RxModel.listening = false
            RxModel.levelDb = null
            RxModel.status = null
            RxModel.constellation = emptyList()
        }
    }

    /** Deleting asks first; a swipe to the left answers, a short one does not. */
    @Test
    fun theQuestionBeforeDeletingAndTheSwipe() {
        SettingsStore.update { it.copy(updateAsked = true, updateCheck = false, betaNoticeSeen = "test", language = "uk", linkName = "Оля") }
        talk()
        LinkModel.view = linked(false).copy(incoming = null)
        LinkModel.open(Talks.with("Ivan"))
        lines += LinkLine(7, "text", false, "Добре чую", at(14, 5), 10)
        shot("25_delete") {
            onNodeWithText("Добре чую").performClick()
            waitForIdle()
            onNodeWithText(tr("Delete")).performClick()
            waitForIdle()
            onNodeWithText(tr("Delete the message?")).assertExists()
            onNodeWithText(tr("Cancel")).performClick()
            waitForIdle()
            onNodeWithText("Добре чую").performClick()
            waitForIdle()
            onNodeWithText(tr("Delete")).performClick()
            waitForIdle()
        }
        assertTrue(lines.any { it.n == 7L }, "deleted without a yes")
        shot("26_swipe") {
            onNodeWithText("Добре чую").performTouchInput { down(center); moveBy(Offset(-60f, 0f)); up() }
            waitForIdle()
            assertEquals(null, LinkModel.open!!.answers)
            onNodeWithText("Добре чую").performTouchInput { down(center); repeat(10) { moveBy(Offset(-20f, 0f)) }; up() }
            waitForIdle()
            assertEquals(7L, LinkModel.open!!.answers?.n)
            LinkModel.justWrite()
            waitForIdle()
            // (a finger that is still down: what it looks like)
            onNodeWithText("Добре чую").performTouchInput { down(center); repeat(8) { moveBy(Offset(-20f, 0f)) } }
            waitForIdle()
        }
        LinkModel.justWrite()
        shot("27_deleted") {
            onNodeWithText("Добре чую").performClick()
            waitForIdle()
            onNodeWithText(tr("Delete")).performClick()
            waitForIdle()
            onNodeWithText(tr("Delete")).performClick()
            waitForIdle()
        }
        assertTrue(lines.none { it.n == 7L })
    }

    /** A message's menu: a tap on the phone, the right button on the PC; the bar over the field says what is typed. */
    @Test
    fun theMenu() {
        SettingsStore.update { it.copy(updateAsked = true, updateCheck = false, betaNoticeSeen = "test", language = "uk", linkName = "Оля") }
        talk()
        LinkModel.view = linked(false).copy(incoming = null)
        LinkModel.open(Talks.with("Ivan"))
        lines[3] = lines[3].copy(cells = "1".repeat(80) + "0".repeat(24), missing = 30, of = 120, first = 95, packets = 25)
        lines[1] = lines[1].copy(air = 5, edited = true)
        lines += LinkLine(7, "text", false, "Добре чую", at(14, 5), 10, re = 2)
        lines += LinkLine(8, "delete", true, "", at(14, 5), 11, "waiting", mark = 77)
        // (our words changed, the partner has not answered for that yet: one tick)
        lines += LinkLine(9, "edit", true, lines[1].text, at(14, 5), 12, "waiting", mark = 5, own = true)
        shot("17_menu") {
            // (on the words: a tap on the quote over them goes to what it quotes)
            onNodeWithText("Добре чую", useUnmergedTree = true).performClick()
            waitForIdle()
            for (w in listOf("Reply", "Copy", "Choose", "Delete")) onNodeWithText(tr(w)).assertExists()
            onNodeWithText(tr("Edit")).assertDoesNotExist()
            onNodeWithText(tr("Reply")).performClick()
            waitForIdle()
            assertEquals(7L, LinkModel.open!!.answers?.n)
            onNodeWithText(tr("Reply to")).assertExists()
        }
        LinkModel.justWrite()
        lines.removeAt(3)                                  // (room for all of them on the screen)
        shot("18_menu_pc", 1280, 800) {
            onNodeWithContentDescription(tr("the change is not delivered yet"), useUnmergedTree = true).assertExists()
            onAllNodesWithText("Привіт! Чуєш мене?", useUnmergedTree = true).onFirst().performMouseInput { rightClick() }
            waitForIdle()
            onNodeWithText(tr("Delete")).assertExists()
            onNodeWithText(tr("Edit")).performClick()
            waitForIdle()
            assertEquals("Привіт! Чуєш мене?", LinkModel.open!!.typed)
            onNodeWithText(tr("Changing the message")).assertExists()
        }
        LinkModel.justWrite()
    }

    /** A long touch chooses, a tap chooses more; the chat is cleared after 5 s of thought; a "/" shows the commands; what was not sent has a button. */
    @Test
    fun choosingClearingCommands() {
        SettingsStore.update { it.copy(updateAsked = true, updateCheck = false, betaNoticeSeen = "test", language = "uk", linkName = "Оля") }
        talk()
        LinkModel.view = linked(false).copy(incoming = null)
        LinkModel.open(Talks.with("Ivan"))
        lines[1] = lines[1].copy(air = 5)
        lines.removeAt(3)
        lines += listOf(LinkLine(7, "text", false, "Добре чую", at(14, 5), 10), LinkLine(8, "text", false, "А ти мене?", at(14, 5), 11, modem = "air-qpsk"),
            LinkLine(9, "picture", false, "", at(14, 5), 12, "soon", size = listOf(640, 360)), LinkLine(10, "text", true, "Теж", at(14, 6), 13, "sending", air = 13))
        val t = LinkModel.open!!
        shot("30_bubbles") {
            onNodeWithText(tr("Send again")).assertExists()
            onNodeWithText(tr("A picture is coming")).assertExists()
        }
        shot("31_chosen") {
            onNodeWithText("Добре чую").performTouchInput { longClick() }
            waitForIdle()
            assertEquals(setOf(7L), t.chosen)
            onNodeWithText("Привіт! Чуєш мене?").performTouchInput { click() }
            waitForIdle()
            assertEquals(setOf(2L, 7L), t.chosen)
        }
        shot("32_delete_chosen") {
            onNodeWithContentDescription(tr("Delete")).performClick()
            waitForIdle()
            onNodeWithText(trf("Delete the messages: %d?", 2)).assertExists()
            onNodeWithText(trf("At %s too", "Ivan")).performClick()
            waitForIdle()
        }
        t.chosen = emptySet()
        shot("33_commands") {
            onNodeWithText(tr("Message")).performTextInput("/")
            waitForIdle()
            onNodeWithText("/signal").assertExists()
            onNodeWithText("/clear").performClick()
            waitForIdle()
            assertEquals(t to "", LinkModel.clearing to t.typed)
        }
        LinkModel.clearing = t
        shot("34_clear") {
            mainClock.autoAdvance = false
            onNodeWithText(tr("Delete") + " (", substring = true).assertIsNotEnabled()
            mainClock.advanceTimeBy(5_500)
            onNodeWithText(tr("Delete")).assertIsEnabled()
        }
        LinkModel.clearing = null
        t.typed = "/"
        shot("35_command_list")
        t.typed = ""
        SettingsStore.update { it.copy(theme = "Light") }
        shot("36_bubbles_pc_light", 1280, 800)
        SettingsStore.update { it.copy(theme = "Dark") }
    }

    @Test
    fun theStates() {
        // (the notices of a first start are not what is looked at)
        val quiet = SettingsStore.current.copy(updateAsked = true, updateCheck = false, betaNoticeSeen = "test", language = "uk")
        SettingsStore.update { quiet }
        shot("1_no_name") { onNodeWithText(tr("Call")).assertIsNotEnabled() }
        SettingsStore.update { quiet.copy(linkName = "Оля", linkWay = LinkModel.RADIO) }
        shot("2_idle") { onNodeWithText(tr("Call")).assertIsEnabled() }
        LinkModel.view = LinkView("ringing", "Ivan", LinkModel.RADIO, leftS = 24)
        shot("3_ringing", screen = Screen.Receive) { onNodeWithText(tr("Answer")).assertIsEnabled() }
        LinkModel.view = LinkView("calling", "Ivan", LinkModel.RADIO, "fsk16", sending = true)
        shot("4_calling") { onNodeWithText(tr("Stop calling")).assertIsEnabled() }
        LinkModel.view = LinkView("calling", "Ivan", LinkModel.AIR, rung = true, again = true)
        shot("4_rings_there") { onNodeWithText(trf("Ringing at %s…", "Ivan")).assertExists(); onNodeWithText(tr("Call again")).assertIsEnabled(); onNodeWithText(tr("Stop calling")).assertIsEnabled() }
        LinkModel.view = LinkView("calling", "Ivan", LinkModel.AIR, again = true)
        shot("4_no_answer_yet") { onNodeWithText(tr("No answer yet")).assertExists(); onNodeWithText(tr("Call again")).assertIsEnabled() }
        LinkModel.view = LinkView("answering", "Ivan", LinkModel.AIR, answerWaits = true)
        shot("4_answering") { onNodeWithText(trf("Connecting to %s…", "Ivan")).assertExists(); onNodeWithText(tr("Cancel")).assertIsEnabled() }
        talk()
        Talks.with("Olena").lines += LinkLine(31, "picture", false, "Дача", at(9, 41) - 3 * 86_400_000L, picture = lines.first { it.picture != null }.picture, size = listOf(640, 480))
        // the talks, the newest first; Storage has each as one entry, and it opens there
        LinkModel.view = LinkView()
        shot("14_talks") { onNodeWithText("Olena").assertExists(); onNodeWithText(tr("Channel")).assertExists() }
        shot("15_storage", screen = Screen.Storage) {
            onNodeWithText("Olena").performClick()
            waitForIdle()
            assertEquals(Screen.Link to "Olena", AppNav.screen to LinkModel.open?.name)
            AppNav.screen = Screen.Storage
            waitForIdle()
        }
        LinkModel.open(Talks.with("Ivan"))
        shot("16_talk_without_link") { onNodeWithText(tr("Call")).assertIsEnabled(); onNodeWithText(tr("Message")).assertExists() }
        // our call is silent: both buttons under the name; and the setting that says it at the other side (not by radio)
        LinkModel.view = LinkView("calling", "Ivan", LinkModel.AIR, rung = true, again = true)
        shot("4_rings_in_a_talk") { onNodeWithText(tr("ringing there")).assertExists(); onNodeWithText(tr("Call again")).assertIsEnabled(); onNodeWithText(tr("Stop calling")).assertIsEnabled() }
        LinkModel.view = LinkView()
        LinkModel.open(null)
        SettingsStore.update { it.copy(linkWay = LinkModel.AIR) }
        shot("4_settings") {
            onNodeWithText(tr("Link settings")).performClick()
            onNodeWithText(tr("Say that it rings")).performScrollTo().performClick()
            waitForIdle()
            assertEquals(false, SettingsStore.current.linkRings)
        }
        SettingsStore.update { it.copy(linkWay = LinkModel.RADIO, linkRings = true) }
        LinkModel.open(Talks.with("Ivan"))
        LinkModel.view = linked(true)
        shot("5_linked_sends")
        LinkModel.view = linked(false)
        shot("6_linked_listens")
        // a picture comes: its place, then the preview with the rows that are here, the packets under it
        val l = LinkLine(7, "picture", false, "", at(14, 5), 9, "coming", modem = "air-qpsk", size = listOf(640, 480))
        LinkModel.view = linked(false).copy(incoming = LinkItem(9, "", 0, 0, "", "air-qpsk", "picture", listOf(640, 480)))
        lines.add(l)
        shot("9_coming_place") { onNodeWithText(tr("A picture is coming")).assertExists() }
        RxModel.showKept(RxEvent.parse("memory", """{"packets":70,"cells":[${(0 until 70).joinToString(",") { "[0,$it]" }}],"rows":[[0,"picture",120]]}""") as RxEvent.Memory)
        RxModel.fronts = mapOf(-1 to PictureFront(-1, listOf(0, 0, 640, 480), 210, 640, 480, fixed = true))
        lines[lines.size - 1] = l.copy(missing = 50, of = 120, picture = lines.first { it.picture != null }.picture)
        LinkModel.view = LinkModel.view.copy(incoming = LinkItem(9, "", 50, 120, "", "air-qpsk", "picture", listOf(640, 480)))
        shot("10_coming_rows") { onNodeWithText("air-qpsk · 58 % · 14:05").assertExists() }
        lines.removeAt(lines.size - 1)
        RxModel.mapRows.clear(); RxModel.mapCells.clear(); RxModel.fronts = emptyMap()
        // pictures as in Telegram: ours and theirs equally large, a caption under them, a tap opens the file
        val cats = lines.first { it.picture != null }.picture
        val f = File(home, "p.png").apply { writeBytes(File("../../samples/test_card.png").readBytes()) }
        lines.clear()
        lines += listOf(
            LinkLine(21, "picture", false, "", at(14, 6), 11, picture = cats, modem = "air-qpsk", size = listOf(640, 480), file = f.path),
            LinkLine(22, "picture", true, "Антена на даху, вид зі сходу", at(14, 7), 12, "delivered", picture = cats, modem = "air-16qam", size = listOf(320, 240), file = f.path,
                of = 120, map = "1".repeat(40) + "2".repeat(9) + "1".repeat(55)),
            LinkLine(23, "picture", true, "", at(14, 8), 13, "waiting", picture = cats, size = listOf(240, 427)))
        shot("11_pictures") { onNodeWithText("Антена на даху, вид зі сходу").assertExists() }
        // a tap on the time and modem of what has come: how it came
        shot("19_how_it_came") {
            val how = trf("Packets: %d", 120) + " · " + tr("orange: by a repeat")
            onNodeWithText(how, useUnmergedTree = true).assertDoesNotExist()
            onNodeWithText("air-16qam", substring = true, useUnmergedTree = true).performClick()
            waitForIdle()
            onNodeWithText(how, useUnmergedTree = true).assertExists()
        }
        shot("12_pictures_pc", 1280, 800)
        // our place on its sheet, and the partner's as a card; the coordinates are the city's middle
        val asked = mutableListOf<(Place?, String) -> Unit>()
        UiHooks.place = { asked += it }
        UiHooks.showPlace = { true }
        try {
            LinkModel.askPlace()
            shot("20_place_asked") { onNodeWithText(tr("Send")).assertIsNotEnabled() }
            asked.single()(Place(50.45010, 30.52340, 12), "")
            until("the place") { LinkModel.here != null }
            shot("21_place") { onNodeWithText("50.45010, 30.52340 · ±12 " + tr("m")).assertExists(); onNodeWithText(tr("Send")).assertIsEnabled() }
            LinkModel.placeAway()
            lines += LinkLine(24, "text", false, "geo:50.45600,30.53000;u=8", at(14, 9), 14, modem = "room-qpsk-x7")
            shot("22_their_place") { onNodeWithText(tr("On the map")).assertExists(); onNodeWithText("805 " + tr("m") + ", " + tr("NE") + " (35°) · ±8 " + tr("m")).assertExists() }
            lines.removeAt(lines.size - 1)
        } finally { UiHooks.place = null; UiHooks.showPlace = null }
        // a file that came is saved where the user chooses, by the button on it (run 64: there was no way)
        val got = File(f.parentFile, "got.zip").apply { writeBytes(byteArrayOf(1, 2, 3)) }
        lines += LinkLine(25, "file", false, "got.zip", at(14, 9), 15, file = got.path, modem = "air-256qam")
        val before = UiHooks.saveFile
        var saved: Pair<String, List<Byte>>? = null
        UiHooks.saveFile = { name, _, bytes, done -> saved = name to bytes.toList(); done("Not saved") }
        try {
            shot("23_their_file") { onNodeWithText(tr("Save as…")).performClick() }
            until("saved") { saved != null }
            assertEquals("got.zip" to listOf<Byte>(1, 2, 3), saved)
            assertEquals("", LinkModel.error)
        } finally { UiHooks.saveFile = before; lines.removeAt(lines.size - 1); got.delete() }
        LinkModel.view = linked(false).copy(speed = 400.0)
        LinkModel.attach(f.readBytes(), "p.png")
        until("encoded") { LinkModel.draft!!.length > 0 }
        shot("13_sheet") {
            onNodeWithText(tr("Caption")).assertExists(); onNodeWithText(tr("Greyscale")).assertExists(); onNodeWithText(tr("Quality")).assertExists()
            onNodeWithText("WebP").assertDoesNotExist()
        }
        LinkModel.draftForm { it.copy(bw = true) }
        until("encoded as 1-bit") { LinkModel.draft!!.length > 0 }
        shot("23_sheet_1bit") { onNodeWithText(tr("Threshold (less = more black)")).assertExists(); onNodeWithText(tr("Clean")).assertExists() }
        shot("24_sheet_pc", 1280, 800)
        LinkModel.draftForm { it.copy(bw = false) }
        LinkModel.draftAway()
        talk()
        shot("7_pc", 1280, 800) { onNodeWithText(tr("End the link")).assertIsEnabled() }
        SettingsStore.update { it.copy(theme = "Light") }
        shot("8_pc_light", 1280, 800)
    }
}
