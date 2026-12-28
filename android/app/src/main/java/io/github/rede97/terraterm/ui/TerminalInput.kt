// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import android.view.KeyEvent
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import com.termux.terminal.KeyHandler

internal fun terminalKey(keyCode: Int, meta: Int, cursorApp: Boolean, keypadApp: Boolean): String? {
    var mode = 0
    if (meta and KeyEvent.META_ALT_ON != 0) mode = mode or KeyHandler.KEYMOD_ALT
    if (meta and KeyEvent.META_CTRL_ON != 0) mode = mode or KeyHandler.KEYMOD_CTRL
    if (meta and KeyEvent.META_SHIFT_ON != 0) mode = mode or KeyHandler.KEYMOD_SHIFT
    if (meta and KeyEvent.META_NUM_LOCK_ON != 0) mode = mode or KeyHandler.KEYMOD_NUM_LOCK
    // In normal mode KeyHandler emits LF for keypad Enter, but both Enter keys should submit CR.
    val key = if (!keypadApp && keyCode == KeyEvent.KEYCODE_NUMPAD_ENTER) KeyEvent.KEYCODE_ENTER else keyCode
    return KeyHandler.getCode(key, mode, cursorApp, keypadApp)
}

internal fun String.needsPasteReview(): Boolean = any { it.isISOControl() || it == '\u2028' || it == '\u2029' }

internal fun TextFieldValue.insertAtSelection(value: String) = TextFieldValue(
    text.replaceRange(selection.min, selection.max, value),
    TextRange(selection.min + value.length),
)

/** Only the first keystroke of a multi-character IME commit takes the pending modifiers. */
internal fun terminalText(text: String, meta: Int): ByteArray {
    val alt = meta and KeyEvent.META_ALT_ON != 0
    val bytes = (if (alt) "\u001b$text" else text).encodeToByteArray()
    if (meta and KeyEvent.META_CTRL_ON != 0) {
        val ctrl = when (val ch = text[0]) {
            in 'a'..'z', in '@'..'_' -> ch.code and 31
            ' ', '2', '`' -> 0
            in '3'..'7' -> 27 + (ch - '3')
            '/', '-' -> 31
            '8', '?' -> 127
            else -> return bytes
        }
        bytes[if (alt) 1 else 0] = ctrl.toByte()
    }
    return bytes
}
