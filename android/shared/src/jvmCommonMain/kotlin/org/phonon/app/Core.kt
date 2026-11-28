package org.phonon.app

import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import java.io.File

/**
 * The protocol: the Rust core (../core, crate phonon-jni), shared by both apps. Android
 * loads libphonon_jni.so from the APK, the PC phonon_jni.dll (see [NativeLib]). The JNI
 * functions are named after this class (Java_org_phonon_app_Core_...), so its
 * package and name must stay as they are.
 *
 * Every call takes a moment (signals are built and decoded here): call these from a
 * background thread (Dispatchers.Default), never from the UI thread. The calls are those of
 * the former Python bridge (android_bridge.py), with the same names and JSON; [strWith] also
 * passes byte arrays (a file, a picture's parts). An error arrives as an exception with the
 * core's message.
 */
object Core {
    init {
        NativeLib.load()
    }

    @JvmStatic private external fun callStr(name: String, args: String, blobs: Array<ByteArray>?): String
    @JvmStatic private external fun callBytes(name: String, args: String, blobs: Array<ByteArray>?): ByteArray
    @JvmStatic external fun rxNew(): Long
    @JvmStatic external fun rxFree(handle: Long)
    @JvmStatic external fun rxFeed(handle: Long, pcm: ByteArray, listener: RxListener?)
    @JvmStatic external fun rxFeedWav(handle: Long, wav: ByteArray, listener: RxListener?)
    @JvmStatic external fun rxFlush(handle: Long, listener: RxListener?)
    @JvmStatic external fun rxCallStr(handle: Long, name: String, args: String): String
    @JvmStatic external fun rxCallBytes(handle: Long, name: String, args: String): ByteArray

    /** The arguments as the JSON array the core reads (null -> JSON null). */
    fun json(args: Array<out Any?>): String = buildJsonArray {
        for (a in args) add(
            when (a) {
                null -> JsonNull
                is JsonElement -> a
                is Number -> JsonPrimitive(a)
                is Boolean -> JsonPrimitive(a)
                else -> JsonPrimitive(a.toString())
            })
    }.toString()

    fun str(name: String, vararg args: Any?): String = callStr(name, json(args), null)

    fun strWith(name: String, blobs: Array<ByteArray>, vararg args: Any?): String =
        callStr(name, json(args), blobs)

    /** A call whose result does not matter. */
    fun call(name: String, vararg args: Any?) {
        callStr(name, json(args), null)
    }

    fun bytes(name: String, vararg args: Any?): ByteArray = callBytes(name, json(args), null)
}

/** Called by the receiver (on the thread that feeds it) for every event. */
interface RxListener {
    fun onEvent(kind: String, json: String)
}

/**
 * Finds the core library. Android and a JVM started with java.library.path: by name. The
 * PC app: in its resources folder (Compose Desktop sets compose.application.resources.dir,
 * both for `gradlew :desktop:run` and the installed app); the tests: phonon.native.dir.
 */
internal object NativeLib {
    fun load() {
        try {
            System.loadLibrary("phonon_jni")
        } catch (e: UnsatisfiedLinkError) {
            val dir = System.getProperty("compose.application.resources.dir")
                ?: System.getProperty("phonon.native.dir") ?: throw e
            System.load(File(dir, System.mapLibraryName("phonon_jni")).absolutePath)
        }
    }
}

/**
 * One receive session on the core (the former android_bridge.Receiver): feed it audio,
 * its events go to [listener]; the listener may call back (fileInfo, picturePng).
 * Unfinished pictures are kept by the core between sessions (a later transmission
 * completes them).
 */
class CoreReceiver(private val listener: RxListener) {
    private val handle = Core.rxNew()

    /** 16-bit mono PCM, little endian (the recorder's blocks). */
    fun feedPcm16(pcm: ByteArray) = Core.rxFeed(handle, pcm, listener)

    /** A whole WAV file (any rate, mono or stereo): fed in 100 ms pieces, then flushed. */
    fun feedWav(wav: ByteArray) = Core.rxFeedWav(handle, wav, listener)

    fun flush() = Core.rxFlush(handle, listener)

    val receiving: Boolean get() = Core.rxCallStr(handle, "receiving", "[]") == "True"

    /** The lamps + SNR bar + progress line: JSON (see rx_status). levelDb below -119: not listening. */
    fun statusJson(levelDb: Double): String = Core.rxCallStr(handle, "status_json", Core.json(arrayOf(levelDb)))

    /** A file / message: what is known; complete: opened and saved into [saveDir]. */
    fun fileInfo(saveDir: String, passphrase: String): String =
        Core.rxCallStr(handle, "file_info", Core.json(arrayOf(saveDir, passphrase)))

    fun fileBytes(): ByteArray = Core.rxCallBytes(handle, "file_bytes", "[]")

    /** The picture from what arrived so far, as PNG (empty: nothing to show). */
    fun picturePng(): ByteArray {
        val parts = Core.rxCallStr(handle, "parts", "[]")
        val json = kotlinx.serialization.json.Json.parseToJsonElement(parts) as kotlinx.serialization.json.JsonObject
        fun flag(k: String) = (json[k] as? kotlinx.serialization.json.JsonPrimitive)?.content == "true"
        val pic = if (flag("file")) {
            if (flag("file_image")) Pictures.decode(fileBytes()) else null   // an encrypted / signed picture
        } else Pictures.composeParts(parts)
        return pic?.let { PlatformImages.png(it) } ?: ByteArray(0)
    }

    fun close() = Core.rxFree(handle)

    protected fun finalize() = close()
}
