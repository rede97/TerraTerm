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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.rede97.terraterm.LocalSettings
import io.github.rede97.terraterm.R

private val Phosphor = Color(0xFF96FFF3)

@Composable
internal fun Terminal(dashboard: () -> Unit) {
    Column(Modifier.fillMaxSize()) {
        Header(stringResource(R.string.terminal))
        Box(Modifier.fillMaxSize().padding(horizontal = 16.dp, vertical = 6.dp)
            .background(TerminalBackground, GroupShape).padding(20.dp), contentAlignment = Alignment.Center) {
            Column(Modifier.verticalScroll(rememberScrollState()), horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Icon(Glyph.Terminal, null, Modifier.size(40.dp), Phosphor)
                Text(stringResource(R.string.no_terminal), color = Color.White, style = MaterialTheme.typography.titleMedium)
                Text(stringResource(R.string.select_session), color = Color(0xFFB5BFCC),
                    textAlign = TextAlign.Center, style = MaterialTheme.typography.bodyMedium)
                Button(onClick = dashboard, colors = ButtonDefaults.buttonColors(
                    containerColor = Color(0xFF223042), contentColor = Color.White,
                )) { Text(stringResource(R.string.go_dashboard)) }
            }
        }
    }
}

@Composable
internal fun TerminalPreferences(settings: LocalSettings) {
    val sizes = listOf(12, 14, 16, 18)
    Groups {
        Column(Modifier.fillMaxWidth().background(TerminalBackground, GroupShape).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(20.dp)) {
            Text(stringResource(R.string.preview), color = Color(0xFFB5BFCC), style = MaterialTheme.typography.labelSmall)
            Text(">_ TerraTerm\nAaBb 0123456789  /~", fontFamily = FontFamily.Monospace,
                fontSize = settings.fontSize.sp, lineHeight = (settings.fontSize + 5).sp, color = Phosphor)
            if (settings.extraKeys) Row(Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                for (key in listOf("Esc", "Tab", "Ctrl", "Alt", "←", "↓", "↑", "→", "/", "-", "|")) {
                    Text(key, color = Color.White, fontFamily = FontFamily.Monospace, fontSize = 13.sp)
                }
            }
        }
        Group {
            Item(Glyph.Terminal, stringResource(R.string.font_size))
            SlidingBar(sizes.map { it.toString() }, sizes.indexOf(settings.fontSize),
                { settings.changeFontSize(sizes[it]) }, Modifier.padding(horizontal = 16.dp).fillMaxWidth())
            Row(Modifier.fillMaxWidth().toggleable(settings.extraKeys, role = Role.Switch, onValueChange = settings::showExtraKeys)
                .padding(horizontal = 16.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(stringResource(R.string.extra_keys), Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
                Switch(settings.extraKeys, onCheckedChange = null, colors = SwitchDefaults.colors(checkedTrackColor = Blue,
                    checkedThumbColor = Color.White, uncheckedTrackColor = MaterialTheme.colorScheme.surfaceVariant))
            }
        }
    }
}
