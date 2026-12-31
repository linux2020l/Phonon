package org.phonon.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import org.phonon.app.AppLog
import org.phonon.app.Jobs
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL

/**
 * The update check (DECISIONS I9): once a day at the start, in the background, ask GitHub
 * for the newest release; a newer version than this one becomes a system notification (the
 * PC: a Windows notification through the tray icon; Android: a notification) whose click
 * opens this platform's installer from the release (Phonon-X.apk / Phonon-X.msi) in the
 * browser, or the release page when the release has none (the author, 2026-12-14: one tap,
 * no risk). The app itself downloads and installs nothing: the browser downloads, the user
 * installs.
 *
 * Only after the user said yes once ([Settings.updateAsked], the first-start question
 * [UpdateAsk]), and only while the switch [Settings.updateCheck] is on: each check shows
 * GitHub the user's IP address.
 *
 * The logic ([parse], [newer], [run], [due]) is plain functions, so desktopTest checks it
 * with [fetch] replaced; no test touches the network.
 */
object UpdateCheck {
    const val API = "https://api.github.com/repos/linux2020l/Phonon/releases/latest"
    /** A release page must be under this: a link from the answer never goes anywhere else. */
    const val RELEASES = "$PROJECT_URL/releases/"
    const val TIMEOUT_MS = 5_000
    /** The answer's cap (RULES 1: a size from outside is capped): a release's JSON is a few KB. */
    const val MAX_BYTES = 64 * 1024
    const val DAY_MS = 24L * 3600 * 1000

    /** A release newer than this app: its version ("0.4.0", digits only), its page and this
     *  platform's installer in it (null: none attached). */
    @kotlinx.serialization.Serializable
    data class Release(val version: String, val url: String, val download: String? = null)

    /** The one address an installer may have: this project's release download of exactly
     *  the file this version and platform should be. A link from the answer is taken only
     *  when it equals this, character for character. */
    fun expectedDownload(tag: String, version: String, ext: String) =
        "${RELEASES}download/$tag/Phonon-$version.$ext"

    /** What one check found. */
    sealed class Outcome {
        data class Newer(val release: Release) : Outcome()
        /** This version is the newest (or GitHub has no release yet). */
        object Latest : Outcome()
        /** No answer (no network, timeout, an error page, a broken answer): try another day. */
        data class NoAnswer(val why: String) : Outcome()
    }

    /** The network: the body of a GET, or null when there is no such page (404: no release
     *  yet). Throws on no network / timeout / another error. Replaced in tests. */
    var fetch: (String) -> String? = ::httpGet

    /** This app's version from the core's About line ("Phonon v0.3.1 · TX-9 · RX-16");
     *  null when the core is not loaded (then there is nothing to compare). */
    fun currentVersion(about: String): String? =
        Regex("""^Phonon v(\d{1,4}\.\d{1,4}\.\d{1,4})\b""").find(about)?.groupValues?.get(1)

    /** "v1.2.3" or "1.2.3" as three numbers; anything else (a pre-release suffix, letters,
     *  huge numbers) is null: such a tag is never offered. */
    fun parseVersion(tag: String): List<Int>? =
        Regex("""^v?(\d{1,4})\.(\d{1,4})\.(\d{1,4})$""").find(tag.trim())?.groupValues?.drop(1)?.map { it.toInt() }

    /** Whether version [a] is newer than [b] (both as [parseVersion] reads them). Compared
     *  as numbers, not as text: 0.10.0 is newer than 0.9.9. */
    fun newer(a: String, b: String): Boolean {
        val x = parseVersion(a) ?: return false
        val y = parseVersion(b) ?: return false
        for (i in 0..2) if (x[i] != y[i]) return x[i] > y[i]
        return false
    }

    private val json = Json { ignoreUnknownKeys = true }

    /** GitHub's answer for the latest release -> its version and page; null when the answer
     *  is broken, a draft or pre-release, its tag is not a plain version, or its link points
     *  outside this project's releases. */
    fun parse(body: String, ext: String = org.phonon.app.updateFileExt()): Release? = runCatching {
        val o = json.parseToJsonElement(body) as? JsonObject ?: return null
        fun str(k: String) = (o[k] as? JsonPrimitive)?.takeIf { it.isString }?.content
        fun flag(k: String) = (o[k] as? JsonPrimitive)?.booleanOrNull ?: false
        if (flag("draft") || flag("prerelease")) return null
        val tag = str("tag_name") ?: return null
        val v = parseVersion(tag) ?: return null
        val url = str("html_url") ?: return null
        if (!url.startsWith(RELEASES) || ".." in url || url.any { it.isWhitespace() }) return null
        val version = v.joinToString(".")
        // this platform's installer: only the exact expected address (any other is ignored,
        // and then the release page is offered)
        val want = expectedDownload(tag, version, ext)
        val download = (o["assets"] as? JsonArray)?.firstNotNullOfOrNull { a ->
            ((a as? JsonObject)?.get("browser_download_url") as? JsonPrimitive)?.takeIf { it.isString }?.content
                ?.takeIf { it == want }
        }
        Release(version, url, download)
    }.getOrNull()

