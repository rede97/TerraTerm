// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import io.github.rede97.reconsole.Feature
import io.github.rede97.terraterm.Host
import io.github.rede97.terraterm.LocalSettings
import io.github.rede97.terraterm.R
import io.github.rede97.terraterm.remote.Connection
import io.github.rede97.terraterm.remote.Installation
import io.github.rede97.terraterm.remote.Stage

@Composable
internal fun HostDetails(
    host: Host, client: Connection?, settings: LocalSettings, security: Boolean, openSecurity: () -> Unit,
    connect: () -> Unit, edit: () -> Unit, disconnect: () -> Unit, changed: () -> Unit, back: () -> Unit,
) {
    var confirm by remember(host.id) { mutableStateOf<HostAction?>(null) }
    val online = client?.stage == Stage.Online
    val sending = online && client?.installation == Installation.Sending
    Column(Modifier.fillMaxSize()) {
        if (security) {
            Header(stringResource(R.string.host_security), back)
            Groups {
                LabeledGroup(host.destination) {
                    if (host.pin == null) {
                        Item(Glyph.Shield, stringResource(R.string.ssh_fingerprint), stringResource(R.string.pin_pending))
                    } else {
                        SshKeyInfo(stringResource(R.string.ssh_fingerprint), host.pin)
                        DestructiveAction(R.string.forget_ssh, !sending) { confirm = HostAction.Pin }
                    }
                }
                if (client?.stage == Stage.Online) {
                    InstallKey(client)
                } else {
                    client?.failure?.let { FailureText(it) }
                    Hint(stringResource(R.string.connect_for_key))
                    PrimaryAction(stringResource(if (client?.stage == Stage.Failed) R.string.retry else R.string.connect), connect)
                }
                host.keyFingerprint?.let {
                    Group {
                        SshKeyInfo(stringResource(R.string.phone_key), it)
                        DestructiveAction(R.string.forget_key, !sending) { confirm = HostAction.Key }
                    }
                }
            }
        } else {
            Header(host.title, back) {
                TextButton(onClick = edit, enabled = !sending) { Text(stringResource(R.string.edit)) }
            }
            Groups {
                Group {
                    HostItem(host, host.destination, stringResource(if (online) R.string.connected else R.string.disconnected))
                    Divider()
                    ValueItem(host.authentication.icon, stringResource(R.string.auth_method), stringResource(host.authentication.label))
                }
                if (online) {
                    TextButton(onClick = disconnect, enabled = !sending, modifier = Modifier.fillMaxWidth()) {
                        Text(stringResource(R.string.disconnect))
                    }
                } else {
                    client?.failure?.let { FailureText(it) }
                    PrimaryAction(stringResource(if (client?.stage == Stage.Failed) R.string.retry else R.string.connect), connect)
                }
                Group {
                    Item(Glyph.Terminal, stringResource(R.string.service_value, host.service),
                        if (host.program == "reconsole") stringResource(R.string.automatic_path) else host.program)
                    client?.server?.let { server ->
                        Hint(stringResource(R.string.server_protocol, server.version, server.protocol.toString()))
                        for (feature in Feature.entries) {
                            if (server.missing(feature)) Hint(stringResource(feature.unavailable))
                        }
                    }
                    client?.labelFailure?.let { FailureText(it) }
                    Divider()
                    ValueItem(Glyph.Shield, stringResource(R.string.host_security),
                        stringResource(if (host.pin == null) R.string.pin_pending else R.string.pin_trusted), openSecurity)
                }
                Group { DestructiveAction(R.string.remove_host, !sending) { confirm = HostAction.Remove } }
            }
        }
    }
    confirm?.let { action ->
        HostChangeDialog(host, action, settings, { confirm = null }) {
            confirm = null
            changed()
        }
    }
}

@Composable
private fun DestructiveAction(label: Int, enabled: Boolean, onClick: () -> Unit) {
    TextButton(onClick = onClick, enabled = enabled, modifier = Modifier.fillMaxWidth()) {
        Text(stringResource(label), color = if (enabled) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
private fun InstallKey(client: Connection) {
    if (client.server?.features?.contains(Feature.InstallKey) != true) {
        Hint(stringResource(R.string.no_key_install))
        Hint(stringResource(R.string.manual_key_install))
        return
    }
    var confirm by remember(client) { mutableStateOf(false) }
    val state = client.installation
    when (state) {
        Installation.Sending -> {
            StatusProgress()
            return
        }
        Installation.Added -> Hint(stringResource(R.string.key_added))
        Installation.Existing -> Hint(stringResource(R.string.key_present))
        Installation.Failed -> client.installationFailure?.let { FailureText(it) }
        Installation.Idle -> Unit
    }
    val installed = state == Installation.Added || state == Installation.Existing
    PrimaryAction(stringResource(if (installed) R.string.reinstall_key else R.string.install_key)) { confirm = true }
    if (confirm) AlertDialog(
        onDismissRequest = { confirm = false },
        title = { Text(stringResource(R.string.install_key)) },
        text = { Text(stringResource(R.string.install_key_detail, client.host.destination), Modifier.verticalScroll(rememberScrollState())) },
        dismissButton = { TextButton(onClick = { confirm = false }) { Text(stringResource(R.string.cancel)) } },
        confirmButton = {
            TextButton(onClick = { confirm = false; client.installPublicKey() }) {
                Text(stringResource(R.string.install))
            }
        },
    )
}
