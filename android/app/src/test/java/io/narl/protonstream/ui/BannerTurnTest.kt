package io.narl.protonstream.ui

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.test.core.app.ApplicationProvider
import androidx.work.testing.WorkManagerTestInitHelper
import io.narl.protonstream.episodeRecord
import io.narl.protonstream.titleRecord
import io.narl.protonstream.ui.theme.AppearanceState
import io.narl.protonstream.ui.theme.ProtonFallback
import io.narl.protonstream.ui.theme.ProtonStreamTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** The banner at the top of the phone's library, and when it turns by itself. */
@RunWith(RobolectricTestRunner::class)
class BannerTurnTest {
    @get:Rule val compose = createComposeRule()

    @Before
    fun setUp() {
        WorkManagerTestInitHelper.initializeTestWorkManager(ApplicationProvider.getApplicationContext())
        AppearanceState.apply(ProtonFallback)
    }

    @Test
    fun `the banner turns to its next title while the app is in front`() {
        val (before, after) = turn(behind = false)
        assertNotEquals(before, after)
    }

    @Test
    fun `the banner holds its title while the app is not in front`() {
        val (before, after) = turn(behind = true)
        assertEquals(before, after)
    }

    /** The banner's title, then its title once a hold and a turn have passed. */
    private fun turn(behind: Boolean): Pair<List<String>, List<String>> {
        val titles = NAMES.map { titleRecord(it, episodeRecord("e$it"), backdropUrl = "https://example.invalid/$it.jpg") }
        val state = ScreenshotTest.LIBRARY.copy(
            titles = titles,
            arrangement = ScreenshotTest.LIBRARY.arrangement!!.copy(tiles = emptyList(), shelves = emptyList()),
        )
        compose.mainClock.autoAdvance = false
        compose.setContent {
            val owner = if (behind) Stopped() else LocalLifecycleOwner.current
            CompositionLocalProvider(LocalArtworkLoading provides false, LocalLifecycleOwner provides owner) {
                ProtonStreamTheme {
                    LibraryScreen(state, {}, { _, _ -> }, {}, {}, { _, _ -> }, { _, _ -> }, PaddingValues())
                }
            }
        }
        compose.mainClock.advanceTimeBy(1_000)
        val before = shown()
        assertEquals(1, before.size)
        compose.mainClock.advanceTimeBy(12_000)
        return before to shown()
    }

    private fun shown(): List<String> = NAMES.filter {
        compose.onAllNodesWithText(it).fetchSemanticsNodes().isNotEmpty()
    }

    /** An app that is running but not in front, as behind another app or the lock screen. */
    private class Stopped : LifecycleOwner {
        override val lifecycle = LifecycleRegistry.createUnsafe(this).apply { currentState = Lifecycle.State.CREATED }
    }

    private companion object {
        val NAMES = listOf("Alpha", "Beta")
    }
}
