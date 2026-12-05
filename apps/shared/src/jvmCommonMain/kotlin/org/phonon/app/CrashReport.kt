package org.phonon.app

import java.io.File

/**
 * A crash report without a cable (moved from the old Android screens, DECISIONS I5; now on
 * the PC too): an error nobody caught is written to crash.txt in the app's folder, then the
 * next start shows it with a Copy button (CrashDialog), so it can be sent from the device.
 *
 * Java calls the "default uncaught exception handler" when an exception leaves a thread's
 * code and nothing catches it. We put ours in front of the one that was there and call that
 * one afterwards, so the app still ends (or prints) as it did before: the error is recorded,
 * never swallowed.
 */
object CrashReport {
    fun file(): File = File(appDataDir(), "crash.txt")

    /** Install once, as early as the shell can (Android: onCreate; the PC: main). */
    fun install(target: () -> File = ::file) {
        val previous = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, e ->
            record(target(), thread, e)
            if (previous != null) previous.uncaughtException(thread, e)
            else e.printStackTrace()          // what Java does without a handler
        }
    }

    /** Write the report: when, which thread, the whole stack (with its causes). */
    fun record(to: File, thread: Thread, e: Throwable) {
        try {
            to.parentFile?.mkdirs()
            // with the last things the app did (AppLog): the memory log dies with the app,
            // this file is what the next start can show
            val log = AppLog.lines().joinToString("\n")
            to.writeText("${java.util.Date()}\nthread ${thread.name}\n${e.stackTraceToString()}\n-- before it (AppLog) --\n$log")
        } catch (_: Throwable) {
            // the disk is full or read-only: the previous handler still reports it
        }
    }

    /** The report of the last crash, or null when there was none. */
    fun pending(from: File = file()): String? =
        runCatching { from.takeIf { it.exists() }?.readText() }.getOrNull()

    /** Closed by the user: the next start shows nothing. */
    fun dismiss(from: File = file()) {
        from.delete()
    }
}
