package org.phonon.app

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/*
 * The core's answers as Kotlin classes (DECISIONS I2 step 3). Each class mirrors a serde
 * struct of core/phonon-api (named in its comment): same fields, same JSON names. The
 * core sends JSON through JNI; [CoreJson] turns it into these classes, so the app reads
 * `status.snrDb`, not `json["snr_db"]` (a typo there was a silent null; here it does not
 * compile).
 *
 * Every field has a default: the UI tests build a status or a file card by hand with only
 * the fields they need. What keeps these classes and the Rust structs in step is
 * CoreContractTest (desktopTest): it asks the real core and checks that the JSON keys and
 * the fields here are the same set, so a field renamed or added on one side only fails
 * there, not in the user's app.
 */

/** How the app reads the core's JSON: a field the core added but this app does not know
 *  yet is skipped (the contract test is where that is caught, not the user's screen). */
val CoreJson = Json { ignoreUnknownKeys = true }

/** The lamps, the SNR bar and the progress line (phonon-api receiver.rs RxStatusView).
 *  Lamp states: "off", "ok", "warn", "bad". */
@Serializable
data class RxStatusView(
    /** SSTV: the lamps' own names (input, sync, VIS, mode, lines, picture); null: Phonon's */
    val labels: List<String>? = null,
    val input: String = "off",
    val pilot: String = "off",
    val preamble: String = "off",
    val header: String = "off",
    val data: String = "off",
    val picture: String = "off",
    /** what the last lamp is named by: picture, file, text, voice, encrypted */
    val content: String = "picture",
    /** the lamps shown pale (an ended transmission's result, 5 ... 20 s after its end) */
    val pale: List<String> = emptyList(),
    /** no pilot in this transmission: the pilot lamp shrinks into input */
    @SerialName("pilot_merged") val pilotMerged: Boolean = false,
    @SerialName("snr_db") val snrDb: Double? = null,
    /** what the transmission's modem needs (the mark on the SNR bar) */
    @SerialName("need_db") val needDb: Double? = null,
    val modem: String = "",
    val text: String = "",
    val progress: String = "",
    /** how much of the last lamp's content arrived, 0..1 (its lamp fills while "warn") */
    @SerialName("picture_share") val pictureShare: Double = 0.0,
    /** an M-FSK block's start seen early, nothing decoded yet (the core's DESIGN E72): its
     *  modem and the seconds until its block ends; null: no hint */
    @SerialName("hint_modem") val hintModem: String? = null,
    @SerialName("hint_in_s") val hintInS: Double? = null,
    /** an M-FSK transmission: its last block heard (1-based) of how many, the seconds left
     *  until its last block ends; null: not M-FSK, or nothing being received. Only the number
     *  set: how many is not known yet (a short transmission never tells it) */
    @SerialName("block_no") val blockNo: Int? = null,
    @SerialName("blocks_total") val blocksTotal: Int? = null,
    @SerialName("left_s") val leftS: Double? = null,
) {
    /** A lamp's state by its name (input ... picture). */
    fun lamp(name: String): String = when (name) {
        "input" -> input; "pilot" -> pilot; "preamble" -> preamble
        "header" -> header; "data" -> data; "picture" -> picture
        else -> "off"
    }
}

/** A signature's check against the trusted keys (phonon-api station.rs SignatureInfo). */
@Serializable
data class SignatureInfo(
    /** "trusted", "unknown", "changed", ... */
    val status: String = "",
    val text: String = "",
    val callsign: String = "",
    val time: String = "",
    /** "CALLSIGN key": what Trust adds to the trusted keys */
    val line: String = "",
)

/**
 * What is known of a received file (phonon-api receiver.rs FileInfo). Every field null:
 * not a file ([isEmpty]). The fields present say how far it is: arriving (name, size,
 * text, parts of n), locked (a passphrase needed, or wrong), bad, or complete (opened and
 * saved into the received folder: [saved]).
 */
