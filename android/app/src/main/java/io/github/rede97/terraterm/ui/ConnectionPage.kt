// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import android.app.Activity
import android.net.Uri
import android.view.WindowManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import io.github.rede97.terraterm.Authentication
import io.github.rede97.terraterm.Device
import io.github.rede97.terraterm.LocalSettings
import io.github.rede97.terraterm.PairMethod
import io.github.rede97.terraterm.R
import io.github.rede97.terraterm.remote.Connection
import io.github.rede97.terraterm.remote.Failure
import io.github.rede97.terraterm.remote.Stage
import io.github.rede97.terraterm.remote.validInvite

@Composable
internal fun ConnectionPage(client: Connection, settings: LocalSettings, back: () -> Unit) {
    val host = client.host
    val window = (LocalView.current.context as Activity).window
    DisposableEffect(window) {
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        onDispose { window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE) }
    }
    Column(Modifier.fillMaxSize()) {
        Header(host.title, back)
        key(client.stage) {
            Groups {
                Group { Item(Glyph.Computer, host.destination, stringResource(R.string.service_value, host.service)) }
                when (client.stage) {
                    Stage.Verify -> {
                        Group { Fingerprint(stringResource(R.string.ssh_fingerprint), client.presented) }
                        Hint(stringResource(R.string.verify_host))
                        PrimaryAction(stringResource(R.string.trust), client::trust)
                    }
                    Stage.Changed -> {
                        Warning(stringResource(R.string.host_changed))
                        Group {
                            Fingerprint(stringResource(R.string.saved_key), requireNotNull(host.pin))
                            Fingerprint(stringResource(R.string.new_key), client.presented)
                        }
                        PrimaryAction(stringResource(R.string.back), back)
                    }
                    Stage.Credentials -> Login(client)
                    Stage.Invite -> Pair(client, settings)
                    Stage.Pending -> {
                        Group { DeviceInfo(requireNotNull(host.device)) }
                        Hint(stringResource(R.string.approve_help))
                        if (client.failure != null) Warning(stringResource(R.string.not_approved))
                        PrimaryAction(stringResource(R.string.check_approval), client::checkApproval)
                    }
                    Stage.Online -> {
                        Group {
                            Item(Glyph.Check, stringResource(R.string.connected), stringResource(R.string.access_confirmed))
                            DeviceInfo(requireNotNull(host.device))
                        }
                        PrimaryAction(stringResource(R.string.view_sessions), back)
                    }
                    Stage.Failed -> {
                        client.failure?.let { FailureText(it) }
                        host.device?.let { Group { DeviceInfo(it) } }
                        PrimaryAction(stringResource(R.string.retry), client::retry)
                    }
                    Stage.Authenticating, Stage.Probing, Stage.Checking, Stage.Submitting -> {
                        val label = when (client.stage) {
                            Stage.Probing -> R.string.checking_key
                            Stage.Authenticating -> R.string.logging_in
                            Stage.Submitting -> R.string.submitting
                            else -> R.string.checking_access
                        }
                        LinearProgressIndicator(Modifier.fillMaxWidth(), color = Blue)
                        Hint(stringResource(label))
                        TextButton(onClick = back) { Text(stringResource(R.string.cancel)) }
                    }
                }
            }
        }
    }
}

@Composable
internal fun Fingerprint(label: String, fingerprint: String) {
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(label, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        SelectionContainer {
            Text(fingerprint, fontFamily = FontFamily.Monospace, style = MaterialTheme.typography.bodyMedium)
        }
    }
}

@Composable
internal fun DeviceInfo(device: Device) {
    val state = when {
        device.approved -> R.string.verified_before
        device.submitted -> R.string.pending
        else -> R.string.unconfirmed
    }
    Item(Glyph.Phone, device.name, stringResource(state))
    Fingerprint(stringResource(R.string.device_fingerprint), device.fingerprint)
}

@Composable
private fun Warning(message: String) {
    Text(message, Modifier.padding(horizontal = 12.dp, vertical = 6.dp),
        style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error)
}

