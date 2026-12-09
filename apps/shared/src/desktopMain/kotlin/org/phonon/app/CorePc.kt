package org.phonon.app

/**
 * What the core offers the PC app only (phonon-jni: dialogs.rs, loopback.rs, window.rs),
 * typed (DECISIONS I2 step 3e). Each call throws when the core has no such function (another
 * system, an older core): the caller falls back to Java's own.
 */
object CorePc {
    /** Windows' own Open dialog; [kind] "image", "audio" or "any". "": cancelled. */
    fun dialogOpen(title: String, kind: String): String = Core.str("dialog_open", title, kind)

    /** The same for several files: the paths joined by newlines. "": cancelled. */
    fun dialogOpenMany(title: String, kind: String): String = Core.str("dialog_open_many", title, kind)

    /** Windows' own Save dialog for [name]. "": cancelled. */
    fun dialogSave(title: String, name: String): String = Core.str("dialog_save", title, name)

    /** Windows' own folder dialog starting at [current]. "": cancelled. */
    fun dialogFolder(title: String, current: String): String = Core.str("dialog_folder", title, current)

    /** The outputs whose sound can be recorded (WASAPI loopback). */
    fun loopbackDevices(): List<String> = CoreJson.decodeFromString(Core.str("loopback_devices"))

    /** Start collecting what [output] plays ("" = Windows' default output, followed when it
     *  changes); returns the output's name. */
    fun loopbackStart(output: String): String = Core.str("loopback_start", output)

    /** The output recorded now ("" = none at the moment). */
    fun loopbackCurrent(): String = Core.str("loopback_current")

    /** What was collected since the last read: 16-bit mono PCM at 48 kHz. */
    fun loopbackRead(): ByteArray = Core.bytes("loopback_read")

    fun loopbackStop() { Core.str("loopback_stop") }

    /** The window's title bar in these colours (0xRRGGBB); false: no window yet. */
    fun windowCaption(dark: Boolean, caption: Int, text: Int): Boolean = Core.str("window_caption", dark, caption, text) != "0"
}