@Serializable
data class FileInfo(
    val complete: Boolean? = null,
    val locked: Boolean? = null,
    val wrong: Boolean? = null,
    val bad: String? = null,
    val name: String? = null,
    val size: Int? = null,
    val text: Boolean? = null,
    val voice: Boolean? = null,
    val image: Boolean? = null,
    val sealed: Boolean? = null,
    /** complete and signed: the check (null: not signed, or not complete yet) */
    val signature: SignatureInfo? = null,
    /** a text message's text (its first 256 kB): complete, or (complete false) the text so far, unchecked */
    val message: String? = null,
    /** complete: [message] is only the start, all of it is in the saved file */
    @SerialName("message_cut") val messageCut: Boolean? = null,
    @SerialName("crc_ok") val crcOk: Boolean? = null,
    /** complete: where it was saved ("": not saved) */
    val saved: String? = null,
    /** complete, but it could not be saved: why (each later look tries again) */
    @SerialName("save_error") val saveError: String? = null,
    /** parts received of [n] */
    val parts: Int? = null,
    val n: Int? = null,
) {
    fun isEmpty(): Boolean = this == FileInfo()
}

/** A picture's layout: its tiles' boxes and labels, the preview's size (phonon-api
 *  pictures.rs LayoutInfo). */
@Serializable
data class LayoutInfo(
    /** phonon-core picture.rs: 0 raw, 1 image (tiles), 2 preview + tiles, 3 file */
    val mode: Int = 0,
    val width: Int = 0,
    val height: Int = 0,
    val cols: Int = 0,
    val rows: Int = 0,
    /** the object number of the first tile (hybrid: 1, after the preview) */
    @SerialName("first_tile") val firstTile: Int = 0,
    @SerialName("n_objects") val nObjects: Int = 0,
    /** per tile: [x0, y0, x1, y1] */
    val boxes: List<List<Int>> = emptyList(),
    /** the preview's [width, height] */
    val preview: List<Int> = emptyList(),
    val labels: List<String> = emptyList(),
)

/**
 * What arrived so far, for the picture composer (phonon-api receiver.rs Parts). The
 * objects' bytes come as base64 (JSON has no bytes): [objectBytes] / [partialBytes] decode
 * them.
 */
@Serializable
data class Parts(
    val layout: LayoutInfo? = null,
    /** object number -> its WebP, base64 */
    val objects: Map<Int, String> = emptyMap(),
    /** object number -> [the first bytes as base64, the full length] (a part cut off) */
    val partial: Map<Int, List<kotlinx.serialization.json.JsonPrimitive>> = emptyMap(),
    /** the content is a file */
    val file: Boolean = false,
    /** that file is a picture (sent sealed or signed) */
    @SerialName("file_image") val fileImage: Boolean = false,
) {
    @OptIn(kotlin.io.encoding.ExperimentalEncodingApi::class)
    fun objectBytes(): Map<Int, ByteArray> = objects.mapValues { kotlin.io.encoding.Base64.decode(it.value) }

    /** object number -> (its first bytes, its full length) */
    @OptIn(kotlin.io.encoding.ExperimentalEncodingApi::class)
    fun partialBytes(): Map<Int, Pair<ByteArray, Int>> = partial.mapValues { (_, p) ->
        kotlin.io.encoding.Base64.decode(p[0].content) to p[1].content.toInt()
    }
}

// --- the transmitter (phonon-api transmitter.rs, pictures.rs) --------------------------------

/**
 * What setting the content gave (phonon-api transmitter.rs ContentSet): its size on air,
 * its parts, and for the analog, neural and SSTV pictures what is sent and a preview.
 * [autoGrid] is the app's own (Pictures.encodePicture grew the grid so every part fits):
 * not from the core, not in the JSON.
 */
