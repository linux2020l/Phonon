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
    /** complete: a text message's text */
    val message: String? = null,
    @SerialName("crc_ok") val crcOk: Boolean? = null,
    /** complete: where it was saved ("": not saved) */
    val saved: String? = null,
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
