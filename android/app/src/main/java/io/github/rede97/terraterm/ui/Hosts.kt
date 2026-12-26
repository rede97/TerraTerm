// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import io.github.rede97.terraterm.Host
import io.github.rede97.terraterm.LocalSettings
import io.github.rede97.terraterm.R
import java.util.UUID

@Composable
internal fun SavedHosts(hosts: List<Host>, edit: (Host?) -> Unit) {
    Groups {
        if (hosts.isNotEmpty()) Group {
            hosts.forEachIndexed { index, host ->
                if (index > 0) Divider()
                Item(Glyph.Computer, host.title, "${host.destination}\n${host.service}", { edit(host) })
            }
        } else PrimaryAction(stringResource(R.string.add_host)) { edit(null) }
        Hint(stringResource(R.string.local_only))
    }
}

@Composable
internal fun Field(
    label: Int, value: String, onChange: (String) -> Unit, error: Int? = null,
    keyboard: KeyboardType = KeyboardType.Ascii, last: Boolean = false,
) {
    OutlinedTextField(
        value, onChange, Modifier.fillMaxWidth(), singleLine = true, shape = ControlShape,
        textStyle = MaterialTheme.typography.bodyMedium,
        label = { Text(stringResource(label), style = MaterialTheme.typography.bodyMedium) },
        isError = error != null,
        supportingText = if (error == null) null else ({ Text(stringResource(error)) }),
        keyboardOptions = KeyboardOptions(keyboardType = keyboard, imeAction = if (last) ImeAction.Done else ImeAction.Next),
    )
}

@Composable
internal fun EditHost(settings: LocalSettings, original: Host?, back: () -> Unit) {
    val id = rememberSaveable { original?.id ?: UUID.randomUUID().toString() }
    var alias by rememberSaveable { mutableStateOf(original?.alias.orEmpty()) }
    var address by rememberSaveable { mutableStateOf(original?.address.orEmpty()) }
    var port by rememberSaveable { mutableStateOf(original?.port?.toString() ?: "22") }
    var user by rememberSaveable { mutableStateOf(original?.user.orEmpty()) }
    var service by rememberSaveable { mutableStateOf(original?.service ?: "default") }
    var validate by rememberSaveable { mutableStateOf(false) }
    var confirmRemoval by rememberSaveable { mutableStateOf(false) }
    val target = address.trim().let { if (':' in it) it.removeSurrounding("[", "]") else it }
    val host = Host(id, alias.trim(), target, port.toIntOrNull() ?: 0, user.trim(), service.trim())
    val problem = if (validate) host.problem(settings.hosts) else null
    fun error(field: Host.Problem, text: Int): Int? = if (problem == field) text else null

    Column(Modifier.fillMaxSize()) {
        Header(stringResource(if (original == null) R.string.add_host else R.string.edit_host), back) {
            TextButton(onClick = {
                validate = true
                if (host.problem(settings.hosts) == null) {
                    settings.save(host.copy(service = host.service.lowercase()))
                    back()
                }
            }) { Text(stringResource(R.string.save), color = Blue) }
        }
        Groups {
            Group {
                Column(Modifier.padding(horizontal = 16.dp, vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Field(R.string.alias, alias, { alias = it }, keyboard = KeyboardType.Text)
                    Field(R.string.address, address, { address = it }, error(Host.Problem.Address, R.string.invalid_address), KeyboardType.Uri)
                    Field(R.string.port, port, { port = it }, error(Host.Problem.Port, R.string.invalid_port), KeyboardType.Number)
                    Field(R.string.user, user, { user = it }, error(Host.Problem.User, R.string.invalid_user), KeyboardType.Text)
                    Field(R.string.service, service, { service = it }, error(Host.Problem.Service, R.string.invalid_service), last = true)
                    if (problem == Host.Problem.Duplicate) Text(stringResource(R.string.duplicate_host),
                        color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
                }
            }
            Hint(stringResource(R.string.local_only))
            if (original != null) Group {
                TextButton(onClick = { confirmRemoval = true }, modifier = Modifier.fillMaxWidth()) {
                    Text(stringResource(R.string.remove_host), color = MaterialTheme.colorScheme.error)
                }
            }
        }
    }
    if (confirmRemoval && original != null) AlertDialog(
        onDismissRequest = { confirmRemoval = false },
        title = { Text(stringResource(R.string.remove_host)) },
        text = { Text(stringResource(R.string.remove_confirm, original.title, original.service)) },
        dismissButton = { TextButton(onClick = { confirmRemoval = false }) { Text(stringResource(R.string.cancel)) } },
        confirmButton = {
            TextButton(onClick = { settings.remove(original); back() }) {
                Text(stringResource(R.string.remove), color = MaterialTheme.colorScheme.error)
            }
        },
    )
}
