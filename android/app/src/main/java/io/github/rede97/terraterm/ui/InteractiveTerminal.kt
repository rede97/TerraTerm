// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import android.content.ClipboardManager
import android.view.KeyEvent
import android.view.inputmethod.InputMethodManager
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import com.termux.terminal.TerminalColors
import com.termux.terminal.TextStyle
import io.github.rede97.terraterm.Host
import io.github.rede97.terraterm.R
import io.github.rede97.terraterm.remote.Connections
import io.github.rede97.terraterm.remote.ShellState
import io.github.rede97.terraterm.remote.ShellTab
import io.github.rede97.terraterm.remote.SessionLabel

private class ExtraModifiers {
    var once by mutableIntStateOf(0)
    var locked by mutableIntStateOf(0)

    fun toggle(mask: Int, lock: Boolean) {
        if (lock) {
            once = once and mask.inv()
            locked = locked xor mask
        } else if (locked and mask != 0) locked = locked and mask.inv()
        else once = once xor mask
    }

    fun consume(): Int {
        val mask = once or locked
        once = 0
        return mask
    }

    fun reset() { once = 0; locked = 0 }
}

private fun ShellTab.applyColors(colors: TerminalPalette) {
    // The emulator uses the shared defaults again on RIS/OSC reset. All tabs use the same preference.
    val defaults = TerminalColors.COLOR_SCHEME.mDefaultColors
    for (i in 0..15) defaults[i] = colors.ansi(i).toArgb()
    defaults[TextStyle.COLOR_INDEX_FOREGROUND] = colors.foreground.toArgb()
    defaults[TextStyle.COLOR_INDEX_BACKGROUND] = colors.background.toArgb()
    defaults[TextStyle.COLOR_INDEX_CURSOR] = colors.cursor.toArgb()
    emulator.mColors.reset()
    onScreenChanged?.invoke()
}

@Composable
internal fun Terminal(connections: Connections, reconnect: (Host) -> Unit, dashboard: () -> Unit) {
    val tabs = connections.terminals
    val tab = tabs.current
    val settings = connections.settings
    if (tab == null) {
        EmptyTerminal(settings.colorScheme, dashboard)
        return
    }
    val typeface = terminalTypeface()
    val size = with(LocalDensity.current) { settings.fontSize.sp.roundToPx() }
    val colors = terminalPalette(settings.colorScheme)
    val context = LocalContext.current
    key(tab) {
        val view = remember(context) { TerminalSurface(context) }
        val modifiers = remember { ExtraModifiers() }
        val active = tab.state == ShellState.Attached
        var paste by remember { mutableStateOf<String?>(null) }
        fun requestPaste(text: String) {
            if (!active || text.isEmpty()) return
            if (text.needsPasteReview()) paste = text
            else tab.emulator.paste(text)
        }
        val manager = requireNotNull(context.getSystemService(InputMethodManager::class.java))
        DisposableEffect(view) {
            tab.onScreenChanged = view::screenChanged
            view.onFocusChangeListener = android.view.View.OnFocusChangeListener { _, focused -> if (!focused) modifiers.reset() }
            onDispose {
                tab.onScreenChanged = null
                view.onFocusChangeListener = null
                view.clearFocus()
            }
        }
        DisposableEffect(colors, view) {
            tab.applyColors(colors)
            onDispose { modifiers.reset() }
        }
        Column(Modifier.fillMaxSize()) {
            Row(Modifier.fillMaxWidth().heightIn(min = 52.dp).padding(horizontal = 6.dp),
                verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.weight(1f)) { SessionMenu(connections, tab) }
                IconButton(enabled = active, onClick = {
                    val clip = context.getSystemService(ClipboardManager::class.java)?.primaryClip
                    if (clip != null && clip.itemCount > 0) clip.getItemAt(0).text?.let { requestPaste(it.toString()) }
                }) { Icon(Glyph.Paste, stringResource(R.string.paste), Modifier.size(20.dp)) }
                IconButton(enabled = active, onClick = {
                    view.performClick()
                }) { Icon(Glyph.Keyboard, stringResource(R.string.show_keyboard), Modifier.size(21.dp)) }
                IconButton(onClick = {
                    manager.hideSoftInputFromWindow(view.windowToken, 0)
                    tabs.close(tab)
                    if (tabs.current == null) dashboard()
                }) { Icon(Glyph.Close, stringResource(R.string.detach_terminal), Modifier.size(21.dp)) }
            }
            if (tab.clipboardBlocked) Hint(stringResource(R.string.clipboard_blocked))
            Column(Modifier.fillMaxWidth().weight(1f).background(colors.background)) {
                AndroidView(factory = { view }, modifier = Modifier.fillMaxWidth().weight(1f)
                    .padding(horizontal = 6.dp, vertical = 4.dp).clipToBounds(),
                    update = { surface ->
                        surface.bind(tab.emulator, typeface, size, active, tab::measure,
                            tab::send, modifiers::consume, ::requestPaste)
                    })
                if (tab.live && settings.extraKeys) ExtraKeys(view, modifiers, colors)
            }
            if (!tab.live) {
                val host = settings.hosts.find(tab::canReconnect)
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
                    if (host != null) TextButton(onClick = { reconnect(host) }) {
                        Text(stringResource(R.string.retry), color = Blue)
                    }
                    TextButton(onClick = dashboard) {
                        Text(stringResource(R.string.go_dashboard), color = Blue)
                    }
                }
            }
        }
        val text = paste
        if (text != null && active) AlertDialog(
            onDismissRequest = { paste = null },
            title = { Text(stringResource(R.string.confirm_paste)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(stringResource(R.string.paste_warning, tab.hostTitle))
                    val preview = remember(text) {
                        buildString {
                            text.forEach { ch -> when {
                                ch == '\n' -> append("\\n\n")
                                ch == '\r' -> append("\\r")
                                ch.isISOControl() -> append("\\x" + ch.code.toString(16).padStart(2, '0'))
                                else -> append(ch)
                            } }
                        }
                    }
                    Text(preview, Modifier.heightIn(max = 220.dp).verticalScroll(rememberScrollState()),
                        fontFamily = FontFamily.Monospace, style = MaterialTheme.typography.bodySmall)
                }
            },
            dismissButton = { TextButton(onClick = { paste = null }) { Text(stringResource(R.string.cancel)) } },
            confirmButton = { TextButton(onClick = {
                if (tabs.current === tab && tab.state == ShellState.Attached) tab.emulator.paste(text)
                paste = null
            }) { Text(stringResource(R.string.paste)) } },
        )
    }
}

