package io.narl.protonstream.remote

import android.app.Activity
import android.os.SystemClock
import android.view.InputDevice
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.View
import android.view.WindowManager
import android.view.inputmethod.InputMethodManager
import android.view.inspector.WindowInspector
import androidx.activity.findViewTreeOnBackPressedDispatcherOwner
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner

/**
 * Whether a phone sent this key rather than the TV's own remote.
 *
 * A text field asks: OK from the remote opens the TV's keyboard, and OK from a
 * phone does not, since the phone has a keyboard of its own.
 */
internal val KeyEvent.fromPhone: Boolean get() = scanCode == PHONE_SCAN_CODE

/**
 * A key pressed and let go, wherever a real remote's would land.
 *
 * That is the window in front, not the activity: a dialog, a menu and a popup
 * are windows of their own, and keys sent to the activity moved the focus on
 * the page behind them.
 *
 * An open on-screen keyboard is put away first. It is another app's window, so
 * a phone cannot move about in it; Back and OK do no more than that.
 */
internal fun Activity.pressFromPhone(code: Int) {
    // Behind another app, or the launcher, there is nobody to press a key for.
    val started = (this as? LifecycleOwner)?.lifecycle?.currentState?.isAtLeast(Lifecycle.State.STARTED)
    if (started == false) return
    val window = frontWindow() ?: return
    val keyboardWasOpen = window.hideKeyboard()
    when (code) {
        KeyEvent.KEYCODE_BACK -> if (!keyboardWasOpen) window.back()
        KeyEvent.KEYCODE_DPAD_CENTER -> if (!keyboardWasOpen) window.press(code)
        else -> window.press(code)
    }
}

/**
 * The root of the app's last opened window that takes keys. Not the one that
 * has the focus: a dialog just opened has not been given it yet, and a key
 * would still go to the page behind it.
 */
private fun Activity.frontWindow(): View? = WindowInspector.getGlobalWindowViews().lastOrNull { root ->
    val flags = (root.layoutParams as? WindowManager.LayoutParams)?.flags ?: 0
    root.isAttachedToWindow && root.isShown && flags and WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE == 0
} ?: window?.decorView

/** Put the on-screen keyboard away; false if it was not up. */
private fun View.hideKeyboard(): Boolean {
    val up = ViewCompat.getRootWindowInsets(this)?.isVisible(WindowInsetsCompat.Type.ime()) == true
    if (up) context.getSystemService(InputMethodManager::class.java)?.hideSoftInputFromWindow(windowToken, 0)
    return up
}

/**
 * Back, which since Android 13 is no key: the system calls back the window in
 * front, and a dispatched KEYCODE_BACK reaches nobody. A popup inside a window
 * still listens for the key.
 */
private fun View.back() {
    val type = (layoutParams as? WindowManager.LayoutParams)?.type ?: 0
    val owner = findViewTreeOnBackPressedDispatcherOwner()
        .takeIf { type < WindowManager.LayoutParams.FIRST_SUB_WINDOW }
    if (owner != null) owner.onBackPressedDispatcher.onBackPressed() else press(KeyEvent.KEYCODE_BACK)
}

private fun View.press(code: Int) {
    val input = context.getSystemService(InputMethodManager::class.java).takeIf { hasWindowFocus() }
    val now = SystemClock.uptimeMillis()
    for (action in intArrayOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP)) {
        val event = KeyEvent(
            now, SystemClock.uptimeMillis(), action, code, 0, 0,
            KeyCharacterMap.VIRTUAL_KEYBOARD, PHONE_SCAN_CODE, 0, InputDevice.SOURCE_KEYBOARD,
        )
        // Through the window's own input queue where it takes keys, which also
        // moves the focus in a web page and leaves touch mode.
        if (input != null) input.dispatchKeyEventFromInputMethod(this, event) else dispatchKeyEvent(event)
    }
}

/** On every key a phone sends, and on no remote's. */
private const val PHONE_SCAN_CODE = 0x7073
