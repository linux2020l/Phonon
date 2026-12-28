package org.phonon.app

import kotlinx.serialization.KSerializer
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

/**
 * The contract between the core's JSON and the Kotlin classes of CoreTypes.kt (DECISIONS
 * I2 step 3). The app reads the JSON leniently (a new field is skipped); this test reads it
 * strictly, from the real core, and fails when the two sides differ:
 *  - a key the core sends that no Kotlin field has (renamed or added in Rust only);
 *  - a Kotlin field the core never sent in any of the cases below (renamed or removed in
 *    Rust, or a typo here).
 * The second check collects keys over several real receptions, because FileInfo sends
 * only the fields of its state (arriving, locked, complete).
 */
class CoreContractTest {
    private val tx = CoreTransmitter()
    private val strict = Json { ignoreUnknownKeys = false }
    /** Every field written, nulls too: the full set of names the Kotlin class knows. */
    private val full = Json { encodeDefaults = true; explicitNulls = true }
    private lateinit var home: java.io.File

    @BeforeTest
    fun tempHome() {
        // a temporary key folder (never the user's ~/.phonon)
        home = kotlin.io.path.createTempDirectory("phonon-contract").toFile()
        Core.str("set_home", home.path)
    }

    @AfterTest
    fun clean() {
        home.deleteRecursively()
    }

    /** Decodes [json] strictly (an unknown key fails) and adds its keys to [seen]. */
    private fun <T> strictly(ser: KSerializer<T>, json: String, seen: MutableSet<String>): T {
        seen += Json.parseToJsonElement(json).jsonObject.keys
        return strict.decodeFromString(ser, json)
    }

    /** Every Kotlin field of [ser] was sent by the core at least once (but [never]: states
     *  this test cannot reach, named with the reason). */
    private fun <T> allSent(ser: KSerializer<T>, sample: T, seen: Set<String>, never: Set<String> = emptySet()) {
        val names = (full.encodeToJsonElement(ser, sample) as JsonObject).keys
        assertEquals(emptySet(), names - seen - never, "${ser.descriptor.serialName}: fields the core never sent")
    }

    /** A text message built and received through a fresh receiver: its statuses, its file
     *  info (once per passphrase) and its parts, as the core's JSON. */
    private class Reception(val status: List<String>, val files: List<String>, val parts: String, val points: String,
                            val events: List<Pair<String, String>>, val unsaved: String)

    private fun receive(sign: Boolean, sealWith: String, passphrases: List<String>): Reception {
        tx.encodeFile("CQ de N0CALL".toByteArray(), "message.txt", true, "air-16qam")
        tx.build(BuildOptions("air-16qam", passphrase = sealWith, sign = sign))
        val stereo = tx.signalPcm16("both", 0.8, false)
        val mono = ByteArray(stereo.size / 2)
        for (i in 0 until stereo.size / 4) { mono[2 * i] = stereo[4 * i]; mono[2 * i + 1] = stereo[4 * i + 1] }
        val statuses = mutableListOf<String>()
        val events = java.util.Collections.synchronizedList(mutableListOf<Pair<String, String>>())
        val rx = CoreReceiver(object : RxListener { override fun onEvent(kind: String, json: String) { events += kind to json } })
        val dir = java.io.File(home, "received")
        try {
            val step = 9600                                    // 100 ms of 16-bit mono at 48 kHz
            var i = 0
            while (i < mono.size) {
                rx.feedPcm16(mono.copyOfRange(i, minOf(mono.size, i + step))); i += step
                statuses += Core.rxCallStr(rx.handle, "status_json", "[-20.0]")
            }
            repeat(20) { rx.feedPcm16(ByteArray(step)) }       // 2 s of quiet: the end
            rx.flush()
            statuses += Core.rxCallStr(rx.handle, "status_json", "[-20.0]")
            // first into a "folder" that is a file: not saved, said why; then where it can be
            val noFolder = java.io.File(home, "not a folder").apply { writeText("x") }
            val unsaved = Core.rxCallStr(rx.handle, "file_info", Core.json(arrayOf(noFolder.path, passphrases[0])))
            val files = passphrases.map { pw ->
                Core.rxCallStr(rx.handle, "file_info", Core.json(arrayOf(dir.path, pw))) }
            return Reception(statuses, files, Core.rxCallStr(rx.handle, "parts", "[]"),
                Core.rxCallStr(rx.handle, "constellation", "[]"), events.toList(), unsaved)
        } finally {
            rx.close()
        }
    }

