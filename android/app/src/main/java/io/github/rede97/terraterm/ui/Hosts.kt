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
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.UUID

@Composable
internal fun SavedHosts(hosts: List<Host>, edit: (Host?) -> Unit) {
    Groups {
        if (hosts.isNotEmpty()) Group {
            hosts.forEachIndexed { index, host ->
                if (index > 0) Divider()
                HostItem(host, onClick = { edit(host) })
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
    var auth by rememberSaveable(original?.keyFingerprint) { mutableStateOf(original?.authentication ?: Authentication.Password) }
    var confirm by remember(original) { mutableStateOf<Confirm?>(null) }
    var removing by remember { mutableStateOf(false) }
    var keyError by remember(confirm) { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val target = address.trim().let { if (':' in it) it.removeSurrounding("[", "]") else it }
    val draft = Host(id, alias.trim(), target, port.toIntOrNull() ?: 0, user.trim(), service.trim().lowercase(), auth,
        program = program.trim().ifEmpty { "reconsole" })
    val host = if (original == null) draft else draft.edited(original)
    val problem = if (validate) host.problem(settings.hosts) else null
    fun error(field: Host.Problem, text: Int): Int? = if (problem == field) text else null

    Column(Modifier.fillMaxSize()) {
        Header(stringResource(if (original == null) R.string.add_host else R.string.edit_host), back) {
            TextButton(onClick = {
                validate = true
                if (host.problem(settings.hosts) == null) {
                    if (original?.pin != null && !host.sameTarget(original)) confirm = Confirm.Change
                    else {
                        settings.save(host)
                        back()
                    }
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
            AuthSelector(host, host.authentication) { auth = it }
            when (host.authentication) {
                Authentication.Password -> Hint(stringResource(R.string.password_help))
                Authentication.PrivateKey -> Hint(stringResource(R.string.key_help))
                Authentication.HostKey -> Hint(stringResource(R.string.phone_key_help))
                Authentication.DeviceKey -> Unit
            }
            if (host.pin != null) Group {
                Fingerprint(stringResource(R.string.ssh_fingerprint), host.pin)
                host.keyFingerprint?.let {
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
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(stringResource(action.body, original.title, original.service))
                if (original.keyFingerprint != null && action != Confirm.Key) {
                    Text(stringResource(R.string.delete_dedicated_warning), color = MaterialTheme.colorScheme.error)
                }
                if (keyError) FailureText(Failure.LocalKey)
            }
        },
        dismissButton = {
            TextButton(enabled = !removing, onClick = { confirm = null }) { Text(stringResource(R.string.cancel)) }
        },
        confirmButton = {
            TextButton(enabled = !removing, onClick = {
                scope.launch {
                    removing = true
                    try {
                        // Finish updating the saved method even if the editor closes during key deletion.
                        withContext(NonCancellable) {
                            if (original.keyFingerprint != null) {
                                withContext(Dispatchers.IO) { LoginKeys.remove(original) }
                            }
                            when (action) {
                                Confirm.Remove -> settings.remove(original)
                                Confirm.Key -> settings.save(original.withoutHostKey())
                                Confirm.Pin -> settings.save(original.forgetServer())
                                Confirm.Change -> settings.save(host)
                            }
                        }
                        if (isActive) back()
                    } catch (_: RemoteError) {
                        keyError = true
                    } finally {
                        removing = false
                    }
                }
            }) {
                val label = when {
                    original.keyFingerprint != null && action != Confirm.Key -> R.string.delete_key_continue
                    action == Confirm.Change -> R.string.save
                    else -> action.title
                }
                Text(stringResource(label), color = MaterialTheme.colorScheme.error)
            }
        },
    )
}
