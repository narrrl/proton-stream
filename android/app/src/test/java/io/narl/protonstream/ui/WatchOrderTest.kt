package io.narl.protonstream.ui

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.hasScrollToNodeAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import androidx.test.core.app.ApplicationProvider
import androidx.work.testing.WorkManagerTestInitHelper
import com.github.takahirom.roborazzi.RobolectricDeviceQualifiers
import io.narl.protonstream.ui.theme.ProtonStreamTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.pstr_android.SeasonRecord

/** The one row of a title's page that moves through its franchise. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = RobolectricDeviceQualifiers.Pixel7)
class WatchOrderTest {
    @get:Rule val compose = createComposeRule()

    @Before
    fun setUp() = WorkManagerTestInitHelper.initializeTestWorkManager(ApplicationProvider.getApplicationContext())

    private fun show(openSeason: Int? = null, onOpenPart: (String) -> Unit = {}) = compose.setContent {
        ProtonStreamTheme {
            CompositionLocalProvider(LocalArtworkLoading provides false) {
                TitleScreen(
                    ScreenshotTest.SERIES,
                    true,
                    { _, _ -> },
                    {},
                    {},
                    {},
                    { _, _ -> },
                    PaddingValues(),
                    openSeason = openSeason,
                    onOpenPart = { onOpenPart(it.key) },
                )
            }
        }
    }

    @Test
    fun `a season's card changes the episodes in place`() {
        var opened: String? = null
        show(openSeason = 0) { opened = it }
        compose.onNode(hasText("Season 1") and isSelected()).assertTextContains("Here", substring = true)
        compose.onNodeWithText("1 of 3").assertExists()
        compose.onNode(hasText("Season 2")).performScrollTo().assertTextContains("Next", substring = true).performClick()
        compose.waitForIdle()
        compose.onNode(hasText("Season 2") and isSelected()).assertTextContains("Here", substring = true)
        compose.onNode(SemanticsMatcher.keyIsDefined(SemanticsProperties.HorizontalScrollAxisRange) and hasScrollToNodeAction())
            .performScrollToNode(hasText("The Final Act"))
        compose.onNode(hasText("The Final Act")).assertTextContains("Next", substring = true)
        compose.onNodeWithText("2 of 3").assertExists()
        compose.onNodeWithText("Season 2  ·  3 episodes").assertExists()
        assertNull(opened)
    }

    @Test
    fun `a part that is another title opens that title`() {
        var opened: String? = null
        show { opened = it }
        compose.onNode(hasText("The Final Act")).performScrollTo().performClick()
        assertEquals("oshi-no-ko-film", opened)
    }

    /** The next part is the same page, scrolled as far, with another title in it. */
    @Test
    fun `another title's part leaves the watch order where it was`() {
        val page = FranchisePage()
        var shown by mutableStateOf(ScreenshotTest.SERIES)
        compose.setContent {
            ProtonStreamTheme {
                CompositionLocalProvider(LocalArtworkLoading provides false) {
                    TitleScreen(
                        shown,
                        true,
                        { _, _ -> },
                        {},
                        {},
                        {},
                        { _, _ -> },
                        PaddingValues(),
                        openSeason = 0,
                        pageKey = page.of(shown.key)!!,
                        onOpenPart = {
                            page.open(shown.key, "long")
                            shown = LONG
                        },
                    )
                }
            }
        }
        compose.onNode(SemanticsMatcher.keyIsDefined(SemanticsProperties.VerticalScrollAxisRange))
            .performTouchInput { swipeUp(startY = centerY, endY = centerY - 300f, durationMillis = 1_000) }
        compose.waitForIdle()
        val before = compose.onNodeWithText("Watch order").getBoundsInRoot().top
        compose.onNode(SemanticsMatcher.keyIsDefined(SemanticsProperties.HorizontalScrollAxisRange) and hasScrollToNodeAction())
            .performScrollToNode(hasText("The Final Act"))
        compose.onNode(hasText("The Final Act")).performClick()
        compose.waitForIdle()
        // In its heading and in the bar at the top.
        compose.onAllNodesWithText("Another show").onFirst().assertExists()
        assertEquals(before.value, compose.onNodeWithText("Watch order").getBoundsInRoot().top.value, 1f)
    }

    @Test
    fun `parts opened one from another are one page`() {
        val page = FranchisePage()
        assertEquals("a", page.of("a"))
        page.open("a", "b")
        assertEquals("a", page.of("b"))
        page.open("b", "c")
        assertEquals("a", page.of("c"))
        page.showing("d")
        assertEquals("c", page.of("c"))
        assertNull(page.of(null))
    }

    @Test
    fun `a season picked on another title's page is the one the page opens on`() {
        // Without one it is the season Play would play in, the second.
        show(openSeason = 0)
        compose.onNodeWithText("Season 1  ·  4 episodes").assertExists()
    }

    private companion object {
        /** Long enough to scroll, under a header of another height than [ScreenshotTest.SERIES]'s. */
        val LONG = ScreenshotTest.title(
            "long",
            "Another show",
            listOf(SeasonRecord(1u, "Season 1", (1u..40u).map { ScreenshotTest.episode(1u, it, watched = false, progress = null) })),
        ).copy(
            overview = "Two lines of what it is about, which the other page does not have. ".repeat(4),
            franchise = ScreenshotTest.SERIES.franchise,
        )
    }
}