    /** One answer of the transmitter: strictly into [ser], and every Kotlin field sent. */
    private fun <T> txAnswer(ser: KSerializer<T>, json: String, sample: T, never: Set<String> = emptySet()): T {
        val seen = mutableSetOf<String>()
        val v = strictly(ser, json, seen)
        allSent(ser, sample, seen, never)
        return v
    }

    @Test
    fun transmitterAnswersMatchTheKotlinClasses() {
        // a file: every field of ContentSet ([autoGrid] is the app's own, not serialized)
        val file = txAnswer(ContentSet.serializer(),
            tx.strWith("encode_file", arrayOf("CQ de N0CALL".toByteArray()), "message.txt", true, "air-16qam"), ContentSet(),
            never = setOf("bilevel_bytes"))      // (an AV1 picture of a document: blackAndWhiteSentAndShown)
        assertTrue(file.bytes > 0, file.toString())
        // a picture's parts: [label, bytes] pairs (a file has none)
        val card = java.io.File("../../samples/test_card.png").readBytes()     // (the tests run in apps/shared)
        val pic = Pictures.encodePicture(tx, card, "tiles", 2, 2, 640, 480, 60, false, "air-16qam")
        assertTrue(pic.partSizes().size == 4 && pic.partSizes().all { it > 0 }, pic.toString())
        val built = txAnswer(BuildReport.serializer(),
            tx.str("build", "air-16qam", "auto", 0, -1.0, false, "", false, 0.0), BuildReport())
        assertTrue(built.airtime > 0 && built.rowList().isNotEmpty() && built.blockList().isNotEmpty(), built.toString())
        val more = txAnswer(MoreReport.serializer(), tx.str("build_more", 1), MoreReport())
        assertTrue(more.airtime > 0 && more.blockList().isNotEmpty(), more.toString())
        val open = txAnswer(SignalInfo.serializer(), tx.str("signal_open", "both", 0.8, false), SignalInfo())
        assertTrue(open.frames > 0, open.toString())
        val wav = java.io.File(home, "signal.wav")
        val saved = txAnswer(SavedSignal.serializer(), tx.str("signal_save", wav.path, "left", 0.8, false), SavedSignal())
        assertEquals(wav.length(), saved.bytes)
        // pictures: the plan (with its layout) and the size presets
        val plan = txAnswer(PicturePlan.serializer(), Core.str("picture_plan", 1920, 1080, "hybrid", 0, 0, 1280, 720), PicturePlan())
        allSent(LayoutInfo.serializer(), LayoutInfo(),
            Json.parseToJsonElement(Core.str("picture_plan", 1920, 1080, "hybrid", 0, 0, 1280, 720)).jsonObject["layout"]!!
                .jsonObject.keys)
        assertEquals(listOf(1280, 720), plan.sent)
        val presets = txAnswer(SizePresets.serializer(), Core.str("size_presets"), SizePresets())
        assertTrue(presets.sizes.any { it.name == presets.default }, presets.toString())
        txAnswer(SizePreset.serializer(), Json.parseToJsonElement(Core.str("size_presets")).jsonObject["sizes"]!!
            .let { (it as kotlinx.serialization.json.JsonArray)[0].toString() }, SizePreset())
        // NeuralPreview: only with the networks' model files (NeuralTest, when present)
    }

