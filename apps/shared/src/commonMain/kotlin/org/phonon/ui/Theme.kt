package org.phonon.ui

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color

/**
 * Phonon's colours. The first look is phosphor green on dark, from the icon (docs/design/mockup/phonon_ui.html, the :root
 * tokens); the others ([Look]) are the same design in other colours. Material 3 roles carry the surfaces and the accent;
 * [Signal] carries what Material has no role for: status (ok / warn / bad), "on air", and the scope surfaces (waterfall,
 * picture) that stay dark in the light theme too.
 */
@Immutable
data class Signal(
    val ok: Color, val warn: Color, val bad: Color, val air: Color,
    val faint: Color, val line: Color,
    val scope: Color = Color(0xFF020805), val scopeLine: Color = Color(0xFF143322),
    val scopeFg: Color = Color(0xFF9FE8B8), val phosphor: Color = Color(0xFF5AFF8C),
    /** the icon's tile */
    val tile: Color = Color(0xFF0B1510),
)

/** What a look says of itself in the dark or in the light: everything else follows from these. */
private class Tones(
    val bg: Long, val surface: Long, val raised: Long, val line: Long, val text: Long, val muted: Long, val faint: Long,
    val accent: Long, val onAccent: Long, val ok: Long, val warn: Long, val bad: Long, val air: Long,
) {
    fun colors(dark: Boolean): ColorScheme {
        fun c(rgb: Long) = Color(0xFF000000 or rgb)
        val soft = c(accent).copy(alpha = if (dark) 0x1F / 255f else 0x1A / 255f)
        return if (dark) darkColorScheme(
            primary = c(accent), onPrimary = c(onAccent), primaryContainer = soft, onPrimaryContainer = c(text),
            background = c(bg), onBackground = c(text), surface = c(surface), onSurface = c(text),
            surfaceVariant = c(raised), onSurfaceVariant = c(muted), surfaceContainer = c(surface), surfaceContainerHigh = c(raised),
            outline = c(line), outlineVariant = c(line), error = c(bad), onError = Color(0xFF1A0303),
            secondaryContainer = soft, onSecondaryContainer = c(accent))
        else lightColorScheme(
            primary = c(accent), onPrimary = c(onAccent), primaryContainer = soft, onPrimaryContainer = c(text),
            background = c(bg), onBackground = c(text), surface = c(surface), onSurface = c(text),
            surfaceVariant = c(raised), onSurfaceVariant = c(muted), surfaceContainer = c(surface), surfaceContainerHigh = c(raised),
            outline = c(line), outlineVariant = c(line), error = c(bad), onError = Color.White,
            secondaryContainer = soft, onSecondaryContainer = c(accent))
    }
}

/** The colours of the app (Settings.look = [id]) and of its icon (docs/design/icon/make_icons.py has the same names).
 *  [trace]: the icon's line, bright on every tile; [glow], [bright]: the middle and the end of the waterfall "in the theme's colour". */
