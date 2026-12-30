package org.phonon.ui

import org.phonon.app.AudioDevice
import org.phonon.app.CoreLink
import org.phonon.app.CoreReceiver
import org.phonon.app.CoreTransmitter
import org.phonon.app.LinkView
import org.phonon.app.LinkWords
import org.phonon.app.Pictures
import org.phonon.app.PcmFeed
import org.phonon.app.PcmSink
import org.phonon.app.PcmSource
import org.phonon.app.Player
import org.phonon.app.Recorder
import org.phonon.app.RxAudioQueue
import org.phonon.app.RxEvent
import org.phonon.app.RxListener
import java.io.File
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

/** [LinkTest.aLongTalkKeepsTheMemoryLevel]: the first pictures fill what is kept on purpose (decoders, the last pictures shown);
 *  then ~2 MB for a picture each way is healthy, a draft's transmitter never closed made 25. */
private const val WARM = 4
private const val LONG = 6
private const val MOST_MB_A_ROUND = 6.0

/**
 * The app's two-way link against another station, over an "air" of the test's own: no speaker, no microphone. The
 * app is the real one (RxModel, LinkModel, SignalPlayback, the core); the other station is a receiver and a
 * transmitter of the core. Time runs as fast as the decoding goes (about ten times faster than life).
 */
class LinkTest : RxRig() {
    /** The app's speaker: [take] is what it plays in the next 100 ms (mono, the left channel). */
    private class Speaker : PcmSink {
        @Volatile private var feed: PcmFeed? = null
        private var onEnd: (String?) -> Unit = {}
        private var left = ByteArray(0)
        private var last = false                           // the feed has given all (it is not asked after its end)
        override val playing get() = feed != null
        @Volatile override var framesPlayed = 0L
        override fun play(feed: PcmFeed, device: AudioDevice?, onEnd: (String?) -> Unit) {
            this.onEnd = onEnd; framesPlayed = 0; left = ByteArray(0); last = false; this.feed = feed
        }
        override fun stop() = over()
        private fun over() { if (feed != null) { feed = null; onEnd(null) } }
        fun take(): ShortArray {
            val out = ShortArray(TICK)
            val f = feed ?: return out
            while (!last && left.size < TICK * 4) f.next().let { if (it == null) last = true else left += it }
            val n = minOf(left.size, TICK * 4)
            if (n == 0) { over(); return out }
            for (i in 0 until n / 4) out[i] = short(left, 4 * i)
            left = left.copyOfRange(n, left.size)
            framesPlayed += n / 4
            return out
        }
    }

    private class Mic : PcmSource {
        override val levelDb = -20.0
        override val lostMs = 0.0
        override val inUse = "test air"
        @Volatile private var to: ((ByteArray) -> Unit)? = null
        override fun start(source: Int, device: AudioDevice?, onChunk: (ByteArray) -> Unit, onError: (String) -> Unit) { to = onChunk }
        override fun stop() { to = null }
        fun give(b: ByteArray) { to?.invoke(b) }
    }

    /** The other station. */
    private inner class Partner(name: String) {
        val news = mutableListOf<String>()
        val texts = mutableListOf<String>()
        var view = LinkView()
        private var asks = false
        private var playing = false
        val tx = CoreTransmitter()
        val rx: CoreReceiver = CoreReceiver(object : RxListener {
            override fun onEvent(kind: String, json: String) {
                when (val e = RxEvent.parse(kind, json)) {
                    is RxEvent.LinkSend -> asks = true
                    is RxEvent.LinkState -> view = e.view
                    is RxEvent.LinkNews -> { news += e.what; if (e.text.isNotEmpty()) texts += e.text }
                    else -> {}
                }
            }
        }).also { it.linkOpen(name, 1.0, 0.0, false) }

        fun plays(): ShortArray {
            val out = ShortArray(TICK)
            if (!playing) return out
            val b = tx.signalRead(TICK)
            if (b.isEmpty()) { playing = false; rx.linkSent(0.0) }
            for (i in 0 until b.size / 4) out[i] = short(b, 4 * i)
            return out
        }

        fun hears(b: ByteArray) {
            rx.feedPcm16(b)
            if (asks) { asks = false; rx.linkTake(tx, "both", 0.8); playing = true }
        }

        fun count(what: String) = news.count { it == what }
        fun message() = rx.fileInfo(File(home, "partner").path, "").message
    }

    @Volatile private var speaker = Speaker()
    private val mic = Mic()
    private val rnd = java.util.Random(7)

    @BeforeTest
    fun air() {
        SettingsStore.update { it.copy(linkName = "Оля", linkForm = PicForm(size = "240p")) }
        RxModel.recorder = mic
        LinkModel.sink = { Speaker().also { speaker = it } }         // (a new one for each sound, as the app has)
        LinkLog.dir = { File(home, "links") }
        Talks.root = { File(home, "talks") }
        Talks.reset()
        LinkModel.open(null)
    }

    @AfterTest
    fun quietAgain() {
        if (RxModel.listening) stopListening()
        RxModel.queue = RxAudioQueue({ File(home, "tmp") })
        RxModel.recorder = Recorder()
        LinkModel.sink = { Player() }
        LinkLog.next()
        LinkLog.dir = { File(org.phonon.app.appDataDir(), "links") }
        Talks.root = { File(org.phonon.app.appDataDir(), "talks") }
    }

    /** The log's lines without the clock and the seconds. */
    private fun log() = File(home, "links").listFiles()!!.single().readLines().drop(2).map { it.drop(23) }

    /** Both hear each other, and themselves louder, with some noise; until [done], at most [most] s of sound. */
    private fun talk(p: Partner, what: String, most: Double = 60.0, done: () -> Boolean): Double {
        var t = 0.0
        while (!done()) {
            assertTrue(t < most, "$what: not in $most s; app ${LinkModel.view}, ${lines().map { it.copy(picture = null) }}, \"${LinkModel.error}\"; partner ${p.view} ${p.news}")
            val a = speaker.take()
            val b = p.plays()
            fun mix(own: ShortArray, other: ShortArray) = ByteArray(2 * TICK).also { out ->
                for (i in 0 until TICK) {
                    val v = (own[i] * 0.9 + other[i] * 0.3 + 300 * rnd.nextGaussian()).toInt().coerceIn(-32768, 32767)
                    out[2 * i] = v.toByte(); out[2 * i + 1] = (v shr 8).toByte()
                }
            }
            mic.give(mix(a, b))
            p.hears(mix(b, a))
            while (RxModel.queue.isNotEmpty()) Thread.sleep(1)
            Thread.sleep(8)
            t += TICK / 48000.0
        }
        return t
    }

