// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import io.github.rede97.terraterm.Appearance
import io.github.rede97.terraterm.Host
import io.github.rede97.terraterm.R
import io.github.rede97.terraterm.remote.Connection
import io.github.rede97.terraterm.remote.Connections
import io.github.rede97.terraterm.remote.Stage

@Composable
internal fun AddHostButton(add: () -> Unit) {
    IconButton(onClick = add) { Icon(Glyph.Add, stringResource(R.string.add_host)) }
}

@Composable
internal fun Dashboard(
    hosts: List<Host>, manage: (Host?) -> Unit, links: Connections?, showTerminal: () -> Unit, connect: (Host) -> Unit,
) {
    var filter by rememberSaveable { mutableIntStateOf(0) }
    Column(Modifier.fillMaxSize()) {
        Header(stringResource(R.string.dashboard)) {
            if (hosts.isNotEmpty()) AddHostButton { manage(null) }
        }
        if (hosts.isEmpty()) {
            Groups {
                Group {
                    Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                        Image(painterResource(R.drawable.terraterm), null, Modifier.size(56.dp))
                        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            Text(stringResource(R.string.app_name), style = MaterialTheme.typography.titleMedium)
                            Text(stringResource(R.string.introduction), style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                    Row(Modifier.padding(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 12.dp)) {
                        PrimaryAction(stringResource(R.string.add_host)) { manage(null) }
                    }
                }
                Preparation()
            }
        } else {
            val online = hosts.mapNotNull { links?.get(it.id) }.filter { it.stage == Stage.Online }
            val running = online.sumOf { client -> client.sessions.count { it.status == "attached" || it.status == "detached" } }
            LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(16.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp)) {
                item {
                    Group {
                        if (online.isEmpty()) {
                            Item(Glyph.Computer, stringResource(R.string.disconnected),
                                stringResource(R.string.saved_summary, hosts.size))
                        } else {
                            Item(Glyph.Computer, stringResource(R.string.online_hosts, online.size, hosts.size),
                                stringResource(R.string.running_sessions, running))
                        }
                    }
                }
                item {
                    SlidingBar(listOf(stringResource(R.string.sessions), stringResource(R.string.history)),
                        filter, { filter = it })
                }
                items(hosts, key = { it.id }) { host ->
                    val client = links?.get(host.id)
                    val connected = client?.stage == Stage.Online
                    var collapsed by rememberSaveable { mutableStateOf(false) }
                    val expanded = connected && !collapsed
                    val angle by animateFloatAsState(if (expanded) 90f else 0f, label = "disclosure")
                    val status = when {
                        connected -> R.string.connected
                        client?.failure != null -> R.string.connection_error
                        else -> R.string.disconnected
                    }
                    Group {
                        HostItem(host, onClick = {
                            collapsed = expanded
                            if (!connected) connect(host)
                            else if (expanded && links?.terminals?.hasLive(host.id) != true) links?.disconnect(host.id)
                        }, onDetails = { manage(host) }) {
                            Text(stringResource(status), style = MaterialTheme.typography.labelSmall,
                                color = if (connected) Blue else MaterialTheme.colorScheme.onSurfaceVariant)
                            Icon(Glyph.Next, null, Modifier.size(16.dp).rotate(angle), MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                        AnimatedVisibility(expanded) {
                            Column {
                                Divider()
                                if (connected) {
                                    NewSession(client, showTerminal)
                                    LiveRows(client, filter == 1, showTerminal)
                                    if (filter == 1) TextButton(onClick = client::loadHistory,
                                        modifier = Modifier.fillMaxWidth()) {
                                        Text(stringResource(R.string.refresh), color = Blue)
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun LiveRows(client: Connection, history: Boolean, showTerminal: () -> Unit) {
    if (history) {
        LaunchedEffect(client) {
            if (client.history == null && client.historyFailure == null) client.loadHistory()
        }
        val entries = client.history
        val error = client.historyFailure
        when {
            error != null -> FailureText(error)
            entries == null -> Hint(stringResource(R.string.loading))
            entries.isEmpty() -> Hint(stringResource(R.string.empty_history))
            else -> entries.forEach { entry ->
                // Never expose arbitrary command arguments in the overview.
                Item(Glyph.Terminal, entry.command.first(), entry.cwd)
            }
        }
    } else {
        if (client.sessions.isEmpty()) Hint(stringResource(R.string.empty_sessions))
        client.sessions.forEach { session ->
            val local = session.target?.let { client.terminals.find(client.host.id, it) }
            val status = when {
                local != null -> R.string.control_here
                session.status == "attached" -> R.string.occupied
                session.status == "detached" -> R.string.available
                session.status == "exited" -> R.string.exited
                else -> R.string.unknown
            }
            val label = client.label(session)
            val open: (() -> Unit)? = if (local != null || status == R.string.available) {
                { if (client.attach(session)) showTerminal() }
            } else null
            ItemRow({ Icon(Glyph.Terminal, null, Modifier.size(19.dp)) }, open, trailing = {
                Text(stringResource(status), style = MaterialTheme.typography.labelSmall,
                    color = if (open != null) Blue else MaterialTheme.colorScheme.onSurfaceVariant)
            }) { SessionText(local?.label(label) ?: label) }
        }
    }
}

@Composable
internal fun Preparation() {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(stringResource(R.string.prepare), Modifier.padding(start = 12.dp),
            style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Group {
            Item(Glyph.Computer, stringResource(R.string.prepare_service), stringResource(R.string.prepare_service_body))
            Divider()
            Item(Glyph.Terminal, stringResource(R.string.prepare_ssh), stringResource(R.string.prepare_ssh_body))
            Divider()
            Item(Glyph.Link, stringResource(R.string.prepare_path), stringResource(R.string.prepare_path_body))
        }
    }
}

@Preview(locale = "zh", showBackground = true, backgroundColor = 0xFFF0F0F3)
@Composable
private fun FirstRunPreview() {
    TerraTheme(Appearance.Light) { Dashboard(emptyList(), {}, null, {}) {} }
}
