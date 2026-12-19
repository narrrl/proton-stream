package io.narl.protonstream.ui

import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.input.InputMode
import androidx.compose.ui.platform.LocalInputModeManager
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.isToggleable
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.requestFocus
import androidx.test.core.app.ApplicationProvider
import androidx.work.testing.WorkManagerTestInitHelper
import com.github.takahirom.roborazzi.RobolectricDeviceQualifiers
import io.narl.protonstream.ui.theme.AppearanceState
import io.narl.protonstream.ui.theme.ProtonFallback
import io.narl.protonstream.ui.theme.ProtonStreamTheme
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** A television's Settings: a list of pages beside the open one. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = RobolectricDeviceQualifiers.Television1080p)
class TvSettingsBackTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    @Before
    fun setUp() {
        WorkManagerTestInitHelper.initializeTestWorkManager(ApplicationProvider.getApplicationContext())
        AppearanceState.apply(ProtonFallback)
    }

    @OptIn(ExperimentalComposeUiApi::class)
    @Test
    fun `back from inside a settings page returns to that page's entry in the list`() {
        compose.setContent {
            val modes = LocalInputModeManager.current
            LaunchedEffect(Unit) { modes.requestInputMode(InputMode.Keyboard) }
            ProtonStreamTheme {
                SettingsScreen(ScreenshotTest.LIBRARY, { _, _, _, _ -> null }, {}, {}, {}, PaddingValues())
            }
        }
        compose.waitForIdle()
        compose.onAllNodes(isToggleable()).onFirst().requestFocus()
        compose.waitForIdle()
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()
        compose.onNode(hasText("Playback") and isSelectable()).assertIsFocused()
    }
}
