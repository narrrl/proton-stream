package io.narl.protonstream.ui

import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.VisualTransformation
import io.narl.protonstream.remote.PhoneRemoteTarget
import io.narl.protonstream.remote.RemoteField
import io.narl.protonstream.remote.fromPhone

/**
 * A text field that a remote can move past.
 *
 * On a phone this is `OutlinedTextField`. On a television a text field opens
 * the on-screen keyboard as soon as it takes the focus, so moving down a form
 * with the D-pad stopped at every field with a keyboard over the page. Here the
 * field takes the focus read-only, and opens for typing only when OK is
 * pressed on it; leaving it, or the keyboard's own Done, closes it again.
 *
 * While it has the focus a paired phone types into it, and OK from that phone
 * does not bring the TV's keyboard up. Except in a password field: the phone's
 * page is not encrypted, so a password is the TV's own keyboard's to type.
 *
 * [onImeAction] is what the keyboard's action key does besides closing it.
 */
@Composable
internal fun RemoteTextField(
    value: String,
    onValueChange: (String) -> Unit,
    modifier: Modifier = Modifier,
    label: String? = null,
    placeholder: String? = null,
    supportingText: @Composable (() -> Unit)? = null,
    leadingIcon: @Composable (() -> Unit)? = null,
    trailingIcon: @Composable (() -> Unit)? = null,
    singleLine: Boolean = false,
    visualTransformation: VisualTransformation = VisualTransformation.None,
    keyboardOptions: KeyboardOptions = KeyboardOptions.Default,
    onImeAction: (() -> Unit)? = null,
) {
    val labelText: @Composable (() -> Unit)? = label?.let { { Text(it) } }
    val placeholderText: @Composable (() -> Unit)? = placeholder?.let { { Text(it) } }
    if (!isTelevision()) {
        OutlinedTextField(
            value,
            onValueChange,
            modifier,
            label = labelText,
            placeholder = placeholderText,
            supportingText = supportingText,
            leadingIcon = leadingIcon,
            trailingIcon = trailingIcon,
            singleLine = singleLine,
            visualTransformation = visualTransformation,
            keyboardOptions = keyboardOptions,
            keyboardActions = onImeAction?.let { act -> KeyboardActions { act() } } ?: KeyboardActions.Default,
        )
        return
    }
    val password = keyboardOptions.keyboardType == KeyboardType.Password ||
        keyboardOptions.keyboardType == KeyboardType.NumberPassword
    var focused by remember { mutableStateOf(false) }
    val change by rememberUpdatedState(onValueChange)
    val name = label ?: placeholder ?: "Text"
    DisposableEffect(focused, name, password) {
        val field = object : RemoteField {
            override val label = name
            override val secret = password
            override fun type(text: String) = change(text)
        }
        if (focused) PhoneRemoteTarget.field = field
        onDispose { if (PhoneRemoteTarget.field === field) PhoneRemoteTarget.field = null }
    }
    var editing by remember { mutableStateOf(false) }
    // Set while the field gives up the focus and takes it back, which is what
    // starts the keyboard once it is no longer read-only.
    var reopening by remember { mutableStateOf(false) }
    val requester = remember { FocusRequester() }
    val focusManager = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current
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
            .onFocusChanged {
                focused = it.isFocused
                if (!it.isFocused && !reopening) editing = false
            }
            .onPreviewKeyEvent { event ->
                val towards = event.direction()
                val ok = event.key == Key.DirectionCenter || event.key == Key.Enter || event.key == Key.NumPadEnter
                when {
                    // The field would keep the arrows to move its cursor. While
                    // typing it may have left and right, from the TV's remote.
                    towards != null -> {
                        val leaves = !editing || event.nativeKeyEvent.fromPhone ||
                            towards == FocusDirection.Up || towards == FocusDirection.Down
                        if (leaves && event.type == KeyEventType.KeyDown) {
                            editing = false
                            focusManager.moveFocus(towards)
                        }
                        leaves
                    }
                    ok && event.nativeKeyEvent.fromPhone && !password -> true
                    // Closed with Back, the keyboard is gone and the field is
                    // still open for typing: OK brings it up again.
                    editing && event.key == Key.DirectionCenter -> {
                        if (event.type == KeyEventType.KeyUp) keyboard?.show()
                        true
                    }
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
        label = labelText,
        placeholder = placeholderText,
        supportingText = supportingText,
        leadingIcon = leadingIcon,
        trailingIcon = trailingIcon,
        singleLine = singleLine,
        visualTransformation = visualTransformation,
        keyboardOptions = keyboardOptions,
        keyboardActions = KeyboardActions {
            keyboard?.hide()
            editing = false
            onImeAction?.invoke()
        },
    )
}

private fun KeyEvent.direction(): FocusDirection? = when (key) {
    Key.DirectionUp -> FocusDirection.Up
    Key.DirectionDown -> FocusDirection.Down
    Key.DirectionLeft -> FocusDirection.Left
    Key.DirectionRight -> FocusDirection.Right
    else -> null
}
