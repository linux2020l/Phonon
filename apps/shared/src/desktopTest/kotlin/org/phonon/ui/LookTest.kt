package org.phonon.ui

import androidx.compose.material3.ColorScheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

/** The app's looks (Theme.kt): words can be read in each, and each has its icons. */
class LookTest {
    private fun contrast(a: Color, b: Color): Float {
        val (x, y) = listOf(a.luminance(), b.luminance()).sortedDescending()
        return (x + 0.05f) / (y + 0.05f)
    }

    /** WCAG: 4.5 for words, 3 for signs; no look falls under what the first one has. */
    @Test
    fun wordsAreReadInEveryLook() {
        for (look in Look.entries) for (dark in listOf(true, false)) {
            val c: ColorScheme = look.colors(dark); val s = look.signal(dark)
            for (ground in listOf(c.background, c.surface, c.surfaceVariant)) {
                fun least(what: String, colour: Color, need: Float) =
                    assertTrue(contrast(colour, ground) >= need, "${look.id} dark=$dark $what: ${contrast(colour, ground)}")
                least("words", c.onSurface, 7f)
                least("small words", c.onSurfaceVariant, 4.5f)
                least("accent", c.primary, 3f)
                for ((n, v) in listOf("ok" to s.ok, "warn" to s.warn, "bad" to s.bad, "air" to s.air)) least(n, v, 3f)
            }
            assertTrue(contrast(c.onPrimary, c.primary) >= 4.3f, "${look.id} dark=$dark: words on a button")
            assertTrue(contrast(s.scopeFg, s.scope) >= 7f && contrast(s.phosphor, s.scope) >= 7f, "${look.id}: the scope")
        }
    }

    /** The waterfall in the look's colour gets only brighter from no signal to a strong one. */
    @Test
    fun theWaterfallOfALookGoesFromDarkToBright() {
        for (look in Look.entries) {
            val l = WaterfallModel.palette("theme", look).map { Color(it).luminance() }
            assertTrue(l.zipWithNext().all { (a, b) -> b >= a - 1e-4f } && l.first() < 0.01f && l.last() > 0.8f, look.id)
        }
        assertEquals(Look.entries.size, Look.entries.map { WaterfallModel.palette("theme", it).toList() }.toSet().size)
    }

    @Test
    fun anUnknownLookIsTheFirst() = assertEquals(Look.Phosphor, Look.of("of a newer app"))

    /** docs/design/icon/make_icons.py made them; a look without its icon would close the PC app's window at its start. */
    @Test
    fun everyLookHasItsIcons() {
        val apps = generateSequence(java.io.File("").absoluteFile) { it.parentFile }.first { java.io.File(it, "desktop/icon.ico").exists() }
        val manifest = java.io.File(apps, "app/src/main/AndroidManifest.xml").readText()
        for (look in Look.entries) {
            for (n in listOf("small_16", "small_256", "full_48", "full_256"))
                assertTrue(java.io.File(apps, "desktop/src/main/resources/icons/${look.id}/$n.png").exists(), "${look.id} $n")
            for (e in listOf("Icon_simple_${look.id}") + if (look == Look.Phosphor) listOf("NewUiActivity") else listOf("Icon_${look.id}")) {
                val icon = assertNotNull(Regex("""android:name="\.$e"[^>]*android:icon="@mipmap/(\w+)"""").find(manifest), e).groupValues[1]
                assertTrue(java.io.File(apps, "app/src/main/res/mipmap-anydpi-v26/$icon.xml").exists(), icon)
            }
        }
    }
}