    @Test
    fun modemAndProbeAnswersMatchTheKotlinClasses() {
        // the lists: [id, label] pairs; SSTV [id, label, family]
        for ((call, n) in listOf("modem_choices" to 2, "sstv_choices" to 3)) {
            val list = strict.decodeFromString<List<List<String>>>(Core.str(call))
            assertTrue(list.size > 10 && list.all { it.size == n }, "$call: $list")
        }
        // the probe played straight into the analysis (left channel, 0.5 s of quiet around it)
        val st = Core.bytes("probe_pcm16", "both", 1.0)
        val n = st.size / 4
        val pad = 24000
        val mono = ByteArray((n + 2 * pad) * 2)
        for (i in 0 until n) { mono[2 * (pad + i)] = st[4 * i]; mono[2 * (pad + i) + 1] = st[4 * i + 1] }
        val json = Core.strWith("probe_analyze", arrayOf(mono))
        val view = txAnswer(ProbeView.serializer(), json, ProbeView())
        assertTrue(view.modems.isNotEmpty() && view.bands.isNotEmpty() && view.response.all { it.size == 2 }, view.toString())
        val o = Json.parseToJsonElement(json).jsonObject
        allSent(ProbeBand.serializer(), ProbeBand(), (o["bands"] as kotlinx.serialization.json.JsonArray)[0].jsonObject.keys)
        allSent(ModemMargin.serializer(), ModemMargin(), (o["modems"] as kotlinx.serialization.json.JsonArray)[0].jsonObject.keys)
        view.bands.forEach { strict.encodeToString(ProbeBand.serializer(), it) }
    }

    @Test
    fun keyAnswersMatchTheKotlinClasses() {
        assertEquals("{}", Core.str("key_info"))                 // no key yet: CoreKeys.mine() = null
        val made = txAnswer(KeyInfo.serializer(), Core.str("make_key", "N0KEY"), KeyInfo())
        assertEquals(made, txAnswer(KeyInfo.serializer(), Core.str("key_info"), KeyInfo()))
        assertEquals("N0KEY", Core.str("trust_key", made.line))
        assertEquals(KeyProblem(), txAnswer(KeyProblem.serializer(), Core.str("key_problem"), KeyProblem()))
        val list = Json.parseToJsonElement(Core.str("trusted_keys")) as kotlinx.serialization.json.JsonArray
        assertEquals(1, list.size)
        assertEquals(made, txAnswer(KeyInfo.serializer(), list[0].toString(), KeyInfo()))
    }

