// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import android.content.ClipboardManager
import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.Typeface
import android.os.Build
import android.os.Bundle
import android.text.InputType
import android.text.Selection
import android.view.InputDevice
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.accessibility.AccessibilityNodeInfo
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import android.widget.TextView
import androidx.core.graphics.withClip
import com.termux.terminal.TerminalEmulator
import com.termux.terminal.TextStyle
import com.termux.view.TerminalRenderer
import io.github.rede97.terraterm.remote.Scrollback
import kotlin.math.ceil
import kotlin.math.roundToInt

internal class TerminalSurface(context: Context) : View(context) {
    private lateinit var emulator: TerminalEmulator
    private lateinit var renderer: TerminalRenderer
    private lateinit var resize: (Int, Int, Int, Int) -> Unit
    private lateinit var send: (ByteArray) -> Unit
    private lateinit var modifiers: () -> Int
    private lateinit var paste: (String) -> Unit
    private val preedit = Paint(Paint.ANTI_ALIAS_FLAG).apply { isUnderlineText = true }
    private var topInset = 0
    private var columns = 0
    private var rows = 0
    private lateinit var scrollback: Scrollback
    private lateinit var historyRenderer: HistoryRenderer
    private lateinit var pointer: TerminalPointer
    private var mouseReporting = false
    private lateinit var directInput: () -> Boolean
    private val ime = context.getSystemService(InputMethodManager::class.java)!!
    private var wantsIme = false
    private var localEditor: (() -> Unit)? = null
    private var editor: TerminalEditor? = null
    private var accent = 0
    private val interactive get() = isEnabled && isShown && hasWindowFocus() && directInput()
    private var inputGeneration = 0

