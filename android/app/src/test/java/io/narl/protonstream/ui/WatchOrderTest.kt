package io.narl.protonstream.ui

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.core.app.ApplicationProvider
import androidx.work.testing.WorkManagerTestInitHelper
import io.narl.protonstream.ui.theme.ProtonStreamTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** The one row of a title's page that moves through its franchise. */
@RunWith(RobolectricTestRunner::class)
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
    fun `it opens on the season play would play in and a card changes it in place`() {
        var opened: String? = null
        show { opened = it }
        compose.onNode(hasText("Season 2") and isSelected()).assertTextContains("Here", substring = true)
        compose.onNode(hasText("The Final Act")).performScrollTo().assertTextContains("Next", substring = true)
        compose.onNode(hasText("Season 1") and hasText("TV", substring = true)).performScrollTo().performClick()
        compose.waitForIdle()
        compose.onNode(hasText("Season 1") and hasText("TV", substring = true)).assertIsSelected()
        compose.onNodeWithText("1 of 3").assertExists()
        compose.onNodeWithText("Season 1  ·  4 episodes").assertExists()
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
        show(openSeason = 0)
        compose.onNodeWithText("Season 1  ·  4 episodes").assertExists()
    }
}
