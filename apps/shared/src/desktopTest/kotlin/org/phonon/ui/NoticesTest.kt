package org.phonon.ui

import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** What the sending and received notifications say (Notices; ROADMAP 1 item 2). No Android,
 *  no tray: only the texts and when the platform is told. */
class NoticesTest {
    private var told = 0

    @BeforeTest
    fun setUp() { Notices.frontChanged(true); told = 0; UiHooks.receivedChanged = { told++ } }

    @AfterTest
    fun tearDown() { UiHooks.receivedChanged = {}; Notices.frontChanged(true) }

    @Test
    fun theSendingLine() {
        // the queue: file n of m, played of airtime, the bar's share
        val q = Notices.sendingLine("photo.jpg", 2, 5, 83.0, 250.0)
        assertEquals("Sending 2 of 5", q.title)
        assertEquals("photo.jpg · 1:23 / 4:10", q.text)
        assertEquals(83.0 / 250.0, q.fraction, 1e-9)
        // being prepared: no share yet
        val p = Notices.sendingLine("a.zip", 1, 3, -1.0, 0.0)
        assertEquals("a.zip · preparing", p.text)
        assertEquals(-1.0, p.fraction)
        // the Transmit screen's own signal; over an hour
        val s = Notices.sendingLine("map.png", 0, 0, 3725.0, 7200.0)
        assertEquals("Sending", s.title)
        assertEquals("map.png · 1:02:05 / 2:00:00", s.text)
        // a beacon has no end: no share
        val b = Notices.sendingLine("beacon.png", 0, 0, 10.0, 30.0, loop = true)
        assertEquals("beacon.png · repeating until stopped", b.text)
        assertEquals(-1.0, b.fraction)
    }

    @Test
    fun nothingOnAirSaysNull() {
        if (!TxModel.playing && !TxQueue.running) assertNull(Notices.sending())
    }

    /** The Transmit screen's own signal stopped for a reason: the screen says it (the user's Stop says nothing). */
    @Test
    fun aStopWithAReasonIsSaid() {
        if (TxQueue.running) return
        TxModel.playNote = ""
        Notices.whileSending("nothing is on air")
        Notices.stopSending("nothing is on air")
        assertEquals("", TxModel.playNote)
        TxModel.playing = true                     // (no sound: only the state)
        try {
            Notices.stopSending()
            assertEquals("", TxModel.playNote)
            Notices.whileSending("another app")
            assertEquals("another app", TxModel.playNote)
            Notices.stopSending("unplugged")
            assertEquals("unplugged", TxModel.playNote)
        } finally { TxModel.playing = false; TxModel.playNote = "" }
    }

    @Test
    fun receivedCountsOnlyWhileAway() {
        // in front: the result card shows it, no notification
        Notices.received(Notices.Got("Picture", "a.webp", true, null))
        assertEquals(0, told)
        assertTrue(Notices.unseen.isEmpty())
        // away: each one is told, newest first
        Notices.frontChanged(false)
        Notices.received(Notices.Got("Picture", "a.webp", true, null))
        Notices.received(Notices.Got("Message", "note.txt", true, null))
        Notices.received(Notices.Got("Picture", "b.webp", false, null))
        assertEquals(3, told)
        assertEquals(listOf("b.webp", "note.txt", "a.webp"), Notices.unseen.map { it.name })
        // back in front: cleared, and told so (the notification goes)
        Notices.frontChanged(true)
        assertTrue(Notices.unseen.isEmpty())
        assertEquals(4, told)
    }

    @Test
    fun keepsAtMostFifty() {
        Notices.frontChanged(false)
        repeat(60) { Notices.received(Notices.Got("File", "f$it", true, null)) }
        assertEquals(Notices.MAX_UNSEEN, Notices.unseen.size)
        assertEquals("f59", Notices.unseen.first().name)
    }

    @Test
    fun theSummary() {
        assertNull(Notices.summary(emptyList()))
        val s = Notices.summary(listOf(
            Notices.Got("Picture", "b.webp", false, null),
            Notices.Got("Message", "note.txt", true, null),
            Notices.Got("Picture", "a.webp", true, null)))!!
        assertEquals("Received: 3", s.title)
        assertEquals("Pictures: 2 · Messages: 1", s.kinds)
        assertEquals(listOf("Picture: b.webp (partial)", "Message: note.txt", "Picture: a.webp"), s.lines)
    }

    /** The link's, as a messenger says it: from whom, the words; what it is, if there are none. */
    @Test
    fun aTalksNotification() {
        val words = Notices.Got("Message", "Оля", true, null, "Ти де?\nАгов", "Оля")
        val picture = Notices.Got("Picture", "Оля", true, null, "", "Оля")
        assertEquals("Оля", Notices.partner(listOf(picture, words)))
        assertEquals("Ти де? Агов" to tr("Picture"), Notices.inChat(words) to Notices.inChat(picture))
        assertEquals(listOf("Оля: Ти де? Агов"), Notices.summary(listOf(words))!!.lines)
        assertNull(Notices.partner(listOf(words, Notices.Got("Picture", "a.webp", true, null))))
        assertNull(Notices.partner(listOf(words, words.copy(talk = "Ivan"))))
    }
}
