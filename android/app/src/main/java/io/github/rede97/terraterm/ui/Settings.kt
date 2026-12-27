// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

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
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.core.os.LocaleListCompat
import io.github.rede97.terraterm.Appearance
import io.github.rede97.terraterm.BuildConfig
import io.github.rede97.terraterm.Host
import io.github.rede97.terraterm.LocalSettings
import io.github.rede97.terraterm.R
import io.github.rede97.terraterm.validDeviceName

internal enum class Section(val title: Int, val parent: Section? = null) {
    Device(R.string.device), DeviceKey(R.string.device_keys_title), Hosts(R.string.hosts), Keyboard(R.string.keyboard),
    Appearance(R.string.appearance), About(R.string.about),
    Schemes(R.string.color_scheme, Keyboard),
    Gpl(R.string.gpl, About), Apache(R.string.apache, About), Ssh(R.string.ssh_licenses, About),
    Fonts(R.string.font_licenses, About), TTerm(R.string.tterm, About),
}

@Composable
internal fun Settings(settings: LocalSettings, open: (Section) -> Unit) {
    Column(Modifier.fillMaxSize()) {
        Header(stringResource(R.string.settings))
        Groups {
            Group {
                Item(Glyph.Phone, stringResource(R.string.device), settings.deviceName, { open(Section.Device) })
                Divider()
                Item(Glyph.Key, stringResource(R.string.device_keys_title), stringResource(R.string.device_keys_summary),
                    { open(Section.DeviceKey) })
                Divider()
                Item(Glyph.Computer, stringResource(R.string.hosts), stringResource(R.string.hosts_summary), { open(Section.Hosts) })
            }
            Group {
                Item(Glyph.Terminal, stringResource(R.string.keyboard), stringResource(R.string.keyboard_summary),
                    { open(Section.Keyboard) })
                Divider()
                Item(Glyph.Theme, stringResource(R.string.appearance), themeLabels()[settings.appearance.ordinal],
                    { open(Section.Appearance) })
            }
            Group {
                Item(Glyph.Info, stringResource(R.string.about), BuildConfig.VERSION_NAME, { open(Section.About) })
            }
        }
    }
}

@Composable
internal fun SettingsPage(
    section: Section, settings: LocalSettings, open: (Section) -> Unit, edit: (Host?) -> Unit, back: () -> Unit,
) {
    Column(Modifier.fillMaxSize()) {
        Header(stringResource(section.title), back) {
            if (section == Section.Hosts && settings.hosts.isNotEmpty()) AddHostButton { edit(null) }
        }
        when (section) {
            Section.Device -> Device(settings)
            Section.DeviceKey -> Groups { DeviceKeyPanel() }
            Section.Hosts -> SavedHosts(settings.hosts, edit)
            Section.Keyboard -> TerminalPreferences(settings) { open(Section.Schemes) }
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
private fun Device(settings: LocalSettings) {
    var name by rememberSaveable { mutableStateOf(settings.deviceName) }
    val valid = validDeviceName(name)
    Groups {
        Group {
            Column(Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp)) {
                Field(R.string.device_name, name, { name = it }, if (valid) null else R.string.invalid_name, last = true)
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    TextButton(onClick = { name = settings.defaultName }, enabled = name != settings.defaultName) {
                        Text(stringResource(R.string.restore_default))
                    }
                    TextButton(onClick = { settings.rename(name) }, enabled = valid && name != settings.deviceName) {
                        Text(stringResource(R.string.save))
                    }
                }
            }
        }
        Hint(stringResource(R.string.name_help))
        settings.hosts.forEach { host ->
            host.keyFingerprint?.let { fingerprint ->
                Group {
                    HostItem(host, subtitle = host.destination)
                    Fingerprint(stringResource(R.string.phone_key), fingerprint)
                }
            }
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
private fun Choices(title: String, options: List<String>, selected: Int, choose: (Int) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Hint(title)
        Group {
            Column(Modifier.selectableGroup()) {
                options.forEachIndexed { index, label ->
                    val active = index == selected
                    Row(Modifier.fillMaxWidth().heightIn(min = 48.dp)
                        .selectable(active, role = Role.RadioButton) { choose(index) }.padding(horizontal = 16.dp),
                        verticalAlignment = Alignment.CenterVertically) {
                        Text(label, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
                        if (active) Icon(Glyph.Check, null, Modifier.size(18.dp), Blue)
                    }
                }
            }
        }
    }
}

@Composable
private fun About(open: (Section) -> Unit) {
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
            Item(Glyph.Info, stringResource(R.string.gpl), "TerraTerm", { open(Section.Gpl) })
            Divider()
            Item(Glyph.Terminal, "Termux · v0.118.3", "terminal-emulator · terminal-view · GPL-3.0", { open(Section.Gpl) })
            Divider()
            Item(Glyph.Info, stringResource(R.string.apache), "AndroidX · Kotlin · Gradle · Gson · Android Terminal Emulator", { open(Section.Apache) })
            Divider()
            Item(Glyph.Info, stringResource(R.string.ssh_licenses), "JSch · Bouncy Castle", { open(Section.Ssh) })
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
    SelectionContainer(Modifier.verticalScroll(rememberScrollState()).padding(16.dp)) {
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
