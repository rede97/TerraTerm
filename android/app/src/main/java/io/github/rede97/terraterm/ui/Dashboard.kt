// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.scrollable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.PagerDefaults
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import io.github.rede97.reconsole.ProtocolVersion
import io.github.rede97.terraterm.Appearance
import io.github.rede97.terraterm.BuildConfig
import io.github.rede97.terraterm.Host
import io.github.rede97.terraterm.R
import io.github.rede97.terraterm.remote.Connection
import io.github.rede97.terraterm.remote.Connections
import io.github.rede97.terraterm.remote.ShellState
import io.github.rede97.terraterm.remote.Stage
import kotlinx.coroutines.launch

@Composable
internal fun Dashboard(links: Connections, manage: (Host?) -> Unit, showTerminal: () -> Unit) {
    val hosts = links.settings.hosts
    val tabs = links.terminals
    val held = tabs.held
    val pager = rememberPagerState { 2 }
    if (BuildConfig.DEBUG) AdbHostCommands(links) { pager.requestScrollToPage(0) }
    val scope = rememberCoroutineScope()
    val select: (Int) -> Unit = { index -> scope.launch { pager.animateScrollToPage(index) } }
    val overview: @Composable () -> Unit = {
        OverviewCard(hosts.size, held.size) {
            pager.requestScrollToPage(0)
            manage(null)
        }
        // Jiumi's 20/8 dp gaps include the 7 dp touch inset on each side of the track.
        SlidingBar(listOf(stringResource(R.string.remote), stringResource(R.string.my_sessions)),
            pager.currentPage, select, Modifier.padding(top = 13.dp, bottom = 1.dp),
            icon = { if (it == 0) Glyph.Computer else Glyph.Terminal })
    }
    Column(Modifier.fillMaxSize()) {
        Header(stringResource(R.string.dashboard), icon = Glyph.Dashboard)
        BoxWithConstraints(Modifier.fillMaxSize()) {
            // On short screens let the overview scroll away instead of squeezing out the list.
            val compact = maxHeight < 270.dp * LocalDensity.current.fontScale
            Column {
                if (!compact) Column(Modifier.fillMaxWidth().scrollable(
                    state = pager, orientation = Orientation.Horizontal,
                    reverseDirection = LocalLayoutDirection.current == LayoutDirection.Ltr,
                    flingBehavior = PagerDefaults.flingBehavior(state = pager),
                ).padding(start = 16.dp, top = PageTopGap, end = 16.dp)) { overview() }
                HorizontalPager(state = pager, modifier = Modifier.fillMaxWidth().weight(1f)) { page ->
                    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(
                        start = 16.dp, end = 16.dp, top = if (compact) PageTopGap else 0.dp, bottom = 16.dp,
                    ), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        if (compact) item { Column { overview() } }
                        if (page == 0) {
                            if (hosts.isEmpty()) item { Preparation() }
                            items(hosts, key = { it.id }) { host ->
                                Group {
                                    ItemRow({ PlatformIcon(host.platform) }, { manage(host) }, trailing = null) {
                                        RemoteLabel(host, links[host.id])
                                    }
                                }
                            }
                        } else {
                            if (held.isEmpty()) item {
                                Group {
                                    Item(Glyph.Terminal, stringResource(R.string.no_held_sessions),
                                        stringResource(R.string.select_session), onClick = { select(0) })
                                }
                            }
                            items(held) { tab ->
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
internal fun RemoteLabel(host: Host, client: Connection?, large: Boolean = false) {
    val type = MaterialTheme.typography
    Text(host.title, style = if (large) type.titleLarge else type.bodyMedium,
        fontWeight = if (large) FontWeight.SemiBold else FontWeight.Medium,
        maxLines = if (large) 2 else 1, overflow = TextOverflow.Ellipsis)
    Text(host.destination, style = type.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
        maxLines = if (large) 2 else 1, overflow = TextOverflow.Ellipsis)
    ServiceLine(host.service, client)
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