    @Test
    fun receiverAnswersMatchTheKotlinClasses() {
        Core.str("make_key", "N0CALL")
        val signed = receive(sign = true, sealWith = "", passphrases = listOf(""))
        val sealed = receive(sign = false, sealWith = "secret", passphrases = listOf("", "wrong"))

        // the lamps: every status while receiving and after
        val statusKeys = mutableSetOf<String>()
        val last = (signed.status + sealed.status).map { strictly(RxStatusView.serializer(), it, statusKeys) }.last()
        assertEquals("ok", last.data, last.toString())
        allSent(RxStatusView.serializer(), RxStatusView(), statusKeys, never = setOf("labels"))   // labels: SSTV only

        // the last block's points
        val points = txAnswer(ConstellationView.serializer(), signed.points, ConstellationView())
        assertTrue(points.modem == "air-16qam" && points.bpc == 4 && points.points.size in 2..4096, points.toString())
        assertEquals(points.points.size / 2, points.trustBytes().size, "a trust for every point")

        // the file card: complete + signed, locked, wrong passphrase
        val fileKeys = mutableSetOf<String>()
        val sigKeys = mutableSetOf<String>()
        val unsaved = strictly(FileInfo.serializer(), signed.unsaved, fileKeys)
        assertTrue(unsaved.saved == "" && !unsaved.saveError.isNullOrEmpty(), unsaved.toString())
        val done = strictly(FileInfo.serializer(), signed.files[0], fileKeys)
        assertTrue(java.io.File(done.saved!!).isFile && done.saveError == null, done.toString())
        assertTrue(done.complete == true && done.text == true && done.message == "CQ de N0CALL", done.toString())
        val sig = assertNotNull(done.signature, "no signature: $done")
        strictly(SignatureInfo.serializer(),
            Json.parseToJsonElement(signed.files[0]).jsonObject["signature"].toString(), sigKeys)
        assertEquals("N0CALL", sig.callsign)
        val locked = strictly(FileInfo.serializer(), sealed.files[0], fileKeys)
        assertTrue(locked.locked == true && locked.wrong == false, locked.toString())
        val wrong = strictly(FileInfo.serializer(), sealed.files[1], fileKeys)
        assertTrue(wrong.locked == true && wrong.wrong == true, wrong.toString())
        // "bad" (a file that arrived whole but does not open) and "parts" / "n" while still
        // arriving: "parts" / "n" come with locked too; "bad" needs a damaged file
        allSent(FileInfo.serializer(), FileInfo(), fileKeys, never = setOf("bad"))
        allSent(SignatureInfo.serializer(), SignatureInfo(), sigKeys)

        // the events: each kind strictly into its class, every field sent
        val events = signed.events + sealed.events
        val byKind = events.groupBy({ it.first }, { it.second })
        val serializers: Map<String, Pair<KSerializer<*>, Any>> = mapOf(
            "preamble" to (RxEvent.Preamble.serializer() to RxEvent.Preamble()),
            "layout" to (RxEvent.Layout.serializer() to RxEvent.Layout()),
            "packet" to (RxEvent.Packet.serializer() to RxEvent.Packet()),
            "object" to (RxEvent.ObjectDone.serializer() to RxEvent.ObjectDone()),
            "done" to (RxEvent.Done.serializer() to RxEvent.Done()))
        for ((kind, pair) in serializers) {
            val list = assertNotNull(byKind[kind], "no \"$kind\" event: ${byKind.keys}")
            @Suppress("UNCHECKED_CAST") val ser = pair.first as KSerializer<Any>
            val seen = mutableSetOf<String>()
            list.forEach { strictly(ser, it, seen) }
            allSent(ser, pair.second, seen)
        }
        // every kind the app does not know is a failure here (RxEvent.Unknown in the app)
        val unknown = byKind.keys.filter { RxEvent.parse(it, byKind[it]!!.first()) is RxEvent.Unknown }
        assertEquals(emptyList(), unknown, "event kinds the app does not know")
        val end = RxEvent.parse("done", byKind["done"]!!.first()) as RxEvent.Done
        assertTrue(end.ok, end.toString())

        // what arrived: a file's layout and its objects
        val partsKeys = mutableSetOf<String>()
        val layoutKeys = mutableSetOf<String>()
        val parts = strictly(Parts.serializer(), signed.parts, partsKeys)
        assertTrue(parts.file && parts.objects.isNotEmpty(), parts.toString())
        val layout = assertNotNull(parts.layout)
        strictly(LayoutInfo.serializer(), Json.parseToJsonElement(signed.parts).jsonObject["layout"].toString(), layoutKeys)
        assertEquals(3, layout.mode)                            // a file
        allSent(Parts.serializer(), Parts(), partsKeys)
        allSent(LayoutInfo.serializer(), LayoutInfo(), layoutKeys)
        assertTrue(parts.objectBytes().values.all { it.isNotEmpty() })
    }

