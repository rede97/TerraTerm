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
import androidx.compose.runtime.LaunchedEffect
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
import io.github.rede97.terraterm.Host
import io.github.rede97.terraterm.R
import io.github.rede97.terraterm.remote.Connection
import io.github.rede97.terraterm.remote.Failure
import io.github.rede97.terraterm.remote.Stage

@Composable
internal fun ConnectionPage(client: Connection, back: () -> Unit) {
    val host = client.host
    val window = (LocalView.current.context as Activity).window
    DisposableEffect(window) {
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        onDispose { window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE) }
    }
    Column(Modifier.fillMaxSize()) {
        Header(host.title, back)
        key(client, client.stage) {
            Groups {
                Group { HostItem(host, host.destination, stringResource(R.string.service_value, host.service)) }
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
                    Stage.Online -> LaunchedEffect(client) { back() }
                    Stage.Failed -> {
                        client.failure?.let { FailureText(it) }
                        PrimaryAction(stringResource(R.string.retry), client::start)
                    }
                    Stage.Authenticating, Stage.Probing, Stage.Checking -> {
                        val label = when (client.stage) {
                            Stage.Probing -> R.string.checking_key
                            Stage.Authenticating -> R.string.logging_in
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
        Failure.Service -> R.string.service_error
        Failure.LocalKey -> R.string.key_error
        Failure.Timeout -> R.string.timeout
    }))
}

internal val Authentication.label: Int get() = when (this) {
    Authentication.Password -> R.string.password
    Authentication.DeviceKey -> R.string.auth_device_key
    Authentication.PrivateKey -> R.string.private_key
    Authentication.HostKey -> R.string.auth_host_key
}

private val keySources = listOf(Authentication.DeviceKey, Authentication.PrivateKey)
private val keySourcesWithHost = keySources + Authentication.HostKey

@Composable
internal fun AuthSelector(host: Host, auth: Authentication, select: (Authentication) -> Unit) {
    Column {
        Hint(stringResource(R.string.auth_method))
        val password = auth == Authentication.Password
        SlidingBar(listOf(stringResource(R.string.password), stringResource(R.string.auth_key)),
            if (password) 0 else 1, {
                if (it == 0) select(Authentication.Password)
                else if (password) select(Authentication.DeviceKey)
            })
        if (!password) {
            val sources = if (host.keyInstalled && host.keyFingerprint != null) keySourcesWithHost else keySources
            Hint(stringResource(R.string.auth_key_source))
            SlidingBar(sources.map { stringResource(it.label) }, sources.indexOf(auth), { select(sources[it]) })
        }
    }
    if (auth == Authentication.DeviceKey) DeviceKeyPanel()
}

@Composable
private fun Login(client: Connection) {
    val host = client.host
    var auth by rememberSaveable { mutableStateOf(host.authentication) }
    Group { Fingerprint(stringResource(R.string.ssh_fingerprint), requireNotNull(host.pin)) }
    client.failure?.let { FailureText(it) }
    AuthSelector(host, auth) { auth = it }
    // Discard the entire input state, including the picker and IME session, on a method change.
    key(auth) {
        when (auth) {
            Authentication.Password, Authentication.PrivateKey -> LoginFields(client, auth)
            Authentication.DeviceKey, Authentication.HostKey -> {
                if (auth == Authentication.HostKey) {
                    Group { Fingerprint(stringResource(R.string.phone_key), requireNotNull(host.keyFingerprint)) }
                    Hint(stringResource(R.string.phone_key_help))
                }
                PrimaryAction(stringResource(R.string.sign_in)) { client.login("", null, auth) }
            }
        }
    }
}

@Composable
private fun LoginFields(client: Connection, auth: Authentication) {
    val file = auth == Authentication.PrivateKey
    var password by remember { mutableStateOf("") }
    var privateKey by remember { mutableStateOf<Uri?>(null) }
    var missing by remember { mutableStateOf(false) }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { password = "" }
    Group {
        if (file) {
            val picker = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
                privateKey = uri
                password = ""
                missing = false
            }
            Item(Glyph.Link, stringResource(if (privateKey == null) R.string.select_key else R.string.replace_key),
                onClick = { picker.launch("*/*") })
        }
        OutlinedTextField(
            password, { password = it; missing = false }, Modifier.fillMaxWidth().padding(16.dp),
            shape = ControlShape, singleLine = true, visualTransformation = PasswordVisualTransformation(),
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
            label = { Text(stringResource(if (file) R.string.passphrase else R.string.ssh_password),
                style = MaterialTheme.typography.bodyMedium) },
        )
    }
    if (missing) Warning(stringResource(if (file) R.string.select_key else R.string.enter_password))
    Hint(stringResource(R.string.no_save))
    PrimaryAction(stringResource(R.string.sign_in)) {
        missing = if (file) privateKey == null else password.isEmpty()
        if (!missing) {
            client.login(password, privateKey, auth)
            password = ""
            privateKey = null
        }
    }
}