enum class Look(val id: String, val title: String, private val trace: Long, internal val glow: Long, internal val bright: Long, private val tile: Long,
                internal val scope: Long, private val scopeLine: Long, private val scopeFg: Long,
                private val dark: Tones, private val light: Tones) {
    Phosphor("phosphor", "Phosphor", 0x5AFF8C, 0x166C37, 0xDEFFEB, 0x0B1510, 0x020805, 0x143322, 0x9FE8B8,
        Tones(0x070D0A, 0x0D1712, 0x13211A, 0x213629, 0xDCEFE3, 0x87A594, 0x4A6455, 0x5AFF8C, 0x03140A, 0x4BE38A, 0xFFC24A, 0xFF5F57, 0xFF9D3D),
        Tones(0xE9EFEA, 0xFFFFFF, 0xF3F7F4, 0xCBD9CF, 0x0B1D13, 0x4D6A5A, 0x9DB3A5, 0x0B8A43, 0xFFFFFF, 0x11853F, 0xA96800, 0xC42F29, 0xC45C00)),
    XRay("xray", "X-ray", 0x96D6FF, 0x1E5AA8, 0xE6F5FF, 0x091428, 0x02060F, 0x17305A, 0xA9D3F5,
        Tones(0x050A14, 0x0A1424, 0x10203A, 0x1E3558, 0xDDEBFA, 0x86A3C4, 0x47617F, 0x7CC4FF, 0x03111F, 0x4BE3A0, 0xFFC24A, 0xFF6A62, 0xFF9D3D),
        Tones(0xE6EDF5, 0xFFFFFF, 0xF1F6FB, 0xC6D5E6, 0x0A1A2E, 0x4A6480, 0x9BB0C6, 0x1565B5, 0xFFFFFF, 0x11853F, 0xA06200, 0xC42F29, 0xBF5700)),
    Amber("amber", "Amber", 0xFFB840, 0x9A5A0A, 0xFFF3DC, 0x191107, 0x090602, 0x3A2810, 0xF0CF94,
        // (its warning is yellower and "on air" redder than the others': the accent stands between them)
        Tones(0x0E0A05, 0x19120A, 0x241A0F, 0x3D2D18, 0xF6E9D3, 0xB79C74, 0x6E5A3C, 0xFFB840, 0x1C1000, 0x7FDD6A, 0xFFE066, 0xFF6257, 0xFF7F3A),
        Tones(0xF3EDE2, 0xFFFFFF, 0xFAF6EE, 0xDFD2BC, 0x241805, 0x6F5A38, 0xB7A585, 0x955800, 0xFFFFFF, 0x2E7D32, 0x8A6A00, 0xC42F29, 0xC04A00)),
    Plasma("plasma", "Plasma", 0xE28CFF, 0x7A2AA0, 0xFBE8FF, 0x180D20, 0x07030B, 0x35194A, 0xDDB6F2,
        Tones(0x0B0710, 0x150E1E, 0x1F152C, 0x352548, 0xEFE3F8, 0xA892BC, 0x65527A, 0xDD8CFF, 0x1B0526, 0x4BE3A0, 0xFFC24A, 0xFF6070, 0xFF9D3D),
        Tones(0xF0EAF5, 0xFFFFFF, 0xF8F4FB, 0xDACCE6, 0x1D0F29, 0x654F78, 0xB09DC1, 0x8A2FB8, 0xFFFFFF, 0x11853F, 0xA06200, 0xC42F29, 0xBF5700)),
    Graphite("graphite", "Graphite", 0xECF0F4, 0x6C747D, 0xFFFFFF, 0x17191C, 0x050607, 0x2A2E33, 0xD0D5DA,
        Tones(0x0B0C0E, 0x141618, 0x1D2023, 0x32363B, 0xE8EAED, 0x9AA0A8, 0x5A6068, 0xE6EAEE, 0x101214, 0x5FD98F, 0xFFC24A, 0xFF6A62, 0xFF9D3D),
        Tones(0xECEDEF, 0xFFFFFF, 0xF5F6F7, 0xD0D3D7, 0x14171A, 0x565C64, 0xA3A9B0, 0x3A4048, 0xFFFFFF, 0x11853F, 0xA06200, 0xC42F29, 0xBF5700));

    private fun signal(t: Tones): Signal {
        fun c(rgb: Long) = Color(0xFF000000 or rgb)
        return Signal(c(t.ok), c(t.warn), c(t.bad), c(t.air), c(t.faint), c(t.line), c(scope), c(scopeLine), c(scopeFg), c(trace), c(tile))
    }
    private val darkColors by lazy { dark.colors(true) }
    private val lightColors by lazy { light.colors(false) }
    private val darkSignal by lazy { signal(dark) }
    private val lightSignal by lazy { signal(light) }

    /** The mark of this look: its line, its tile. */
    val mark: Pair<Color, Color> get() = darkSignal.phosphor to darkSignal.tile

    /** The window's title bar and the words on it (0xRRGGBB), for the PC's shell, which knows no Material. */
    fun caption(dark: Boolean): Pair<Int, Int> = (if (dark) this.dark else light).let { it.surface.toInt() to it.text.toInt() }

    fun colors(dark: Boolean): ColorScheme = if (dark) darkColors else lightColors
    fun signal(dark: Boolean): Signal = if (dark) darkSignal else lightSignal

    companion object {
        /** An unknown one (a newer app's settings): the first. */
        fun of(id: String): Look = entries.firstOrNull { it.id == id } ?: Phosphor
    }
}

val LocalSignal = staticCompositionLocalOf { Look.Phosphor.signal(true) }

/** Theme choice in Settings: follow the system, or always dark / light. */
enum class ThemeMode { System, Dark, Light }

@Composable
fun PhononTheme(dark: Boolean, look: Look = Look.Phosphor, content: @Composable () -> Unit) {
    androidx.compose.runtime.CompositionLocalProvider(LocalSignal provides look.signal(dark)) {
        MaterialTheme(colorScheme = look.colors(dark), content = content)
    }
}
