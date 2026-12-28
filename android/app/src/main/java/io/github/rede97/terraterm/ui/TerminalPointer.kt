// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import android.view.KeyEvent
import android.view.MotionEvent
import com.termux.terminal.TerminalEmulator
import kotlin.math.abs

/** Coordinates are pixels relative to the first rendered cell. Positive scroll goes down. */
internal class TerminalPointer(
    private val emulator: TerminalEmulator,
    private val cellWidth: Float,
    private val lineHeight: Int,
    touchSlop: Int,
    private val canReport: () -> Boolean,
    private val scrollTranscript: (Int) -> Unit,
    private val send: (ByteArray) -> Unit,
) {
    private enum class Target { Transcript, Mouse, CursorKeys }

    private fun target(bypass: Boolean = false) = when {
        !canReport() || (bypass && !emulator.isAlternateBufferActive) -> Target.Transcript
        emulator.isMouseTrackingActive -> Target.Mouse
        emulator.isAlternateBufferActive -> Target.CursorKeys
        else -> Target.Transcript
    }

    private val slopSquared = touchSlop * touchSlop
    private var downTarget: Target? = null
    private var startX = 0f
    private var startY = 0f
    private var anchorY = 0f
    private var dragging = false
    private var localScroll = false
    private var held = 0
    private var lastColumn = 0
    private var lastRow = 0
    private var wheelTarget: Target? = null
    private var wheelRemainder = 0f

    private fun column(x: Float) = (x / cellWidth).toInt().coerceIn(0, emulator.mColumns - 1) + 1
    private fun row(y: Float) = (y / lineHeight).toInt().coerceIn(0, emulator.mRows - 1) + 1

    fun reset() {
        downTarget = null
        held = 0
        wheelTarget = null
    }

    fun cancel() {
        if (held != 0 && target() == Target.Mouse) buttons(0, lastColumn, lastRow)
        downTarget = null
        held = 0
    }

    // A zero button mask denotes a finger. Only a real mouse can start a remote drag.
    fun down(x: Float, y: Float, buttonState: Int) {
        cancel()
        val dest = target()
        if (buttonState != 0 && dest != Target.Mouse && buttonState and MotionEvent.BUTTON_PRIMARY == 0) return
        downTarget = dest
        localScroll = false
        if (buttonState != 0 && dest == Target.Mouse) {
            buttons(buttonState, column(x), row(y))
        } else {
            startX = x
            startY = y
            anchorY = y
            dragging = false
        }
    }

    // Two fingers keep local history accessible when an inline app captures the wheel.
    fun startLocalScroll(y: Float) {
        cancel()
        if (emulator.isAlternateBufferActive) return
        downTarget = Target.Transcript
        dragging = true
        localScroll = true
        anchorY = y
    }

    fun move(x: Float, y: Float, buttonState: Int) {
        val dest = downTarget ?: return
        if (dest != target(localScroll)) {
            reset()
            return
        }
        if (held != 0) {
            buttons(buttonState, column(x), row(y))
            return
        }
        if (!dragging) {
            val dx = x - startX
            val dy = y - startY
            if (dx * dx + dy * dy <= slopSquared && abs(dy) < lineHeight) return
            dragging = true
        }
        // Advance the anchor by whole lines only, preserving the signed sub-line distance.
        val lines = ((anchorY - y) / lineHeight).toInt()
        anchorY -= lines * lineHeight
        scroll(dest, lines, startX, startY)
    }

    /** True only for an ordinary tap that should open the keyboard or local editor. */
    fun up(x: Float, y: Float): Boolean {
        move(x, y, 0)
        val dest = downTarget ?: return false
        downTarget = null
        if (dragging) return false
        if (dest != Target.Mouse) return true
        val col = column(x)
        val line = row(y)
        emulator.sendMouseEvent(TerminalEmulator.MOUSE_LEFT_BUTTON, col, line, true)
        emulator.sendMouseEvent(TerminalEmulator.MOUSE_LEFT_BUTTON, col, line, false)
        return false
    }

    private fun buttons(state: Int, col: Int, line: Int) {
        dragging = true
        val changed = held xor state
        fun report(mask: Int, code: Int) {
            if (changed and mask != 0) emulator.sendMouseEvent(code, col, line, state and mask != 0)
        }
        report(MotionEvent.BUTTON_PRIMARY, TerminalEmulator.MOUSE_LEFT_BUTTON)
        report(MotionEvent.BUTTON_TERTIARY, 1) // Middle
        report(MotionEvent.BUTTON_SECONDARY, 2) // Right
        if (changed == 0 && state and MotionEvent.BUTTON_PRIMARY != 0 && (col != lastColumn || line != lastRow)) {
            // Termux suppresses motion in press/release-only mode (DECSET 1000).
            emulator.sendMouseEvent(TerminalEmulator.MOUSE_LEFT_BUTTON_MOVED, col, line, true)
        }
        held = state
        lastColumn = col
        lastRow = line
    }

    fun wheel(x: Float, y: Float, ticks: Float, shift: Boolean) {
        val dest = target(shift)
        if (wheelTarget != dest) {
            wheelTarget = dest
            wheelRemainder = 0f
        }
        // AXIS_VSCROLL is positive towards older lines. Bound a single sample to a page.
        val page = emulator.mRows.toFloat()
        wheelRemainder -= ticks.coerceIn(-page, page)
        val lines = wheelRemainder.toInt()
        wheelRemainder -= lines
        scroll(dest, lines, x, y)
    }

    private fun scroll(dest: Target, lines: Int, x: Float, y: Float) {
        if (lines == 0) return
        when (dest) {
            Target.Transcript -> scrollTranscript(lines)
            Target.Mouse -> {
                val button = if (lines < 0) TerminalEmulator.MOUSE_WHEELUP_BUTTON else TerminalEmulator.MOUSE_WHEELDOWN_BUTTON
                val col = column(x)
                val line = row(y)
                repeat(abs(lines)) { emulator.sendMouseEvent(button, col, line, true) }
            }
            Target.CursorKeys -> {
                val key = if (lines < 0) KeyEvent.KEYCODE_DPAD_UP else KeyEvent.KEYCODE_DPAD_DOWN
                val sequence = checkNotNull(terminalKey(key, 0, emulator.isCursorKeysApplicationMode, emulator.isKeypadApplicationMode))
                send(sequence.repeat(abs(lines)).encodeToByteArray())
            }
        }
    }
}