@Serializable
data class ContentSet(
    /** the picture's own size [width, height] (encode_file: [0, 0]; the app adds it for a picture) */
    val orig: List<Int>? = null,
    /** the size sent [width, height] (a file: [0, 0]) */
    val sent: List<Int>? = null,
    /** bytes on air (0: an analog / neural / SSTV picture) */
    val bytes: Long = 0,
    /** the parts: [label, bytes] each (JSON pairs; [partSizes] reads them) */
    val parts: List<List<kotlinx.serialization.json.JsonPrimitive>> = emptyList(),
    /** one line about it */
    @SerialName("size_text") val sizeText: String? = null,
    /** PNG of what a receiver sees with no noise, base64 ("" for a file) */
    val preview: String? = null,
    /** an AV1 picture that looks like a document: its bytes in black and white (codec 4), at
     *  least 1.5 times fewer; else null */
    @SerialName("bilevel_bytes") val bilevelBytes: Long? = null,
    @kotlinx.serialization.Transient val autoGrid: Pair<Int, Int>? = null,
) {
    /** The parts' sizes in bytes. */
    fun partSizes(): List<Long> = parts.map { it[1].content.toLong() }

    @OptIn(kotlin.io.encoding.ExperimentalEncodingApi::class)
    fun previewPng(): ByteArray = preview?.takeIf { it.isNotEmpty() }?.let { kotlin.io.encoding.Base64.decode(it) } ?: ByteArray(0)
}

/** The neural picture's preview made later (phonon-api transmitter.rs NeuralPreview). */
@Serializable
data class NeuralPreview(
    /** PNG, base64 */
    val preview: String = "",
    val seconds: Double = 0.0,
) {
    @OptIn(kotlin.io.encoding.ExperimentalEncodingApi::class)
    fun png(): ByteArray = kotlin.io.encoding.Base64.decode(preview)
}

/** The transmission planned (phonon-api transmitter.rs BuildReport). */
@Serializable
data class BuildReport(
    /** seconds on air */
    val airtime: Double = 0.0,
    /** the lines the transmit screen shows */
    val text: String = "",
    /** per object: [obj, label, K source packets, N packets sent] */
    val rows: List<List<kotlinx.serialization.json.JsonPrimitive>> = emptyList(),
    /** per block: [start s, end s, its packets [[obj, esi], ...]] */
    val blocks: List<List<kotlinx.serialization.json.JsonElement>> = emptyList(),
    /** the interleaving depth used ("auto" resolved); 0 = nothing planned */
    val depth: Int = 0,
) {
    /** One object of the plan: K source packets, N sent. */
    data class Row(val obj: Int, val label: String, val k: Int, val n: Int)

    /** One block on air: when, and which (obj, esi) packets it carries. */
    data class Block(val start: Double, val end: Double, val packets: List<Pair<Int, Int>>)

    fun rowList(): List<Row> = rows.map { Row(it[0].content.toInt(), it[1].content, it[2].content.toInt(), it[3].content.toInt()) }

    fun blockList(): List<Block> = blockList(blocks)

    companion object {
        /** [start s, end s, [[obj, esi], ...]] per block -> [Block]s (BuildReport, MoreReport). */
        fun blockList(blocks: List<List<kotlinx.serialization.json.JsonElement>>): List<Block> = blocks.map { b ->
            fun num(i: Int) = (b[i] as kotlinx.serialization.json.JsonPrimitive).content.toDouble()
            val packets = (b[2] as kotlinx.serialization.json.JsonArray).map { p ->
                val a = p as kotlinx.serialization.json.JsonArray
                (a[0] as kotlinx.serialization.json.JsonPrimitive).content.toInt() to
                    (a[1] as kotlinx.serialization.json.JsonPrimitive).content.toInt()
            }
            Block(num(0), num(1), packets)
        }
    }
}

/** A "Send more" round planned (phonon-api transmitter.rs MoreReport): its airtime, its
 *  line, its blocks as [BuildReport.blocks]. */
@Serializable
data class MoreReport(val airtime: Double = 0.0, val text: String = "",
                      val blocks: List<List<kotlinx.serialization.json.JsonElement>> = emptyList()) {
    fun blockList(): List<BuildReport.Block> = BuildReport.blockList(blocks)
}

