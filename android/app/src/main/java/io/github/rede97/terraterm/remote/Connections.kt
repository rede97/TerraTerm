// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import android.app.Application
import android.content.ContentResolver
import android.net.Uri
import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import io.github.rede97.terraterm.Authentication
import io.github.rede97.terraterm.Host
import io.github.rede97.terraterm.LocalSettings
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.asExecutor
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.IOException
import java.util.concurrent.atomic.AtomicLong

internal class Connections(application: Application) : AndroidViewModel(application) {
    val settings = LocalSettings(application)
    private val active = mutableStateMapOf<String, Connection>()

    operator fun get(id: String) = active[id]

    fun open(host: Host) {
        if (active.containsKey(host.id)) return
        val client = Connection(host, settings, viewModelScope, getApplication<Application>().contentResolver)
        active[host.id] = client
        if (host.pin == null) client.probe()
    }

    fun disconnect(id: String) { active.remove(id)?.close() }

    fun background() {
        // The system document picker also stops the activity, before a login has begun.
        active.values.toList().forEach { if (it.stage != Stage.Credentials) disconnect(it.host.id) }
    }

    override fun onCleared() { active.values.forEach { it.close() } }
}

internal enum class Stage {
    Probing, Verify, Changed, Credentials, Authenticating, Invite, Submitting, Pending, Checking, Online, Failed,
}

