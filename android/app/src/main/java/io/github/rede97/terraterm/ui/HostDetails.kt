// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.activity.compose.BackHandler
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
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import io.github.rede97.reconsole.Feature
import io.github.rede97.reconsole.ShellProfile
import io.github.rede97.terraterm.Host
import io.github.rede97.terraterm.R
import io.github.rede97.terraterm.remote.Connection
import io.github.rede97.terraterm.remote.Connections
import io.github.rede97.terraterm.remote.Installation
import io.github.rede97.terraterm.remote.Stage

internal enum class HostPage { Overview, Configuration, Security, Profiles, Status, NewSession }

@Composable
internal fun HostDetails(host: Host, links: Connections, back: () -> Unit, showTerminal: () -> Unit) {
    val client = links[host.id]
    val online = client?.takeIf { it.stage == Stage.Online }
    val overview = rememberSaveableStateHolder()
    var page by rememberSaveable { mutableStateOf(HostPage.Overview) }
    var afterLogin by rememberSaveable { mutableStateOf<HostPage?>(null) }
    var selected by remember(online) { mutableStateOf<ShellProfile?>(null) }
    var confirm by remember { mutableStateOf<HostAction?>(null) }

    fun open(destination: HostPage) {
        if (destination == HostPage.NewSession) online?.loadCatalog()
        page = destination
    }
    fun connect(destination: HostPage) {
        if (online != null) open(destination)
        else {
            afterLogin = destination
            links.open(host)
        }
    }
    val pending = afterLogin
    if (pending != null && client != null) {
        fun finishLogin() {
            afterLogin = null
            if (client.stage == Stage.Online) open(pending) else links.disconnect(host.id)
        }
        BackHandler(onBack = ::finishLogin)
        ConnectionPage(client, ::finishLogin)
        return
    }

    fun up() {
        if (page == HostPage.Configuration) links.edited(host.id)
        page = HostPage.Overview
    }
    BackHandler(page != HostPage.Overview, onBack = ::up)
    when (page) {
        HostPage.Configuration -> EditHost(links.settings, host, ::up)
        HostPage.Security -> HostSecurity(host, client, ::up, { connect(HostPage.Security) }) { confirm = it }
        HostPage.Status -> RemoteStatus(host, client, ::up)
        HostPage.Profiles -> if (online != null) RemoteProfiles(online, ::up) { selected = it }
            else LaunchedEffect(Unit) { up() }
        HostPage.Overview, HostPage.NewSession -> overview.SaveableStateProvider(host.id) {
            RemoteOverview(host, client, back, navigate = {
                when (it) {
                    HostPage.NewSession, HostPage.Profiles, HostPage.Overview -> connect(it)
                    else -> open(it)
                }
            }, disconnect = { links.disconnect(host.id) }, remove = { confirm = HostAction.Remove },
                showTerminal = showTerminal)
        }
    }
    if (page == HostPage.NewSession || selected != null) {
        if (online != null) NewSession(online, selected, dismiss = {
            if (selected != null) selected = null else up()
        }, showTerminal = showTerminal)
        else LaunchedEffect(Unit) { up() }
    }
    confirm?.let { action ->
        HostChangeDialog(host, action, links.settings, { confirm = null }) {
            confirm = null
            links.edited(host.id)
            if (action == HostAction.Remove) back() else up()
        }
    }
}

@Composable
private fun HostSecurity(
    host: Host, client: Connection?, back: () -> Unit, connect: () -> Unit, confirm: (HostAction) -> Unit,
) {
    val sending = client?.installation == Installation.Sending
    Column(Modifier.fillMaxSize()) {
        Header(stringResource(R.string.host_security), back)
        Groups {
            LabeledGroup(host.destination) {
                if (host.pin == null) {
                    Item(Glyph.Shield, stringResource(R.string.ssh_fingerprint), stringResource(R.string.pin_pending))
                } else {
                    SshKeyInfo(stringResource(R.string.ssh_fingerprint), host.pin)
                    DestructiveAction(R.string.forget_ssh, !sending) { confirm(HostAction.Pin) }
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
                    DestructiveAction(R.string.forget_key, !sending) { confirm(HostAction.Key) }
                }
            }
        }
    }
}

@Composable
private fun RemoteStatus(host: Host, client: Connection?, back: () -> Unit) {
    Column(Modifier.fillMaxSize()) {
        Header(stringResource(R.string.remote_status), back)
        Groups {
            Group {
                Item(Glyph.Computer, host.title, host.destination)
                Divider()
                Item(Glyph.Terminal, stringResource(R.string.service_value, host.service),
                    if (host.program == "reconsole") stringResource(R.string.automatic_path) else host.program)
                Divider()
                ValueItem(host.authentication.icon, stringResource(R.string.auth_method), stringResource(host.authentication.label))
            }
            val server = client?.server
            if (client?.stage == Stage.Online && server != null) {
                Group {
                    Item(Glyph.Link, stringResource(R.string.connected),
                        stringResource(R.string.server_protocol, server.version, server.protocol.toString()))
                    Divider()
                    val sessions = client.sessions
                    val attached = sessions.count { it.status == "attached" }
                    val idle = sessions.count { it.status == "detached" }
                    ValueItem(Glyph.Activity, stringResource(R.string.remote_sessions),
                        stringResource(R.string.remote_usage, attached, idle))
                }
                for (feature in Feature.entries) {
                    if (server.missing(feature)) Hint(stringResource(feature.unavailable))
                }
                client.labelFailure?.let { FailureText(it) }
            } else {
                client?.failure?.let { FailureText(it) } ?: Hint(stringResource(R.string.disconnected))
            }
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