/** A signal opened for reading in pieces (phonon-api transmitter.rs SignalInfo). */
@Serializable
data class SignalInfo(val frames: Long = 0, val seconds: Double = 0.0)

/** A signal written to a WAV file (phonon-api transmitter.rs SavedSignal). */
@Serializable
data class SavedSignal(val bytes: Long = 0, val seconds: Double = 0.0)

/** The sent size and the layout of a picture (phonon-api pictures.rs PicturePlan). */
@Serializable
data class PicturePlan(
    /** [width, height] after the size limit */
    val sent: List<Int> = emptyList(),
    val layout: LayoutInfo = LayoutInfo(),
    @SerialName("preview_quality") val previewQuality: Int = 0,
)

/** One size limit to offer (phonon-api pictures.rs SizePreset). */
@Serializable
data class SizePreset(
    val name: String = "",
    /** "2160p (4K)" */
    val label: String = "",
    /** the limit [long side, short side] */
    @SerialName("box") val limit: List<Int> = emptyList(),
)

/** The size limits, smallest first, then "original" (phonon-api pictures.rs SizePresets). */
@Serializable
data class SizePresets(val default: String = "", val sizes: List<SizePreset> = emptyList())

/** What to build (phonon-api transmitter.rs BuildOptions; sent as the call's arguments). */
data class BuildOptions(
    val modem: String,
    /** "auto": the modem's default */
    val fec: String = "auto",
    val depth: Int = 0,
    /** repair packets, % of K; negative: the modem's default */
    val repairPct: Double = -1.0,
    /** FM pre-emphasis compensation (a radio's FM path) */
    val fmComp: Boolean = false,
    /** "": not encrypted */
    val passphrase: String = "",
    /** signed with the station's key */
    val sign: Boolean = false,
    /** a tone before the signal for a radio's VOX, seconds */
    val leadInS: Double = 0.0,
    /** the end sound after an audible M-FSK transmission (the core's tx::end_sound) */
    val endSound: Boolean = true,
)

// --- the station's keys (phonon-api station.rs) ----------------------------------------------

/** A signing key's public half (phonon-api station.rs KeyInfo): mine or a trusted one. */
@Serializable
data class KeyInfo(
    val callsign: String = "",
    val fingerprint: String = "",
    /** "CALLSIGN KEY": what another station pastes to trust it */
    val line: String = "",
)

/** What is wrong with the key files (phonon-api station.rs KeyProblem); nothing: the defaults. */
@Serializable
data class KeyProblem(
    /** the file signing_key is there, but there is no key in it */
    @SerialName("own_key") val ownKey: Boolean = false,
    /** the lines (from 1) of trusted_keys.txt that are not keys; the others count */
    @SerialName("bad_lines") val badLines: List<Int> = emptyList(),
    /** trusted_keys.txt cannot be read: why */
    val error: String = "",
)

// --- the channel test (phonon-api probe.rs) --------------------------------------------------

/** One band of the path: its SNR, the echo's SIR, the two together (phonon-api probe.rs Band). */
@Serializable
data class ProbeBand(
    val name: String = "",
    val lo: Double = 0.0,
    val hi: Double = 0.0,
    val snr: Double = 0.0,
    val sir: Double = 0.0,
    val eff: Double = 0.0,
)

/** A modem's SNR in its band against what it needs (phonon-api probe.rs ModemMargin). */
@Serializable
data class ModemMargin(
    val id: String = "",
    val profile: String = "",
    val need: Double = 0.0,
    val eff: Double = 0.0,
    val margin: Double = 0.0,
)

/** What a recording of the probe says (phonon-api probe.rs ProbeView). */
@Serializable
data class ProbeView(
    @SerialName("clock_ppm") val clockPpm: Double = 0.0,
    @SerialName("freq_offset_hz") val freqOffsetHz: Double = 0.0,
    @SerialName("peak_dbfs") val peakDbfs: Double = 0.0,
    val clipped: Int = 0,
    @SerialName("noise_dbfs_3k") val noiseDbfs3k: Double = 0.0,
    val bands: List<ProbeBand> = emptyList(),
    @SerialName("extra_bands") val extraBands: List<ProbeBand> = emptyList(),
    /** the response on ~240 log-spaced points: [Hz, dB] each */
    val response: List<List<Double>> = emptyList(),
    val warnings: List<String> = emptyList(),
    val modems: List<ModemMargin> = emptyList(),
)