    /** One check against [current] (this app's version). Blocking: on a worker thread. */
    fun run(current: String): Outcome {
        val body = try {
            fetch(API) ?: return Outcome.Latest                   // 404: no release yet
        } catch (e: Exception) {
            return Outcome.NoAnswer(e.javaClass.simpleName + (e.message?.let { ": $it" } ?: ""))
        }
        val r = parse(body) ?: return Outcome.NoAnswer("unexpected answer")
        return if (newer(r.version, current)) Outcome.Newer(r) else Outcome.Latest
    }

    /** Whether the start-up check is due: the user said yes, the switch is on, and the last
     *  answer is a day old (a clock set back also counts as due). */
    fun due(s: Settings, now: Long): Boolean =
        s.updateAsked && s.updateCheck && (now - s.updateCheckedAt >= DAY_MS || now < s.updateCheckedAt)

    /** The newer version the line under the top bar tells of ([UpdateLine]), null: none. Every day until the app is updated or the
     *  switch is off; closed by the user, not before [today] is over. */
    fun offer(s: Settings, current: String, today: Long): Release? = s.updateOffer?.takeIf {
        s.updateCheck && s.updateHidden != today && newer(it.version, current) && it.url.startsWith(RELEASES) && it.download?.startsWith(RELEASES) != false }

    /** Days since 1970 by the clock of this place (java.time would need Android 8). */
    fun today(now: Long = System.currentTimeMillis()): Long = Math.floorDiv(now + java.util.TimeZone.getDefault().getOffset(now), DAY_MS)

    /** A GET with the timeouts and the cap; null for 404. Throws on anything else. */
    private fun httpGet(url: String): String? {
        val c = URL(url).openConnection() as HttpURLConnection
        try {
            c.connectTimeout = TIMEOUT_MS
            c.readTimeout = TIMEOUT_MS
            c.instanceFollowRedirects = true
            c.setRequestProperty("Accept", "application/vnd.github+json")
            c.setRequestProperty("User-Agent", "Phonon")          // GitHub refuses a request without one
            val code = c.responseCode
            if (code == 404) return null
            if (code != 200) throw IOException("HTTP $code")
            return c.inputStream.use { readCapped(it, MAX_BYTES) }
        } finally {
            c.disconnect()
        }
    }

    /** The whole stream as UTF-8 text, or an IOException past [max] bytes. */
    fun readCapped(input: InputStream, max: Int): String {
        val out = java.io.ByteArrayOutputStream()
        val buf = ByteArray(8192)
        while (true) {
            val n = input.read(buf)
            if (n < 0) break
            if (out.size() + n > max) throw IOException("answer over $max bytes")
            out.write(buf, 0, n)
        }
        return out.toString(Charsets.UTF_8.name())
    }

    // ---- the app's side: one check at a time, its result on the UI thread ----

    private val ui = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    /** Settings' "Check now": running, then its result as a line (and the release, if newer). */
    var checking by mutableStateOf(false)
        private set
    var status by mutableStateOf("")
        private set
    var found by mutableStateOf<Release?>(null)
        private set

    /** At the start (Screens, once the settings are loaded): check if [due]. A newer version
     *  is notified once per version ([Settings.updateNotified]). */
    fun atStart(about: String) {
        if (org.phonon.app.isDevBuild()) return      // a test build: "Check now" still works
        val current = currentVersion(about) ?: return
        if (checking || !due(SettingsStore.current, System.currentTimeMillis())) return
        start(current, manual = false)
    }

    /** Settings' "Check now": always checks (the switch need not be on), says the result. */
    fun now(about: String) {
        val current = currentVersion(about) ?: run { status = tr("The version of this app is not known."); return }
        if (checking) return
        start(current, manual = true)
    }

    private fun start(current: String, manual: Boolean) {
        checking = true
        if (manual) status = tr("Checking…")
        val ok = Jobs.submit("update check") {
            val r = run(current)
            ui.launch { done(r, manual) }
        }
        if (!ok) { checking = false; if (manual) status = tr("Busy, try again") }
    }

    /** On the UI thread. */
    private fun done(r: Outcome, manual: Boolean) {
        checking = false
        val now = System.currentTimeMillis()
        when (r) {
            is Outcome.NoAnswer -> {
                // no network is normal (a field station): logged, retried at the next start
                AppLog.event("update check: no answer (${r.why})")
                if (manual) status = tr("No answer from GitHub (no internet?).")
            }
            Outcome.Latest -> {
                AppLog.event("update check: up to date")
                SettingsStore.update { it.copy(updateCheckedAt = now, updateOffer = null) }
                found = null
                if (manual) status = tr("This is the newest version.")
            }
            is Outcome.Newer -> {
                AppLog.event("update check: ${r.release.version} available")
                SettingsStore.update { it.copy(updateCheckedAt = now, updateOffer = r.release) }
                found = r.release
                if (manual) status = trf("Phonon %s is available.", r.release.version)
                // the automatic check notifies once per version; the platform says whether it
                // could show it (Android without the notification permission: not), else the
                // next day's check tries again
                else if (SettingsStore.current.updateNotified != r.release.version &&
                    UiHooks.updateFound(trf("Phonon %s is available", r.release.version),
                        r.release.download?.let { trf("Download %s from GitHub", it.substringAfterLast('/')) }
                            ?: tr("Open the release page on GitHub"),
                        r.release.download ?: r.release.url))
                    SettingsStore.update { it.copy(updateNotified = r.release.version) }
            }
        }
    }
}
