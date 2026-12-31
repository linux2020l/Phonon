package org.phonon.ui2

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import org.phonon.ui.AppNav
import org.phonon.ui.LinkModel
import org.phonon.ui.NavIcon
import org.phonon.ui.PhononMark
import org.phonon.ui.PhononTheme
import org.phonon.ui.RxModel
import org.phonon.ui.Screen
import org.phonon.ui.SettingsStore
import org.phonon.ui.ThemeMode
import org.phonon.ui.TxModel
import org.phonon.ui.UpdateCheck
import org.phonon.ui.IconBtn
import org.phonon.ui.tr
import org.phonon.ui.trf
import org.phonon.ui.trf

/**
 * UI v2's shell (the mockup's .app): the same screens and AppNav as the current one, in the
 * mockup's look. Kept from the author's decisions: on a wide window (the PC) the tabs sit in
 * the top bar (Windows' own title bar already shows the name), and a phone shows no top bar
 * on Receive (its pixels go to receiving). New: the status pill (Idle / Listening / On air)
 * on the right of the top bar, and the mockup's bottom bar (the current tab's icon on an
 * accent-tinted pill).
 */
@Composable
fun PhononApp2(about: String, theme: ThemeMode, look: org.phonon.ui.Look, onDark: (Boolean) -> Unit,
               content: @Composable (screen: Screen, wide: Boolean) -> Unit) {
    var screen by AppNav::screen
    val dark = when (theme) { ThemeMode.System -> isSystemInDarkTheme(); ThemeMode.Dark -> true; ThemeMode.Light -> false }
    LaunchedEffect(dark, look) { onDark(dark) }
    PhononTheme(dark, look) {
        V2Theme {
            val t = tok()
            Surface(Modifier.fillMaxSize(), color = t.bg) {
                BoxWithConstraints(Modifier.fillMaxSize()) {
                    val wide = maxWidth >= 840.dp
                    Column(Modifier.fillMaxSize()) {
                        if (wide) {
                            TopBar2 { Tabs2(screen) { screen = it } }
                            HorizontalDivider(color = t.line)
                            UpdateLine(about)
                            Box(Modifier.weight(1f).fillMaxSize()) { content(screen, true) }
                        } else {
                            if (screen != Screen.Receive) {
                                TopBar2 {
                                    PhononMark(Modifier.size(30.dp))
                                    Text("Phonon", fontWeight = FontWeight.Bold, fontSize = 18.sp)
                                    // the app's version only (the author, 2026-12-20: the whole
                                    // line squeezed the status pill into a tall column; the
                                    // TX / RX versions are in Settings > About)
                                    Text("v" + about.removePrefix("Phonon ").removePrefix("v").substringBefore(' '),
                                        style = monoStyle(11, color = t.muted), maxLines = 1,
                                        overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                                        modifier = Modifier.weight(1f, fill = false))
                                }
                                HorizontalDivider(color = t.line)
                            }
                            UpdateLine(about)
                            Box(Modifier.weight(1f).fillMaxWidth()) { content(screen, false) }
                            HorizontalDivider(color = t.line)
                            BottomBar2(screen) { screen = it }
                        }
                    }
                }
            }
        }
    }
}

/** "Phonon X is available", with the download and an x until tomorrow (UpdateCheck.offer; DECISIONS I9). Not while anything is sent,
 *  received or a link is there: it comes [CALM_MS] after that. */
@Composable
internal fun UpdateLine(about: String) {
    val current = remember(about) { UpdateCheck.currentVersion(about) } ?: return
    val r = (if (SettingsStore.ready) UpdateCheck.offer(SettingsStore.current, current, UpdateCheck.today()) else null) ?: return
    // (the receiver's status changes many times a second: only its yes or no redraws)
    val quiet by remember { derivedStateOf { TxModel.speakerFree && LinkModel.view.state == "idle" && !RxModel.receiving } }
    var calm by remember { mutableStateOf(quiet) }
    LaunchedEffect(quiet) { if (quiet) delay(CALM_MS); calm = quiet }
    if (!calm || !quiet) return
    val t = tok()
    val uri = LocalUriHandler.current
    Row(Modifier.fillMaxWidth().background(t.accentSoft).padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Icon2(Ico.Save, Modifier.size(16.dp), t.accent)
        Text(trf("Phonon %s is available", r.version), Modifier.weight(1f), color = t.fg, fontSize = 13.sp, maxLines = 1,
            overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
        Text(tr("Download"), Modifier.clip(RoundedCornerShape(8.dp)).clickable { runCatching { uri.openUri(r.download ?: r.url) } }
            .padding(horizontal = 10.dp, vertical = 10.dp), color = t.accent, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
        IconBtn(Ico.Close, tr("Hide until tomorrow")) { SettingsStore.update { it.copy(updateHidden = UpdateCheck.today()) } }
    }
    HorizontalDivider(color = t.line)
}

private const val CALM_MS = 3000L

/** The top bar: what [left] holds, then the status pill on the right. */
@Composable
private fun TopBar2(left: @Composable () -> Unit) {
    val t = tok()
    Row(Modifier.fillMaxWidth().background(t.surface).padding(horizontal = 16.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        // (all the room but the pill's: with a spacer beside it, a version's text that may shrink left the pill amid the bar)
        Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) { left() }
        StatusPill()
    }
}

/** The tabs in a wide window's top bar: the icon on a tinted pill + the name. */
@Composable
private fun Tabs2(current: Screen, onSelect: (Screen) -> Unit) {
    val t = tok()
    Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
        Screen.entries.forEach { s ->
            val sel = s == current
            Row(Modifier.clip(RoundedCornerShape(12.dp)).clickable { onSelect(s) }.padding(horizontal = 8.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                NavPill(s, sel)
                Text(tr(s.title), color = if (sel) t.fg else t.muted, fontSize = 14.sp,
                    fontWeight = if (sel) FontWeight.SemiBold else FontWeight.Normal)
            }
        }
    }
}

/** The phone's bottom bar (nav.nav): icon on a pill, the name under it. */
@Composable
private fun BottomBar2(current: Screen, onSelect: (Screen) -> Unit) {
    val t = tok()
    Row(Modifier.fillMaxWidth().background(t.surface).windowInsetsPadding(WindowInsets.navigationBars)) {
        Screen.entries.forEach { s ->
            val sel = s == current
            Column(Modifier.weight(1f).heightIn(min = 60.dp).clickable { onSelect(s) }.padding(top = 8.dp, bottom = 10.dp),
                horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(3.dp)) {
                NavPill(s, sel)
                // a long name ("Налаштування") gets a smaller size and no room between its letters,
                // else it touched the screen's edge
                val name = tr(s.title)
                Text(name, Modifier.padding(horizontal = 2.dp).shrinkToFit(), fontSize = if (name.length > 9) 10.5.sp else 12.sp,
                    letterSpacing = if (name.length > 9) 0.sp else androidx.compose.ui.unit.TextUnit.Unspecified, color = if (sel) t.fg else t.muted,
                    fontWeight = if (sel) FontWeight.SemiBold else FontWeight.Normal, maxLines = 1, softWrap = false)
            }
        }
    }
}

/** A tab's icon (the current UI's, approved by the author) on the accent-soft pill when chosen. */
@Composable
private fun NavPill(s: Screen, sel: Boolean) {
    val t = tok()
    Box(Modifier.clip(CircleShape).background(if (sel) t.accentSoft else Color.Transparent)
        .padding(horizontal = 14.dp, vertical = 3.dp)) {
        CompositionLocalProvider(LocalContentColor provides if (sel) t.accent else t.muted) { NavIcon(s) }
    }
}
