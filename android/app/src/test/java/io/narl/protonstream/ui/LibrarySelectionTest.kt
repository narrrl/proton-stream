package io.narl.protonstream.ui

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.core.app.ApplicationProvider
import androidx.work.testing.WorkManagerTestInitHelper
import io.narl.protonstream.episodeRecord
import io.narl.protonstream.titleRecord
import io.narl.protonstream.ui.theme.AppearanceState
import io.narl.protonstream.ui.theme.ProtonFallback
import io.narl.protonstream.ui.theme.ProtonStreamTheme
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.pstr_android.TileRecord

/** The library pane of a tablet, beside the title it opened. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1280dp-h800dp-xhdpi")
class LibrarySelectionTest {
    @get:Rule val compose = createComposeRule()

    @Before
    fun setUp() {
        WorkManagerTestInitHelper.initializeTestWorkManager(ApplicationProvider.getApplicationContext())
        AppearanceState.apply(ProtonFallback)
    }

    @Test
    fun `the tile of the title open beside the library is the one marked selected`() {
        val titles = listOf("Alpha", "Beta", "Gamma").map { titleRecord(it, episodeRecord("e$it")) }
        val state = ScreenshotTest.LIBRARY.copy(
            titles = titles,
            arrangement = ScreenshotTest.LIBRARY.arrangement!!.copy(
                tiles = titles.map { TileRecord(it.key, 0u) },
                shelves = emptyList(),
            ),
        )
        compose.setContent {
            ProtonStreamTheme {
                CompositionLocalProvider(LocalArtworkLoading provides false, LocalSelectedTitle provides "Beta") {
                    LibraryScreen(state, {}, { _, _ -> }, {}, {}, { _, _ -> }, { _, _ -> }, PaddingValues())
                }
            }
        }
        val tiles = SemanticsMatcher.keyIsDefined(SemanticsProperties.Selected) and
            SemanticsMatcher.keyIsDefined(androidx.compose.ui.semantics.SemanticsActions.OnLongClick)
        assertEquals(3, compose.onAllNodes(tiles).fetchSemanticsNodes().size)
        val chosen = compose.onAllNodes(tiles and isSelected()).fetchSemanticsNodes()
        assertEquals(1, chosen.size)
        compose.onNode(tiles and isSelected() and hasText("Beta")).assertExists()
    }
}
