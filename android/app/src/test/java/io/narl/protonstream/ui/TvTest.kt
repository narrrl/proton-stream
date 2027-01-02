package io.narl.protonstream.ui

import android.content.res.Configuration
import androidx.compose.ui.unit.height
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.narl.protonstream.ui.tv.PosterCard
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.Modifier
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.setValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.getValue
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.input.InputMode
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.platform.LocalInputModeManager
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.assertIsNotFocused
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.test.requestFocus
import androidx.test.core.app.ApplicationProvider
import androidx.work.testing.WorkManagerTestInitHelper
import com.github.takahirom.roborazzi.RobolectricDeviceQualifiers
import io.narl.protonstream.ui.theme.AppearanceState
import io.narl.protonstream.ui.theme.ProtonFallback
import io.narl.protonstream.ui.theme.ProtonStreamTheme
import io.narl.protonstream.ui.tv.TvBrowse
import io.narl.protonstream.ui.tv.TitleActions
import io.narl.protonstream.ui.tv.TvHome
import io.narl.protonstream.ui.tv.TvSearch
import io.narl.protonstream.ui.tv.TvTheme
import io.narl.protonstream.ui.tv.TvTitle
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.pstr_android.BrowseFacet
import uniffi.pstr_android.SeasonRecord

/** The app driven by a remote: what a D-pad and a Menu key can reach. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = RobolectricDeviceQualifiers.Television1080p)
class TvTest {
    @get:Rule val compose = createComposeRule()

    @Before
    fun setUp() {
        WorkManagerTestInitHelper.initializeTestWorkManager(ApplicationProvider.getApplicationContext())
        AppearanceState.apply(ProtonFallback)
    }

    @Test
    fun `a television is told apart from a phone by its ui mode`() {
        val television = Configuration().apply {
            uiMode = Configuration.UI_MODE_TYPE_TELEVISION or Configuration.UI_MODE_NIGHT_YES
        }
        val phone = Configuration().apply {
            uiMode = Configuration.UI_MODE_TYPE_NORMAL or Configuration.UI_MODE_NIGHT_YES
        }
        assertTrue(isTelevision(television))
        assertFalse(isTelevision(phone))
    }

    @OptIn(ExperimentalComposeUiApi::class)
    @Test
    fun `the menu key opens what a long press on a tile opens`() {
        compose.setContent {
            // As after the first press of a remote's key: Compose only lets a
            // clickable take the focus once keys are driving.
            val modes = LocalInputModeManager.current
            LaunchedEffect(Unit) { modes.requestInputMode(InputMode.Keyboard) }
            ProtonStreamTheme {
                CompositionLocalProvider(LocalArtworkLoading provides false) {
                    Surface(color = MaterialTheme.colorScheme.background) {
                        LibraryScreen(
                            ScreenshotTest.MATCHED, {}, { _, _ -> }, {}, {}, { _, _ -> }, { _, _ -> }, PaddingValues(),
                        )
                    }
                }
            }
        }
        val tile = compose.onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsActions.OnLongClick)).onFirst()
        tile.requestFocus()
        tile.performKeyInput { pressKey(Key.Menu) }
        compose.onAllNodes(hasText("Remove from Continue watching") or hasText("Download all"))
            .onFirst()
            .assertExists()
    }

    @OptIn(ExperimentalComposeUiApi::class)
    @Test
    fun `the menu key on a card of the television's home opens its menu`() {
        compose.setContent {
            val modes = LocalInputModeManager.current
            LaunchedEffect(Unit) { modes.requestInputMode(InputMode.Keyboard) }
            ProtonStreamTheme {
                CompositionLocalProvider(LocalArtworkLoading provides false) {
                    TvTheme {
                        TvHome(ScreenshotTest.MATCHED, ScreenshotTest.TV_ACTIONS, { LazyListState() }, LazyListState(), { null }, {})
                    }
                }
            }
        }
        val card = compose.onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsActions.OnLongClick)).onFirst()
        card.requestFocus()
        card.performKeyInput { pressKey(Key.Menu) }
        compose.onNode(hasText("Open")).assertExists()
    }

    @OptIn(ExperimentalComposeUiApi::class)
    @Test
    fun `down on the television's search field moves to what was found`() {
        compose.setContent {
            val modes = LocalInputModeManager.current
            LaunchedEffect(Unit) { modes.requestInputMode(InputMode.Keyboard) }
            ProtonStreamTheme {
                CompositionLocalProvider(LocalArtworkLoading provides false) {
                    TvTheme { TvSearch(ScreenshotTest.MATCHED.copy(query = "o"), {}, ScreenshotTest.TV_ACTIONS, {}, {}) }
                }
            }
        }
        val field = compose.onNode(SemanticsMatcher.keyIsDefined(SemanticsProperties.EditableText))
        field.requestFocus()
        field.assertIsFocused()
        field.performKeyInput { pressKey(Key.DirectionDown) }
        field.assertIsNotFocused()
    }

    @OptIn(ExperimentalComposeUiApi::class)
    @Test
    fun `down from play goes to the season shown and then to the episode play would play`() {
        showParts(longShow()) {}
        val play = compose.onNode(hasText("Resume S02E31", substring = true))
        play.requestFocus()
        play.assertIsFocused()
        play.performKeyInput { pressKey(Key.DirectionDown) }
        compose.waitForIdle()
        // The season it is in, not whichever card sits under the button.
        val season = compose.onNode(hasText("Season 2") and isSelected())
        season.assertIsFocused()
        season.performKeyInput { pressKey(Key.DirectionDown) }
        compose.waitForIdle()
        compose.onNode(hasText("S02E31", substring = true) and SemanticsMatcher.expectValue(
            SemanticsProperties.Focused,
            true,
        )).assertExists()
    }

    @OptIn(ExperimentalComposeUiApi::class)
    @Test
    fun `ok on a season of the watch order shows it and ok on a film opens it`() {
        var opened: String? = null
        showParts(longShow()) { opened = it }
        val here = compose.onNode(hasText("Season 2") and isSelected())
        here.requestFocus()
        here.performKeyInput { pressKey(Key.DirectionRight) }
        compose.waitForIdle()
        compose.onNode(isFocusedWith("The Film")).performKeyInput { pressKey(Key.DirectionCenter) }
        compose.waitForIdle()
        assertEquals("long-film", opened)
        opened = null

        compose.onNode(isFocusedWith("The Film")).performKeyInput {
            pressKey(Key.DirectionLeft)
            pressKey(Key.DirectionLeft)
        }
        compose.waitForIdle()
        compose.onNode(isFocusedWith("Season 1")).performKeyInput { pressKey(Key.DirectionCenter) }
        compose.waitForIdle()
        // On this page: nothing opened, the focus is where it was, the row says so.
        assertEquals(null, opened)
        compose.onNode(hasText("Season 1") and isSelected()).assertIsFocused()
        compose.onNode(hasText("Watch order", substring = true)).assertTextContains("1 of 3", substring = true)
    }

    /**
     * Two seasons and a film. Forty episodes, thirty of them seen, the
     * thirty-first half way: its row is far below the first one in the season.
     */
    private fun longShow() = ScreenshotTest.title(
        "long",
        "Long",
        listOf(
            SeasonRecord(1u, "Season 1", (1u..2u).map { ScreenshotTest.episode(1u, it, watched = true) }),
            SeasonRecord(
                2u,
                "Season 2",
                (1u..40u).map {
                    ScreenshotTest.episode(2u, it, watched = it < 31u, progress = if (it == 31u) 0.5 else null)
                },
            ),
        ),
    ).copy(
        franchise = listOf(
            ScreenshotTest.part("long", 0, "Season 1", "TV · 2020", progress = 1.0, next = 1),
            ScreenshotTest.part("long", 1, "Season 2", "TV · 2021", progress = 0.75, next = 2),
            ScreenshotTest.part("long-film", 0, "The Film", "Film · 2022"),
        ),
    )

    private fun showParts(title: uniffi.pstr_android.TitleRecord, onOpenPart: (String) -> Unit) = compose.setContent {
        val modes = LocalInputModeManager.current
        LaunchedEffect(Unit) { modes.requestInputMode(InputMode.Keyboard) }
        ProtonStreamTheme {
            CompositionLocalProvider(LocalArtworkLoading provides false) {
                TvTheme {
                    TvTitle(
                        title,
                        true,
                        TitleActions({}, { _, _ -> }, { _, _ -> }, { _, _, _ -> }, {}, { onOpenPart(it.key) }),
                    )
                }
            }
        }
    }

    /** The next part is the same page: the remote stays on the card it picked. */
    @OptIn(ExperimentalComposeUiApi::class)
    @Test
    fun `another title's part keeps the focus on its card`() {
        val page = FranchisePage()
        val series = longShow()
        val film = oneSeason().copy(key = "long-film", franchise = series.franchise)
        var shown by mutableStateOf(series)
        compose.setContent {
            val modes = LocalInputModeManager.current
            LaunchedEffect(Unit) { modes.requestInputMode(InputMode.Keyboard) }
            ProtonStreamTheme {
                CompositionLocalProvider(LocalArtworkLoading provides false) {
                    TvTheme {
                        TvTitle(
                            shown,
                            true,
                            TitleActions({}, { _, _ -> }, { _, _ -> }, { _, _, _ -> }, {}, {
                                page.open(shown.key, film.key)
                                shown = film
                            }),
                            pageKey = page.of(shown.key)!!,
                        )
                    }
                }
            }
        }
        val here = compose.onNode(hasText("Season 2") and isSelected())
        here.requestFocus()
        here.performKeyInput { pressKey(Key.DirectionRight) }
        compose.waitForIdle()
        val before = compose.onNode(hasText("The Film")).getBoundsInRoot().top
        compose.onNode(hasText("The Film")).performKeyInput { pressKey(Key.DirectionCenter) }
        compose.waitForIdle()
        assertEquals("long-film", shown.key)
        compose.onNode(isFocusedWith("The Film")).assertExists()
        assertEquals(before.value, compose.onNode(hasText("The Film")).getBoundsInRoot().top.value, 1f)
    }

    /** One season, so nothing between the buttons and the episodes. */
    private fun oneSeason() = ScreenshotTest.title(
        "one",
        "One",
        listOf(
            SeasonRecord(
                1u,
                "Season 1",
                (1u..40u).map {
                    ScreenshotTest.episode(1u, it, watched = it < 31u, progress = if (it == 31u) 0.5 else null)
                },
            ),
        ),
    )

    private fun showTitle(title: uniffi.pstr_android.TitleRecord, width: Dp) = compose.setContent {
        val modes = LocalInputModeManager.current
        LaunchedEffect(Unit) { modes.requestInputMode(InputMode.Keyboard) }
        ProtonStreamTheme {
            CompositionLocalProvider(LocalArtworkLoading provides false) {
                Box(Modifier.width(width)) {
                    TvTheme { TvTitle(title, true, TitleActions({}, { _, _ -> }, { _, _ -> }, { _, _, _ -> }, {})) }
                }
            }
        }
    }

    private fun isFocusedWith(text: String) = hasText(text, substring = true) and
        SemanticsMatcher.expectValue(SemanticsProperties.Focused, true)

    @OptIn(ExperimentalComposeUiApi::class)
    @Test
    fun `down from play reaches a second row of buttons before the episodes`() {
        showTitle(oneSeason(), width = 320.dp)
        val play = compose.onNode(hasText("Resume S01E31", substring = true))
        val watched = compose.onNode(hasText("Mark watched"))
        // The buttons wrapped, or this tests nothing.
        assertTrue(
            "${play.getBoundsInRoot()} ${watched.getBoundsInRoot()}",
            watched.getBoundsInRoot().top > play.getBoundsInRoot().bottom,
        )
        play.requestFocus()
        play.performKeyInput { pressKey(Key.DirectionDown) }
        compose.waitForIdle()
        compose.onNode(isFocusedWith("S01E31") and hasText("Resume", substring = true).not()).assertDoesNotExist()
        val lower = compose.onNode(
            (hasText("My List") or hasText("Mark watched") or hasText("Start over")) and isFocused(),
        )
        lower.performKeyInput { pressKey(Key.DirectionDown) }
        compose.waitForIdle()
        compose.onNode(isFocusedWith("S01E31")).assertExists()
    }

    @OptIn(ExperimentalComposeUiApi::class)
    @Test
    fun `down from a single row of buttons goes to the episode play would play`() {
        showTitle(oneSeason(), width = 1_800.dp)
        val play = compose.onNode(hasText("Resume S01E31", substring = true))
        play.requestFocus()
        play.performKeyInput { pressKey(Key.DirectionDown) }
        compose.waitForIdle()
        compose.onNode(isFocusedWith("S01E31") and hasText("Resume", substring = true).not()).assertExists()
    }

    @Test
    fun `a television's grid of a thousand titles composes only the rows near the screen`() {
        val titles = (1..1_000).map { io.narl.protonstream.titleRecord("t$it", io.narl.protonstream.episodeRecord("e$it")) }
        compose.setContent {
            ProtonStreamTheme {
                CompositionLocalProvider(LocalArtworkLoading provides false) {
                    TvTheme { TvBrowse(BrowseFacet.Genre("Drama"), titles, ScreenshotTest.TV_ACTIONS) }
                }
            }
        }
        val cards = compose.onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsActions.OnLongClick))
            .fetchSemanticsNodes().size
        assertTrue("$cards cards composed", cards in 1..100)
    }

    private fun focusReturnedTo(section: String, page: LazyListState = LazyListState()): Pair<String, String>? {
        var focused: Pair<String, String>? = null
        compose.setContent {
            val modes = LocalInputModeManager.current
            LaunchedEffect(Unit) { modes.requestInputMode(InputMode.Keyboard) }
            val back = FocusReturn("akira", section, onFocused = { s, k -> focused = s to k }) {}
            ProtonStreamTheme {
                CompositionLocalProvider(LocalArtworkLoading provides false, LocalFocusReturn provides back) {
                    TvTheme {
                        TvHome(ScreenshotTest.MATCHED, ScreenshotTest.TV_ACTIONS, { LazyListState() }, page, { null }, {})
                    }
                }
            }
        }
        compose.waitForIdle()
        return focused
    }

    @Test
    fun `a title on a shelf and in the grid takes the focus back on the shelf it was opened from`() {
        assertEquals("From MAPPA" to "akira", focusReturnedTo("From MAPPA"))
    }

    @Test
    fun `a title on a shelf and in the grid takes the focus back in the grid it was opened from`() {
        // Scrolled down to the grid, as the page was kept while the title was open.
        assertEquals("all" to "akira", focusReturnedTo("all", LazyListState(firstVisibleItemIndex = 99)))
    }

    @OptIn(ExperimentalComposeUiApi::class)
    @Test
    fun `a spoken search moves the focus only once its own results are in`() {
        // The query is the one just spoken; the results are still the last search's.
        var state by mutableStateOf(ScreenshotTest.MATCHED.copy(query = "o"))
        compose.setContent {
            val modes = LocalInputModeManager.current
            LaunchedEffect(Unit) { modes.requestInputMode(InputMode.Keyboard) }
            ProtonStreamTheme {
                CompositionLocalProvider(LocalArtworkLoading provides false) {
                    TvTheme { TvSearch(state, {}, ScreenshotTest.TV_ACTIONS, {}, {}, reveal = true) }
                }
            }
        }
        val field = compose.onNode(SemanticsMatcher.keyIsDefined(SemanticsProperties.EditableText))
        field.requestFocus()
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
        field.assertIsFocused()
        state = state.copy(arrangement = state.arrangement?.copy(query = "o"))
        compose.waitForIdle()
        // Past the pause the window takes to get its focus back from the speech input.
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
        field.assertIsNotFocused()
    }

    @OptIn(ExperimentalComposeUiApi::class)
    @Test
    fun `poster captions stay visible as focus moves without changing row height`() {
        val one = io.narl.protonstream.titleRecord("one", io.narl.protonstream.episodeRecord("e1"), name = "Cowboy Bebop")
        val two = io.narl.protonstream.titleRecord(
            "two",
            io.narl.protonstream.episodeRecord("e2"),
            io.narl.protonstream.episodeRecord("e3"),
            name = "Cowboy Bebop Remastered",
        )
        compose.setContent {
            val modes = LocalInputModeManager.current
            LaunchedEffect(Unit) { modes.requestInputMode(InputMode.Keyboard) }
            ProtonStreamTheme {
                CompositionLocalProvider(LocalArtworkLoading provides false) {
                    TvTheme {
                        Row {
                            PosterCard(one, {}, {}, Modifier.testTag("one"))
                            PosterCard(two, {}, {}, Modifier.testTag("two"))
                        }
                    }
                }
            }
        }
        val before = compose.onNodeWithTag("one").getBoundsInRoot().height
        compose.onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsActions.OnLongClick))[1].requestFocus()
        compose.waitForIdle()
        compose.onNode(hasText("2 episodes")).assertExists()
        compose.onNode(hasText("1 episode")).assertExists()
        assertEquals(before, compose.onNodeWithTag("two").getBoundsInRoot().height)
        assertEquals(before, compose.onNodeWithTag("one").getBoundsInRoot().height)
    }

    @OptIn(ExperimentalComposeUiApi::class)
    @Test
    fun `a television with no shares offers to add one from a phone with the focus on it`() {
        compose.setContent {
            val modes = LocalInputModeManager.current
            LaunchedEffect(Unit) { modes.requestInputMode(InputMode.Keyboard) }
            ProtonStreamTheme {
                SharesScreen(
                    emptyList(),
                    { _, _, _ -> null },
                    { _, _, _ -> },
                    {},
                    {},
                    null,
                    {},
                    PaddingValues(),
                    startHandoff = { Result.failure(UnsupportedOperationException()) },
                )
            }
        }
        compose.waitForIdle()
        compose.onNode(hasText("Add a share from your phone")).assertIsFocused()
    }
}