/** All state transitions run on Main; an SSH transport is never owned by a composable. */
internal class Connection(
    target: Host,
    private val settings: LocalSettings,
    private val scope: CoroutineScope,
    private val resolver: ContentResolver,
) {
    var host by mutableStateOf(target)
        private set
    var stage by mutableStateOf(Stage.Credentials)
        private set
    var presented by mutableStateOf("")
        private set
    var failure by mutableStateOf<Failure?>(null)
        private set
    var sessions by mutableStateOf<List<RemoteSession>>(emptyList())
        private set
    var history by mutableStateOf<List<Recent>?>(null)
        private set
    var historyFailure by mutableStateOf<Failure?>(null)
        private set
    private var ssh: SshLink? = null
    private var action: Job? = null
    private var recent: Job? = null
    private val pulse = AtomicLong()

    private fun persist(updated: Host) {
        settings.save(updated)
        host = updated
    }

    fun probe() {
        val transport = SshLink(host)
        ssh = transport
        start(Stage.Probing) {
            withContext(Dispatchers.IO) { transport.connect(null, null, null) }
            throw RemoteError(Failure.Protocol) // A probe must stop at host verification.
        }
    }

    fun trust() {
        if (stage != Stage.Verify || host.pin != null) return
        persist(host.copy(pin = presented))
        stage = Stage.Credentials
    }

    fun login(password: String, uri: Uri?) {
        if (stage != Stage.Credentials) return
        val target = host
        val pin = target.pin ?: return
        val transport = SshLink(target)
        ssh = transport
        start(Stage.Authenticating) {
            withContext(Dispatchers.IO) {
                val key = if (target.authentication == Authentication.PrivateKey) privateKey(uri) else null
                val secret = password.encodeToByteArray()
                try {
                    ensureActive()
                    transport.connect(pin, secret, key)
                } finally {
                    key?.fill(0)
                    secret.fill(0)
                }
            }
            if (target.device == null) stage = Stage.Invite else checkApproval()
        }
    }

    private fun privateKey(uri: Uri?): ByteArray {
        if (uri?.scheme != ContentResolver.SCHEME_CONTENT) throw RemoteError(Failure.BadPrivateKey)
        val buffer = ByteArray(256 * 1024 + 1)
        try {
            val input = resolver.openInputStream(uri) ?: throw RemoteError(Failure.BadPrivateKey)
            input.use {
                var size = 0
                while (size < buffer.size) {
                    val count = it.read(buffer, size, buffer.size - size)
                    if (count < 0) break
                    size += count
                }
                if (size == 0 || size == buffer.size) throw RemoteError(Failure.BadPrivateKey)
                return buffer.copyOf(size)
            }
        } catch (_: IOException) {
            throw RemoteError(Failure.BadPrivateKey)
        } catch (_: SecurityException) {
            throw RemoteError(Failure.BadPrivateKey)
        } finally {
            buffer.fill(0)
        }
    }

    fun submit(invite: String) {
        val transport = ssh ?: return
        if (stage != Stage.Invite || host.device != null || !validInvite(invite, host.service)) return
        val name = settings.deviceName.lowercase()
        val target = host
        start(Stage.Submitting) {
            val device = withContext(Dispatchers.IO) { DeviceVault.create(target, name) }
            // Save before writing. If the reply is lost, check authorization with this key,
            // never replay the invitation or silently generate a second identity.
            val pending = target.copy(device = device)
            persist(pending)
            try {
                withContext(Dispatchers.IO) {
                    transport.openBridge().use { bridge ->
                        DeviceVault.withSeed(pending) { ReConsole.submit(bridge, target.service, it, name, invite) }
                    }
                }
                persist(pending.copy(device = device.copy(submitted = true)))
                stage = Stage.Pending
            } catch (error: RemoteError) {
                ensureActive()
                if (error.failure != Failure.Denied) throw error
                persist(target)
                failure = error.failure
                stage = Stage.Invite
            }
        }
    }

    fun checkApproval() {
        val transport = ssh ?: return
        if (stage != Stage.Authenticating && stage != Stage.Pending) return
        val target = host
        val device = target.device ?: return
        start(Stage.Checking) {
            try {
                withContext(Dispatchers.IO) {
                    transport.openBridge().use { bridge ->
                        val input = DeviceVault.withSeed(target) { ReConsole.subscribe(bridge, target.service, it) }
                        ReConsole.watch(input, onRows = { rows ->
                            scope.launch {
                                if (ssh !== transport) return@launch
                                if (stage == Stage.Checking && !device.approved) {
                                    persist(target.copy(device = device.copy(submitted = true, approved = true)))
                                }
                                sessions = rows
                                stage = Stage.Online
                            }
                        }, onPulse = { pulse.set(SystemClock.elapsedRealtime()) })
                    }
                }
                throw RemoteError(Failure.Bridge)
            } catch (error: RemoteError) {
                ensureActive()
                if (error.failure != Failure.Denied || device.approved || stage != Stage.Checking) throw error
                failure = error.failure
                stage = Stage.Pending
            }
        }
    }

    fun loadHistory() {
        val transport = ssh ?: return
        if (stage != Stage.Online || recent?.isActive == true) return
        val target = host
        history = null
        historyFailure = null
        recent = scope.launch {
            val deadline = launch { delay(20_000); fail(Failure.Timeout) }
            try {
                history = withContext(Dispatchers.IO) {
                    transport.openBridge().use { bridge ->
                        DeviceVault.withSeed(target) { ReConsole.history(bridge, target.service, it) }
                    }
                }
            } catch (e: RemoteError) {
                ensureActive()
                if (e.failure == Failure.Revoked) fail(e.failure) else historyFailure = e.failure
            } catch (_: IOException) {
                ensureActive()
                historyFailure = Failure.Bridge
            } finally {
                deadline.cancel()
            }
        }
    }

    private fun start(next: Stage, block: suspend CoroutineScope.() -> Unit) {
        stage = next
        failure = null
        pulse.set(SystemClock.elapsedRealtime())
        action = scope.launch {
            // Cancel the transport, not just the coroutine: an idle exec read is blocking.
            val deadline = launch {
                while (true) {
                    val limit = if (stage == Stage.Online) 45_000L else 20_000L
                    val left = pulse.get() + limit - SystemClock.elapsedRealtime()
                    if (left <= 0) { fail(Failure.Timeout); break }
                    delay(left)
                }
            }
            try {
                block()
            } catch (ex: Untrusted) {
                ensureActive()
                close()
                presented = ex.fingerprint
                stage = if (host.pin == null) Stage.Verify else Stage.Changed
            } catch (ex: RemoteError) {
                ensureActive()
                fail(ex.failure)
            } catch (_: IOException) {
                ensureActive()
                fail(if (stage == Stage.Online) Failure.Network else Failure.Bridge)
            } finally {
                deadline.cancel()
            }
        }
    }

    private fun fail(reason: Failure) {
        close()
        failure = reason
        stage = when (reason) {
            Failure.Login, Failure.BadPrivateKey -> Stage.Credentials
            else -> Stage.Failed
        }
    }

    fun retry() {
        if (stage != Stage.Failed) return
        failure = null
        if (host.pin == null) probe() else stage = Stage.Credentials
    }

    fun close() {
        action?.cancel()
        recent?.cancel()
        val transport = ssh
        ssh = null
        if (transport != null) Dispatchers.IO.asExecutor().execute { transport.close() }
        sessions = emptyList()
        history = null
    }
}