    /** A tap: on the UI thread, as in the app (LinkModel's lists belong to it; from the test's own thread one text was
     *  handed to the station twice). */
    private fun user(tap: () -> Unit) = javax.swing.SwingUtilities.invokeAndWait(tap)

    /** The two tabs share one receiver: the other one listens only when the user says so; a link is ended first. The Link tab
     *  waits for a call alone, the Receive tab hears a call too. */
    @Test
    fun oneTabListens() {
        val p = Partner("Ivan")
        val receive = { RxModel.take(calls = false) { RxModel.listen() } }
        val wait = { RxModel.take(calls = true) { RxModel.listen(calls = true) } }
        user(receive)
        until("listening") { RxModel.listening }
        assertEquals(null to false, RxModel.switch to RxModel.byLink)
        // asked, and refused: nothing changes; a call asks too
        user(wait)
        assertEquals(true, RxModel.switch?.calls)
        user { RxModel.keepAsItIs() }
        user { LinkModel.call("Ivan") }
        assertEquals(true to "idle", (RxModel.switch != null) to LinkModel.view.state)
        user { RxModel.keepAsItIs() }
        assertEquals(true to false, RxModel.listening to RxModel.byLink)
        // agreed: it waits for a call, and hears one
        user(wait); user { RxModel.switchOver() }
        until("waiting") { RxModel.listening && RxModel.forCalls && RxModel.byLink }
        assertEquals(null, RxModel.switch)
        talk(p, "a second of quiet", done = { RxModel.recordedS > 1.0 })
        p.rx.linkCall("оля", LinkModel.AIR)
        talk(p, "the call") { LinkModel.view.state == "ringing" }
        user { LinkModel.answer() }
        talk(p, "the link") { LinkModel.linked && p.view.state == "linked" }
        // the Receive tab in the midst of a link: goodbye first
        user(receive)
        assertEquals(false, RxModel.switch?.calls)
        assertTrue(LinkModel.linked)
        user { RxModel.switchOver() }
        talk(p, "the Receive tab listens") { RxModel.listening && !RxModel.forCalls }
        talk(p, "the partner knows") { p.view.state == "idle" }
        assertEquals("idle" to false, LinkModel.view.state to RxModel.byLink)
        // the same amid our own call: there is no goodbye to wait for
        user { LinkModel.call("Nobody") }
        user { RxModel.switchOver() }
        talk(p, "our call") { LinkModel.view.state == "calling" }
        user(receive); user { RxModel.switchOver() }
        talk(p, "the Receive tab again") { RxModel.listening && !RxModel.forCalls && LinkModel.view.state == "idle" }
        assertEquals("", LinkModel.error)
        p.rx.close()
    }

    private fun lines() = LinkModel.talk?.lines.orEmpty()
    private fun mine() = lines().filter { it.mine }
    private fun theirs() = lines().filter { !it.mine && it.kind != "note" }

