// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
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
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.SecureFlagPolicy
import androidx.lifecycle.compose.LifecycleResumeEffect
import io.github.rede97.reconsole.Failure
import io.github.rede97.reconsole.RemoteSession
import io.github.rede97.reconsole.SessionDetail
import io.github.rede97.reconsole.SessionHistory
import io.github.rede97.reconsole.SessionLabel
import io.github.rede97.terraterm.R
import io.github.rede97.terraterm.remote.Connection
import io.github.rede97.terraterm.remote.SessionSeat
import io.github.rede97.terraterm.remote.SessionSelection
import io.github.rede97.terraterm.remote.SessionTermination
import io.github.rede97.terraterm.remote.sessionSeat
import org.json.JSONObject

@Composable
internal fun SessionDetails(client: Connection, selection: SessionSelection, back: () -> Unit, showTerminal: () -> Unit) {
    val row = selection.find(client.sessions)
    val local = client.terminals.find(client.host.id, selection.target)
    val seat = row?.let { sessionSeat(it, local) }
    var generation by remember { mutableIntStateOf(0) }
    var snapshot by remember { mutableStateOf<SessionDetail?>(null) }
    var problem by remember { mutableStateOf<Failure?>(null) }
    // A title change or a ticking uptime must not generate another info request. Only keep the
    // command vector in this visible page, and discard it on pause, seat change or navigation.
    if (row != null && client.termination == null) {
        LifecycleResumeEffect(client, selection, generation, seat, row.status) {
            problem = null
            val job = client.inspect(selection, { problem = it }, { snapshot = it })
            onPauseOrDispose {
                job?.cancel()
                snapshot = null
            }
        }
    }
    val info = snapshot
    Column(Modifier.fillMaxSize()) {
        Header(stringResource(R.string.session_details), back) {
            if (seat != null) {
                Text(stringResource(seat.label), style = MaterialTheme.typography.labelSmall, color = seat.color())
                IconButton(onClick = { generation++ }, enabled = info != null || problem != null) {
                    Icon(Glyph.Refresh, stringResource(R.string.refresh), Modifier.size(19.dp))
                }
            }
        }
        if (row == null || seat == null) {
            Hint(stringResource(R.string.session_replaced))
            return@Column
        }
        val remote = client.label(row)
        val label = local?.label(remote) ?: remote
        Groups {
            SessionHeader(row, label, info)
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                ActionTile(Glyph.Terminal, R.string.session_open, seat != SessionSeat.Occupied) {
                    if (client.attach(row)) showTerminal()
                }
                ActionTile(Glyph.Detach, R.string.session_detach, seat == SessionSeat.Local) { client.detachHere(row) }
                ActionTile(Glyph.Stop, R.string.session_terminate, seat != SessionSeat.Opening && info != null,
                    danger = true) { client.askToTerminate(row) }
            }
            when {
                info != null -> {
                    ProcessInfo(info, row.startedAtMs ?: info.startedAtMs)
                    ConnectionInfo(client, info, seat)
                    HistoryInfo(info.history)
                }
                problem != null -> problem?.let { FailureText(it) }
                else -> StatusProgress()
            }
        }
    }
}

@Composable
private fun SessionHeader(row: RemoteSession, label: SessionLabel, info: SessionDetail?) {
    val colors = MaterialTheme.colorScheme
    val name = when (info?.named ?: label.named) {
        true -> row.name
        false -> stringResource(R.string.session_unnamed)
        null -> "—"
    }
    Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp)) {
        Box(Modifier.size(52.dp).background(colors.surface, GroupShape), contentAlignment = Alignment.Center) {
            Icon(Glyph.Terminal, null, Modifier.size(28.dp))
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(sessionLabelText(label.heading ?: info?.profile ?: stringResource(R.string.terminal)),
                style = MaterialTheme.typography.titleLarge, maxLines = 2, overflow = TextOverflow.Ellipsis)
            val directory = label.directory?.takeUnless { label.launchDirectory } ?: info?.directory
            val launch = info?.launchDirectory ?: label.directory
            val path = directory ?: launch?.let { stringResource(R.string.launch_directory, it) }
                ?: stringResource(R.string.directory_unknown)
            SelectionContainer { Text(sessionLabelText(path), style = MaterialTheme.typography.bodySmall, color = colors.onSurfaceVariant) }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                Icon(Glyph.Tag, null, Modifier.size(14.dp), colors.onSurfaceVariant)
                Text(name, style = RemoteTextStyle, color = colors.onSurfaceVariant)
            }
        }
    }
}

