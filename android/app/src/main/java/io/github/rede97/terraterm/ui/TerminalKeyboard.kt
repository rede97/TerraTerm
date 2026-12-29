// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.text.input.TextFieldValue
import io.github.rede97.terraterm.LocalSettings
import io.github.rede97.terraterm.remote.ShellState
import io.github.rede97.terraterm.remote.ShellTab

/** Routing for the visible terminal only. The draft, unlike focus and modifiers, belongs to its tab. */
internal class TerminalKeyboard(
    private val tab: ShellTab,
    val view: TerminalSurface,
    private val settings: LocalSettings,
) {
    val active get() = tab.state == ShellState.Attached
    val local get() = active && settings.extraKeys && tab.localInput
    val focus = FocusRequester()
    var pendingPaste by mutableStateOf<String?>(null)
    var draft: TextFieldValue
        get() = tab.draft
        set(value) { if (local) tab.draft = value }

    private var once by mutableIntStateOf(0)
    var locked by mutableIntStateOf(0)
        private set
    val modifiers get() = once or locked

    fun toggle(mask: Int, lock: Boolean) {
        if (lock) {
            once = once and mask.inv()
            locked = locked xor mask
        } else if (locked and mask != 0) locked = locked and mask.inv()
        else once = once xor mask
    }

    fun consume(): Int {
        val mask = modifiers
        once = 0
        return mask
    }

    fun reset() { once = 0; locked = 0 }

    fun finishEditing() {
        if (draft.composition != null) tab.draft = draft.copy(composition = null)
    }

    fun switchMode() {
        reset()
        finishEditing()
        tab.localInput = !tab.localInput
    }

    fun paste(text: String) {
        if (!active || text.isEmpty()) return
        when {
            local -> draft = draft.insertAtSelection(text)
            text.needsPasteReview() -> pendingPaste = text
            else -> {
                view.bottom()
                tab.emulator.paste(text)
            }
        }
    }

    fun submit() {
        if (!local || pendingPaste != null) return
        val text = draft.text
        if (text.needsPasteReview()) {
            pendingPaste = text
            return
        }
        // Termux's editor sends the exact text; only a separate empty submission presses Enter.
        view.bottom()
        tab.send(text.ifEmpty { "\r" }.encodeToByteArray())
        draft = TextFieldValue()
    }

    fun confirmPaste() {
        val text = pendingPaste ?: return
        pendingPaste = null
        if (!active) return
        view.bottom()
        tab.emulator.paste(text)
        if (local) draft = TextFieldValue()
    }
}