/** The last block's points (phonon-api receiver.rs ConstellationView). */
@Serializable
data class ConstellationView(
    val modem: String = "",
    /** bits per point; 0 = no points (none yet, or FSK, analog, SSTV) */
    val bpc: Int = 0,
    @SerialName("snr_db") val snrDb: Double? = null,
    /** re, im, re, im ...; 1000 = the outermost ideal point */
    val points: List<Int> = emptyList(),
    /** base64: how much the decoder trusts each point, 0..255 (255: at least the block's middle one) */
    val trust: String = "",
    /** an M-FSK block's symbol map (no points then) */
    val symbols: SymbolMapView? = null,
) {
    fun trustBytes(): ByteArray = kotlin.io.encoding.Base64.decode(trust)
}

/** A decoded M-FSK block's symbols (phonon-api receiver.rs SymbolMapView). */
@Serializable
data class SymbolMapView(
    val tones: Int = 0,
    /** the block's symbols (the map's width); while it arrives [picked] has fewer */
    val symbols: Int = 0,
    /** base64: per symbol its [tones] cells, 0..255 = the noise floor .. 30 dB above it */
    val levels: String = "",
    /** the tone each symbol carried (the decoded block coded again); empty while it arrives */
    val sent: List<Int> = emptyList(),
    /** the strongest tone of each symbol: the receiver's hard decision */
    val picked: List<Int> = emptyList(),
    /** the first symbol of each Costas array (7 symbols each) */
    val arrays: List<Int> = emptyList(),
) {
    /** decoded: the tones sent are known (else the raw picks of a block arriving) */
    val decoded: Boolean get() = sent.isNotEmpty()
    /** symbols the hard decision got wrong (the code put them right) */
    val wrong: Int get() = sent.indices.count { sent[it] != picked.getOrNull(it) }
    fun levelBytes(): ByteArray = kotlin.io.encoding.Base64.decode(levels)
}

// --- the receiver's events (phonon-api receiver.rs RxEvent) ----------------------------------

/**
 * What the receiver tells, in order (phonon-api receiver.rs RxEvent). The core sends each
 * event as (kind, JSON of its fields) to [RxListener]; [parse] makes it one of these.
 */
