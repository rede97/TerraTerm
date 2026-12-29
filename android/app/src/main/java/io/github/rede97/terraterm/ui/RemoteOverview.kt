// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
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
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.rede97.reconsole.Failure
import io.github.rede97.reconsole.RecentLaunch
import io.github.rede97.reconsole.RemoteSession
import io.github.rede97.reconsole.SessionLabel
import io.github.rede97.terraterm.Host
import io.github.rede97.terraterm.R
import io.github.rede97.terraterm.remote.Connection
import io.github.rede97.terraterm.remote.Installation
import io.github.rede97.terraterm.remote.ShellState
import io.github.rede97.terraterm.remote.Stage
import java.text.DateFormat
import java.util.Date

@Composable
internal fun RemoteOverview(
    host: Host, client: Connection?, back: () -> Unit, navigate: (HostPage) -> Unit,
    disconnect: () -> Unit, remove: () -> Unit, showTerminal: () -> Unit,
) {
    val online = client?.takeIf { it.stage == Stage.Online }
    val sending = online?.installation == Installation.Sending
    var history by rememberSaveable { mutableStateOf(false) }
    var askDisconnect by remember(online) { mutableStateOf(false) }
    var replay by remember(online) { mutableStateOf<RecentLaunch?>(null) }
    LaunchedEffect(history, online) { if (history) online?.loadRecent() }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 24.dp)) {
        item {
            IconButton(onClick = back) { Icon(Glyph.Back, stringResource(R.string.back), Modifier.size(21.dp)) }
            Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                Box(Modifier.size(52.dp).background(MaterialTheme.colorScheme.surface, GroupShape),
                    contentAlignment = Alignment.Center) { PlatformIcon(host.platform, 32.dp) }
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    RemoteLabel(host, client, large = true)
                }
            }
            Row(Modifier.fillMaxWidth().padding(top = 20.dp, bottom = 16.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                ActionTile(Glyph.Add, R.string.new_session) { navigate(HostPage.NewSession) }
                ActionTile(Glyph.Power, if (online == null) R.string.connect else R.string.disconnect, !sending) {
                    when {
                        online == null -> navigate(HostPage.Overview)
                        online.terminals.hasLive(host.id) -> askDisconnect = true
                        else -> disconnect()
                    }
                }
                ActionTile(Glyph.Trash, R.string.remove, !sending, danger = true, onClick = remove)
            }
            client?.failure?.let { FailureText(it) }
            Group {
                ValueItem(Glyph.Settings, stringResource(R.string.remote_configuration),
                    stringResource(host.authentication.label), if (sending) null else ({ navigate(HostPage.Configuration) }))
                Divider()
                ValueItem(Glyph.Shield, stringResource(R.string.host_security),
                    stringResource(if (host.pin == null) R.string.pin_pending else R.string.pin_trusted)) {
                    navigate(HostPage.Security)
                }
                Divider()
                Item(Glyph.Terminal, stringResource(R.string.remote_profiles), onClick = { navigate(HostPage.Profiles) })
                Divider()
                ValueItem(Glyph.Activity, stringResource(R.string.remote_status),
                    online?.server?.version ?: stringResource(R.string.disconnected)) { navigate(HostPage.Status) }
            }
            SlidingBar(listOf(stringResource(R.string.remote_sessions), stringResource(R.string.remote_history)),
                if (history) 1 else 0, { history = it == 1 }, Modifier.padding(top = 13.dp, bottom = 1.dp),
                icon = { if (it == 0) Glyph.Terminal else Glyph.History })
        }
        when {
            online == null -> item { Hint(stringResource(if (history) R.string.connect_for_history else R.string.connect_for_sessions)) }
            history -> recentRows(online) { replay = it }
            else -> {
                val live = online.sessions.filter { it.target != null }
                if (live.isEmpty()) item { Hint(stringResource(R.string.empty_sessions)) }
                items(live, key = { it.name }) { session -> SessionRow(online, session, showTerminal) }
            }
        }
    }
    if (askDisconnect) AlertDialog(
        onDismissRequest = { askDisconnect = false },
        title = { Text(stringResource(R.string.disconnect)) },
        text = { Text(stringResource(R.string.disconnect_live, host.title)) },
        dismissButton = { TextButton(onClick = { askDisconnect = false }) { Text(stringResource(R.string.cancel)) } },
        confirmButton = { TextButton(onClick = { askDisconnect = false; disconnect() }) { Text(stringResource(R.string.disconnect)) } },
    )
    replay?.let { entry ->
        AlertDialog(
            onDismissRequest = { replay = null },
            title = { Text(stringResource(R.string.replay_title)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    SessionText(entry.label())
                    Text(stringResource(R.string.replay_explain))
                }
            },
            dismissButton = { TextButton(onClick = { replay = null }) { Text(stringResource(R.string.cancel)) } },
            confirmButton = {
                TextButton(onClick = {
                    if (replay != null && online?.replay(entry) == true) showTerminal()
                    replay = null
                }) { Text(stringResource(R.string.new_session)) }
            },
        )
    }
}

