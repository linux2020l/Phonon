package org.phonon.app

import android.annotation.SuppressLint
import android.content.Context
import android.location.Location
import android.location.LocationManager
import android.os.Handler
import android.os.Looper
import androidx.core.content.ContextCompat
import androidx.core.location.LocationManagerCompat
import androidx.core.os.CancellationSignal
import kotlin.math.ceil
import org.phonon.ui.Place
import org.phonon.ui.tr

/** Where the phone is, once: the system's own LocationManager (no Google library). */
object Whereabouts {
    private const val WAIT_MS = 30_000L
    /** As exact as this: no need to wait for a better one. */
    private const val GOOD_M = 25f

    /** Every source at once; the first good place, or the best one after [WAIT_MS]. [done] is called once, on the UI
     *  thread. The caller has the permission. */
    @SuppressLint("MissingPermission")
    fun once(context: Context, done: (Place?, String) -> Unit) {
        val lm = context.getSystemService(LocationManager::class.java)
        if (lm == null || !LocationManagerCompat.isLocationEnabled(lm)) return done(null, tr("Location is turned off on the phone"))
        val ui = Handler(Looper.getMainLooper())
        val stop = CancellationSignal()
        var best: Location? = null
        var over = false
        fun end() {
            if (over) return
            over = true
            ui.removeCallbacksAndMessages(null)
            stop.cancel()                                // (the GPS is let go)
            done(best?.let { l -> Place(l.latitude, l.longitude, if (l.hasAccuracy()) ceil(l.accuracy).toInt() else null) }, "")
        }
        // (without the exact permission the GPS alone throws: the others still answer)
        val asked = lm.getProviders(true).filter { it != LocationManager.PASSIVE_PROVIDER }.toMutableList()
        for (p in asked.toList()) {
            val ok = runCatching {
                LocationManagerCompat.getCurrentLocation(lm, p, stop, ContextCompat.getMainExecutor(context)) { l: Location? ->
                    asked.remove(p)
                    if (l != null && (best == null || l.accuracy < best!!.accuracy)) best = l
                    if (asked.isEmpty() || (best?.accuracy ?: Float.MAX_VALUE) <= GOOD_M) end()
                }
            }.isSuccess
            if (!ok) asked.remove(p)
        }
        if (asked.isEmpty()) end() else ui.postDelayed(::end, WAIT_MS)
    }
}
