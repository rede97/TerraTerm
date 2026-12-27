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
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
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
import io.github.rede97.terraterm.remote.Failure
import io.github.rede97.terraterm.remote.LoginKeys
import io.github.rede97.terraterm.remote.RemoteError
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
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
    Key(R.string.forget_key, R.string.forget_key_detail),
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
    var program by rememberSaveable { mutableStateOf(original?.program?.takeUnless { it == "reconsole" }.orEmpty()) }
    var validate by rememberSaveable { mutableStateOf(false) }
    var auth by rememberSaveable { mutableStateOf(original?.authentication ?: Authentication.Password) }
    var confirm by rememberSaveable { mutableStateOf<Confirm?>(null) }
    var removing by remember { mutableStateOf(false) }
    var keyError by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val target = address.trim().let { if (':' in it) it.removeSurrounding("[", "]") else it }
    val host = Host(id, alias.trim(), target, port.toIntOrNull() ?: 0, user.trim(), service.trim(), auth,
        program = program.trim().ifEmpty { "reconsole" })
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
                    Field(R.string.service, service, { service = it }, error(Host.Problem.Service, R.string.invalid_service))
                    Field(R.string.remote_program, program, { program = it }, error(Host.Problem.Program, R.string.invalid_program),
                        KeyboardType.Uri, last = true)
                    if (problem == Host.Problem.Duplicate) Text(stringResource(R.string.duplicate_host),
                        color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
                }
            }
            Column {
                Hint(stringResource(R.string.auth_method))
                AuthSelector(auth) { auth = it }
                Hint(stringResource(when {
                    auth == Authentication.Password -> R.string.password_help
                    original?.keyInstalled == true && host.sameTarget(original) -> R.string.phone_key_help
                    else -> R.string.key_help
                }))
            }
            if (original?.pin != null) Group {
                Fingerprint(stringResource(R.string.ssh_fingerprint), original.pin)
                original.keyFingerprint?.let {
                    Fingerprint(stringResource(R.string.phone_key), it)
                    TextButton(onClick = { confirm = Confirm.Key }, modifier = Modifier.fillMaxWidth()) {
                        Text(stringResource(R.string.forget_key), color = MaterialTheme.colorScheme.error)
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
        onDismissRequest = { if (!removing) confirm = null },
        title = { Text(stringResource(action.title)) },
        text = {
            Column {
                Text(stringResource(action.body, original.title, original.service))
                if (keyError) FailureText(Failure.LocalKey)
            }
        },
        dismissButton = {
            TextButton(enabled = !removing, onClick = { confirm = null }) { Text(stringResource(R.string.cancel)) }
        },
        confirmButton = {
            TextButton(enabled = !removing, onClick = {
                scope.launch {
                    if (original.keyFingerprint != null) {
                        removing = true
                        try {
                            withContext(Dispatchers.IO) { LoginKeys.remove(original) }
                        } catch (_: RemoteError) {
                            keyError = true
                            return@launch
                        } finally {
                            removing = false
                        }
                    }
                    when (action) {
                        Confirm.Remove -> settings.remove(original)
                        Confirm.Key -> settings.save(original.copy(keyFingerprint = null, keyInstalled = false))
                        Confirm.Pin -> settings.save(original.copy(pin = null, keyFingerprint = null, keyInstalled = false))
                        Confirm.Change -> { save(); return@launch }
                    }
                    back()
                }
            }) {
                Text(stringResource(if (action == Confirm.Change) R.string.save else R.string.remove),
                    color = MaterialTheme.colorScheme.error)
            }
        },
    )
}
