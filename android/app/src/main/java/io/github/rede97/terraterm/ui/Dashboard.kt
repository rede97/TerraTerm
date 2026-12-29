// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import io.github.rede97.reconsole.ProtocolVersion
import io.github.rede97.terraterm.Appearance
import io.github.rede97.terraterm.Host
import io.github.rede97.terraterm.R
import io.github.rede97.terraterm.remote.Connection
import io.github.rede97.terraterm.remote.Connections
import io.github.rede97.terraterm.remote.ShellState
import io.github.rede97.terraterm.remote.Stage

@Composable
internal fun Dashboard(
    links: Connections, manage: (Host?) -> Unit, showTerminal: () -> Unit, connect: (Host) -> Unit,
) {
    var page by rememberSaveable { mutableIntStateOf(0) }
    val hosts = links.settings.hosts
    val tabs = links.terminals
    val held = tabs.held
    Column(Modifier.fillMaxSize()) {
        Header(stringResource(R.string.dashboard), icon = Glyph.Dashboard)
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PagePadding) {
            item {
                OverviewCard(hosts.size, held.size) {
                    page = 0
                    manage(null)
                }
                // Jiumi's 20/8 dp gaps include the 7 dp touch inset on each side of the track.
                SlidingBar(listOf(stringResource(R.string.remote), stringResource(R.string.my_sessions)),
                    page, { page = it }, Modifier.padding(top = 13.dp, bottom = 1.dp),
                    icon = { if (it == 0) Glyph.Computer else Glyph.Terminal })
            }
            if (page == 0) {
                if (hosts.isEmpty()) item { Preparation() }
                itemsIndexed(hosts, key = { _, host -> host.id }) { index, host ->
                    if (index > 0) Spacer(Modifier.height(8.dp))
                    RemoteHost(host, links, { manage(host) }, { connect(host) }, showTerminal)
                }
            } else {
                if (held.isEmpty()) item {
                    Group {
                        Item(Glyph.Terminal, stringResource(R.string.no_held_sessions),
                            stringResource(R.string.select_session), onClick = { page = 0 })
                    }
                }
                itemsIndexed(held) { index, tab ->
                    if (index > 0) Spacer(Modifier.height(8.dp))
                    Group {
                        ItemRow({ Icon(Glyph.Terminal, null, Modifier.size(19.dp)) }, onClick = {
                            if (tab.state == ShellState.Attached) {
                                tabs.select(tab)
                                showTerminal()
                            }
                        }, trailing = null) {
                            SessionText(links.label(tab), tab.hostTitle)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun OverviewCard(hosts: Int, held: Int, add: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    val name = stringResource(R.string.app_name)
    val hostLabel = stringResource(R.string.hosts)
    val sessionLabel = stringResource(R.string.held_sessions)
    Surface(Modifier.fillMaxWidth(), shape = GroupShape) {
        Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Image(painterResource(R.drawable.terraterm), null, Modifier.size(28.dp))
                    Text(name, style = MaterialTheme.typography.titleMedium)
                }
                val number = SpanStyle(color = colors.secondary, fontWeight = FontWeight.SemiBold, fontFeatureSettings = "tnum")
                Text(buildAnnotatedString {
                    append(hostLabel)
                    withStyle(number) { append("\u00a0$hosts") }
                    append("   ·   ")
                    append(sessionLabel)
                    withStyle(number) { append("\u00a0$held") }
                }, style = MaterialTheme.typography.bodySmall, color = colors.onSurfaceVariant)
            }
            IconButton(onClick = add, modifier = Modifier.size(52.dp).background(colors.surfaceVariant, CircleShape)) {
                Icon(Glyph.Add, stringResource(R.string.add_host), Modifier.size(28.dp))
            }
        }
    }
}

@Composable
private fun RemoteHost(host: Host, links: Connections, details: () -> Unit, connect: () -> Unit, showTerminal: () -> Unit) {
    val client = links[host.id]
    val connected = client?.stage == Stage.Online
    var collapsed by rememberSaveable { mutableStateOf(false) }
    val expanded = connected && !collapsed
    val angle by animateFloatAsState(if (expanded) 90f else 0f, label = "disclosure")
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    Group {
        ItemRow({ PlatformIcon(host.platform) }, onClick = {
            collapsed = expanded
            if (!connected) connect()
            else if (expanded && !links.terminals.hasLive(host.id)) links.disconnect(host.id)
        }, onDetails = details, trailing = {
            Icon(Glyph.Next, null, Modifier.size(16.dp).rotate(angle), muted)
        }) {
            Text(host.title, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium,
                maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(host.destination, style = MaterialTheme.typography.bodySmall, color = muted,
                maxLines = 1, overflow = TextOverflow.Ellipsis)
            ServiceLine(host.service, client)
        }
        AnimatedVisibility(expanded) {
            if (connected) Column {
                Divider()
                NewSession(client, showTerminal)
                LiveRows(client, showTerminal)
            }
        }
    }
}

@Composable
private fun ServiceLine(service: String, client: Connection?) {
    val colors = MaterialTheme.colorScheme
    val (label, color) = when {
        client?.stage != Stage.Online -> R.string.remote_offline to colors.error
        client.server?.limited == true || client.labelFailure != null -> R.string.remote_limit to
            if (colors.surface.luminance() > 0.5f) Color(0xFF915800) else Color(0xFFFFC166)
        else -> R.string.remote_online to colors.tertiary
    }
    val style = MaterialTheme.typography.bodySmall
    // Reserve seven monospace letters or four CJK characters, including at larger font scales.
    val width = with(LocalDensity.current) { style.fontSize.toDp() * 4.5f }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Box(Modifier.size(6.dp).background(color, CircleShape))
        Text(stringResource(label), Modifier.width(width), color = color, style = style,
            fontFamily = FontFamily.Monospace, maxLines = 1)
        Text(service, color = colors.onSurfaceVariant, style = style, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun LiveRows(client: Connection, showTerminal: () -> Unit) {
    if (client.sessions.isEmpty()) Hint(stringResource(R.string.empty_sessions))
    client.sessions.forEach { session ->
        val local = session.target?.let { client.terminals.find(client.host.id, it) }
        val status = when {
            local?.state == ShellState.Attached -> R.string.control_here
            local != null -> R.string.terminal_opening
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
                color = when {
                    local != null -> MaterialTheme.colorScheme.secondary
                    open != null -> MaterialTheme.colorScheme.onSurface
                    else -> MaterialTheme.colorScheme.onSurfaceVariant
                })
        }) { SessionText(local?.label(label) ?: label) }
    }
}

@Composable
private fun Preparation() {
    Group {
        Text(stringResource(R.string.prepare), Modifier.padding(start = 16.dp, top = 10.dp, bottom = 4.dp),
            style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Item(Glyph.Computer, stringResource(R.string.prepare_service),
            stringResource(R.string.prepare_service_body, ProtocolVersion.CURRENT.toString()))
        Divider()
        Item(Glyph.Key, stringResource(R.string.prepare_ssh), stringResource(R.string.prepare_ssh_body))
        Divider()
        Item(Glyph.Link, stringResource(R.string.prepare_path), stringResource(R.string.prepare_path_body))
    }
}

@Preview(locale = "zh", showBackground = true, backgroundColor = 0xFFF0F0F3)
@Composable
private fun OverviewPreview() {
    TerraTheme(Appearance.Light) { OverviewCard(2, 1) {} }
}
