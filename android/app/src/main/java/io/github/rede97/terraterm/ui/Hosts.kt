// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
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
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import io.github.rede97.reconsole.Compression
import io.github.rede97.reconsole.RemoteError
import io.github.rede97.terraterm.Authentication
import io.github.rede97.terraterm.Host
import io.github.rede97.terraterm.LocalSettings
import io.github.rede97.terraterm.R
import io.github.rede97.terraterm.remote.LoginKeys
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.UUID

@Composable
internal fun SavedHosts(hosts: List<Host>, edit: (Host?) -> Unit) {
    Groups {
        if (hosts.isNotEmpty()) Group {
            hosts.forEachIndexed { index, host ->
                if (index > 0) Divider()
                HostItem(host, showService = host.service != "default") { edit(host) }
            }
        }
        PrimaryAction(stringResource(R.string.add_host)) { edit(null) }
        Hint(stringResource(R.string.host_help))
    }
}

private val compressionOptions = listOf(
    Compression.Auto to R.string.compression_auto,
    Compression.Off to R.string.compression_off,
    Compression.On to R.string.compression_on,
)

@Composable
internal fun EditHost(settings: LocalSettings, original: Host?, back: () -> Unit) {
    val id = rememberSaveable { original?.id ?: UUID.randomUUID().toString() }
    var alias by rememberSaveable { mutableStateOf(original?.alias.orEmpty()) }
    var address by rememberSaveable { mutableStateOf(original?.address.orEmpty()) }
    var port by rememberSaveable { mutableStateOf(original?.port?.toString() ?: "22") }
    var user by rememberSaveable { mutableStateOf(original?.user.orEmpty()) }
    var service by rememberSaveable { mutableStateOf(original?.service ?: "default") }
    var program by rememberSaveable { mutableStateOf(original?.program?.takeUnless { it == "reconsole" }.orEmpty()) }
    var advanced by rememberSaveable { mutableStateOf(service != "default" || program.isNotEmpty()) }
    var compression by rememberSaveable { mutableStateOf(original?.compression ?: Compression.Auto) }
    var validate by rememberSaveable { mutableStateOf(false) }
    var auth by rememberSaveable(original?.keyFingerprint) {
        mutableStateOf(original?.authentication ?: Authentication.DeviceKey)
    }
    var confirm by remember { mutableStateOf<HostAction.Change?>(null) }
    val target = address.trim().let { if (':' in it) it.removeSurrounding("[", "]") else it }
    val draft = Host(id, alias.trim(), target, port.toIntOrNull() ?: 0, user.trim(), service.trim().lowercase(), auth,
        program = program.trim().ifEmpty { "reconsole" }, compression = compression)
    val host = if (original == null) draft else draft.edited(original)
    // Changing the destination invalidates its dedicated key. Require an explicit replacement.
    val chooseMethod = auth == Authentication.HostKey && (!host.keyInstalled || host.keyFingerprint == null)
    val problem = if (validate) host.problem(settings.hosts) else null
    fun error(field: Host.Problem, text: Int): Int? = if (problem == field) text else null

    Column(Modifier.fillMaxSize()) {
        Header(stringResource(if (original == null) R.string.add_host else R.string.edit_host), back)
        Groups(Modifier.weight(1f)) {
            LabeledGroup(stringResource(R.string.host_connection)) {
                Column(Modifier.padding(horizontal = 16.dp, vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Field(Glyph.Edit, R.string.alias, alias, { alias = it }, keyboard = KeyboardType.Text)
                    Field(Glyph.Computer, R.string.address, address, { address = it },
                        error(Host.Problem.Address, R.string.invalid_address), KeyboardType.Uri)
                    Field(Glyph.Link, R.string.port, port, { port = it },
                        error(Host.Problem.Port, R.string.invalid_port), KeyboardType.Number)
                    Field(Glyph.Account, R.string.user, user, { user = it }, error(Host.Problem.User, R.string.invalid_user),
                        KeyboardType.Text, last = !advanced)
                    if (problem == Host.Problem.Duplicate) Text(stringResource(R.string.duplicate_host),
                        color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
                }
            }
            AuthSelector(host, auth, R.string.auth_method) { auth = it }
            if (chooseMethod) {
                Text(stringResource(R.string.choose_replacement), Modifier.padding(horizontal = 12.dp),
                    color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
            }
            Group {
                Item(Glyph.Terminal, stringResource(R.string.host_advanced), onClick = { advanced = !advanced }) {
                    Icon(Glyph.Next, null, Modifier.size(16.dp).rotate(if (advanced) 90f else 0f),
                        MaterialTheme.colorScheme.onSurfaceVariant)
                }
                if (advanced) Column(Modifier.padding(start = 16.dp, end = 16.dp, bottom = 12.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Field(Glyph.Terminal, R.string.service, service, { service = it },
                        error(Host.Problem.Service, R.string.invalid_service))
                    Field(Glyph.Folder, R.string.remote_program, program, { program = it }, error(Host.Problem.Program, R.string.invalid_program),
                        KeyboardType.Uri, last = true)
                }
            }
            Choices(stringResource(R.string.download_compression), compressionOptions.map { stringResource(it.second) },
                compressionOptions.indexOfFirst { it.first == compression }) {
                compression = compressionOptions[it].first
            }
            Hint(stringResource(R.string.download_compression_hint))
        }
        Box(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
            PrimaryAction(stringResource(R.string.save)) {
                validate = true
                when (host.problem(settings.hosts)) {
                    Host.Problem.Service, Host.Problem.Program, Host.Problem.Duplicate -> advanced = true
                    null -> if (!chooseMethod) {
                        if (original?.pin != null && !host.sameTarget(original)) confirm = HostAction.Change(host)
                        else {
                            settings.save(host)
                            back()
                        }
                    }
                    else -> Unit
                }
            }
        }
    }
    if (original != null) confirm?.let {
        HostChangeDialog(original, it, settings, { confirm = null }, back)
    }
}

internal sealed class HostAction(val title: Int, val body: Int) {
    object Remove : HostAction(R.string.remove_host, R.string.remove_confirm)
    object Key : HostAction(R.string.forget_key, R.string.forget_key_detail)
    object Pin : HostAction(R.string.forget_ssh, R.string.forget_ssh_detail)
    class Change(val replacement: Host) : HostAction(R.string.change_target, R.string.change_target_detail)
}

@Composable
internal fun HostChangeDialog(
    original: Host, action: HostAction, settings: LocalSettings, dismiss: () -> Unit, changed: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    var removing by remember { mutableStateOf(false) }
    var keyError by remember { mutableStateOf(false) }
    val deletesKey = original.keyFingerprint != null
    fun commit() {
        // A connected host may have acquired a platform label during the Keystore operation.
        val current = settings.hosts.first { it.id == original.id }
        when (action) {
            HostAction.Remove -> settings.remove(current)
            HostAction.Key -> settings.save(current.withoutHostKey())
            HostAction.Pin -> settings.save(current.forgetServer())
            is HostAction.Change -> settings.save(action.replacement)
        }
        changed()
    }
    AlertDialog(
        onDismissRequest = { if (!removing) dismiss() },
        title = { Text(stringResource(action.title)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(addressMessage(stringResource(action.body, original.destination, original.service), original.destination))
                if (deletesKey && action != HostAction.Key) {
                    Text(stringResource(R.string.delete_dedicated_warning), color = MaterialTheme.colorScheme.error)
                }
                if (original.authentication == Authentication.HostKey &&
                    (action == HostAction.Key || action == HostAction.Pin)) {
                    Text(stringResource(R.string.dedicated_fallback))
                }
                if (removing) StatusProgress()
                if (keyError) Text(stringResource(R.string.delete_key_failed), color = MaterialTheme.colorScheme.error)
            }
        },
        dismissButton = {
            TextButton(enabled = !removing, onClick = dismiss) { Text(stringResource(R.string.cancel)) }
        },
        confirmButton = {
            TextButton(enabled = !removing, onClick = {
                if (!deletesKey) commit()
                else {
                    removing = true
                    keyError = false
                    scope.launch {
                        try {
                            // Never leave a deleted alias selected, even if the activity is recreated.
                            withContext(NonCancellable) {
                                withContext(Dispatchers.IO) { LoginKeys.remove(original) }
                                commit()
                            }
                        } catch (_: RemoteError) {
                            keyError = true
                        } finally {
                            removing = false
                        }
                    }
                }
            }) {
                val label = when {
                    deletesKey && action != HostAction.Key -> R.string.delete_key_continue
                    action is HostAction.Change -> R.string.save
                    else -> action.title
                }
                Text(stringResource(label), color = MaterialTheme.colorScheme.error)
            }
        },
    )
}
