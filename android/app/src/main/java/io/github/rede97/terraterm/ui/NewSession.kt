// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import io.github.rede97.terraterm.R
import io.github.rede97.terraterm.remote.Connection
import io.github.rede97.terraterm.remote.ProfileKind
import io.github.rede97.terraterm.remote.ReConsoleJson
import io.github.rede97.terraterm.remote.Stage

@Composable
internal fun NewSession(client: Connection, showTerminal: () -> Unit) {
    var open by rememberSaveable(client.host.id) { mutableStateOf(false) }
    TextButton(modifier = Modifier.fillMaxWidth(), onClick = {
        client.loadCatalog()
        open = true
    }) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Icon(Glyph.Add, null, Modifier.size(18.dp), Blue)
            Text(stringResource(R.string.new_session), color = Blue)
        }
    }
    if (!open || client.stage != Stage.Online) return
    val catalog = client.catalog
    val error = client.catalogFailure
    AlertDialog(
        onDismissRequest = { open = false },
        title = {
            Column {
                Text(stringResource(R.string.new_session), style = MaterialTheme.typography.titleLarge)
                Text(client.host.destination, style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        },
        text = {
            when {
                error != null -> FailureText(error)
                catalog == null -> LinearProgressIndicator(Modifier.fillMaxWidth(), color = Blue)
                catalog.profiles.isEmpty() -> Hint(stringResource(R.string.no_profiles))
                else -> {
                    var cwd by rememberSaveable(catalog.home) { mutableStateOf(catalog.home) }
                    val directory = cwd.ifEmpty { catalog.home }
                    val valid = ReConsoleJson.validPath(directory) && directory.startsWith('/') == catalog.home.startsWith('/')
                    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        Field(R.string.remote_directory, cwd, { cwd = it },
                            error = if (valid) null else R.string.absolute_directory, keyboard = KeyboardType.Text, last = true)
                        LazyColumn(Modifier.heightIn(max = 384.dp)) {
                            items(catalog.profiles) { profile ->
                                val kind = when (profile.kind) {
                                    ProfileKind.Login -> R.string.login_shell
                                    ProfileKind.Saved -> R.string.saved_profile
                                    ProfileKind.Discovered -> R.string.detected_shell
                                }
                                val executable = profile.command.first().substringAfterLast('/').substringAfterLast('\\')
                                val run: (() -> Unit)? = if (!valid) null else ({
                                    if (open && client.stage == Stage.Online) {
                                        open = false
                                        client.newShell(profile, directory)
                                        showTerminal()
                                    }
                                })
                                Item(Glyph.Terminal, profile.name, "${stringResource(kind)} · $executable", run)
                            }
                        }
                    }
                }
            }
        },
        confirmButton = {
            if (error != null) TextButton(onClick = client::loadCatalog) { Text(stringResource(R.string.refresh)) }
        },
        dismissButton = {
            TextButton(onClick = { open = false }, modifier = Modifier.padding(end = 4.dp)) { Text(stringResource(R.string.cancel)) }
        },
    )
}