    @Test
    fun aTalkBothWays() {
        val p = Partner("Ivan")
        RxModel.listen()
        until("listening") { RxModel.listening }
        talk(p, "a second of quiet", done = { RxModel.recordedS > 1.0 })
        p.rx.linkCall("оля", LinkModel.AIR)
        talk(p, "the call") { LinkModel.view.state == "ringing" }
        assertEquals("Ivan" to false, LinkModel.view.partner to LinkModel.active)
        user { LinkModel.answer() }
        // (the talk opens by itself a moment after the state: only then is there a field to type in)
        talk(p, "the link") { LinkModel.linked && p.view.state == "linked" && LinkModel.open != null }
        assertEquals(Screen.Link to "Ivan", AppNav.screen to LinkModel.open?.name)
        until("the note") { lines().any { it.kind == "note" } }       // (written right after the talk opens, on the UI thread)
        assertEquals(trf("%s called you: linked", "Ivan"), lines().last { it.kind == "note" }.text)

        user { LinkModel.sendText(" Привіт! ") }
        talk(p, "our message") { mine().lastOrNull()?.state == "delivered" }
        assertEquals(listOf("Привіт!"), p.texts)
        p.rx.linkText("Здоров, Олю")
        talk(p, "their message") { theirs().isNotEmpty() }
        assertEquals(listOf("text" to "Здоров, Олю"), theirs().map { it.kind to it.text })
        until("how theirs came") { theirs().last().modem.isNotEmpty() }       // (written a moment after the words)
        assertEquals(listOf("room-qpsk-x7", "room-qpsk-x7"), lines().filter { it.kind == "text" }.map { it.modem })
        // (too long for frames: a file of its own)
        val long = "Довге повідомлення. ".repeat(12).trim()
        user { LinkModel.sendText(long) }
        talk(p, "our long message") { mine().lastOrNull()?.state == "delivered" }
        assertEquals(long, p.message())
        // (heard well: the longer ones by air-qpsk, DECISIONS J18)
        assertEquals("air-qpsk", mine().last().modem)

        // our picture: its sheet says what it costs, another size costs less, then it goes with its caption
        user { LinkModel.draftForm { it.copy(size = "480p") } }
        user { LinkModel.attach(File("../../samples/test_card.png").readBytes(), "card.png") }
        val d = LinkModel.draft!!
        until("encoded") { d.length > 0 }
        val (large, seconds) = d.length to LinkModel.seconds(d.length)!!
        user { LinkModel.draftForm { it.copy(size = "240p") } }
        until("encoded again") { d.length > 0 }
        assertTrue(d.length < large && LinkModel.seconds(d.length)!! < seconds && d.size[1] <= 240, "${d.size} ${d.length} of $large")
        // grey: smaller, no colour left; a quality dragged up and back: only the last one counts
        val coloured = d.length
        user { LinkModel.draftForm { it.copy(grey = true) } }
        until("encoded in grey") { d.length > 0 }
        assertTrue(d.length < coloured && org.phonon.app.PlatformImages.decode(d.png)!!.argb.all { p -> listOf(p shr 16 and 255, p shr 8 and 255, p and 255).let { it.max() - it.min() <= 3 } },
            "${d.length} of $coloured")
        user { LinkModel.draftForm { it.copy(grey = false) }; for (q in 51..90) LinkModel.draftForm { it.copy(quality = q) } }
        until("encoded sharper") { d.length > 0 }
        assertTrue(d.length > coloured && d.form.quality == 90, "${d.length} of $coloured, ${d.form}")
        user { LinkModel.draftForm { it.copy(quality = 50) } }
        until("encoded as before") { d.length > 0 }
        assertEquals(coloured, d.length)
        user { LinkModel.sendDraft(" Тестова картка ") }
        assertEquals(null, LinkModel.draft)
        assertEquals("Тестова картка" to d.size, mine().last().let { it.text to it.size })
        assertNotNull(mine().last().picture)
        talk(p, "our picture", 120.0) { mine().last().let { it.kind == "picture" && it.state == "delivered" } }
        assertEquals("Тестова картка", p.rx.pictureCaption())
        assertEquals("card.png" to d.size, File(mine().last().file).let { it.name to org.phonon.app.PlatformImages.bounds(it.readBytes())?.toList() })
        assertTrue(p.rx.av1Png().isNotEmpty())
        // the same in black and white, with a caption too: a few times shorter, only the two colours arrive
        val colour = mine().last().let { d.length }
        user { LinkModel.draftForm { it.copy(bw = true) }; LinkModel.attach(File("../../samples/test_card.png").readBytes(), "plan.png") }
        val bw = LinkModel.draft!!
        until("encoded in black and white") { bw.length > 0 }
        assertTrue(bw.length < colour, "${bw.length} of $colour")
        user { LinkModel.sendDraft("План"); LinkModel.draftForm { it.copy(bw = false) } }
        talk(p, "our plan", 120.0) { mine().last().let { it.text == "План" && it.state == "delivered" } }
        assertEquals("План", p.rx.pictureCaption())
        val plan = org.phonon.app.PlatformImages.decode(p.rx.av1Png())!!
        assertEquals(setOf(0, 0xFFFFFF), plan.argb.map { it and 0xFFFFFF }.toSet())
        p.tx.encodeFile(ByteArray(700) { (it * 31 % 251).toByte() }, "a.bin", false, "room-qpsk")
        p.rx.linkContent(p.tx, "a.bin")
        talk(p, "their file") { theirs().size == 2 && theirs().last().state == "" }
        assertEquals("file", theirs().last().kind)
        assertTrue(theirs().last().text.endsWith("a.bin"), theirs().last().text)
        until("their file saved") { theirs().last().file.isNotEmpty() }       // (on a thread of its own)
        assertEquals(700L to "ivan", File(theirs().last().file).let { it.length() to it.parentFile.name })

        // their picture: its place first, then the rows that are here over the preview; one line all the time
        Pictures.encodePicture(p.tx, File("../../samples/test_card.png").readBytes(), "av1-8p", 0, 0, 640, 480, 90, false, "")
        p.rx.linkContent(p.tx, "card", "Моя картка")
        val seen = mutableListOf<String>()
        talk(p, "their picture", 120.0) {
            val l = theirs().last()
            if (l.kind == "picture") {
                val s = if (l.state == "") "here" else if (l.picture == null) "place" else "rows"
                if (seen.lastOrNull() != s) seen += s
            }
            l.kind == "picture" && l.state == ""
        }
        assertEquals(listOf("place", "rows", "here"), seen)
        assertEquals(3, theirs().size)
        assertTrue(theirs().last().let { it.size == listOf(640, 480) && (it.modem.startsWith("room-") || it.modem.startsWith("air-")) && it.missing == 0 }, "${theirs().last().copy(picture = null)}")

        until("saved") { theirs().last().file.isNotEmpty() }
        assertEquals("Моя картка", theirs().last().text)
        assertEquals(listOf(640, 480), org.phonon.app.PlatformImages.bounds(File(theirs().last().file).readBytes())?.toList())
        // (all of it is in the talk's folder, nothing among the one-way receptions)
        assertEquals(emptyList(), received.listFiles().orEmpty().map { it.name })
        assertEquals("", LinkModel.captionOf("a".repeat(255)).drop(255) + LinkModel.captionOf("ї".repeat(200)).drop(127))

        // (ended at once: the receipt they wait for goes with the goodbye)
        user { LinkModel.end() }
        talk(p, "goodbye") { LinkModel.view.state == "idle" && p.count("goodbye") == 1 && !LinkModel.sending }
        assertEquals(listOf(tr("You ended the link")), lines().filter { it.kind == "note" }.drop(1).map { it.text })
        until("the talk's screen closed") { LinkModel.open == null }
        // (the partner's goodbye says that it knows: nothing more to listen for. We may have read it before the
        // partner's last 0.1 s was played: it is given that time)
        val rest = talk(p, "the partner's end", 2.0) { p.view.state == "idle" }
        val more = rest + talk(p, "the listening over") { !RxModel.listening }
        assertTrue(more < 2.0, "$more s after the goodbyes")
        assertEquals(4 to 3, p.count("received") to p.count("delivered"))
        val log = log()
        for (w in listOf("heard call ", "our user answers", "say answer ", "send ", "the speaker is quiet at ", "heard receipt ", "delivered ", "heard a burst of ", "received ", "our user ends it"))
            assertTrue(log.any { it.startsWith(w) }, "\"$w\" is not in the log: $log")
        assertTrue(log.none { "Ivan" in it || "Оля" in it || "Привіт" in it || "a.bin" in it }, "no names, no contents: $log")
        assertEquals("", LinkModel.error)
        p.rx.close()
    }

    /** What is alive with the garbage gone, MB: the memory outside Java (the core's, the pictures') and Java's objects. Java's
     *  own reserve is left out: it goes up and down by tens of MB. The least of a few looks: memory is given back a moment later. */
    private fun aliveMb(): Pair<Double, Double> {
        val os = java.lang.management.ManagementFactory.getOperatingSystemMXBean() as com.sun.management.OperatingSystemMXBean
        val m = java.lang.management.ManagementFactory.getMemoryMXBean()
        val looks = (1..4).map {
            System.gc(); Thread.sleep(300)
            val mb = 1048576.0
            (os.committedVirtualMemorySize - m.heapMemoryUsage.committed - m.nonHeapMemoryUsage.committed) / mb to m.heapMemoryUsage.used / mb
        }
        return looks.minOf { it.first } to looks.minOf { it.second }
    }

