package org.phonon.ui

/**
 * When to end a listening nobody needs (the author forgot to press Stop and the phone
 * listened all night): after a time without anything received and without the app being
 * used. The clock is the sound heard, so it needs no timer of its own and a test needs no
 * waiting. [tick] comes from the decoder thread, [touch] from any.
 */
class IdleStop {
    enum class Step { None, Warn, Resume, Stop }

    @Volatile private var used = true
    private var last = 0.0
    private var warned = false

    /** Something was received, or the app was opened or touched: the time starts again. */
    fun touch() { used = true }

    /** [heard]: seconds of sound so far; [limitS]: the time allowed, 0 = never stop. */
    fun tick(heard: Double, limitS: Double): Step {
        if (used || limitS <= 0) {
            used = false
            last = heard
            if (!warned) return Step.None
            warned = false
            return Step.Resume
        }
        val idle = heard - last
        if (idle >= limitS) return Step.Stop
        if (warned || idle < limitS - WARN_S) return Step.None
        warned = true
        return Step.Warn
    }

    companion object {
        /** The warning comes this long before the stop. */
        const val WARN_S = 600.0
    }
}