    /** The two-way link: a call sent by one station and heard by another. */
    @Test
    fun theLinksAnswersMatchTheKotlinClasses() {
        fun station(name: String, events: MutableList<Pair<String, String>>) =
            CoreReceiver(object : RxListener { override fun onEvent(kind: String, json: String) { events += kind to json } })
                .also { it.linkOpen(name, 1.0, 0.0, false, false) }
        val (ea, eb) = mutableListOf<Pair<String, String>>() to mutableListOf<Pair<String, String>>()
        val (a, b) = station("Оля", ea) to station("Ivan", eb)
        val (viewKeys, itemKeys) = mutableSetOf<String>() to mutableSetOf<String>()
        try {
            a.linkText("Привіт")
            val view = Core.rxCallStr(a.handle, "link_view", "[]")
            strictly(LinkView.serializer(), view, viewKeys)
            val item = (Json.parseToJsonElement(view).jsonObject["items"] as kotlinx.serialization.json.JsonArray).single().toString()
            assertEquals("Привіт", strictly(LinkItem.serializer(), item, itemKeys).label)
            allSent(LinkView.serializer(), LinkView(), viewKeys)
            allSent(LinkItem.serializer(), LinkItem(), itemKeys)
            a.linkCall("ivan", org.phonon.ui.LinkModel.AIR)
            val second = ByteArray(96_000)
            a.feedPcm16(second)
            b.feedPcm16(second)
            assertEquals(false, (ea.single { it.first == "link_send" }.let { RxEvent.parse(it.first, it.second) } as RxEvent.LinkSend).data)
            assertTrue(a.linkTake(tx, "both", 0.8).seconds in 1.0..3.0)
            while (true) {
                val s = tx.signalRead(4800)
                if (s.isEmpty()) break
                b.feedPcm16(ByteArray(s.size / 2) { i -> s[i / 2 * 4 + i % 2] })
            }
            assertEquals("calling", a.linkSent(0.0).state)
            repeat(20) { b.feedPcm16(ByteArray(9600)) }
            b.flush()
        } finally { a.close(); b.close() }
        val byKind = (ea + eb).groupBy({ it.first }, { it.second })
        for ((kind, pair) in mapOf<String, Pair<KSerializer<*>, Any>>("link" to (RxEvent.Link.serializer() to RxEvent.Link()),
                "link_send" to (RxEvent.LinkSend.serializer() to RxEvent.LinkSend()), "link_state" to (LinkView.serializer() to LinkView()),
                "link_news" to (RxEvent.LinkNews.serializer() to RxEvent.LinkNews()), "link_log" to (RxEvent.LinkLog.serializer() to RxEvent.LinkLog()))) {
            @Suppress("UNCHECKED_CAST") val ser = pair.first as KSerializer<Any>
            val seen = mutableSetOf<String>()
            assertNotNull(byKind[kind], "no \"$kind\" event: ${byKind.keys}").forEach { strictly(ser, it, seen) }
            allSent(ser, pair.second, seen)
        }
        assertEquals("ringing" to "Оля", (RxEvent.parse("link_news", byKind["link_news"]!!.single()) as RxEvent.LinkNews).let { it.what to it.name })
    }

    /** The last build's signal through a fresh receiver (100 ms pieces, 2 s of quiet after);
     *  [use] looks at the receiver before it is closed. */
    private fun <T> heard(use: (CoreReceiver) -> T): T {
        val stereo = tx.signalPcm16("both", 0.8, false)
        val mono = ByteArray(stereo.size / 2)
        for (i in 0 until stereo.size / 4) { mono[2 * i] = stereo[4 * i]; mono[2 * i + 1] = stereo[4 * i + 1] }
        val rx = CoreReceiver(object : RxListener { override fun onEvent(kind: String, json: String) {} })
        try {
            val step = 9600
            var i = 0
            while (i < mono.size) { rx.feedPcm16(mono.copyOfRange(i, minOf(mono.size, i + step))); i += step }
            repeat(20) { rx.feedPcm16(ByteArray(step)) }
            rx.flush()
            return use(rx)
        } finally {
            rx.close()
        }
    }

    /** AV1 (codec 3, DECISIONS E9) through the app's own path: the picture mode "av1-4"
     *  encoded by the core, sent, received and shown (layout 4 by av1_png); sealed, it goes
     *  as an .avif file that the core decodes for the screen. */
    @Test
    fun av1PictureSentAndShown() {
        val card = java.io.File("../../samples/test_card.png").readBytes()
        val set = Pictures.encodePicture(tx, card, "av1-4", 1, 1, 320, 240, 50, false, "air-16qam")
        assertEquals(listOf(320, 240), set.sent)
        assertTrue(!set.preview.isNullOrEmpty() && set.partSizes().size == 1, set.toString())
        tx.build(BuildOptions("air-16qam"))
        val shown = heard { rx ->
            assertEquals(Pictures.LAYOUT_STREAM, rx.parts().layout?.mode)
            rx.picturePixels(full = true)
        }
        assertNotNull(shown)
        assertEquals(320 to 240, shown.width to shown.height)
        // sealed: one .avif file, opened with the passphrase, shown through the core
        tx.build(BuildOptions("air-16qam", passphrase = "pw"))
        val sealed = heard { rx ->
            Core.rxCallStr(rx.handle, "file_info", Core.json(arrayOf(java.io.File(home, "received").path, "pw")))
            rx.picturePixels(full = true)
        }
        assertNotNull(sealed)
        assertEquals(320 to 240, sealed.width to sealed.height)
    }

