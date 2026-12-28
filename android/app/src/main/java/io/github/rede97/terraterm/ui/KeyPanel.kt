// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import android.view.KeyEvent
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.rede97.terraterm.R
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private class PanelKey(val label: String, val code: Int = 0, val mask: Int = 0, val repeat: Boolean = false)

private val top = listOf(
    PanelKey("Esc", KeyEvent.KEYCODE_ESCAPE), PanelKey("/"), PanelKey("-"),
    PanelKey("Home", KeyEvent.KEYCODE_MOVE_HOME), PanelKey("↑", KeyEvent.KEYCODE_DPAD_UP, repeat = true),
    PanelKey("End", KeyEvent.KEYCODE_MOVE_END), PanelKey("PgUp", KeyEvent.KEYCODE_PAGE_UP, repeat = true),
)
private val bottom = listOf(
    PanelKey("Tab", KeyEvent.KEYCODE_TAB), PanelKey("Ctrl", mask = KeyEvent.META_CTRL_ON),
    PanelKey("Alt", mask = KeyEvent.META_ALT_ON), PanelKey("|"),
    PanelKey("←", KeyEvent.KEYCODE_DPAD_LEFT, repeat = true), PanelKey("↓", KeyEvent.KEYCODE_DPAD_DOWN, repeat = true),
    PanelKey("→", KeyEvent.KEYCODE_DPAD_RIGHT, repeat = true), PanelKey("PgDn", KeyEvent.KEYCODE_PAGE_DOWN, repeat = true),
)
private val symbols = listOf("/", "-", "_", "|", "~", "$", "'", "\"", ":", ";")

