package org.phonon.ui

import java.util.Locale
import kotlin.math.PI
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.math.sqrt

/**
 * A place in a talk (ROADMAP 1): it goes as a message of its own, the words of a geo link (RFC 5870:
 * "geo:50.45010,30.52340;u=12", degrees and the error in metres). No new kind on air: an app that does not know it, and
 * the clipboard, show a link that map programs open.
 */
data class Place(val lat: Double, val lon: Double, val error: Int? = null) {
    /** As it goes: five decimals are 1.1 m. */
    val words: String get() = "geo:$degrees" + (error?.let { ";u=$it" } ?: "")
    val degrees: String get() = String.format(Locale.US, "%.5f,%.5f", lat, lon)

    /** Where a browser shows it: for a device without a map program. The site learns the place, so only by a tap. */
    val page: String get() = degrees.split(",").let { (a, b) -> "https://www.openstreetmap.org/?mlat=$a&mlon=$b#map=16/$a/$b" }

    /** Metres from here to [to], the earth being a ball (0.5 % off at most). */
    fun metres(to: Place): Double {
        val (a, b) = lat * RAD to to.lat * RAD
        val h = sq(sin((b - a) / 2)) + cos(a) * cos(b) * sq(sin((to.lon - lon) * RAD / 2))
        return 2 * 6_371_000 * atan2(sqrt(h), sqrt(maxOf(0.0, 1 - h)))
    }

    /** Where [to] is seen from here: degrees from the north, clockwise. */
    fun bearing(to: Place): Int {
        val (a, b, d) = Triple(lat * RAD, to.lat * RAD, (to.lon - lon) * RAD)
        return (atan2(sin(d) * cos(b), cos(a) * sin(b) - sin(a) * cos(b) * cos(d)) / RAD).roundToInt().mod(360)
    }

    companion object {
        private const val RAD = PI / 180
        private fun sq(v: Double) = v * v
        private val FORM = Regex("""geo:(-?\d{1,2}(?:\.\d{1,8})?),(-?\d{1,3}(?:\.\d{1,8})?)(?:;u=(\d{1,6})(?:\.\d+)?)?""")

        /** null: these words are not a place, and nothing but one. They came over the air: only what a map can show. */
        fun of(words: String): Place? {
            if (words.length > 64) return null
            val (lat, lon, u) = FORM.matchEntire(words.trim())?.destructured ?: return null
            return Place(lat.toDouble(), lon.toDouble(), u.toIntOrNull()).takeIf { it.lat in -90.0..90.0 && it.lon in -180.0..180.0 }
        }

        private val SIDES = listOf("N", "NE", "E", "SE", "S", "SW", "W", "NW")

        /** "850 m, NE (43°)" */
        fun way(from: Place, to: Place): String {
            val m = from.metres(to)
            val far = if (m < 1000) "${m.roundToInt()} ${tr("m")}" else String.format(Locale.US, if (m < 10_000) "%.1f " else "%.0f ", m / 1000) + tr("km")
            val b = from.bearing(to)
            return "$far, ${tr(SIDES[((b + 22) / 45) % 8])} ($b°)"
        }
    }
}