    /** A large picture each way, again and again: what a talk leaves in memory is a small picture a message, no more (DESIGN E94). */
    @Test
    fun aLongTalkKeepsTheMemoryLevel() {
        val p = Partner("Ivan")
        user { LinkModel.call("Ivan") }
        until("listening") { RxModel.listening }
        talk(p, "the call") { p.view.state == "ringing" }
        p.rx.linkAnswer()
        talk(p, "the link") { LinkModel.linked && p.view.state == "linked" && LinkModel.open != null }
        val card = org.phonon.app.PlatformImages.run { png(Pictures.scale(decode(File("../../samples/test_card.png").readBytes())!!, 2880, 2160)) }
        // (large and coarse: megabytes in memory, seconds on the air)
        user { LinkModel.draftForm { it.copy(size = "2160p", quality = 5) } }
        fun round(i: Int) {
            user { LinkModel.attach(card, "c$i.png") }
            until("encoded $i") { (LinkModel.draft?.length ?: 0) > 0 }
            user { LinkModel.sendDraft("ours $i") }
            talk(p, "our picture $i", 120.0) { mine().last().let { it.text == "ours $i" && it.state == "delivered" } }
            Pictures.encodePicture(p.tx, card, "av1-8p", 0, 0, 1440, 1080, 5 + i, false, "")      // (each another content)
            p.rx.linkContent(p.tx, "card", "theirs $i")
            talk(p, "their picture $i", 120.0) { theirs().lastOrNull()?.let { it.text == "theirs $i" && it.state == "" && it.file.isNotEmpty() } == true }
        }
        repeat(WARM) { round(it) }
        val alive = (0..LONG).map { n -> if (n > 0) round(WARM + n - 1); aliveMb().let { it.first + it.second } }
        // (the median of the slopes between any two looks: one look at a bad moment is 20 MB off and moves it little)
        val slopes = alive.indices.flatMap { a -> (a + 1..alive.lastIndex).map { b -> (alive[b] - alive[a]) / (b - a) } }.sorted()
        val each = slopes[slopes.size / 2]
        val said = "%.1f MB more for a picture each way; alive, MB: ".format(java.util.Locale.US, each) + alive.joinToString(" ") { "%.0f".format(java.util.Locale.US, it) }
        println("MEMORY of a talk: $said")
        assertTrue(each < MOST_MB_A_ROUND, said)
        assertEquals("", LinkModel.error)
        p.rx.close()
    }

    /** An answer, a changed and a deleted message, both ways; and all of it is there after the app's end. */
    @Test
    fun wordsAboutEarlierOnes() {
        val p = Partner("Ivan")
        user { LinkModel.call("Ivan") }
        until("listening") { RxModel.listening }
        talk(p, "the call") { p.view.state == "ringing" }
        p.rx.linkAnswer()
        talk(p, "the link") { LinkModel.linked && p.view.state == "linked" && LinkModel.open != null }
        p.rx.linkText("Де ти?")
        talk(p, "their message") { theirs().size == 1 }
        val asked = theirs().single()
        user { LinkModel.answerTo(asked); LinkModel.sendText("Дома") }
        assertEquals(asked.n to null, mine().last().re to LinkModel.open!!.answers)
        talk(p, "our answer") { mine().last().state == "delivered" }
        assertEquals(LinkWords("reply", asked.id, false, "Дома"), CoreLink.unmark(p.texts.last()))
        val ours = mine().last()
        // they answer ours, change their first one, and take the answer away
        p.rx.linkText(CoreLink.mark("reply", ours.air, false, "Добре"))
        // (the line, and then what it answers: two steps on the UI thread, this one can look between them)
        talk(p, "their answer") { theirs().size == 2 && theirs().last().re != 0L }
        assertEquals("Добре" to ours.n, theirs().last().let { it.text to it.re })
        val answer = theirs().last().id
        p.rx.linkText(CoreLink.mark("edit", asked.id, true, "Де ти зараз?"))
        talk(p, "their change") { theirs().first().edited }
        assertEquals(listOf("Де ти зараз?", "Добре"), theirs().map { it.text })
        p.rx.linkText(CoreLink.mark("delete", answer, true, ""))
        talk(p, "their deletion") { theirs().size == 1 }
        // (ours is not theirs to change)
        p.rx.linkText(CoreLink.mark("edit", ours.air, false, "Не вдома"))
        p.rx.linkText("Агов")
        talk(p, "the next one") { theirs().last().text == "Агов" }
        assertEquals(listOf("Дома"), mine().map { it.text })
        // ours is changed, then deleted
        user { LinkModel.change(mine().single()) }
        assertEquals("Дома", LinkModel.open!!.typed)
        user { LinkModel.sendText("Вдома") }
        assertEquals(listOf("Вдома" to true), mine().filter { !it.hidden }.map { it.text to it.edited })
        assertTrue(LinkModel.changing(mine().first { !it.hidden }))
        talk(p, "our change") { mine().none { it.hidden } }
        assertFalse(LinkModel.changing(mine().single()))
        assertEquals(LinkWords("edit", ours.air, true, "Вдома"), CoreLink.unmark(p.texts.last()))
        Talks.written()
        val kept = File(LinkModel.talk!!.dir, "talk.jsonl").readLines()
        assertTrue(kept.any { "\"edited\":true" in it && "\"air\":${ours.air}" in it }, "$kept")
        user { LinkModel.delete(setOf(mine().single().n), true) }
        talk(p, "our deletion") { mine().isEmpty() }
        assertEquals(LinkWords("delete", ours.air, true, ""), CoreLink.unmark(p.texts.last()))
        assertEquals("", LinkModel.error)
        p.rx.close()
    }

