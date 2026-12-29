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
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import io.github.rede97.reconsole.Feature
import io.github.rede97.reconsole.SessionRef
import io.github.rede97.terraterm.Host
import io.github.rede97.terraterm.R
import io.github.rede97.terraterm.remote.Connection
import io.github.rede97.terraterm.remote.Connections
import io.github.rede97.terraterm.remote.Installation
import io.github.rede97.terraterm.remote.SessionSelection
import io.github.rede97.terraterm.remote.Stage

internal enum class HostPage { Overview, Configuration, Security, Profiles, Status, NewSession }

// Save only the selected process, never its command arguments or a destructive confirmation.
private val selectionSaver = listSaver<SessionSelection?, Any>(
    save = { if (it == null) emptyList() else listOf(it.target.name, it.target.pid, it.startedAtMs ?: -1L) },
    restore = { SessionSelection(SessionRef(it[0] as String, it[1] as Long), (it[2] as Long).takeIf { ms -> ms >= 0 }) },
)

@Composable
internal fun HostDetails(host: Host, links: Connections, back: () -> Unit, showTerminal: () -> Unit) {
    val client = links[host.id]
    val online = client?.takeIf { it.stage == Stage.Online }
    val overview = rememberSaveableStateHolder()
    var page by rememberSaveable { mutableStateOf(HostPage.Overview) }
    var afterLogin by rememberSaveable { mutableStateOf<HostPage?>(null) }
    var confirm by remember { mutableStateOf<HostAction?>(null) }
    var inspection by rememberSaveable(online, stateSaver = selectionSaver) { mutableStateOf<SessionSelection?>(null) }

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
    val connecting = client?.stage?.connecting == true
    // Complete navigation outside the lazy list: scrolling the login controls off screen
    // must neither cancel the connection nor launch a requested session twice.
    if (pending != null && !connecting) LaunchedEffect(client, pending) {
        afterLogin = null
        if (client?.stage == Stage.Online) open(pending)
    }

    fun disconnect() {
        afterLogin = null
        links.disconnect(host.id)
    }
    fun up() {
        if (connecting) {
            disconnect()
            return
        }
        if (page == HostPage.Configuration) links.edited(host.id)
        if (page == HostPage.Overview) back() else page = HostPage.Overview
    }
    val selectedSession = inspection
    online?.termination?.let { pending ->
        TerminationDialog(online, pending) {
            if (inspection == pending.selection) inspection = null
        }
    }
    if (online != null && selectedSession != null) {
        BackHandler { inspection = null }
        SessionDetails(online, selectedSession, { inspection = null }, showTerminal)
        return
    }
    BackHandler(connecting || page != HostPage.Overview, onBack = ::up)
    when (page) {
        HostPage.Configuration -> EditHost(links.settings, host, ::up)
        HostPage.Security -> HostSecurity(host, client, ::up, { connect(HostPage.Security) }) { confirm = it }
        HostPage.Status -> RemoteStatus(host, client, ::up) { connect(HostPage.Status) }
        HostPage.Profiles -> if (online != null) RemoteProfiles(online, ::up)
            else LaunchedEffect(Unit) { up() }
        HostPage.Overview, HostPage.NewSession -> overview.SaveableStateProvider(host.id) {
            RemoteOverview(host, client, ::up, navigate = {
                when (it) {
                    HostPage.NewSession, HostPage.Profiles, HostPage.Overview -> connect(it)
                    else -> open(it)
                }
            }, disconnect = ::disconnect, remove = { confirm = HostAction.Remove },
                inspect = { inspection = it }, showTerminal = showTerminal)
        }
    }
    if (page == HostPage.NewSession) {
        if (online != null) NewSession(online, ::up, showTerminal)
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
    val sending = client?.installation == Installation.Sending || client?.stage?.connecting == true
    Column(Modifier.fillMaxSize()) {
        Header(stringResource(R.string.host_security), back)
        Groups {
            LabeledGroup(host.destination, RemoteTextStyle) {
                if (host.pin == null) {
                    Item(Glyph.Shield, stringResource(R.string.ssh_fingerprint), stringResource(R.string.pin_pending))
                } else {
                    SshKeyInfo(stringResource(R.string.ssh_fingerprint), host.pin)
                    DestructiveAction(R.string.forget_ssh, !sending) { confirm(HostAction.Pin) }
                }
            }
            if (client?.stage?.connecting == true) {
                ConnectionControls(client, back)
            } else if (client?.stage == Stage.Online) {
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
        text = {
            val address = client.host.destination
            Text(addressMessage(stringResource(R.string.install_key_detail, address), address),
                Modifier.verticalScroll(rememberScrollState()))
        },
        dismissButton = { TextButton(onClick = { confirm = false }) { Text(stringResource(R.string.cancel)) } },
        confirmButton = {
            TextButton(onClick = { confirm = false; client.installPublicKey() }) {
                Text(stringResource(R.string.install))
            }
        },
    )
}
