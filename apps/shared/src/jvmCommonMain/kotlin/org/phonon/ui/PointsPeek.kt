package org.phonon.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * The constellation shown by itself after a reception (the author, 2026-12-05): for
 * [SHOW_MS] in the waterfall's place, then the waterfall again. It never touches the user's
 * own choice (Settings.constellation): a panel switched by hand stays as it is.
 *
 * Everything here runs on the UI thread. [wait] is delay(); the test gives its own clock.
 */
internal class PointsPeek(private val scope: CoroutineScope, private val wait: suspend (Long) -> Unit = { delay(it) }) {
    var on by mutableStateOf(false)
        private set
    private var job: Job? = null
    /** The user tapped the panel away from the points: nothing comes up by itself until the
     *  next transmission or listening ([next]). Without it an M-FSK live map, asked 4 times a
     *  second, came back at once after each tap (the author, 2026-12-20). */
    var dismissed = false
        private set

    /** A reception ended with points to show. [live]: is the waterfall moving (asked when the
     *  time is over)? If not (stopped, a file), the points stay until [hide]. */
    fun ended(live: () -> Boolean) {
        if (dismissed) return
        job?.cancel()                       // (the last reception's timer must not end this one's)
        job = scope.launch {
            wait(QUIET_MS)                  // transmissions back to back, a WAV of several: no blinking
            on = true
            wait(SHOW_MS)
            if (live()) on = false
        }
    }

    /** An M-FSK block's symbols arriving (its live map): shown now, without a timer of its
     *  own but [LIVE_IDLE_MS] after the last call (a hint that came to nothing); [ended]
     *  takes over at the transmission's end. */
    fun live() {
        if (dismissed) return
        job?.cancel()
        on = true
        job = scope.launch {
            wait(LIVE_IDLE_MS)
            on = false
        }
    }

    /** The user tapped the panel: hidden, and kept hidden until [next]. */
    fun dismiss() {
        hide()
        dismissed = true
    }

    /** A new transmission begins or a new listening: hidden, and free to come up again. */
    fun next() {
        hide()
        dismissed = false
    }

    /** Something new arrives that drops the old points. */
    fun hide() {
        job?.cancel()
        job = null
        on = false
    }

    companion object {
        const val QUIET_MS = 500L
        const val SHOW_MS = 10_000L
        const val LIVE_IDLE_MS = 5_000L
    }
}
