// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import android.app.Activity
import android.view.WindowManager
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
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
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import io.github.rede97.reconsole.Failure
import io.github.rede97.reconsole.Feature
import io.github.rede97.reconsole.ProtocolVersion
import io.github.rede97.terraterm.Authentication
import io.github.rede97.terraterm.Host
import io.github.rede97.terraterm.R
import io.github.rede97.terraterm.remote.Connection
import io.github.rede97.terraterm.remote.Stage

internal val Stage.connecting get() = this != Stage.Online && this != Stage.Failed

internal val Stage.progressLabel: Int? get() = when (this) {
    Stage.Probing -> R.string.checking_key
    Stage.Authenticating -> R.string.logging_in
    Stage.Checking -> R.string.checking_access
    else -> null
}

// Reconnecting a terminal has no host details underneath it.
@Composable
internal fun ConnectionPage(client: Connection, back: () -> Unit) {
    if (client.stage == Stage.Online) LaunchedEffect(client) { back() }
    Column(Modifier.fillMaxSize()) {
        Header(client.host.title, back)
        Groups {
            Group { HostItem(client.host, showService = true) }
            ConnectionControls(client, back)
        }
    }
}

// On the host overview the power tile already shows progress and cancels the attempt.
@Composable
internal fun ConnectionControls(client: Connection, cancel: (() -> Unit)? = null) {
    val host = client.host
    // Keep an explicit one-time choice across authentication failures, never the credentials.
    var auth by rememberSaveable(client) { mutableStateOf(host.authentication) }
    val window = (LocalView.current.context as Activity).window
    DisposableEffect(window) {
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        onDispose { window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE) }
    }
    val stage = client.stage
    key(client, stage) {
        when (stage) {
            Stage.Verify -> {
                Group { SshKeyInfo(stringResource(R.string.ssh_fingerprint), client.presented) }
                Hint(stringResource(R.string.verify_host))
                PrimaryAction(stringResource(R.string.trust), client::trust)
            }
            Stage.Changed -> {
                Warning(stringResource(R.string.host_changed))
                Group {
                    SshKeyInfo(stringResource(R.string.saved_key), requireNotNull(host.pin))
                    Divider(start = 16.dp)
                    SshKeyInfo(stringResource(R.string.new_key), client.presented)
                }
            }
            Stage.Credentials -> Login(client, auth) { auth = it }
            Stage.Failed -> {
                client.failure?.let { FailureText(it) }
                val retry = if (auth == host.authentication) stringResource(R.string.retry)
                    else stringResource(R.string.retry_with, stringResource(host.authentication.label))
                PrimaryAction(retry) {
                    auth = host.authentication
                    client.start()
                }
            }
            Stage.Authenticating, Stage.Probing, Stage.Checking -> if (cancel != null) {
                StatusProgress()
                Hint(stringResource(requireNotNull(stage.progressLabel)))
            }
            Stage.Online -> Unit
        }
        if (cancel != null && stage.connecting) {
            TextButton(onClick = cancel) { Text(stringResource(R.string.cancel)) }
        }
    }
}

@Composable
private fun Warning(message: String) {
    Text(message, Modifier.padding(horizontal = 12.dp, vertical = 6.dp),
        style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error)
}

internal val Feature.unavailable: Int get() = when (this) {
    Feature.Scrollback -> R.string.no_host_history
    Feature.InstallKey -> R.string.no_key_install
    Feature.Observe -> R.string.no_observe
    Feature.Recent -> R.string.no_recent_support
    Feature.Status -> R.string.no_status_support
    Feature.Zstd, Feature.ZstdFrames -> R.string.no_zstd_support
}

@Composable
internal fun FailureText(failure: Failure) {
    val current = ProtocolVersion.CURRENT
    Warning(when (failure) {
        Failure.Network -> stringResource(R.string.network_error)
        Failure.Login -> stringResource(R.string.login_error)
        Failure.Bridge -> stringResource(R.string.bridge_error)
        Failure.Protocol -> stringResource(R.string.protocol_error)
        Failure.Service -> stringResource(R.string.service_error)
        Failure.LocalKey -> stringResource(R.string.key_error)
        Failure.Timeout -> stringResource(R.string.timeout)
        Failure.Legacy -> stringResource(R.string.hello_unsupported, current.toString())
        Failure.InvalidHello -> stringResource(R.string.hello_invalid, current.toString())
        Failure.ManagerUnavailable -> stringResource(R.string.manager_unavailable)
        is Failure.Incompatible -> stringResource(
            if (failure.remote.major < current.major) R.string.upgrade_server else R.string.upgrade_client,
            current.toString(), failure.remote.toString())
        is Failure.Missing -> stringResource(failure.feature.unavailable)
    })
}

internal val Authentication.label: Int get() = when (this) {
    Authentication.Password -> R.string.password
    Authentication.DeviceKey -> R.string.auth_device_key
    Authentication.HostKey -> R.string.auth_host_key
}

internal val Authentication.icon: ImageVector get() = when (this) {
    Authentication.Password -> Glyph.Asterisk
    Authentication.DeviceKey, Authentication.HostKey -> Glyph.Key
}

private val methods = listOf(Authentication.DeviceKey, Authentication.Password)
private val methodsWithDedicatedKey = methods + Authentication.HostKey

@Composable
internal fun AuthSelector(host: Host, auth: Authentication, title: Int, select: (Authentication) -> Unit) {
    val options = if (host.keyInstalled && host.keyFingerprint != null) methodsWithDedicatedKey else methods
    Choices(stringResource(title), options.map { stringResource(it.label) }, options.indexOf(auth),
        icon = { options[it].icon }) {
        select(options[it])
    }
}

@Composable
private fun Login(client: Connection, auth: Authentication, select: (Authentication) -> Unit) {
    var choosing by rememberSaveable { mutableStateOf(client.failure != null) }
    client.failure?.let { FailureText(it) }
    if (choosing) {
        AuthSelector(client.host, auth, R.string.auth_once) {
            select(it)
            choosing = false
        }
    } else Group {
        ValueItem(auth.icon, stringResource(R.string.auth_once), stringResource(auth.label)) { choosing = true }
    }
    when (auth) {
        Authentication.Password -> PasswordLogin(client)
        Authentication.DeviceKey, Authentication.HostKey ->
            PrimaryAction(stringResource(R.string.sign_in)) { client.login(auth) }
    }
}

@Composable
private fun PasswordLogin(client: Connection) {
    var password by remember { mutableStateOf("") }
    var missing by remember { mutableStateOf(false) }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { password = "" }
    Field(Authentication.Password.icon, R.string.ssh_password, password, { password = it; missing = false },
        error = if (missing) R.string.enter_password else null, keyboard = KeyboardType.Password, last = true)
    Hint(stringResource(R.string.no_save))
    PrimaryAction(stringResource(R.string.sign_in)) {
        missing = password.isEmpty()
        if (!missing) {
            client.login(Authentication.Password, password)
            password = ""
        }
    }
}
