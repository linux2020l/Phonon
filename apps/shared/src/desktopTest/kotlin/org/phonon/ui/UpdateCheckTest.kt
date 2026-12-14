package org.phonon.ui

import java.io.IOException
import java.net.UnknownHostException
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** The update check's logic (UpdateCheck, DECISIONS I9) with the network faked: no test
 *  here touches GitHub. */
class UpdateCheckTest {
    private val realFetch = UpdateCheck.fetch

    @AfterTest
    fun tearDown() { UpdateCheck.fetch = realFetch }

    private fun answer(tag: String, url: String = "https://github.com/linux2020l/Phonon/releases/tag/$tag",
                       draft: Boolean = false, pre: Boolean = false, assets: List<String> = emptyList()) =
        """{"tag_name":"$tag","html_url":"$url","draft":$draft,"prerelease":$pre,"name":"x","assets":[""" +
            assets.joinToString(",") { """{"name":"${it.substringAfterLast('/')}","browser_download_url":"$it"}""" } + "]}"

    @Test
    fun versionsCompareAsNumbers() {
        assertEquals("0.3.1", UpdateCheck.currentVersion("Phonon v0.3.1 · TX-9 · RX-16"))
        assertNull(UpdateCheck.currentVersion("Phonon (core not loaded: x)"))
        assertNull(UpdateCheck.currentVersion("monkey"))
        assertTrue(UpdateCheck.newer("v0.3.2", "0.3.1"))
        assertTrue(UpdateCheck.newer("0.10.0", "0.9.9"))        // not as text
        assertTrue(UpdateCheck.newer("1.0.0", "0.99.99"))
        assertFalse(UpdateCheck.newer("v0.3.1", "0.3.1"))       // the same
        assertFalse(UpdateCheck.newer("0.3.0", "0.3.1"))        // older
        assertFalse(UpdateCheck.newer("v0.4.0-rc1", "0.3.1"))   // not a plain version: never offered
        assertFalse(UpdateCheck.newer("latest", "0.3.1"))
        assertNull(UpdateCheck.parseVersion("99999.0.0"))       // absurd numbers too
    }

    @Test
    fun onlyAPlainReleaseOfThisProjectIsTaken() {
        assertEquals(UpdateCheck.Release("0.4.0", "https://github.com/linux2020l/Phonon/releases/tag/v0.4.0"),
            UpdateCheck.parse(answer("v0.4.0")))
        assertNull(UpdateCheck.parse(answer("v0.4.0", draft = true)))
        assertNull(UpdateCheck.parse(answer("v0.4.0", pre = true)))
        // a link anywhere else is never opened
        assertNull(UpdateCheck.parse(answer("v0.4.0", url = "https://evil.example/releases/v0.4.0")))
        assertNull(UpdateCheck.parse(answer("v0.4.0", url = "https://github.com/linux2020l/Phonon.evil/releases/x")))
        assertNull(UpdateCheck.parse(answer("v0.4.0", url = "https://github.com/linux2020l/Phonon/releases/x y")))
        // broken answers
        assertNull(UpdateCheck.parse("not json"))
        assertNull(UpdateCheck.parse("[]"))
        assertNull(UpdateCheck.parse("""{"message":"API rate limit exceeded"}"""))
        assertNull(UpdateCheck.parse("""{"tag_name":4,"html_url":"https://github.com/linux2020l/Phonon/releases/x"}"""))
    }

