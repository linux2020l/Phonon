package org.phonon.ui

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.runDesktopComposeUiTest
import kotlin.test.Test
import kotlin.test.assertEquals

/** The waterfall's Contrast slider (the author, 2026-12-04): its right end is the MOST contrast. */
@OptIn(ExperimentalTestApi::class)
class ContrastSliderTest {
    @Test
    fun theRightEndIsTheMostContrast() = runDesktopComposeUiTest(1400, 1600) {
        SettingsNav.personal = true
        setContent { PhononTheme(true) { SettingsScreen(true, "test") } }
        val slider = onNode(SemanticsMatcher("the contrast slider") {
            it.config.getOrElseNullable(SemanticsProperties.ProgressBarRangeInfo) { null }?.range == 10f..80f })
        for ((end, range) in listOf(80f to 10, 10f to 80)) {
            slider.performSemanticsAction(SemanticsActions.SetProgress) { it(end) }
            waitForIdle()
            assertEquals(range, SettingsStore.current.waterfallRange)
        }
    }
}
