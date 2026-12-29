// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.os.Build
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.rede97.reconsole.ProtocolVersion
import io.github.rede97.reconsole.validIdentifier
import io.github.rede97.terraterm.LocalSettings
import io.github.rede97.terraterm.R
import io.github.rede97.terraterm.remote.Connections
import kotlinx.coroutines.delay

@Composable
internal fun IdentityCard(connections: Connections, open: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    val (status, dot) = when {
        connections.loadingDeviceKey -> R.string.identity_preparing to colors.onSurfaceVariant
        connections.deviceKey != null -> R.string.identity_ready to colors.tertiary
        else -> R.string.identity_unavailable to colors.error
    }
    Surface(onClick = open, modifier = Modifier.fillMaxWidth(), shape = GroupShape) {
        Row(Modifier.padding(horizontal = 16.dp, vertical = 18.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            Box(Modifier.size(56.dp).background(colors.surfaceVariant, CircleShape),
                contentAlignment = Alignment.Center) {
                Icon(Glyph.Phone, null, Modifier.size(30.dp))
            }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                Text(connections.settings.deviceName, style = MaterialTheme.typography.titleMedium,
                    maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(stringResource(R.string.identity_platform, Build.VERSION.RELEASE),
                    style = MaterialTheme.typography.bodySmall, color = colors.onSurfaceVariant)
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Box(Modifier.size(6.dp).background(dot, CircleShape))
                    Text(stringResource(status), style = MaterialTheme.typography.bodySmall, color = colors.onSurfaceVariant)
                }
            }
            Icon(Glyph.Next, null, Modifier.size(16.dp), colors.onSurfaceVariant)
        }
    }
}

@Composable
internal fun DeviceIdentity(connections: Connections) {
    val settings = connections.settings
    val key = connections.deviceKey
    var rename by rememberSaveable { mutableStateOf(false) }
    var confirm by remember(key) { mutableStateOf(false) }
    var replaced by rememberSaveable { mutableStateOf<String?>(null) }
    Groups {
        LabeledGroup(stringResource(R.string.device_info)) {
            Item(Glyph.Phone, stringResource(R.string.device_name), settings.deviceName, { rename = true })
            Divider()
            ValueItem(Glyph.Info, stringResource(R.string.platform), "Android ${Build.VERSION.RELEASE}")
            Divider()
            ValueItem(Glyph.Link, stringResource(R.string.supported_protocol), ProtocolVersion.CURRENT.toString())
        }
        LabeledGroup(stringResource(R.string.device_keys_title)) {
            when {
                connections.loadingDeviceKey -> StatusProgress(Modifier.padding(16.dp))
                key == null -> {
                    Text(stringResource(R.string.device_keys_error), Modifier.padding(16.dp),
                        style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error)
                    TextButton(onClick = { connections.loadDeviceKey() }, Modifier.fillMaxWidth()) {
                        Text(stringResource(R.string.device_keys_retry))
                    }
                }
                else -> {
                    SshKeyInfo(stringResource(R.string.device_keys_fingerprint), key.fingerprint)
                    Divider(start = 16.dp)
                    PublicKeyActions(key.line)
                }
            }
        }
        val changed = replaced != null && key != null && key.fingerprint != replaced
        Hint(stringResource(if (changed) R.string.device_key_replaced else R.string.device_keys_help))
        if (key != null && !connections.loadingDeviceKey) {
            LabeledGroup(stringResource(R.string.identity_advanced)) {
                TextButton(onClick = { confirm = true }, enabled = !connections.installingKey,
                    modifier = Modifier.fillMaxWidth()) {
                    Text(stringResource(R.string.replace_device_key),
                        color = if (connections.installingKey) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.error)
                }
            }
        }
    }
    if (rename) RenameDevice(settings) { rename = false }
    if (confirm) AlertDialog(
        onDismissRequest = { confirm = false },
        title = { Text(stringResource(R.string.replace_device_key)) },
        text = { Text(stringResource(R.string.replace_device_key_warning), Modifier.verticalScroll(rememberScrollState())) },
        dismissButton = { TextButton(onClick = { confirm = false }) { Text(stringResource(R.string.cancel)) } },
        confirmButton = {
            TextButton(enabled = !connections.installingKey, onClick = {
                confirm = false
                replaced = key?.fingerprint
                connections.loadDeviceKey(replace = true)
            }) { Text(stringResource(R.string.replace_device_key_confirm), color = MaterialTheme.colorScheme.error) }
        },
    )
}

@Composable
private fun RenameDevice(settings: LocalSettings, dismiss: () -> Unit) {
    var name by rememberSaveable { mutableStateOf(settings.deviceName) }
    val valid = validIdentifier(name)
    AlertDialog(
        onDismissRequest = dismiss,
        title = { Text(stringResource(R.string.rename_device)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Field(Glyph.Phone, R.string.device_name, name, { name = it }, if (valid) null else R.string.invalid_name, last = true)
                Text(stringResource(R.string.name_help), style = MaterialTheme.typography.bodySmall)
                TextButton(onClick = { name = settings.defaultName }, enabled = name != settings.defaultName) {
                    Text(stringResource(R.string.restore_default))
                }
            }
        },
        dismissButton = { TextButton(onClick = dismiss) { Text(stringResource(R.string.cancel)) } },
        confirmButton = {
            TextButton(enabled = valid && name != settings.deviceName, onClick = { settings.rename(name); dismiss() }) {
                Text(stringResource(R.string.save))
            }
        },
    )
}

private val KeyTextStyle = TextStyle(
    fontFamily = FontFamily(Font(R.font.jetbrains_mono)), fontSize = 13.sp, lineHeight = 19.sp,
    textDirection = TextDirection.Ltr, fontFeatureSettings = "'liga' 0, 'calt' 0",
)

@Composable
internal fun SshKeyInfo(label: String, value: String) {
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(label, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        SelectionContainer {
            Text(value, style = KeyTextStyle)
        }
    }
}

@Composable
private fun PublicKeyActions(line: String) {
    val context = LocalContext.current
    val label = stringResource(R.string.device_keys_title)
    var expanded by remember(line) { mutableStateOf(false) }
    var feedback by remember(line) { mutableStateOf<Int?>(null) }
    if (expanded) SshKeyInfo(stringResource(R.string.device_public_key), line)
    Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp)) {
        TextButton(onClick = { expanded = !expanded }, modifier = Modifier.weight(1f)) {
            Text(stringResource(if (expanded) R.string.hide_public_key else R.string.show_public_key))
        }
        TextButton(onClick = {
            val clipboard = context.getSystemService(ClipboardManager::class.java)
            feedback = try {
                if (clipboard == null) R.string.device_keys_copy_error else {
                    clipboard.setPrimaryClip(ClipData.newPlainText(label, line))
                    R.string.device_keys_copied
                }
            } catch (_: SecurityException) {
                R.string.device_keys_copy_error
            }
        }, modifier = Modifier.weight(1f)) { Text(stringResource(feedback ?: R.string.device_keys_copy)) }
    }
    if (feedback != null) LaunchedEffect(feedback) {
        delay(2_000)
        feedback = null
    }
}
