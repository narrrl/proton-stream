package io.narl.protonstream.remote

import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.input.InputMode
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.platform.LocalInputModeManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.SoftwareKeyboardController
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.test.requestFocus
import androidx.compose.ui.text.input.KeyboardType
import com.github.takahirom.roborazzi.RobolectricDeviceQualifiers
import io.narl.protonstream.ui.RemoteTextField
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Where a key from the phone lands, and what it does to a text field. */
@OptIn(ExperimentalComposeUiApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = RobolectricDeviceQualifiers.Television1080p)
class PhoneKeysTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private fun press(code: Int) {
        compose.runOnUiThread { compose.activity.pressFromPhone(code) }
        compose.waitForIdle()
    }

    private fun focused(value: Boolean) = SemanticsMatcher.expectValue(SemanticsProperties.Focused, value)

    @Test
    fun `keys move within an open dialog and back closes only it`() {
        var open by mutableStateOf(true)
        var left = false
        compose.setContent {
            val modes = LocalInputModeManager.current
            LaunchedEffect(Unit) { modes.requestInputMode(InputMode.Keyboard) }
            BackHandler { left = true }
            Column {
                TextButton({}) { Text("Page one") }
                TextButton({}) { Text("Page two") }
            }
            if (open) {
                val first = remember { FocusRequester() }
                AlertDialog(
                    onDismissRequest = { open = false },
                    text = {
                        val inner = LocalInputModeManager.current
                        LaunchedEffect(Unit) {
                            inner.requestInputMode(InputMode.Keyboard)
                            first.requestFocus()
                        }
                        Column {
                            TextButton({}, Modifier.focusRequester(first)) { Text("Dialog one") }
                            TextButton({}) { Text("Dialog two") }
                        }
                    },
                    confirmButton = {},
                )
            }
        }
        compose.onNodeWithText("Dialog one").assertIsFocused()
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        compose.onNodeWithText("Dialog two").assertIsFocused()
        compose.onNodeWithText("Page one").assert(focused(false))
        press(KeyEvent.KEYCODE_BACK)
        assertFalse(open)
        assertFalse("the page behind the dialog heard Back", left)
        press(KeyEvent.KEYCODE_BACK)
        assertTrue(left)
    }

    @Test
    fun `back closes an open menu`() {
        var open by mutableStateOf(true)
        compose.setContent {
            DropdownMenu(open, { open = false }) { DropdownMenuItem({ Text("Entry") }, {}) }
        }
        compose.onNodeWithText("Entry").assertExists()
        press(KeyEvent.KEYCODE_BACK)
        assertFalse(open)
    }

    @Test
    fun `a phone types into the focused field and its OK does not open the keyboard`() {
        var text by mutableStateOf("")
        compose.setContent {
            val modes = LocalInputModeManager.current
            LaunchedEffect(Unit) { modes.requestInputMode(InputMode.Keyboard) }
            Column {
                RemoteTextField(text, { text = it }, Modifier.testTag("field"), label = "Server address")
                TextButton({}, Modifier.testTag("below")) { Text("Below") }
            }
        }
        assertNull(PhoneRemoteTarget.field)
        compose.onNodeWithTag("field").requestFocus()
        compose.waitForIdle()
        val field = PhoneRemoteTarget.field!!
        assertEquals("Server address", field.label)
        assertFalse(field.secret)
        compose.runOnUiThread { field.type("https://example.org") }
        compose.waitForIdle()
        assertEquals("https://example.org", text)
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        compose.onNodeWithTag("field").assert(SemanticsMatcher.expectValue(SemanticsProperties.IsEditable, false))
        // The text field does not keep the arrow for its cursor.
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        compose.onNodeWithTag("below").assertIsFocused()
        assertNull(PhoneRemoteTarget.field)
    }

    @Test
    fun `a password field is told apart and still opens for typing`() {
        compose.setContent {
            val modes = LocalInputModeManager.current
            LaunchedEffect(Unit) { modes.requestInputMode(InputMode.Keyboard) }
            RemoteTextField(
                "",
                {},
                Modifier.testTag("field"),
                label = "Password",
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
            )
        }
        compose.onNodeWithTag("field").requestFocus()
        compose.waitForIdle()
        assertTrue(PhoneRemoteTarget.field!!.secret)
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        compose.onNodeWithTag("field").assert(SemanticsMatcher.expectValue(SemanticsProperties.IsEditable, true))
    }

    @Test
    fun `OK brings back a keyboard that was closed with Back`() {
        var shown = 0
        val keyboard = object : SoftwareKeyboardController {
            override fun show() {
                shown++
            }
            override fun hide() = Unit
        }
        compose.setContent {
            val modes = LocalInputModeManager.current
            LaunchedEffect(Unit) { modes.requestInputMode(InputMode.Keyboard) }
            CompositionLocalProvider(LocalSoftwareKeyboardController provides keyboard) {
                RemoteTextField("", {}, Modifier.testTag("field"), label = "Search")
            }
        }
        val field = compose.onNodeWithTag("field")
        field.requestFocus()
        field.performKeyInput { pressKey(Key.DirectionCenter) }
        compose.waitForIdle()
        field.assert(SemanticsMatcher.expectValue(SemanticsProperties.IsEditable, true))
        val before = shown
        field.performKeyInput { pressKey(Key.DirectionCenter) }
        compose.waitForIdle()
        assertEquals(before + 1, shown)
    }
}
