// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import android.content.ActivityNotFoundException
import android.content.Intent
import android.widget.Toast
import androidx.appcompat.app.AppCompatDelegate
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import androidx.core.os.LocaleListCompat
import io.github.rede97.reconsole.CLIENT_VERSION
import io.github.rede97.terraterm.Appearance
import io.github.rede97.terraterm.BuildConfig
import io.github.rede97.terraterm.Host
import io.github.rede97.terraterm.LocalSettings
import io.github.rede97.terraterm.R
import io.github.rede97.terraterm.remote.Connections

internal enum class Section(val title: Int, val parent: Section? = null) {
    Device(R.string.device), Hosts(R.string.hosts), Keyboard(R.string.keyboard),
    Appearance(R.string.appearance), About(R.string.about),
    Schemes(R.string.color_scheme, Keyboard), Gestures(R.string.mouse_gestures, Keyboard),
    Gpl(R.string.gpl, About), Apache(R.string.apache, About), Ssh(R.string.ssh_licenses, About),
    Fonts(R.string.font_licenses, About), TTerm(R.string.tterm, About),
}

@Composable
internal fun Settings(connections: Connections, open: (Section) -> Unit) {
    val settings = connections.settings
    Column(Modifier.fillMaxSize()) {
        Header(stringResource(R.string.settings))
        Groups {
            IdentityCard(connections) { open(Section.Device) }
            LabeledGroup(stringResource(R.string.settings_connections)) {
                val count = settings.hosts.size
                ValueItem(Glyph.Computer, stringResource(R.string.hosts),
                    pluralStringResource(R.plurals.hosts_count, count, count)) { open(Section.Hosts) }
            }
            LabeledGroup(stringResource(R.string.settings_preferences)) {
                ValueItem(Glyph.Terminal, stringResource(R.string.keyboard),
                    terminalPalette(settings.colorScheme).name) { open(Section.Keyboard) }
                Divider()
                ValueItem(Glyph.Theme, stringResource(R.string.appearance),
                    themeLabels()[settings.appearance.ordinal]) { open(Section.Appearance) }
            }
            Group {
                ValueItem(Glyph.Info, stringResource(R.string.about), BuildConfig.VERSION_NAME) { open(Section.About) }
            }
        }
    }
}

@Composable
internal fun SettingsPage(
    section: Section, connections: Connections, open: (Section) -> Unit, edit: (Host?) -> Unit, back: () -> Unit,
) {
    val settings = connections.settings
    Column(Modifier.fillMaxSize()) {
        Header(stringResource(section.title), back)
        when (section) {
            Section.Device -> DeviceIdentity(connections)
            Section.Hosts -> SavedHosts(settings.hosts, edit)
            Section.Keyboard -> TerminalPreferences(settings, { open(Section.Schemes) }, { open(Section.Gestures) })
            Section.Gestures -> GesturePreferences(settings)
            Section.Schemes -> ColorSchemes(settings)
            Section.Appearance -> AppearanceSettings(settings)
            Section.About -> About(open)
            Section.Gpl -> License(R.raw.gpl)
            Section.Apache -> License(R.raw.apache)
            Section.Ssh -> License(R.raw.ssh_licenses)
            Section.Fonts -> License(R.raw.jetbrains_ofl, R.raw.symbols_license)
            Section.TTerm -> License(R.raw.tterm)
        }
    }
}

@Composable
private fun themeLabels() = listOf(stringResource(R.string.follow_system), stringResource(R.string.light), stringResource(R.string.dark))

@Composable
private fun AppearanceSettings(settings: LocalSettings) {
    val tags = listOf("", "zh", "en")
    val locales = AppCompatDelegate.getApplicationLocales()
    val active = if (locales.isEmpty) "" else locales[0]?.language
    Groups {
        Choices(stringResource(R.string.theme), themeLabels(), settings.appearance.ordinal) {
            settings.changeAppearance(Appearance.entries[it])
        }
        Choices(stringResource(R.string.language), listOf(stringResource(R.string.follow_system), "中文", "English"),
            tags.indexOf(active)) {
            AppCompatDelegate.setApplicationLocales(LocaleListCompat.forLanguageTags(tags[it]))
        }
    }
}

@Composable
internal fun Choices(
    title: String, options: List<String>, selected: Int,
    icon: ((Int) -> ImageVector)? = null, choose: (Int) -> Unit,
) {
    LabeledGroup(title) {
        Column(Modifier.selectableGroup()) {
            options.forEachIndexed { index, label ->
                val active = index == selected
                Row(Modifier.fillMaxWidth().heightIn(min = 48.dp)
                    .selectable(active, role = Role.RadioButton) { choose(index) }.padding(horizontal = 16.dp),
                    verticalAlignment = Alignment.CenterVertically) {
                    if (icon != null) Icon(icon(index), null, Modifier.padding(end = 12.dp).size(18.dp),
                        MaterialTheme.colorScheme.onSurfaceVariant)
                    Text(label, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
                    if (active) Icon(Glyph.Check, null, Modifier.size(18.dp), MaterialTheme.colorScheme.primary)
                }
            }
        }
    }
}

@Composable
private fun About(open: (Section) -> Unit) {
    val context = LocalContext.current
    Groups {
        Group {
            Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Image(painterResource(R.drawable.terraterm), null, Modifier.size(52.dp))
                Column {
                    Text(stringResource(R.string.app_name), style = MaterialTheme.typography.titleMedium)
                    Text(BuildConfig.VERSION_NAME, style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            Divider()
            ValueItem(Glyph.Terminal, "ReConsole Client", CLIENT_VERSION)
            Divider()
            Item(Glyph.Link, "GitHub", "rede97/TerraTerm", onClick = {
                val url = "https://github.com/rede97/TerraTerm"
                try {
                    context.startActivity(Intent(Intent.ACTION_VIEW, url.toUri()))
                } catch (_: ActivityNotFoundException) {
                    Toast.makeText(context, url, Toast.LENGTH_LONG).show()
                }
            })
        }
        LabeledGroup(stringResource(R.string.licenses)) {
            Item(Glyph.Info, stringResource(R.string.gpl), "TerraTerm", { open(Section.Gpl) })
            Divider()
            Item(Glyph.Terminal, "Termux · v0.118.3", "terminal-emulator · terminal-view · GPL-3.0", { open(Section.Gpl) })
            Divider()
            Item(Glyph.Info, stringResource(R.string.apache), "AndroidX · Kotlin · Gradle · Gson · Android Terminal Emulator", { open(Section.Apache) })
            Divider()
            Item(Glyph.Info, stringResource(R.string.ssh_licenses), "JSch · Bouncy Castle · Zstd", { open(Section.Ssh) })
            Divider()
            Item(Glyph.Info, stringResource(R.string.font_licenses), "JetBrains Mono · Symbols Nerd Font Mono",
                { open(Section.Fonts) })
            Divider()
            Item(Glyph.Info, stringResource(R.string.tterm), stringResource(R.string.color_scheme), { open(Section.TTerm) })
        }
        Hint(stringResource(R.string.credits))
    }
}

@Composable
private fun License(vararg resources: Int) {
    val context = LocalContext.current
    SelectionContainer(Modifier.verticalScroll(rememberScrollState()).padding(PagePadding)) {
        Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
            for (resource in resources) {
                val license = remember(resource) {
                    context.resources.openRawResource(resource).bufferedReader().use { it.readText() }
                }
                Text(license, style = MaterialTheme.typography.bodySmall)
            }
        }
    }
}