    /** A picture that is here already, sent again after a word: at its new place too, with a file of its own (run 71). */
    @Test
    fun theSamePictureAgain() {
        val p = Partner("Ivan")
        user { LinkModel.call("Ivan") }
        until("listening") { RxModel.listening }
        talk(p, "the call") { p.view.state == "ringing" }
        p.rx.linkAnswer()
        talk(p, "the link") { LinkModel.linked && p.view.state == "linked" && LinkModel.open != null }
        Pictures.encodePicture(p.tx, File("../../samples/test_card.png").readBytes(), "av1-8p", 0, 0, 160, 120, 20, false, "")
        fun send(n: Int) {
            p.rx.linkContent(p.tx, "card", "")
            talk(p, "picture $n") { theirs().count { it.kind == "picture" && it.state == "" && it.file.isNotEmpty() } == n && p.count("delivered") == 2 * n - 1 }
        }
        send(1)
        p.rx.linkText("Ще раз")
        talk(p, "a word") { p.count("delivered") == 2 }
        send(2)
        assertEquals(listOf("picture", "text", "picture"), theirs().map { it.kind })
        val (a, b) = theirs().filter { it.kind == "picture" }
        assertTrue(a.id == b.id && a.file != b.file && File(a.file).readBytes().contentEquals(File(b.file).readBytes()), "$a $b")
        assertEquals("", LinkModel.error)
        p.rx.close()
    }

    /** Linked with "Ivan", our call. */
    private fun linkedWithIvan(): Partner {
        val p = Partner("Ivan")
        user { LinkModel.call("Ivan") }
        until("listening") { RxModel.listening }
        talk(p, "the call") { p.view.state == "ringing" }
        p.rx.linkAnswer()
        talk(p, "the link") { LinkModel.linked && p.view.state == "linked" && LinkModel.open != null }
        return p
    }

    /** Either may take a message away for both; the whole chat too; and it is not in the talk's file any more. */
    @Test
    fun awayForBoth() {
        val p = linkedWithIvan()
        user { LinkModel.sendText("Перше"); LinkModel.sendText("Друге"); LinkModel.sendText("Третє") }
        p.rx.linkText("Чужинське")
        talk(p, "all of them") { theirs().size == 1 && mine().size == 3 && mine().all { it.state == "delivered" } }
        val (one, two, three) = mine()
        val other = theirs().single()
        // ours, by the partner
        p.rx.linkText(CoreLink.mark("delete", one.air, false, ""))
        talk(p, "gone here") { mine().none { it.n == one.n } }
        // ours and the partner's together, here and there; one of ours only here
        user { LinkModel.delete(setOf(two.n, other.n), true); LinkModel.delete(setOf(three.n), false) }
        // (there first: till the partner has answered they stay, and say that they go)
        assertEquals(setOf(two.n, other.n), lines().filter { !it.hidden && !it.note }.map { it.n }.toSet())
        assertTrue(lines().filter { !it.hidden && !it.note }.all { LinkModel.leaving(it) && !LinkModel.canChange(it) })
        talk(p, "told") { lines().none { it.mine } }
        assertEquals(setOf(LinkWords("delete", two.air, true, ""), LinkWords("delete", other.id, false, "")), p.texts.map(CoreLink::unmark).filter { it.mark == "delete" }.toSet())
        Talks.written()
        val file = File(LinkModel.talk!!.dir, "talk.jsonl")
        for (w in listOf("Перше", "Друге", "Третє", "Чужинське")) assertTrue(w !in file.readText(), "$w is still in the file")
        // the whole chat: by us, then by the partner
        p.rx.linkText("Знову")
        talk(p, "one more") { theirs().size == 1 }
        user { LinkModel.clear(LinkModel.open!!, true) }
        assertTrue(LinkModel.leaving(theirs().single()))
        talk(p, "cleared there") { p.texts.any { CoreLink.unmark(it).mark == "clear" } && lines().isEmpty() }
        p.rx.linkText("І знову")
        talk(p, "one more") { theirs().size == 1 }
        p.rx.linkText(CoreLink.mark("clear", 0, true, ""))
        talk(p, "cleared here") { theirs().isEmpty() }
        assertEquals(listOf(trf("%s cleared the chat", "Ivan")), lines().map { it.text })
        assertEquals("", LinkModel.error)
        p.rx.close()
    }

    /** A picture first and words after it: the words come first, and the picture has its place over them on both sides. How it is heard is asked and
     *  answered by the stations themselves. */
    @Test
    fun aPlaceForWhatComesLater() {
        val p = linkedWithIvan()
        user { LinkModel.attach(File("../../samples/test_card.png").readBytes(), "card.png") }
        until("encoded") { LinkModel.draft!!.length > 0 }
        user { LinkModel.sendDraft(""); LinkModel.sendText("Під картинкою") }
        talk(p, "the words") { p.texts.any { it == "Під картинкою" } }
        val place = p.texts.map(CoreLink::unmark).single { it.mark == "soon" }
        assertEquals(mine().first().air to true, place.re to place.own)
        assertTrue(place.text.matches(Regex("p\\d+x\\d+")), place.text)
        talk(p, "the picture", 200.0) { mine().all { it.state == "delivered" } }
        // the partner's: a place, the words, then the thing in that place
        Pictures.encodePicture(p.tx, File("../../samples/test_card.png").readBytes(), "av1-8p", 0, 0, 160, 120, 20, false, "")
        val id = p.rx.linkContent(p.tx, "card", "").items.last().id
        p.rx.linkText(CoreLink.mark("soon", id, true, "p160x120"))
        p.rx.linkText("Нижче")
        talk(p, "their words") { theirs().any { it.text == "Нижче" } }
        assertEquals(listOf("picture", "text"), theirs().map { it.kind })
        assertTrue(theirs().first().let { it.state in setOf("soon", "coming") && it.size == listOf(160, 120) }, "${theirs().first()}")
        talk(p, "their picture") { theirs().first().let { it.state == "" && it.file.isNotEmpty() } }
        assertEquals(listOf("picture", "text"), theirs().map { it.kind })
        // how are we heard: the partner's app asks ours; and ours asks, the partner's station answers
        p.rx.linkText(CoreLink.mark("ask", 0, true, "signal"))
        talk(p, "our report") { p.texts.any { CoreLink.unmark(it).mark == "tell" } }
        val report = LinkModel.heardAs(CoreLink.unmark(p.texts.last()).text, LinkModel.view.steps)
        assertTrue(report != null && "dB" in report && "Phonon" in report, "${p.texts.last()} -> $report")
        user { LinkModel.sendText("/signal") }
        talk(p, "our question") { p.texts.any { CoreLink.unmark(it).mark == "ask" } && mine().last().state == "delivered" }
        p.rx.linkTell("5/15 100 0.7.0")
        talk(p, "their report") { theirs().last().kind == "signal" }
        assertTrue("5/15" in theirs().last().text, theirs().last().text)
        assertEquals("", LinkModel.error)
        p.rx.close()
    }

