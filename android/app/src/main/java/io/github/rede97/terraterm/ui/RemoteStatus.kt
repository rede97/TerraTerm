// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import io.github.rede97.reconsole.Failure
import io.github.rede97.reconsole.Feature
import io.github.rede97.reconsole.HostStatus
import io.github.rede97.reconsole.ManagerStatus
import io.github.rede97.reconsole.Negotiated
import io.github.rede97.reconsole.RemoteError
import io.github.rede97.terraterm.Host
import io.github.rede97.terraterm.R
import io.github.rede97.terraterm.missingFor
import io.github.rede97.terraterm.remote.Connection
import io.github.rede97.terraterm.remote.Stage
import io.github.rede97.terraterm.remote.collectStatus
import kotlinx.coroutines.ensureActive
import java.io.IOException

@Composable
internal fun RemoteStatus(host: Host, client: Connection?, back: () -> Unit, connect: () -> Unit) {
    val online = client?.takeIf { it.stage == Stage.Online }
    val peer = online?.server
    val supported = peer?.features?.contains(Feature.Status) == true
    var retry by remember(online) { mutableIntStateOf(0) }
    val history = remember(online, retry) { StatusHistory() }
    var failure by remember(history) { mutableStateOf<Failure?>(null) }
    if (online != null && supported) {
        val lifecycle = LocalLifecycleOwner.current.lifecycle
        LaunchedEffect(lifecycle, history) {
            lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
                val transport = online.transport ?: return@repeatOnLifecycle
                failure = null
                try {
                    online.service.collectStatus(transport::openBridge, history::add)
                } catch (error: IOException) {
                    ensureActive()
                    failure = (error as? RemoteError)?.failure ?: Failure.Bridge
                } finally {
                    history.clear()
                }
            }
        }
    }

    val sample = history.latest
    val problem = failure
    Column(Modifier.fillMaxSize()) {
        Header(stringResource(R.string.remote_status), back) {
            if (online != null) Row(Modifier.padding(end = 12.dp), verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Box(Modifier.size(6.dp).background(MaterialTheme.colorScheme.tertiary, CircleShape))
                Text(stringResource(if (sample == null) R.string.connected else R.string.status_live),
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PagePadding, verticalArrangement = Arrangement.spacedBy(12.dp)) {
            item { SystemSummary(host, sample) }
            when {
                client?.stage?.connecting == true -> item {
                    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) { ConnectionControls(client, back) }
                }
                online == null || peer == null -> item {
                    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        client?.failure?.let { FailureText(it) }
                        Hint(stringResource(R.string.status_connect))
                        PrimaryAction(stringResource(R.string.connect), connect)
                    }
                }
                else -> {
                    when {
                        !supported -> item { Hint(stringResource(R.string.no_status_support)) }
                        problem != null -> item {
                            Group {
                                FailureText(problem)
                                TextButton(onClick = { retry++ }, modifier = Modifier.fillMaxWidth()) {
                                    Text(stringResource(R.string.refresh))
                                }
                            }
                        }
                        sample == null -> item { StatusProgress() }
                        else -> resources(history, sample)
                    }
                    item { ManagerSummary(online, peer, sample?.manager) }
                }
            }
        }
    }
}

@Composable
private fun SystemSummary(host: Host, sample: HostStatus?) {
    val colors = MaterialTheme.colorScheme
    Surface(Modifier.fillMaxWidth(), shape = GroupShape) {
        Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            Box(Modifier.size(48.dp).background(colors.surfaceVariant, GroupShape), contentAlignment = Alignment.Center) {
                PlatformIcon(host.platform, 28.dp)
            }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                Text(sample?.hostname ?: host.title, style = MaterialTheme.typography.titleMedium,
                    maxLines = 2, overflow = TextOverflow.Ellipsis)
                val system = listOfNotNull(sample?.os ?: host.platform?.label, sample?.arch).joinToString(" · ")
                if (system.isNotEmpty()) Text(system, style = MaterialTheme.typography.bodySmall,
                    color = colors.onSurfaceVariant, maxLines = 2, overflow = TextOverflow.Ellipsis)
                if (sample?.uptimeSeconds != null) {
                    Text(stringResource(R.string.status_system_uptime, uptimeText(sample.uptimeSeconds)),
                        style = MaterialTheme.typography.bodySmall, color = colors.onSurfaceVariant)
                } else {
                    Text(host.destination, style = RemoteTextStyle, color = colors.onSurfaceVariant,
                        maxLines = 2, overflow = TextOverflow.Ellipsis)
                }
            }
        }
    }
}

private fun LazyListScope.resources(history: StatusHistory, sample: HostStatus) {
    item(key = "cpu") {
        val cpu = sample.cpu
        val cores = cpu.physicalCores?.let { stringResource(R.string.status_cores, it) }
        val threads = cpu.logicalCores?.let { stringResource(R.string.status_threads, it) }
        UsageCard(history, Glyph.Cpu, "CPU", cpu.model, listOfNotNull(cores, threads).joinToString(" · ")) {
            it.cpu.usagePercent
        }
    }
    item(key = "ram") {
        CapacityCard(history, stringResource(R.string.status_memory), null,
            { it.memory.usedBytes }, { it.memory.totalBytes })
    }
    sample.gpus.forEachIndexed { index, gpu ->
        val name = gpu.name
        val suffix = if (sample.gpus.size > 1) " ${index + 1}" else ""
        item(key = "gpu:$index") {
            UsageCard(history, Glyph.Gpu, "GPU$suffix", name) { it.adapter(index, name)?.usagePercent }
        }
        if (gpu.usedBytes != null || gpu.totalBytes != null) item(key = "vram:$index") {
            CapacityCard(history, stringResource(R.string.status_vram) + suffix, name,
                { it.adapter(index, name)?.usedBytes }, { it.adapter(index, name)?.totalBytes })
        }
    }
}

@Composable
private fun ManagerSummary(client: Connection, peer: Negotiated, manager: ManagerStatus?) {
    val host = client.host
    val attached = manager?.attached ?: client.sessions.count { it.status == "attached" }
    val idle = manager?.detached ?: client.sessions.count { it.status == "detached" }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        LabeledGroup("ReConsole") {
            Item(Glyph.Terminal, stringResource(R.string.service_value, manager?.namespace ?: host.service),
                stringResource(R.string.server_protocol, manager?.version ?: peer.version, peer.protocol.toString()))
            if (manager != null) {
                Divider()
                ValueItem(Glyph.History, stringResource(R.string.status_manager_uptime), uptimeText(manager.uptimeSeconds))
                Divider()
                ValueItem(Glyph.Tag, stringResource(R.string.status_manager_pid), manager.pid.toString())
            }
            Divider()
            ValueItem(Glyph.Activity, stringResource(R.string.remote_sessions), stringResource(R.string.remote_usage, attached, idle))
            Divider()
            Item(Glyph.Folder, stringResource(R.string.status_program),
                if (host.program == "reconsole") stringResource(R.string.automatic_path) else host.program)
            Divider()
            ValueItem(host.authentication.icon, stringResource(R.string.auth_method), stringResource(host.authentication.label))
        }
        for (feature in Feature.entries) {
            if (feature != Feature.Status && peer.missingFor(host, feature)) Hint(stringResource(feature.unavailable))
        }
        client.labelFailure?.let { FailureText(it) }
    }
}
