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

    /** A reception ended with points to show. [live]: is the waterfall moving (asked when the
     *  time is over)? If not (stopped, a file), the points stay until [hide]. */
    fun ended(live: () -> Boolean) {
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
        job?.cancel()
        on = true
        job = scope.launch {
            wait(LIVE_IDLE_MS)
            on = false
        }
    }

    /** Something new arrives, the user tapped the panel, a new listening. */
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