    init {
        isEnabled = false
        importantForAutofill = IMPORTANT_FOR_AUTOFILL_NO
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            importantForContentCapture = IMPORTANT_FOR_CONTENT_CAPTURE_NO
        }
    }

    fun bind(
        emulator: TerminalEmulator,
        scrollback: Scrollback,
        typeface: Typeface,
        textSizePx: Int,
        enabled: Boolean,
        resize: (cols: Int, rows: Int, cellWidth: Int, cellHeight: Int) -> Unit,
        send: (ByteArray) -> Unit,
        modifiers: () -> Int,
        paste: (String) -> Unit,
        localEditor: (() -> Unit)?,
        directInput: () -> Boolean,
        mouseReporting: Boolean,
    ) {
        val changed = !this::emulator.isInitialized || this.emulator !== emulator
        val fontChanged = !::renderer.isInitialized || preedit.typeface != typeface || preedit.textSize != textSizePx.toFloat()
        val direct = enabled && localEditor == null
        val resumeDirect = direct && this.localEditor != null
        val inputChanged = changed || isEnabled != direct || isClickable != enabled
        this.localEditor = localEditor
        this.directInput = directInput
        this.mouseReporting = mouseReporting
        if (inputChanged) stopEditing()
        this.emulator = emulator
        this.scrollback = scrollback
        this.resize = resize
        this.send = send
        this.modifiers = modifiers
        this.paste = paste
        if (fontChanged) {
            renderer = TerminalRenderer(textSizePx, typeface)
            preedit.typeface = typeface
            preedit.textSize = textSizePx.toFloat()
            // TerminalRenderer starts the first cell at lineSpacing + ceil(ascent).
            topInset = renderer.fontLineSpacing + ceil(preedit.ascent()).toInt()
            historyRenderer = HistoryRenderer(typeface, textSizePx, renderer, topInset)
        }
        if (inputChanged) {
            isEnabled = direct
            isClickable = enabled
            isFocusable = direct
            isFocusableInTouchMode = direct
            if (direct && isAttachedToWindow) {
                // Compose drains the outgoing field's IME hide on the next frame.
                // Rebind after that frame, not before the queued hide.
                if (resumeDirect) postOnAnimation { post { if (interactive) showIme() } }
                else focusForTyping()
            }
        }
        if (changed || fontChanged) {
            pointer = TerminalPointer(
                emulator, renderer.fontWidth, renderer.fontLineSpacing, ViewConfiguration.get(context).scaledTouchSlop,
                canReport = { this.mouseReporting && interactive && scrollback.atBottom },
                scrollTranscript = ::scrollTranscript, send = { this.send(it) },
            )
            columns = 0
            updateGrid()
            invalidate()
        }
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) = updateGrid()

    private fun updateGrid() {
        if (!::renderer.isInitialized) return
        val w = width - paddingLeft - paddingRight
        val h = height - paddingTop - paddingBottom - topInset
        if (w <= 0 || h <= 0) return
        val cols = (w / renderer.fontWidth).toInt().coerceIn(2, 500)
        val lines = (h / renderer.fontLineSpacing).coerceIn(2, 300)
        if (cols == columns && lines == rows) return
        columns = cols
        rows = lines
        resize(cols, lines, renderer.fontWidth.roundToInt().coerceAtLeast(1), renderer.fontLineSpacing)
        scrollback.sync(emulator)
    }

    fun screenChanged() {
        if (!::emulator.isInitialized) return
        scrollback.sync(emulator)
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        if (!::renderer.isInitialized) return
        val palette = emulator.mColors.mCurrentColors
        // AndroidView shares its parent canvas. Clip even the initial clear and reverse-video fills.
        canvas.withClip(paddingLeft, paddingTop, width - paddingRight, height - paddingBottom) {
            drawColor(palette[TextStyle.COLOR_INDEX_BACKGROUND])
            translate(paddingLeft.toFloat(), paddingTop.toFloat())
            val above = historyRenderer.draw(this, emulator, scrollback)
            if (above == 0) renderer.render(emulator, this, scrollback.localTop, 1, 0, 0, 0)
            else if (above < emulator.mRows) {
                val offset = above * renderer.fontLineSpacing
                // Clip Termux's reverse-video clear to the visible portion of the live screen.
                withClip(0, topInset + offset, width, topInset + emulator.mRows * renderer.fontLineSpacing) {
                    translate(0f, offset.toFloat())
                    renderer.render(emulator, this, 0, 1, 0, 0, 0)
                }
            }
            val text = editor?.editable
            if (!text.isNullOrEmpty() && scrollback.atBottom) {
                val length = preedit.measureText(text, 0, text.length)
                val x = minOf(emulator.cursorCol * renderer.fontWidth, this@TerminalSurface.width - paddingLeft - paddingRight - length)
                val y = ((emulator.cursorRow + 1) * renderer.fontLineSpacing).toFloat()
                preedit.color = palette[TextStyle.COLOR_INDEX_BACKGROUND]
                drawRect(x, y + topInset - renderer.fontLineSpacing, x + length, y + topInset, preedit)
                preedit.color = palette[TextStyle.COLOR_INDEX_FOREGROUND]
                drawText(text, 0, text.length, x, y, preedit)
            }
        }
    }

    private fun scrollTranscript(lines: Int) {
        scrollback.scroll(lines, emulator)
        invalidate()
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        if (!::pointer.isInitialized) return false
        val x = event.x - paddingLeft
        val top = paddingTop + topInset
        val y = (if (event.pointerCount == 2) (event.y + event.getY(1)) / 2 else event.y) - top
        // Android sends the complete button mask on DOWN/MOVE/UP as well as duplicate
        // generic BUTTON_PRESS/RELEASE events. Use just the touch stream for buttons.
        val mouse = event.isFromSource(InputDevice.SOURCE_MOUSE) || event.getToolType(0) == MotionEvent.TOOL_TYPE_MOUSE
        val buttons = when {
            !mouse -> 0
            event.buttonState == 0 -> MotionEvent.BUTTON_PRIMARY
            else -> event.buttonState
        }
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                if (interactive && !isFocused) requestFocus()
                pointer.down(x, y, buttons)
            }
            MotionEvent.ACTION_POINTER_DOWN -> {
                if (event.pointerCount == 2 && !mouse) pointer.startLocalScroll(y)
                else pointer.cancel()
            }
            MotionEvent.ACTION_MOVE -> {
                if (!mouse && event.pointerCount == 1) {
                    for (i in 0 until event.historySize) {
                        pointer.move(event.getHistoricalX(i) - paddingLeft, event.getHistoricalY(i) - top, 0)
                    }
                }
                pointer.move(x, y, buttons)
            }
            MotionEvent.ACTION_POINTER_UP, MotionEvent.ACTION_CANCEL -> pointer.cancel()
            MotionEvent.ACTION_UP -> if (pointer.up(x, y)) performClick()
        }
        return true
    }

    override fun onGenericMotionEvent(event: MotionEvent): Boolean {
        if (::pointer.isInitialized && event.actionMasked == MotionEvent.ACTION_SCROLL) {
            val ticks = event.getAxisValue(MotionEvent.AXIS_VSCROLL)
            if (ticks != 0f) {
                pointer.wheel(event.x - paddingLeft, event.y - paddingTop - topInset, ticks,
                    event.metaState and KeyEvent.META_SHIFT_ON != 0)
                return true
            }
        }
        return super.onGenericMotionEvent(event)
    }

    override fun performClick(): Boolean {
        localEditor?.let {
            it()
            return true
        }
        if (!interactive) return false
        super.performClick()
        showIme()
        return true
    }

    private fun showIme() {
        wantsIme = true
        requestFocus()
        // An explicit tap is also a recovery path when the IME reports itself
        // visible but no longer has a usable editor.
        resetEditor()
        ime.restartInput(this)
        ime.showSoftInput(this, 0)
    }

    override fun getAccessibilityClassName(): CharSequence = if (isEnabled) EditText::class.java.name else TextView::class.java.name

    override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
        super.onInitializeAccessibilityNodeInfo(info)
        info.isEditable = isEnabled
        info.isMultiLine = true
        if (isEnabled) info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_PASTE)
    }

    override fun performAccessibilityAction(action: Int, arguments: Bundle?): Boolean =
        if (action == AccessibilityNodeInfo.ACTION_PASTE) pasteClipboard() else super.performAccessibilityAction(action, arguments)

    fun bottom() {
        if (!scrollback.atBottom) {
            scrollback.bottom()
            invalidate()
        }
    }

    private fun pasteClipboard(): Boolean {
        if (!interactive) return false
        val clip = context.getSystemService(ClipboardManager::class.java)?.primaryClip ?: return false
        val text = clip.getItemAt(0).text ?: return false
        if (text.isEmpty()) return false
        bottom()
        paste(text.toString())
        return true
    }

    fun type(text: String) {
        if (!interactive || text.isEmpty()) return
        bottom()
        if (text.needsPasteReview()) paste(text) else send(terminalText(text, modifiers()))
    }

    fun press(keyCode: Int) {
        if (interactive) keyDown(keyCode, null)
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        if (!interactive || event.isSystem || event.isMetaPressed || KeyEvent.isModifierKey(keyCode)) return false
        return keyDown(keyCode, event)
    }

    override fun onKeyMultiple(keyCode: Int, repeatCount: Int, event: KeyEvent): Boolean {
        if (!interactive || keyCode != KeyEvent.KEYCODE_UNKNOWN) return false
        type(event.characters ?: return false)
        return true
    }

    private fun keyDown(keyCode: Int, event: KeyEvent?): Boolean {
        if (keyCode == KeyEvent.KEYCODE_BACK) return false
        if (keyCode == KeyEvent.KEYCODE_PASTE || (event?.isShiftPressed == true &&
                (keyCode == KeyEvent.KEYCODE_INSERT || (event.isCtrlPressed && keyCode == KeyEvent.KEYCODE_V)))) {
            return pasteClipboard()
        }
        val connection = editor
        val composing = connection?.editable
        if (connection != null && !composing.isNullOrEmpty()) {
            when (keyCode) {
                KeyEvent.KEYCODE_DEL -> return connection.deleteSurroundingText(1, 0)
                KeyEvent.KEYCODE_ESCAPE -> return connection.commitText("", 1)
                KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER ->
                    return connection.commitText(composing, 1)
            }
        }
        val physical = event?.metaState ?: 0
        val meta = physical or modifiers()
        val sequence = terminalKey(keyCode, meta, emulator.isCursorKeysApplicationMode, emulator.isKeypadApplicationMode)
        if (sequence != null) {
            accent = 0
            bottom()
            send(sequence.encodeToByteArray())
            return true
        }
        // Let the keyboard layout handle Shift and AltGr, but encode terminal Ctrl/Alt ourselves.
        val altGr = physical and KeyEvent.META_ALT_RIGHT_ON != 0
        val layout = physical and (KeyEvent.META_SHIFT_ON or KeyEvent.META_CAPS_LOCK_ON or KeyEvent.META_NUM_LOCK_ON)
        val unicode = event?.getUnicodeChar(if (altGr) layout or KeyEvent.META_ALT_ON or KeyEvent.META_ALT_RIGHT_ON else layout)
            ?: KeyCharacterMap.load(KeyCharacterMap.VIRTUAL_KEYBOARD).get(keyCode, 0)
        if (unicode == 0) return false
        if (unicode and KeyCharacterMap.COMBINING_ACCENT != 0) {
            accent = unicode and KeyCharacterMap.COMBINING_ACCENT_MASK
            return true
        }
        val code = if (accent == 0) unicode else KeyCharacterMap.getDeadChar(accent, unicode)
        val text = if (code in 1..0xffff) code.toChar().toString() else buildString {
            if (code == 0) appendCodePoint(accent)
            appendCodePoint(if (code == 0) unicode else code)
        }
        accent = 0
        bottom()
        send(terminalText(text, if (altGr) meta and KeyEvent.META_ALT_ON.inv() else meta))
        return true
    }

    // A Compose popup still owns window focus while it swaps the active AndroidView.
    // Wait for the new view to be laid out before routing hardware keys to it.
    private fun focusForTyping() {
        post {
            if (!interactive) return@post
            if (!isFocused) requestFocus()
            if (wantsIme && isFocused && editor == null) ime.restartInput(this)
        }
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        if (isEnabled) focusForTyping()
    }

    override fun onWindowFocusChanged(hasWindowFocus: Boolean) {
        super.onWindowFocusChanged(hasWindowFocus)
        if (!hasWindowFocus && ::pointer.isInitialized) pointer.reset()
        if (hasWindowFocus && isEnabled) focusForTyping()
    }

    override fun onDetachedFromWindow() {
        stopEditing()
        super.onDetachedFromWindow()
    }

    override fun onFocusChanged(gainFocus: Boolean, direction: Int, previouslyFocusedRect: Rect?) {
        if (!gainFocus) stopEditing()
        super.onFocusChanged(gainFocus, direction, previouslyFocusedRect)
    }

    private fun resetEditor() {
        inputGeneration++
        accent = 0
        editor = null
        invalidate()
    }

    private fun stopEditing() {
        if (::pointer.isInitialized) pointer.reset()
        resetEditor()
        if (!wantsIme) return
        wantsIme = false
        if (localEditor == null) ime.hideSoftInputFromWindow(windowToken, 0)
        if (isFocused) ime.restartInput(this)
    }

    override fun onCheckIsTextEditor() = isEnabled && wantsIme

    override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection? {
        if (!onCheckIsTextEditor()) return null
        outAttrs.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        outAttrs.imeOptions = EditorInfo.IME_ACTION_GO or EditorInfo.IME_FLAG_NO_EXTRACT_UI or
            EditorInfo.IME_FLAG_NO_FULLSCREEN or EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
        outAttrs.initialSelStart = 0
        outAttrs.initialSelEnd = 0
        return TerminalEditor()
    }

    // Keep only preedit in the Editable. Never expose screen contents or previous commits to an IME.
    private inner class TerminalEditor : BaseInputConnection(this@TerminalSurface, true) {
        private val generation = inputGeneration
        private var closed = false
        private val active get() = !closed && wantsIme && generation == inputGeneration && interactive && isFocused
        private val buffer get() = checkNotNull(editable)

        // Android can create several connections during a switch, then send
        // input to an earlier one. Creation alone must not steal its preedit.
        private fun acceptInput(): Boolean {
            if (!active) return false
            if (editor !== this) {
                editor = this
                invalidate()
            }
            return true
        }

        private fun changed() {
            val text = buffer
            ime.updateSelection(this@TerminalSurface, Selection.getSelectionStart(text), Selection.getSelectionEnd(text),
                BaseInputConnection.getComposingSpanStart(text), BaseInputConnection.getComposingSpanEnd(text))
            invalidate()
        }

        override fun setComposingText(text: CharSequence, newCursorPosition: Int): Boolean {
            if (!acceptInput()) return false
            super.setComposingText(text, newCursorPosition)
            bottom()
            changed()
            return true
        }

        override fun commitText(text: CharSequence, newCursorPosition: Int): Boolean {
            if (!acceptInput()) return false
            val committed = text.toString()
            if (buffer.isNotEmpty()) {
                buffer.clear()
                changed()
            }
            type(committed)
            return true
        }

        override fun finishComposingText(): Boolean {
            if (!active) return false
            // Android calls this during an IME switch even without a candidate
            // selection. Only commitText or an explicit Enter may send preedit.
            if (buffer.isNotEmpty()) {
                buffer.clear()
                if (editor === this) changed()
            }
            return true
        }

        override fun closeConnection() {
            closed = true
            if (editor === this) {
                editor = null
                invalidate()
            }
            super.closeConnection()
        }

        override fun sendKeyEvent(event: KeyEvent) = acceptInput() && dispatchKeyEvent(event)

        override fun performEditorAction(actionCode: Int): Boolean = acceptInput() && keyDown(KeyEvent.KEYCODE_ENTER, null)

        override fun performContextMenuAction(id: Int): Boolean = active &&
            (id == android.R.id.paste || id == android.R.id.pasteAsPlainText) && pasteClipboard()

        override fun deleteSurroundingText(beforeLength: Int, afterLength: Int) =
            deleteSurroundingTextInCodePoints(beforeLength, afterLength)

        override fun deleteSurroundingTextInCodePoints(beforeLength: Int, afterLength: Int): Boolean {
            if (!acceptInput()) return false
            if (buffer.isNotEmpty()) {
                super.finishComposingText()
                super.deleteSurroundingTextInCodePoints(beforeLength, afterLength)
                if (buffer.isNotEmpty()) setComposingRegion(0, buffer.length)
                changed()
            } else {
                // IMEs sometimes ask to clear an entire field with Int.MAX_VALUE. There is no local field.
                if (beforeLength !in 0..1024 || afterLength !in 0..1024) return false
                repeat(beforeLength) { press(KeyEvent.KEYCODE_DEL) }
                repeat(afterLength) { press(KeyEvent.KEYCODE_FORWARD_DEL) }
            }
            return true
        }
    }
}