sealed interface RxEvent {
    /** a preamble: where (s), how sure, the tuning offset (Hz), the header's summary (null: not decoded) */
    @Serializable data class Preamble(val t: Double = 0.0, val score: Double = 0.0, val df: Double = 0.0,
                                      val blip: String = "", val header: String? = null,
                                      /** the header repeated at the transmission's END */ val postamble: Boolean = false,
                                      /** the Hz its modem occupies [lo, hi] (the waterfall's Auto zoom); null: no header */
                                      val band: List<Double>? = null,
                                      /** our partner's in a two-way link; false: anybody's */ val link: Boolean = false) : RxEvent
    /** a new picture or file: its number of objects, file or picture, its size [w, h] */
    @Serializable data class Layout(val n: Int = 0, val file: Boolean = false, val size: List<Int> = emptyList()) : RxEvent
    /** a packet decoded; margin: how easily its codeword decoded, 0 easily, 1 with some
     *  margin, 2 at the edge (the core's rx::margin_class, mfsk_margin_class; -1 = not told) */
    @Serializable data class Packet(val obj: Int = 0, val esi: Int = 0, val k: Int = 0, val block: Long = 0,
                                    val label: String = "", val margin: Int = -1) : RxEvent
    @Serializable data class CodewordFailed(val block: Long = 0) : RxEvent
    /** what is kept of the objects in rows [obj, label, k]: their cells [obj, esi], in place of
     *  what was shown of them (at the start all; later one whose packets are now cut otherwise) */
    @Serializable data class Memory(val packets: Int = 0, val cells: List<List<Int>> = emptyList(),
                                    val rows: List<List<kotlinx.serialization.json.JsonPrimitive>> = emptyList()) : RxEvent
    /** a picture received complete before is heard again: skipped, nothing new in it */
    @Serializable data class Repeat(@kotlinx.serialization.SerialName("image_id") val imageId: Int = 0) : RxEvent
    /** an M-FSK block's start seen early, before anything decodes (the core's DESIGN E72):
     *  its modem, start and end (s of audio, as [Preamble.t]), the tuning offset, the Hz it
     *  occupies [lo, hi]. A hint only: nothing decoded by [end] = it was nothing */
    @Serializable data class Hint(val modem: String = "", val t: Double = 0.0, val end: Double = 0.0,
                                  val df: Double = 0.0, val score: Double = 0.0,
                                  val band: List<Double>? = null) : RxEvent
    /** a part received partly */
    @Serializable data class Partial(val obj: Int = 0) : RxEvent
    /** a part complete */
    @Serializable data class ObjectDone(val obj: Int = 0, val label: String = "") : RxEvent
    /** an analog picture growing */
    @Serializable data class AnalogProgress(val obj: Int = 0) : RxEvent
    /** a block decoded (no fields): time to refresh the status */
    data object Block : RxEvent
    /** an M-FSK block's symbols arrived (no fields): its map in the core grew */
    data object Symbols : RxEvent
    /** the post-processing's progress */
    @Serializable data class Post(val done: Int = 0, val total: Int = 0) : RxEvent
    /** the transmission's end: complete parts of n; damaged: all parts came, but together they
     *  are not what was sent (packets of another transmission among them) */
    @Serializable data class Done(val ok: Boolean = false, val complete: Int = 0, val n: Int = 0, val text: String = "",
                                  val damaged: Boolean = false) : RxEvent
    /** a classic SSTV picture: started, growing, done */
    data class Sstv(val phase: String, val info: SstvInfo) : RxEvent
    /** a kind this app does not know (a newer core) */
    data class Unknown(val kind: String) : RxEvent

    /** The two-way link's (EXPERIMENT exp/two-way, phonon-api link.rs). */
    /** a block of live video came; [new]: the first of another stream (CoreReceiver.live) */
    @Serializable data class Live(val id: Int = 0, val new: Boolean = false, val blocks: Int = 0, val lost: Int = 0) : RxEvent
    sealed interface OfLink : RxEvent
    /** a frame of a link heard, ours or not */
    @Serializable data class Link(val text: String = "", @SerialName("snr_db") val snrDb: Double? = null) : OfLink
    /** the station has something to send: take it (CoreReceiver.linkTake), play it, then linkSent. [data]: a content of
     *  ours ([id]: LinkItem), not a frame: [packets] of its [of] (0: a short text) */
    @Serializable data class LinkSend(val data: Boolean = false, val id: Int = 0, val modem: String = "", val packets: Int = 0, val of: Int = 0) : OfLink
    data class LinkState(val view: LinkView) : OfLink
    /** a line for the link's log; [t]: seconds of sound */
    @Serializable data class LinkLog(val t: Double = 0.0, val line: String = "") : OfLink
    /** told once: "ringing", "rings" (our call, at the device of [name]), "linked", "no_answer", "missed" (a call here ended without a link; [id] 1: our user had answered), "other_version", "delivered", "received", "again" (sent once more, whole here already), "lost", "ended" (nothing said for long), "goodbye" (they ended it); [name]: the partner;
     *  [text]: received, a short text's words; [modem]: delivered or received with it */
    @Serializable data class LinkNews(val what: String = "", val name: String = "", val id: Int = 0, val label: String = "", val text: String = "", val modem: String = "") : OfLink