    /** "/ping": one line here with the time, how the reply was heard and the step; the partner's talk gets no message. */
    @Test
    fun aPing() {
        user { LinkModel.open(Talks.with("Ivan")); LinkModel.sendText("/ping") }
        assertEquals(tr("A ping needs a link"), LinkModel.error)
        val p = linkedWithIvan()
        val before = lines().size
        user { LinkModel.sendText("/ping") }
        assertEquals("", LinkModel.error)
        talk(p, "the ping") { lines().size > before }
        val said = lines().drop(before).single()
        assertEquals("note", said.kind)
        assertTrue(said.text.startsWith(tr("Ping: %s s · %s dB here · our data go by %s").substringBefore('%')) && tr("only a slow frame was heard") !in said.text, said.text)
        assertEquals(tr("Ping: no answer"), LinkModel.pingedAs("", listOf("a")))
        assertTrue(LinkModel.pingedAs("7.1 -3 0 2", listOf("a")).endsWith(tr("only a slow frame was heard")))
        p.rx.close()
    }

    /** "/test": both directions tried; a card of each here, no other line, no file, and the talk goes on. */
    @Test
    fun aTestOfTheChannel() {
        user { LinkModel.open(Talks.with("Ivan")); LinkModel.sendText("/test") }
        assertEquals(tr("A test needs a link"), LinkModel.error)
        val p = linkedWithIvan()
        val before = lines().size
        user { LinkModel.sendText("/test") }
        assertEquals("", LinkModel.error)
        fun cards() = lines().drop(before).filter { it.kind == "signal" }
        talk(p, "the test", 240.0) { cards().size == 2 }
        assertEquals(listOf(trf("You to %s:", "Ivan"), trf("%s to you:", "Ivan")), cards().map { it.text.lines().first() })
        for (c in cards()) assertTrue(c.text.lines().size >= 3 && ": 100 %" in c.text && trf("Fastest that came whole: %s", "") in c.text, c.text)
        user { LinkModel.sendText("Далі") }
        talk(p, "the next word") { mine().lastOrNull()?.state == "delivered" }
        assertEquals(listOf("note", "signal", "signal", "text"), lines().drop(before).map { it.kind })
        assertEquals(null, LinkModel.testedAs("test", listOf("a")))
        assertEquals(null, LinkModel.testedAs("test 99:100:5 x:1 0", listOf("a")))
        p.rx.close()
    }

    /** Not answered for, sent again while the station still has it: once at the partner, under the same number. */
    @Test
    fun sentAgain() {
        val p = linkedWithIvan()
        user { LinkModel.sendText("Агов") }
        val away = Partner("nobody")
        talk(away, "given up", 240.0) { mine().single().state == "failed" }
        until("idle") { LinkModel.view.state == "idle" }
        val air = mine().single().air
        user { LinkModel.again(mine().single()); LinkModel.call("Ivan") }
        // (the partner did not notice that we were away: its link goes on without a ring)
        talk(p, "delivered", 120.0) { mine().single().state == "delivered" }
        assertEquals(air, mine().single().air)
        assertEquals(1, p.texts.count { it == "Агов" })
        away.rx.close()
        p.rx.close()
    }

    /** By ultrasound: the other one needs no setting, and the next call to it goes the same way. */
    @Test
    fun byUltrasound() {
        val p = Partner("Ivan")
        user { LinkModel.call("Ivan", LinkModel.ULTRA) }
        until("listening") { RxModel.listening }
        talk(p, "the call") { p.view.state == "ringing" }
        assertEquals(LinkModel.ULTRA to LinkModel.ULTRA, p.view.kind to SettingsStore.current.linkWay)
        p.rx.linkAnswer()
        talk(p, "the link") { LinkModel.linked && p.view.state == "linked" && LinkModel.open != null }
        user { LinkModel.sendText("Тихо") }
        talk(p, "our message") { mine().lastOrNull()?.state == "delivered" }
        assertEquals("Тихо" to "ultra-qpsk-x7", p.texts.single() to mine().single().modem)
        assertEquals(LinkModel.ULTRA, LinkModel.talk!!.way)
        p.rx.close()
    }

    /** A file on its way, stopped by our user: its burst is cut, the partner is told, the next message goes. */
    @Test
    fun aSendingStopped() {
        val p = Partner("Ivan")
        user { LinkModel.call("Ivan") }
        until("listening") { RxModel.listening }
        talk(p, "the call") { p.view.state == "ringing" }
        p.rx.linkAnswer()
        talk(p, "the link") { LinkModel.linked && p.view.state == "linked" && LinkModel.open != null }
        user { LinkModel.sendFile(ByteArray(160_000).also { rnd.nextBytes(it) }, "big.bin") }
        talk(p, "the second burst", 90.0) { log().count { it.startsWith("send ") } == 2 && LinkModel.sending && mine().last().packets > 0 }
        val l = mine().last()
        assertTrue(l.state == "sending" && '1' in l.cells && '0' in l.cells && l.first > 0, "$l")
        user { LinkModel.drop(l) }
        val t = talk(p, "the partner knows", 30.0) { p.count("cancelled") == 1 }
        assertTrue(t < 12.0 && mine().isEmpty() && p.view.incoming == null, "$t s, ${mine()}")
        user { LinkModel.sendText("далі") }
        talk(p, "the next message") { mine().lastOrNull()?.state == "delivered" }
        assertEquals("" to "далі", LinkModel.error to p.texts.last())
        p.rx.close()
    }