@Composable
internal fun FailureText(failure: Failure) {
    Warning(stringResource(when (failure) {
        Failure.Network -> R.string.network_error
        Failure.Login -> R.string.login_error
        Failure.BadPrivateKey -> R.string.private_key_error
        Failure.Bridge -> R.string.bridge_error
        Failure.Protocol -> R.string.protocol_error
        Failure.Denied -> R.string.access_error
        Failure.Revoked -> R.string.revoked
        Failure.Service -> R.string.service_error
        Failure.LocalKey -> R.string.key_error
        Failure.Timeout -> R.string.timeout
    }))
}

@Composable
private fun SecretField(label: Int, value: String, change: (String) -> Unit, numeric: Boolean = false) {
    OutlinedTextField(value, change, Modifier.fillMaxWidth(), shape = ControlShape, singleLine = true,
        label = { Text(stringResource(label), style = MaterialTheme.typography.bodyMedium) },
        visualTransformation = PasswordVisualTransformation(),
        keyboardOptions = KeyboardOptions(keyboardType = if (numeric) KeyboardType.NumberPassword else KeyboardType.Password))
}

@Composable
private fun Login(client: Connection) {
    val keyAuth = client.host.authentication == Authentication.PrivateKey
    var password by remember { mutableStateOf("") }
    var privateKey by remember { mutableStateOf<Uri?>(null) }
    var missing by remember { mutableStateOf(false) }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
        privateKey = uri
        missing = false
    }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { password = "" }
    Group {
        Fingerprint(stringResource(R.string.ssh_fingerprint), requireNotNull(client.host.pin))
        if (keyAuth) Item(Glyph.Link, stringResource(if (privateKey == null) R.string.select_key else R.string.replace_key),
            onClick = { picker.launch("*/*") })
        Column(Modifier.padding(16.dp)) {
            SecretField(if (keyAuth) R.string.passphrase else R.string.ssh_password, password, { password = it })
        }
    }
    if (missing) Warning(stringResource(if (keyAuth) R.string.select_key else R.string.enter_password))
    client.failure?.let { FailureText(it) }
    Hint(stringResource(R.string.no_save))
    PrimaryAction(stringResource(R.string.sign_in)) {
        missing = if (keyAuth) privateKey == null else password.isEmpty()
        if (!missing) {
            client.login(password, privateKey)
            password = ""
            privateKey = null
        }
    }
}

@Composable
internal fun PairMethodBar(method: PairMethod, select: (PairMethod) -> Unit) {
    SlidingBar(PairMethod.entries.map { stringResource(it.label) }, method.ordinal, {
        if (it != method.ordinal) select(PairMethod.entries[it])
    })
}

@Composable
private fun Pair(client: Connection, settings: LocalSettings) {
    var method by rememberSaveable { mutableStateOf(settings.pairMethod) }
    var invite by remember { mutableStateOf("") }
    var invalid by remember { mutableStateOf(false) }
    Group { Item(Glyph.Phone, stringResource(R.string.device_name), settings.deviceName) }
    PairMethodBar(method) {
        method = it
        invite = ""
        invalid = false
    }
    val digits = method == PairMethod.Digits
    val service = client.host.service
    if (method == PairMethod.Scan) {
        ScanInvitation { text ->
            invalid = !text.startsWith("reconsole:pair:v1:") || !validInvite(text, service)
            if (!invalid) { invite = text; method = PairMethod.Key }
        }
    } else {
        SecretField(if (digits) R.string.number_code else R.string.paste_key, invite,
            { invite = it; invalid = false }, numeric = digits)
    }
    if (invalid) Warning(stringResource(if (digits) R.string.invalid_code else R.string.invalid_key, service))
    if (client.failure == Failure.Denied) Warning(stringResource(R.string.invitation_denied))
    val command = "reconsole --service $service pair" + if (digits) " --digits" else ""
    Hint(stringResource(R.string.invite_help, command))
    if (method != PairMethod.Scan) PrimaryAction(stringResource(R.string.request_pair)) {
        val text = invite.trim()
        invalid = (digits != (text.length == 8)) || !validInvite(text, service)
        if (!invalid) {
            client.submit(text)
            invite = ""
        }
    }
}
