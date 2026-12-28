// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import android.view.KeyEvent
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class TerminalInputTest {
    @Test fun navigationTracksApplicationModeAndAndroidModifiers() {
        assertEquals("\u001b[A", terminalKey(KeyEvent.KEYCODE_DPAD_UP, 0, false, false))
        assertEquals("\u001bOA", terminalKey(KeyEvent.KEYCODE_DPAD_UP, 0, true, false))
        assertEquals("\u001b[1;5D", terminalKey(KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.META_CTRL_ON, true, false))
        assertEquals("\u001b[Z", terminalKey(KeyEvent.KEYCODE_TAB, KeyEvent.META_SHIFT_ON, false, false))
        assertEquals("\u001bOF", terminalKey(KeyEvent.KEYCODE_MOVE_END, 0, true, false))
    }

    @Test fun shellEnterAndEditingKeysRemainDistinct() {
        assertEquals("\r", terminalKey(KeyEvent.KEYCODE_ENTER, 0, false, false))
        assertEquals("\r", terminalKey(KeyEvent.KEYCODE_NUMPAD_ENTER, 0, false, false))
        assertEquals("\u001bOM", terminalKey(KeyEvent.KEYCODE_NUMPAD_ENTER, 0, false, true))
        assertEquals("\u007f", terminalKey(KeyEvent.KEYCODE_DEL, 0, false, false))
        assertEquals("\b", terminalKey(KeyEvent.KEYCODE_DEL, KeyEvent.META_CTRL_ON, false, false))
        assertEquals("\u001b[3~", terminalKey(KeyEvent.KEYCODE_FORWARD_DEL, 0, false, false))
    }

    @Test fun controlAndAltPreserveTheRemainderOfAnImeCommit() {
        val ctrl = KeyEvent.META_CTRL_ON
        assertEquals("\u001b\u0003中文", terminalText("C中文", ctrl or KeyEvent.META_ALT_ON).decodeToString())
        assertEquals("\u0000", terminalText(" ", ctrl).decodeToString())
        assertEquals("\u001b", terminalText("[", ctrl).decodeToString())
        assertEquals("\u001f", terminalText("/", ctrl).decodeToString())
        assertEquals("测试𠮷", terminalText("测试𠮷", ctrl).decodeToString())
    }

    @Test fun localPunctuationReplacesAReverseSelectionAndContinuesAtTheCursor() {
        val value = TextFieldValue("echo 你好xxx𠮷", TextRange(10, 7), composition = TextRange(7, 10))
        val edited = value.insertAtSelection("|").insertAtSelection("cat ")
        assertEquals(TextFieldValue("echo 你好|cat 𠮷", TextRange(12)), edited)
    }

    @Test fun pastedUnicodeAdvancesByUtf16OffsetsAndKeepsControlCharactersForReview() {
        val draft = TextFieldValue("ab", TextRange(1)).insertAtSelection("𠮷\n")
        assertTrue(draft.text.needsPasteReview())
        assertEquals("a𠮷\n/b", draft.insertAtSelection("/").text)
    }

    @Test fun anImeCannotCommitACommandOrEscapeSequenceAsPlainText() {
        assertFalse("echo 你好".needsPasteReview())
        for (control in listOf("\r", "\n", "\t", "\u0000", "\u001b", "\u007f", "\u009b", "\u2028", "\u2029")) {
            assertTrue("echo ok${control}whoami".needsPasteReview())
        }
    }
}