    /** The user ends the link in the middle of a long burst: it is cut, the partner is told. */
    @Test
    fun anEndInTheMiddle() {
        val p = Partner("Ivan")
        user { LinkModel.call("Ivan") }
        until("listening") { RxModel.listening }
        talk(p, "the call") { p.view.state == "ringing" }
        p.rx.linkAnswer()
        talk(p, "the link") { LinkModel.linked && p.view.state == "linked" && LinkModel.open != null }
        user { LinkModel.sendFile(ByteArray(160_000).also { rnd.nextBytes(it) }, "big.bin") }      // (random: a pattern packs to nothing)
        talk(p, "a part of the file") { (p.view.incoming?.of ?: 0) > 0 && LinkModel.sending }
        // (a burst of many blocks and its receipt; then the next one, not over it: run 50)
        talk(p, "the second burst", 90.0) { log().count { it.startsWith("send ") } == 2 && LinkModel.sending }
        assertEquals(1, log().count { it.startsWith("heard receipt ") }, "one receipt for one burst: ${log()}")
        // (ended the moment it begins: its sound is not even open yet)
        user { LinkModel.end() }
        val t = talk(p, "goodbye", 90.0) { LinkModel.view.state == "idle" && !LinkModel.sending }
        assertTrue(t < 8.0, "$t s to say goodbye")
        talk(p, "the partner knows", 90.0) { p.view.state == "idle" }
        assertEquals(1 to 0, p.count("goodbye") to p.count("lost"))
        p.rx.close()
    }

    /** The partner says goodbye: our listening ends at once, and the next call begins it again. */
    @Test
    fun theirGoodbyeEndsTheListening() {
        val p = Partner("Ivan")
        user { LinkModel.call("Ivan") }
        until("listening") { RxModel.listening }
        talk(p, "the call") { p.view.state == "ringing" }
        p.rx.linkAnswer()
        talk(p, "the link") { LinkModel.linked && p.view.state == "linked" }
        val rows = RxModel.waterfall.version
        p.rx.linkEnd()
        // (our confirmation of the link, their goodbye, and ours that says we have heard it)
        val t = talk(p, "goodbye") { LinkModel.view.state == "idle" }
        // (here a block is 0.1 s: at most 10 changes a second. Counted to the goodbye's end: the stop after it takes 0.2-0.4 s of
        // the clock, 10-20 blocks of this test's sound that nobody records)
        val moved = RxModel.waterfall.version - rows
        assertTrue(moved > 8 * t, "no screen here, the waterfall goes on all the same: $moved in $t s")
        val whole = t + talk(p, "the listening ends") { !RxModel.listening }
        assertTrue(whole < 11.0, "$whole s")
        talk(p, "they know that we know") { p.view.state == "idle" }
        until("the talk's screen closed") { LinkModel.open == null }
        assertEquals(listOf(trf("You called %s: linked", "Ivan"), trf("%s ended the link", "Ivan")), Talks.with("Ivan").lines.filter { it.kind == "note" }.map { it.text })
        p.rx.close()
        val q = Partner("Ivan")
        user { LinkModel.call("Ivan") }
        until("listening again") { RxModel.listening }
        talk(q, "the call again") { q.view.state == "ringing" }
        q.rx.close()
    }

    /** Listening stopped in the middle of a link: the next one is a station again (it stayed "in a link" and could not call). */
    @Test
    fun stoppedInALink() {
        val p = Partner("Ivan")
        user { LinkModel.call("Ivan") }
        until("listening") { RxModel.listening }
        talk(p, "the call") { p.view.state == "ringing" }
        p.rx.linkAnswer()
        talk(p, "the link") { LinkModel.linked }
        stopListening()
        until("over") { LinkModel.view.state == "idle" && !LinkModel.sending }
        user { LinkModel.call("Ivan") }
        until("listening again") { RxModel.listening }
        talk(p, "the next call") { LinkModel.view.state == "calling" }
        assertEquals("", LinkModel.error)
        p.rx.close()
    }

    /** Written without a link, kept over the app's end, sent at the next link in its order; then the talk is deleted. */
    @Test
    fun aTalkGoesOn() {
        val t = Talks.with("Ivan")
        user { LinkModel.open(t) }
        user { LinkModel.sendText("Заздалегідь") }
        user { LinkModel.attach(File("../../samples/test_card.png").readBytes(), "card.png") }
        until("encoded") { LinkModel.draft!!.length > 0 }
        user { LinkModel.sendDraft("Підпис") }
        user { LinkModel.sendFile(ByteArray(500) { (it * 7).toByte() }, "a.bin") }
        until("on the disk") { t.lines.drop(1).all { it.file.isNotEmpty() && it.source.isNotEmpty() } }
        Talks.written()
        fun again() { Talks.reset(); LinkModel.open(null); Talks.load(); until("read") { Talks.loaded } }
        again()
        val u = Talks.find("ivan")!!
        assertEquals(listOf("text Заздалегідь", "picture Підпис", "file a.bin"), u.lines.map { "${it.kind} ${it.text}" })
        assertTrue(u !== t && u.lines.all { it.mine && it.state == "waiting" && it.id < 0 && it.picture == null }, "${u.lines.toList()}")
        val source = File(u.lines[1].source)
        assertTrue(source.isFile)
        val bytes = source.readBytes()

        val p = Partner("Ivan")
        user { LinkModel.open(u) }
        user { LinkModel.call(u.name) }
        until("listening") { RxModel.listening }
        talk(p, "the call") { p.view.state == "ringing" }
        p.rx.linkAnswer()
        talk(p, "all of it", 150.0) { mine().size == 3 && mine().all { it.state == "delivered" } }
        assertTrue(LinkModel.talk === u && u.way == LinkModel.AIR)
        assertEquals("Заздалегідь", p.texts.first())
        assertEquals("Підпис", p.rx.pictureCaption().ifEmpty { "Підпис" })          // (the file came after it)
        until("spare gone") { !source.exists() }
        user { LinkModel.end() }
        talk(p, "goodbye") { LinkModel.view.state == "idle" && !LinkModel.sending }
        Talks.written()
        again()
        val v = Talks.find("Ivan")!!
        assertEquals(LinkModel.AIR, v.way)
        assertEquals(listOf("delivered", "delivered", "delivered"), v.lines.filter { it.mine }.map { it.state })
        assertTrue(v.lines.filter { it.kind == "picture" && it.state in setOf("", "delivered") }.all { it.of > 0 && it.map.length == minOf(it.of, 104) }, "how it came is kept: ${v.lines}")
        assertTrue(v.lines.filter { it.kind == "picture" }.all { File(it.file).isFile })

        // An app closed amid a picture (its line has the modem it was going by), started and linked again: the partner is asked what it
        // has, here all of it, and none of its data go once more (run 63: 11 s of a photo went twice)
        stopListening()
        LinkLog.next()
        val before = File(home, "links").listFiles()!!.toSet()
        val spare = File(v.dir, "again.png").apply { writeBytes(bytes) }
        user {
            LinkModel.open(v)
            Talks.add(v, v.lines.first { it.kind == "picture" }.copy(n = v.lines.maxOf { it.n } + 1000, state = "waiting", source = spare.path, id = -1))
            LinkModel.call(v.name)
        }
        until("listening") { RxModel.listening }
        talk(p, "the second call") { p.view.state == "ringing" }
        p.rx.linkAnswer()
        talk(p, "it is there already") { v.lines.count { it.kind == "picture" && it.state == "delivered" } == 2 }
        val lines = (File(home, "links").listFiles()!!.toSet() - before).single().readLines()
        assertTrue(lines.any { "say ask" in it } && lines.none { " packets of " in it }, lines.joinToString("\n"))
        user { LinkModel.end() }
        talk(p, "the second goodbye") { LinkModel.view.state == "idle" && !LinkModel.sending }
        user { LinkModel.remove(v) }
        Talks.written()
        assertTrue(Talks.all.isEmpty() && !v.dir.exists())
        p.rx.close()
    }