    /** The installer link (the author, 2026-12-14): only this project's download of exactly
     *  Phonon-VERSION.EXT for this tag; anything else leaves the release page only. */
    @Test
    fun onlyTheExpectedInstallerIsOffered() {
        val dl = "https://github.com/linux2020l/Phonon/releases/download/v0.4.1/"
        val all = listOf(dl + "Phonon-0.4.1.apk", dl + "Phonon-0.4.1.msi", dl + "SHA256SUMS.txt")
        assertEquals(dl + "Phonon-0.4.1.apk", UpdateCheck.parse(answer("v0.4.1", assets = all), "apk")?.download)
        assertEquals(dl + "Phonon-0.4.1.msi", UpdateCheck.parse(answer("v0.4.1", assets = all), "msi")?.download)
        // not attached: the page only
        val pageOnly = UpdateCheck.parse(answer("v0.4.1", assets = listOf(dl + "Phonon-0.4.1.msi")), "apk")!!
        assertNull(pageOnly.download)
        assertEquals("https://github.com/linux2020l/Phonon/releases/tag/v0.4.1", pageOnly.url)
        // anything but the exact address is ignored
        for (bad in listOf(
            "https://evil.example/linux2020l/Phonon/releases/download/v0.4.1/Phonon-0.4.1.apk",
            "https://github.com/linux2020l/Phonon.evil/releases/download/v0.4.1/Phonon-0.4.1.apk",
            "https://github.com/other/Phonon/releases/download/v0.4.1/Phonon-0.4.1.apk",
            dl + "Phonon-0.4.0.apk",                    // another version's file
            dl.replace("v0.4.1", "v0.4.0") + "Phonon-0.4.1.apk",   // another tag
            dl + "Phonon-0.4.1.apk.exe",
            dl + "../v0.4.1/Phonon-0.4.1.apk",
            "http://github.com/linux2020l/Phonon/releases/download/v0.4.1/Phonon-0.4.1.apk",
        )) assertNull(UpdateCheck.parse(answer("v0.4.1", assets = listOf(bad)), "apk")?.download, bad)
    }

    @Test
    fun aCheckSaysNewerLatestOrNoAnswer() {
        var asked = ""
        UpdateCheck.fetch = { url -> asked = url; answer("v0.4.0") }
        val r = UpdateCheck.run("0.3.1")
        assertEquals(UpdateCheck.API, asked)
        assertIs<UpdateCheck.Outcome.Newer>(r)
        assertEquals("0.4.0", r.release.version)
        assertEquals(UpdateCheck.Outcome.Latest, UpdateCheck.run("0.4.0"))
        assertEquals(UpdateCheck.Outcome.Latest, UpdateCheck.run("0.5.0"))     // a build newer than the release
        UpdateCheck.fetch = { null }                                           // 404: no release yet
        assertEquals(UpdateCheck.Outcome.Latest, UpdateCheck.run("0.3.1"))
        UpdateCheck.fetch = { throw UnknownHostException("api.github.com") }   // no network
        assertIs<UpdateCheck.Outcome.NoAnswer>(UpdateCheck.run("0.3.1"))
        UpdateCheck.fetch = { "<html>busy</html>" }
        assertIs<UpdateCheck.Outcome.NoAnswer>(UpdateCheck.run("0.3.1"))
    }

    @Test
    fun theAnswerIsCapped() {
        val ok = ByteArray(UpdateCheck.MAX_BYTES) { 'a'.code.toByte() }
        assertEquals(UpdateCheck.MAX_BYTES, UpdateCheck.readCapped(ok.inputStream(), UpdateCheck.MAX_BYTES).length)
        val big = ByteArray(UpdateCheck.MAX_BYTES + 1)
        assertFailsWith<IOException> { UpdateCheck.readCapped(big.inputStream(), UpdateCheck.MAX_BYTES) }
    }

    @Test
    fun onceADayOnlyAfterAYes() {
        val day = UpdateCheck.DAY_MS
        val now = 100 * day
        val yes = Settings(updateAsked = true, updateCheck = true, updateCheckedAt = now - day)
        assertTrue(UpdateCheck.due(yes, now))
        assertFalse(UpdateCheck.due(yes.copy(updateAsked = false), now))         // never before the question
        assertFalse(UpdateCheck.due(yes.copy(updateCheck = false), now))         // switched off
        assertFalse(UpdateCheck.due(yes.copy(updateCheckedAt = now - day / 2), now))   // checked today
        assertTrue(UpdateCheck.due(yes.copy(updateCheckedAt = now + day), now))  // the clock went back
        assertTrue(Settings().updateCheck)                                       // on by default...
        assertFalse(Settings().updateAsked)                                      // ...but asked first
    }
}
