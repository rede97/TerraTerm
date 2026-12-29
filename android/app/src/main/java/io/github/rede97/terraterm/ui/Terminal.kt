// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.foundation.background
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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.rede97.terraterm.LocalSettings
import io.github.rede97.terraterm.R

@Composable
internal fun EmptyTerminal(schemeName: String, dashboard: () -> Unit) {
    val colors = terminalPalette(schemeName)
    Column(Modifier.fillMaxSize()) {
        Header(stringResource(R.string.terminal))
        Box(Modifier.fillMaxSize().padding(PagePadding)
            .background(colors.background, GroupShape).padding(20.dp), contentAlignment = Alignment.Center) {
            Column(Modifier.verticalScroll(rememberScrollState()), horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Icon(Glyph.Terminal, null, Modifier.size(40.dp), colors.ansi(6))
                Text(stringResource(R.string.no_terminal), color = colors.foreground, style = MaterialTheme.typography.titleMedium)
                Text(stringResource(R.string.select_session), color = colors.foreground,
                    textAlign = TextAlign.Center, style = MaterialTheme.typography.bodyMedium)
                Button(onClick = dashboard, colors = ButtonDefaults.buttonColors(
                    containerColor = colors.selection, contentColor = colors.foreground,
                )) { Text(stringResource(R.string.go_dashboard)) }
            }
        }
    }
}

// Compact the directory columns for a phone, retaining the desktop preview's ANSI roles and actual PUA glyphs.
private fun sample(colors: TerminalPalette) = buildAnnotatedString {
    fun ansi(index: Int, text: String) = withStyle(SpanStyle(color = colors.ansi(index))) { append(text) }
    ansi(2, "user@host")
    append(":")
    ansi(4, "~/projects")
    append("$ ")
    withStyle(SpanStyle(background = colors.selection)) { append("ls") }
    append(" -la\ntotal 128\n-rw-r--r--  2048  ")
    ansi(1, "README.md")
    append("\ndrwxr-xr-x    96  ")
    ansi(4, "src/")
    append("\n\n")
    ansi(3, "●")
    append(" Build ")
    ansi(2, "passed")
    append(" in 2.4s\n")
    ansi(1, "✗")
    append(" Test ")
    ansi(1, "failed")
    append(": 1/42\n\nAaBb 0O 1lI  0123456789\nHello, 世界！你好，世界！\n한국어 · 안녕하세요 · 日本語\n")
    ansi(6, "\ue0b0 \ue0b2 \uf425 \uf013 \ue0a0 \ue26b \ue612 \udb83\udd57")
    append("  ← Nerd Font icons\n$ cat README.m")
    withStyle(SpanStyle(color = colors.cursorText, background = colors.cursor)) { append("d") }
}

@Composable
private fun TerminalPreview(settings: LocalSettings, colors: TerminalPalette) {
    val font = terminalFont()
    val size = settings.fontSize
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically) {
            Text(stringResource(R.string.preview), Modifier.weight(1f), style = MaterialTheme.typography.labelMedium)
            Text("JetBrains Mono · $size sp", style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Column(Modifier.fillMaxWidth().clip(GroupShape).background(colors.background)) {
            Text(remember(colors) { sample(colors) },
                Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(16.dp),
                fontFamily = font, fontSize = size.sp, lineHeight = (size + 5).sp,
                softWrap = false, color = colors.foreground)
            if (settings.extraKeys) KeyPanel(colors, settings.keyPanelHeight)
        }
    }
}

@Composable
private fun TerminalSwitch(title: String, checked: Boolean, onChange: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth().heightIn(min = 48.dp)
        .toggleable(checked, role = Role.Switch, onValueChange = onChange)
        .padding(horizontal = 16.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(title, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
        val colors = MaterialTheme.colorScheme
        Switch(checked, onCheckedChange = null, colors = SwitchDefaults.colors(
            checkedTrackColor = colors.onSurface, checkedThumbColor = colors.surface,
            uncheckedTrackColor = colors.onSurface.copy(alpha = 0.18f), uncheckedThumbColor = colors.surface,
            uncheckedBorderColor = Color.Transparent,
        ))
    }
}

@Composable
internal fun TerminalPreferences(settings: LocalSettings, chooseScheme: () -> Unit, gestures: () -> Unit) {
    val sizes = remember { listOf(10, 12, 14, 16, 18) }
    val colors = terminalPalette(settings.colorScheme)
    val scheme = if (settings.colorScheme.isEmpty()) stringResource(R.string.follow_appearance) + " · " + colors.name
        else colors.name
    Groups {
        TerminalPreview(settings, colors)
        Group {
            Item(Glyph.Theme, stringResource(R.string.color_scheme), scheme, chooseScheme)
            Divider()
            Item(Glyph.Terminal, stringResource(R.string.font_size))
            SlidingBar(remember { sizes.map { it.toString() } }, sizes.indexOf(settings.fontSize),
                { settings.changeFontSize(sizes[it]) }, Modifier.padding(horizontal = 16.dp))
            Divider()
            TerminalSwitch(stringResource(R.string.extra_keys), settings.extraKeys, settings::showExtraKeys)
            if (settings.extraKeys) {
                val heights = remember { listOf(72, 88, 104) }
                Item(Glyph.Keyboard, stringResource(R.string.key_panel_height))
                SlidingBar(remember { heights.map { "$it dp" } }, heights.indexOf(settings.keyPanelHeight),
                    { settings.changeKeyPanelHeight(heights[it]) }, Modifier.padding(horizontal = 16.dp))
            }
            Divider()
            Item(Glyph.Mouse, stringResource(R.string.mouse_gestures), onClick = gestures)
        }
        Group {
            val rows = remember { listOf(0, 1000, 5000, 10000, 20000) }
            Item(Glyph.Terminal, stringResource(R.string.fallback_rows, settings.fallbackRows))
            SlidingBar(remember { rows.map { if (it == 0) "0" else "${it / 1000}k" } },
                rows.indexOf(settings.fallbackRows), { settings.changeFallbackRows(rows[it]) },
                Modifier.padding(horizontal = 16.dp))
        }
        Hint(stringResource(R.string.fallback_rows_help))
    }
}

@Composable
internal fun GesturePreferences(settings: LocalSettings) {
    Groups {
        Group {
            TerminalSwitch(stringResource(R.string.mouse_reporting), settings.mouseReporting, settings::changeMouseReporting)
        }
        Hint(stringResource(R.string.mouse_reporting_help))
        Group {
            Item(Glyph.Terminal, stringResource(R.string.gesture_plain), stringResource(R.string.gesture_plain_help))
            Divider()
            Item(Glyph.Mouse, stringResource(R.string.gesture_tracking), stringResource(R.string.gesture_tracking_help))
            Divider()
            Item(Glyph.Phone, stringResource(R.string.gesture_history), stringResource(R.string.gesture_history_help))
        }
    }
}
