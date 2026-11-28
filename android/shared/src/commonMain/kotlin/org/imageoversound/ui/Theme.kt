package org.imageoversound.ui

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color

/**
 * Phonon's colours (docs/design/mockup/phonon_ui.html, the :root tokens): phosphor green on
 * dark, from the icon. Material 3 roles carry the surfaces and the accent; [Signal] carries
 * what Material has no role for: status (ok / warn / bad), "on air", and the scope surfaces
 * (waterfall, picture) that stay dark in both themes.
 */
@Immutable
data class Signal(
    val ok: Color, val warn: Color, val bad: Color, val air: Color,
    val faint: Color, val line: Color,
    val scope: Color = Color(0xFF020805), val scopeLine: Color = Color(0xFF143322),
    val scopeFg: Color = Color(0xFF9FE8B8), val phosphor: Color = Color(0xFF5AFF8C),
)

private val DarkSignal = Signal(
    ok = Color(0xFF4BE38A), warn = Color(0xFFFFC24A), bad = Color(0xFFFF5F57), air = Color(0xFFFF9D3D),
    faint = Color(0xFF4A6455), line = Color(0xFF213629))
private val LightSignal = Signal(
    ok = Color(0xFF11853F), warn = Color(0xFFA96800), bad = Color(0xFFC42F29), air = Color(0xFFC45C00),
    faint = Color(0xFF9DB3A5), line = Color(0xFFCBD9CF))

private val DarkColors: ColorScheme = darkColorScheme(
    primary = Color(0xFF5AFF8C), onPrimary = Color(0xFF03140A),
    primaryContainer = Color(0x1F5AFF8C), onPrimaryContainer = Color(0xFFDCEFE3),
    background = Color(0xFF070D0A), onBackground = Color(0xFFDCEFE3),
    surface = Color(0xFF0D1712), onSurface = Color(0xFFDCEFE3),
    surfaceVariant = Color(0xFF13211A), onSurfaceVariant = Color(0xFF87A594),
    surfaceContainer = Color(0xFF0D1712), surfaceContainerHigh = Color(0xFF13211A),
    outline = Color(0xFF213629), outlineVariant = Color(0xFF213629),
    error = Color(0xFFFF5F57), onError = Color(0xFF1A0303),
    secondaryContainer = Color(0x1F5AFF8C), onSecondaryContainer = Color(0xFF5AFF8C),
)
private val LightColors: ColorScheme = lightColorScheme(
    primary = Color(0xFF0B8A43), onPrimary = Color.White,
    primaryContainer = Color(0x1A0B8A43), onPrimaryContainer = Color(0xFF0B1D13),
    background = Color(0xFFE9EFEA), onBackground = Color(0xFF0B1D13),
    surface = Color.White, onSurface = Color(0xFF0B1D13),
    surfaceVariant = Color(0xFFF3F7F4), onSurfaceVariant = Color(0xFF4D6A5A),
    surfaceContainer = Color.White, surfaceContainerHigh = Color(0xFFF3F7F4),
    outline = Color(0xFFCBD9CF), outlineVariant = Color(0xFFCBD9CF),
    error = Color(0xFFC42F29), onError = Color.White,
    secondaryContainer = Color(0x1A0B8A43), onSecondaryContainer = Color(0xFF0B8A43),
)

val LocalSignal = staticCompositionLocalOf { DarkSignal }

/** Theme choice in Keys & Settings: follow the system, or always dark / light. */
enum class ThemeMode { System, Dark, Light }

@Composable
fun PhononTheme(dark: Boolean, content: @Composable () -> Unit) {
    androidx.compose.runtime.CompositionLocalProvider(LocalSignal provides if (dark) DarkSignal else LightSignal) {
        MaterialTheme(colorScheme = if (dark) DarkColors else LightColors, content = content)
    }
}
