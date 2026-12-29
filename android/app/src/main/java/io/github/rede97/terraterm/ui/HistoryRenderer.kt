// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Typeface
import com.termux.terminal.TerminalEmulator
import com.termux.terminal.TextStyle
import com.termux.terminal.WcWidth
import com.termux.view.TerminalRenderer
import io.github.rede97.reconsole.HistoryLine
import io.github.rede97.reconsole.HistoryRun
import io.github.rede97.terraterm.remote.Scrollback

/** Draw inert cells on the same grid as Termux. No page text enters a VT parser, including on resize. */
internal class HistoryRenderer(font: Typeface, size: Int, renderer: TerminalRenderer, private val inset: Int) {
    private val cell = renderer.fontWidth
    private val height = renderer.fontLineSpacing
    private val stroke = maxOf(1f, size / 16f)
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = font
        textSize = size.toFloat()
    }

    fun draw(canvas: Canvas, emulator: TerminalEmulator, scrollback: Scrollback): Int {
        if (scrollback.atBottom || scrollback.localTop != 0) return 0
        val palette = emulator.mColors.mCurrentColors
        val reverse = emulator.isReverseVideo
        return scrollback.visible(emulator.mColumns, emulator.mRows) { row, line, start, end ->
            val y = (row * height + inset).toFloat()
            if (reverse) {
                paint.color = palette[TextStyle.COLOR_INDEX_FOREGROUND]
                canvas.drawRect(0f, y, cell * emulator.mColumns, y + height, paint)
            }
            if (line == null) {
                setFont(0)
                paint.color = palette[if (reverse) TextStyle.COLOR_INDEX_BACKGROUND else TextStyle.COLOR_INDEX_FOREGROUND]
                canvas.drawText(if (scrollback.unavailable) "×" else "…", 0f, y + height - inset, paint)
            } else drawLine(canvas, palette, reverse, y, line, start, end)
        }
    }

    private fun drawLine(
        canvas: Canvas, palette: IntArray, reverse: Boolean, y: Float, line: HistoryLine, start: Int, end: Int,
    ) {
        val runs = line.runs
        val found = runs.binarySearchBy(start) { it.start }
        var run = if (found >= 0) found else -found - 2
        var from = start
        var column = 0
        while (from < end) {
            val until = minOf(end, runs.getOrNull(run + 1)?.start ?: end)
            val first = column
            var i = from
            while (i < until) {
                val point = line.text.codePointAt(i)
                column += if (point < 127) 1 else WcWidth.width(point)
                i += Character.charCount(point)
            }
            drawRun(canvas, palette, reverse, y, line.text, from, until, first * cell, column * cell, runs.getOrNull(run))
            from = until
            run++
        }
    }

    private fun setFont(flags: Int) {
        paint.textScaleX = 1f
        paint.isFakeBoldText = flags and 9 != 0 // Termux renders blink as bold.
        paint.textSkewX = if (flags and 4 != 0) -0.35f else 0f
        paint.isStrikeThruText = flags and 64 != 0
    }

    private fun color(value: Int, palette: IntArray, default: Int) = when (value) {
        -1 -> default
        in 0..255 -> palette[value]
        else -> value or Color.BLACK
    }

    private fun drawRun(
        canvas: Canvas, palette: IntArray, reverse: Boolean, y: Float, text: String, start: Int, end: Int,
        left: Float, right: Float, run: HistoryRun?,
    ) {
        val flags = run?.flags ?: 0
        val fg = run?.fg ?: -1
        val index = if (flags and 9 != 0 && fg in 0..7) fg + 8 else fg
        val fore = color(index, palette, palette[TextStyle.COLOR_INDEX_FOREGROUND])
        val back = color(run?.bg ?: -1, palette, palette[TextStyle.COLOR_INDEX_BACKGROUND])
        val invert = reverse xor (flags and 16 != 0)
        val background = if (invert) fore else back
        val foreground = if (invert) back else fore
        if (background != palette[if (reverse) TextStyle.COLOR_INDEX_FOREGROUND else TextStyle.COLOR_INDEX_BACKGROUND]) {
            paint.color = background
            canvas.drawRect(left, y, right, y + height, paint)
        }
        if (flags and 32 != 0) return
        setFont(flags)
        paint.color = if (flags and 2 == 0) foreground else Color.rgb(
            Color.red(foreground) * 2 / 3, Color.green(foreground) * 2 / 3, Color.blue(foreground) * 2 / 3)
        // Android fallback fonts can have very different advances for CJK and terminal symbols.
        val measured = paint.measureText(text, start, end)
        if (measured > 0f && right > left) paint.textScaleX = (right - left) / measured
        val baseline = y + height - inset
        canvas.drawTextRun(text, start, end, start, end, left, baseline, false, paint)
        if (flags and 128 != 0) canvas.drawRect(left, y, right, y + stroke, paint)
        if (flags shr 8 != 0) {
            paint.color = color(run?.underline ?: -1, palette, paint.color)
            canvas.drawRect(left, baseline + stroke, right, baseline + 2 * stroke, paint)
            if (flags shr 8 == 2) canvas.drawRect(left, baseline + 3 * stroke, right, baseline + 4 * stroke, paint)
        }
    }
}
