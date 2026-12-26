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
import io.github.rede97.terraterm.Authentication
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
        Hint(stringResource(R.string.host_help))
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
        keyboardOptions = KeyboardOptions(keyboardType = keyboard, autoCorrectEnabled = false,
            imeAction = if (last) ImeAction.Done else ImeAction.Next),
    )
}

private enum class Confirm(val title: Int, val body: Int) {
    Remove(R.string.remove_host, R.string.remove_confirm),
    Device(R.string.forget_device, R.string.forget_device_detail),
    Pin(R.string.forget_ssh, R.string.forget_ssh_detail),
    Change(R.string.change_target, R.string.change_target_detail),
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
    var auth by rememberSaveable { mutableStateOf(original?.authentication ?: Authentication.Password) }
    var confirm by rememberSaveable { mutableStateOf<Confirm?>(null) }
    val target = address.trim().let { if (':' in it) it.removeSurrounding("[", "]") else it }
    val host = Host(id, alias.trim(), target, port.toIntOrNull() ?: 0, user.trim(), service.trim(), auth)
    fun save() {
        val normalized = host.copy(service = host.service.lowercase())
        settings.save(if (original != null) normalized.edited(original) else normalized)
        back()
    }
    val problem = if (validate) host.problem(settings.hosts) else null
    fun error(field: Host.Problem, text: Int): Int? = if (problem == field) text else null

    Column(Modifier.fillMaxSize()) {
        Header(stringResource(if (original == null) R.string.add_host else R.string.edit_host), back) {
            TextButton(onClick = {
                validate = true
                if (host.problem(settings.hosts) == null) {
                    if (original?.pin != null && !host.sameTarget(original)) confirm = Confirm.Change
                    else save()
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
            SlidingBar(listOf(stringResource(R.string.password), stringResource(R.string.private_key)),
                auth.ordinal, { auth = Authentication.entries[it] })
            Hint(stringResource(R.string.host_help))
            if (original?.pin != null) Group {
                Fingerprint(stringResource(R.string.ssh_fingerprint), original.pin)
                original.device?.let {
                    DeviceInfo(it)
                    TextButton(onClick = { confirm = Confirm.Device }, modifier = Modifier.fillMaxWidth()) {
                        Text(stringResource(R.string.forget_device), color = MaterialTheme.colorScheme.error)
                    }
                }
                TextButton(onClick = { confirm = Confirm.Pin }, modifier = Modifier.fillMaxWidth()) {
                    Text(stringResource(R.string.forget_ssh), color = MaterialTheme.colorScheme.error)
                }
            }
            if (original != null) Group {
                TextButton(onClick = { confirm = Confirm.Remove }, modifier = Modifier.fillMaxWidth()) {
                    Text(stringResource(R.string.remove_host), color = MaterialTheme.colorScheme.error)
                }
            }
        }
    }
    val action = confirm
    if (action != null && original != null) AlertDialog(
        onDismissRequest = { confirm = null },
        title = { Text(stringResource(action.title)) },
        text = { Text(stringResource(action.body, original.title, original.service)) },
        dismissButton = { TextButton(onClick = { confirm = null }) { Text(stringResource(R.string.cancel)) } },
        confirmButton = {
            TextButton(onClick = {
                when (action) {
                    Confirm.Remove -> settings.remove(original)
                    Confirm.Device -> settings.save(original.copy(device = null))
                    Confirm.Pin -> settings.save(original.copy(pin = null, device = null))
                    Confirm.Change -> { save(); return@TextButton }
                }
                back()
            }) {
                Text(stringResource(if (action == Confirm.Change) R.string.save else R.string.remove),
                    color = MaterialTheme.colorScheme.error)
            }
        },
    )
}
