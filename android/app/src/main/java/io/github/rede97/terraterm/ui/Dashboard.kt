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

@Composable
internal fun AddHostButton(add: () -> Unit) {
    IconButton(onClick = add) { Icon(Glyph.Add, stringResource(R.string.add_host)) }
}

@Composable
internal fun Dashboard(hosts: List<Host>, edit: (Host?) -> Unit) {
    var filter by rememberSaveable { mutableIntStateOf(0) }
    Column(Modifier.fillMaxSize()) {
        Header(stringResource(R.string.dashboard)) {
            if (hosts.isNotEmpty()) AddHostButton { edit(null) }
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
                        PrimaryAction(stringResource(R.string.add_host)) { edit(null) }
                    }
                }
                Preparation()
            }
        } else {
            LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(16.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp)) {
                item {
                    Group {
                        Item(Glyph.Computer, stringResource(R.string.disconnected),
                            stringResource(R.string.saved_summary, hosts.size))
                    }
                }
                item {
                    SlidingBar(listOf(stringResource(R.string.sessions), stringResource(R.string.history)),
                        filter, { filter = it })
                }
                items(hosts, key = { it.id }) { host ->
                    var expanded by rememberSaveable { mutableStateOf(false) }
                    val angle by animateFloatAsState(if (expanded) 90f else 0f, label = "disclosure")
                    Group {
                        Item(Glyph.Computer, host.title, "${host.destination}\n${host.service}", { expanded = !expanded }) {
                            Text(stringResource(R.string.disconnected), style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant)
                            Icon(Glyph.Next, null, Modifier.size(16.dp).rotate(angle), MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                        AnimatedVisibility(expanded) {
                            Column {
                                Divider()
                                Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp),
                                    verticalAlignment = Alignment.CenterVertically) {
                                    Text(stringResource(if (filter == 0) R.string.sessions_offline else R.string.history_offline),
                                        Modifier.weight(1f).padding(vertical = 10.dp),
                                        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                    TextButton(onClick = { edit(host) }) { Text(stringResource(R.string.edit), color = Blue) }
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
internal fun Preparation() {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(stringResource(R.string.prepare), Modifier.padding(start = 12.dp),
            style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Group {
            Item(Glyph.Computer, stringResource(R.string.prepare_service), stringResource(R.string.prepare_service_body))
            Divider()
            Item(Glyph.Terminal, stringResource(R.string.prepare_ssh), stringResource(R.string.prepare_ssh_body))
            Divider()
            Item(Glyph.Link, stringResource(R.string.prepare_pair), stringResource(R.string.prepare_pair_body))
        }
    }
}

@Preview(locale = "zh", showBackground = true, backgroundColor = 0xFFF0F0F3)
@Composable
private fun FirstRunPreview() {
    TerraTheme(Appearance.Light) { Dashboard(emptyList()) {} }
}
