// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.LinearProgressIndicator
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
import io.github.rede97.terraterm.Authentication
import io.github.rede97.terraterm.Host
import io.github.rede97.terraterm.R
import io.github.rede97.terraterm.remote.Connection
import io.github.rede97.terraterm.remote.Installation
import io.github.rede97.terraterm.remote.Stage

@Composable
internal fun HostDetails(
    host: Host, client: Connection?, connect: () -> Unit, edit: () -> Unit, disconnect: () -> Unit, back: () -> Unit,
) {
    val online = client?.stage == Stage.Online
    Column(Modifier.fillMaxSize()) {
        Header(host.title, back) {
            TextButton(onClick = edit, enabled = !online || client?.installation != Installation.Sending) {
                Text(stringResource(R.string.edit))
            }
        }
        Groups {
            Group {
                HostItem(host, host.destination, stringResource(R.string.service_value, host.service))
                Divider()
                Item(Glyph.Link, stringResource(R.string.auth_method), stringResource(host.authentication.label)) {
                    Text(stringResource(if (online) R.string.connected else R.string.disconnected),
                        style = MaterialTheme.typography.bodySmall,
                        color = if (online) Blue else MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            Group {
                val label = stringResource(R.string.ssh_fingerprint)
                if (host.pin == null) Item(Glyph.Info, label, stringResource(R.string.pin_pending))
                else Fingerprint(label, host.pin)
                if (host.authentication == Authentication.HostKey) {
                    host.keyFingerprint?.let { Fingerprint(stringResource(R.string.phone_key), it) }
                }
            }
            if (client?.stage == Stage.Online) {
                InstallKey(client)
                TextButton(onClick = disconnect, enabled = client.installation != Installation.Sending,
                    modifier = Modifier.fillMaxWidth()) {
                    Text(stringResource(R.string.disconnect), color = Blue)
                }
            } else {
                client?.failure?.let { FailureText(it) }
                Hint(stringResource(R.string.connect_for_key))
                PrimaryAction(stringResource(if (client?.stage == Stage.Failed) R.string.retry else R.string.connect), connect)
            }
        }
    }
}

@Composable
private fun InstallKey(client: Connection) {
    var confirm by remember(client) { mutableStateOf(false) }
    val state = client.installation
    when (state) {
        Installation.Sending -> {
            LinearProgressIndicator(Modifier.fillMaxWidth(), color = Blue)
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
        text = { Text(stringResource(R.string.install_key_detail, client.host.destination)) },
        dismissButton = { TextButton(onClick = { confirm = false }) { Text(stringResource(R.string.cancel)) } },
        confirmButton = {
            TextButton(onClick = { confirm = false; client.installPublicKey() }) {
                Text(stringResource(R.string.install))
            }
        },
    )
}
