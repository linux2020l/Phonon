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
    private class Reception(val status: List<String>, val files: List<String>, val parts: String)

    private fun receive(sign: Boolean, sealWith: String, passphrases: List<String>): Reception {
        Core.strWith("encode_file", arrayOf("CQ de N0CALL".toByteArray()), "message.txt", true, "air-16qam")
        Core.str("build", "air-16qam", "auto", 32, 0, -1.0, false, sealWith, sign, 0.0)
        val stereo = Core.bytes("signal_pcm16", "both", 0.8, false)
        val mono = ByteArray(stereo.size / 2)
        for (i in 0 until stereo.size / 4) { mono[2 * i] = stereo[4 * i]; mono[2 * i + 1] = stereo[4 * i + 1] }
        val statuses = mutableListOf<String>()
        val rx = CoreReceiver(object : RxListener { override fun onEvent(kind: String, json: String) {} })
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
            val files = passphrases.map { pw ->
                Core.rxCallStr(rx.handle, "file_info", Core.json(arrayOf(dir.path, pw))) }
            return Reception(statuses, files, Core.rxCallStr(rx.handle, "parts", "[]"))
        } finally {
            rx.close()
        }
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

        // the file card: complete + signed, locked, wrong passphrase
        val fileKeys = mutableSetOf<String>()
        val sigKeys = mutableSetOf<String>()
        val done = strictly(FileInfo.serializer(), signed.files[0], fileKeys)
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
}
