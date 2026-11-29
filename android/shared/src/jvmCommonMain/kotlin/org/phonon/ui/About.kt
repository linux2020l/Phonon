package org.phonon.ui

import androidx.compose.foundation.Canvas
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** The project page (the author's GitHub repository). */
const val PROJECT_URL = "https://github.com/linux2020l/Image-over-audio-transmitter"

/** What Phonon is built with (the author: name the technologies). */
private val BUILT_WITH = listOf(
    "Rust core" to "the whole protocol: own OFDM / MFSK modems, LDPC, fountain codes, SSTV (rustfft)",
    "Kotlin + Compose Multiplatform" to "one UI for Android and the PC",
    "Python reference" to "numpy / scipy: the protocol's specification in code, tests, experiments",
    "WebP · Opus" to "pictures and voice messages",
    "Ed25519 · Argon2id + XChaCha20-Poly1305" to "signatures (legal on amateur bands); optional encryption",
    "cpal · rfd · jni" to "the PC's loopback input, Windows' own file dialogs, the Kotlin ↔ Rust bridge",
)

/**
 * The bottom of Settings: version, author, the GitHub link, what it is built with, and Ferris
 * the Rust crab (drawn here; Ferris is public domain, rustacean.net).
 */
@Composable
fun AboutFooter(about: String) {
    val uri = LocalUriHandler.current
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    Column(Modifier.fillMaxWidth().padding(top = 8.dp, bottom = 16.dp), verticalArrangement = Arrangement.spacedBy(10.dp),
        horizontalAlignment = Alignment.CenterHorizontally) {
        HorizontalDivider()
        Text(about, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
        Text(tr("Pictures, files, text and voice as sound, without internet."), fontSize = 12.sp, color = muted,
            textAlign = TextAlign.Center)
        Text(trf("Author: %s", "Rey.N"), fontSize = 13.sp)
        Row(Modifier.clickable { runCatching { uri.openUri(PROJECT_URL) } }.padding(6.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            GitHubMark(MaterialTheme.colorScheme.onSurface, Modifier.size(20.dp))
            Text(PROJECT_URL.removePrefix("https://"), fontSize = 13.sp, color = MaterialTheme.colorScheme.primary)
        }
        Text(tr("BUILT WITH"), fontSize = 11.sp, fontWeight = FontWeight.SemiBold, color = muted, letterSpacing = 0.8.sp)
        BUILT_WITH.forEach { (what, why) ->
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Text(what, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                Text(tr(why), fontSize = 12.sp, color = muted, textAlign = TextAlign.Center)
            }
        }
        Ferris(Modifier.size(width = 84.dp, height = 56.dp))
        Text(tr("Made with Rust"), fontSize = 12.sp, color = muted)
        Text(tr("Free software: GPL-3.0-or-later. The components keep their own licences (MIT, Apache-2.0, BSD, zlib, OFL)."),
            fontSize = 11.sp, color = muted, textAlign = TextAlign.Center)
    }
}

/** The GitHub mark (Octicons "mark-github", MIT), drawn from its 16 x 16 path. */
@Composable
private fun GitHubMark(color: Color, modifier: Modifier) {
    val path = remember {
        PathParser().parsePathString(
            "M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94" +
            "-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07" +
            "-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27" +
            ".68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95" +
            ".29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0016 8c0-4.42-3.58-8-8-8z").toPath()
    }
    Canvas(modifier) {
        scale(size.minDimension / 16f, pivot = Offset.Zero) { drawPath(path, color) }
    }
}

/** Ferris the crab, simplified: an orange shell, claws, legs, two eyes. */
@Composable
private fun Ferris(modifier: Modifier) {
    val shell = Color(0xFFF74C00)
    val dark = Color(0xFFA52B00)
    Canvas(modifier) {
        val w = size.width
        val h = size.height
        // legs: three a side, under the shell
        for (i in 0..2) {
            val y = h * (0.62f + 0.09f * i)
            drawLine(dark, Offset(w * 0.32f, y - h * 0.05f), Offset(w * (0.16f - 0.03f * i), y + h * 0.08f), w * 0.035f, StrokeCap.Round)
            drawLine(dark, Offset(w * 0.68f, y - h * 0.05f), Offset(w * (0.84f + 0.03f * i), y + h * 0.08f), w * 0.035f, StrokeCap.Round)
        }
        // claws: an arm and a pincer each side
        drawLine(shell, Offset(w * 0.25f, h * 0.5f), Offset(w * 0.11f, h * 0.3f), w * 0.05f, StrokeCap.Round)
        drawLine(shell, Offset(w * 0.75f, h * 0.5f), Offset(w * 0.89f, h * 0.3f), w * 0.05f, StrokeCap.Round)
        drawCircle(shell, w * 0.075f, Offset(w * 0.1f, h * 0.22f))
        drawCircle(shell, w * 0.075f, Offset(w * 0.9f, h * 0.22f))
        // the pincers' gaps
        drawLine(dark, Offset(w * 0.1f, h * 0.22f), Offset(w * 0.04f, h * 0.1f), w * 0.02f, StrokeCap.Round)
        drawLine(dark, Offset(w * 0.9f, h * 0.22f), Offset(w * 0.96f, h * 0.1f), w * 0.02f, StrokeCap.Round)
        // the shell: a wide oval with a scalloped top
        drawOval(shell, Offset(w * 0.2f, h * 0.38f), Size(w * 0.6f, h * 0.42f))
        for (i in 0..4) drawCircle(shell, w * 0.06f, Offset(w * (0.3f + 0.1f * i), h * 0.42f))
        // eyes on short stalks
        listOf(0.43f, 0.57f).forEach { x ->
            drawLine(dark, Offset(w * x, h * 0.45f), Offset(w * x, h * 0.32f), w * 0.02f)
            drawCircle(Color.White, w * 0.04f, Offset(w * x, h * 0.3f))
            drawCircle(Color.Black, w * 0.02f, Offset(w * x, h * 0.3f))
        }
        // a smile
        drawLine(dark, Offset(w * 0.45f, h * 0.62f), Offset(w * 0.55f, h * 0.62f), w * 0.02f, StrokeCap.Round)
    }
}
