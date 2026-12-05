package org.phonon.app

/**
 * The last things the app did and the errors it met, for a bug report (Settings -> Report a
 * problem): a crash report alone shows where the app died, not what led there.
 *
 * Kept in memory only, at most [MAX] lines (RULES 1: no unbounded queue): when full, the
 * oldest line goes. Nothing is written to disk, so a report holds only this run. Each line
 * also goes to the standard error stream (Android: logcat, tag System.err; the PC: the
 * console), so a developer with a cable sees the same.
 *
 * What goes in: listening started / stopped, a transmission started / ended, a reception's
 * result, and every error the screens show. Never the content (text, pictures, keys).
 */
object AppLog {
    const val MAX = 200
    /** A line is cut here: an error message can carry a long text (a path, a whole input). */
    const val LINE_MAX = 300

    private val lines = ArrayDeque<String>(MAX)
    private var lastMsg = ""          // (under the lock) the last message, to fold repeats
    private var repeats = 0

    /** Something the app did. Called from any thread; the lock is held for one list step.
     *  The same message again right after (an error on every audio block) does not push
     *  the rest out: the last line counts it, "... (x37)". */
    fun event(msg: String) {
        val m = msg.take(LINE_MAX)
        // "%tT" = the time as HH:mm:ss; String.format is safe from several threads at once
        // (SimpleDateFormat is not)
        val line = String.format(java.util.Locale.US, "%tT %s", System.currentTimeMillis(), m)
        val first = synchronized(lines) {
            if (m == lastMsg && lines.isNotEmpty()) {
                repeats++
                lines[lines.size - 1] = "$line (x${repeats + 1})"
                false
            } else {
                lastMsg = m
                repeats = 0
                if (lines.size == MAX) lines.removeFirst()
                lines.addLast(line)
                true
            }
        }
        if (first) System.err.println("phonon: $line")
    }

    /** An error the user was told about (or one the app got over): where, and the message.
     *  The exception's class tells more than a message that is often null. */
    fun error(where: String, e: Throwable) =
        event("ERROR $where: ${e.javaClass.simpleName}: ${e.message ?: ""}")

    /** An error known only as text (a callback's reason). */
    fun error(where: String, reason: String?) = event("ERROR $where: ${reason ?: "?"}")

    /** A copy, oldest first. */
    fun lines(): List<String> = synchronized(lines) { lines.toList() }

    /** (tests) */
    internal fun clear() = synchronized(lines) { lines.clear(); lastMsg = ""; repeats = 0 }
}