    /** Black and white (codec 4, DECISIONS E12) through the app's own path: "bw-8" encoded,
     *  sent, received and shown exactly as its preview; sealed, as a .jb2 file. And the
     *  AV1 encoding of a page of print says how small black and white would be; the
     *  colourful test card's does not. */
    @Test
    fun blackAndWhiteSentAndShown() {
        val page = java.awt.image.BufferedImage(640, 480, java.awt.image.BufferedImage.TYPE_INT_RGB)
        page.createGraphics().run {
            color = java.awt.Color(225, 222, 214); fillRect(0, 0, 640, 480)
            color = java.awt.Color(40, 40, 45)
            for (y in 30 until 460 step 22) for (x in 30 until 600 step 11) if ((x * 7 + y * 3) % 5 != 0) { drawLine(x, y, x + 5, y + 9); drawLine(x + 5, y, x + 1, y + 9); fillRect(x, y + 4, 7, 2) }
            dispose()
        }
        val png = java.io.ByteArrayOutputStream().also { javax.imageio.ImageIO.write(page, "png", it) }.toByteArray()
        val av1 = Pictures.encodePicture(tx, png, "av1-4", 1, 1, 640, 480, 50, false, "air-16qam")
        val set = Pictures.encodePicture(tx, png, "bw-8", 1, 1, 640, 480, 50, false, "air-16qam")
        assertEquals(set.bytes, av1.bilevelBytes)
        val want = assertNotNull(PlatformImages.decode(set.previewPng(), 1))
        fun check(p: Pixels?) { assertNotNull(p); assertEquals(640 to 480, p.width to p.height); assertTrue(Pictures.rgbBytes(want).contentEquals(Pictures.rgbBytes(p))) }
        tx.build(BuildOptions("air-16qam"))
        check(heard { rx -> assertEquals(Pictures.LAYOUT_STREAM, rx.parts().layout?.mode); rx.picturePixels(full = true) })
        tx.build(BuildOptions("air-16qam", passphrase = "pw"))
        check(heard { rx ->
            Core.rxCallStr(rx.handle, "file_info", Core.json(arrayOf(java.io.File(home, "received").path, "pw")))
            rx.picturePixels(full = true)
        })
        val card = java.io.File("../../samples/test_card.png").readBytes()
        assertEquals(null, Pictures.encodePicture(tx, card, "av1-4", 1, 1, 320, 240, 50, false, "air-16qam").bilevelBytes)
    }

    /** "AV1, preview + 4 strips" (layout 5, DESIGN E51): two parts (preview, picture),
     *  received and shown by the same path as layout 4. */
    @Test
    fun av1PictureWithPreviewSentAndShown() {
        val card = java.io.File("../../samples/test_card.png").readBytes()
        val set = Pictures.encodePicture(tx, card, "av1-4p", 1, 1, 320, 240, 50, false, "air-16qam")
        assertEquals(2, set.partSizes().size, set.toString())
        tx.build(BuildOptions("air-16qam"))
        val shown = heard { rx ->
            assertEquals(Pictures.LAYOUT_STREAM_PREVIEW, rx.parts().layout?.mode)
            rx.picturePixels(full = true)
        }
        assertNotNull(shown)
        assertEquals(320 to 240, shown.width to shown.height)
        assertEquals(4, Pictures.streamStrips("av1-4p", 240))
        assertTrue(Pictures.av1Preview("av1-4p") && !Pictures.av1Preview("av1-4"))
    }

    /** The transmit screen's separate choices (2026-12-15) make any strips count with a
     *  preview: "av1-1p" (preview + the whole picture) and "av1-8p" go through too. */
    @Test
    fun av1PreviewWithOtherStripCounts() {
        val card = java.io.File("../../samples/test_card.png").readBytes()
        for (mode in listOf("av1-1p", "av1-8p")) {
            val set = Pictures.encodePicture(tx, card, mode, 1, 1, 320, 240, 50, false, "air-16qam")
            assertEquals(2, set.partSizes().size, "$mode: $set")
            tx.build(BuildOptions("air-16qam"))
            val shown = heard { rx ->
                assertEquals(Pictures.LAYOUT_STREAM_PREVIEW, rx.parts().layout?.mode, mode)
                rx.picturePixels(full = true)
            }
            assertNotNull(shown, mode)
            assertEquals(320 to 240, shown.width to shown.height, mode)
        }
    }
}
