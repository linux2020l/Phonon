package org.phonon.ui

import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals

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
    }

    @AfterTest
    fun restore() {
        UiHooks.testCard = card; UiHooks.asset = asset
        t.image = null; t.imageName = ""; t.autoCard = false; t.sizeIdx = -1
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
}
