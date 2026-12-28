// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import android.view.MotionEvent
import com.termux.terminal.TerminalEmulator
import com.termux.terminal.TerminalOutput
import io.github.rede97.terraterm.remote.TerminalHints
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayOutputStream

class TerminalPointerTest {
    private val sent = ByteArrayOutputStream()
    private val terminal = TerminalEmulator(object : TerminalOutput() {
        override fun write(data: ByteArray, offset: Int, count: Int) = sent.write(data, offset, count)
        override fun onColorsChanged() = Unit
        override fun titleChanged(oldTitle: String?, newTitle: String?) { error("Unexpected title") }
        override fun onCopyTextToClipboard(text: String?) { error("Unexpected copy") }
        override fun onPasteTextFromClipboard() { error("Unexpected paste") }
        override fun onBell() { error("Unexpected bell") }
    }, 100, 36, 8, 16, 200, null)
    private var direct = true
    private var transcript = 0
    private val pointer = TerminalPointer(terminal, 7.5f, 16, 4, { direct }, { transcript += it }, { sent.write(it) })

    private val hints = TerminalHints { error("Unexpected directory") }

    private fun modes(sequence: String) {
        val bytes = sequence.encodeToByteArray()
        hints.appendTo(terminal, bytes, bytes.size)
    }

    @Test fun ompReattachmentEnablesMouseWithout1000AndStopsAfterReset() {
        for (c in "\u001bc\u001b[?1049h\u001b[?1003h\u001b[?1006h") modes(c.toString())
        pointer.down(18f, 17f, 0)
        assertFalse(pointer.up(18f, 17f))
        pointer.wheel(18f, 17f, -1f, false)
        modes("\u001b[?1003;1006l")
        pointer.wheel(18f, 17f, -1f, false)
        assertEquals("\u001b[<0;3;2M\u001b[<0;3;2m\u001b[<65;3;2M\u001b[B", sent.toString())
    }

    @Test fun modeSwitchesDoNotLeaveStaleMouseReporting() {
        modes("\u001b[?1003;1006h")
        modes("\u001b[?1002h\u001b[?1003l")
        pointer.wheel(0f, 0f, 1f, false)
        modes("\u001b[?1002l")
        pointer.wheel(0f, 0f, 1f, false)
        modes("\u001b[?1003h\u001bc")
        pointer.wheel(0f, 0f, 1f, false)
        assertEquals("\u001b[<64;1;1M", sent.toString())
        assertEquals(-2, transcript)
    }

    @Test fun privateSequencesInsideStringsAndAfterSoftResetCannotCaptureTaps() {
        modes("\u001bPdata\u001b[?1003h\u001b\\")
        pointer.down(0f, 0f, 0)
        assertTrue(pointer.up(0f, 0f))
        modes("\u001b[?1003h\u001b[!p")
        pointer.down(0f, 0f, 0)
        assertTrue(pointer.up(0f, 0f))
        assertEquals(0, sent.size())
    }

    @Test fun tapReportsOneBasedCellsAndNeverOpensTheKeyboardInMouseMode() {
        modes("\u001b[?1000h\u001b[?1006h")
        pointer.down(15f, 16f, 0)
        assertFalse(pointer.up(15f, 16f))
        pointer.down(-1f, 600f, 0)
        assertFalse(pointer.up(-1f, 600f))
        assertEquals("\u001b[<0;3;2M\u001b[<0;3;2m\u001b[<0;1;36M\u001b[<0;1;36m", sent.toString())
    }

    @Test fun swipeAccumulatesSignedPixelsAtTheOriginalCellAndCountsTheFinalSample() {
        modes("\u001b[?1002h\u001b[?1006h")
        pointer.down(10f, 100f, 0)
        pointer.move(20f, 91f, 0)
        pointer.move(20f, 79f, 0) // One row down, five pixels left over.
        pointer.move(20f, 96f, 0) // The reversal is only twelve pixels past the anchor.
        assertEquals("\u001b[<65;2;7M", sent.toString())
        assertFalse(pointer.up(20f, 116f))
        assertEquals("\u001b[<65;2;7M\u001b[<64;2;7M\u001b[<64;2;7M", sent.toString())
    }

    @Test fun subRowDragCancellationAndLostInputSeatCannotBecomeClicks() {
        modes("\u001b[?1000h\u001b[?1006h")
        pointer.down(0f, 0f, 0)
        pointer.move(8f, 3f, 0)
        assertFalse(pointer.up(0f, 0f))
        pointer.down(0f, 0f, 0)
        pointer.cancel()
        assertFalse(pointer.up(0f, 0f))
        pointer.down(0f, 0f, 0)
        direct = false
        assertFalse(pointer.up(0f, 0f))
        pointer.wheel(0f, 0f, 2f, false)
        pointer.down(0f, 0f, 0)
        assertTrue(pointer.up(0f, 0f))
        assertEquals(-2, transcript)
        assertEquals(0, sent.size())
    }

    @Test fun legacyMouseUsesRawHighBytesAndFractionalWheelTicks() {
        modes("\u001b[?1000h")
        pointer.down(800f, -2f, MotionEvent.BUTTON_SECONDARY)
        assertFalse(pointer.up(800f, -2f))
        pointer.wheel(800f, 0f, 0.75f, false)
        pointer.wheel(800f, 0f, -0.25f, false)
        pointer.wheel(800f, 0f, 0.5f, false)
        assertEquals("\u001b[M\"\u0084!\u001b[M#\u0084!\u001b[M`\u0084!", sent.toString(Charsets.ISO_8859_1.name()))
    }

    @Test fun mouseDragReportsOnlyCellChangesAndCancellationReleasesTheButton() {
        modes("\u001b[?1002h\u001b[?1006h")
        pointer.down(0f, 0f, MotionEvent.BUTTON_PRIMARY)
        pointer.move(1f, 2f, MotionEvent.BUTTON_PRIMARY)
        pointer.move(8f, 18f, MotionEvent.BUTTON_PRIMARY)
        pointer.cancel()
        pointer.down(0f, 0f, MotionEvent.BUTTON_TERTIARY)
        assertFalse(pointer.up(0f, 0f))
        assertEquals("\u001b[<0;1;1M\u001b[<32;2;2M\u001b[<0;2;2m\u001b[<1;1;1M\u001b[<1;1;1m", sent.toString())
    }

    @Test fun twoFingersAndShiftWheelKeepInlineHistoryReachableWithoutClicking() {
        modes("\u001b[?1000h\u001b[?1006h")
        pointer.down(0f, 8f, 0)
        pointer.startLocalScroll(30f)
        pointer.move(0f, 63f, 0)
        pointer.cancel()
        assertFalse(pointer.up(0f, 8f))
        pointer.wheel(0f, 0f, -1f, true)
        assertEquals(-1, transcript)
        assertEquals(0, sent.size())
    }

    @Test fun alternateBufferUsesCursorModeButMouseTrackingHasPriority() {
        pointer.wheel(0f, 0f, 1f, false)
        modes("\u001b[?1049h")
        pointer.wheel(0f, 0f, 2f, false)
        modes("\u001b[?1h")
        pointer.down(0f, 32f, 0)
        assertFalse(pointer.up(0f, 16f))
        modes("\u001b[?1000h\u001b[?1006h")
        pointer.wheel(15f, 16f, -1f, false)
        assertEquals(-1, transcript)
        assertEquals("\u001b[A\u001b[A\u001bOB\u001b[<65;3;2M", sent.toString())
    }
}