private fun Connections.label(tab: ShellTab): SessionLabel {
    val client = get(tab.hostId)
    val target = tab.target
    val row = if (tab.live && target != null) client?.sessions?.firstOrNull { it.target == target } else null
    return tab.label(if (row == null) null else client?.label(row))
}

@Composable
private fun SessionMenu(connections: Connections, tab: ShellTab) {
    val tabs = connections.terminals
    var show by remember { mutableStateOf(false) }
    val state = when (tab.state) {
        ShellState.WaitingForSize, ShellState.Opening -> R.string.terminal_opening
        ShellState.Attached -> R.string.control_here
        ShellState.Ended -> R.string.terminal_ended
        ShellState.Disconnected -> R.string.connection_error
        ShellState.Rejected -> R.string.terminal_rejected
        ShellState.Overflow -> R.string.input_overflow
    }
    Row(Modifier.fillMaxWidth().clip(ControlShape).clickable(role = Role.Button) { show = true }
        .heightIn(min = 48.dp).padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            val title = connections.label(tab).heading ?: stringResource(R.string.terminal)
            Text("${tab.hostTitle} / $title", style = MaterialTheme.typography.bodyMedium,
                maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(stringResource(state) + if (tab.live) " · ${tab.cols}×${tab.rows}" else "",
                style = MaterialTheme.typography.labelSmall, color = when {
                    tab.bell -> Blue
                    tab.live -> MaterialTheme.colorScheme.onSurfaceVariant
                    else -> MaterialTheme.colorScheme.error
                })
        }
        Icon(Glyph.Next, stringResource(R.string.switch_terminal), Modifier.size(16.dp).rotate(90f))
    }
    DropdownMenu(expanded = show, onDismissRequest = { show = false }) {
        tabs.tabs.forEach { item ->
            DropdownMenuItem(text = {
                Column {
                    SessionText(connections.label(item), item.hostTitle)
                }
            }, trailingIcon = { if (item === tab) Icon(Glyph.Check, null, Modifier.size(16.dp), Blue) },
                onClick = { show = false; tabs.select(item) })
        }
    }
}

private val keys = listOf(
    "Esc" to KeyEvent.KEYCODE_ESCAPE, "Tab" to KeyEvent.KEYCODE_TAB,
    "Ctrl" to KeyEvent.META_CTRL_ON, "Alt" to KeyEvent.META_ALT_ON,
    "←" to KeyEvent.KEYCODE_DPAD_LEFT, "↓" to KeyEvent.KEYCODE_DPAD_DOWN,
    "↑" to KeyEvent.KEYCODE_DPAD_UP, "→" to KeyEvent.KEYCODE_DPAD_RIGHT,
    "/" to 0, "-" to 0, "|" to 0,
)

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ExtraKeys(view: TerminalSurface, modifiers: ExtraModifiers, colors: TerminalPalette) {
    HorizontalDivider(thickness = 0.5.dp, color = colors.foreground.copy(alpha = 0.18f))
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()), verticalAlignment = Alignment.CenterVertically) {
        keys.forEach { (label, code) ->
            val modifierKey = label == "Ctrl" || label == "Alt"
            val on = modifierKey && (modifiers.once or modifiers.locked) and code != 0
            val locked = modifierKey && modifiers.locked and code != 0
            Box(Modifier.widthIn(min = 48.dp).heightIn(min = 48.dp)
                .background(if (on) colors.selection else Color.Transparent)
                .semantics { if (modifierKey) selected = on }
                .combinedClickable(role = Role.Button,
                    onLongClick = if (modifierKey) ({ modifiers.toggle(code, true) }) else null,
                    onClick = {
                        when {
                            modifierKey -> modifiers.toggle(code, false)
                            code == 0 -> view.type(label)
                            else -> view.press(code)
                        }
                    }), contentAlignment = Alignment.Center) {
                Text(if (locked) "[$label]" else label, fontFamily = FontFamily.Monospace,
                    fontSize = 13.sp, color = if (on) colors.ansi(6) else colors.foreground)
            }
        }
    }
}