@Composable
private fun RowScope.ActionTile(
    icon: ImageVector, label: Int, enabled: Boolean = true, danger: Boolean = false, onClick: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    Surface(onClick = onClick, enabled = enabled, shape = ControlShape, color = colors.surface,
        contentColor = if (danger) colors.error else colors.onSurface,
        modifier = Modifier.weight(1f).heightIn(min = 62.dp).alpha(if (enabled) 1f else 0.5f)) {
        Column(Modifier.padding(horizontal = 4.dp, vertical = 8.dp), horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(5.dp, Alignment.CenterVertically)) {
            Icon(icon, null, Modifier.size(20.dp))
            Text(stringResource(label), style = MaterialTheme.typography.labelMedium,
                maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable
private fun SessionRow(client: Connection, row: RemoteSession, showTerminal: () -> Unit) {
    val local = row.target?.let { client.terminals.find(client.host.id, it) }
    val status = when {
        local?.state == ShellState.Attached -> R.string.control_here
        local != null -> R.string.terminal_opening
        row.status == "attached" -> R.string.occupied
        else -> R.string.available
    }
    val open: (() -> Unit)? = if (local != null || status == R.string.available) {
        { if (client.attach(row)) showTerminal() }
    } else null
    val label = client.label(row)
    Box(Modifier.padding(bottom = 8.dp)) {
        Group {
            ItemRow({ Icon(Glyph.Terminal, null, Modifier.size(19.dp)) }, open, trailing = {
                Text(stringResource(status), style = MaterialTheme.typography.labelSmall,
                    color = when {
                        local != null -> MaterialTheme.colorScheme.secondary
                        open != null -> MaterialTheme.colorScheme.onSurface
                        else -> MaterialTheme.colorScheme.onSurfaceVariant
                    })
            }) { SessionText(local?.label(label) ?: label) }
        }
    }
}

private fun RecentLaunch.label() = SessionLabel(profile = program.substringAfterLast('/').substringAfterLast('\\'),
    directory = directory, launchDirectory = true)

private fun LazyListScope.recentRows(client: Connection, replay: (RecentLaunch) -> Unit) {
    val failure = client.recentFailure
    val recent = client.recent
    when {
        failure != null -> item { FailureText(failure) }
        recent == null -> item { StatusProgress() }
        recent.isEmpty() -> item { Hint(stringResource(R.string.no_recent_launches)) }
        else -> items(recent, key = { it.id }) { entry ->
            Box(Modifier.padding(bottom = 8.dp)) {
                Group {
                    ItemRow({ Icon(Glyph.History, null, Modifier.size(19.dp)) }, { replay(entry) }, trailing = null) {
                        SessionText(entry.label())
                        entry.lastUsedMs?.let { time ->
                            val locale = LocalConfiguration.current.locales[0]
                            val stamp = remember(time, locale) {
                                DateFormat.getDateTimeInstance(DateFormat.SHORT, DateFormat.SHORT, locale).format(Date(time))
                            }
                            Text(stamp, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                }
            }
        }
    }
    if (recent != null || failure != null && failure !is Failure.Missing) item {
        TextButton(onClick = client::loadRecent, modifier = Modifier.fillMaxWidth()) { Text(stringResource(R.string.refresh)) }
    }
}