@Composable
private fun ProcessInfo(info: SessionDetail, start: Long?) {
    val clock = rememberSessionClock(start != null)
    var reveal by remember(info) { mutableStateOf(false) }
    LabeledGroup(stringResource(R.string.session_info)) {
        ValueItem(Glyph.Layers, stringResource(R.string.session_profile), info.profile ?: "—")
        Divider()
        val program = info.command.firstOrNull()
        Item(Glyph.Terminal, stringResource(R.string.session_command), program ?: "—",
            onClick = if (program == null) null else ({ reveal = true }))
        Divider()
        ValueItem(Glyph.Tag, stringResource(R.string.session_host_pid), info.target.pid.toString())
        Divider()
        ValueItem(Glyph.Computer, stringResource(R.string.session_grid), "${info.cols} × ${info.rows}")
        Divider()
        ValueItem(Glyph.History, stringResource(R.string.session_uptime),
            uptimeText(start?.let { displayedAgeSeconds(it, clock.longValue) }))
    }
    // Arguments may contain credentials. Show only on demand in a secure window, preserving
    // argument boundaries, whitespace and empty arguments without constructing a shell command.
    if (reveal) AlertDialog(
        onDismissRequest = { reveal = false },
        properties = DialogProperties(securePolicy = SecureFlagPolicy.SecureOn),
        title = { Text(stringResource(R.string.session_command)) },
        text = {
            LazyColumn(Modifier.heightIn(max = 360.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                itemsIndexed(info.command) { index, argument ->
                    SelectionContainer { Text(remember(argument, index) { "[$index] ${JSONObject.quote(argument)}" }, style = RemoteTextStyle) }
                }
            }
        },
        confirmButton = { TextButton(onClick = { reveal = false }) { Text(stringResource(R.string.session_done)) } },
    )
}

@Composable
private fun ConnectionInfo(client: Connection, info: SessionDetail, seat: SessionSeat) {
    val occupant = info.occupant
    val owner = when {
        seat == SessionSeat.Available -> stringResource(R.string.session_no_client)
        seat == SessionSeat.Opening -> stringResource(R.string.connecting)
        occupant != null -> "${occupant.name} · ${occupant.app} / ${occupant.platform}"
        seat == SessionSeat.Local -> client.deviceName
        else -> stringResource(R.string.session_not_reported)
    }
    val observers = info.observers
    val viewing = when {
        !info.canObserve -> stringResource(R.string.session_unsupported)
        observers == null -> stringResource(R.string.session_supported)
        else -> stringResource(R.string.session_observers, observers)
    }
    LabeledGroup(stringResource(R.string.host_connection)) {
        HostItem(client.host)
        Divider()
        Item(Glyph.Account, stringResource(R.string.session_controller), owner)
        Divider()
        ValueItem(Glyph.Computer, stringResource(R.string.session_viewing), viewing)
    }
}

@Composable
private fun HistoryInfo(history: SessionHistory?) {
    val locale = LocalConfiguration.current.locales[0]
    val used = history?.storedBytes
    val budget = history?.budgetBytes
    val usedRows = history?.storedRows
    val rows = history?.budgetRows
    LabeledGroup(stringResource(R.string.gesture_history)) {
        if (budget == 0L || rows == 0L) {
            Item(Glyph.History, stringResource(R.string.history_off))
        } else if (used == null && budget == null && usedRows == null && rows == null) {
            Item(Glyph.History, stringResource(R.string.session_not_reported))
        } else {
            if (usedRows != null || rows != null) {
                ValueItem(Glyph.Layers, stringResource(R.string.session_history_rows),
                    "${usedRows ?: "—"} / ${rows ?: "—"}")
            }
            if (used != null || budget != null) {
                if (usedRows != null || rows != null) Divider()
                val bytes = used?.let { formatCapacity(it, locale) } ?: "—"
                val limit = budget?.let { formatCapacity(it, locale) } ?: "—"
                Item(Glyph.Memory, stringResource(R.string.session_history_bytes), "$bytes / $limit")
            }
        }
    }
}

@Composable
internal fun TerminationDialog(client: Connection, pending: SessionTermination, ended: () -> Unit) {
    val phase = pending.phase
    if (phase == SessionTermination.Phase.Ended) {
        LaunchedEffect(pending) {
            client.dismissTermination()
            ended()
        }
        return
    }
    val sending = phase == SessionTermination.Phase.Sending
    val canConfirm = phase == SessionTermination.Phase.Confirm
    AlertDialog(
        onDismissRequest = client::dismissTermination,
        title = { Text(stringResource(R.string.session_stop_title)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(sessionLabelText(pending.title ?: stringResource(R.string.terminal)), style = MaterialTheme.typography.titleMedium)
                Text("${client.host.title} · ${client.host.service}", style = MaterialTheme.typography.bodySmall)
                Text(client.host.destination, style = RemoteTextStyle)
                Text("PID ${pending.selection.target.pid} · ${stringResource(pending.seat.label)}", color = pending.seat.color())
                when (phase) {
                    SessionTermination.Phase.Confirm -> Text(stringResource(if (pending.attached)
                        R.string.session_stop_occupied else R.string.session_stop_warning))
                    SessionTermination.Phase.Sending -> StatusProgress()
                    SessionTermination.Phase.Changed -> Text(stringResource(R.string.session_stop_changed))
                    SessionTermination.Phase.Failed -> Text(stringResource(R.string.session_stop_failed))
                    SessionTermination.Phase.Ended -> Unit
                }
            }
        },
        dismissButton = {
            if (canConfirm) TextButton(onClick = client::dismissTermination) { Text(stringResource(R.string.cancel)) }
        },
        confirmButton = {
            if (canConfirm) TextButton(onClick = { client.confirmTermination(pending) }) {
                Text(stringResource(R.string.session_terminate), color = MaterialTheme.colorScheme.error)
            } else if (!sending) TextButton(onClick = client::dismissTermination) { Text(stringResource(R.string.session_done)) }
        },
    )
}
