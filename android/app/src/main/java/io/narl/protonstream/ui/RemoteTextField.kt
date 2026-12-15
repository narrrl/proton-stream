package io.narl.protonstream.ui

import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.OutlinedTextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.VisualTransformation

/**
 * A text field that a remote can move past.
 *
 * On a phone this is `OutlinedTextField`. On a television a text field opens
 * the on-screen keyboard as soon as it takes the focus, so moving down a form
 * with the D-pad stopped at every field with a keyboard over the page. Here the
 * field takes the focus read-only, and opens for typing only when OK is
 * pressed on it; leaving it closes it again.
 */
@Composable
internal fun RemoteTextField(
    value: String,
    onValueChange: (String) -> Unit,
    modifier: Modifier = Modifier,
    label: @Composable (() -> Unit)? = null,
    supportingText: @Composable (() -> Unit)? = null,
    trailingIcon: @Composable (() -> Unit)? = null,
    singleLine: Boolean = false,
    visualTransformation: VisualTransformation = VisualTransformation.None,
    keyboardOptions: KeyboardOptions = KeyboardOptions.Default,
) {
    if (!isTelevision()) {
        OutlinedTextField(
            value,
            onValueChange,
            modifier,
            label = label,
            supportingText = supportingText,
            trailingIcon = trailingIcon,
            singleLine = singleLine,
            visualTransformation = visualTransformation,
            keyboardOptions = keyboardOptions,
        )
        return
    }
    var editing by remember { mutableStateOf(false) }
    // Set while the field gives up the focus and takes it back, which is what
    // starts the keyboard once it is no longer read-only.
    var reopening by remember { mutableStateOf(false) }
    val requester = remember { FocusRequester() }
    val focusManager = LocalFocusManager.current
    LaunchedEffect(reopening) {
        if (!reopening) return@LaunchedEffect
        focusManager.clearFocus()
        requester.tryFocus()
        reopening = false
    }
    OutlinedTextField(
        value,
        onValueChange,
        modifier
            .focusRequester(requester)
            .onFocusChanged { if (!it.isFocused && !reopening) editing = false }
            .onPreviewKeyEvent { event ->
                val ok = event.key == Key.DirectionCenter || event.key == Key.Enter || event.key == Key.NumPadEnter
                when {
                    editing || !ok -> false
                    event.type == KeyEventType.KeyUp -> {
                        editing = true
                        reopening = true
                        true
                    }
                    else -> true
                }
            },
        readOnly = !editing,
        label = label,
        supportingText = supportingText,
        trailingIcon = trailingIcon,
        singleLine = singleLine,
        visualTransformation = visualTransformation,
        keyboardOptions = keyboardOptions,
    )
}
