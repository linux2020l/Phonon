package org.phonon.ui

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.ComposeUiTest
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performKeyInput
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

/** The Link screen in its states, phone and PC; the pictures are for the eye (build/reports/link). */
@OptIn(ExperimentalTestApi::class)
class LinkScreenTest : RxRig() {
    @AfterTest
    fun over() {
        LinkModel.view = LinkView()
        LinkModel.lines.clear()
        AppNav.screen = Screen.Receive
    }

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
        LinkModel.lines.clear()
        LinkModel.lines += listOf(
            LinkLine(1, "note", false, trf("Linked with %s", "Ivan"), "14:02"),
            LinkLine(2, "text", true, "Привіт! Чуєш мене?", "14:02", 5, "delivered", to = "Ivan"),
            LinkLine(3, "text", false, "Так, чую добре. Надішли, будь ласка, фото антени.", "14:03"),
            LinkLine(4, "picture", true, "", "14:04", 6, "sending", missing = 30, of = 120, to = "Ivan", picture = card, modem = "wide-room-16qam", size = listOf(320, 240)),
            LinkLine(5, "file", true, "file.pdf", "14:04", 7, "waiting", to = "Ivan"),
            LinkLine(6, "text", true, "Не дійшло", "13:10", 8, "failed", why = tr("not sent")))
    }

    private fun linked(ptt: Boolean) = LinkView("linked", "Ivan", LinkModel.RADIO, "narrow-16qam", sending = ptt, ptt = ptt,
        items = listOf(LinkItem(6, "antenna.jpg", 30, 120, "Ivan"), LinkItem(7, "file.pdf", 0, 0, "Ivan")),
        incoming = if (ptt) null else LinkItem(9, "", 12, 40))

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
        LinkModel.view = linked(false)
        waitForIdle()
        val field = onNodeWithText(tr("Message"))
        field.performClick()
        field.performTextInput("one")
        val typed = onNodeWithText("one")
        typed.performKeyInput { pressKey(Key.Enter) }
        assertEquals(0, LinkModel.lines.count { it.mine }, "Enter is a new line")
        onNodeWithText("one\n").performTextInput("two")
        onNodeWithText("one\ntwo").performKeyInput { withKeyDown(Key.CtrlLeft) { pressKey(Key.Enter) } }
        waitForIdle()
        assertEquals(listOf("one\ntwo"), LinkModel.lines.filter { it.mine }.map { it.text })
        onNodeWithText(tr("Message")).assertExists()
    }

    @Test
    fun theStates() {
        // (the notices of a first start are not what is looked at)
        val quiet = SettingsStore.current.copy(updateAsked = true, updateCheck = false, betaNoticeSeen = "test", language = "uk")
        SettingsStore.update { quiet }
        shot("1_no_name") { onNodeWithText(tr("Call")).assertIsNotEnabled() }
        SettingsStore.update { quiet.copy(linkName = "Оля", linkRadio = true) }
        shot("2_idle") { onNodeWithText(tr("Call")).assertIsEnabled() }
        LinkModel.view = LinkView("ringing", "Ivan", LinkModel.RADIO)
        shot("3_ringing", screen = Screen.Receive) { onNodeWithText(tr("Answer")).assertIsEnabled() }
        LinkModel.view = LinkView("calling", "Ivan", LinkModel.RADIO, "fsk16", sending = true, ptt = true)
        shot("4_calling") { onNodeWithText(tr("Stop calling")).assertIsEnabled() }
        talk()
        LinkModel.view = linked(true)
        shot("5_linked_ptt") { onNodeWithText(tr("PRESS THE PTT")).assertExists() }
        LinkModel.view = linked(false)
        shot("6_linked_listens") { onNodeWithText(tr("Release the PTT: listening")).assertExists() }
        // a picture comes: its place, then the preview with the rows that are here, the packets under it
        val l = LinkLine(7, "picture", false, "", "14:05", 9, "coming", modem = "wide-room-qpsk", size = listOf(640, 480))
        LinkModel.view = linked(false).copy(incoming = LinkItem(9, "", 0, 0, "", "wide-room-qpsk", "picture", listOf(640, 480)))
        LinkModel.lines.add(l)
        shot("9_coming_place") { onNodeWithText(tr("A picture is coming")).assertExists() }
        RxModel.showKept(RxEvent.parse("memory", """{"packets":70,"cells":[${(0 until 70).joinToString(",") { "[0,$it]" }}],"rows":[[0,"picture",120]]}""") as RxEvent.Memory)
        RxModel.fronts = mapOf(-1 to PictureFront(-1, listOf(0, 0, 640, 480), 210, 640, 480, fixed = true))
        LinkModel.lines[LinkModel.lines.size - 1] = l.copy(missing = 50, of = 120, picture = LinkModel.lines.first { it.picture != null }.picture)
        LinkModel.view = LinkModel.view.copy(incoming = LinkItem(9, "", 50, 120, "", "wide-room-qpsk", "picture", listOf(640, 480)))
        shot("10_coming_rows") { onNodeWithText("14:05 · wide-room-qpsk · 58 %").assertExists() }
        LinkModel.lines.removeAt(LinkModel.lines.size - 1)
        RxModel.mapRows.clear(); RxModel.mapCells.clear(); RxModel.fronts = emptyMap()
        // pictures as in Telegram: ours and theirs equally large, a caption under them, a tap opens the file
        val cats = LinkModel.lines.first { it.picture != null }.picture
        val f = File(home, "p.png").apply { writeBytes(File("../../samples/test_card.png").readBytes()) }
        LinkModel.lines.clear()
        LinkModel.lines += listOf(
            LinkLine(21, "picture", false, "", "14:06", 11, picture = cats, modem = "wide-room-qpsk", size = listOf(640, 480), file = f.path),
            LinkLine(22, "picture", true, "Антена на даху, вид зі сходу", "14:07", 12, "delivered", picture = cats, modem = "wide-room-16qam", size = listOf(320, 240), file = f.path),
            LinkLine(23, "picture", true, "", "14:08", 13, "waiting", to = "Ivan", picture = cats, size = listOf(240, 427)))
        shot("11_pictures") { onNodeWithText("Антена на даху, вид зі сходу").assertExists() }
        shot("12_pictures_pc", 1280, 800)
        LinkModel.view = linked(false).copy(speed = 400.0)
        LinkModel.attach(f.readBytes(), "p.png")
        until("encoded") { LinkModel.draft!!.length > 0 }
        shot("13_sheet") { onNodeWithText(tr("Caption")).assertExists() }
        LinkModel.draftAway()
        talk()
        shot("7_pc", 1280, 800) { onNodeWithText(tr("End the link")).assertIsEnabled() }
        SettingsStore.update { it.copy(theme = "Light") }
        shot("8_pc_light", 1280, 800)
    }
}
