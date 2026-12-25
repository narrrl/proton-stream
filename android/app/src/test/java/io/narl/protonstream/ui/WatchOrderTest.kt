package io.narl.protonstream.ui

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.hasScrollToNodeAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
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

    @Test
    fun `a season picked on another title's page is the one the page opens on`() {
        // Without one it is the season Play would play in, the second.
        show(openSeason = 0)
        compose.onNodeWithText("Season 1  ·  4 episodes").assertExists()
    }
}