    companion object {
        /** The event the core sent as [kind] + [json]. */
        fun parse(kind: String, json: String): RxEvent = when (kind) {
            "preamble" -> CoreJson.decodeFromString<Preamble>(json)
            "layout" -> CoreJson.decodeFromString<Layout>(json)
            "packet" -> CoreJson.decodeFromString<Packet>(json)
            "codeword_failed" -> CoreJson.decodeFromString<CodewordFailed>(json)
            "memory" -> CoreJson.decodeFromString<Memory>(json)
            "repeat" -> CoreJson.decodeFromString<Repeat>(json)
            "hint" -> CoreJson.decodeFromString<Hint>(json)
            "partial" -> CoreJson.decodeFromString<Partial>(json)
            "object" -> CoreJson.decodeFromString<ObjectDone>(json)
            "analog_progress" -> CoreJson.decodeFromString<AnalogProgress>(json)
            "block" -> Block
            "live" -> CoreJson.decodeFromString<Live>(json)
            "link" -> CoreJson.decodeFromString<Link>(json)
            "link_send" -> CoreJson.decodeFromString<LinkSend>(json)
            "link_state" -> LinkState(CoreJson.decodeFromString<LinkView>(json))
            "link_log" -> CoreJson.decodeFromString<LinkLog>(json)
            "link_news" -> CoreJson.decodeFromString<LinkNews>(json)
            "symbols" -> Symbols
            "post" -> CoreJson.decodeFromString<Post>(json)
            "done" -> CoreJson.decodeFromString<Done>(json)
            "sstv_start", "sstv_progress", "sstv_done" ->
                Sstv(kind.removePrefix("sstv_"), CoreJson.decodeFromString<SstvInfo>(json))
            else -> Unknown(kind)
        }
    }
}

/** An object on its way over the two-way link, ours or the partner's (phonon-api link.rs LinkItem). */
@Serializable
data class LinkItem(
    val id: Int = 0,
    val label: String = "",
    /** packets missing and all (0: not known yet) */
    val missing: Int = 0,
    val of: Int = 0,
    /** ours: the partner it is for */
    val to: String = "",
    /** it goes, or comes, with that ("": not begun) */
    val modem: String = "",
    /** the partner's: "picture" with its size, "file" (a longer text too), "" (not known yet) */
    val kind: String = "",
    val size: List<Int> = listOf(0, 0),
    /** ours: which parts of it the partner has, a '1' or a '0' for each; "": not told */
    val cells: String = "",
    /** ours, while a burst of it sounds: its packets [first] until [first] + [packets] ([of] and on: repair packets) */
    val first: Int = 0,
    val packets: Int = 0,
    /** the object it goes in: several messages can go in one */
    val with: Int = 0,
)

/** The words of a message, and what they say of an earlier one (phonon-core link.rs Mark). */
@Serializable
data class LinkWords(
    /** "reply", "edit", "delete", "cancel", "soon" ([re] comes later, its place is here), "clear" (all before it away), "ask" and "tell" (the stations' own: how the
     *  partner is heard), "" */
    val mark: String = "",
    /** the earlier message's number, and is it the writer's own */
    val re: Int = 0,
    val own: Boolean = false,
    val text: String = "",
)

/** The two-way link as it is now (phonon-api link.rs LinkView). */
@Serializable
data class LinkView(
    /** "idle", "calling", "ringing", "answering" (our user has answered, the caller has not confirmed it), "linked", "ending" (a goodbye is being said, or the partner's is waited for) */
    val state: String = "idle",
    /** the partner's name, or whom we call ("": anybody) */
    val partner: String = "",
    /** the ladder of modems: LinkModel.RADIO, AIR, ULTRA */
    val kind: Int = 0,
    /** the modem our data go with now */
    val modem: String = "",
    /** ... and their bytes a second while they sound */
    val speed: Double = 0.0,
    /** something of ours is on air */
    val sending: Boolean = false,
    /** the modems of the ladder, by their steps */
    val steps: List<String> = emptyList(),
    /** "ringing": seconds until the call is over here */
    @SerialName("left_s") val leftS: Int = 0,
    /** "calling": the partner's device has said that it rings */
    val rung: Boolean = false,
    /** "calling" and silent: our user may call again */
    val again: Boolean = false,
    /** "answering": our answer goes after the caller's next call, not over it */
    @SerialName("answer_waits") val answerWaits: Boolean = false,
    /** "linked" and silent: seconds until the link ends if the partner is not heard; else 0 */
    @SerialName("closes_s") val closesS: Int = 0,
    /** ours, not delivered yet, the one on its way first */
    val items: List<LinkItem> = emptyList(),
    /** the partner's, while it comes */
    val incoming: LinkItem? = null,
    /** the Hz all of a link of this kind occupies [lo, hi]; null by air (its data take almost all there is) */
    val band: List<Double>? = null,
)