    /** Run 64: a call given up is silent at once, the screen free at once, and the card there goes out; and one given up here
     *  leaves a line instead of a link with nobody. */
    @Test
    fun aCallGivenUp() {
        SettingsStore.update { it.copy(linkWay = LinkModel.AIR) }
        val p = Partner("Ivan")
        user { LinkModel.call("Ivan") }
        until("listening") { RxModel.listening }
        talk(p, "the call") { p.view.state == "ringing" }
        user { LinkModel.end() }
        val s = talk(p, "the card goes out", 8.0) { p.view.state == "idle" }
        // (the goodbye lets "it rings" end first)
        assertTrue(s < 7.0, "$s s")
        assertEquals("missed", p.news.last())
        assertTrue(LinkModel.view.state == "idle" && "ending" !in log().joinToString("\n"), log().joinToString("\n"))
        // amid the sound of a call: that is cut
        talk(p, "the goodbye is over", 5.0) { !LinkModel.sending }
        user { LinkModel.call("Ivan") }
        talk(p, "the next call sounds") { LinkModel.view.state == "calling" && LinkModel.sending && speaker.framesPlayed > 24000 }
        val call = speaker
        user { LinkModel.end() }
        talk(p, "cut", 1.0) { LinkModel.view.state == "idle" && speaker !== call || !LinkModel.sending }
        assertTrue(call.framesPlayed < 60000, "${call.framesPlayed}")
        talk(p, "its goodbye", 10.0) { speaker !== call && !LinkModel.sending && RxModel.listening }
        // the other way round, and our user has answered already: no link, and that is said
        val t = RxModel.recordedS
        talk(p, "quiet", 12.0) { p.view.state == "idle" && RxModel.recordedS > t + 2.0 }
        p.rx.linkCall("оля", LinkModel.AIR)
        talk(p, "a call here") { LinkModel.view.state == "ringing" }
        p.rx.linkEnd()
        user { LinkModel.answer() }
        talk(p, "answering", 5.0) { LinkModel.view.state != "ringing" }
        assertTrue(!LinkModel.linked)
        talk(p, "nobody there", 60.0) { LinkModel.view.state == "idle" && LinkModel.said.isNotEmpty() }
        assertTrue("Ivan" in LinkModel.said && Talks.all.isEmpty(), LinkModel.said)
        assertEquals("", LinkModel.error)
        p.rx.close()
    }

    /** Run 64: the receiver was behind the sound, and the station spoke over what waited. It speaks when all of it is heard. */
    @Test
    fun silentWhileSoundWaits() {
        user { LinkModel.call("Ivan") }
        until("listening") { RxModel.listening }
        // (six seconds recorded in no time; in the recorder's pieces, for one piece is taken whole however long it is)
        repeat(60) { mic.give(ByteArray(2 * TICK)) }
        until("the call") { LinkModel.sending }
        // (a line: the clock, the seconds of sound heard, the words)
        // (written after `sending` is set: waited for, the test read an empty log now and then)
        fun line() = File(home, "links").listFiles().orEmpty().singleOrNull()?.readLines()?.firstOrNull { "say call" in it }
        until("its line") { line() != null }
        val said = line()!!.split(Regex("\\s+"))[1].toDouble()
        assertTrue(said > 5.0, "$said s")
    }

    /** What did not arrive waits for its partner; a listening that ends says so of it. */
    @Test
    fun aPartnerGone() {
        SettingsStore.update { it.copy(linkWay = LinkModel.RADIO, linkPauseS = 2) }
        val p = Partner("Ivan")
        user { LinkModel.call("ivan") }
        until("listening") { RxModel.listening }
        until("calling") { mic.give(ByteArray(2 * TICK)); LinkModel.view.state == "calling" }
        talk(p, "the call") { p.view.state == "ringing" }
        p.rx.linkAnswer()
        talk(p, "the link") { LinkModel.linked && p.view.state == "linked" && LinkModel.open != null }
        val away = Partner("nobody")                       // (Ivan's radio is off)
        user { LinkModel.sendText("Агов") }
        talk(away, "lost", 240.0) { LinkModel.view.state == "idle" }
        until("said") { lines().last().kind == "note" }
        // (nobody answered six times: not sent, and it goes again only when its user says so; the author, 2026-12-30)
        assertEquals("failed" to "Ivan", mine().single().state to LinkModel.talk!!.name)
        assertTrue(mine().single().air >= 0)
        user { LinkModel.again(mine().single()) }
        assertEquals("waiting" to -1, mine().single().let { it.state to it.id })
        // (the listening's station is gone with what it kept: it goes from its line at the next link)
        stopListening()
        assertEquals("waiting", mine().single().state)
        assertTrue(!LinkModel.active && !LinkModel.sending)
        p.rx.close()
        away.rx.close()
    }

    private companion object {
        const val TICK = 4800
        fun short(b: ByteArray, i: Int): Short = ((b[i].toInt() and 255) or (b[i + 1].toInt() shl 8)).toShort()
    }
}
