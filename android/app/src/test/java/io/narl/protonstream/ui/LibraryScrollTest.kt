package io.narl.protonstream.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.material3.Text
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasScrollToIndexAction
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import org.junit.Assert.assertEquals
import androidx.test.core.app.ApplicationProvider
import androidx.work.testing.WorkManagerTestInitHelper
import io.narl.protonstream.episodeRecord
import io.narl.protonstream.titleRecord
import io.narl.protonstream.ui.theme.AppearanceState
import io.narl.protonstream.ui.theme.ProtonFallback
import io.narl.protonstream.ui.theme.ProtonStreamTheme
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.pstr_android.TileRecord

/** The library on a phone, where a title's page takes its place. */
@RunWith(RobolectricTestRunner::class)
class LibraryScrollTest {
    @get:Rule val compose = createComposeRule()

    @Before
    fun setUp() {
        WorkManagerTestInitHelper.initializeTestWorkManager(ApplicationProvider.getApplicationContext())
        AppearanceState.apply(ProtonFallback)
    }

    @Test
    fun `back from a title's page finds the library where it was left`() {
        val titles = (1..200).map { titleRecord("t$it", episodeRecord("e$it")) }
        val state = ScreenshotTest.LIBRARY.copy(
            titles = titles,
            arrangement = ScreenshotTest.LIBRARY.arrangement!!.copy(
                tiles = titles.map { TileRecord(it.key, 0u) },
                shelves = emptyList(),
            ),
        )
        var open by mutableStateOf(false)
        compose.setContent {
            // As `ProtonStreamApp` keeps it: the library's saved state in a
            // holder above the transition that disposes it.
            val panes = rememberSaveableStateHolder()
            ProtonStreamTheme {
                CompositionLocalProvider(LocalArtworkLoading provides false) {
                    AnimatedContent(open, label = "title") { title ->
                        if (title) {
                            Text("A title's page")
                        } else {
                            panes.SaveableStateProvider("library") {
                                LibraryScreen(state, {}, { _, _ -> }, {}, {}, { _, _ -> }, { _, _ -> }, PaddingValues())
                            }
                        }
                    }
                }
            }
        }
        compose.onNode(hasScrollToIndexAction() and SemanticsMatcher.keyIsDefined(SemanticsProperties.VerticalScrollAxisRange))
            .performScrollToIndex(120)
        val left = shownTitles()
        assert(left.isNotEmpty() && left.none { it.startsWith("t1,") }) { "scrolled to $left" }

        open = true
        compose.waitForIdle()
        compose.onNodeWithText("A title's page").assertIsDisplayed()
        open = false
        compose.waitForIdle()

        assertEquals(left, shownTitles())
    }

    /** The titles whose tiles are composed: those on screen and the few either side. */
    private fun shownTitles(): List<String> = compose
        .onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsActions.OnLongClick))
        .fetchSemanticsNodes()
        .flatMap { it.config.getOrElseNullable(SemanticsProperties.Text) { null }.orEmpty() }
        .map { it.text }
}
