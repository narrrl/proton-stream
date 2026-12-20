package io.narl.protonstream.ui

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import androidx.test.core.app.ApplicationProvider
import androidx.work.testing.WorkManagerTestInitHelper
import io.narl.protonstream.ui.theme.AppearanceState
import io.narl.protonstream.ui.theme.ProtonFallback
import io.narl.protonstream.ui.theme.ProtonStreamTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.pstr_android.LibraryFilter

/** The phone library's first screen: what is in reach without a scroll. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LibraryHomeTest {
    @get:Rule val compose = createComposeRule()

    @Before
    fun setUp() {
        WorkManagerTestInitHelper.initializeTestWorkManager(ApplicationProvider.getApplicationContext())
        AppearanceState.apply(ProtonFallback)
    }

    @Test
    @Config(qualifiers = "w360dp-h640dp-xhdpi")
    fun `a small phone opens with the whole continue watching card above the bottom bar`() {
        val bottomBar = 80.dp
        compose.setContent {
            ProtonStreamTheme {
                CompositionLocalProvider(LocalArtworkLoading provides false) {
                    Surface(color = MaterialTheme.colorScheme.background) {
                        LibraryScreen(
                            ScreenshotTest.MATCHED, {}, { _, _ -> }, {}, {}, { _, _ -> }, { _, _ -> },
                            PaddingValues(bottom = bottomBar),
                        )
                    }
                }
            }
        }
        compose.waitForIdle()
        val root = compose.onRoot().getBoundsInRoot()
        // The card's caption, its last line: the card is whole when that is.
        val card = compose.onNodeWithText("S02E01 · ", substring = true, useUnmergedTree = true)
        // Composed ahead of a scroll is not on screen: it has to be laid out.
        card.assertIsDisplayed()
        val caption = card.getBoundsInRoot()
        assertTrue(
            "The caption ends at ${caption.bottom}, under the bar at ${root.bottom - bottomBar}",
            caption.bottom <= root.bottom - bottomBar,
        )
    }

    @Test
    fun `the banner leaves the rest of the screen to continue watching but never shrinks past a strip`() {
        assertEquals(400.dp, bannerHeight(screen = 800.dp, viewport = 640.dp, below = 240.dp, television = false))
        assertEquals(BANNER_STRIP, bannerHeight(screen = 600.dp, viewport = 480.dp, below = 240.dp, television = false))
        assertEquals(BANNER_MAX, bannerHeight(screen = 1400.dp, viewport = 1300.dp, below = 240.dp, television = false))
    }

    @Test
    fun `without anything to resume the banner is a share of the screen`() {
        assertEquals(440.dp, bannerHeight(screen = 800.dp, viewport = 720.dp, below = null, television = false))
        assertEquals(440.dp, bannerHeight(screen = 800.dp, viewport = 720.dp, below = 240.dp, television = true))
    }

    @Test
    fun `the catalog shortcut skips the shelves and home restores them`() {
        compose.setContent {
            ProtonStreamTheme {
                CompositionLocalProvider(LocalArtworkLoading provides false) {
                    LibraryScreen(ScreenshotTest.MATCHED, {}, { _, _ -> }, {}, {}, { _, _ -> }, { _, _ -> }, PaddingValues())
                }
            }
        }
        compose.onNodeWithContentDescription("All titles").performClick()
        compose.onNodeWithText("Series").assertIsDisplayed()
        compose.onNodeWithText("Continue watching").assertDoesNotExist()
        compose.onNodeWithContentDescription("Home").performClick()
        compose.onNodeWithText("Continue watching").assertIsDisplayed()
    }

    @Test
    fun `a filter scrolled out of sight is named in the bar`() {
        compose.setContent {
            ProtonStreamTheme {
                CompositionLocalProvider(LocalArtworkLoading provides false) {
                    Surface(color = MaterialTheme.colorScheme.background) {
                        LibraryScreen(
                            ScreenshotTest.MATCHED.copy(filter = LibraryFilter.SERIES),
                            {}, { _, _ -> }, {}, {}, { _, _ -> }, { _, _ -> },
                            PaddingValues(),
                        )
                    }
                }
            }
        }
        compose.waitForIdle()
        // At the top of a phone the banner and Continue watching fill the
        // screen, so the chips over the grid are below it.
        compose.onNodeWithContentDescription("Show every title", useUnmergedTree = true).assertExists()
    }
}
