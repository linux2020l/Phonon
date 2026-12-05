package org.phonon.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.runComposeUiTest
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import kotlin.test.Test
import kotlin.test.assertEquals

/**
 * Live on the phone 2026-12-05 (run 20, screen recording): when a modem without a pilot
 * started (room-16qam), the upright lamp strip beside the waterfall stood the whole screen
 * high for a moment, pushing the meters and the picture away. The pilot segment shrinks with
 * a weight going to 0, and a Column's intrinsic height divides a child's height by its
 * weight: the status row (IntrinsicSize.Min) asked the strip and got thousands of dp.
 * The row must keep the waterfall's height through the whole animation.
 */
@OptIn(ExperimentalTestApi::class)
class LampStripLayoutTest {
    @Test
    fun thePilotShrinkingDoesNotStretchTheRow() = runComposeUiTest {
        val names = listOf("input", "pilot", "preamble", "header", "data", "picture")
        var merged by mutableStateOf(false)
        mainClock.autoAdvance = false
        setContent {
            androidx.compose.runtime.CompositionLocalProvider(LocalDensity provides Density(1f)) {
                PhononTheme(true) {
                    Row(Modifier.height(IntrinsicSize.Min).testTag("row")) {
                        LampStripOf(Lamps(names.map { "on" }, names, emptySet(), merged), vertical = true,
                            modifier = Modifier.width(84.dp).fillMaxHeight())
                        Box(Modifier.size(200.dp, 140.dp))       // the waterfall
                    }
                }
            }
        }
        mainClock.advanceTimeBy(500)
        fun height() = onNodeWithTag("row").fetchSemanticsNode().size.height
        assertEquals(140, height())
        merged = true
        // every step of the 250 ms animation, the last ones (weight near 0) above all
        for (step in 1..30) {
            mainClock.advanceTimeBy(10)
            assertEquals(140, height(), "the row's height at ${step * 10} ms of the pilot shrinking")
        }
    }
}
