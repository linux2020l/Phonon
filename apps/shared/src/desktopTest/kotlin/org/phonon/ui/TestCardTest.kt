package org.phonon.ui

import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** The test card follows the size limit; 4K and 8K are in the list only when asked for. */
class TestCardTest {
    private val t = TxModel
    private val card = UiHooks.testCard
    private val asset = UiHooks.asset
    private val small = byteArrayOf(1)
    private val full = byteArrayOf(2)

    @BeforeTest
    fun setUp() {
        UiHooks.testCard = { small }
        UiHooks.asset = { n -> if (n == "test_card_full.png") full else null }
        t.edit = org.phonon.app.PicEdit(); t.editing = false
        t.image = null
        t.autoCard = true
        t.eggChance = 0.0
    }

    @AfterTest
    fun restore() {
        UiHooks.testCard = card; UiHooks.asset = asset
        t.image = null; t.imageName = ""; t.autoCard = false; t.sizeIdx = -1; t.eggChance = 0.1
        SettingsStore.update { Settings() }
    }

    private fun size(name: String) {
        t.sizeIdx = t.sizes.indexOfFirst { it.first.startsWith(name) }
        t.followCard()
    }

    @Test
    fun fullHdAbove480p() {
        for ((name, want) in listOf("240p" to small, "480p" to small, "720p" to full, "1080p" to full, "360p" to small)) {
            size(name)
            assertEquals(want, t.image, name)
        }
        t.sizeIdx = t.sizes.lastIndex                       // "original"
        t.followCard()
        assertEquals(full, t.image)
    }

    /** The easter egg: with its chance at 1 the small card is a cat picture; Full HD never. */
    @Test
    fun eggReplacesOnlyTheSmallCard() {
        val egg = byteArrayOf(9)
        UiHooks.asset = { n -> when { n.startsWith("egg_") -> egg; n == "test_card_full.png" -> full; else -> null } }
        t.eggChance = 1.0
        size("480p")
        assertEquals(egg, t.image)
        size("1080p")
        assertEquals(full, t.image)
        // the two take turns: two cards in a row are both cats
        UiHooks.asset = { n -> if (n.startsWith("egg_")) n.encodeToByteArray() else null }
        val two = List(2) { t.smallCard()!!.decodeToString() }.toSet()
        assertEquals(setOf("egg_password_cat.jpg", "egg_two_cats.jpg"), two)
        UiHooks.asset = { null }                            // an egg missing: the card itself
        t.image = null; t.imageName = ""
        size("480p")
        assertEquals(small, t.image)
    }

    @Test
    fun aChosenPictureIsNeverReplaced() {
        val own = byteArrayOf(3)
        t.setImage(own, "photo.jpg", crop = false)
        size("1080p")
        assertEquals(own, t.image)
    }

    @Test
    fun bigSizesOnlyWhenAskedFor() {
        fun shown() = t.sizeChoices().map { it.second }.filter { "2K" in it || "4K" in it || "8K" in it }.size
        t.sizeIdx = t.defaultSize
        assertEquals(0, shown())
        SettingsStore.update { it.copy(bigSizes = true) }
        assertEquals(3, shown())
        size("2160p")
        SettingsStore.update { it.copy(bigSizes = false) }
        assertEquals(1, shown(), "the chosen one stays in its list")
        assertEquals(t.sizes.size - 2, t.sizeChoices().size, "2K and 8K hidden, the chosen 4K kept")
    }

    /** An ML modem takes at most 480p: the list offers no more, and a bigger choice shows as
     *  480p while it is the modem (kept for the others; the author, 2026-12-05). */
    @Test
    fun mlModemsOfferUpTo480p() {
        val modem = t.modem
        try {
            size("1080p")
            t.modem = "air-jscc-h16-ml"
            val shorts = t.sizeChoices().map { (i, _) -> t.sizes[i].second.let { (w, h) -> minOf(w, h) } }
            assertTrue(shorts.isNotEmpty() && shorts.all { it <= 480 }, shorts.toString())
            assertEquals(480, t.sizes[t.shownSizeIdx()].second.let { (w, h) -> minOf(w, h) })
            t.modem = "air-16qam"
            assertTrue(t.sizes[t.shownSizeIdx()].first.startsWith("1080p"), "the choice is kept for the other modems")
        } finally { t.modem = modem }
    }
}
