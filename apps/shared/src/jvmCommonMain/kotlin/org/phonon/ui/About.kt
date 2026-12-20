package org.phonon.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.material3.OutlinedButton
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.foundation.Image
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import org.phonon.app.PlatformImages
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** The project page (the author's GitHub repository). */
const val PROJECT_URL = "https://github.com/linux2020l/Phonon"

/** What Phonon is built with (the author: name the technologies). */
private val BUILT_WITH = listOf(
    "Rust core" to "the whole protocol: own OFDM / MFSK modems, LDPC, fountain codes, SSTV (rustfft)",
    "Kotlin + Compose Multiplatform" to "one UI for Android and the PC",
    "Haze" to "the blur behind the phone's bottom bar (Apache-2.0)",
    "Python" to "the lab: channel simulator, sweeps, experiments, the format check (numpy / scipy)",
    "WebP · Opus" to "pictures and voice messages",
    "Ed25519 · Argon2id + XChaCha20-Poly1305" to "signatures (legal on amateur bands); optional encryption",
    "cpal · rfd · jni" to "the PC's loopback input, Windows' own file dialogs, the Kotlin ↔ Rust bridge",
    "IBM Plex Sans · Mono" to "the typeface of the new interface (SIL OFL 1.1)",
)

/**
 * The bottom of Settings: version, author, the GitHub link, what it is built with, and Ferris
 * the Rust crab (apps/brand: rustacean.net, public domain).
 */
@Composable
fun AboutFooter(about: String) {
    val uri = LocalUriHandler.current
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    var report by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxWidth().padding(top = 8.dp, bottom = 16.dp), verticalArrangement = Arrangement.spacedBy(10.dp),
        horizontalAlignment = Alignment.CenterHorizontally) {
        HorizontalDivider()
        Text(about, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
        Text(tr("Pictures, files, text and voice as sound, without internet."), fontSize = 12.sp, color = muted,
            textAlign = TextAlign.Center)
        Text(trf("Author: %s", "Rey.N"), fontSize = 13.sp)
        // system requirements (README "System requirements"; minSdk 24, arm64 / x64 builds)
        Text(tr("Needs Windows 10 / 11 (64-bit) or Android 7.0+ (64-bit ARM), a microphone and a speaker."),
            fontSize = 11.sp, color = muted, textAlign = TextAlign.Center)
        Row(Modifier.clickable { runCatching { uri.openUri(PROJECT_URL) } }.padding(6.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            GitHubMark(MaterialTheme.colorScheme.onSurface, Modifier.size(20.dp))
            Text(PROJECT_URL.removePrefix("https://"), fontSize = 13.sp, color = MaterialTheme.colorScheme.primary)
        }
        // a beta asks for reports (the author, 2026-12-05); the button opens ReportDialog
        if (isBeta(about)) Text(tr("Beta: bugs are expected and the interface is not optimised yet. Please report what goes wrong."),
            fontSize = 12.sp, color = muted, textAlign = TextAlign.Center)
        AppOutlinedButton({ report = true }) { Text(tr("Report a problem")) }
        if (report) ReportDialog(about) { report = false }
        Text(tr("BUILT WITH"), fontSize = 11.sp, fontWeight = FontWeight.SemiBold, color = muted, letterSpacing = 0.8.sp)
        BUILT_WITH.forEach { (what, why) ->
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Text(what, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                Text(tr(why), fontSize = 12.sp, color = muted, textAlign = TextAlign.Center)
            }
        }
        Ferris(Modifier.size(width = 120.dp, height = 80.dp))
        Text(tr("Made with Rust"), fontSize = 12.sp, color = muted)
        Text(tr("Free software: Apache-2.0. The components keep their own licences (MIT, Apache-2.0, BSD, zlib, OFL)."),
            fontSize = 11.sp, color = muted, textAlign = TextAlign.Center)
        Text(tr("AV1 pictures: rav1e (encoder) and dav1d (decoder, VideoLAN), BSD-2."),
            fontSize = 11.sp, color = muted, textAlign = TextAlign.Center)
    }
}

/** A bundled image (apps/brand) as a bitmap, decoded once. */
@Composable
private fun brand(name: String): ImageBitmap? = remember(name) {
    UiHooks.asset(name)?.let { b -> runCatching { PlatformImages.decode(b)?.let { PlatformImages.imageBitmap(it) } }.getOrNull() }
}

/** The GitHub mark (github.com/logos; an alpha mask, drawn in the theme's text colour). */
@Composable
private fun GitHubMark(color: Color, modifier: Modifier) {
    brand("github_mark.png")?.let { Image(it, "GitHub", modifier, colorFilter = ColorFilter.tint(color)) }
}

/** Ferris the Rust crab (rustacean.net, public domain). */
@Composable
private fun Ferris(modifier: Modifier) {
    brand("ferris.png")?.let { Image(it, "Ferris, the Rust crab", modifier, contentScale = ContentScale.Fit) }
}