/** A classic SSTV picture being received (phonon-api receiver.rs SstvInfo). */
@Serializable
data class SstvInfo(
    val mode: String = "",
    val name: String = "",
    val family: String = "",
    val width: Int = 0,
    val height: Int = 0,
    val seconds: Double = 0.0,
    /** rows received so far */
    val rows: Int = 0,
    /** found by its VIS code (false: by its sync pulses) */
    val vis: Boolean = false,
    @SerialName("offset_hz") val offsetHz: Double = 0.0,
    @SerialName("clock_ppm") val clockPpm: Double = 0.0,
    @SerialName("snr_db") val snrDb: Double? = null,
    val complete: Boolean = false,
    val notes: List<String> = emptyList(),
)

/** The arriving video (the core's VideoView): [content] counts the contents, [readyS] = seconds that can be shown by now. */
@Serializable
data class VideoView(val content: Long, val width: Int, val height: Int, val seconds: Double,
                     @SerialName("ready_s") val readyS: Double, val whole: Boolean)

/** One frame of it and its time. */
class VideoFrame(val atS: Double, val pixels: Pixels) {
    companion object {
        /** The core's bytes: time (ms), width, height, RGB; none: null. */
        internal fun of(b: ByteArray): VideoFrame? {
            if (b.isEmpty()) return null
            val head = java.nio.ByteBuffer.wrap(b).order(java.nio.ByteOrder.LITTLE_ENDIAN)
            val at = head.int / 1000.0
            return VideoFrame(at, rgbPixels(b, 8, head.short.toInt() and 0xffff, head.short.toInt() and 0xffff))
        }
    }
}

/** RGB bytes, from [at] on, as pixels. */
internal fun rgbPixels(b: ByteArray, at: Int, w: Int, h: Int): Pixels = Pixels(w, h).also { p ->
    for (i in p.argb.indices) p.argb[i] = (255 shl 24) or ((b[at + 3 * i].toInt() and 255) shl 16) or
        ((b[at + 1 + 3 * i].toInt() and 255) shl 8) or (b[at + 2 + 3 * i].toInt() and 255)
}

/** Live video heard (the core's LiveView): another [id] is another stream; [lost]: blocks that did not come. */
@Serializable
data class LiveView(val id: Int, val width: Int, val height: Int, val fps: Int, val blocks: Int, val lost: Int,
                    /** seconds of frames that wait to be shown */ @SerialName("waiting_s") val waitingS: Double,
                    /** how much later than the promptest frame one may come */ @SerialName("reserve_s") val reserveS: Double, val modem: String)

/** What a modem carries of live video (live_plan). */
@Serializable
data class LivePlan(@SerialName("bit_rate") val bitRate: Double, @SerialName("delay_s") val delayS: Double)

/** What a camera is made into (live_open); an encoder of the device's own is told [coderRate] bits a second and a key frame each [keyFrames]. */
@Serializable
data class LiveShape(val width: Int, val height: Int, val fps: Int, @SerialName("delay_s") val delayS: Double, @SerialName("bit_rate") val bitRate: Double,
                     @SerialName("coder_rate") val coderRate: Int, @SerialName("key_frames") val keyFrames: Int)

/** Blocks sent, and frames left out because more came than can be sent (live_state). */
@Serializable
data class LiveSent(val sent: Int, val dropped: Int)