/** Settings uses the same geometry and mode switch, but has no terminal to receive input. */
@Composable
internal fun KeyPanel(colors: TerminalPalette, height: Int, keys: TerminalKeyboard? = null) {
    var previewLocal by remember { mutableStateOf(false) }
    val local = keys?.local ?: previewLocal
    val ink = colors.foreground
    BoxWithConstraints(Modifier.fillMaxWidth().height(height.dp).background(ink.copy(alpha = 0.035f))) {
        // Leave room for the four-letter labels even on a narrow screen or in the inset preview.
        val fontSize = with(LocalDensity.current) { minOf(13.sp.toDp(), maxWidth / bottom.size / 2.8f).toSp() }
        Column {
            HorizontalDivider(thickness = 0.5.dp, color = ink.copy(alpha = 0.16f))
            Row(Modifier.fillMaxWidth().weight(1f), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.weight(1f).fillMaxHeight().clickable(enabled = keys?.active != false, role = Role.Button) {
                    if (keys == null) previewLocal = !previewLocal else keys.switchMode()
                }, contentAlignment = Alignment.Center) {
                    Icon(if (local) Glyph.Keyboard else Glyph.Edit,
                        stringResource(if (local) R.string.use_direct_input else R.string.use_local_input),
                        Modifier.size(19.dp), colors.ansi(4))
                }
                if (local) LocalEditor(keys, colors) else top.forEach { KeyCell(it, keys, colors, fontSize) }
            }
            Row(Modifier.fillMaxWidth().weight(1f)) {
                if (local) {
                    symbols.forEach { symbol ->
                        val target = Modifier.weight(1f).fillMaxHeight()
                        Box(if (keys == null) target else target.clickable(role = Role.Button) { keys.paste(symbol) },
                            contentAlignment = Alignment.Center) {
                            Text(symbol, color = ink, fontFamily = FontFamily.Monospace, fontSize = 17.sp)
                        }
                    }
                } else bottom.forEach { KeyCell(it, keys, colors, fontSize) }
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun RowScope.KeyCell(key: PanelKey, keys: TerminalKeyboard?, colors: TerminalPalette, fontSize: TextUnit) {
    val modifier = key.mask != 0
    val on = modifier && keys != null && keys.modifiers and key.mask != 0
    val locked = on && keys.locked and key.mask != 0
    val lockLabel = if (locked) stringResource(R.string.key_locked) else null
    var pressed by remember { mutableStateOf(false) }
    val cell = Modifier.weight(1f).fillMaxHeight().padding(1.dp).clip(ControlShape)
        .background(if (on || pressed) colors.selection else Color.Transparent)
    val target = when {
        keys == null || !keys.active -> cell
        modifier -> cell.semantics {
            selected = on
            if (lockLabel != null) stateDescription = lockLabel
        }.combinedClickable(role = Role.Button, onLongClick = { keys.toggle(key.mask, true) },
            onClick = { keys.toggle(key.mask, false) })
        key.repeat -> cell.semantics {
            role = Role.Button
            onClick { keys.view.press(key.code); true }
        }.pointerInput(keys, key) {
            val timeout = viewConfiguration.longPressTimeoutMillis
            detectTapGestures(onPress = {
                pressed = true
                keys.view.press(key.code)
                try {
                    coroutineScope {
                        val repeat = launch {
                            delay(timeout)
                            while (true) {
                                keys.view.press(key.code)
                                delay(80)
                            }
                        }
                        tryAwaitRelease()
                        repeat.cancel()
                    }
                } finally {
                    pressed = false
                }
            })
        }
        else -> cell.clickable(role = Role.Button) {
            if (key.code == 0) keys.view.type(key.label) else keys.view.press(key.code)
        }
    }
    Box(target, contentAlignment = Alignment.Center) {
        Text(key.label, fontFamily = FontFamily.Monospace, maxLines = 1, color = colors.foreground,
            fontSize = if (key.label.length == 1) 18.sp else fontSize)
        if (locked) Box(Modifier.align(Alignment.BottomCenter).padding(bottom = 3.dp)
            .size(4.dp).background(colors.foreground, CircleShape))
    }
}

@Composable
private fun RowScope.LocalEditor(keys: TerminalKeyboard?, colors: TerminalPalette) {
    if (keys != null) LaunchedEffect(keys) { keys.focus.requestFocus() }
    val empty = keys == null || keys.draft.text.isEmpty()
    val ink = colors.foreground
    Box(Modifier.weight(6f).fillMaxHeight().padding(top = 4.dp, bottom = 2.dp)
        .background(ink.copy(alpha = 0.085f), ControlShape).padding(horizontal = 10.dp),
        contentAlignment = Alignment.CenterStart) {
        if (empty) Text(stringResource(R.string.local_input_hint), color = ink.copy(alpha = 0.66f),
            fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (keys != null) BasicTextField(
            value = keys.draft, onValueChange = { keys.draft = it },
            modifier = Modifier.fillMaxWidth().fillMaxHeight().focusRequester(keys.focus).onPreviewKeyEvent {
                val event = it.nativeKeyEvent
                if (event.keyCode != KeyEvent.KEYCODE_ENTER && event.keyCode != KeyEvent.KEYCODE_NUMPAD_ENTER) false
                else {
                    if (event.action == KeyEvent.ACTION_DOWN && event.repeatCount == 0) keys.submit()
                    true
                }
            },
            singleLine = true, cursorBrush = SolidColor(colors.cursor),
            textStyle = TextStyle(fontFamily = FontFamily.Monospace, color = ink, fontSize = 15.sp),
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Send),
            keyboardActions = KeyboardActions(onSend = { keys.submit() }),
            decorationBox = { field -> Box(contentAlignment = Alignment.CenterStart) { field() } },
        )
    }
    val target = Modifier.weight(1f).fillMaxHeight()
    Box(if (keys == null) target else target.clickable(role = Role.Button, onClick = keys::submit),
        contentAlignment = Alignment.Center) {
        Icon(if (empty) Glyph.Enter else Glyph.Send,
            stringResource(if (empty) R.string.send_enter else R.string.send_text),
            Modifier.size(27.dp).background(if (empty) Color.Transparent else colors.foreground, CircleShape)
                .padding(if (empty) 3.dp else 5.dp), if (empty) ink else colors.background)
    }
}
